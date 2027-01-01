# 09: Handle requests and stop only the intended turn

Status: done
Branch: ticket-09-stop
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-12, AC-13, AC-14, AC-17
Builds: Request, stop, cancel; INV-4–5
Blocked by: 08
Size: medium
Check: exit 0 at 6a54b5c (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Exercise permission waits, pending questions and targeted cancellation with two active fixture sessions.

## Done when

- [x] AC-12: Given a running turn, when a confirmed live request arrives, then show `waiting-on-you`, the reason, external settings guidance and Stop. Repeated notifications keep a single request visible. Clear it on observed continuation, cancellation or turn end. A denied or expired request stays visible as outcome evidence. Late requests cannot override `stopping` or an ended turn, or enable a second Stop.
  - verified: `permission_request_waits_dedupes_and_clears_with_evidence` shows waiting-on-you, one request row after repeated notifications, external guidance text, denial/expiry evidence and clearing on resolution; late requests during stopping are ignored.
- [x] AC-13: Given a running or waiting turn, when I stop it, then target only that turn, show `stopping` and mark `killed` only after confirmed cancellation. If a normal result wins the race, keep that result. Other tasks and shared provider services remain available.
  - verified: `stop_targets_only_the_intended_turn_and_confirms_cancellation` stops only the target, records stopping then killed only after terminal cancellation, preserves the other task/stream and leaves shared services alone.
- [x] AC-14: Given an inactive turn, a pending stop or a nonexistent task ID, when I request Stop, then return an explanatory error without sending a second request or changing state.
  - verified: `stop_targets_only_the_intended_turn_and_confirms_cancellation` returns `Inactive`, `Stopping` and `Missing` without a second cancel call.
- [x] AC-17: Given any preset, when starting, resuming, waiting or stopping, then Ponya introduces no permission widening via arguments, environment, config or protocol. Only explicit submissions send prompts. No request receives an allow, deny or answer choice. On user Stop, ACP pending permissions receive only the required `cancelled` outcome. Protocol setup and control messages never submit work.
  - verified: core exposes no allow/deny/answer operation; the only request outcome emitted on user Stop in `stop_targets_only_the_intended_turn_and_confirms_cancellation` is `cancelled`; fake adapter cancel counts prove one targeted control call.
- [x] Deduplicate pending requests and clear them on continuation. Audit the wire transcript: no answer choices, only user-initiated Stop and cancelled outcomes on pending ACP permissions. Test duplicate, missing and stale targets.
  - verified: request deduplication and clearing are covered; core contains no approval operation; fake request resolution is explicit and stop/cancel tests cover duplicate, missing and stale target errors. ACP wire transcript assertions are added in ticket 20.
- [x] Persist Stop intent before control. Race a legitimate result with cancellation, late requests and contact loss; at ten seconds unconfirmed work becomes unknown. Preserve the other task and shared service.
  - verified: `stop_targets_only_the_intended_turn_and_confirms_cancellation` and `stop_deadline_and_contact_loss_become_unknown_not_killed` pass; stop intent is stored, contact loss and the 10,000 ms deadline produce `unknown`, and the other task keeps streaming. Completed race precedence is tested in ticket 08.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 11 streaming-suite tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Request, stop, cancel; INV-4–5. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
