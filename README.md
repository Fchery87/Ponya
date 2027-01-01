# Ponya

Ponya is a chat-first desktop workspace for running coding agents in parallel on Linux. The goal is to keep one conversation in focus while showing which other tasks need attention, what each agent did, and what it reported for usage and cost.

**Status:** All 24 delivery tickets are built and fixture/native-verified. Live OpenCode/AGY model turns, real shared-service behavior, paid validation and release checks have not been run; those gates are tracked in [docs/research/agent-capabilities.md](docs/research/agent-capabilities.md) and [docs/research/security-review-2027-01-01.md](docs/research/security-review-2027-01-01.md).

## Run locally

```sh
# Synthetic core workspace with two projects and an in-process demo adapter.
cargo run --locked -p ponya-desktop -- --demo

# Accelerated native Slint trial on synthetic sessions (10-minute, 6-stream model).
cargo run --locked -p ponya-desktop -- --trial
```

The default binary opens the real private store (`$XDG_STATE_HOME/ponya`) with the shipped OpenCode and Antigravity ACP presets. Trusted user presets can be placed in `$XDG_CONFIG_HOME/ponya/presets.json` (fallback `~/.config/ponya/presets.json`); invalid entries are reported as diagnostics. No live provider turn is sent by the demo, trial or automated checks.

## Implementation

- Rust and Slint for the native Linux desktop interface.
- OpenCode and Antigravity through the Agent Client Protocol (ACP) over stdio, with explicit one-shot structured CLI presets (resume disabled).
- Private SQLite history with bounded retention, redaction, scoped usage reporting and explicit recovery.

See the [implementation plan](docs/ponya-plan.md), [design system](DESIGN.md), [technical specification](docs/specs/ponya.md), [ticket plan](docs/ponya-plan.md) and [roadmap](docs/roadmap.md). The original HTML prototypes live in `docs/prototypes/ponya/` for design review only.
