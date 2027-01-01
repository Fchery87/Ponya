# 02: Open private storage and save projects

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: Shared prerequisite; delivery criteria are assigned to the dependent tickets.
Builds: Project, open, projects, save_project, read, commit; INV-1, INV-3, INV-7
Blocked by: 01
Size: medium
Check: <!-- record exit code and commit after verification -->

## Goal

Create two local projects, close the store and reopen both with their respective directory defaults.

## Done when

- [ ] Exercise XDG and fallback paths, ownership, 0700 directory, 0600 files and sidecars, exclusive lock, unsafe links, bad directories and newer schema refusal in disposable homes.
- [ ] Verify transactional migration rollback, serialized revision checks and startup blocking of previously active turns before reads can enable sends. A conflicting write cannot overwrite another writer.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Project, open, projects, save_project, read, commit; INV-1, INV-3, INV-7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
