# 09: Handle requests and stop only the intended turn

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-12, AC-13, AC-14, AC-17
Builds: Request, stop, cancel; INV-4–5
Blocked by: 08
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Exercise permission waits, pending questions and targeted cancellation with two active fixture sessions.

## Done when

- [ ] AC-12: Given a running turn, when a confirmed live request arrives, then show `waiting-on-you`, the reason, external settings guidance and Stop. Repeated notifications keep a single request visible. Clear it on observed continuation, cancellation or turn end. A denied or expired request stays visible as outcome evidence. Late requests cannot override `stopping` or an ended turn, or enable a second Stop.
- [ ] AC-13: Given a running or waiting turn, when I stop it, then target only that turn, show `stopping` and mark `killed` only after confirmed cancellation. If a normal result wins the race, keep that result. Other tasks and shared provider services remain available.
- [ ] AC-14: Given an inactive turn, a pending stop or a nonexistent task ID, when I request Stop, then return an explanatory error without sending a second request or changing state.
- [ ] AC-17: Given any preset, when starting, resuming, waiting or stopping, then Ponya introduces no permission widening via arguments, environment, config or protocol. Only explicit submissions send prompts. No request receives an allow, deny or answer choice. On user Stop, ACP pending permissions receive only the required `cancelled` outcome. Protocol setup and control messages never submit work.
- [ ] Deduplicate pending requests and clear them on continuation. Audit the wire transcript: no answer choices, only user-initiated Stop and cancelled outcomes on pending ACP permissions. Test duplicate, missing and stale targets.
- [ ] Persist Stop intent before control. Race a legitimate result with cancellation, late requests and contact loss; at ten seconds unconfirmed work becomes unknown. Preserve the other task and shared service.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Request, stop, cancel; INV-4–5. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
