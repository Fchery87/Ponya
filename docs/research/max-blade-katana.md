# Research: Max Blade / Katana — what to learn from for Ponya

Reviewed 2027-01-01. The [Katana site](https://runkatana.com/) says “Coming soon.”
The [CNVS site](https://cnvs.dev/) describes a separate native macOS product.
The remaining evidence comes from descriptions, transcript excerpts and video
frames from [Max Blade's channel](https://www.youtube.com/@MaxBladeTv). No hands-on
Katana test was available. Implementation details remain unverified.

## Layout references for the chat revision

- Katana at [21:22](https://www.youtube.com/watch?v=yp7LQRffkqg&t=1282s), [22:41](https://www.youtube.com/watch?v=yp7LQRffkqg&t=1361s) and [34:07](https://www.youtube.com/watch?v=yp7LQRffkqg&t=2047s): a slim task list with activity summaries, centered conversation, right-aligned user messages, inline progress and Stop. Model, usage and input sit together near the bottom. A visible input during work leaves sending and queue behavior uncertain.
- [T3 Code](https://t3.codes/) · [desktop image](https://t3.codes/_astro/app-desktop.BHuzLVLF_Z6r9qf.webp): project and thread navigation, thin breadcrumb header, tool progress, a multiline composer with model controls and a separate inspector.
- [Ponya chat study](../prototypes/ponya/chat-workspace.html): keep the active conversation in view. Let users draft locally during a turn. Require an explicit send between turns. Keep overview and session metadata available on demand.

## Evidence guide

| Source | What it supports | What remains uncertain |
|---|---|---|
| [June 22 CNVS stream](https://www.youtube.com/watch?v=HSJuooZ_z5g) and CNVS site | Voice-directed parallel agents and existing subscriptions in CNVS | Katana's technology, pricing or voice engines |
| [November 30 game jam](https://www.youtube.com/watch?v=dZ3IcmOryTs) | Max describes CLI use, session management, side chats and dragging context | Which messages, attachments or tools transfer; persistence guarantees |
| [November 19 multi-agent demo](https://www.youtube.com/watch?v=yp7LQRffkqg) | Spoken status questions, helper progress and usage figures | Who orchestrates helpers, where accounting lives and whether status access is technically read-only |
| [December 14 desktop experiment](https://www.youtube.com/watch?v=xPQhHj4Gprw) and [December 23 playtesting](https://www.youtube.com/watch?v=UpYEYiMtwP4&t=726s) | External computer-use tools operating alongside Katana | Native control, prompt cleanup or screen analysis by Katana itself |
| [December 24 comparison](https://www.youtube.com/watch?v=TQ1OpU8dQ-k) | API-equivalent estimates from logs | Actual spend or per-task billing integration |

## 1. Who / what

- **Max Blade** (YouTube: Max Blade / @MaxBladeTv) builds in public live for
  hours daily: prompts AI models/agents to build games, 3D-printable objects,
  Blender/Unreal scenes; scores each build, logs time/tokens/cost, prints the
  objects, plays the games. Side site: slopmaxing.com (scores/leaderboards).
- **Katana is not a model.** It is his **multi-agent app / "agentic development
  environment" (ADE)** — a desktop harness for running *other* providers' coding
  agents in parallel. One description says: "Every agent in this video ran in
  Katana, my multi-agent app → https://runkatana.com".
- **Max described Katana as unreleased in the November 30 stream** ("Katana is not out
  yet… preorder by purchasing CNVS at cnvs.dev… everybody that has Canvas will
  automatically receive Katana"). runkatana.com today is a WebGL sword +
  "Coming soon" — no features/pricing/release date published. **Unverified:**
  release date, price, tech stack, whether the UI is canvas-based like CNVS.

## 2. CNVS as background

CNVS advertises voice-directed Claude, Cursor and Codex agents on a shared
canvas. Max described local transcription and existing agent subscriptions.
The useful precedent is directing several sessions without losing one's place.
Commercial results and pricing have no bearing on the personal Linux build.

## 3. Workflows described on stream

### Core harness
- **Model/agent-agnostic tasks.** New task → pick agent CLI + model + effort
  (e.g. "put it on DeepSeek", "Astra 6.3 on extra high"). Providers seen:
  Claude Code, Codex, Gemini via the `agy` (Antigravity) CLI, GLM, DeepSeek.
  Max describes using both subscriptions and API keys in his workflow.
- **CLI-based under the hood, deliberately.** "I want to get away from the CLI,
  but I'm just not ready. And also the CLI keeps us safe." This is Max's
  assessment. The underlying permission policy needs independent checks.
- **Session management.** Max describes session management and references
  working/done labels. Recovery across restarts remains unverified.
- **Cost/token/time accounting per task** — quoted live from logs, e.g.
  "8M tokens in, 1.38M out, $58.69, 116 files"; builds scored on slopmaxing.com.
  Token totals include cache reads/writes (one Unreal build: ~7B tokens).

### Orchestration in Max's workflow (ownership unverified)
- **Parallel swarms:** "swarm it", `/goal` + swarm prompts; 12–30 agents at once
  (orchestrators spinning sub-agents), incl. headless Blender/Unreal MCP workers.
- **Playtest loop:** record screen+mic while playing → another agent breaks the
  recording into individual prompts → fan out to many agents in parallel.
- **Long-horizon loops:** keep going "until your assets are literally the same
  quality level or better than the renders" (side-by-side screenshot compare);
  overnight/persistent builds discussed at length.

### Context handling (his favourite features, on stream)
- **Side chat:** Max describes a secondary chat inheriting the original context.
- **Drag-and-drop chat into another task** to give that task the dragged chat's
  full context. "Dumb simple, but I can't even tell you how often I use it."

### The "Hey Katana" supervisor persona
- Max addresses Katana by voice and requests reminders ("remind me in
  14 minutes to check the 3D printer"), opening builds in Chrome, and
  **reporting status without changing other agents' work** ("take a
  look at the Only Up game the AGY agent is building… don't change anything,
  where is it at?"). The transcript does not establish access controls.
- Max values retaining keyboard and pointer focus. In separate demonstrations
  he credits external tools with desktop control and cleaning up voice prompts.

### Other tools used alongside Katana
Blender (headless + MCP), Unreal Engine (MCP), image gen (ChatGPT Image,
Nano Banana via AGY), Tripo 3D, audio gen, 3D-printer slicing (Bambu),
cloud GPUs (Antigravity Collab) when local compute bottlenecks 30 agents.

### Platforms / availability (stream-stated, unverified)
Windows, Linux, and Mac. Preorder = buy a CNVS license. X: @_maxblade,
newsletter maxblade.beehiiv.com, Discord Blade Lab.

## 4. Workflows worth learning from

1. **One-prompt benchmark gauntlet:** same prompt → different model/CLIs in
   parallel tasks → blind RED-vs-BLUE scoring → tokens/$/time logged →
   leaderboard (slopmaxing.com). This describes his content format.
2. **Swarm upgrade loop:** shipped build → generate target renders → headless
   Blender swarm rebuilds assets → re-ship. 0.7 MB → 28 MB build in one prompt.
3. **Voice playtest → prompt fan-out** (above).
4. **Supervisor standup:** one voice persona that reads all running sessions
   and answers "where is everything?" without mutating anything.

## 5. Caveats

- Model names in late-2026 streams (Gemini 4 Neon/Helium, GPT-6.3 Astra,
  Claude Opus 5.6, ChatGPT Skydive) are **as-streamed in this timeframe**;
  treat as his reported environment, not as dependencies to assume.
- No public Katana manual/docs/source found; treat §3 as observed behaviour,
  not a spec. Do not copy his branding, name, assets, or copy — build Ponya's
  own identity, per Shipwright design rules once we spec it.

## 6. Implications for Ponya

The [v1 spec](../specs/ponya.md) prioritizes project continuity, provider and
model choice, and a read-only overview that surfaces evidence from each task.
Actual integration decisions come from [provider capabilities](agent-capabilities.md).
Conversational supervision, reviewed context handoffs, delegation and voice
are [later milestones](../roadmap.md). Keep Ponya's visual identity original.
