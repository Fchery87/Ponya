# 21: Bind OpenCode to the ACP adapter

Status: done
Branch: ticket-21-opencode
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-1, AC-7, AC-17, AC-26, AC-27
Builds: Preset, ACP capabilities, verified Binding; INV-1–7
Blocked by: 20
Size: medium
Check: exit 0 at b2f7902 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Register OpenCode in the core and prove supported behavior against versioned synthetic peers.

## Done when

- [x] AC-1: Given an available preset, valid directory and prompt, when launch succeeds, then the adapter receives one instruction in that directory and the task appears as `running` until a later event changes it.
  - verified: `opencode_peer_selects_grouped_model_effort_and_records_scoped_cost` launches one instruction through the OpenCode adapter/fixture and reaches a completed turn with the selected model/effort.
- [x] AC-7: Given a task whose latest turn is confirmed inactive and whose transport guarantees existing-session-only resume, when I send a follow-up, then Ponya targets its exact adapter, transport, workspace and session ID, appends one new turn and retains prior history and totals. Missing, mismatched or unsupported sessions produce an explanation and no prompt, new session or “continue latest” fallback. Disable resume if the transport can recreate a missing ID.
  - verified: The same peer test follows with an exact `session/resume` for the recorded session and appends a second turn; the peer refuses other IDs and no replacement session is created (`session/new` count remains one).
- [x] AC-17: Given any preset, when starting, resuming, waiting or stopping, then Ponya introduces no permission widening via arguments, environment, config or protocol. Only explicit submissions send prompts. No request receives an allow, deny or answer choice. On user Stop, ACP pending permissions receive only the required `cancelled` outcome. Protocol setup and control messages never submit work.
  - verified: The ACP transcript test checks that only explicit prompts are sent and no permission answer is produced; the OpenCode peer has no approval messages.
- [x] AC-26: Given provider choices, when I select a preset or model, then show applicable model and effort options, clear incompatible choices and record the effective selection per turn. Label provider defaults explicitly. A stale explicit selection yields an error before prompting, preserving the draft.
  - verified: OpenCode peer models include grouped IDs `openai/group/model-a` and optional effort support; the selected model and effort are recorded on the turn, and model B without effort remains distinguishable.
- [x] AC-27: Given a selected preset, when preparing launch or resume, then display its transport and known effective permission mode. Label unverified settings unknown and warn about automatic actions where applicable. Missing authentication or an incompatible transport gives actionable guidance; Ponya never silently changes mode, transport or credentials.
  - verified: The OpenCode turn records unverified policy text and the ACP probe reports unknown permissions; setup errors map to actionable errors in `tests/acp.rs`.
- [x] Review the documented version in the capability matrix and gate unverified behavior. Exercise grouped model IDs, optional effort, session-with-children costs and a shared service that outlives the ACP client.
  - verified: the scripted peer exercises grouped model IDs, model-dependent effort, context usage, per-turn tokens and session-with-children cost; fixture evidence is recorded here and in the research note. Shared-service lifetime cannot be proven by a scripted peer and remains a live capability gate.
- [x] Verify two independent bindings, exact-ID refusal, setup failures, cancellation, stale settings and dropped acknowledgements. Record which cases have fixture evidence only. Keep real prompting disabled pending separate approval and validation.
  - verified: independent bindings/sessions are covered by ACP/OpenCode fixture IDs; exact refusal and auth errors are covered in `tests/acp.rs`; cancellation is covered there; stale settings are covered by preflight tests. All evidence here is fixture-only; no live OpenCode model turn was run.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 2 OpenCode tests + full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Preset, ACP capabilities, verified Binding; INV-1–7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
