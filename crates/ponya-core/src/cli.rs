//! Explicit structured CLI adapter for one-shot presets. Resume is disabled
//! because these commands cannot guarantee an existing provider session.

use crate::adapter::{
    Adapter, AgentHandle, CheckResult, ConnectResult, ConnectTarget, ControlResult, Observation,
    UsageSample,
};
use crate::api::Error;
use crate::model::*;
use crate::sanitize::{sanitize_summary, StreamSanitizer, MAX_FRAME_BYTES};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

pub struct CliAdapter {
    key: &'static str,
    provider: &'static str,
}

impl CliAdapter {
    pub fn opencode() -> Arc<Self> {
        Arc::new(Self {
            key: "opencode-cli",
            provider: "opencode",
        })
    }
    pub fn agy() -> Arc<Self> {
        Arc::new(Self {
            key: "agy-cli",
            provider: "agy",
        })
    }
}

struct ReceiverIter(mpsc::Receiver<Observation>);
impl Iterator for ReceiverIter {
    type Item = Observation;
    fn next(&mut self) -> Option<Self::Item> {
        self.0.recv().ok()
    }
}

struct CliHandle {
    preset: Preset,
    dir: std::path::PathBuf,
    receiver: Mutex<Option<mpsc::Receiver<Observation>>>,
    sender: mpsc::Sender<Observation>,
    child: Arc<Mutex<Option<Child>>>,
    cancelled: Arc<AtomicBool>,
    provider: &'static str,
}

