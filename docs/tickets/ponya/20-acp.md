# 20: Exercise the ACP lifecycle over stdio

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-6, AC-13, AC-17, AC-22
Builds: ACP adapter, probe, connect, deliver, observe, cancel, check; INV-1–7
Blocked by: 11, 12
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Run the core lifecycle against an isolated scripted ACP process using production framing and process boundaries.

## Done when

- [ ] AC-6: Given interleaved streams, when I subscribe or open history, then retained events have task, turn, source and per-task sequence in observation order, preserving order within each stream. Events from before subscription remain accessible within retention limits. Loading a session never duplicates replayed output or usage.
- [ ] AC-13: Given a running or waiting turn, when I stop it, then target only that turn, show `stopping` and mark `killed` only after confirmed cancellation. If a normal result wins the race, keep that result. Other tasks and shared provider services remain available.
- [ ] AC-17: Given any preset, when starting, resuming, waiting or stopping, then Ponya introduces no permission widening via arguments, environment, config or protocol. Only explicit submissions send prompts. No request receives an allow, deny or answer choice. On user Stop, ACP pending permissions receive only the required `cancelled` outcome. Protocol setup and control messages never submit work.
- [ ] AC-22: Given malformed or oversized output, when it arrives, then retain a bounded sanitized diagnostic marked unparsed or truncated, keep the application responsive and isolate other tasks. Unreadable terminal evidence never implies success.
- [ ] Consult the capability matrix before coding. Verify initialize, exact new/load, validated live boundary, selected model, one prompt, correlated notifications, pending cancellation, bounded frames and disconnects. Advertise no extra tools or filesystem roots.
- [ ] Check request correlation, process cleanup and a shared service that outlives its client. Unsupported methods, authentication failures and inconclusive checks fail safely without fallback.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: ACP adapter, probe, connect, deliver, observe, cancel, check; INV-1–7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
