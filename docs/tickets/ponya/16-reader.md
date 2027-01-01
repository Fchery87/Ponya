# 16: Preserve reading position during live updates

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-6, AC-22
Builds: Slint transcript, history, subscribe; INV-4, INV-7
Blocked by: 15, 07
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Replace the sample transcript with bounded history and live updates from multiple fixture workers.

## Done when

- [ ] AC-6: Given interleaved streams, when I subscribe or open history, then retained events have task, turn, source and per-task sequence in observation order, preserving order within each stream. Events from before subscription remain accessible within retention limits. Loading a session never duplicates replayed output or usage.
- [ ] AC-22: Given malformed or oversized output, when it arrives, then retain a bounded sanitized diagnostic marked unparsed or truncated, keep the application responsive and isolate other tasks. Unreadable terminal evidence never implies success.
- [ ] Select and copy multiline code while another worker emits malformed records. Preserve focus and the selected chat during batch updates, pagination, resync and task switching.
- [ ] Verify drafts remain local to each task, the new-output indicator offers a return to the tail and omitted history has a readable marker.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint transcript, history, subscribe; INV-4, INV-7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Transcript, tool output, code blocks and latest-message action. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
