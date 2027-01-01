# Spec: Ponya

Status: agreed (2027-01-01), amended 2027-01-01 after product review; all 24 tickets built and fixture/native accepted 2027-01-01 (live provider, manual accessibility/performance and release gates remain open)

Related: [Katana research](../research/max-blade-katana.md) · [Capability matrix](../research/agent-capabilities.md) · [Transport decision](../decisions/0001-agent-transports.md) · [UX brief](../ux/ponya-brief.md) · [Glossary](../GLOSSARY.md) · [Roadmap](../roadmap.md)

## Problem

Returning to several agents across projects takes too much reading. Similar
tasks look alike, blocked work is easy to miss and a successful CLI exit can
hide an operation that never ran. Usage figures can describe different scopes.

## Goal

In one personal Linux desktop app, launch parallel tasks, see which need
attention and why, inspect evidence, stop a turn and resume the right
conversation. Preserve project history and clearly label usage and costs.

## Decisions

- 2027-01-01: Personal-first native Rust/Slint desktop app for Omarchy/Linux. Keep the toolkit portable. Validate rich streaming output and accessibility before committing to Slint; document a failed trial before considering egui.
- 2027-01-01: Use existing OpenCode and AGY accounts and generic presets. Keep a read-only text overview, explicit per-task directories, nonblocking conflict warnings, no mid-turn steering or permission approvals. Review CLI settings externally before resuming blocked work.
- 2027-01-01 amendment: User approved the review recommendations. [ADR 0001](../decisions/0001-agent-transports.md) replaces the one-process-per-turn assumption with ACP first and structured CLI fallback. AC-1, 5–7, 12–15, 17–19, 21–24 now distinguish transport, turn, outcome and recoverability. Confirmed stops and failures can resume when a valid session survives. AC-9–11 and 16 now expose meaningful activity, scoped usage and early conflicts.
- 2027-01-01 amendment: AC-25–32 cover projects, model and effort controls, permission visibility, outcome evidence, uncertain cancellation, private bounded history, duplicate submissions and focus. The [roadmap](../roadmap.md) keeps conversational supervision, handoffs, delegation and voice beyond v1.

## User stories and acceptance criteria

One task owns an ordered history of turns, with at most one active turn.
Active: `running`, `waiting-on-you`, `stopping`. Inactive: `completed`,
`failed`, `killed`, `interrupted`. `unknown` means execution could still be
active. Ended turns retain their state. The task shows its latest turn plus
separate outcome evidence and resume eligibility. The UI labels `completed`
“Turn finished” and `killed` “Stopped”. A missing optional field or quiet
stream alone never implies a stalled task, a permission wait or a disconnect.

Turn time runs from dispatch until termination, including waits. Task time
sums turn durations and excludes gaps between turns. Freeze at last confirmed
activity on contact loss, label partial time, and reconcile when possible.
Last activity is the last live output, tool, usage or state event, excluding
history replay. GUI presentation and core assertions are checked separately.

### 1. As the user, I want to launch parallel agent tasks, so that several agents work at once under one watch.

- AC-1: Given an available preset, valid directory and prompt, when launch succeeds, then the adapter receives one instruction in that directory and the task appears as `running` until a later event changes it.
- AC-2: Given an empty or whitespace-only prompt, when I launch, then the
  launch is rejected with a visible error and no task or subprocess is created.
- AC-3: Given a working directory that does not exist or is not a directory,
  when I launch, then the launch is rejected with a visible error and no
  task or subprocess is created.
- AC-4: Given a preset whose binary is missing from PATH, when I launch, then
  a visible error names the missing binary, no subprocess is started, and
  other running tasks are unaffected.
- AC-5: Given two concurrent tasks, when one emits events, finishes or crashes, then its history remains separate and the other continues accepting updates.

### 2. As the user, I want to watch live output and steer a task, so that I can follow and redirect agents without switching terminals.

