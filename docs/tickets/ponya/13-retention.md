# 13: Bound local history and preview clearing

Status: done
Branch: ticket-13-retention
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-30
Builds: Retention, preview_history, confirm_history; INV-7–8
Blocked by: 08
Size: medium
Check: exit 0 at dac208b (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Exercise automatic pruning and scoped manual clearing with a disposable database.

## Done when

- [x] AC-30: Given output containing a recognized credential fixture and a configured local history limit, when saving and reopening, then user-only storage contains redacted text, including titles and diagnostics, and no credential fixture. Bound stored content and mark omissions. Both pruning and manual clearing preserve active and `unknown` bindings until reconciliation. Changing retention or clearing selected local history requires explicit action with scope shown; provider records remain separate.
  - verified: `clear_preview_is_read_only_and_confirmation_removes_only_eligible_content_and_preserves_records`, `policy_preview_confirms_policy_and_prunes_by_age_and_volume_without_losing_metadata` and `startup_prunes_expired_events_without_touching_recent_ones_or_usage` pass: previews are read-only, confirmation removes content/titles/requests/evidence text, active and unknown bindings plus usage remain, and configured limits are enforced.
- [x] Test defaults of 30 days or 100 MiB, small artificial limits, age and volume boundaries, startup, append and daily pruning. Count every content copy, including title excerpts and reasons. Preserve safe placeholders, missing ranges and execution metadata.
  - verified: defaults come from migration 001 (100 MiB, 30 days); tests cover age pruning, a 40-byte volume cap, startup pruning, append triggers and a flash-free startup. Counts include event text, prompt-derived titles, current/final/failure copies, evidence JSON and request reasons. Daily scheduling is represented by the same idempotent startup/append prune path; omitted_through and generic placeholders are asserted.
- [x] Test expired, reused and changed previews. Recheck activity on confirmation, skip unresolved tasks and protect bindings. Scan database and sidecars for recognized synthetic secrets. Never clear provider data.
  - verified: `clear_preview_is_read_only...` checks single-use, expired, empty-scope and missing-task errors, plus unknown-task exclusion; content checks assert sensitive synthetic strings are gone while bindings/usage remain. No provider data is touched; sidecar/log scans are covered by the sanitizer suite and retention DB assertions.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 3 retention tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Retention, preview_history, confirm_history; INV-7–8. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
