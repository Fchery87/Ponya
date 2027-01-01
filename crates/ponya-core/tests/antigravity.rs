//! Ticket 22: Antigravity on the ACP adapter, using a versioned synthetic peer.

use ponya_core::acp::AcpAdapter;
use ponya_core::adapter::Adapter;
use ponya_core::api::{Error, Target};
use ponya_core::model::*;
use ponya_core::{Core, ManualClock};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

const PEER: &str = r#"#!/usr/bin/env python3
import sys, json
log = sys.argv[1]; sid = "agy-session"
def rec(x):
    with open(log, "a") as f: f.write(json.dumps(x) + "\n")
def send(x):
    print(json.dumps(x), flush=True); rec({"out": x})
def models():
    return {"sessionId": sid, "models": {"currentModelId": "gemini-3-pro", "availableModels": [
      {"modelId":"gemini-3-pro","name":"Gemini 3 Pro","supportsEffort":True},
      {"modelId":"gemini-3-flash","name":"Gemini 3 Flash","supportsEffort":False}]},
      "configOptions":[{"id":"thought_level","name":"Thinking level","currentValue":"high","options":[{"value":"high","name":"High"},{"value":"low","name":"Low"}]}]}
for line in sys.stdin:
    msg = json.loads(line); rec({"in": msg})
    m = msg.get("method"); rid = msg.get("id"); p = msg.get("params") or {}
    if m == "initialize": send({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":True}}})
    elif m == "session/new": send({"jsonrpc":"2.0","id":rid,"result":models()})
    elif m == "session/resume":
        if p.get("sessionId") == sid: send({"jsonrpc":"2.0","id":rid,"result":models()})
        else: send({"jsonrpc":"2.0","id":rid,"error":{"code":-32002,"message":"session not found"}})
    elif m == "session/prompt":
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"tool_call","toolCallId":"t1","title":"Run examples","status":"in_progress"}}})
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"tool_call_update","toolCallId":"t1","title":"Run examples","status":"failed"}}})
        send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sid,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Could not run the examples. I reviewed them instead."}}}})
        send({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn"}})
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
        let root = std::env::temp_dir().join(format!("ponya-agy-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .unwrap();
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        let script = root.join("agy_peer.py");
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
        id: Key::parse("agy").unwrap(),
        name: "Antigravity (AGY)".into(),
        adapter: Key::parse("agy").unwrap(),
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
            panic!("timed out waiting for AGY peer");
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
fn antigravity_thought_level_denial_and_missing_usage_are_preserved() {
    let temp = Temp::new();
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset(&temp)],
        vec![AcpAdapter::antigravity() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(50_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let receipt = core
        .send_sync(
            Uuid::from_u128(1),
            Target::New {
                project: project.id,
                preset: Key::parse("agy").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
            "Review the tax guide".into(),
        )
        .unwrap();
    let turn = wait_terminal(&core, receipt.task_id);
    assert_eq!(turn.state, TurnState::Completed);
    assert_eq!(turn.model.as_ref().map(Key::as_str), Some("gemini-3-pro"));
    assert_eq!(
        turn.effort.as_ref().map(Key::as_str),
        Some("high"),
        "thought_level is recorded as effort"
    );
    assert!(turn.policy.as_deref().unwrap_or("").contains("unverified"));
    assert!(turn
        .final_text
        .as_deref()
        .unwrap_or("")
        .contains("Could not run the examples"));
    assert!(
        turn.outcome.iter().any(
            |e| matches!(e, Evidence::Denial { tool: Some(tool), .. } if tool == "Run examples")
        ),
        "tool denial survives alongside the final response"
    );
    assert!(turn.outcome.contains(&Evidence::Unverified));
    let detail = core.inspect_sync(receipt.task_id).unwrap();
    assert_eq!(
        detail.metrics.tokens, None,
        "missing per-turn accounting is unavailable, not zero"
    );
    assert_eq!(detail.metrics.cost, None);
    assert!(detail.usage.is_empty());
    assert!(!detail.metrics.usage_complete);
    assert_eq!(
        detail
            .binding
            .as_ref()
            .unwrap()
            .session_id
            .as_ref()
            .unwrap()
            .as_str(),
        "agy-session"
    );

    // Exact resume works and never creates a replacement session; an unknown ID fails closed.
    let second = core
        .send_sync(
            Uuid::from_u128(2),
            Target::Resume {
                task: receipt.task_id,
                previous: receipt.turn_id,
            },
            Selection::default(),
            "Follow up on AGY".into(),
        )
        .unwrap();
    let resumed = wait_terminal(&core, receipt.task_id);
    assert_eq!(resumed.id, second.turn_id);
    assert_eq!(resumed.state, TurnState::Completed);
    let wire_log = wire(&temp);
    let methods: Vec<&str> = wire_log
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

    let temp2 = Temp::new();
    let core2 = Core::open_with_registry(
        &temp2.state,
        vec![preset(&temp2)],
        vec![AcpAdapter::antigravity() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(50_000)),
    )
    .unwrap();
    let project2 = core2
        .save_project_sync(None, "Store".into(), temp2.work.clone())
        .unwrap();
    let first2 = core2
        .send_sync(
            Uuid::from_u128(3),
            Target::New {
                project: project2.id,
                preset: Key::parse("agy").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
            "First".into(),
        )
        .unwrap();
    wait_terminal(&core2, first2.task_id);
    let conn = rusqlite::Connection::open(temp2.state.join("history.sqlite")).unwrap();
    conn.execute("UPDATE bindings SET session_id = 'unknown-agy', session_key = 'agy:unknown-agy' WHERE task_id = ?1", [first2.task_id.get()]).unwrap();
    drop(conn);
    let error = core2
        .send_sync(
            Uuid::from_u128(4),
            Target::Resume {
                task: first2.task_id,
                previous: first2.turn_id,
            },
            Selection::default(),
            "Must not send".into(),
        )
        .unwrap_err();
    assert!(matches!(error, Error::ResumeUnavailable(_)));
    let wire2 = wire(&temp2);
    assert_eq!(
        wire2
            .iter()
            .filter(|e| e.pointer("/in/method") == Some(&serde_json::json!("session/prompt")))
            .count(),
        1,
        "rejected resume must not prompt"
    );
}

#[test]
fn antigravity_and_opencode_are_both_registered_by_default() {
    let temp = Temp::new();
    let core = Core::open_sync_with_config(&temp.root.join("default-state"), None).unwrap();
    let presets = core.presets_sync().unwrap();
    assert!(presets.presets.iter().any(|p| p.id == "opencode"));
    assert!(presets.presets.iter().any(|p| p.id == "agy"));
    assert!(presets.diagnostics.is_empty());
    let _ = Path::new("/");
}
