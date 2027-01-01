//! Agent Client Protocol adapter over stdio. Only validated lifecycle methods
//! are used; Ponya never sends a permission answer or an automatic prompt.

use crate::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectResult, ConnectTarget, ControlResult, Observation,
    RequestResolution, UsageSample,
};
use crate::api::Error;
use crate::model::*;
use crate::sanitize::{sanitize_summary, sanitize_tool_name, StreamSanitizer, MAX_FRAME_BYTES};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{mpsc, Arc, Mutex};

pub struct AcpAdapter {
    key: &'static str,
}

impl AcpAdapter {
    pub fn opencode() -> Arc<Self> {
        Arc::new(Self { key: "opencode" })
    }
    pub fn antigravity() -> Arc<Self> {
        Arc::new(Self { key: "agy" })
    }
    pub fn generic(key: &'static str) -> Arc<Self> {
        Arc::new(Self { key })
    }
}

enum Frame {
    Line(Vec<u8>),
    Oversized,
}

fn read_frame(reader: &mut impl BufRead) -> std::io::Result<Option<Frame>> {
    let mut out = Vec::new();
    let mut oversized = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(if out.is_empty() && !oversized {
                None
            } else if oversized {
                Some(Frame::Oversized)
            } else {
                Some(Frame::Line(out))
            });
        }
        if let Some(pos) = available.iter().position(|byte| *byte == b'\n') {
            if !oversized {
                if out.len() + pos > MAX_FRAME_BYTES {
                    oversized = true;
                } else {
                    out.extend_from_slice(&available[..pos]);
                }
            }
            reader.consume(pos + 1);
            return Ok(Some(if oversized {
                Frame::Oversized
            } else {
                Frame::Line(out)
            }));
        }
        let length = available.len();
        if !oversized {
            if out.len() + length > MAX_FRAME_BYTES {
                oversized = true;
            } else {
                out.extend_from_slice(available);
            }
        }
        reader.consume(length);
    }
}

fn write_json(stdin: &Arc<Mutex<ChildStdin>>, value: &Value) -> std::io::Result<()> {
    let mut guard = stdin
        .lock()
        .map_err(|_| std::io::Error::other("stdin lock poisoned"))?;
    let mut line = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    line.push(b'\n');
    guard.write_all(&line)?;
    guard.flush()
}

fn stop_child(child: &Arc<Mutex<Option<Child>>>) {
    if let Ok(mut slot) = child.lock() {
        if let Some(mut process) = slot.take() {
            let _ = process.kill();
            let _ = process.wait();
        }
    }
}

const SETUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

fn rpc_id_matches(id: &Value, expected: i64) -> bool {
    id.as_i64() == Some(expected)
        || id.as_str().and_then(|s| s.parse::<i64>().ok()) == Some(expected)
}

