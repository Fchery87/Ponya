# 19: Confirm history changes in the desktop app

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-30
Builds: Slint privacy controls, preview_history, confirm_history; INV-7–8
Blocked by: 13, 16
Size: small
Check: <!-- record exit code and commit after verification -->

## Goal

Show the effect of a local history change before the user commits it.

## Done when

- [ ] AC-30: Given output containing a recognized credential fixture and a configured local history limit, when saving and reopening, then user-only storage contains redacted text, including titles and diagnostics, and no credential fixture. Bound stored content and mark omissions. Both pruning and manual clearing preserve active and `unknown` bindings until reconciliation. Changing retention or clearing selected local history requires explicit action with scope shown; provider records remain separate.
- [ ] Preview selection, exclusions, counts, metadata retained and provider records unaffected. Cancel without mutation. Confirm a scoped change in temporary state and handle stale previews gracefully.
- [ ] Check that pruned content disappears from open views, gaps remain legible and active bindings and unsent drafts survive.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint privacy controls, preview_history, confirm_history; INV-7–8. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Session options, retention settings, scope confirmation and history gaps. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