- AC-6: Given interleaved streams, when I subscribe or open history, then retained events have task, turn, source and per-task sequence in observation order, preserving order within each stream. Events from before subscription remain accessible within retention limits. Loading a session never duplicates replayed output or usage.
- AC-7: Given a task whose latest turn is confirmed inactive and whose transport guarantees existing-session-only resume, when I send a follow-up, then Ponya targets its exact adapter, transport, workspace and session ID, appends one new turn and retains prior history and totals. Missing, mismatched or unsupported sessions produce an explanation and no prompt, new session or “continue latest” fallback. Disable resume if the transport can recreate a missing ID.
- AC-8: Given an empty follow-up prompt, when I send it, then it is rejected
  with a visible error and nothing is sent to the subprocess/session.
- AC-24: Given an active or `unknown` turn, when I submit a follow-up, then Ponya explains why the previous turn must first be confirmed inactive. Nothing is queued or sent. A pending question or permission request receives no user decision from Ponya.

### 3. As the user, I want one supervisor view over all tasks, so that I can see who is working, done, stuck, or waiting on me.

- AC-9: Given tasks with identical titles and settings, when I inspect the supervisor, then each has a distinct visible identifier stable across restarts. Show project, title, preset, model, execution state, current activity, latest meaningful output and attention reason where known. Directory, task and turn times, last activity, tokens and cost are available per task. Viewing or filtering never sends prompts, changes a session or calls a model.
- AC-10: Given usage events, when I reopen the task, then each validated turn total counts once, cumulative snapshots replace earlier values of the same scope, and overlapping counts are never summed. Show the source, scope, currency and reported/estimated basis where applicable. Keep context size, quota and actual charges distinct. Preserve known totals across restarts and mark incomplete coverage.
- AC-11: Given a measure (tokens or cost) its adapter has never reported,
  when I view the task, then that measure is shown as unavailable — never
  as a fabricated zero; a reported zero is shown as zero only when the
  adapter explicitly reports it. Elapsed time is still shown.
- AC-12: Given a running turn, when a confirmed live request arrives, then show `waiting-on-you`, the reason, external settings guidance and Stop. Repeated notifications keep a single request visible. Clear it on observed continuation, cancellation or turn end. A denied or expired request stays visible as outcome evidence. Late requests cannot override `stopping` or an ended turn, or enable a second Stop.

### 4. As the user, I want to kill and resume tasks, so that I can stop runaway agents and pick work back up.

- AC-13: Given a running or waiting turn, when I stop it, then target only that turn, show `stopping` and mark `killed` only after confirmed cancellation. If a normal result wins the race, keep that result. Other tasks and shared provider services remain available.
- AC-14: Given an inactive turn, a pending stop or a nonexistent task ID, when I request Stop, then return an explanatory error without sending a second request or changing state.
- AC-15: Given a restart, when history opens, then preserve ended turns and reconcile previously active or unknown turns by exact identity. Restore verified live state, retain a confirmed end, use `interrupted` for confirmed inactivity without a result and `unknown` for uncertainty. Never resubmit automatically.

### 5. As the user, I want a warning when parallel tasks share a directory, so that I notice collision risk without being blocked.

- AC-16: Given another active or unresolved task with the same canonical directory, when I choose a launch directory or prepare to resume in the original directory, then name the conflicting tasks before submission. Recheck on dispatch, include any new conflicts in the result and allow launch without extra confirmation. Exclude the task being resumed.

### 6. As the user, I want agents to keep their own CLI permission behavior, so that Ponya never silently widens what an agent may do.

- AC-17: Given any preset, when starting, resuming, waiting or stopping, then Ponya introduces no permission widening via arguments, environment, config or protocol. Only explicit submissions send prompts. No request receives an allow, deny or answer choice. On user Stop, ACP pending permissions receive only the required `cancelled` outcome. Protocol setup and control messages never submit work.

### 7. As the user, I want failures preserved and explained, so that a crashed agent doesn't lose its output or take Ponya down.

- AC-18: Given a terminal provider error or a confirmed ended CLI turn with nonzero exit or unexpected signal, when the turn ends, then retain sanitized output and show `failed` with the reason, except for confirmed cancellations. Lost contact with possibly ongoing work follows AC-29.
- AC-19: Given a normal final ACP response or a confirmed finished one-shot run with a valid final result and exit 0, when it ends, then record `completed`, retain the final response and show “Turn finished”. Structured errors and cancellations take precedence over a client exit code. With missing or unreadable final evidence, use `interrupted` for confirmed inactivity and `unknown` otherwise. AC-28 describes the separate work outcome.

