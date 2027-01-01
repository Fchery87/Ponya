# 05: Validate presets and preview launch settings

Status: done
Branch: ticket-05-preflight
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-2, AC-3, AC-4
Builds: Preset, Target, Selection, presets, prepare, probe; INV-2, INV-7
Blocked by: 02, 03
Size: medium
Check: exit 0 at a88774e (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Prepare a project launch through a fake adapter and expose actionable errors before starting work.

## Done when

- [x] AC-2: Given an empty or whitespace-only prompt, when I launch, then the launch is rejected with a visible error and no task or subprocess is created.
  - verified: `tests/dispatch.rs::empty_prompt_is_rejected_before_any_task_or_process` and desktop `blank_prompt_is_rejected_visibly_without_a_task` confirm visible error, retained draft, zero tasks and zero spawns.
- [x] AC-3: Given a working directory that does not exist or is not a directory, when I launch, then the launch is rejected with a visible error and no task or subprocess is created.
  - verified: `preflight_rejects_bad_directories_missing_binaries_and_permission_overrides` and desktop `missing_directory_is_rejected_before_a_task_is_created_and_keeps_the_draft` confirm the visible directory error, retained draft and zero tasks/processes.
- [x] AC-4: Given a preset whose binary is missing from PATH, when I launch, then a visible error names the missing binary, no subprocess is started, and other running tasks are unaffected.
  - verified: `preflight_rejects_bad_directories_missing_binaries_and_permission_overrides` exercises `BinaryMissing` before any adapter probe/connect with zero spawns; desktop `missing_executable_is_named_and_preserves_the_draft` checks the named binary, retained draft and zero tasks; other task workers stay isolated per `two_streams_keep_order_and_stay_isolated_when_one_closes`.
- [x] Reject empty sends, invalid paths and missing binaries before any spawn. Count spawns, tasks and prompts. Reject project configuration, unsafe PATH entries, unsupported arguments, permission overrides and unknown transports.
  - verified: `preflight_rejects_bad_directories_missing_binaries_and_permission_overrides`, `user_preset_file_rejects_permission_overrides_and_relative_config_is_trusted_only` and `no_external_preset_file_is_read_from_a_project_workspace`; no adapter connect occurred in preflight.
- [x] Exercise model-dependent effort, defaults, version changes, expired authentication and unverified policy. Preview conflicts by canonical directory; the probe sends zero prompts.
  - verified: `preflight_resolves_defaults_and_rejects_incompatible_or_stale_models`, `preflight_prefills_project_directory_and_warns_without_blocking_conflicts` and `preflight_resume_checks_exact_binding_support_and_previous_turn`; probe counts only, connect count zero.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 7 preflight tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Preset, Target, Selection, presets, prepare, probe; INV-2, INV-7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
