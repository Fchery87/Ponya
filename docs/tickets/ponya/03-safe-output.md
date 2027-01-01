# 03: Filter and bound untrusted agent output

Status: done
Branch: ticket-03-safe-output
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-22
Builds: Event, Text, normalized observations; INV-4, INV-7
Blocked by: 01
Size: medium
Check: exit 0 at f11842e (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Pass a split credential, a binary fragment and an oversized record through the adapter input boundary alongside a healthy stream.

## Done when

- [x] AC-22: Given malformed or oversized output, when it arrives, then retain a bounded sanitized diagnostic marked unparsed or truncated, keep the application responsive and isolate other tasks. Unreadable terminal evidence never implies success.
  - verified: `rejects_binary_frames_and_bounds_oversized_input_without_raw_content` and `stream_sanitizer_finish_flushes_a_final_line_and_stays_per_instance` prove malformed UTF-8 and over-1 MiB frames become short bounded diagnostics while the next healthy line and a separate stream continue; malformed flags are explicit.
- [x] Test the 1 MiB frame, 16 KiB event and 4 KiB summary limits on both sides of each boundary. Split UTF-8 and recognized secrets across chunks, including authorization headers, private key blocks and token assignments.
  - verified: `event_and_summary_limits_hold_for_multibyte_text_and_report_truncation` checks exact and over-limit event, summary and frame boundaries; `stream_buffers_split_utf8_and_split_credentials_then_continues_healthy_output` and `stream_redacts_private_keys_across_lines_without_stalling_other_output` cover split UTF-8, split authorization/token values and multiline private keys.
- [x] Exercise prompts, titles, tools and diagnostics. Only sanitized values reach events and logs; the second stream advances while the first recovers or closes safely.
  - verified: `redacts_headers_assignments_provider_tokens_and_private_keys` and `redacts_tools_titles_and_prompts_with_the_same_boundary` pass for events, summaries, tool names and prompt text; a separate healthy `StreamSanitizer` advances after another instance overflows.
- [x] Tests cover each item above and the full check suite passes.
  - verified: full workspace check command passes after the final sanitizer change.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Event, Text, normalized observations; INV-4, INV-7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
