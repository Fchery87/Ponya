# AGENTS.md

Read this first. It is the source of truth for how to work in this repo. Keep it under about 250 lines; move anything longer into a docs folder and link it.

A subfolder may have its own short `AGENTS.md` for local conventions. The nearest one wins on conventions; the Boundaries below always apply.

## What this is

Ponya is a personal Linux desktop environment for parallel coding agents. Open on the selected chat, keep its composer available, and surface work that needs attention across projects. Tickets 01–24 are built with fixture and native Wayland acceptance evidence; live provider turns, manual clipboard/screen-reader checks and release work remain separately gated. See the [ticket plan](docs/ponya-plan.md).

## Stack

Rust workspace, native Slint UI on Omarchy/Linux, private SQLite state. OpenCode and Antigravity via ACP over stdio with explicit structured CLI presets. Trusted user presets load from `$XDG_CONFIG_HOME/ponya/presets.json` (fallback `~/.config/ponya/presets.json`). Versions and live capability limits are in [the provider matrix](docs/research/agent-capabilities.md). No hosting or frontend server.

## Map

- [Approved specification](docs/specs/ponya.md) and [implementation tickets](docs/ponya-plan.md) define delivery. [Roadmap](docs/roadmap.md) separates future work.
- [UX brief](docs/ux/ponya-brief.md) defines scenarios and native performance checks. HTML in `docs/prototypes/ponya/` is for design review only.
- `crates/ponya-desktop` hosts the core-backed native Slint app (`ui/app.slint`, `ui/ponya.svg`, `ui/landscape.svg`). `--demo` runs the in-process synthetic adapter; `--demo-ui`/`--trial` preserve the ticket-04 prototype trial. Trial and ticket-24 native observations: [docs/research/slint-trial.md](docs/research/slint-trial.md). Acceptance findings: [security review](docs/research/security-review-2027-01-01.md).

## Architecture and data

