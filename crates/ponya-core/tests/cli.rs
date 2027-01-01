//! Ticket 23: explicit one-shot structured CLI presets and terminal evidence.

use ponya_core::adapter::Adapter;
use ponya_core::api::{Error, Target};
use ponya_core::cli::CliAdapter;
use ponya_core::model::*;
use ponya_core::{Core, ManualClock};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

const SCRIPT: &str = r#"#!/usr/bin/env python3
import sys, json
mode = sys.argv[1]
sys.stdin.read()
def send(x):
    print(json.dumps(x), flush=True)
if mode == "ok":
    send({"type":"text","text":"Reviewing context"})
    send({"type":"tool","name":"Read","text":"src/lib.rs"})
    send({"type":"result","status":"success","text":"Final CLI result","usage":{"total_tokens":55}})
elif mode == "fail":
    send({"type":"result","status":"error","text":"structured provider failure"})
elif mode == "exitfail":
    print("fatal diagnostic", file=sys.stderr, flush=True)
    sys.exit(7)
elif mode == "malformed":
    print("{broken json line cli-secret-ABCDEF", flush=True)
elif mode == "waiting":
    send({"type":"result","status":"waiting","text":"needs approval for examples"})
elif mode == "softdeny":
    print("permission denied: run examples", file=sys.stderr, flush=True)
    send({"type":"result","status":"success","text":"Reviewed without running examples"})
elif mode == "hang":
    import time
    time.sleep(30)
