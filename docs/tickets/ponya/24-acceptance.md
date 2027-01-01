# 24: Verify the integrated Linux workspace

Status: done
Branch: ticket-24-acceptance
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-32
Builds: Desktop and core integration; INV-1–8
Blocked by: 17, 18, 19, 21, 22, 23
Size: medium
Check: exit 0 at 2517859 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Run the integrated native workspace against disposable providers and record evidence for the approved journeys.

## Done when

- [x] AC-32: Given streaming updates, when I scroll back, select code or type in another task, then focus, selection, reading position and draft remain intact. I can copy code, return to new output and operate launch, inspection, Stop and follow-up with the keyboard. Attention states remain distinguishable without color.
  - verified: `six_task_streaming_preserves_selection_expansion_draft_and_event_order` runs six demo tasks, streams 120 diagnostics into the other five while one task has a draft and an expanded row, and confirms selection, draft, expansion, new-output indicator and ascending event order; `drafts_expansion_and_new_output_indicator_survive_background_diagnostics` covers per-task/new-chat drafts, omission marker and jump-latest acknowledgement. The desktop now syncs session/message rows in place, guards property writes, keeps initial focus on the composer, restores focus after Send/Stop, supports Enter/Ctrl+Enter send, Shift+Enter newline, Tab/Shift+Tab with visible focus rings, Enter/Space activation, accessible labels/roles on actions, sessions and tool toggles, and read-only selectable `TextEdit` code rows. Native Wayland/Hyprland run of `./target/debug/ponya-desktop --demo` (1280x700, scale 1.0) verified by OCR/screenshots: initial composer typing and Enter send, Running then Turn finished, Tab x4 to Stop then Return showed Stopping…/Stopped, focus returned to the composer, follow-up draft survived and Enter appended a second turn, and the new-output button rendered; rail rows carry both a state glyph and state text (`P01 · Running · …`, `Turn finished`, `Stop unconfirmed`) so attention does not rely on color. Native clipboard copy/pointer selection and a spoken screen-reader pass remain manual checks (see `docs/research/slint-trial.md` and the security review).
- [x] Verify the registered presets reach the desktop. Repeat the six-task sustained load test, keyboard interactions, screen scaling, attention recognition, accessibility and draft preservation. Record timings and any unverified manual checks.
  - verified: `default_registered_presets_and_adapters_reach_the_desktop_controller` confirms OpenCode and Antigravity presets and all four adapters are visible to the controller, and `trusted_user_preset_file_reaches_controller_and_reports_diagnostics` confirms a trusted `opencode-cli` user preset plus rejected prompt-flag diagnostics reach the desktop; `cycle_preset_switches_registered_provider_and_clears_incompatible_effort` covers keyboard-style preset cycling and provider-default effort clearing. `./target/debug/ponya-desktop --trial` re-run on 2027-01-01: 10-minute accelerated six-stream workload dispatch p95 0.53 ms (scale 1.0), 0.41 ms (1.5), 0.42 ms (2.0), 0.41 ms (520 px narrow); 10,000 virtualized rows loaded in 3.38/3.05/3.21/3.35 ms; RSS plateaued ~104–110 MiB; wall time 0.79–1.55 s. Native core-backed `--demo` smoke and keyboard run above confirmed rendering, attention labels, composer/draft behavior and Stop/follow-up. Unverified manual checks: pointer-to-paint latency, native clipboard copy, screen-reader speech, and core-backed window at 150%/200%/520 px (the trial covers the prototype at those scales). Recorded in `docs/research/slint-trial.md`; no live provider turn was used.
- [x] Run the built coverage trace after recording ticket evidence. Complete a security review of prompt boundaries, ownership, file modes, dependency changes and logs. Document per-version capability gaps and leave unsupported paths disabled. Release and paid validation require separate authorization.
  - verified: `sh /home/nochaserz-omarchy/.agents/skills/cut-tickets/scripts/trace.sh built docs/specs/ponya.md docs/tickets/ponya` exits 0 after ticket evidence is recorded (AC-1–32 all covered by done tickets with evidence). Whole-feature security review is recorded in `docs/research/security-review-2027-01-01.md`: resolved canonical executable now carried from preflight to adapters/bindings, malformed frame bytes never persisted (fixed-size diagnostics only), invalid provider session IDs fail closed without panics, post-delivery handle/monitor registration precedes bookkeeping with send suspension on later persistence failure, Stop transition checks changed rows, user preset path plus prompt-flag rejection and diagnostics, bounded 10 s ACP setup/check watchdog, read-only ACP `check` using the canonical executable and original task directory, no shell interpolation, literal stdin prompts, redacted diagnostics and private 0700/0600 files/lock verified by `tests/projects.rs`. Capability gaps in `docs/research/agent-capabilities.md` remain gated; structured CLI and live provider turns were not run. Release/paid validation not performed.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 4 new ticket-24 desktop tests (20 desktop tests total) plus 80 core integration tests and the full workspace check pass; built coverage trace exits 0.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Desktop and core integration; INV-1–8. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Full approved workspace and recovery journeys. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
