# 15: Start a chat from the native project rail

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-1, AC-2, AC-3, AC-4, AC-20, AC-21, AC-26, AC-27
Builds: Slint composer, projects, presets, prepare, send; INV-2–3
Blocked by: 04, 06
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Connect the native new-chat flow to the core using registered fixtures and explicit sends.

## Done when

- [ ] AC-1: Given an available preset, valid directory and prompt, when launch succeeds, then the adapter receives one instruction in that directory and the task appears as `running` until a later event changes it.
- [ ] AC-2: Given an empty or whitespace-only prompt, when I launch, then the launch is rejected with a visible error and no task or subprocess is created.
- [ ] AC-3: Given a working directory that does not exist or is not a directory, when I launch, then the launch is rejected with a visible error and no task or subprocess is created.
- [ ] AC-4: Given a preset whose binary is missing from PATH, when I launch, then a visible error names the missing binary, no subprocess is started, and other running tasks are unaffected.
- [ ] AC-20: Given no working directory supplied at launch, when I launch, then the task runs in Ponya's configured current-project directory (the same default the GUI pre-fills), shown on the task.
- [ ] AC-21: Given a trusted user preset for an existing adapter with a name, executable and supported arguments, when I list and select it, then it launches per AC-1 without core changes. Reject project-supplied Ponya presets, unsupported flags and permission overrides. Pass prompts and paths literally without shell interpolation or option injection.
- [ ] AC-26: Given provider choices, when I select a preset or model, then show applicable model and effort options, clear incompatible choices and record the effective selection per turn. Label provider defaults explicitly. A stale explicit selection yields an error before prompting, preserving the draft.
- [ ] AC-27: Given a selected preset, when preparing launch or resume, then display its transport and known effective permission mode. Label unverified settings unknown and warn about automatic actions where applicable. Missing authentication or an incompatible transport gives actionable guidance; Ponya never silently changes mode, transport or credentials.
- [ ] Use keyboard and pointer to create a project, choose a preset, change models and clear incompatible effort. Present directory, transport, policy and conflicts before send. Show recoverable setup errors with the same draft.
- [ ] Exercise Enter, Shift+Enter and repeated activation. Verify one submission UUID, one receipt and a running conversation for the matching task.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint composer, projects, presets, prepare, send; INV-2–3. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. New chat, project rail, model controls and setup errors. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
