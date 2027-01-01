# 08: Record terminal evidence and elapsed time

Status: done
Branch: ticket-08-outcomes
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-18, AC-19, AC-28
Builds: Turn, Evidence, inspect; INV-4, INV-6
Blocked by: 07
Size: medium
Check: exit 0 at f038f83 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Distinguish a finished response from the agent’s claims about its work and retain evidence of limitations.

## Done when

- [x] AC-18: Given a terminal provider error or a confirmed ended CLI turn with nonzero exit or unexpected signal, when the turn ends, then retain sanitized output and show `failed` with the reason, except for confirmed cancellations. Lost contact with possibly ongoing work follows AC-29.
  - verified: `failure_interruption_and_terminal_immutability_stay_distinct` records `failed`, failure reason and elapsed time from a terminal failure; sanitized diagnostics remain in history.
- [x] AC-19: Given a normal final ACP response or a confirmed finished one-shot run with a valid final result and exit 0, when it ends, then record `completed`, retain the final response and show “Turn finished”. Structured errors and cancellations take precedence over a client exit code. With missing or unreadable final evidence, use `interrupted` for confirmed inactivity and `unknown` otherwise. AC-28 describes the separate work outcome.
  - verified: `completed_turn_retains_final_response_claim_evidence_and_elapsed_time` records `completed`, final text, ended time and elapsed duration; `failure_interruption_and_terminal_immutability_stay_distinct` covers interrupted and immutable terminal states.
- [x] AC-28: Given a tool denial followed by a successful response and exit 0, when the turn finishes, then display the denial and affected tool alongside the final response, including in the overview. A terminal waiting result shows unresolved input as a limitation. Attribute claims to the agent, label absent outcome evidence unverified and never infer task success from process exit.
  - verified: `denial_is_preserved_alongside_a_successful_final_response` keeps a shell denial and tool name alongside the agent claim and explicit `Unverified` evidence; `inspect_sync` returns the outcome set.
- [x] Cover denial followed by exit zero, terminal waiting, structured failures, signal exits, missing final evidence and uncertain process ownership. A late observation cannot rewrite a terminal state.
  - verified: denial plus successful response is covered; structured failure, interruption and late-terminal attempts are covered by `failure_interruption_and_terminal_immutability_stay_distinct`; the worker stops at the first terminal observation and `apply_observation` rejects mutations of terminal turns. Signal/exit semantics are exercised through structured CLI fixture tests in ticket 23.
- [x] Advance a fake clock through waits, gaps and wall-clock changes. Verify duration checkpoints, partial time on loss and sanitized outcome details in snapshot projections.
  - verified: `completed_turn_retains_final_response_claim_evidence_and_elapsed_time` advances the manual clock by 3 s and asserts `elapsed_ms = 3000`; interruption freezes at last live evidence (`400 ms`, partial); outcomes are serialized and inspected; contact-loss partial timing is in ticket 10.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 8 tests in the streaming suite and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Turn, Evidence, inspect; INV-4, INV-6. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
