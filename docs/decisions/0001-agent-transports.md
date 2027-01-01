# 0001: Prefer ACP for OpenCode and Antigravity

Status: accepted
Date: 2027-01-01

## Context

Ponya needs accurate task identity, activity, attention, usage and cancellation across two CLIs. An agent process can serve multiple turns. A CLI can exit successfully after skipping a requested action. [Local checks](../research/agent-capabilities.md) verified ACP initialization, selection metadata and empty-session recovery on both installed versions.

## Decision

Prefer ACP over stdio for both first-party presets, subject to per-capability validation. Keep the existing structured CLI option for compatible presets. Bind each conversation to its adapter, transport, workspace and exact provider session. Choose the transport before dispatch. A disconnect never triggers automatic resubmission.

The user may stop a turn. In ACP, send session cancellation and close pending permission requests with the required `cancelled` outcome. Ponya never chooses a permission option or answers a question. Protocol control messages are separate from prompt content. A live permission request can remain blocked until the user stops the turn; show this limitation up front.

## Options considered

1. **ACP with structured CLI fallback:** explicit events and session operations, with more lifecycle and compatibility tests.
2. **One CLI invocation per turn:** simple for batch work; provider-specific status parsing, soft denials and shared services make confirmation harder.
3. **Interactive terminal:** exposes the original CLI experience; requires terminal emulation and risks inferring state from presentation. Outside v1.

## Consequences

The Rust core presents a single task history and keeps transport details out of Slint. Each adapter must reconcile replay, optional fields, version differences, and requests that outlive a client process. Presets can configure existing adapters. New wire protocols require their own reviewed implementation. No automatic fallback across permissions, no web UI, and no new service operated by Ponya.
