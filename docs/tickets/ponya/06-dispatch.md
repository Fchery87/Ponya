# 06: Dispatch one instruction per explicit send

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-1, AC-20, AC-21, AC-31
Builds: Task, Binding, Turn, send, receipt, connect, deliver; INV-1–3
Blocked by: 05
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Launch a fake session in the chosen directory with a user preset and one durable receipt per activation.

## Done when

- [ ] AC-1: Given an available preset, valid directory and prompt, when launch succeeds, then the adapter receives one instruction in that directory and the task appears as `running` until a later event changes it.
- [ ] AC-20: Given no working directory supplied at launch, when I launch, then the task runs in Ponya's configured current-project directory (the same default the GUI pre-fills), shown on the task.
- [ ] AC-21: Given a trusted user preset for an existing adapter with a name, executable and supported arguments, when I list and select it, then it launches per AC-1 without core changes. Reject project-supplied Ponya presets, unsupported flags and permission overrides. Pass prompts and paths literally without shell interpolation or option injection.
- [ ] AC-31: Given repeated activation of the same submission, when handled concurrently, then create at most one turn and dispatch at most one instruction. A lost acknowledgement triggers reconciliation without automatic retry, including across transports.
- [ ] Race concurrent activations. Confirm one connection and prompt, literal arguments and stdin, persisted selection and sanitized title. A colliding binding or stale selection never prompts.
- [ ] Crash before commit, after commit and after delivery. Verify durable state, rejection of duplicate IDs, no replay, blocked sends on storage failure, and targeted control remains possible. Recheck conflicts before committing.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Task, Binding, Turn, send, receipt, connect, deliver; INV-1–3. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