fn request(
    stdin: &Arc<Mutex<ChildStdin>>,
    reader: &mut BufReader<std::process::ChildStdout>,
    id: i64,
    method: &str,
    params: Value,
) -> Result<Value, Error> {
    write_json(
        stdin,
        &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
    )
    .map_err(|_| Error::SetupFailed("the ACP process stdin closed during setup".into()))?;
    loop {
        match read_frame(reader)
            .map_err(|_| Error::SetupFailed("the ACP process output could not be read".into()))?
        {
            None => {
                return Err(Error::SetupFailed(
                    "the ACP process closed during setup".into(),
                ))
            }
            Some(Frame::Oversized) => continue,
            Some(Frame::Line(bytes)) => {
                let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                    continue;
                };
                if value
                    .get("id")
                    .is_some_and(|value_id| rpc_id_matches(value_id, id))
                {
                    if let Some(error) = value.get("error") {
                        let message = error
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("ACP request failed");
                        let lower = message.to_lowercase();
                        if lower.contains("auth")
                            || lower.contains("login")
                            || lower.contains("sign in")
                        {
                            return Err(Error::SignInRequired("the selected agent".into()));
                        }
                        return Err(Error::SetupFailed(sanitize_summary(message).text));
                    }
                    return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        }
    }
}

fn id_string(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

fn parse_models(result: &Value) -> (Vec<ModelOption>, Option<Key>, Option<Key>) {
    let mut models = Vec::new();
    let mut selected_model = None;
    let mut selected_effort = None;
    let models_value = result.get("models");
    let available = models_value
        .and_then(|m| m.get("availableModels"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut shared_efforts = Vec::new();
    if let Some(options) = result.get("configOptions").and_then(Value::as_array) {
        for option in options {
            let id = option.get("id").and_then(Value::as_str).unwrap_or("");
            if id.eq_ignore_ascii_case("effort")
                || id.eq_ignore_ascii_case("thought_level")
                || id.eq_ignore_ascii_case("reasoning_effort")
            {
                let current = option
                    .get("currentValue")
                    .and_then(Value::as_str)
                    .and_then(|v| Key::parse(v).ok());
                if current.is_some() {
                    selected_effort = current;
                }
                if let Some(choices) = option.get("options").and_then(Value::as_array) {
                    for choice in choices {
                        let value = choice
                            .get("value")
                            .and_then(Value::as_str)
                            .or_else(|| choice.get("id").and_then(Value::as_str))
                            .unwrap_or("");
                        let label = choice
                            .get("name")
                            .and_then(Value::as_str)
                            .or_else(|| choice.get("label").and_then(Value::as_str))
                            .unwrap_or(value);
                        if let Ok(id) = Key::parse(value) {
                            shared_efforts.push(OptionItem {
                                id,
                                label: label.to_owned(),
                            });
                        }
                    }
                }
            }
        }
    }
    for model in available {
        let raw_id = model
            .get("modelId")
            .and_then(Value::as_str)
            .or_else(|| model.get("id").and_then(Value::as_str))
            .unwrap_or("");
        let Ok(id) = Key::parse(raw_id) else {
            continue;
        };
        let label = model
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| model.get("displayName").and_then(Value::as_str))
            .unwrap_or(raw_id)
            .to_owned();
        let mut efforts = Vec::new();
        if let Some(effort_array) = model
            .get("efforts")
            .and_then(Value::as_array)
            .or_else(|| model.get("supportEfforts").and_then(Value::as_array))
        {
            for effort in effort_array {
                let value = effort
                    .as_str()
                    .or_else(|| effort.get("id").and_then(Value::as_str))
                    .or_else(|| effort.get("value").and_then(Value::as_str))
                    .unwrap_or("");
                if let Ok(key) = Key::parse(value) {
                    efforts.push(OptionItem {
                        id: key,
                        label: value.to_owned(),
                    });
                }
            }
        }
        if efforts.is_empty() && model.get("supportsEffort").and_then(Value::as_bool) != Some(false)
        {
            efforts = shared_efforts.clone();
        }
        let default_effort = model
            .get("defaultEffort")
            .and_then(Value::as_str)
            .and_then(|v| Key::parse(v).ok());
        models.push(ModelOption {
            id,
            label,
            default_effort,
            efforts,
        });
    }
    if let Some(current) = models_value
        .and_then(|m| m.get("currentModelId"))
        .and_then(Value::as_str)
    {
        selected_model = Key::parse(current).ok();
    }
    if let Some(model_id) = &selected_model {
        if let Some(model) = models.iter().find(|m| &m.id == model_id) {
            if model.efforts.is_empty() {
                selected_effort = None;
            }
        }
    }
    (models, selected_model, selected_effort)
}

fn bind_binding(task_id: TaskId, preset: &Preset, session: &str) -> Result<Binding, Error> {
    let session_id = OpaqueId::new(session)
        .map_err(|_| Error::SetupFailed("the ACP agent returned an invalid session id".into()))?;
    let session_key = OpaqueId::new(format!("{}:{}", preset.adapter, session))
        .map_err(|_| Error::SetupFailed("the ACP agent returned an invalid session id".into()))?;
    Ok(Binding {
        task_id,
        adapter: preset.adapter.clone(),
        transport: Transport::Acp,
        executable: preset.executable.clone(),
        args: preset.args.clone(),
        version: "acp-1".into(),
        account: None,
        session_id: Some(session_id),
        session_key: Some(session_key),
    })
}

struct ReceiverIter(mpsc::Receiver<Observation>);
impl Iterator for ReceiverIter {
    type Item = Observation;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.recv().ok()
    }
}

struct AcpHandle {
    stdin: Arc<Mutex<ChildStdin>>,
    child: Arc<Mutex<Option<Child>>>,
    receiver: Mutex<Option<mpsc::Receiver<Observation>>>,
    sender: mpsc::Sender<Observation>,
    next_id: AtomicI64,
    session_id: String,
    current_turn: Arc<Mutex<Option<TurnId>>>,
    pending_prompt: Arc<Mutex<Option<(i64, TurnId)>>>,
    pending_permissions: Arc<Mutex<HashMap<Key, Value>>>,
}
impl AgentHandle for AcpHandle {
    fn deliver(&self, turn: &Turn, prompt: &str) -> Result<Delivery, Error> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        {
            if let Ok(mut current) = self.current_turn.lock() {
                *current = Some(turn.id);
            }
            if let Ok(mut pending) = self.pending_prompt.lock() {
                *pending = Some((id, turn.id));
            }
        }
        let value = json!({"jsonrpc":"2.0","id":id,"method":"session/prompt","params":{"sessionId":self.session_id,"prompt":[{"type":"text","text":prompt}]}});
        match write_json(&self.stdin, &value) {
            Ok(()) => Ok(Delivery::Sent),
            Err(_) => {
                if let Ok(mut pending) = self.pending_prompt.lock() {
                    let _ = pending.take();
                }
                Ok(Delivery::Uncertain)
            }
        }
    }
    fn observations(&self) -> Box<dyn Iterator<Item = Observation> + Send> {
        match self.receiver.lock().unwrap().take() {
            Some(rx) => Box::new(ReceiverIter(rx)),
            None => Box::new(std::iter::empty()),
        }
    }
    fn cancel(&self, _turn_id: TurnId) -> ControlResult {
        let mut failed = false;
        if write_json(&self.stdin, &json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":self.session_id}})).is_err() { failed = true; }
        let pending = self
            .pending_permissions
            .lock()
            .map(|mut map| map.drain().collect::<Vec<_>>())
            .unwrap_or_default();
        for (key, request_id) in pending {
            if write_json(&self.stdin, &json!({"jsonrpc":"2.0","id":request_id,"result":{"outcome":{"outcome":"cancelled"}}})).is_err() { failed = true; }
            let _ = self.sender.send(Observation::RequestResolved {
                key,
                resolution: RequestResolution::Cancelled,
            });
        }
        if failed {
            ControlResult::ContactLost
        } else {
            ControlResult::Requested
        }
    }
    fn close(&self) {
        if let Ok(mut child) = self.child.lock() {
            if let Some(mut child) = child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

impl Adapter for AcpAdapter {
    fn key(&self) -> &str {
        self.key
    }
    fn probe(
        &self,
        _preset: &Preset,
        _dir: &Path,
        _binding: Option<&Binding>,
    ) -> Result<Capabilities, Error> {
        Ok(Capabilities {
            adapter: Key::parse(self.key).unwrap(),
            transport: Transport::Acp,
            models: Vec::new(),
            default_model: None,
            efforts: Vec::new(),
            policy: PolicyInfo::unknown(),
            supports_resume: true,
            existing_session_only: true,
            supports_usage: true,
            supports_usage_cost: true,
        })
    }
    fn connect(
        &self,
        target: ConnectTarget,
        _selection: &Selection,
        _caps: &Capabilities,
    ) -> Result<ConnectResult, Error> {
        let preset = target.preset().clone();
        let dir = target.dir().to_path_buf();
        let resume = target.binding().cloned();
        let mut command = Command::new(&preset.executable);
        command
            .args(&preset.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Error::BinaryMissing(preset.executable.display().to_string())
            } else {
                Error::SetupFailed("the ACP process could not be started".into())
            }
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::SetupFailed("ACP stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::SetupFailed("ACP stdout unavailable".into()))?;
        let stderr = child.stderr.take();
        let child = Arc::new(Mutex::new(Some(child)));
        let setup_done = Arc::new(AtomicBool::new(false));
        {
            let child = child.clone();
            let setup_done = setup_done.clone();
            std::thread::spawn(move || {
                let steps = SETUP_TIMEOUT.as_millis() / 50;
                for _ in 0..steps {
                    if setup_done.load(Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                if !setup_done.load(Ordering::SeqCst) {
                    stop_child(&child);
                }
            });
        }
        let (tx, rx) = mpsc::channel();
        if let Some(stderr) = stderr {
            let diagnostics = tx.clone();
            std::thread::spawn(move || {
                let mut sanitizer = StreamSanitizer::new();
                let mut reader = stderr;
                let mut buffer = [0u8; 4096];
                loop {
                    match reader.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(count) => {
                            for line in sanitizer.push(&buffer[..count]) {
                                if !line.text.is_empty() {
                                    let _ = diagnostics.send(Observation::Diagnostic {
                                        text: sanitize_summary(&format!("[stderr] {}", line.text))
                                            .text,
                                        truncated: line.truncated || line.malformed,
                                    });
                                }
                            }
                        }
                    }
                }
            });
        }
        let mut reader = BufReader::new(stdout);
        let stdin_arc = Arc::new(Mutex::new(stdin));
        let init = request(
            &stdin_arc,
            &mut reader,
            1,
            "initialize",
            json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}),
        );
        if let Err(error) = init {
            setup_done.store(true, Ordering::SeqCst);
            stop_child(&child);
            return Err(error);
        }
        let session_result = if let Some(binding) = &resume {
            let session = binding
                .session_id
                .as_ref()
                .map(OpaqueId::as_str)
                .ok_or_else(|| Error::ResumeUnavailable("the binding has no session id".into()))?;
            request(
                &stdin_arc,
                &mut reader,
                2,
                "session/resume",
                json!({"sessionId":session,"cwd":dir.to_string_lossy(),"mcpServers":[]}),
            )
        } else {
            request(
                &stdin_arc,
                &mut reader,
                2,
                "session/new",
                json!({"cwd":dir.to_string_lossy(),"mcpServers":[]}),
            )
        };
        let session_result = match session_result {
            Ok(value) => value,
            Err(error) => {
                setup_done.store(true, Ordering::SeqCst);
                stop_child(&child);
                return if resume.is_some() {
                    Err(Error::ResumeUnavailable(format!(
                        "the exact session could not be resumed: {error}"
                    )))
                } else {
                    Err(error)
                };
            }
        };
        let Some(session_id) = session_result
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|id| OpaqueId::new((*id).to_owned()).is_ok())
            .map(str::to_owned)
        else {
            setup_done.store(true, Ordering::SeqCst);
            stop_child(&child);
            return Err(Error::SetupFailed(
                "the ACP agent did not return a valid session id".into(),
            ));
        };
        if let Some(binding) = &resume {
            if binding.session_id.as_ref().map(OpaqueId::as_str) != Some(session_id.as_str()) {
                setup_done.store(true, Ordering::SeqCst);
                stop_child(&child);
                return Err(Error::ResumeUnavailable(
                    "the resumed session did not match the recorded id".into(),
                ));
            }
        }
        let (models, selected_model, selected_effort) = parse_models(&session_result);
        let task_id = resume.as_ref().map(|b| b.task_id).unwrap_or(TaskId(1));
        let mut binding = match resume {
            Some(binding) => binding,
            None => match bind_binding(task_id, &preset, &session_id) {
                Ok(binding) => binding,
                Err(error) => {
                    setup_done.store(true, Ordering::SeqCst);
                    stop_child(&child);
                    return Err(error);
                }
            },
        };
        binding.task_id = task_id;
        let session_key = binding
            .session_key
            .as_ref()
            .map(OpaqueId::as_str)
            .unwrap_or("")
            .to_owned();
        let current_turn = Arc::new(Mutex::new(None::<TurnId>));
        let pending_prompt = Arc::new(Mutex::new(None::<(i64, TurnId)>));
        let pending_permissions = Arc::new(Mutex::new(HashMap::new()));
        let terminal_sent = Arc::new(AtomicBool::new(false));
        setup_done.store(true, Ordering::SeqCst);
        {
            let tx = tx.clone();
            let session_id = session_id.clone();
            let session_key = session_key.clone();
            let current_turn = current_turn.clone();
            let pending_prompt = pending_prompt.clone();
            let pending_permissions = pending_permissions.clone();
            let terminal_sent = terminal_sent.clone();
            let stdin_for_reader = stdin_arc.clone();
            let source_key = Key::parse(self.key).unwrap();
            std::thread::spawn(move || {
                let _ = tx.send(Observation::ReplayBoundary);
                let mut usage_seq = 0i64;
                loop {
                    match read_frame(&mut reader) {
                        Err(_) => {
                            if !terminal_sent.load(Ordering::SeqCst) {
                                let _ = tx.send(Observation::ContactLost {
                                    reason: "ACP output stream could not be read".into(),
                                });
                            }
                            break;
                        }
                        Ok(None) => {
                            if !terminal_sent.load(Ordering::SeqCst) {
                                let _ = tx.send(Observation::ContactLost {
                                    reason: "ACP process closed its output stream".into(),
                                });
                            }
                            break;
                        }
                        Ok(Some(Frame::Oversized)) => {
                            let _ = tx.send(Observation::Malformed {
                                text: "ACP frame exceeded the 1 MiB limit".into(),
                            });
                        }
                        Ok(Some(Frame::Line(bytes))) => {
                            let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                                let _ = tx.send(Observation::Malformed {
                                    text: format!("invalid ACP JSON frame ({} bytes)", bytes.len()),
                                });
                                continue;
                            };
                            if let Some(method) = value.get("method").and_then(Value::as_str) {
                                if let Some(request_id) = value.get("id") {
                                    if method == "session/request_permission" {
                                        let key_text = format!("perm-{}", id_string(request_id));
                                        if let Ok(key) = Key::parse(key_text) {
                                            let reason = value
                                                .pointer("/params/toolCall/title")
                                                .and_then(Value::as_str)
                                                .or_else(|| {
                                                    value
                                                        .pointer("/params/toolCall/kind")
                                                        .and_then(Value::as_str)
                                                })
                                                .unwrap_or(
                                                    "The agent needs permission to use a tool",
                                                );
                                            let reason = sanitize_summary(reason).text;
                                            if let Ok(mut map) = pending_permissions.lock() {
                                                map.insert(key.clone(), request_id.clone());
                                            }
                                            let _ = tx.send(Observation::PermissionRequest {
                                                key,
                                                kind: RequestKind::Permission,
                                                reason,
                                            });
                                        }
                                    } else {
                                        let _ = write_json(
                                            &stdin_for_reader,
                                            &json!({"jsonrpc":"2.0","id":request_id,"error":{"code":-32601,"message":"Ponya does not provide this client capability"}}),
                                        );
                                    }
                                    continue;
                                }
                                if method == "session/update" {
                                    let update = value
                                        .pointer("/params/update")
                                        .cloned()
                                        .unwrap_or(Value::Null);
                                    match update
                                        .get("sessionUpdate")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                    {
                                        "agent_message_chunk" => {
                                            if let Some(text) = update
                                                .pointer("/content/text")
                                                .and_then(Value::as_str)
                                            {
                                                if !text.is_empty() {
                                                    let _ = tx.send(Observation::Output {
                                                        source: Source::Acp,
                                                        text: text.to_owned(),
                                                    });
                                                }
                                            }
                                        }
                                        "agent_thought_chunk" => {
                                            let _ = tx.send(Observation::Activity {
                                                text: "Thinking".into(),
                                            });
                                        }
                                        "tool_call" | "tool_call_update" => {
                                            let name = update
                                                .get("title")
                                                .and_then(Value::as_str)
                                                .or_else(|| {
                                                    update.get("toolCallId").and_then(Value::as_str)
                                                })
                                                .unwrap_or("Tool call");
                                            let status = update
                                                .get("status")
                                                .and_then(Value::as_str)
                                                .unwrap_or("running");
                                            let tool_name = sanitize_tool_name(name).text;
                                            let lower_status = status.to_lowercase();
                                            if lower_status.contains("fail")
                                                || lower_status.contains("denied")
                                                || lower_status.contains("reject")
                                            {
                                                let _ = tx.send(Observation::Denial {
                                                    tool: Some(tool_name.clone()),
                                                    reason: format!(
                                                        "Tool call finished with status {status}"
                                                    ),
                                                });
                                            }
                                            let _ = tx.send(Observation::Tool {
                                                name: tool_name,
                                                text: status.to_owned(),
                                            });
                                        }
                                        "usage_update" => {
                                            usage_seq += 1;
                                            let Ok(context_id) =
                                                OpaqueId::new(format!("context-{session_id}"))
                                            else {
                                                continue;
                                            };
                                            if let Some(used) = update
                                                .get("used")
                                                .and_then(Value::as_u64)
                                                .and_then(|v| Decimal::parse(v.to_string()).ok())
                                            {
                                                let _ = tx.send(Observation::Usage(UsageSample {
                                                    scope: UsageScope::Context,
                                                    scope_id: context_id.clone(),
                                                    metric: Metric::Used,
                                                    unit: Key::parse("tokens").unwrap(),
                                                    basis: Basis::Reported,
                                                    source: source_key.clone(),
                                                    amount: used,
                                                    observed_seq: usage_seq,
                                                    partial: false,
                                                }));
                                            }
                                            if let Some(size) = update
                                                .get("size")
                                                .and_then(Value::as_u64)
                                                .and_then(|v| Decimal::parse(v.to_string()).ok())
                                            {
                                                let _ = tx.send(Observation::Usage(UsageSample {
                                                    scope: UsageScope::Context,
                                                    scope_id: context_id,
                                                    metric: Metric::Capacity,
                                                    unit: Key::parse("tokens").unwrap(),
                                                    basis: Basis::Reported,
                                                    source: source_key.clone(),
                                                    amount: size,
                                                    observed_seq: usage_seq,
                                                    partial: false,
                                                }));
                                            }
                                            if let Some(cost) = update.get("cost") {
                                                let amount = cost
                                                    .get("amount")
                                                    .and_then(|v| {
                                                        v.as_str().map(str::to_owned).or_else(
                                                            || v.as_f64().map(|f| f.to_string()),
                                                        )
                                                    })
                                                    .unwrap_or_default();
                                                let currency = cost
                                                    .get("currency")
                                                    .and_then(Value::as_str)
                                                    .unwrap_or("USD");
                                                if let (Ok(amount), Ok(unit), Ok(scope_id)) = (
                                                    Decimal::parse(amount),
                                                    Key::parse(currency),
                                                    OpaqueId::new(session_key.clone()),
                                                ) {
                                                    let _ =
                                                        tx.send(Observation::Usage(UsageSample {
                                                            scope: UsageScope::SessionWithChildren,
                                                            scope_id,
                                                            metric: Metric::Cost,
                                                            unit,
                                                            basis: Basis::Reported,
                                                            source: source_key.clone(),
                                                            amount,
                                                            observed_seq: usage_seq,
                                                            partial: false,
                                                        }));
                                                }
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                continue;
                            }
                            if let Some(response_id) = value.get("id") {
                                let pending = pending_prompt.lock().ok().and_then(|map| *map);
                                let Some((prompt_id, turn_id)) = pending else {
                                    continue;
                                };
                                if !rpc_id_matches(response_id, prompt_id) {
                                    continue;
                                }
                                if let Ok(mut map) = pending_prompt.lock() {
                                    let _ = map.take();
                                }
                                if let Ok(mut current) = current_turn.lock() {
                                    *current = Some(turn_id);
                                }
                                if let Some(error) = value.get("error") {
                                    let reason = sanitize_summary(
                                        error
                                            .get("message")
                                            .and_then(Value::as_str)
                                            .unwrap_or("ACP prompt failed"),
                                    )
                                    .text;
                                    terminal_sent.store(true, Ordering::SeqCst);
                                    let _ = tx.send(Observation::Terminal {
                                        state: TurnState::Failed,
                                        text: None,
                                        reason: Some(reason),
                                    });
                                    continue;
                                }
                                let result = value.get("result").cloned().unwrap_or(Value::Null);
                                if let Some(tokens) = result
                                    .pointer("/usage/totalTokens")
                                    .and_then(Value::as_u64)
                                    .and_then(|v| Decimal::parse(v.to_string()).ok())
                                {
                                    if let Ok(scope_id) = OpaqueId::new(turn_id.get().to_string()) {
                                        usage_seq += 1;
                                        let _ = tx.send(Observation::Usage(UsageSample {
                                            scope: UsageScope::Turn,
                                            scope_id,
                                            metric: Metric::Tokens,
                                            unit: Key::parse("tokens").unwrap(),
                                            basis: Basis::Reported,
                                            source: source_key.clone(),
                                            amount: tokens,
                                            observed_seq: usage_seq,
                                            partial: false,
                                        }));
                                    }
                                }
                                let stop_reason = result.get("stopReason").and_then(Value::as_str);
                                let (state, reason) = match stop_reason {
                                    Some("end_turn")
                                    | Some("max_tokens")
                                    | Some("max_turn_requests") => (TurnState::Completed, None),
                                    Some("cancelled") => (TurnState::Killed, None),
                                    Some("refusal") => (
                                        TurnState::Failed,
                                        Some("Agent refused the request".into()),
                                    ),
                                    Some(other) => (
                                        TurnState::Failed,
                                        Some(format!("ACP stop reason: {other}")),
                                    ),
                                    None => (
                                        TurnState::Interrupted,
                                        Some("ACP returned no final evidence".into()),
                                    ),
                                };
                                terminal_sent.store(true, Ordering::SeqCst);
                                let _ = tx.send(Observation::Terminal {
                                    state,
                                    text: None,
                                    reason,
                                });
                            }
                        }
                    }
                }
            });
        }
        let handle = Arc::new(AcpHandle {
            stdin: stdin_arc,
            child,
            receiver: Mutex::new(Some(rx)),
            sender: tx,
            next_id: AtomicI64::new(3),
            session_id,
            current_turn,
            pending_prompt,
            pending_permissions,
        });
        let _ = models;
        Ok(ConnectResult {
            handle,
            binding,
            selected_model,
            selected_effort,
        })
    }
    fn deliver(
        &self,
        handle: &Arc<dyn AgentHandle>,
        turn: &Turn,
        prompt: &str,
    ) -> Result<Delivery, Error> {
        handle.deliver(turn, prompt)
    }
    fn observe(
        &self,
        handle: Arc<dyn AgentHandle>,
    ) -> Box<dyn Iterator<Item = Observation> + Send> {
        handle.observations()
    }
    fn cancel(&self, handle: &Arc<dyn AgentHandle>, turn: &Turn) -> ControlResult {
        handle.cancel(turn.id)
    }
    fn check(&self, _preset: &Preset, binding: &Binding, dir: &Path, _turn: &Turn) -> CheckResult {
        // A read-only identity probe: launch the resolved binary, initialize,
        // try the exact session resume in the original workspace, then
        // terminate. No prompt or permission answer is ever sent. Without an
        // ACP query for in-flight turn state, a successful resume cannot prove
        // whether the stored turn is live or ended, so the result stays
        // inconclusive and the turn remains `unknown`.
        let Ok(mut child) = Command::new(&binding.executable)
            .args(&binding.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return CheckResult::Inconclusive;
        };
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return CheckResult::Inconclusive;
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return CheckResult::Inconclusive;
        };
        let child = Arc::new(Mutex::new(Some(child)));
        let done = Arc::new(AtomicBool::new(false));
        {
            let child = child.clone();
            let done = done.clone();
            std::thread::spawn(move || {
                let steps = SETUP_TIMEOUT.as_millis() / 50;
                for _ in 0..steps {
                    if done.load(Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                if !done.load(Ordering::SeqCst) {
                    stop_child(&child);
                }
            });
        }
        let stdin = Arc::new(Mutex::new(stdin));
        let mut reader = BufReader::new(stdout);
        let mut result = CheckResult::Inconclusive;
        if let (Some(session), Ok(_)) = (
            binding.session_id.as_ref().map(OpaqueId::as_str),
            request(
                &stdin,
                &mut reader,
                1,
                "initialize",
                json!({"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}),
            ),
        ) {
            if request(
                &stdin,
                &mut reader,
                2,
                "session/resume",
                json!({"sessionId": session, "cwd": dir.to_string_lossy(), "mcpServers": []}),
            )
            .is_ok()
            {
                result = CheckResult::Inconclusive;
            }
        }
        done.store(true, Ordering::SeqCst);
        stop_child(&child);
        result
    }
}
