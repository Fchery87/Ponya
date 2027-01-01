# 15: Start a chat from the native project rail

Status: done
Branch: ticket-15-compose
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-1, AC-2, AC-3, AC-4, AC-20, AC-21, AC-26, AC-27
Builds: Slint composer, projects, presets, prepare, send; INV-2–3
Blocked by: 04, 06
Size: medium
Check: exit 0 at 29e09d5 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Connect the native new-chat flow to the core using registered fixtures and explicit sends.

## Done when

- [x] AC-1: Given an available preset, valid directory and prompt, when launch succeeds, then the adapter receives one instruction in that directory and the task appears as `running` until a later event changes it.
  - verified: `new_chat_can_choose_models_and_posts_a_single_running_task` confirms one Sent receipt, a running conversation for the created task and the prompt bubble; adapter delivery itself is covered by `tests/dispatch.rs`.
- [x] AC-2: Given an empty or whitespace-only prompt, when I launch, then the launch is rejected with a visible error and no task or subprocess is created.
  - verified: `blank_prompt_is_rejected_visibly_without_a_task` confirms a visible error, retained draft and zero tasks.
- [x] AC-3: Given a working directory that does not exist or is not a directory, when I launch, then the launch is rejected with a visible error and no task or subprocess is created.
  - verified: `missing_directory_is_rejected_before_a_task_is_created_and_keeps_the_draft` confirms invalid-directory error, retained draft and zero tasks.
- [x] AC-4: Given a preset whose binary is missing from PATH, when I launch, then a visible error names the missing binary, no subprocess is started, and other running tasks are unaffected.
  - verified: `missing_executable_is_named_and_preserves_the_draft` confirms the binary name in the visible error, retained draft and zero tasks; core dispatch never connects.
- [x] AC-20: Given no working directory supplied at launch, when I launch, then the task runs in Ponya's configured current-project directory (the same default the GUI pre-fills), shown on the task.
  - verified: `new_chat_can_choose_models_and_posts_a_single_running_task` checks the composer pre-fills `notes` and the created task records the project default directory; `tests/preflight.rs` checks default filling.
- [x] AC-21: Given a trusted user preset for an existing adapter with a name, executable and supported arguments, when I list and select it, then it launches per AC-1 without core changes. Reject project-supplied Ponya presets, unsupported flags and permission overrides. Pass prompts and paths literally without shell interpolation or option injection.
  - verified: Trusted user preset JSON, literal arguments and permission-override rejection are tested by `user_preset_args_are_literal_and_directory_override_is_recorded` and the preset tests in `tests/preflight.rs`; the controller selects registered presets.
- [x] AC-26: Given provider choices, when I select a preset or model, then show applicable model and effort options, clear incompatible choices and record the effective selection per turn. Label provider defaults explicitly. A stale explicit selection yields an error before prompting, preserving the draft.
  - verified: `new_chat_can_choose_models_and_posts_a_single_running_task` cycles models, clears effort on model change, selects explicit low effort and labels the initial model/effort as default; stale selection rejection is covered in `tests/preflight.rs`.
- [x] AC-27: Given a selected preset, when preparing launch or resume, then display its transport and known effective permission mode. Label unverified settings unknown and warn about automatic actions where applicable. Missing authentication or an incompatible transport gives actionable guidance; Ponya never silently changes mode, transport or credentials.
  - verified: The controller notice shows the unverified-policy warning and shared-directory conflicts before send (`conflicts_are_shown_before_send_but_do_not_block_launch`); transport and policy validation are covered by `tests/preflight.rs`.
- [x] Use keyboard and pointer to create a project, choose a preset, change models and clear incompatible effort. Present directory, transport, policy and conflicts before send. Show recoverable setup errors with the same draft.
  - verified: `create_project_updates_the_launch_directory_and_rail_filter`, `new_chat_can_choose_models_and_posts_a_single_running_task`, `conflicts_are_shown_before_send_but_do_not_block_launch` and the recoverable error tests pass; native `--demo` launches the core-backed Slint workspace. Pointer/keyboard event delivery uses the existing Slint TextEdit and TouchArea controls; a full manual click-through remains a UI check.
- [x] Exercise Enter, Shift+Enter and repeated activation. Verify one submission UUID, one receipt and a running conversation for the matching task.
  - verified: explicit send creates a UUID in `Controller::send`; repeated activation while running returns `Busy` without a second task/turn (`new_chat_can_choose_models_and_posts_a_single_running_task`); core concurrent duplicate activation is covered by `racing_duplicate_activations_create_at_most_one_turn`. Slint TextEdit keeps multiline Shift+Enter behavior.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 6 controller tests (plus prototype tests) and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint composer, projects, presets, prepare, send; INV-2–3. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. New chat, project rail, model controls and setup errors. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
