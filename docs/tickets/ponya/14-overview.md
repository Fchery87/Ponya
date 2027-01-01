# 14: Read workspace activity across projects

Status: ready
Branch: <!-- set when work starts -->
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-9, AC-25
Builds: overview, inspect, Project, Task; INV-1, INV-4, INV-6
Blocked by: 09, 12
Size: small
Check: <!-- record exit code and commit after verification -->

## Goal

Return a stable read-only workspace view from two projects with overlapping titles.

## Done when

- [ ] AC-9: Given tasks with identical titles and settings, when I inspect the supervisor, then each has a distinct visible identifier stable across restarts. Show project, title, preset, model, execution state, current activity, latest meaningful output and attention reason where known. Directory, task and turn times, last activity, tokens and cost are available per task. Viewing or filtering never sends prompts, changes a session or calls a model.
- [ ] AC-25: Given two named local projects, when I create tasks, filter by project and restart, then each retains its default directory and its own task history, including any per-task directory override. An all-projects overview shows both. Blank titles default to a short sanitized prompt excerpt or a unique generic title.
- [ ] Restart after changing a default directory and overriding a task directory. Verify filtering, distinct IDs, blank-title fallback, meaningful activity, denial details, timestamps and usage coverage.
- [ ] Count outbound calls on overview, filtering and inspection. Expect zero, including with a missing executable or unreachable provider.
- [ ] Tests cover each item above and the full check suite passes.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: overview, inspect, Project, Task; INV-1, INV-4, INV-6. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).

## Notes

Verify at the Rust API or contract boundary with temporary state, an injected clock and controllable peers as applicable. Native presentation has separate checks. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
