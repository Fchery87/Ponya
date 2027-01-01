---
version: alpha
name: Ponya
description: A chat-first desktop workspace for one developer running several coding agents.
colors:
  primary: "#f2c984"
  on-primary: "#251c12"
  accent: "#96bbff"
  neutral: "#a1aabc"
  surface: "#0e1118"
  on-surface: "#f0f0f2"
  text: "#d5d9e3"
  rail: "#141925"
  panel: "#1a1f2c"
  error: "#ff9a94"
  finished: "#83d9b2"
typography:
  display: {fontFamily: Georgia, fontSize: 32px, fontWeight: 500}
  headline: {fontFamily: Inter, fontSize: 17px, fontWeight: 600, lineHeight: 1.5}
  body: {fontFamily: Inter, fontSize: 15px, fontWeight: 400, lineHeight: 1.65}
  label: {fontFamily: Inter, fontSize: 13px, fontWeight: 500, lineHeight: 1.5}
spacing: {xs: 4px, sm: 8px, md: 16px, lg: 32px}
rounded: {none: 0px, sm: 7px, md: 9px, lg: 17px}
motion:
  feedback: {duration: 150ms, timingFunction: ease}
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.md}"
---

# Ponya design

On 2027-01-01 the owner approved the [chat workspace](docs/prototypes/ponya/chat-workspace.html), its midnight indigo and warm gold palette, and the [upright emblem and custom wordmark](docs/prototypes/ponya/ponya.svg). Native Slint rendering remains to be validated.

## Overview

Keep the active conversation readable while other agents work. The project rail carries activity and attention states. The bottom composer stays in view throughout the session.

## Colors

Ink anchors the reading area. Indigo separates navigation and controls. Warm gold marks the primary actions, focus and permission requests. Blue means running, mint means a turn ended, and rose calls attention to denials or unresolved stops. Pair each state with text and a distinct icon.

Calculated contrast on flat surfaces: body on ink 13.4:1; secondary text on ink 8.1:1 and on the lightest rail stop (`#1d2434`) 6.6:1. Primary button text on its darker gold stop (`#edbf78`) is 9.8:1. Recheck rendered focus, disabled controls and scaled text in the native build.

## Typography

Use Inter with Segoe UI and system sans fallbacks. At compact widths, body text steps down to 14px. Code uses 13px monospace and activity ages use tabular figures. Georgia appears only in the empty conversation greeting.

**Identity:** the sidebar pairs an upright gold blade with custom uppercase SVG letters. The open crossbar of the A echoes the breaks around the blade. Use the supplied vector outlines, preserving the proportions of the emblem and lettering. The full sidebar treatment is 144 × 34 logical pixels. Keep the product name “Ponya” in prose and accessible labels. The ceremonial dagger informs the silhouette; the facets and flanking shapes are original design choices. Keep sacred symbols out of decorative UI.

## Layout

On desktop, size the rail to 21.5% of the workspace within 258–326px. Cap the transcript at 760px and the composer at 800px. Use 233px for the rail at 1060px and below, then 215px at 800px. At 660px and below, open navigation over chat on demand. The composer remains anchored when reading history.

## Elevation & Depth

Separate the rail and header with quiet single-pixel rules. Give the composer a visible border and a low shadow. Reserve a dimmed backdrop for modal controls. Keep the landscape below the session list, clear of text.

## Shapes

Use 7px control corners and 9px selected rows. A 16px user bubble has one tighter lower corner. Agent text sits directly on the reading surface. The rounded 17px composer frames the multiline input and controls together.

## Motion & Micro-interaction

Use 150ms transitions for color and focus feedback. Disable transitions for reduced motion. Background updates preserve the selected task, keyboard focus, draft, text selection and reading position. Offer a jump to latest when scrolled back.

## Voice & Content Strategy

Name the evidence: “Turn finished”, “Stop unconfirmed”, “Usage unavailable”. Attribute test results to their agent. Keep blockers and the next safe action together.

## Components

- **Rail:** New chat, search, project groups and activity. Keep stable order while reading. The workspace overview opens a conversation without dispatching work.
- **Chat:** Show the agent, tool activity and copyable code. The empty state offers starter drafts. Preserve history and explain recovery when a session becomes unavailable.
- **Composer:** Enter sends an eligible message; Shift + Enter inserts a line break. Let users draft locally during turns. Show Stop until cancellation is requested and wait for confirmation. Never queue a draft, approve a tool or retry a prompt automatically.
- **Settings:** Keep model and supported effort controls together. Show directory conflicts before send, retain drafts after errors and explain unavailable actions. Keep full session details on demand.
