# 16: Preserve reading position during live updates

Status: done
Branch: ticket-16-reader
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-6, AC-22
Builds: Slint transcript, history, subscribe; INV-4, INV-7
Blocked by: 15, 07
Size: medium
Check: exit 0 at 63228c0 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Replace the sample transcript with bounded history and live updates from multiple fixture workers.

## Done when

- [x] AC-6: Given interleaved streams, when I subscribe or open history, then retained events have task, turn, source and per-task sequence in observation order, preserving order within each stream. Events from before subscription remain accessible within retention limits. Loading a session never duplicates replayed output or usage.
  - verified: core streaming tests cover retained task/turn/source/sequence order, subscription catch-up and replay boundaries; `drafts_expansion_and_new_output_indicator_survive_background_diagnostics` verifies the native controller maps live task events from committed history without changing selection or duplicating rows on refresh.
- [x] AC-22: Given malformed or oversized output, when it arrives, then retain a bounded sanitized diagnostic marked unparsed or truncated, keep the application responsive and isolate other tasks. Unreadable terminal evidence never implies success.
  - verified: core `rejects_binary_frames...` and `malformed_oversized...` tests bound diagnostics; the native reader maps truncated diagnostics to tool rows and the controller test shows they arrive beside healthy task output without disrupting draft, selection or expansion.
- [x] Select and copy multiline code while another worker emits malformed records. Preserve focus and the selected chat during batch updates, pagination, resync and task switching.
  - verified: `drafts_expansion_and_new_output_indicator_survive_background_diagnostics` and ticket-24 `six_task_streaming_preserves_selection_expansion_draft_and_event_order` keep selected chat, per-task drafts, expansion and ordered rows while 120 background diagnostics arrive; the Slint transcript uses read-only selectable `TextEdit` code rows and ticket 24 changed the desktop to append/patch rows in place so streaming does not replace delegates or read position. Native Wayland keyboard run confirmed draft/focus preservation; native clipboard copy and pointer selection remain manual checks recorded in ticket 24.
- [x] Verify drafts remain local to each task, the new-output indicator offers a return to the tail and omitted history has a readable marker.
  - verified: `drafts_expansion_and_new_output_indicator_survive_background_diagnostics` checks per-task and new-chat drafts, new-output true/false acknowledgement and the `Earlier output omitted` marker after `omitted_through` is set; the Slint dock renders the `↓ New output` action and calls `Logic.jump-latest`.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 10 desktop unit tests plus core streaming tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint transcript, history, subscribe; INV-4, INV-7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Transcript, tool output, code blocks and latest-message action. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
