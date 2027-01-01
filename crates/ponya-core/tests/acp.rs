//! Ticket 20: ACP lifecycle over real stdio process boundaries with scripted peers.

use ponya_core::acp::AcpAdapter;
use ponya_core::adapter::Adapter;
use ponya_core::api::{Error, Target};
use ponya_core::model::*;
use ponya_core::{Core, ManualClock};
use rusqlite::Connection;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

const PEER: &str = r#"#!/usr/bin/env python3
import sys, json
log_path = sys.argv[1]
auth_mode = len(sys.argv) > 2 and sys.argv[2] == "auth"
session_id = "sess-1"
pending = None
def record(kind, value):
    with open(log_path, "a") as f: f.write(json.dumps({"kind": kind, "value": value}) + "\n")
def send(obj):
    print(json.dumps(obj), flush=True)
    record("out", obj)
for line in sys.stdin:
    try: msg = json.loads(line)
    except Exception:
        continue
    record("in", msg)
    if "method" in msg:
        method = msg["method"]; rid = msg.get("id"); params = msg.get("params") or {}
        if method == "initialize":
            if auth_mode:
                send({"jsonrpc":"2.0","id":rid,"error":{"code":-32000,"message":"login required"}})
            else:
                send({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":True}}})
        elif method == "session/new":
            send({"jsonrpc":"2.0","id":rid,"result":{"sessionId":session_id,"models":{"currentModelId":"m1","availableModels":[{"modelId":"m1","name":"Model One"}]}}})
        elif method == "session/resume":
            if params.get("sessionId") == session_id:
                send({"jsonrpc":"2.0","id":rid,"result":{"sessionId":session_id,"models":{"currentModelId":"m1","availableModels":[{"modelId":"m1","name":"Model One"}]}}})
            else:
                send({"jsonrpc":"2.0","id":rid,"error":{"code":-32002,"message":"session not found"}})
        elif method == "session/prompt":
            text = params["prompt"][0]["text"]
            if "permission" in text:
                pending = {"prompt": rid, "permission": 900}
                send({"jsonrpc":"2.0","id":900,"method":"session/request_permission","params":{"sessionId":session_id,"toolCall":{"toolCallId":"tool-1","title":"Run refund tests"},"options":[{"optionId":"allow","name":"Allow"},{"optionId":"deny","name":"Deny"}]}})
            else:
                if "malformed" in text:
                    print("{broken json line session-secret-ABCDEF", flush=True)
                    print("x" * (1024 * 1024 + 64), flush=True)
                send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session_id,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Working on it... "}}}})
                send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session_id,"update":{"sessionUpdate":"tool_call","toolCallId":"tool-1","title":"Read context","status":"in_progress"}}})
                send({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session_id,"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Done."}}}})
                send({"jsonrpc":"2.0","id":rid,"result":{"stopReason":"end_turn","usage":{"totalTokens":123}}})
        elif method == "session/cancel":
            # Wait for the client's cancelled permission outcome.
            pass
    elif ("result" in msg or "error" in msg) and pending is not None and msg.get("id") == pending["permission"]:
        record("permission_response", msg)
        send({"jsonrpc":"2.0","id":pending["prompt"],"result":{"stopReason":"cancelled"}})
        pending = None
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
        let root = std::env::temp_dir().join(format!("ponya-acp-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .unwrap();
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        let script = root.join("peer.py");
        fs::write(&script, PEER).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let state = root.join("state");
        let log = root.join("peer.log");
        Self {
            root,
            state,
            work,
            script,
            log,
        }
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn preset(temp: &Temp, auth: bool) -> Preset {
    let mut args = vec![
        temp.script.to_string_lossy().into_owned(),
        temp.log.to_string_lossy().into_owned(),
    ];
    if auth {
        args.push("auth".into());
    }
    Preset {
        id: Key::parse("opencode").unwrap(),
        name: "OpenCode ACP fixture".into(),
        adapter: Key::parse("opencode").unwrap(),
        transport: Transport::Acp,
        executable: PathBuf::from("/usr/bin/python3"),
        args: args.into_iter().map(Into::into).collect(),
        model: None,
        effort: None,
    }
}
fn setup(temp: &Temp, auth: bool) -> Core {
    let _ = fs::remove_file(&temp.log);
    Core::open_with_registry(
        &temp.state,
        vec![preset(temp, auth)],
        vec![AcpAdapter::opencode() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(30_000)),
    )
    .unwrap()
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
            panic!("timed out waiting for ACP terminal");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn wait_waiting(core: &Core, task: TaskId) -> Turn {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(detail) = core.inspect_sync(task) {
            if let Some(turn) = detail.turns.last() {
                if turn.state == TurnState::WaitingOnYou {
                    return turn.clone();
                }
            }
        }
        if Instant::now() > deadline {
            panic!("timed out waiting for pending ACP permission");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn wire_log(temp: &Temp) -> Vec<serde_json::Value> {
    fs::read_to_string(&temp.log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}
fn send_new(
    core: &Core,
    _temp: &Temp,
    project: ProjectId,
    prompt: &str,
    seed: u128,
) -> SendReceipt {
    core.send_sync(
        Uuid::from_u128(seed),
        Target::New {
            project,
            preset: Key::parse("opencode").unwrap(),
            dir: None,
            title: None,
        },
        Selection::default(),
        prompt.into(),
    )
    .unwrap()
}

#[test]
fn acp_new_session_streams_output_records_usage_and_ends_completed() {
    let temp = Temp::new();
    let core = setup(&temp, false);
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let receipt = send_new(&core, &temp, project.id, "Inspect the checkout totals", 1);
    assert_eq!(receipt.delivery, Delivery::Sent);
    let turn = wait_terminal(&core, receipt.task_id);
    assert_eq!(turn.state, TurnState::Completed);
    assert_eq!(turn.final_text.as_deref(), Some("Working on it... Done."));
    assert_eq!(
        turn.model.as_ref().map(Key::as_str),
        Some("m1"),
        "session models current id is recorded as the effective choice"
    );
    let detail = core.inspect_sync(receipt.task_id).unwrap();
    assert_eq!(
        detail
            .binding
            .as_ref()
            .unwrap()
            .session_id
            .as_ref()
            .unwrap()
            .as_str(),
        "sess-1"
    );
    assert_eq!(detail.metrics.tokens, Some(123));
    assert!(detail.turns[0].outcome.contains(&Evidence::Unverified));
    let events = core.history_sync(receipt.task_id, 0, 100).unwrap().events;
    assert!(events
        .iter()
        .any(|e| e.kind == EventKind::Tool && e.text.contains("Read context")));
    assert!(events
        .iter()
        .any(|e| e.kind == EventKind::Output && e.text.contains("Working on it")));
    assert_eq!(events.last().unwrap().text, "Turn finished");
    let wire = wire_log(&temp);
    let methods: Vec<&str> = wire
        .iter()
        .filter_map(|entry| entry.pointer("/value/method").and_then(|v| v.as_str()))
        .collect();
    assert_eq!(methods.iter().filter(|m| **m == "initialize").count(), 1);
    assert_eq!(methods.iter().filter(|m| **m == "session/new").count(), 1);
    assert_eq!(
        methods.iter().filter(|m| **m == "session/prompt").count(),
        1
    );
    let prompt = wire
        .iter()
        .find(|entry| entry.pointer("/value/method") == Some(&serde_json::json!("session/prompt")))
        .unwrap();
    assert_eq!(
        prompt.pointer("/value/params/cwd").and_then(|v| v.as_str()),
        None,
        "prompt does not carry a cwd; cwd is bound by session/new"
    );
    let new = wire
        .iter()
        .find(|entry| entry.pointer("/value/method") == Some(&serde_json::json!("session/new")))
        .unwrap();
    assert_eq!(
        new.pointer("/value/params/cwd").and_then(|v| v.as_str()),
        Some(
            fs::canonicalize(&temp.work)
                .unwrap()
                .to_string_lossy()
                .as_ref()
        )
    );
    assert_eq!(
        new.pointer("/value/params/mcpServers"),
        Some(&serde_json::json!([]))
    );
}

#[test]
fn acp_permission_wait_is_cancelled_only_on_user_stop_and_no_choice_is_sent() {
    let temp = Temp::new();
    let core = setup(&temp, false);
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let receipt = send_new(
        &core,
        &temp,
        project.id,
        "Run tests that need permission",
        2,
    );
    let waiting = wait_waiting(&core, receipt.task_id);
    assert_eq!(waiting.requests.len(), 1);
    assert!(waiting.requests[0].reason.contains("Run refund tests"));
    let before_stop = wire_log(&temp);
    assert!(
        before_stop
            .iter()
            .all(|entry| entry.get("kind") != Some(&serde_json::json!("permission_response"))),
        "Ponya sends no permission decision while waiting"
    );
    let stopping = core.stop_sync(receipt.task_id, receipt.turn_id).unwrap();
    assert!(
        matches!(stopping.state, TurnState::Stopping | TurnState::Killed),
        "a confirmed cancellation may win the race before Stop returns"
    );
    let terminal = wait_terminal(&core, receipt.task_id);
    assert_eq!(terminal.state, TurnState::Killed);
    let wire = wire_log(&temp);
    let responses: Vec<&serde_json::Value> = wire
        .iter()
        .filter(|entry| entry.get("kind") == Some(&serde_json::json!("permission_response")))
        .collect();
    assert_eq!(responses.len(), 1);
    let value = &responses[0]["value"];
    assert_eq!(
        value
            .pointer("/result/outcome/outcome")
            .and_then(|v| v.as_str()),
        Some("cancelled")
    );
    assert!(value.get("error").is_none());
    assert!(wire
        .iter()
        .any(|entry| entry.pointer("/value/method") == Some(&serde_json::json!("session/cancel"))));
    assert!(!wire
        .iter()
        .any(|entry| entry.to_string().contains("\"allow\"")
            && entry.get("kind") == Some(&serde_json::json!("permission_response"))));
}

#[test]
fn acp_malformed_and_oversized_frames_are_bounded_diagnostics() {
    let temp = Temp::new();
    let core = setup(&temp, false);
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let receipt = send_new(&core, &temp, project.id, "Emit malformed stdout", 3);
    let turn = wait_terminal(&core, receipt.task_id);
    assert_eq!(turn.state, TurnState::Completed);
    let events = core.history_sync(receipt.task_id, 0, 100).unwrap().events;
    let diagnostics: Vec<&Event> = events
        .iter()
        .filter(|e| e.kind == EventKind::Diagnostic && e.truncated)
        .collect();
    assert!(
        diagnostics.len() >= 2,
        "invalid JSON and >1 MiB frame are both noted"
    );
    assert!(diagnostics.iter().all(|e| e.text.len() < 4096));
    assert!(diagnostics
        .iter()
        .any(|e| e.text.contains("invalid ACP JSON") || e.text.contains("exceeded")));
    assert!(
        events
            .iter()
            .all(|e| !e.text.contains("session-secret-ABCDEF")
                && !e.text.contains("broken json line"))
    );
    assert!(events
        .iter()
        .any(|e| e.text.contains("invalid ACP JSON frame")));
}

#[test]
fn acp_resume_targets_exact_session_rejects_missing_and_has_no_prompt_fallback() {
    let temp = Temp::new();
    let core = setup(&temp, false);
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let first = send_new(&core, &temp, project.id, "First ACP message", 4);
    wait_terminal(&core, first.task_id);
    let second = core
        .send_sync(
            Uuid::from_u128(5),
            Target::Resume {
                task: first.task_id,
                previous: first.turn_id,
            },
            Selection::default(),
            "Second ACP message".into(),
        )
        .unwrap();
    let terminal = wait_terminal(&core, first.task_id);
    assert_eq!(terminal.id, second.turn_id);
    assert_eq!(terminal.state, TurnState::Completed);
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
        "sess-1"
    );
    let wire = wire_log(&temp);
    assert_eq!(
        wire.iter()
            .filter(
                |entry| entry.pointer("/value/method") == Some(&serde_json::json!("session/new"))
            )
            .count(),
        1,
        "resume never creates a replacement session"
    );
    let resume = wire
        .iter()
        .find(|entry| entry.pointer("/value/method") == Some(&serde_json::json!("session/resume")))
        .unwrap();
    assert_eq!(
        resume
            .pointer("/value/params/sessionId")
            .and_then(|v| v.as_str()),
        Some("sess-1")
    );

    // An unknown recorded session fails closed without sending the prompt.
    let conn = Connection::open(temp.state.join("history.sqlite")).unwrap();
    conn.execute("UPDATE bindings SET session_id = 'missing-session', session_key = 'opencode:missing-session' WHERE task_id = ?1", [first.task_id.get()]).unwrap();
    drop(conn);
    let prompts_before = wire
        .iter()
        .filter(|entry| {
            entry.pointer("/value/method") == Some(&serde_json::json!("session/prompt"))
        })
        .count();
    let error = core
        .send_sync(
            Uuid::from_u128(6),
            Target::Resume {
                task: first.task_id,
                previous: terminal.id,
            },
            Selection::default(),
            "Must not be sent".into(),
        )
        .unwrap_err();
    assert!(
        matches!(error, Error::ResumeUnavailable(_)),
        "unexpected {error:?}"
    );
    let wire = wire_log(&temp);
    assert_eq!(
        wire.iter()
            .filter(|entry| entry.pointer("/value/method")
                == Some(&serde_json::json!("session/prompt")))
            .count(),
        prompts_before
    );
    assert_eq!(core.inspect_sync(first.task_id).unwrap().turns.len(), 2);
}

#[test]
fn acp_authentication_failure_is_actionable_and_creates_no_task() {
    let temp = Temp::new();
    let core = setup(&temp, true);
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let error = core
        .send_sync(
            Uuid::from_u128(7),
            Target::New {
                project: project.id,
                preset: Key::parse("opencode").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
            "Needs sign-in".into(),
        )
        .unwrap_err();
    assert!(
        matches!(error, Error::SignInRequired(_)),
        "unexpected {error:?}"
    );
    assert!(core.overview_sync(None).unwrap().tasks.is_empty());
    let wire = wire_log(&temp);
    assert!(!wire
        .iter()
        .any(|entry| entry.pointer("/value/method") == Some(&serde_json::json!("session/prompt"))));
}

#[test]
fn acp_check_is_read_only_and_never_prompts() {
    let temp = Temp::new();
    let core = setup(&temp, false);
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let receipt = send_new(&core, &temp, project.id, "Seed a session", 8);
    wait_terminal(&core, receipt.task_id);
    let _ = fs::remove_file(&temp.log);
    // Call check directly with the same fixture preset/binding; no prompt may
    // appear in the wire log.
    let preset = preset(&temp, false);
    let binding = core.inspect_sync(receipt.task_id).unwrap().binding.unwrap();
    let turn = core.inspect_sync(receipt.task_id).unwrap().turns[0].clone();
    let result = AcpAdapter::opencode().check(&preset, &binding, &temp.work, &turn);
    assert!(matches!(
        result,
        ponya_core::adapter::CheckResult::Inconclusive
    ));
    let wire = wire_log(&temp);
    let resume = wire
        .iter()
        .find(|entry| entry.pointer("/value/method") == Some(&serde_json::json!("session/resume")))
        .expect("check attempts the exact session resume");
    assert_eq!(
        resume
            .pointer("/value/params/cwd")
            .and_then(serde_json::Value::as_str),
        Some(
            std::fs::canonicalize(&temp.work)
                .unwrap()
                .to_string_lossy()
                .as_ref()
        )
    );
    assert!(!wire
        .iter()
        .any(|entry| entry.pointer("/value/method") == Some(&serde_json::json!("session/prompt"))));
}
