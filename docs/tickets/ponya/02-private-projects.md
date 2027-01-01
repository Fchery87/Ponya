# 02: Open private storage and save projects

Status: done
Branch: ticket-02-private-projects
Spec: [Ponya](../../specs/ponya.md#design)
Covers: Shared prerequisite; delivery criteria are assigned to the dependent tickets.
Builds: Project, open, projects, save_project, read, commit; INV-1, INV-3, INV-7
Blocked by: 01
Size: medium
Check: exit 0 at dbc3d9b (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Create two local projects, close the store and reopen both with their respective directory defaults.

## Done when

- [x] Exercise XDG and fallback paths, ownership, 0700 directory, 0600 files and sidecars, exclusive lock, unsafe links, bad directories and newer schema refusal in disposable homes.
  - verified: `resolves_xdg_and_fallback_state_directories_and_rejects_relative_roots`, `creates_private_store_and_persists_two_projects_without_duplicates`, `refuses_unsafe_paths_and_permissions`, `exclusive_lock_prevents_a_second_owner_and_releases_on_drop` and `refuses_newer_schema_without_changing_it` pass in disposable homes; state directory is 0700 and every database/lock/sidecar is 0600.
- [x] Verify transactional migration rollback, serialized revision checks and startup blocking of previously active turns before reads can enable sends. A conflicting write cannot overwrite another writer.
  - verified: `migration_transaction_rolls_back_on_error`, `conflicting_revisions_and_failed_commits_leave_state_unchanged` and `startup_marks_previously_active_turns_unknown_before_reads` pass; a stale revision returns `Error::Conflict` and a failed commit leaves rows and revision unchanged.
- [x] Tests cover each item above and the full check suite passes.
  - verified: full workspace check command passed; ticket 02 adds nine passing tests across `projects` and `contract` suites.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Project, open, projects, save_project, read, commit; INV-1, INV-3, INV-7. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
