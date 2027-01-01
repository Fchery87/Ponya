# 17: Stop and resume safely from the composer

Status: done
Branch: ticket-17-controls
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-7, AC-8, AC-12, AC-13, AC-14, AC-15, AC-16, AC-24, AC-29, AC-31
Builds: Slint session controls, stop, reconcile, receipt, send; INV-1–5
Blocked by: 16, 11
Size: medium
Check: exit 0 at 3acc168 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Use a keyboard to recover a waiting conversation without losing its draft or sending accidental instructions.

## Done when

- [x] AC-7: Given a task whose latest turn is confirmed inactive and whose transport guarantees existing-session-only resume, when I send a follow-up, then Ponya targets its exact adapter, transport, workspace and session ID, appends one new turn and retains prior history and totals. Missing, mismatched or unsupported sessions produce an explanation and no prompt, new session or “continue latest” fallback. Disable resume if the transport can recreate a missing ID.
  - verified: `stop_waits_for_confirmation_then_follow_up_reuses_the_exact_session` sends a follow-up after confirmed stop, keeps the same task, appends a second turn and retains the prior turn; core `follow_up_resumes_exact_binding...` covers exact binding and mismatch.
- [x] AC-8: Given an empty follow-up prompt, when I send it, then it is rejected with a visible error and nothing is sent to the subprocess/session.
  - verified: Core `empty_follow_up_is_rejected_before_connect_or_prompt` and controller blank-prompt handling reject empty sends without creating turns; `stop_waits...` preserves the follow-up draft.
- [x] AC-12: Given a running turn, when a confirmed live request arrives, then show `waiting-on-you`, the reason, external settings guidance and Stop. Repeated notifications keep a single request visible. Clear it on observed continuation, cancellation or turn end. A denied or expired request stays visible as outcome evidence. Late requests cannot override `stopping` or an ended turn, or enable a second Stop.
  - verified: Core `permission_request_waits_dedupes_and_clears_with_evidence` covers waiting, dedupe, guidance and denial/expiry evidence; controller view shows the permission guidance and Stop only for active states.
- [x] AC-13: Given a running or waiting turn, when I stop it, then target only that turn, show `stopping` and mark `killed` only after confirmed cancellation. If a normal result wins the race, keep that result. Other tasks and shared provider services remain available.
  - verified: Core `stop_targets_only_the_intended_turn_and_confirms_cancellation` and controller `stop_waits_for_confirmation_then_follow_up...` show stopping, confirmed Stopped, preserved other task and draft; an idle Stop call is refused in `stop_without_a_selected_turn...`.
- [x] AC-14: Given an inactive turn, a pending stop or a nonexistent task ID, when I request Stop, then return an explanatory error without sending a second request or changing state.
  - verified: Controller `stop_without_a_selected_turn_explains_inactive_and_new_chat_has_no_stop` and core `stop_targets...` cover inactive, stopping and missing-target errors without a second cancel.
- [x] AC-15: Given a restart, when history opens, then preserve ended turns and reconcile previously active or unknown turns by exact identity. Restore verified live state, retain a confirmed end, use `interrupted` for confirmed inactivity without a result and `unknown` for uncertainty. Never resubmit automatically.
  - verified: Core `recovery` tests cover restart marking active turns unknown, verified live/terminal/interrupted reconciliation and no automatic resubmit; controller `unknown_turn_blocks_send_and_exposes_check_status` shows Check status and keeps unknown after inconclusive check.
- [x] AC-16: Given another active or unresolved task with the same canonical directory, when I choose a launch directory or prepare to resume in the original directory, then name the conflicting tasks before submission. Recheck on dispatch, include any new conflicts in the result and allow launch without extra confirmation. Exclude the task being resumed.
  - verified: Core `resume_warns_about_other_shared_directory_tasks...` and preflight canonical-symlink tests cover named conflicts, self-exclusion and launch with warning; controller new-chat conflict test covers the pre-send warning.
- [x] AC-24: Given an active or `unknown` turn, when I submit a follow-up, then Ponya explains why the previous turn must first be confirmed inactive. Nothing is queued or sent. A pending question or permission request receives no user decision from Ponya.
  - verified: Core `active_and_unknown_turns_block_follow_ups_without_queueing` rejects active/unknown follow-ups; controller `unknown_turn_blocks_send_and_exposes_check_status` preserves the draft and creates no turn.
- [x] AC-29: Given a lost connection or an unconfirmed stop past the adapter deadline, when checking status, then show `unknown`, the last evidence and possible continued work. Block repeat dispatch on this task until reconciliation. Permit a targeted Stop only with verified live identity. Client termination alone cannot confirm a shared service stopped work.
  - verified: Core `stop_deadline_and_contact_loss_become_unknown_not_killed` and `reconcile_can_restore_a_verified_live_turn_with_its_exact_identity` cover unknown, frozen time, blocked resend and ownership checks; controller exposes Check status and duplicate-work guidance.
- [x] AC-31: Given repeated activation of the same submission, when handled concurrently, then create at most one turn and dispatch at most one instruction. A lost acknowledgement triggers reconciliation without automatic retry, including across transports.
  - verified: Core `racing_duplicate_activations_create_at_most_one_turn` and controller Busy-on-repeat tests cover one receipt/one delivery; lost acknowledgements are never retried automatically.
- [x] Reproduce the permission, unconfirmed stop and missing session journeys. Show the CLI settings guidance, disabled reasons, new conflicts and duplicate-work risk. No control answers a question or approves a tool.
  - verified: controller notice mapping covers waiting permission guidance, stopping/unconfirmed stop, failed/interrupted and denial evidence; `unknown_turn_blocks_send...` shows duplicate-work guidance and a `Check status` header action; no allow/deny/answer control exists in Slint or core. Missing-session explanations are covered by core resume tests.
- [x] Switch tasks before confirmation; only the intended row changes. Resume explicitly after confirmed end, preserving the original session. Verify no second send on ambiguous receipt or key repeat.
  - verified: core stop targets only `(task,turn)` and `tick_deadlines`/worker updates publish by task ID; `stop_waits_for_confirmation_then_follow_up...` resumes explicitly after confirmed stop in the same session; unknown/ambiguous receipt blocks send and key-repeat activation is guarded by controller active-state checks and core submission locks.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 13 desktop unit tests plus full core and workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint session controls, stop, reconcile, receipt, send; INV-1–5. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Composer, request warnings, stop controls and recovery states. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