"#;
struct Temp {
    root: PathBuf,
    state: PathBuf,
    work: PathBuf,
    script: PathBuf,
}
impl Temp {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("ponya-cli-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&root)
            .unwrap();
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        let script = root.join("structured_cli_peer.py");
        fs::write(&script, SCRIPT).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let state = root.join("state");
        Self {
            root,
            state,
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
fn preset(temp: &Temp, mode: &str) -> Preset {
    Preset {
        id: Key::parse("opencode-cli").unwrap(),
        name: "OpenCode structured CLI".into(),
        adapter: Key::parse("opencode-cli").unwrap(),
        transport: Transport::StructuredCli,
        executable: PathBuf::from("/usr/bin/python3"),
        args: vec![
            std::ffi::OsString::from(temp.script.to_string_lossy().as_ref()),
            std::ffi::OsString::from(mode),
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
            panic!("timed out waiting for CLI terminal state");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn run_mode(mode: &str) -> (Temp, Core, TaskId, Turn, Vec<Event>, TaskDetail) {
    let temp = Temp::new();
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset(&temp, mode)],
        vec![CliAdapter::opencode() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(60_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let receipt = core
        .send_sync(
            Uuid::from_u128(100 + mode.len() as u128),
            Target::New {
                project: project.id,
                preset: Key::parse("opencode-cli").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
            "Check the guide".into(),
        )
        .unwrap();
    let turn = wait_terminal(&core, receipt.task_id);
    let events = core.history_sync(receipt.task_id, 0, 100).unwrap().events;
    let detail = core.inspect_sync(receipt.task_id).unwrap();
    (temp, core, receipt.task_id, turn, events, detail)
}

#[test]
fn successful_structured_cli_run_retains_output_tool_usage_and_disables_resume() {
    let (_temp, core, task, turn, events, detail) = run_mode("ok");
    assert_eq!(turn.state, TurnState::Completed);
    assert_eq!(turn.final_text.as_deref(), Some("Final CLI result"));
    assert_eq!(
        detail.binding.as_ref().unwrap().transport,
        Transport::StructuredCli
    );
    assert!(detail.binding.as_ref().unwrap().session_id.is_none());
    assert_eq!(detail.metrics.tokens, Some(55));
    assert_eq!(detail.metrics.cost, None);
    assert!(turn
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::AgentClaim { text } if text.contains("Final CLI result"))));
    assert!(turn.outcome.contains(&Evidence::Unverified));
    assert!(events
        .iter()
        .any(|e| e.kind == EventKind::Output && e.text == "Reviewing context"));
    assert!(events
        .iter()
        .any(|e| e.kind == EventKind::Tool && e.text.contains("Read")));
    // This transport cannot guarantee existing-session-only resume, so resume is disabled before any process starts.
    let error = core
        .send_sync(
            Uuid::from_u128(999),
            Target::Resume {
                task,
                previous: turn.id,
            },
            Selection::default(),
            "more".into(),
        )
        .unwrap_err();
    assert!(
        matches!(error, Error::ResumeUnavailable(_)),
        "unexpected {error:?}"
    );
    assert_eq!(core.inspect_sync(task).unwrap().turns.len(), 1);
}

#[test]
fn structured_error_wins_over_exit_zero_and_nonzero_exit_is_failed() {
    let (_temp, _core, _task, turn, events, _) = run_mode("fail");
    assert_eq!(turn.state, TurnState::Failed);
    assert!(turn
        .failure
        .as_deref()
        .unwrap_or("")
        .contains("structured provider failure"));
    assert!(
        events
            .iter()
            .any(|e| e.kind == EventKind::Diagnostic
                && e.text.contains("structured provider failure"))
    );

    let (_temp2, _core2, _task2, exited, _events2, _) = run_mode("exitfail");
    assert_eq!(exited.state, TurnState::Failed);
    assert!(exited.failure.as_deref().unwrap_or("").contains("7"));
    assert!(exited.ended_at.is_some());
}

#[test]
fn exit_zero_with_unreadable_or_missing_result_never_implies_success() {
    let (_temp, _core, _task, turn, events, _) = run_mode("malformed");
    assert_eq!(turn.state, TurnState::Interrupted);
    assert_ne!(turn.state, TurnState::Completed);
    assert!(turn.outcome.contains(&Evidence::Unverified));
    assert!(events.iter().any(|e| e.kind == EventKind::Diagnostic
        && e.truncated
        && e.text.contains("invalid structured CLI JSON frame")));
    assert!(events
        .iter()
        .all(|e| !e.text.contains("cli-secret-ABCDEF") && !e.text.contains("broken json line")));
}

#[test]
fn terminal_waiting_result_records_unresolved_input_as_a_limitation() {
    let (_temp, _core, _task, turn, _events, detail) = run_mode("waiting");
    assert_eq!(turn.state, TurnState::Completed);
    assert!(turn
        .final_text
        .as_deref()
        .unwrap_or("")
        .contains("needs approval"));
    assert!(turn.outcome.iter().any(|e| matches!(e, Evidence::Limitation { text } if text.contains("Unresolved input") && text.contains("needs approval"))));
    assert_eq!(detail.metrics.tokens, None);
    assert_eq!(detail.metrics.cost, None);
    assert!(!detail.metrics.usage_complete);
}

#[test]
fn stderr_soft_denial_is_preserved_alongside_a_successful_exit_zero() {
    let (_temp, _core, _task, turn, events, _) = run_mode("softdeny");
    assert_eq!(turn.state, TurnState::Completed);
    assert!(turn
        .final_text
        .as_deref()
        .unwrap_or("")
        .contains("Reviewed without running"));
    assert!(turn.outcome.iter().any(|e| matches!(e, Evidence::Denial { reason, .. } if reason.to_lowercase().contains("permission denied"))));
    assert!(turn
        .outcome
        .iter()
        .any(|e| matches!(e, Evidence::AgentClaim { text } if text.contains("Reviewed without"))));
    assert!(turn.outcome.contains(&Evidence::Unverified));
    assert!(events
        .iter()
        .any(|e| e.kind == EventKind::Diagnostic && e.text.contains("[stderr]")));
}

#[test]
fn structured_cli_adapters_are_registered_for_explicit_presets() {
    let keys: Vec<String> = ponya_core::default_adapters()
        .iter()
        .map(|a| a.key().to_owned())
        .collect();
    for key in ["opencode", "agy", "opencode-cli", "agy-cli"] {
        assert!(keys.iter().any(|k| k == key), "missing adapter {key}");
    }
    let temp = Temp::new();
    let core = Core::open_sync_with_config(&temp.root.join("state"), None).unwrap();
    assert!(core.presets_sync().unwrap().diagnostics.is_empty());
}

#[test]
fn stopping_a_one_shot_cli_confirms_killed_and_leaves_other_work_alone() {
    let temp = Temp::new();
    let core = Core::open_with_registry(
        &temp.state,
        vec![preset(&temp, "hang")],
        vec![CliAdapter::opencode() as Arc<dyn Adapter>],
        Arc::new(ManualClock::new(70_000)),
    )
    .unwrap();
    let project = core
        .save_project_sync(None, "Store".into(), temp.work.clone())
        .unwrap();
    let receipt = core
        .send_sync(
            Uuid::from_u128(500),
            Target::New {
                project: project.id,
                preset: Key::parse("opencode-cli").unwrap(),
                dir: None,
                title: None,
            },
            Selection::default(),
            "Long running one-shot".into(),
        )
        .unwrap();
    // Wait for the child to be spawned before stopping it.
    std::thread::sleep(Duration::from_millis(80));
    let stopping = core.stop_sync(receipt.task_id, receipt.turn_id).unwrap();
    assert!(matches!(
        stopping.state,
        TurnState::Stopping | TurnState::Killed
    ));
    let turn = wait_terminal(&core, receipt.task_id);
    assert_eq!(turn.state, TurnState::Killed);
    assert!(turn.ended_at.is_some());
    assert_eq!(core.inspect_sync(receipt.task_id).unwrap().turns.len(), 1);
    // A second task in a fresh run is unaffected by the stopped one.
    let (_t2, _core2, _task2, other, _events, _) = run_mode("ok");
    assert_eq!(other.state, TurnState::Completed);
}
