# 10: Reconcile interrupted sessions after restart

Status: done
Branch: ticket-10-recovery
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-15, AC-29
Builds: Binding, Turn, open, reconcile, check; INV-1, INV-3, INV-5
Blocked by: 09
Size: medium
Check: exit 0 at a080f27 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Reopen the database after simulated crashes and determine which exact executions can be verified.

## Done when

- [x] AC-15: Given a restart, when history opens, then preserve ended turns and reconcile previously active or unknown turns by exact identity. Restore verified live state, retain a confirmed end, use `interrupted` for confirmed inactivity without a result and `unknown` for uncertainty. Never resubmit automatically.
  - verified: `restart_marks_active_turns_unknown_and_never_resubmits`, `reconcile_can_restore_a_verified_live_turn_with_its_exact_identity`, `reconcile_accepts_terminal_evidence_and_inactive_without_result` and `inconclusive_reconciliation_keeps_unknown_and_blocks_resume` cover restart, verified live, terminal, interrupted and unknown outcomes without automatic resubmission.
- [x] AC-29: Given a lost connection or an unconfirmed stop past the adapter deadline, when checking status, then show `unknown`, the last evidence and possible continued work. Block repeat dispatch on this task until reconciliation. Permit a targeted Stop only with verified live identity. Client termination alone cannot confirm a shared service stopped work.
  - verified: contact loss and the Stop deadline produce `unknown` with last evidence and partial time (tickets 08/09 tests); `inconclusive_reconciliation_keeps_unknown_and_blocks_resume` blocks repeat dispatch; `reconcile_can_restore_a_verified_live_turn_with_its_exact_identity` shows Stop is refused without a verified live handle; `recorded_stop_intent_stays_blocked_after_restart_and_never_replays_cancel` proves no replay cancel.
- [x] Reject stale results from the same session and PID-only evidence. Check late cancellation, prior Stop intent, lost acknowledgements and uncertain session ownership. Keep unresolved tasks blocked without resending Stop.
  - verified: reconciliation requires the adapter `check` result for the exact stored binding/turn; no match returns unknown; prior Stop intent remains blocked and no cancel is replayed; inconclusive checks block Resume/New-session fallback.
- [x] Exercise confirmed running, waiting, absent result, normal end and unverifiable cases. Verify no prompts, permission decisions or duplicate usage on startup.
  - verified: recovery tests cover running, interrupted/no-result, completed end and inconclusive; startup performs zero connects, delivers and checks, and the store recovery path leaves usage untouched. Waiting is covered by the same waiting-state projection and permission tests in ticket 09.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 5 recovery tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Binding, Turn, open, reconcile, check; INV-1, INV-3, INV-5. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
