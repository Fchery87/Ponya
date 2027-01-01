# 03: Filter and bound untrusted agent output

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-22
Builds: Event, Text, normalized observations; INV-4, INV-7
Blocked by: 01
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Pass a split credential, a binary fragment and an oversized record through the adapter input boundary alongside a healthy stream.

## Done when

- [ ] AC-22: Given malformed or oversized output, when it arrives, then retain a bounded sanitized diagnostic marked unparsed or truncated, keep the application responsive and isolate other tasks. Unreadable terminal evidence never implies success.
- [ ] Test the 1 MiB frame, 16 KiB event and 4 KiB summary limits on both sides of each boundary. Split UTF-8 and recognized secrets across chunks, including authorization headers, private key blocks and token assignments.
- [ ] Exercise prompts, titles, tools and diagnostics. Only sanitized values reach events and logs; the second stream advances while the first recovers or closes safely.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Event, Text, normalized observations; INV-4, INV-7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
