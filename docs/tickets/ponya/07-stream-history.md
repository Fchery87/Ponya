# 07: Stream ordered events across independent tasks

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-5, AC-6
Builds: Event, observe, history, subscribe; INV-1, INV-4
Blocked by: 06
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Follow two workers concurrently and attach a reader after output has started.

## Done when

- [ ] AC-5: Given two concurrent tasks, when one emits events, finishes or crashes, then its history remains separate and the other continues accepting updates.
- [ ] AC-6: Given interleaved streams, when I subscribe or open history, then retained events have task, turn, source and per-task sequence in observation order, preserving order within each stream. Events from before subscription remain accessible within retention limits. Loading a session never duplicates replayed output or usage.
- [ ] Interleave stdout, stderr, tools and ACP updates. Race catch-up against new commits, paginate with invalid cursors and force a slow reader to resync without gaps or duplicates inside retention.
- [ ] Replay a session with old output and usage, inject a stale worker generation, and crash one worker. Only new observations advance the correct task and sequence.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Event, observe, history, subscribe; INV-1, INV-4. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
