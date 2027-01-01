# Ponya agent capabilities — Linux, 2027-01-01

**Recommendation:** use Agent Client Protocol (ACP) over standard input/output for OpenCode and Antigravity (AGY). Both installed versions recovered named empty sessions. Their documented streaming and cancellation events fit Ponya's supervisor. Keep structured CLI output available for presets that need it. See [ADR 0001](../decisions/0001-agent-transports.md).

## Evidence and limits

**Observed** means a local metadata check or an empty-session RPC succeeded. **Documented** means the vendor or protocol describes the behavior; no live turn exercised it here. **Open** means Ponya must withhold the capability or label the uncertainty until validated. The two transports for a provider have separate evidence. A CLI flag alone establishes syntax.

| Capability | OpenCode 2.7.0 ACP | AGY 1.6.7 ACP | What Ponya can show |
|---|---|---|---|
| Handshake | Observed protocol 1 and `loadSession` | Observed protocol 1 and `loadSession` | Identify adapter, version and capabilities before launch. |
| Session identity | Observed distinct IDs, load and resume; unknown load and resume returned −32602 | Observed distinct IDs, load and resume; unknown load returned −32002 and resume −32603 | Bind to exact ID and original project. Errors can have several causes; avoid inferring deletion from a generic error. Never continue the most recent session. |
| Persistence | Observed resume of two empty sessions across ACP process restart | Same | Open: prior messages, cancelled turns, a full service restart and authentication changes. |
| Model discovery | Observed `model` (10 top-level options) and `mode` (2) | Observed `model` (8), `thought_level` (4) and `mode` (4) | Options are session-specific; counts are samples, possibly grouped. Confirm selected settings before sending work. |
| Effort | Documented `effort` or model variant; absent from sampled default | Observed `thought_level`; documented model-dependent | Refresh options on model change. Omit unsupported controls. Mode can affect permissions and is separate from effort. |
| Messages and tools | Documented ACP updates, tool events, optional diffs, child/retry metadata | Documented streamed messages, tools and file diffs | Display agent output, a current tool or latest summary, and source. No claim that a displayed diff was applied. |
| Permissions | Documented request choices, optional question forms | Documented blocking permission requests; local rules apply | Surface a pending request and Stop. Only advertise client features Ponya implements. Never send a choice. On explicit stop, return the protocol's `cancelled` outcome for pending permission requests. |
| Stop | Documented `session/cancel` with final `stopReason: cancelled` | Documented cancellation closes tools and abandons pending requests | Open: confirm terminal response, race with finish and child behavior for both. Disconnect alone cannot prove cancellation. |
| Usage | Documented end-turn `usage.totalTokens` excludes children. Conditional `usage_update.cost` covers session **and children** in USD. | Observed `_meta.antigravity.turnUsage` advertised; documented `/usage`. Automatic field shape, scope and cost open. | Use validated per-turn totals once. Replace cumulative snapshots by scope. ACP `used`/`size` measure context occupancy. Keep unknown fields unavailable. |

### Structured CLI alternatives

| Evidence | OpenCode `run --format json` | AGY `-p --output-format stream-json` |
|---|---|---|
| Selection and recovery | Installed help and docs: `opencode models`, `--model provider/model#variant`, `--session ID`. Disable resume through this CLI flag: a missing ID can be recreated even after a successful preflight check. | Installed help and docs: `agy models`, `--model`, `--effort`, `--conversation ID`; documented `conversation_id` in results. Require existing-session-only behavior before enabling resume. |
| Output | Documented newline-delimited JSON. Validate ID, tool and error fields by version. | Documented `init`, `step_update`, terminal `result`; diagnostics including permission notices go to stderr. Read both streams. |
| Permission and stop risks | OpenCode normally uses a shared service. A client exit gives insufficient evidence of stopped work. Waiting, tool denials and effective settings require checks. | Print mode can default to auto when available. An approval it cannot obtain can cause a **soft denial** and exit 0. Surface the denial even on `SUCCESS`. A `WAITING` result on an ended run is distinct from a live request. |
| Usage | Per-turn fields and price scope open. Do not assign account-wide statistics to a task. | Documented `result.usage.total_tokens`; never add step totals, cache reads or thinking counts to that total. Confirm scope on resume. No dollar field established. |

Select a transport before submission. Never retry a possibly dispatched prompt through another transport. Require a deliberate user action and compatible permissions before changing transport. Do not assume a conversation ID works across transports. Avoid any new dependency or local network listener for discovery.

## Controlled checks performed

