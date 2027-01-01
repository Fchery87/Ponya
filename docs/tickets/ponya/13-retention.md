# 13: Bound local history and preview clearing

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-30
Builds: Retention, preview_history, confirm_history; INV-7–8
Blocked by: 08
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Exercise automatic pruning and scoped manual clearing with a disposable database.

## Done when

- [ ] AC-30: Given output containing a recognized credential fixture and a configured local history limit, when saving and reopening, then user-only storage contains redacted text, including titles and diagnostics, and no credential fixture. Bound stored content and mark omissions. Both pruning and manual clearing preserve active and `unknown` bindings until reconciliation. Changing retention or clearing selected local history requires explicit action with scope shown; provider records remain separate.
- [ ] Test defaults of 30 days or 100 MiB, small artificial limits, age and volume boundaries, startup, append and daily pruning. Count every content copy, including title excerpts and reasons. Preserve safe placeholders, missing ranges and execution metadata.
- [ ] Test expired, reused and changed previews. Recheck activity on confirmation, skip unresolved tasks and protect bindings. Scan database and sidecars for recognized synthetic secrets. Never clear provider data.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Retention, preview_history, confirm_history; INV-7–8. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
