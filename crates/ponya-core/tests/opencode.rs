//! Ticket 21: OpenCode on the ACP adapter, using a versioned synthetic peer.

use ponya_core::acp::AcpAdapter;
use ponya_core::adapter::Adapter;
use ponya_core::api::Target;
use ponya_core::model::*;
use ponya_core::{Core, ManualClock};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

const PEER: &str = r#"#!/usr/bin/env python3
import sys, json
log_path = sys.argv[1]
sid = "oc-session"
def log(x):
    with open(log_path, "a") as f: f.write(json.dumps(x) + "\n")
def send(obj):
    print(json.dumps(obj), flush=True); log({"out": obj})
def result(rid):
    return {"sessionId": sid, "models": {"currentModelId": "openai/group/model-a", "availableModels": [
        {"modelId":"openai/group/model-a","name":"Model A","supportsEffort":True},
        {"modelId":"openai/model-b","name":"Model B","supportsEffort":False}]},
        "configOptions": [{"id":"effort","name":"Reasoning effort","currentValue":"high","options":[{"value":"high","name":"High"},{"value":"low","name":"Low"}]}]}
for line in sys.stdin:
    msg = json.loads(line); log({"in": msg})
    method = msg.get("method"); rid = msg.get("id"); params = msg.get("params") or {}
    if method == "initialize": send({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":True}}})
    elif method == "session/new": send({"jsonrpc":"2.0","id":rid,"result":result(rid)})
    elif method == "session/resume":
        if params.get("sessionId") == sid: send({"jsonrpc":"2.0","id":rid,"result":result(rid)})
        else: send({"jsonrpc":"2.0","id":rid,"error":{"code":-32002,"message":"session not found"}})
    elif method == "session/prompt":
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"usage_update","used":12,"size":200,"cost":{"amount":"0.04","currency":"USD"}}}})
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"OpenCode result"}}}})
        send({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn","usage":{"totalTokens":200}}})
"#;
struct Temp {
    root: PathBuf,
    state: PathBuf,
    work: PathBuf,
    script: PathBuf,
    log: PathBuf,
}
impl Temp {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("ponya-opencode-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .unwrap();
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        let script = root.join("opencode_peer.py");
        fs::write(&script, PEER).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            state: root.join("state"),
            log: root.join("peer.log"),
            root,
            work,
            script,
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn preset(temp: &Temp) -> Preset {
    Preset {
        id: Key::parse("opencode").unwrap(),
        name: "OpenCode".into(),
        adapter: Key::parse("opencode").unwrap(),
        transport: Transport::Acp,
        executable: PathBuf::from("/usr/bin/python3"),
        args: vec![
            std::ffi::OsString::from(temp.script.to_string_lossy().as_ref()),
            std::ffi::OsString::from(temp.log.to_string_lossy().as_ref()),
        ],
        model: None,
        effort: None,
    }
}
fn wait_terminal(core: &Core, task: TaskId) -> Turn {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(detail) = core.inspect_sync(task) {
            if let Some(turn) = detail.turns.last() {
                if turn.state.is_terminal() {
                    return turn.clone();
                }
            }
        }
        if Instant::now() > deadline {
            panic!("timed out waiting for OpenCode peer");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn wire(temp: &Temp) -> Vec<serde_json::Value> {
    fs::read_to_string(&temp.log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

#[test]
fn opencode_peer_selects_grouped_model_effort_and_records_scoped_cost() {
    let temp = Temp::new();
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset(&temp)],
        vec![AcpAdapter::opencode() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(40_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let first = core
        .send_sync(
            Uuid::from_u128(1),
            Target::New {
                project: project.id,
                preset: Key::parse("opencode").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
            "Review checkout".into(),
        )
        .unwrap();
    let turn = wait_terminal(&core, first.task_id);
    assert_eq!(turn.state, TurnState::Completed);
    assert_eq!(
        turn.model.as_ref().map(Key::as_str),
        Some("openai/group/model-a")
    );
    assert_eq!(turn.effort.as_ref().map(Key::as_str), Some("high"));
    assert!(turn.policy.as_deref().unwrap_or("").contains("unverified"));
    assert_eq!(turn.final_text.as_deref(), Some("OpenCode result"));
    let detail = core.inspect_sync(first.task_id).unwrap();
    assert_eq!(detail.metrics.tokens, Some(200));
    assert_eq!(
        detail.metrics.cost, None,
        "session-with-children cost is not added to per-turn task cost"
    );
    let cost_row = detail
        .usage
        .iter()
        .find(|u| u.metric == Metric::Cost)
        .unwrap();
    assert_eq!(cost_row.scope, UsageScope::SessionWithChildren);
    assert_eq!(cost_row.unit.as_str(), "USD");
    assert_eq!(cost_row.amount.as_str(), "0.04");
    assert_eq!(cost_row.basis, Basis::Reported);
    assert!(detail.usage.iter().any(|u| u.scope == UsageScope::Context
        && u.metric == Metric::Used
        && u.amount.as_str() == "12"));
    assert!(detail.usage.iter().any(|u| u.scope == UsageScope::Context
        && u.metric == Metric::Capacity
        && u.amount.as_str() == "200"));
    assert!(detail.usage.iter().any(|u| u.scope == UsageScope::Turn
        && u.metric == Metric::Tokens
        && u.amount.as_str() == "200"));
    assert_eq!(
        detail
            .binding
            .as_ref()
            .unwrap()
            .session_key
            .as_ref()
            .unwrap()
            .as_str(),
        "opencode:oc-session"
    );

    let second = core
        .send_sync(
            Uuid::from_u128(2),
            Target::Resume {
                task: first.task_id,
                previous: first.turn_id,
            },
            Selection::default(),
            "Follow up".into(),
        )
        .unwrap();
    let resumed = wait_terminal(&core, first.task_id);
    assert_eq!(resumed.id, second.turn_id);
    assert_eq!(resumed.state, TurnState::Completed);
    let detail = core.inspect_sync(first.task_id).unwrap();
    assert_eq!(detail.turns.len(), 2);
    assert_eq!(
        detail
            .binding
            .as_ref()
            .unwrap()
            .session_id
            .as_ref()
            .unwrap()
            .as_str(),
        "oc-session"
    );
    let log = wire(&temp);
    let methods: Vec<&str> = log
        .iter()
        .filter_map(|entry| entry.pointer("/in/method").and_then(|v| v.as_str()))
        .collect();
    assert_eq!(methods.iter().filter(|m| **m == "session/new").count(), 1);
    assert_eq!(
        methods.iter().filter(|m| **m == "session/resume").count(),
        1
    );
    assert_eq!(
        methods.iter().filter(|m| **m == "session/prompt").count(),
        2
    );
    assert!(log
        .iter()
        .filter(|e| e.pointer("/in/method") == Some(&serde_json::json!("session/prompt")))
        .all(|e| e
            .pointer("/in/params/prompt/0/text")
            .and_then(|v| v.as_str())
            .is_some()));
}

#[test]
fn opencode_and_agy_are_registered_by_default_without_diagnostics() {
    let temp = Temp::new();
    let core = Core::open_sync_with_config(&temp.root.join("state"), None).unwrap();
    let presets = core.presets_sync().unwrap();
    assert!(presets.presets.iter().any(|p| p.id == "opencode"));
    assert!(presets.presets.iter().any(|p| p.id == "agy"));
    assert!(
        presets.diagnostics.is_empty(),
        "both first-party ACP adapters are registered"
    );
}
