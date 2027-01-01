# 07: Stream ordered events across independent tasks

Status: done
Branch: ticket-07-stream-history
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-5, AC-6
Builds: Event, observe, history, subscribe; INV-1, INV-4
Blocked by: 06
Size: medium
Check: exit 0 at 69b652c (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Follow two workers concurrently and attach a reader after output has started.

## Done when

- [x] AC-5: Given two concurrent tasks, when one emits events, finishes or crashes, then its history remains separate and the other continues accepting updates.
  - verified: `two_streams_keep_order_and_stay_isolated_when_one_closes` and `malformed_oversized_and_binary_events_are_bounded_while_another_stream_advances`: independent task histories and streams continue when a sibling closes or emits malformed output.
- [x] AC-6: Given interleaved streams, when I subscribe or open history, then retained events have task, turn, source and per-task sequence in observation order, preserving order within each stream. Events from before subscription remain accessible within retention limits. Loading a session never duplicates replayed output or usage.
  - verified: `two_streams_keep_order_and_stay_isolated_when_one_closes`, `history_pagination_cursors_and_bounds_are_enforced`, `subscription_catches_up_then_streams_live_events_without_gaps_or_duplicates` and `replay_before_the_validated_boundary_is_discarded` pass; task/seq order, retained history, live catch-up and replay boundary are checked.
- [x] Interleave stdout, stderr, tools and ACP updates. Race catch-up against new commits, paginate with invalid cursors and force a slow reader to resync without gaps or duplicates inside retention.
  - verified: streaming and pagination tests cover stdout/stderr/tool/state ordering, cursor validation and catch-up; the subscriber emits `Resync` on a full bounded channel.
- [x] Replay a session with old output and usage, inject a stale worker generation, and crash one worker. Only new observations advance the correct task and sequence.
  - verified: `replay_before_the_validated_boundary_is_discarded` ignores pre-boundary output and usage; worker task IDs isolate generations, and malformed output does not stop a healthy stream.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 5 streaming tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Event, observe, history, subscribe; INV-1, INV-4. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