impl AgentHandle for CliHandle {
    fn deliver(&self, turn: &Turn, prompt: &str) -> Result<Delivery, Error> {
        let mut child = match Command::new(&self.preset.executable)
            .args(&self.preset.args)
            .current_dir(&self.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(_) => return Ok(Delivery::DefinitelyFailed),
        };
        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Delivery::DefinitelyFailed);
        };
        if stdin.write_all(prompt.as_bytes()).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Delivery::Uncertain);
        }
        drop(stdin);
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(Delivery::Uncertain);
        };
        let stderr = child.stderr.take();
        match self.child.lock() {
            Ok(mut slot) => *slot = Some(child),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(Delivery::Uncertain);
            }
        }
        let tx = self.sender.clone();
        let child_slot = self.child.clone();
        let cancelled = self.cancelled.clone();
        let provider = self.provider.to_owned();
        let turn_id = turn.id;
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
                                if line.text.is_empty() {
                                    continue;
                                }
                                let lower = line.text.to_lowercase();
                                if lower.contains("denied")
                                    || lower.contains("permission")
                                    || lower.contains("approval")
                                {
                                    let _ = diagnostics.send(Observation::Denial {
                                        tool: None,
                                        reason: sanitize_summary(&line.text).text,
                                    });
                                }
                                let _ = diagnostics.send(Observation::Diagnostic {
                                    text: sanitize_summary(&format!("[stderr] {}", line.text)).text,
                                    truncated: line.truncated || line.malformed,
                                });
                            }
                        }
                    }
                }
            });
        }
        std::thread::spawn(move || {
            let _ = tx.send(Observation::ReplayBoundary);
            let mut reader = BufReader::new(stdout);
            let mut final_text: Option<String> = None;
            let mut failed: Option<String> = None;
            let mut cancelled_by_result = false;
            let mut valid_result = false;
            let mut usage_seq = 0i64;
            loop {
                let mut bytes = Vec::new();
                match reader.read_until(b'\n', &mut bytes) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if bytes.len() > MAX_FRAME_BYTES {
                    let _ = tx.send(Observation::Malformed {
                        text: "CLI frame exceeded the 1 MiB limit".into(),
                    });
                    continue;
                }
                if bytes.iter().all(|b| b.is_ascii_whitespace()) {
                    continue;
                }
                let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
                    let _ = tx.send(Observation::Malformed {
                        text: format!("invalid structured CLI JSON frame ({} bytes)", bytes.len()),
                    });
                    continue;
                };
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                let text_of = |value: &Value| -> Option<String> {
                    value
                        .get("text")
                        .and_then(Value::as_str)
                        .or_else(|| value.pointer("/part/text").and_then(Value::as_str))
                        .or_else(|| value.pointer("/step_update/text").and_then(Value::as_str))
                        .or_else(|| value.get("delta").and_then(Value::as_str))
                        .or_else(|| value.get("message").and_then(Value::as_str))
                        .map(str::to_owned)
                };
                match kind {
                    "text" | "message" | "assistant" | "step_update" => {
                        if let Some(text) = text_of(&value) {
                            if !text.is_empty() {
                                let _ = tx.send(Observation::Output {
                                    source: Source::Stdout,
                                    text,
                                });
                            }
                        }
                    }
                    "tool" => {
                        let name = value
                            .get("name")
                            .and_then(Value::as_str)
                            .or_else(|| value.get("tool").and_then(Value::as_str))
                            .unwrap_or("Tool")
                            .to_owned();
                        let text = text_of(&value).unwrap_or_default();
                        let _ = tx.send(Observation::Tool { name, text });
                    }
                    "error" => {
                        let message = text_of(&value)
                            .unwrap_or_else(|| "structured CLI reported an error".into());
                        failed = Some(message);
                    }
                    "result" => {
                        valid_result = true;
                        let status = value
                            .get("status")
                            .and_then(Value::as_str)
                            .or_else(|| value.get("subtype").and_then(Value::as_str))
                            .unwrap_or("success")
                            .to_lowercase();
                        let result_text = text_of(&value)
                            .or_else(|| {
                                value
                                    .pointer("/result/text")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            })
                            .or_else(|| {
                                value
                                    .get("result")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            });
                        if status.contains("error") || status.contains("fail") {
                            failed = Some(
                                result_text
                                    .unwrap_or_else(|| "structured CLI reported failure".into()),
                            );
                        } else if status.contains("cancel") {
                            cancelled_by_result = true;
                        } else {
                            if status.contains("wait") || status.contains("pending") {
                                let _ = tx.send(Observation::Limitation {
                                    text: format!(
                                        "Unresolved input: {}",
                                        result_text
                                            .clone()
                                            .unwrap_or_else(|| "the provider is waiting".into())
                                    ),
                                });
                            }
                            if let Some(text) = result_text {
                                if !text.trim().is_empty() {
                                    final_text = Some(text);
                                }
                            }
                        }
                        let usage = value
                            .get("usage")
                            .or_else(|| value.pointer("/result/usage"));
                        if let Some(usage) = usage {
                            let total = usage
                                .get("total_tokens")
                                .or_else(|| usage.get("totalTokens"))
                                .or_else(|| usage.get("tokens"))
                                .and_then(Value::as_u64);
                            if let Some(total) = total {
                                if let (Ok(amount), Ok(scope_id)) = (
                                    Decimal::parse(total.to_string()),
                                    OpaqueId::new(turn_id.get().to_string()),
                                ) {
                                    usage_seq += 1;
                                    let _ = tx.send(Observation::Usage(UsageSample {
                                        scope: UsageScope::Turn,
                                        scope_id,
                                        metric: Metric::Tokens,
                                        unit: Key::parse("tokens").unwrap(),
                                        basis: Basis::Reported,
                                        source: Key::parse(provider.as_str()).unwrap(),
                                        amount,
                                        observed_seq: usage_seq,
                                        partial: false,
                                    }));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            let status = {
                let mut guard = child_slot.lock().unwrap();
                match guard.take() {
                    Some(mut child) => child.wait().ok(),
                    None => None,
                }
            };
            if cancelled.load(Ordering::SeqCst) {
                let _ = tx.send(Observation::Terminal {
                    state: TurnState::Killed,
                    text: None,
                    reason: Some("Structured CLI process was cancelled".into()),
                });
            } else if let Some(reason) = failed {
                let _ = tx.send(Observation::Terminal {
                    state: TurnState::Failed,
                    text: None,
                    reason: Some(sanitize_summary(&reason).text),
                });
            } else if cancelled_by_result {
                let _ = tx.send(Observation::Terminal {
                    state: TurnState::Killed,
                    text: None,
                    reason: Some("Provider reported cancellation".into()),
                });
            } else if let Some(status) = status {
                if status.success() {
                    if valid_result {
                        let _ = tx.send(Observation::Terminal {
                            state: TurnState::Completed,
                            text: final_text,
                            reason: None,
                        });
                    } else {
                        let _ = tx.send(Observation::Terminal {
                            state: TurnState::Interrupted,
                            text: None,
                            reason: Some("CLI exited without a structured final result".into()),
                        });
                    }
                } else {
                    let reason = status
                        .code()
                        .map(|code| format!("CLI exited with status {code}"))
                        .unwrap_or_else(|| "CLI terminated by signal".into());
                    let _ = tx.send(Observation::Terminal {
                        state: TurnState::Failed,
                        text: None,
                        reason: Some(reason),
                    });
                }
            } else {
                let _ = tx.send(Observation::Terminal {
                    state: TurnState::Interrupted,
                    text: None,
                    reason: Some("CLI process could not be observed".into()),
                });
            }
        });
        Ok(Delivery::Sent)
    }
    fn observations(&self) -> Box<dyn Iterator<Item = Observation> + Send> {
        match self.receiver.lock().unwrap().take() {
            Some(rx) => Box::new(ReceiverIter(rx)),
            None => Box::new(std::iter::empty()),
        }
    }
    fn cancel(&self, _turn_id: TurnId) -> ControlResult {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut child) = self.child.lock() {
            if let Some(process) = child.as_mut() {
                let _ = process.kill();
                return ControlResult::Requested;
            }
        }
        ControlResult::OwnershipUnknown
    }
    fn close(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut child) = self.child.lock() {
            if let Some(process) = child.as_mut() {
                let _ = process.kill();
                let _ = process.wait();
            }
            *child = None;
        }
    }
}

impl Adapter for CliAdapter {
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
            transport: Transport::StructuredCli,
            models: Vec::new(),
            default_model: None,
            efforts: Vec::new(),
            policy: PolicyInfo::unknown(),
            supports_resume: false,
            existing_session_only: false,
            supports_usage: true,
            supports_usage_cost: false,
        })
    }
    fn connect(
        &self,
        target: ConnectTarget,
        _selection: &Selection,
        _caps: &Capabilities,
    ) -> Result<ConnectResult, Error> {
        let preset = match &target {
            ConnectTarget::New { preset, .. } => preset.clone(),
            ConnectTarget::Resume { .. } => {
                return Err(Error::ResumeUnavailable(
                    "structured CLI cannot guarantee an existing provider session".into(),
                ))
            }
        };
        let dir = target.dir().to_path_buf();
        let task_id = target.binding().map(|b| b.task_id).unwrap_or(TaskId(1));
        let binding = Binding {
            task_id,
            adapter: Key::parse(self.key).unwrap(),
            transport: Transport::StructuredCli,
            executable: preset.executable.clone(),
            args: preset.args.clone(),
            version: "cli-1".into(),
            account: None,
            session_id: None,
            session_key: None,
        };
        let (sender, receiver) = mpsc::channel();
        let handle = Arc::new(CliHandle {
            preset,
            dir,
            receiver: Mutex::new(Some(receiver)),
            sender,
            child: Arc::new(Mutex::new(None)),
            cancelled: Arc::new(AtomicBool::new(false)),
            provider: self.provider,
        });
        Ok(ConnectResult {
            handle,
            binding,
            selected_model: None,
            selected_effort: None,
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
    fn check(
        &self,
        _preset: &Preset,
        _binding: &Binding,
        _dir: &Path,
        _turn: &Turn,
    ) -> CheckResult {
        CheckResult::Inconclusive
    }
}
