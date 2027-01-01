# 05: Validate presets and preview launch settings

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-2, AC-3, AC-4
Builds: Preset, Target, Selection, presets, prepare, probe; INV-2, INV-7
Blocked by: 02, 03
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Prepare a project launch through a fake adapter and expose actionable errors before starting work.

## Done when

- [ ] AC-2: Given an empty or whitespace-only prompt, when I launch, then the launch is rejected with a visible error and no task or subprocess is created.
- [ ] AC-3: Given a working directory that does not exist or is not a directory, when I launch, then the launch is rejected with a visible error and no task or subprocess is created.
- [ ] AC-4: Given a preset whose binary is missing from PATH, when I launch, then a visible error names the missing binary, no subprocess is started, and other running tasks are unaffected.
- [ ] Reject empty sends, invalid paths and missing binaries before any spawn. Count spawns, tasks and prompts. Reject project configuration, unsafe PATH entries, unsupported arguments, permission overrides and unknown transports.
- [ ] Exercise model-dependent effort, defaults, version changes, expired authentication and unverified policy. Preview conflicts by canonical directory; the probe sends zero prompts.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Preset, Target, Selection, presets, prepare, probe; INV-2, INV-7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
