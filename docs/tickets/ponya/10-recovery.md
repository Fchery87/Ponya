# 10: Reconcile interrupted sessions after restart

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-15, AC-29
Builds: Binding, Turn, open, reconcile, check; INV-1, INV-3, INV-5
Blocked by: 09
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Reopen the database after simulated crashes and determine which exact executions can be verified.

## Done when

- [ ] AC-15: Given a restart, when history opens, then preserve ended turns and reconcile previously active or unknown turns by exact identity. Restore verified live state, retain a confirmed end, use `interrupted` for confirmed inactivity without a result and `unknown` for uncertainty. Never resubmit automatically.
- [ ] AC-29: Given a lost connection or an unconfirmed stop past the adapter deadline, when checking status, then show `unknown`, the last evidence and possible continued work. Block repeat dispatch on this task until reconciliation. Permit a targeted Stop only with verified live identity. Client termination alone cannot confirm a shared service stopped work.
- [ ] Reject stale results from the same session and PID-only evidence. Check late cancellation, prior Stop intent, lost acknowledgements and uncertain session ownership. Keep unresolved tasks blocked without resending Stop.
- [ ] Exercise confirmed running, waiting, absent result, normal end and unverifiable cases. Verify no prompts, permission decisions or duplicate usage on startup.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Binding, Turn, open, reconcile, check; INV-1, INV-3, INV-5. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
