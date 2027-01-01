# Ponya implementation plan

[Approved specification](specs/ponya.md#design) · [Visual system](../DESIGN.md) · [Capability matrix](research/agent-capabilities.md) · [UX validation](ux/ponya-brief.md)

Start with 01. Then run 02, 03 and 04 in parallel. Each ticket has one owner for its listed checks. Use a fresh session per ticket. Choose only tickets with all blockers landed, up to three independent workspaces at once. Check file overlap before parallelizing. Status and proof live in the individual tickets.

| Ticket | Goal | Direct blockers | AC numbers |
|---|---|---|---|
| [01](tickets/ponya/01-contract.md) | Define the Rust and SQLite contracts | none | Prerequisite |
| [02](tickets/ponya/02-private-projects.md) | Open private storage and save projects | 01 | Prerequisite |
| [03](tickets/ponya/03-safe-output.md) | Filter and bound untrusted agent output | 01 | 22 |
| [04](tickets/ponya/04-slint-trial.md) | Validate the native chat layout under load | 01 | Prerequisite |
| [05](tickets/ponya/05-preflight.md) | Validate presets and preview launch settings | 02, 03 | 2, 3, 4 |
| [06](tickets/ponya/06-dispatch.md) | Dispatch one instruction per explicit send | 05 | 1, 20, 21, 31 |
| [07](tickets/ponya/07-stream-history.md) | Stream ordered events across independent tasks | 06 | 5, 6 |
| [08](tickets/ponya/08-outcomes.md) | Record terminal evidence and elapsed time | 07 | 18, 19, 28 |
| [09](tickets/ponya/09-stop.md) | Handle requests and stop only the intended turn | 08 | 12, 13, 14, 17 |
| [10](tickets/ponya/10-recovery.md) | Reconcile interrupted sessions after restart | 09 | 15, 29 |
| [11](tickets/ponya/11-resume.md) | Resume only verified existing conversations | 10 | 7, 8, 16, 24 |
| [12](tickets/ponya/12-usage.md) | Reconcile turn totals and session snapshots | 08 | 10, 11, 23 |
| [13](tickets/ponya/13-retention.md) | Bound local history and preview clearing | 08 | 30 |
| [14](tickets/ponya/14-overview.md) | Read workspace activity across projects | 09, 12 | 9, 25 |
| [15](tickets/ponya/15-compose.md) | Start a chat from the native project rail | 04, 06 | 1, 2, 3, 4, 20, 21, 26, 27 |
| [16](tickets/ponya/16-reader.md) | Preserve reading position during live updates | 15, 07 | 6, 22 |
| [17](tickets/ponya/17-controls.md) | Stop and resume safely from the composer | 16, 11 | 7, 8, 12, 13, 14, 15, 16, 24, 29, 31 |
| [18](tickets/ponya/18-monitor.md) | Show outcomes and costs in the native overview | 14, 16 | 9, 10, 11, 18, 19, 23, 25, 28 |
| [19](tickets/ponya/19-privacy.md) | Confirm history changes in the desktop app | 13, 16 | 30 |
| [20](tickets/ponya/20-acp.md) | Exercise the ACP lifecycle over stdio | 11, 12 | 6, 13, 17, 22 |
| [21](tickets/ponya/21-opencode.md) | Bind OpenCode to the ACP adapter | 20 | 1, 7, 17, 26, 27 |
| [22](tickets/ponya/22-antigravity.md) | Bind Antigravity to the ACP adapter | 20 | 1, 7, 17, 26, 27 |
| [23](tickets/ponya/23-structured-cli.md) | Exercise explicit structured CLI presets | 10, 12 | 17, 18, 19, 21, 28, 31 |
| [24](tickets/ponya/24-acceptance.md) | Verify the integrated Linux workspace | 17, 18, 19, 21, 22, 23 | 32 |

## Evidence required

Core tickets verify behavior and returned data through Rust. Desktop tickets independently verify visible behavior and keyboard operation. Provider tickets prove transport behavior with controlled peers. Shared criteria must pass in each assigned scope. Keep unverified real provider capabilities disabled and label each remaining gap in the matrix. Request separate permission for any live turn, including subscription usage. Passing the fixture suite alone cannot establish release readiness.

The Slint trial gates desktop implementation. Record failures against the UX targets before considering egui. Run the final security and accessibility checks before proposing a release.
