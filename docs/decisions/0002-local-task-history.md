# 0002: Keep task history in a private SQLite database

Status: accepted
Date: 2027-01-01

## Context

The [spec](../specs/ponya.md#data-model) requires stable task identities, bounded ordered history, exact session recovery and protection against duplicate prompts. A provider may accept a prompt just before a crash. Its state is outside Ponya's transaction.

## Decision

One desktop process owns the local store. A single writer in `ponya-core` commits task state, turn summaries, ordered events and usage together. Use database-assigned positive 64-bit local IDs that never get reused. Track a separate submission ID for each explicit send. Keep provider session IDs opaque and private. Use an internal Rust API; Slint observes committed projections and submits explicit commands. Agents run independently of the writer.

Commit the submission and available binding information before prompt delivery. Permit only the winning caller to send. Enforce unique provider session ownership and record execution identifiers and Stop requests durably. On uncertain delivery, keep the turn unresolved until evidence identifies that exact turn. Never replay a send from history. See [ADR 0001](0001-agent-transports.md) for transport constraints.

Default to 30 days or 100 MiB of conversation content, whichever limit is reached first. Prune copied text alongside its source. Preserve identifiers, timing, outcome flags, usage and session bindings so recovery and accounting survive content removal.

## Options considered

1. **SQLite:** transactions and constraints keep summaries consistent as old output is pruned. Requires a schema, upgrades and careful file permissions.
2. **Per-task JSON lines:** readable with simple tools. Crash repair, consistent usage snapshots, pruning and project-wide queries would need additional indexes and coordination.

## Consequences

One installation can query all projects offline. A writer must stay responsive during heavy streams. Store failures block new sends. File permissions limit access by other users; the database is unencrypted and accessible to processes running as its owner. Removal from local history cannot erase provider records or guarantee forensic deletion. There is no existing application database to migrate.
