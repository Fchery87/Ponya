# 24: Verify the integrated Linux workspace

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-32
Builds: Desktop and core integration; INV-1–8
Blocked by: 17, 18, 19, 21, 22, 23
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Run the integrated native workspace against disposable providers and record evidence for the approved journeys.

## Done when

- [ ] AC-32: Given streaming updates, when I scroll back, select code or type in another task, then focus, selection, reading position and draft remain intact. I can copy code, return to new output and operate launch, inspection, Stop and follow-up with the keyboard. Attention states remain distinguishable without color.
- [ ] Verify the registered presets reach the desktop. Repeat the six-task sustained load test, keyboard interactions, screen scaling, attention recognition, accessibility and draft preservation. Record timings and any unverified manual checks.
- [ ] Run the built coverage trace after recording ticket evidence. Complete a security review of prompt boundaries, ownership, file modes, dependency changes and logs. Document per-version capability gaps and leave unsupported paths disabled. Release and paid validation require separate authorization.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Desktop and core integration; INV-1–8. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Full approved workspace and recovery journeys. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
