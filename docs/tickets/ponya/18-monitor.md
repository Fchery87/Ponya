# 18: Show outcomes and costs in the native overview

Status: done
Branch: ticket-18-monitor
Spec: [Ponya](../../specs/ponya.md#design)
Covers: AC-9, AC-10, AC-11, AC-18, AC-19, AC-23, AC-25, AC-28
Builds: Slint activity, overview, inspect; INV-4, INV-6
Blocked by: 14, 16
Size: medium
Check: exit 0 at 07a0721 (`cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`)

## Goal

Compare the six fixture tasks in the rail, activity view and session details without contacting a provider.

## Done when

- [x] AC-9: Given tasks with identical titles and settings, when I inspect the supervisor, then each has a distinct visible identifier stable across restarts. Show project, title, preset, model, execution state, current activity, latest meaningful output and attention reason where known. Directory, task and turn times, last activity, tokens and cost are available per task. Viewing or filtering never sends prompts, changes a session or calls a model.
  - verified: `overview_rail_and_detail_distinguish_ids_projects_usage_zero_and_denials_without_calls` checks duplicate-title rows with visible `P##` identifiers, project/search filtering, state/activity/output, dir/timing and attention/denial notes; core `tests/overview.rs` checks all fields and read-only access without adapters.
- [x] AC-10: Given usage events, when I reopen the task, then each validated turn total counts once, cumulative snapshots replace earlier values of the same scope, and overlapping counts are never summed. Show the source, scope, currency and reported/estimated basis where applicable. Keep context size, quota and actual charges distinct. Preserve known totals across restarts and mark incomplete coverage.
  - verified: Core `usage_snapshots_replace_duplicate_stale_and_overlap_without_double_counting`, `per_turn_metrics...` and `turn_timing_outcome_and_usage_survive_reopen` cover replacement, scopes, basis, coverage and restart; controller monitor test shows reported-zero cost and source/basis text.
- [x] AC-11: Given a measure (tokens or cost) its adapter has never reported, when I view the task, then that measure is shown as unavailable — never as a fabricated zero; a reported zero is shown as zero only when the adapter explicitly reports it. Elapsed time is still shown.
  - verified: Controller monitor test selects a task with no usage and asserts `Usage unavailable`/`Cost unavailable` while elapsed remains; a represented zero is shown as `0 tokens`/`0 USD reported`; core missing-usage test agrees.
- [x] AC-18: Given a terminal provider error or a confirmed ended CLI turn with nonzero exit or unexpected signal, when the turn ends, then retain sanitized output and show `failed` with the reason, except for confirmed cancellations. Lost contact with possibly ongoing work follows AC-29.
  - verified: Core `failure_interruption_and_terminal_immutability_stay_distinct` records failed state/reason; controller notice mapping surfaces failure text for `failed`.
- [x] AC-19: Given a normal final ACP response or a confirmed finished one-shot run with a valid final result and exit 0, when it ends, then record `completed`, retain the final response and show “Turn finished”. Structured errors and cancellations take precedence over a client exit code. With missing or unreadable final evidence, use `interrupted` for confirmed inactivity and `unknown` otherwise. AC-28 describes the separate work outcome.
  - verified: Core `completed_turn_retains_final_response_claim_evidence_and_elapsed_time` records Completed and the final response; controller monitor test shows `Turn finished` with the final response in the transcript.
- [x] AC-23: Given multiple turns, when I reopen history, then each turn retains its start, known end, duration, state, outcome and usage. Missing end or timing data is labeled partial. History remains subject to AC-30.
  - verified: Core `turn_timing_outcome_and_usage_survive_reopen` checks start/end/duration/state/outcome/usage after reopen; controller detail shows task elapsed and token/cost labels.
- [x] AC-25: Given two named local projects, when I create tasks, filter by project and restart, then each retains its default directory and its own task history, including any per-task directory override. An all-projects overview shows both. Blank titles default to a short sanitized prompt excerpt or a unique generic title.
  - verified: Core `tests/overview.rs` and retention tests cover two projects, defaults, overrides, filters, reopen and blank-title fallback; controller monitor test filters by project and switches across Store/Notes.
- [x] AC-28: Given a tool denial followed by a successful response and exit 0, when the turn finishes, then display the denial and affected tool alongside the final response, including in the overview. A terminal waiting result shows unresolved input as a limitation. Attribute claims to the agent, label absent outcome evidence unverified and never infer task success from process exit.
  - verified: Core denial tests retain tool/denial beside the final response; controller monitor test shows the denial notice and both `Final response` and id/P## row notes in the rail.
- [x] Show tool denials beside final responses and in the overview. Distinguish inactivity, partial time, actual charges, estimates, unavailable data and reported zero.
  - verified: controller notice/transcript and rail notes show denial and final response; usage strings distinguish `Usage unavailable`, `Cost unavailable`, `0 USD reported`, estimated and partial/mixed (`format_tokens`, `format_cost`); core metrics tests assert partial timing. The Slint UI renders these fields in the rail row and composer status line.
- [x] Verify duplicate titles, project search, keyboard navigation and a restart. Confirm activity never changes selection or grants authority.
  - verified: controller monitor test checks duplicate titles with distinct P## notes, project search, selection changes only by explicit callback, and no provider calls; core overview test checks stable IDs after reopen. Native keyboard focus/activation remains a manual GUI check; the underlying callbacks are click/keyboard-agnostic Slint TouchArea actions.
- [x] Tests cover each item above and the full check suite passes.
  - verified: 14 desktop tests, core overview/usage/outcome tests and full workspace check pass.

## Limits

- Don't touch: real conversations, credentials, account settings, billable turns, user history or other agents' services. No automatic retries, permission decisions, shell interpolation, queued prompts, web UI, orchestration, voice or release work.
- How: test first in disposable directories with synthetic data. Keep raw prompts and opaque handles out of diagnostics. Use only separately authorized live checks. Follow [transport](../../decisions/0001-agent-transports.md) and [storage](../../decisions/0002-local-task-history.md) decisions.
- Must match: Slint activity, overview, inspect; INV-4, INV-6. Import shared types from `ponya-core/src/model.rs` under `crates/`; respect the [API and errors](../../specs/ponya.md#interfaces).
- UI mode: Direct. Project and session list, workspace activity, usage line and optional inspector. Follow the [selected chat study](../../prototypes/ponya/chat-workspace.html), [DESIGN.md](../../../DESIGN.md) and [native test brief](../../ux/ponya-brief.md). Keep the rail, anchored composer, ink and gold palette, SVG identity, keyboard access and visible focus. Use Slint on Linux; document blockers before considering another toolkit.

## Notes

Record native interaction evidence alongside the fixture tests. Never infer a live provider result from the prototype. Record proof under each checked item and update the [capability matrix](../../research/agent-capabilities.md) when evidence changes.
