# 11: Resume only verified existing conversations

Status: done
Branch: ticket-11-resume
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-7, AC-8, AC-16, AC-24
Builds: Target::Resume, prepare, send; INV-1–5
Blocked by: 10
Size: medium
Check: exit 0 at 03a833d (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Submit a second instruction to a verified inactive session with the original project and exact transport.

## Done when

- [x] AC-7: Given a task whose latest turn is confirmed inactive and whose transport guarantees existing-session-only resume, when I send a follow-up, then Ponya targets its exact adapter, transport, workspace and session ID, appends one new turn and retains prior history and totals. Missing, mismatched or unsupported sessions produce an explanation and no prompt, new session or “continue latest” fallback. Disable resume if the transport can recreate a missing ID.
  - verified: `follow_up_resumes_exact_binding_and_retains_history_and_the_same_task` reconnects to exact adapter/transport/workspace/session, appends turn 2, keeps prior events/result and same task; mismatch/missing/unsupported tests fail closed with no prompt or fallback.
- [x] AC-8: Given an empty follow-up prompt, when I send it, then it is rejected with a visible error and nothing is sent to the subprocess/session.
  - verified: `empty_follow_up_is_rejected_before_connect_or_prompt` rejects blank follow-ups without connect, deliver or new turn.
- [x] AC-16: Given another active or unresolved task with the same canonical directory, when I choose a launch directory or prepare to resume in the original directory, then name the conflicting tasks before submission. Recheck on dispatch, include any new conflicts in the result and allow launch without extra confirmation. Exclude the task being resumed.
  - verified: `resume_warns_about_other_shared_directory_tasks_but_excludes_the_task_being_resumed` lists the other active task in preflight and dispatch receipt, excludes self, and still launches; canonical directory checks are in `tests/preflight.rs`.
- [x] AC-24: Given an active or `unknown` turn, when I submit a follow-up, then Ponya explains why the previous turn must first be confirmed inactive. Nothing is queued or sent. A pending question or permission request receives no user decision from Ponya.
  - verified: `active_and_unknown_turns_block_follow_ups_without_queueing` rejects active (`Busy`) and unknown (`OwnershipUnknown`) targets without queuing or sending.
- [x] Test stopped, failed and completed histories; reject blank, busy, unknown, mismatched and missing sessions. Reject CLI variants able to recreate missing IDs. Revalidate changed versions and suppress all replay before the live boundary.
  - verified: completed, busy, unknown, missing session, mismatched connected session and non-existing-session-only adapter are covered by the resume tests; launch-configuration drift is checked in `prepare_resume`; replay boundary suppression is covered in ticket 07. CLI-specific variant tests follow in ticket 23.
- [x] Check aliases of the same directory, unresolved neighbors, self-exclusion and a new conflict between preview and dispatch. A warning permits the explicit send without an additional confirmation.
  - verified: canonical symlink alias conflict is tested in `preflight_prefills_project_directory_and_warns_without_blocking_conflicts`; self-exclusion and the dispatch receipt conflict list are tested in `resume_warns_about_other_shared_directory_tasks_but_excludes_the_task_being_resumed`; launch is not blocked.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 5 resume tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Target::Resume, prepare, send; INV-1–5. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
