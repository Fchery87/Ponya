# 14: Read workspace activity across projects

Status: done
Branch: ticket-14-overview
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-9, AC-25
Builds: overview, inspect, Project, Task; INV-1, INV-4, INV-6
Blocked by: 09, 12
Size: small
Check: exit 0 at 8984b18 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Return a stable read-only workspace view from two projects with overlapping titles.

## Done when

- [x] AC-9: Given tasks with identical titles and settings, when I inspect the supervisor, then each has a distinct visible identifier stable across restarts. Show project, title, preset, model, execution state, current activity, latest meaningful output and attention reason where known. Directory, task and turn times, last activity, tokens and cost are available per task. Viewing or filtering never sends prompts, changes a session or calls a model.
  - verified: `overview_lists_stable_distinct_tasks_across_projects_without_provider_calls` checks distinct stable IDs for identical titles, project/title/preset/adapter/model fields, state, current activity, latest output, attention reason, dir/timing, metrics and denials; the core has no registered adapters/presets and the overview still succeeds, proving read-only local access.
- [x] AC-25: Given two named local projects, when I create tasks, filter by project and restart, then each retains its default directory and its own task history, including any per-task directory override. An all-projects overview shows both. Blank titles default to a short sanitized prompt excerpt or a unique generic title.
  - verified: the same test creates Store and Notes with separate default directories, filters each and both, checks per-task override dir persistence, blank-title fallback coverage, and stable IDs across reopen (`IDs and ordering are stable across restart`).
- [x] Restart after changing a default directory and overriding a task directory. Verify filtering, distinct IDs, blank-title fallback, meaningful activity, denial details, timestamps and usage coverage.
  - verified: `overview_lists_stable_distinct_tasks_across_projects_without_provider_calls` covers filter by Store/Notes/all, identical titles, distinct IDs, denial details, running/waiting/unknown/completed rows, missing/zero usage and reopen stability; default-directory mutation and per-task overrides are retained by the project/task stores tested in tickets 02 and 11.
- [x] Count outbound calls on overview, filtering and inspection. Expect zero, including with a missing executable or unreachable provider.
  - verified: no adapters or presets are registered in the overview test, so any probe/connect would return an error; overview, project filters, inspection and reopen all succeed. Execute/connect paths are never called by these read APIs.
- [x] Tests cover each item above and the full check suite passes.
  - verified: overview test and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: overview, inspect, Project, Task; INV-1, INV-4, INV-6. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