### 8. As the user, I want sensible defaults and configurable presets for supported protocols.

- AC-20: Given no working directory supplied at launch, when I launch, then
  the task runs in Ponya's configured current-project directory (the same
  default the GUI pre-fills), shown on the task.
- AC-21: Given a trusted user preset for an existing adapter with a name, executable and supported arguments, when I list and select it, then it launches per AC-1 without core changes. Reject project-supplied Ponya presets, unsupported flags and permission overrides. Pass prompts and paths literally without shell interpolation or option injection.
- AC-22: Given malformed or oversized output, when it arrives, then retain a bounded sanitized diagnostic marked unparsed or truncated, keep the application responsive and isolate other tasks. Unreadable terminal evidence never implies success.
- AC-23: Given multiple turns, when I reopen history, then each turn retains its start, known end, duration, state, outcome and usage. Missing end or timing data is labeled partial. History remains subject to AC-30.

### 9. As the user, I want to return to a project and choose how its agents run.

- AC-25: Given two named local projects, when I create tasks, filter by project and restart, then each retains its default directory and its own task history, including any per-task directory override. An all-projects overview shows both. Blank titles default to a short sanitized prompt excerpt or a unique generic title.
- AC-26: Given provider choices, when I select a preset or model, then show applicable model and effort options, clear incompatible choices and record the effective selection per turn. Label provider defaults explicitly. A stale explicit selection yields an error before prompting, preserving the draft.
- AC-27: Given a selected preset, when preparing launch or resume, then display its transport and known effective permission mode. Label unverified settings unknown and warn about automatic actions where applicable. Missing authentication or an incompatible transport gives actionable guidance; Ponya never silently changes mode, transport or credentials.

### 10. As the user, I want clear evidence about outcomes, safe recovery and private history.

- AC-28: Given a tool denial followed by a successful response and exit 0, when the turn finishes, then display the denial and affected tool alongside the final response, including in the overview. A terminal waiting result shows unresolved input as a limitation. Attribute claims to the agent, label absent outcome evidence unverified and never infer task success from process exit.
- AC-29: Given a lost connection or an unconfirmed stop past the adapter deadline, when checking status, then show `unknown`, the last evidence and possible continued work. Block repeat dispatch on this task until reconciliation. Permit a targeted Stop only with verified live identity. Client termination alone cannot confirm a shared service stopped work.
- AC-30: Given output containing a recognized credential fixture and a configured local history limit, when saving and reopening, then user-only storage contains redacted text, including titles and diagnostics, and no credential fixture. Bound stored content and mark omissions. Both pruning and manual clearing preserve active and `unknown` bindings until reconciliation. Changing retention or clearing selected local history requires explicit action with scope shown; provider records remain separate.
- AC-31: Given repeated activation of the same submission, when handled concurrently, then create at most one turn and dispatch at most one instruction. A lost acknowledgement triggers reconciliation without automatic retry, including across transports.

### 11. As the user, I want to read and operate Ponya without losing my place.

- AC-32: Given streaming updates, when I scroll back, select code or type in another task, then focus, selection, reading position and draft remain intact. I can copy code, return to new output and operate launch, inspection, Stop and follow-up with the keyboard. Attention states remain distinguishable without color.

## Test seams

- **Core:** check AC-1–31 through the `ponya-core` Rust library for state, actions, events, persistence and errors. Inject a clock and reopen a temporary store to reproduce deadlines, partial durations and restart recovery.
- **Fixtures:** use controllable fake ACP peers and CLI processes. Record sanitized RPC messages, arguments, working directory, environment changes and stdin. Exercise concurrent streams, replay, unknown IDs, blocked tools, dropped acknowledgements, stop races, soft denials and a client exiting while its provider stays active. Automated tests require no paid tokens, credentials or subscription.
- **Provider capability gate:** before adapter tickets, record per-version evidence in the [matrix](../research/agent-capabilities.md). Exercise supported paths with sanitized examples. Mark unvalidated paths unavailable and test fallbacks. Any check requiring a live model turn needs separate quota or spending approval. Protocol advertisements alone cannot establish that work stopped or was billed.
- **Live GUI:** check AC-32 and every presentation requirement in AC-1–31 through the [UX journeys](../ux/ponya-brief.md) using local fixtures. Confirm keyboard, focus and accessibility behavior in the native window.

