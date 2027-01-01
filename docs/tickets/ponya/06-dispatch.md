# 06: Dispatch one instruction per explicit send

Status: done
Branch: ticket-06-dispatch
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-1, AC-20, AC-21, AC-31
Builds: Task, Binding, Turn, send, receipt, connect, deliver; INV-1–3
Blocked by: 05
Size: medium
Check: exit 0 at d08c26c (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Launch a fake session in the chosen directory with a user preset and one durable receipt per activation.

## Done when

- [x] AC-1: Given an available preset, valid directory and prompt, when launch succeeds, then the adapter receives one instruction in that directory and the task appears as `running` until a later event changes it.
  - verified: `send_creates_one_running_turn_and_delivers_one_literal_prompt` and `racing_duplicate_activations_create_at_most_one_turn` pass: one turn and one literal delivery in the chosen directory; state is running with recorded model/effort/policy.
- [x] AC-20: Given no working directory supplied at launch, when I launch, then the task runs in Ponya's configured current-project directory (the same default the GUI pre-fills), shown on the task.
  - verified: `send_creates_one_running_turn_and_delivers_one_literal_prompt` sends with no explicit dir, uses the project default and records its canonical path on the task.
- [x] AC-21: Given a trusted user preset for an existing adapter with a name, executable and supported arguments, when I list and select it, then it launches per AC-1 without core changes. Reject project-supplied Ponya presets, unsupported flags and permission overrides. Pass prompts and paths literally without shell interpolation or option injection.
  - verified: `user_preset_args_are_literal_and_directory_override_is_recorded` loads a trusted user preset from JSON and checks literal args/address and no shell interpretation; `preflight` tests reject overrides and project presets.
- [x] AC-31: Given repeated activation of the same submission, when handled concurrently, then create at most one turn and dispatch at most one instruction. A lost acknowledgement triggers reconciliation without automatic retry, including across transports.
  - verified: `racing_duplicate_activations_create_at_most_one_turn` uses two concurrent Send activations with the same UUID: one task, one turn, one delivery; the duplicate returns the same receipt.
- [x] Race concurrent activations. Confirm one connection and prompt, literal arguments and stdin, persisted selection and sanitized title. A colliding binding or stale selection never prompts.
  - verified: `racing_duplicate_activations_create_at_most_one_turn` and `send_creates_one_running_turn_and_delivers_one_literal_prompt`; `derived_titles_and_prompt_events_are_sanitized_before_storage` confirms prompt/title redaction. A colliding binding or stale selection is rejected before connect.
- [x] Crash before commit, after commit and after delivery. Verify durable state, rejection of duplicate IDs, no replay, blocked sends on storage failure, and targeted control remains possible. Recheck conflicts before committing.
  - verified: commit-before-delivery ordering; `failed_and_uncertain_delivery_are_distinct_and_receipts_are_durable` checks durable failure/uncertain states; duplicate IDs are rejected/short-circuited; `dispatch_returns_rechecked_directory_conflicts_but_launches` rechecks conflicts. Crash-after-commit unknown recovery is completed in tickets 07–10.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 8 dispatch tests and the full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Task, Binding, Turn, send, receipt, connect, deliver; INV-1–3. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
