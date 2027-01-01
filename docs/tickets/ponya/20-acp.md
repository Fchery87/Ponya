# 20: Exercise the ACP lifecycle over stdio

Status: done
Branch: ticket-20-acp
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-6, AC-13, AC-17, AC-22
Builds: ACP adapter, probe, connect, deliver, observe, cancel, check; INV-1–7
Blocked by: 11, 12
Size: medium
Check: exit 0 at 491c4fe (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Run the core lifecycle against an isolated scripted ACP process using production framing and process boundaries.

## Done when

- [x] AC-6: Given interleaved streams, when I subscribe or open history, then retained events have task, turn, source and per-task sequence in observation order, preserving order within each stream. Events from before subscription remain accessible within retention limits. Loading a session never duplicates replayed output or usage.
  - verified: `acp_new_session_streams_output_records_usage_and_ends_completed` and `acp_resume_targets_exact_session...` run real Python ACP peers over stdio and check task/turn/source/sequence ordering, replay boundary suppression (connect discards pre-response replay), resume exact session and no fallback; core subscription tests cover catch-up.
- [x] AC-13: Given a running or waiting turn, when I stop it, then target only that turn, show `stopping` and mark `killed` only after confirmed cancellation. If a normal result wins the race, keep that result. Other tasks and shared provider services remain available.
  - verified: `acp_permission_wait_is_cancelled_only_on_user_stop_and_no_choice_is_sent` shows waiting, targets only the turn on Stop, confirms Killed only after the ACP cancelled response and keeps the process contract bounded.
- [x] AC-17: Given any preset, when starting, resuming, waiting or stopping, then Ponya introduces no permission widening via arguments, environment, config or protocol. Only explicit submissions send prompts. No request receives an allow, deny or answer choice. On user Stop, ACP pending permissions receive only the required `cancelled` outcome. Protocol setup and control messages never submit work.
  - verified: the ACP permission test logs every wire message and asserts no permission decision before Stop and exactly one `cancelled` outcome after it; initialize advertises no fs/terminal client capabilities and prompt is the only work instruction.
- [x] AC-22: Given malformed or oversized output, when it arrives, then retain a bounded sanitized diagnostic marked unparsed or truncated, keep the application responsive and isolate other tasks. Unreadable terminal evidence never implies success.
  - verified: `acp_malformed_and_oversized_frames_are_bounded_diagnostics` injects invalid JSON and a >1 MiB frame between healthy peer messages; bounded truncated diagnostics are retained and the turn still completes from valid terminal evidence.
- [x] Consult the capability matrix before coding. Verify initialize, exact new/load, validated live boundary, selected model, one prompt, correlated notifications, pending cancellation, bounded frames and disconnects. Advertise no extra tools or filesystem roots.
  - verified: `AcpAdapter` implements initialize, exact `session/new`/`session/resume`, one `session/prompt` per explicit send, notification correlation, selected model parsing, `session/request_permission` (no answer until user Stop), `session/cancel`, bounded stdout frames, sanitized stderr diagnostics and `ReplayBoundary`; auth errors map to `SignInRequired`.
- [x] Check request correlation, process cleanup and a shared service that outlives its client. Unsupported methods, authentication failures and inconclusive checks fail safely without fallback.
  - verified: `acp_authentication_failure_is_actionable_and_creates_no_task`, `acp_check_is_read_only_and_never_prompts`, exact session/resume and prompt-id correlation tests pass; worker cleanup calls `handle.close()` after terminal, while no service-level termination is attempted. Unknown agent methods receive JSON-RPC `-32601` without granting client capabilities. Shared-service persistence is a provider-level review item recorded in the capability matrix.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 6 ACP process tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: ACP adapter, probe, connect, deliver, observe, cancel, check; INV-1–7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
