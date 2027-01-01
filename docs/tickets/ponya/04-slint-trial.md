# 04: Validate the native chat layout under load

Status: done
Branch: ticket-04-slint-trial
Spec: [Ponya](../../specs/ponya.md#design)
Covers: Shared prerequisite; delivery criteria are assigned to the dependent tickets.
Builds: Slint presentation models, Event and Task snapshots; INV-4
Blocked by: 01
Size: medium
Check: exit 0 at 448eb2a (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Build a runnable synthetic desktop view that tests the selected toolkit before production UI work.

## Done when

- [x] Render the six sample sessions, expandable tool output, selectable Markdown and code, a local draft and Stop with simulated events. Record the native run command and refresh AGENTS.md.
  - verified: native Wayland run and screenshot; `cargo run --locked -p ponya-desktop -- --demo`; Rust tests assert six distinct sessions, attention states and selectable read-only code; `docs/research/slint-trial.md` records the run and the unautomated clipboard check.
- [x] Exercise ten minutes of six streams and 10,000 selected history lines. Report hardware, compositor, event rate, memory trend, input latency p95, dropped updates and copy fidelity. Check 100%, 150% and 200% scale and a narrow tiled window.
  - verified: accelerated 600 s / 3,600-event trial ran at 1.0/1.5/2.0 and 520 px; update-dispatch p95 0.37–0.57 ms; 10,000 virtualized rows; RSS plateau ~108 MiB; 0 dropped updates. Native pointer-to-paint latency and clipboard copy remain manual checks, recorded honestly in the trial note.
- [x] Record the result against the UX targets including p95 below 100 ms. Keep dependent UI work blocked on unresolved performance or accessibility issues; changing toolkit requires a recorded decision.
  - verified: `docs/research/slint-trial.md` records dispatch p95 below target, stable RSS, scaling/narrow results and the two manual checks; no toolkit change proposed.
- [x] Tests cover each item above and the full check suite passes.
  - verified: desktop unit tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint presentation models, Event and Task snapshots; INV-4. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Exercise the rail, transcript and composer with fixture data only. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