1. Checked the binaries' versions and local help (`acp`, `models`, `opencode run`, `agy`). Compared the advertised options with the references below. No signed-in model listing was required.
2. Used a temporary empty working directory per agent with temporary HOME, XDG storage and a minimal environment, without passing credential variables. Started `opencode acp` and `agy acp --disable-telemetry`. Sent newline-delimited JSON-RPC `initialize` with protocol 1 and empty client capabilities. Kept stdin open until the matching response. Closing immediately yielded no OpenCode response in the first attempt.
3. Sent `session/new` with the absolute temporary directory and `mcpServers: []`, then `session/load` for the returned ID. Both returned usable responses. Recorded option IDs and counts only.
4. In a separate run, requested two sessions per agent, checked that IDs differed, closed each ACP client process and restarted it with its own previous temporary state. Both `session/resume` calls per agent succeeded. A final `session/load` with an invented ID produced the errors above. These codes describe the observed calls only.
5. In new empty sessions, both providers reflected a different selected model in the `session/set_config_option` response. Both rejected an invented ID on `session/resume` (see matrix). Model availability for a real turn and effort changes remain open.
6. Closed the probe processes and disposed of the temporary directories. No `session/prompt`, model turn, permission grant, user session enumeration or changes to the user's settings. Temporary homes do not prove network isolation or termination of a shared provider service.

## Validation before advertising support

Use sanitized fixtures for automated tests. Keep live provider checks separate. Only run a real model turn with authorization for its quota or cost, in a disposable workspace. Record versions, transport, result and a redacted example for each verified field. Repeat after any relevant CLI upgrade.

| Case | Required evidence | Safe behavior until verified |
|---|---|---|
| Two simultaneous tasks | Give A and B distinct harmless markers. Match tool/output IDs, restart, resume A by ID and confirm A's prior context without replay duplication. Check missing-ID refusal on the actual resume path as well as load. | No follow-up on an unverified binding. No silent new session. |
| Model/effort | Check that a turn uses the selected model and effort. Test unavailable model and unsupported effort. | Use an explicit provider default label or block an invalid selection. |
| Tool and permission | Observe one harmless read, one preconfigured denial and one pending confirmation where available. Check stderr and outcome; never approve. | Unknown policy stays visible. Show only confirmed waits; preserve a denial warning. |
| Cancellation and restart | Stop one active turn while another runs; expect a terminal cancellation, no new work by that turn, and B intact. Exercise a lost connection and pending permission cancellation. | Mark an unresolved stop as unknown and prevent duplicate dispatch. |
| Accounting | Compare successive turns, repeated cumulative events, missing metrics and a reported zero with provider records. Distinguish tokens, context, estimates and billing. | Display unavailable per unverified measure. |

## Primary references

- ACP: [session setup and replay](https://agentclientprotocol.com/protocol/session-setup), [turns, updates, usage and cancellation](https://agentclientprotocol.com/protocol/prompt-turn).
- OpenCode V2: [ACP](https://opencode.ai/docs/cli/acp/), [shared service](https://opencode.ai/docs/cli/), [CLI commands](https://opencode.ai/docs/cli/commands/).
- Google Antigravity: [ACP](https://antigravity.google/docs/ide/extensions/acp/), [headless permissions, JSON and status](https://antigravity.google/docs/cli/headless/), [CLI options](https://antigravity.google/docs/cli/reference/), [Agent View](https://antigravity.google/docs/cli/agent-view/).

## Fixture validation notes (tickets 20–22)

The ACP adapter passed scripted-peer tests for initialize, `session/new`, exact `session/resume`, prompt-id correlated notifications, permission cancellation (`cancelled` only), bounded malformed/oversized frames, authentication errors and read-only `check()`. OpenCode-specific fixtures cover grouped model IDs, model-dependent effort, context usage, per-turn tokens and session-with-children cost scope. These are fixture results, **not** live provider validation. Shared service survival, actual authentication/usage shapes, real cancellation timing and effective model/effort selection still require separately authorized live checks on each installed version. Unrecognized capabilities remain disabled; no live model prompt was sent by the implementation work.

Structured CLI fixture runs in ticket 23 cover explicit prompt-on-stdin, literal args/cwd, success/error/failure/interruption paths, malformed JSON, terminal WAITING limitation, stderr soft-denial evidence, cancellation of a one-shot process and disabled resume. The fixture JSON envelope is intentionally generic; actual OpenCode `run --format json` and AGY `-p --output-format stream-json` field compatibility for the installed versions is still unvalidated live and must be tested before advertising those presets.

## Ticket 24 acceptance status (2027-01-01)

The integrated desktop and core pass fixture tests and the native Wayland acceptance run recorded in ticket 24. No live model turn was run. Per-version gaps remain **Open** and are left disabled or labeled unknown: real authentication/session persistence across a full service restart, real model/effort selection through the desktop preflight (ACP probe currently exposes provider default only), live cancellation/truncation timing and usage/cost shapes, shared-service stop confirmation, and structured CLI JSON compatibility for the installed OpenCode/AGY versions. ACP `check()` is a bounded read-only probe and returns `Inconclusive` without an in-flight protocol query, so interrupted real ACP turns stay `unknown` until verified. Trusted user presets live at `$XDG_CONFIG_HOME/ponya/presets.json` (fallback `~/.config/ponya/presets.json`); invalid entries become diagnostics and prompt-bearing flags are rejected. Release and paid validation require separate authorization. Full findings: [security review](security-review-2027-01-01.md).
