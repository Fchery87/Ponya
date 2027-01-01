# 12: Reconcile turn totals and session snapshots

Status: done
Branch: ticket-12-usage
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-10, AC-11, AC-23
Builds: Usage, Turn, inspect; INV-4, INV-6
Blocked by: 08
Size: medium
Check: exit 0 at 76a06f4 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Reopen a multi-turn fixture and compare reported usage, cost and elapsed time with the original evidence.

## Done when

- [x] AC-10: Given usage events, when I reopen the task, then each validated turn total counts once, cumulative snapshots replace earlier values of the same scope, and overlapping counts are never summed. Show the source, scope, currency and reported/estimated basis where applicable. Keep context size, quota and actual charges distinct. Preserve known totals across restarts and mark incomplete coverage.
  - verified: `usage_snapshots_replace_duplicate_stale_and_overlap_without_double_counting`, `per_turn_metrics_sum_across_turns_mark_partial_coverage_and_reject_mixed_currencies` and `turn_timing_outcome_and_usage_survive_reopen` cover replacement, scope separation, per-turn totals, reported/estimated basis, currency mismatch, partial coverage and persistence.
- [x] AC-11: Given a measure (tokens or cost) its adapter has never reported, when I view the task, then that measure is shown as unavailable — never as a fabricated zero; a reported zero is shown as zero only when the adapter explicitly reports it. Elapsed time is still shown.
  - verified: `missing_usage_is_unavailable_while_reported_zero_is_an_actual_zero` returns `None` for never-reported measures and `Some(0)` for explicit zero while elapsed time remains available.
- [x] AC-23: Given multiple turns, when I reopen history, then each turn retains its start, known end, duration, state, outcome and usage. Missing end or timing data is labeled partial. History remains subject to AC-30.
  - verified: `turn_timing_outcome_and_usage_survive_reopen` reopens the task and checks retained state, final text, end/elapsed timing, outcome evidence and per-turn usage; `completed_turn_retains_final_response_claim_evidence_and_elapsed_time` checks partial timing fields.
- [x] Use exact decimals, replace cumulative snapshots and reject ambiguous or stale samples. Test overlap across children, units, currencies, estimates, context and quota.
  - verified: exact decimal summation in `add_amounts`; stale lower `observed_seq` rows are ignored by the upsert predicate; `usage_snapshots...` covers session-with-children, context and quota scopes without adding them to turn totals; mixed currencies produce no cost.
- [x] Seed repeated and incomplete turns. Check scope IDs, source, reported zero, missing data and partial time after restart. Assert totals survive historical event pruning using a fixture.
  - verified: repeated/stale samples, incomplete second turn, reported zero, missing data and re-open are covered; usage rows are independent of events and are preserved by the retention implementation in ticket 13 (asserted there).
- [x] Tests cover each item above and the full check suite passes.
  - verified: 15 streaming-suite tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Usage, Turn, inspect; INV-4, INV-6. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
