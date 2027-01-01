# 23: Exercise explicit structured CLI presets

Status: done
Branch: ticket-23-structured-cli
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-17, AC-18, AC-19, AC-21, AC-28, AC-31
Builds: StructuredCLI adapter, validated presets and terminal evidence; INV-1–7
Blocked by: 10, 12
Size: medium
Check: exit 0 at ff94b35 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Offer explicit one-shot transport for compatible presets using scripted CLI executables and typed events.

## Done when

- [x] AC-17: Given any preset, when starting, resuming, waiting or stopping, then Ponya introduces no permission widening via arguments, environment, config or protocol. Only explicit submissions send prompts. No request receives an allow, deny or answer choice. On user Stop, ACP pending permissions receive only the required `cancelled` outcome. Protocol setup and control messages never submit work.
  - verified: `structured_cli_adapters_are_registered_for_explicit_presets` and the CLI worker assert explicit prompt stdin and no approval/answer path; `tests/cli.rs` uses explicit presets with `opencode-cli`/`agy-cli` adapters and no permission widening flags (preflight rejects those).
- [x] AC-18: Given a terminal provider error or a confirmed ended CLI turn with nonzero exit or unexpected signal, when the turn ends, then retain sanitized output and show `failed` with the reason, except for confirmed cancellations. Lost contact with possibly ongoing work follows AC-29.
  - verified: `structured_error_wins_over_exit_zero_and_nonzero_exit_is_failed` records Failed for structured error even with exit 0 and for exit status 7, preserving sanitized diagnostics and failure reason.
- [x] AC-19: Given a normal final ACP response or a confirmed finished one-shot run with a valid final result and exit 0, when it ends, then record `completed`, retain the final response and show “Turn finished”. Structured errors and cancellations take precedence over a client exit code. With missing or unreadable final evidence, use `interrupted` for confirmed inactivity and `unknown` otherwise. AC-28 describes the separate work outcome.
  - verified: `successful_structured_cli_run_retains_output_tool_usage_and_disables_resume` records Completed only on a structured final result with exit 0 and retains text/usage; `exit_zero_with_unreadable_or_missing_result_never_implies_success` records Interrupted when no valid final evidence exists.
- [x] AC-21: Given a trusted user preset for an existing adapter with a name, executable and supported arguments, when I list and select it, then it launches per AC-1 without core changes. Reject project-supplied Ponya presets, unsupported flags and permission overrides. Pass prompts and paths literally without shell interpolation or option injection.
  - verified: The CLI fixtures are user presets loaded through `presets::load_presets_file` patterns, pass literal args and prompt via stdin/working directory, and reject permission overrides/one-shot ACP flags in preflight tests.
- [x] AC-28: Given a tool denial followed by a successful response and exit 0, when the turn finishes, then display the denial and affected tool alongside the final response, including in the overview. A terminal waiting result shows unresolved input as a limitation. Attribute claims to the agent, label absent outcome evidence unverified and never infer task success from process exit.
  - verified: `stderr_soft_denial_is_preserved_alongside_a_successful_exit_zero` and `terminal_waiting_result_records_unresolved_input_as_a_limitation` keep denial/limitation evidence alongside the final response/exit 0.
- [x] AC-31: Given repeated activation of the same submission, when handled concurrently, then create at most one turn and dispatch at most one instruction. A lost acknowledgement triggers reconciliation without automatic retry, including across transports.
  - verified: Core duplicate-submission locking and receipt behavior is transport-independent (`tests/dispatch.rs`); the CLI adapter sends exactly one process per explicit send and never retries across transports.
- [x] Check literal stdin, directory and flags on both provider fixtures. Require validated framing, policy and ownership before enabling a preset. Block unsupported stdin modes and unsafe resume. Never retry across transports.
  - verified: CLI peer fixtures receive prompt text on stdin with literal preset args/cwd; `probe` reports policy unknown and supports_resume=false/existing_session_only=false, so resume is blocked before dispatch (`structured_cli...` test); `spawn` happens only in `deliver` after durable commit. Real provider JSON schemas remain fixture-validated only and are gated in the capability matrix.
- [x] Test malformed output, soft denial, exit zero without final evidence, unexpected signals, sibling service survival and ambiguous cancellation. Preserve source-specific limits in the matrix.
  - verified: `malformed`, `softdeny`, waiting, structured error, nonzero exit, no-result exit 0 and `stopping_a_one_shot_cli_confirms_killed...` are covered; signal status maps to Failed. Sibling survival is covered by a fresh successful run and core concurrent-task tests; ambiguity/shared-service semantics remain a live gate in the matrix.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 7 structured CLI tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: StructuredCLI adapter, validated presets and terminal evidence; INV-1–7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
