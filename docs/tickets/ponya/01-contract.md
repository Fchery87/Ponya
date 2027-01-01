# 01: Define the Rust and SQLite contracts

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: Shared prerequisite; delivery criteria are assigned to the dependent tickets.
Builds: Project, Preset, Task, Binding, Turn, Request, Event, Usage, Retention; API and adapter signatures; INV-1–8
Blocked by: none
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Create the Cargo workspace, ponya-core and schema v1 so all work imports the same tested types. Limit this exception to contracts, migrations, tests and tooling.

## Done when

- [ ] Define model.rs, api.rs and adapter.rs once, including error variants, opaque IDs, exact decimal units, tri-state delivery and typed observations. Compile a minimal fake implementation against the interfaces.
- [ ] Run the migration in a temporary SQLite database. Round-trip all persisted shapes; reject invalid foreign keys, duplicate session or submission IDs, multiple unresolved turns, repeated event sequences and duplicate usage keys. Check IDs survive deletion without reuse.
- [ ] Test a conflicting late session assignment and ensure content copies can be identified by originating event for pruning. Exclude credentials and raw drafts from schema and debug representations.
- [ ] Vet dependencies, retain the workspace lockfile, run the contract test and every planned core check in AGENTS.md. Refresh the command and source map with results; leave desktop execution for 04.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Project, Preset, Task, Binding, Turn, Request, Event, Usage, Retention; API and adapter signatures; INV-1–8. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
