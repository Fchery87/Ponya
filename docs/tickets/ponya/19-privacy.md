# 19: Confirm history changes in the desktop app

Status: done
Branch: ticket-19-privacy
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-30
Builds: Slint privacy controls, preview_history, confirm_history; INV-7–8
Blocked by: 13, 16
Size: small
Check: exit 0 at bc0ad99 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Show the effect of a local history change before the user commits it.

## Done when

- [x] AC-30: Given output containing a recognized credential fixture and a configured local history limit, when saving and reopening, then user-only storage contains redacted text, including titles and diagnostics, and no credential fixture. Bound stored content and mark omissions. Both pruning and manual clearing preserve active and `unknown` bindings until reconciliation. Changing retention or clearing selected local history requires explicit action with scope shown; provider records remain separate.
  - verified: `privacy_preview_cancel_and_confirm_clear_content_without_losing_draft_or_binding` and `privacy_preview_excludes_active_tasks_and_retention_requires_confirmation` pass with core retention tests (`tests/retention.rs`): previews show scope/exclusions/counts and provider separation, cancel leaves state unchanged, confirm clears selected content while preserving bindings/usage/metadata and unsent drafts; retention policy requires confirmation; active tasks are excluded.
- [x] Preview selection, exclusions, counts, metadata retained and provider records unaffected. Cancel without mutation. Confirm a scoped change in temporary state and handle stale previews gracefully.
  - verified: controller privacy tests and core retention preview tests cover selected/excluded counts, kept metadata, provider records unaffected, cancel-without-mutation, single-use/expired stale previews and confirmation in disposable state; the native History overlay shows the preview summary and confirm/cancel actions.
- [x] Check that pruned content disappears from open views, gaps remain legible and active bindings and unsent drafts survive.
  - verified: controller privacy test asserts title becomes `Task P##`, sensitive text/evidence is gone, the transcript shows `Earlier output omitted`, the unsent draft survives and core retention tests assert the active/unknown binding and usage remain; timer refresh reapplies the projection to open views.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 16 desktop tests, core retention tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint privacy controls, preview_history, confirm_history; INV-7–8. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Session options, retention settings, scope confirmation and history gaps. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