- **Layers:** Slint owns drafts, focus and UI state. Core validates explicit commands and schedules per-task workers. Adapters translate wire evidence. Only the core writer mutates SQLite. Keep provider I/O outside transactions.
- **Data shapes:** crates/ponya-core/src/model.rs owns Project, Preset, Task, Binding, Turn, Request, Event, Usage and Retention. Sibling api.rs, adapter.rs and store.rs own the API, transport trait and persistence respectively. Import types from their single home. See the [design](docs/specs/ponya.md#data-model).
- **Schema changes:** schema v1 lives in crates/ponya-core/migrations/001_init.sql; use forward numbered additive transactional migrations. Reject writes to a newer schema.
- **Units and formats:** positive non-reused i64 local IDs, one UUID per send, opaque provider identities, canonical directories, UTC milliseconds, monotonic durations in milliseconds, exact decimal currency amounts with explicit scope and source. Missing measures remain unavailable.
- **UI design:** [DESIGN.md](DESIGN.md), [chat study](docs/prototypes/ponya/chat-workspace.html) and [approved SVG](docs/prototypes/ponya/ponya.svg). Keep the persistent composer, searchable rail, stable focus and accessible text plus icons. Slint requires a native trial before full UI development.
- **Example to copy:** project save/reopen in `crates/ponya-core/src/core.rs` (`Core::save_project_sync` / `projects_sync`) through `store.rs` (`Store::read` / `commit`); tests in `crates/ponya-core/tests/projects.rs`.

## Commands

The native Slint executable defaults to the real private state store and registered ACP/CLI adapters. `cargo run --locked -p ponya-desktop -- --demo` opens a temporary synthetic core workspace, and `--trial` runs the accelerated prototype trial. No live provider turns are used by these checks. No CI is configured. If added, CI runs the same check command.

| Task | Command |
|---|---|
| Fetch dependencies | `cargo fetch --locked` |
| Run locally (synthetic core workspace) | `cargo run --locked -p ponya-desktop -- --demo` |
| Run prototype trial | `cargo run --locked -p ponya-desktop -- --trial` |
| Test (all) | `cargo test --locked --workspace` |
| Test (one file) | `cargo test --locked -p ponya-core --test contract` |
| Lint | `cargo clippy --locked --workspace --all-targets -- -D warnings` |
| Format | `cargo fmt --all -- --check` |
| Type check | `cargo check --locked --workspace --all-targets` |
| Build | `cargo build --locked --workspace` |

The Shipwright check command is run from AGENTS.md by ticket checks. Record native GUI observations separately.

## Shipwright workflow

Work moves through the Shipwright skills. Each skill ends with a `Next:` line naming the step after it.

- **Starting or resuming:** read the tickets' `Status` lines and the newest handoff note first.
- **New feature:** `sharpen`, `write-spec`, `prototype-ui` (screens), `design-solution` (data or several tickets), `cut-tickets`. The plan is committed before any ticket starts.
- **Small change** (a clear bug, or one or two files, and nothing about auth, permissions, money, personal data, stored data, a public interface or security settings): no spec or ticket. Test it where behavior could break, run the check command, read your own diff.
- **One ticket:** `build-ticket`, `review-change`, `ship-it`. **"Build the tickets":** `autopilot`.
- **Broken, cause unknown:** `debug-loop`.
- **The plan is wrong, or something is added mid-build:** change the spec and the remaining tickets (`write-spec`) before more code.
- **Found on the side:** save it as a ticket marked `proposed`.
- **Each ticket gets a fresh session.** After your context is summarized, reload the skill you were using and re-read the ticket.

## Conventions

- Test at the core boundary with temporary state, a fake clock and scripted peers. Exercise failure, replay and restart cases. Keep live provider evidence separate from fixture results.
- Attribute work claims to the agent. Treat stop intent, confirmed cancellation and uncertainty separately. Never manufacture a successful result from a client exit.
- Redact before storing or displaying history. Use explicit process arguments and framed stdin. Keep raw conversation data and protocol frames out of logs.

## Boundaries

Never do these without a human's explicit yes:

- Merge to the main branch, except autopilot's merges of green ticket PRs (see Autopilot).
- Change anything in production, or run against production data.
- Edit or delete migrations that have already shipped.
- Add, remove or upgrade a dependency without running `vet-dependency`.
- Commit secrets, credentials, or personal data.
- Run real model turns or spend quota, alter credentials, clear real history, publish, push or release. Get explicit permission for each and complete security review before release.

V1 excludes auto-approval, permission changes, hidden retries, queued or mid-turn prompts, session recreation on resume, shared service termination, web UI, orchestration, context transfer and voice. A changed scope requires a dated specification decision.

## Decisions

- [0001: ACP and explicit structured CLI transport](docs/decisions/0001-agent-transports.md)
- [0002: Local SQLite history and session ownership](docs/decisions/0002-local-task-history.md)

## Shipwright settings

- Shipwright version: 0.5.0 <!-- which version of the skills this file matches; upgrade-project.sh updates it -->
- Specs live in: `docs/specs/`
- Tickets live in: `docs/tickets/` (local files)
- Decisions live in: `docs/decisions/`
- Glossary: `docs/GLOSSARY.md`
- Handoffs and retros: `docs/handoffs/`, `docs/retros/`
- Main branch: `main`
- Sync style: rebase <!-- or merge -->
- Commits on ticket branches: yes <!-- agents may commit the plan and each ticket locally; pushing still needs a yes. Or no: every commit waits for one -->
- Check command: `cargo fmt --all -- --check && cargo check --locked --workspace --all-targets && cargo clippy --locked --workspace --all-targets -- -D warnings && cargo build --locked --workspace && cargo test --locked --workspace`
- Autopilot: on <!-- or off: every merge then waits for a person's yes -->
- Autopilot cap: off <!-- or a limit for a whole run, e.g. 8 tickets or 2M tokens -->
- Parallel lanes: up to 3

## Autopilot

"Build the tickets" runs the `autopilot` skill, which merges each ticket's PR once it is green and holds the current rules and limits.
"Pause autopilot" stops it for one build; `Autopilot: off` in the settings turns it off for good.

## Lessons

Short rules learned the hard way. Newest last. Format: "Do X when Y, because Z. (date, scope: repo or a folder, review: date)". Fold duplicates; promote repeat lessons into Conventions.

- Carry the resolved canonical executable from preflight into adapter spawns and bindings; re-searching PATH at spawn can run a workspace-shadowed binary. (2027-01-01, scope: repo, review: 2027-01-01)
- Never copy raw malformed protocol bytes into persisted diagnostics; emit a fixed reason and byte count so opaque handles or prompts cannot leak. (2027-01-01, scope: repo, review: 2027-01-01)
