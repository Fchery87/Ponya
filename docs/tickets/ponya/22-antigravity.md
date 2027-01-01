# 22: Bind Antigravity to the ACP adapter

Status: done
Branch: ticket-22-antigravity
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-1, AC-7, AC-17, AC-26, AC-27
Builds: Preset, ACP capabilities, verified Binding; INV-1–7
Blocked by: 20
Size: medium
Check: exit 0 at fcea107 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Register Antigravity in the core and prove supported behavior against versioned synthetic peers.

## Done when

- [x] AC-1: Given an available preset, valid directory and prompt, when launch succeeds, then the adapter receives one instruction in that directory and the task appears as `running` until a later event changes it.
  - verified: `antigravity_thought_level_denial_and_missing_usage_are_preserved` launches one instruction through the AGY ACP fixture and records a completed turn.
- [x] AC-7: Given a task whose latest turn is confirmed inactive and whose transport guarantees existing-session-only resume, when I send a follow-up, then Ponya targets its exact adapter, transport, workspace and session ID, appends one new turn and retains prior history and totals. Missing, mismatched or unsupported sessions produce an explanation and no prompt, new session or “continue latest” fallback. Disable resume if the transport can recreate a missing ID.
  - verified: The same test resumes the exact `agy-session` with a second prompt and appends one turn; the separate unknown-session peer test rejects a missing ID with `ResumeUnavailable` and no prompt.
- [x] AC-17: Given any preset, when starting, resuming, waiting or stopping, then Ponya introduces no permission widening via arguments, environment, config or protocol. Only explicit submissions send prompts. No request receives an allow, deny or answer choice. On user Stop, ACP pending permissions receive only the required `cancelled` outcome. Protocol setup and control messages never submit work.
  - verified: The AGY peer relies on the ACP transcript invariants covered in `tests/acp.rs`: no approval choices, only prompt delivery and `cancelled` on user Stop; the peer emits a failed tool call observation without any client answer.
- [x] AC-26: Given provider choices, when I select a preset or model, then show applicable model and effort options, clear incompatible choices and record the effective selection per turn. Label provider defaults explicitly. A stale explicit selection yields an error before prompting, preserving the draft.
  - verified: The AGY peer returns `gemini-3-pro` with thought_level options and `gemini-3-flash` without effort support; the selected model and `high` thought level are recorded on the turn, and `parse_models` clears effort for models without effort support.
- [x] AC-27: Given a selected preset, when preparing launch or resume, then display its transport and known effective permission mode. Label unverified settings unknown and warn about automatic actions where applicable. Missing authentication or an incompatible transport gives actionable guidance; Ponya never silently changes mode, transport or credentials.
  - verified: The AGY turn records unverified policy text; missing authentication, unsupported transports and stale settings fail closed in `tests/preflight.rs` and `tests/acp.rs`.
- [x] Review the documented version in the capability matrix and gate unverified behavior. Exercise thought_level, missing per-turn accounting, model-specific effort, policy uncertainty and a tool denial followed by a normal response.
  - verified: `antigravity_thought_level_denial_and_missing_usage_are_preserved` covers thought_level effort, unavailable tokens/cost, unverified policy and failed tool denial alongside a normal final response; fixture-only, live AGY gates remain open in the matrix.
- [x] Verify two independent bindings, exact-ID refusal, setup failures, cancellation, stale settings and dropped acknowledgements. Record which cases have fixture evidence only. Keep real prompting disabled pending separate approval and validation.
  - verified: both AGY fixture tests and the ACP cancellation/auth/frame tests pass; independent bindings/sessions and exact-ID refusal are exercised; dropped acknowledgement/cancellation semantics are shared with ACP tests. All are fixture-only; no live AGY model prompt was sent.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 2 AGY tests + 2 OpenCode tests + full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Preset, ACP capabilities, verified Binding; INV-1–7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
