# Ponya: UX brief for the first prototype

**Goal:** After time away, the user can tell which agent needs attention, what happened, and the next safe action without reopening every conversation. Target: identify the blocked task and its reason in five seconds in the six-task scenario below. Validate with a person once there is a prototype.

## Chat workspace revision

For a developer working with several local agents, the first action is to type in the selected conversation or start a new one. The [chat study](../prototypes/ponya/chat-workspace.html) keeps the project rail and chat side by side. The composer remains visible during work, while reading history and during recovery. Each conversation keeps its own draft. A draft never enters a queue. Only a deliberate send starts a turn. Check that the user can reach chat on launch and switch sessions mid-draft without losing text or accidentally sending it.

The name refers to the Dantò ponya, a ceremonial dagger used in Haitian Vodou to honor and serve Ezili Dantò. The original, stylized blade mark takes its cue from the form of the object. The palette and landscape are design choices. Avoid using sacred symbols as interface decoration.

## Interaction principles

1. **Understand the workspace at a glance.** Keep project, title, activity, attention reason and last meaningful update readable together. Give pending requests and uncertain stops priority. Keep stable ordering while reading. Text and icons convey status without relying on color.
2. **Give each task an identity and purpose.** Keep the title, project, preset, model and working directory attached to its history. Show a short stable identifier. Try two identical task titles and verify they remain distinguishable after restart. Show full paths and session recovery details on demand.
3. **Keep common actions short.** From a project, open New Task with its directory prefilled. Support keyboard-only selection, launch, inspection, Stop and eligible follow-ups. Explain disabled actions. Preserve draft input after validation errors. Guard against duplicate submits.
4. **Preserve focus.** Updates never move keyboard focus, switch tasks, or move the reading position while inspecting earlier output. A new-output indicator offers a return to the latest message. Preserve text selection and copyable code. Support visible focus, meaningful labels, reduced motion and legible scaled text.
5. **Show the evidence.** Distinguish a finished turn, a denied tool, an agent's report and an unverified outcome. “No update for 4 min” describes silence. Reserve “Waiting on you” for a real request. Show usage source, currency and missing values; never imply that an estimate was charged.

## Journeys to compare in each direction

| Journey | What to demonstrate | Spec |
|---|---|---|
| First launch | Empty workspace → choose a project directory → discover presets → repair a missing executable or sign-in requirement without losing the prompt. | AC-1–4, 20, 25–26 |
| Parallel launch | Choose a model, change to one without effort settings, check permission mode and see which tasks share this directory before launching. One submission creates one task. | AC-5, 16–17, 26–27, 31 |
| Attention | Locate the pending permission and the finished turn with a denied tool. Inspect final text and the reason. No in-app approval or automatic retry. | AC-9–12, 19, 24, 28 |
| Recovery | Stop a waiting task; show pending and unconfirmed cancellation. On confirmation, resume the same eligible conversation with an explicit instruction after external settings changes. A lost session gives an explanation. | AC-7, 13–15, 29 |
| Reading | Scroll back, select and copy a code block while another session streams. Return to new output. Switch projects and return to history after restart. | AC-6, 23, 25, 30, 32 |

## Shared scenario for the prototypes

Use the same synthetic snapshot in all three. Model labels below are fixture names. “Store” tasks 1–3 share `/work/store`; task 4 uses `/work/store-docs`. The other tasks belong to “Notes” at `/work/notes`.

| Task | Agent · model | State and latest evidence | Active time · tokens · cost |
|---|---|---|---|
| 1. Check checkout totals | OpenCode · A | Running · reading `totals.rs` · 3 s ago | 2m 11s · 2,400 · unavailable |
| 2. Check checkout refunds | OpenCode · A | Waiting on you · command permission for refund tests · 38 s ago | 1m 43s · unavailable · unavailable |
| 3. Check checkout taxes | OpenCode · B | Running · last output “Tracing VAT rounding” · 4 min ago | 6m 10s · 6,005 · USD 0.04 reported |
| 4. Review tax guide | AGY · C | Turn finished · permission denied · “Could not run the examples.” | 49s · 1,130 · unavailable |
| 5. Index notebook titles | AGY · C | Stop unconfirmed · connection lost · last activity 12 s ago | Last known 3m · unavailable · unavailable |
| 6. Review export format | OpenCode · B | Turn finished · agent reports “12 tests passed.” | 34s · 860 · USD 0.00 reported |

For task 2 show “This agent needs command permission. Ponya cannot approve it. Stop this turn, review your CLI settings, then resume if available.” For task 5 explain the risk of duplicate work and withhold resubmission. Include separate examples of a failed launch, a confirmed stop with resumable history, history truncation and an unavailable session.

## Evaluation and Slint validation

Evaluate the revised chat workspace against the three earlier studies for task recognition, recovery clarity, reading comfort and keyboard use. Avoid decorative charts that displace the task purpose or the last update.

Before committing to the native implementation, exercise Slint on Linux/Wayland with synthetic events. This is a future validation plan, not a result:

- Stream six tasks together for ten minutes with a 10,000-line history in the selected task. Include Markdown, code, updates to one tool call, errors and multi-line diagnostics. Check ordering, bounded retention, scroll position and copy fidelity.
- Navigate by keyboard, resize and collapse panes, inspect custom components, change display scale (100%, 150%, 200%) and check focus, contrast and clipping. Test a narrow tiled window and a full-size desktop.
- Record hardware, compositor, event rate, memory over time and input-to-paint latency. Proposed targets: 95th-percentile interaction latency under 100 ms and memory settling after retention limits apply. Investigate sustained growth or dropped output. Document blockers before deciding whether to test the egui fallback.
