# Ponya

Ponya is a chat-first desktop workspace for running coding agents in parallel on Linux. The goal is to keep one conversation in focus while showing which other tasks need attention, what each agent did, and what it reported for usage and cost.

**Status:** Design and planning are complete. This repository contains an interactive prototype and an implementation plan. The native application is still to come.

## Try the prototype

Download or clone this repository and open [chat-workspace.html](docs/prototypes/ponya/chat-workspace.html) in a browser. Choose **New chat** or switch between the sample sessions. The prototype uses scripted responses and runs locally without credentials or a server.

## Planned implementation

- Rust and Slint for the native Linux desktop interface.
- OpenCode and Antigravity through the Agent Client Protocol (ACP) over standard input and output.
- Local SQLite history with configurable retention and explicit session recovery.

See the [implementation plan](docs/ponya-plan.md), [design system](DESIGN.md), [technical specification](docs/specs/ponya.md) and [roadmap](docs/roadmap.md).