## Design

Approved: 2027-01-01

The owner approved the visual direction, technical design and defaults, including [ADR 0002](../decisions/0002-local-task-history.md). Approval covers the [implementation plan](../ponya-plan.md) within this design. Live model turns, credential changes, deleting user data and release require separate permission.

### UI

Mode: **Direct** revision · [Chat workspace](../prototypes/ponya/chat-workspace.html). The owner approved the chat-first layout, midnight indigo and warm gold palette, and [upright emblem and custom lettering](../prototypes/ponya/ponya.svg). [DESIGN.md](../../DESIGN.md) records the approved direction. The [first chat study](../prototypes/ponya/chat-workspace-v1.html) preserves the previous branding.

Follow the requested [Katana layout and T3 Code reference](../research/max-blade-katana.md#layout-references-for-the-chat-revision). Keep agent chat central, with a persistent composer, searchable project rail and optional session details. Drafts remain local during active turns. The workspace overview remains read-only. This is a conversation with the selected agent; conversational supervision remains on the roadmap.

[Earlier explorations](../prototypes/ponya/index.html) use the six tasks and recovery steps from the [UX brief](../ux/ponya-brief.md). The standalone HTML studies simulate state locally; the product remains native Rust + Slint. Native validation must exercise rich output, performance, keyboard access, copying and Wayland scaling.

- [A · Mission Control](../prototypes/ponya/mission-control.html) — scan status and resource use across projects; expand a row in place.
- [B · Developer Workspace](../prototypes/ponya/developer-workspace.html) — choose a task from its project, read the conversation and inspect the session together.
- [C · Intelligence](../prototypes/ponya/intelligence.html) — review pending decisions first, then open a focused conversation. The briefing uses recorded events only.

### Builds on

New project. The [glossary](../GLOSSARY.md), [transport decision](../decisions/0001-agent-transports.md), [capability matrix](../research/agent-capabilities.md), [UX brief](../ux/ponya-brief.md) and [design system](../../DESIGN.md) define the starting point. All Rust paths below are planned. There is no application code, live database, backfill or older reader. Create schema v1 on first use; thereafter use numbered additive transactional migrations. Refuse writes to newer schemas.

One desktop process hosts Slint and `ponya-core`. The UI thread renders snapshots and sends commands. Each task has its own asynchronous adapter worker. A single core writer serializes short state changes in SQLite. Provider I/O runs outside transactions. No local server is required.

### Data model

`crates/ponya-core/src/model.rs` owns the following types. The store maps them to tables; adapters and desktop import them. `?` denotes optional. IDs are distinct positive `i64` types, allocated locally and never reused. Times are UTC `i64` milliseconds, durations and counts nonnegative `i64`. `Text` is bounded sanitized UTF-8. `Dir` is an absolute canonical OS path with reversible local encoding. `Key` is a validated identifier. Private provider IDs are opaque and excluded from UI and logs.

| Record | Fields | Authority |
|---|---|---|
| Project | `id:ProjectId, name:Text, default_dir:Dir` | User through core; changing the default affects future tasks only. |
| Preset | `id:Key, name:Text, adapter:Key, transport:ACP or StructuredCLI, executable:PathBuf, args:Vec<OsString>, model:Key?, effort:Key?` | Built-ins or trusted user config outside projects. Loaded in memory. Only adapter-approved options. |
| Task | `id:TaskId, project:ProjectId, title:Text, dir:Dir, preset:Key, next_seq:i64, omitted_through:i64` | Writer creates on first dispatch. Show `P` plus full decimal ID. Default title is a sanitized first line up to 80 characters or the ID. |
| Binding | `task:TaskId, adapter:Key, transport:Transport, executable:PathBuf, args:Vec<OsString>, version:Text, account:Key?, session:OpaqueId?, session_key:OpaqueId?` | Writer snapshots validated configuration, resolved executable and immutable task directory reference. Set session and canonical provider identity together once on verified evidence. No credentials in arguments. |
| Turn | `id:TurnId, task:TaskId, number:i64, submission:UUID, execution_id:OpaqueId?, stop_requested_at:Time?, state:ExecutionState, started:Time, last_live:Time, ended:Time?, elapsed_ms:i64, partial:bool, model:Key?, effort:Key?, policy:Text?, current:Text?, final_text:Text?, failure:Text?, outcome:Set<Evidence>` | Writer reduces normalized observations. Record the provider's exact execution identifier if validated. State names are defined above the stories. Evidence: agent claim, denial with tool, expired request, unresolved input, limitation, unverified. Unknown policy is visible. |
| Request | `turn:TurnId, key:Key, kind:permission or question, reason:Text` | Writer maintains pending requests by `(turn,key)` using adapter correlation; remove on resolution. Only live handles can send cancellation. |
| Event | `task:TaskId, seq:i64, turn:TurnId, at:Time, source:core or user or ACP or stdout or stderr, kind:prompt or output or tool or request or usage or state or diagnostic, text:Text, truncated:bool` | Writer appends sanitized live events. Sequence starts at 1 per task. The prompt is an event. |
| Usage | `task:TaskId, scope:turn or session or session_with_children or context or quota, scope_id:OpaqueId, metric:tokens or cost or used or capacity, unit:Key, amount:Decimal, basis:reported or estimated or charged, source:Key, observed_seq:i64, partial:bool` | Writer replaces validated snapshots. `scope_id` encodes the exact turn ID, binding's session key, context ID or quota window as applicable. Unit records ISO currency, tokens or provider units. Decimal uses exact base-10 encoding, never binary floats. |
| Retention | `content_bytes:i64, days:i64` | One user-controlled policy. Defaults: 100 MiB of conversation content across projects and 30 days. |

#### Invariants and enforcement

- **INV-1 · Isolation.** Enforce foreign keys including `(task,turn)` on child rows, unique `(task,number)`, `(task,seq)`, `submission` and one binding per task. A partial unique index allows at most one active or unknown turn per task. Check the original adapter, verified account where available, launch configuration, transport, directory and session before resume. Revalidate capability on version change. Reject ambiguous identity or any transport that can silently create a replacement. Never attach one live provider session to two tasks.
  The adapter derives `session_key` from the provider's session namespace and exact ID, consistently across transport aliases. Enforce a unique index on every assigned key, including late assignment. Validate the owner before delivery and cancellation. Reject ambiguous identities. For a late collision, withhold attachment and control, quarantine the conflicting handle and mark any uncertain delivery unknown. A launch without a session key requires an independently verified fresh execution handle.
- **INV-2 · Explicit send.** The UI creates one random submission UUID on activation, disables repeat activation, and retains that ID until the result is resolved. Serialize concurrent attempts for the same ID before setup. Validate prompt, directory, preset and executable before starting a process. Resolve the executable from trusted configuration or absolute PATH entries outside the workspace. Pass arguments literally; prompts travel over stdin with provider framing. Fail closed if unsupported. Recheck the directory, authentication, session, model, effort and policy at dispatch. List all other active or unresolved tasks in the same canonical directory during preparation and again inside the write transaction. Warnings never block dispatch.
- **INV-3 · Crash boundary.** Commit binding, task, running turn and sanitized prompt before the first prompt write. Only the transaction winner holds an in-memory permission to send once. A duplicate returns the existing receipt or a conflict without provider calls. No durable prompt queue. On a proven pre-delivery send failure, retain a failed turn. Ambiguous delivery becomes `unknown`, including a crash between commit and write. A failed commit prevents sending. After a later persistence failure suspend new sends, surface the failure, preserve targeted cancellation and reconcile from the last durable state. Retained submission IDs on turn summaries survive output pruning.
- **INV-4 · Order and evidence.** A worker preserves each stream's order and assigns observations to a specific turn. The writer increments `next_seq` and applies events and summaries atomically. During load, discard replay including usage until a validated live boundary; disable resume if separation is unreliable. Discard stale generations. Deduplicate live requests by key. Only confirmed requests enter `waiting-on-you`; clear on confirmed continuation, cancellation or end. Silence never changes state. Preserve denial and expiry separately from final text. A normal final result yields `completed`; terminal provider failure or confirmed failed one-shot exit yields `failed`; confirmed end lacking a reliable result yields `interrupted`. Keep terminal state immutable.
- **INV-5 · Control and recovery.** Accept Stop only for the exact running or waiting turn with verified live ownership. Atomically enter `stopping` once; cancel the session and return ACP `cancelled` for its pending permissions. Ignore late requests for state transitions. Never send an approval, denial or answer. A normal result can win the race. Only explicit cancellation evidence permits `killed`. Use 10 seconds from Stop as the confirmation deadline. Lost contact or timeout yields `unknown`; continue observing late evidence. On startup mark previously active turns unknown before permitting dispatch. A validated read-only identity check may restore a live state, confirm a result, or establish inactivity without a result. Otherwise keep unknown and block resend. Never infer inactivity from a missing process, session load or quiet stream. Do not terminate shared services.
  Commit `stop_requested_at` with the transition to stopping before sending control. Persist `execution_id` as soon as the provider supplies it. Recovery requires exact correlation between the stored execution and provider evidence. A session's latest response cannot resolve an earlier submission. Without trustworthy correlation retain `unknown`. A verified live turn with recorded Stop intent stays blocked pending confirmation; never replay cancellation on startup.
- **INV-6 · Measures.** Use a monotonic clock while connected, checkpoint elapsed time with live events and freeze at last evidence on contact loss. Mark uncertain intervals partial. Sum per-task durations without idle gaps. Enforce a non-null unique index on `(task,scope,scope_id,metric,unit,basis,source)` and replace only with newer observations. Verify scope ownership in the transaction; omit ambiguous samples. Only add disjoint validated final turn totals of compatible units and scope. Keep cumulative session data separate. Label incomplete coverage and distinguish explicit zero from missing. Never derive charges from estimates.
- **INV-7 · Local privacy.** Use `$XDG_STATE_HOME/ponya` (fallback `~/.local/state/ponya`), owner-only directory `0700`, files and sidecars `0600`, exclusive application lock and verified ownership. Reject unsafe links or permissions. SQLite is unencrypted. Keep drafts and raw submissions in memory only. Filter prompts, titles, output, tool data and errors before persistence or display in history. Mask authorization headers, token/password assignments, known provider key prefixes and private key blocks. Buffer partial matches across chunks; omit ambiguous overlong fields and raw malformed frames. Bound incoming frames at 1 MiB and decoded event text at 16 KiB, summaries at 4 KiB per text field. Emit a bounded diagnostic on truncation. Filters cannot recognize every secret.
- **INV-8 · Retention.** Count all stored copies of conversation content toward both limits, including prompt-derived titles, event text, request reasons, current activity, final answers, failure details and free-text evidence. Tie each copy to its original event's time and sequence. Bound each turn's evidence to fixed flags plus at most 16 tool names of 128 bytes each, with an overflow flag. Prune oldest event prefixes and their copies atomically on write, startup and daily, advancing `omitted_through` and showing a gap. Use generic labels for pruned titles and pending requests. Preserve IDs, user-entered names, project configuration, session bindings, execution facts, outcome flags, timing and usage. These metadata can outlive content; the limits do not cap database file size. Manual clear previews the exact tasks and removes all conversation content for selected inactive tasks. Skip active and unresolved tasks and report exclusions. Require explicit confirmation for policy changes or clearing. Explain provider history separately.

### Interfaces

`crates/ponya-core/src/api.rs` defines this internal asynchronous Rust API. All calls return `Result<output, Error>`. Any persistent operation can return `Store` (I/O, lock, schema or permission failure). `Missing` means an unknown local ID. `Invalid` names the bad field and reason. No raw provider errors cross this boundary.

| Call | Output | Additional errors and conditions |
|---|---|---|
| `open(state_dir: PathBuf)` | Core handle after migration and restart guard | `AlreadyOpen` for another owner. |
| `projects()`; `save_project(id: ProjectId?, name: String, dir: PathBuf)` | Project list; saved Project | Save: `Missing`, `Invalid` for blank name or invalid directory. |
| `presets()` | Validated presets and per-entry diagnostics | `Config` for unreadable user configuration. Ignore workspace definitions. |
| `prepare(target: Target, selection: Selection)` | Supported models and efforts, effective defaults, transport, policy or unknown warning, shared task IDs and titles; no prompts | Validation and setup errors below. Changing model clears unsupported effort. |
| `send(submission: UUID, target: Target, selection: Selection, prompt: String)` | Receipt with task ID, turn ID, delivery status and rechecked conflicts | Setup errors, `Invalid` for empty prompt, `Duplicate` on conflicting reuse. After commit return the receipt with failed or uncertain status on dispatch failure; if storage fails the original ID is used to look up the receipt. |
| `receipt(submission: UUID)` | Existing task and turn IDs with current state | `Missing` when no durable turn exists. Never triggers a send. |
| `overview(project: ProjectId?)`; `inspect(task: TaskId)` | Stable task rows for AC-9 with scoped measures; task detail with sanitized settings, ordered turn summaries, limitations and resume eligibility | `Missing`. Local snapshot reads only. |
| `history(task: TaskId, after: i64, limit: u16)`; `subscribe(task: TaskId?, after: Map<TaskId,i64>)` | Event page with omission boundary and next cursor; stream of committed changes | `Missing`, `Invalid` for invalid cursor or page size outside 1–500. Subscribe registers before catch-up and deduplicates by task and sequence; overflow signals `Resync` for snapshot and cursor reload. |
| `stop(task: TaskId, turn: TurnId)`; `reconcile(task: TaskId, turn: TurnId)` | Updated state and reason | `Missing`, `StaleTurn` on changed target; Stop also `Inactive`, `Stopping` or `OwnershipUnknown`. Inconclusive checks return unknown. |
| `preview_history(change: SetRetention(Retention) or Clear(Vec<TaskId>))`; `confirm_history(preview: PreviewId)` | Scope, exclusions, counts and policy; applied result | `Missing`, `Invalid` for empty scope or nonpositive limits, `StalePreview` on changed scope or expired/consumed confirmation. Recheck eligibility in transaction. |

`Target` is `New(project: ProjectId, preset: Key, dir: PathBuf?, title: String?)` or `Resume(task: TaskId, previous: TurnId)`. `Selection` is `(model: Key?, effort: Key?)`; absent means provider default. Setup errors for `prepare` and `send`: `Missing`, `Invalid` (including directory), `BadPreset` (unsupported adapter, flags or overrides), `BinaryMissing(name)`, `SignInRequired`, `UnsupportedTransport`, `StaleSelection`, `StaleTurn`, `Busy` (active), `OwnershipUnknown`, `ResumeUnavailable` (missing, mismatched or unsafe session) or `SetupFailed` (handshake, timeout or protocol failure). The UI retains the draft on rejection. No alternate transport is selected automatically.

`crates/ponya-core/src/adapter.rs` owns the adapter trait. Each preset selects a registered implementation. `probe(preset, dir, binding?) → capabilities` and `connect(target, selection, capabilities) → verified handle and binding` return setup errors above. `deliver(handle, turn, raw_prompt) → sent | definitely_failed | uncertain` consumes the single send permission. `observe(handle) → stream of normalized observations` maps output, requests, evidence, usage, cancellation, terminal results, malformed data and contact loss to INV-4–7. `cancel(handle, turn) → requested | ownership_unknown | contact_lost` and `check(binding, turn) → verified live state | terminal evidence | inconclusive` never submit content. Only validated capabilities are enabled. Fake peers and structured CLI fixtures use the same boundary. No provider work occurs in overview or history reads.

`crates/ponya-core/src/store.rs` owns `read(query) → snapshot` and `commit(expected_revision, changes) → revision` with `Store` and `Conflict` on stale revisions. Recheck local state after conflict without repeating provider work. `crates/ponya-desktop` alone owns Slint models, selection, per-chat drafts, scroll positions and focus. Apply updates on the UI thread in bounded batches by stable ID. A lagging view reloads committed data without moving focus or replacing selected text. Test the [native UX scenarios](../ux/ponya-brief.md#evaluation-and-slint-validation) before committing to the toolkit.

### Options and pick

Use the accepted [ACP and structured CLI decision](../decisions/0001-agent-transports.md) and [SQLite with one core writer](../decisions/0002-local-task-history.md) for atomic changes across turns, usage and retention. Per-task JSON lines would require separate crash recovery and indexing. A single writer trades some write concurrency for simpler ordering and recovery. Parallel agents run outside that writer.

### Acceptance coverage

| Criteria | Design and verification |
|---|---|
| AC-1–5, AC-8, AC-16, AC-20–21, AC-25–27, AC-31 | INV-1–3; exercise project setup, preflight, duplicate activation, parallel fixtures, conflicts and crash boundaries. |
| AC-6–7, AC-23–24 | INV-1–6, INV-8; test replay, existing-session-only resume, missing sessions and immutable turn history. |
| AC-9–11 | INV-4, INV-6; snapshot reads, identical titles, partial and overlapping usage, reported zero and unknown values. |
| AC-12–15, AC-17–19, AC-28–29 | INV-4–5; permission, denial, failure, cancellation races, deadline and restart fixtures. |
| AC-22, AC-30 | INV-7–8; malformed frames, split credentials, file modes, pruning and explicit clearing. |
| AC-32 | Cursor recovery and native UX checks for streaming, copy, keyboard operation, focus and selection. |

All 32 criteria have a design path and ticket evidence. Independent review identified additional fixture cases: collision during late session assignment, a previous turn's result after restart, interrupted Stop, duplicate usage snapshots and removal of every summary copy during pruning. These are covered by ticket tests or recorded as residual risks in the [ticket-24 security review](../research/security-review-2027-01-01.md); live provider capability and manual native rendering/clipboard/accessibility gates remain open.

### Constraints

- Do not reuse Max Blade's name, branding, assets, or copy.
- Untrusted project files can influence a CLI's own hooks and settings. Only use trusted workspaces, distinguish provider policy from Ponya configuration and never grant additional roots or client tool capabilities implicitly. A working directory provides no sandbox guarantee.
- Use explicit executable and argument boundaries. Protect local history, drafts and diagnostics from credential exposure, including truncated and malformed output. Avoid logging environment values, raw protocol frames and provider secrets. Validate limits before retaining data.
- A project, terminal result or session ID alone confers no authority to target a process. Suspend resubmission when ownership is uncertain. Require a security review before shipping.

## Out of scope

- Building our own LLM, or calling raw model APIs as the core path (v1 wraps
  existing agent CLIs/subscriptions).
- GUI mouse/keyboard-stealing computer-use; copying Katana's/CNVS's name,
  branding, assets, UI, or copy.
- Voice ("Hey Ponya", mic/STT/TTS/wake word) in v1.
- Context drag-and-drop / side-chat transfer, automatic swarm fan-out, and
  benchmark scoring/arena in v1.
- Mac/Windows builds in v1 (portable toolkit required; Linux is the target).
- Any web-UI frontend (Tauri/Electron) in v1 — Rust native GUI only.
  Overturning this requires a dated spec change under Decisions, not a
  silent build-time choice.
- Ponya-level permission auto-approval / bypass flags in v1.
- Embedded interactive PTY panes, automatic git worktrees, queued/mid-turn prompts, in-app permission decisions, conversational supervision and automatic transport retries in v1.

## Validation before release

Record Slint performance under sustained load and per-version provider evidence in the implementation tickets. Keep unverified capabilities unavailable. Record any need for separately authorized model turns; do not infer support from fixtures alone.
