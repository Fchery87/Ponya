# 12: Reconcile turn totals and session snapshots

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-10, AC-11, AC-23
Builds: Usage, Turn, inspect; INV-4, INV-6
Blocked by: 08
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Reopen a multi-turn fixture and compare reported usage, cost and elapsed time with the original evidence.

## Done when

- [ ] AC-10: Given usage events, when I reopen the task, then each validated turn total counts once, cumulative snapshots replace earlier values of the same scope, and overlapping counts are never summed. Show the source, scope, currency and reported/estimated basis where applicable. Keep context size, quota and actual charges distinct. Preserve known totals across restarts and mark incomplete coverage.
- [ ] AC-11: Given a measure (tokens or cost) its adapter has never reported, when I view the task, then that measure is shown as unavailable — never as a fabricated zero; a reported zero is shown as zero only when the adapter explicitly reports it. Elapsed time is still shown.
- [ ] AC-23: Given multiple turns, when I reopen history, then each turn retains its start, known end, duration, state, outcome and usage. Missing end or timing data is labeled partial. History remains subject to AC-30.
- [ ] Use exact decimals, replace cumulative snapshots and reject ambiguous or stale samples. Test overlap across children, units, currencies, estimates, context and quota.
- [ ] Seed repeated and incomplete turns. Check scope IDs, source, reported zero, missing data and partial time after restart. Assert totals survive historical event pruning using a fixture.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Usage, Turn, inspect; INV-4, INV-6. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
