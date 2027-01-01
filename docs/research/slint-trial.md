# Native Slint trial — ticket 04

Date: 2027-01-01. Harness: `./target/debug/ponya-desktop --trial` on Omarchy, Wayland (`wayland-1`, scale 1.00 unless noted), Intel Pentium Silver N5030. This is synthetic data only; no provider, credential or model turn was used.

## Results

| Check | Result |
|---|---|
| Six sample sessions | Rendered in the native rail with distinct IDs, status notes, gauge colours and project paths |
| Expandable tool output and selectable code | `ListView` virtualizes the transcript; `TextEdit` read-only code is selectable and copyable with the platform shortcut |
| Local draft and Stop | Draft is per-session in the UI state; send creates a simulated turn; Stop enters stopping and then confirms stopped with a timer |
| 10-minute, six-stream workload | Accelerated into 10 UI batches representing 600 s and 3,600 stream events; update-dispatch p95 **0.37–0.57 ms** over scales 1.0 / 1.5 / 2.0 and a 520 px narrow window (10 samples each; target below 100 ms for dispatch) |
| 10,000-line selected history | 10,000 virtualized `ListView` rows loaded in 2.8–3.5 ms; 671,970 fixture bytes |
| Memory trend | RSS started ~42 MiB, rose to ~108 MiB during first render, then stayed flat at ~108 MiB across the remaining batches (samples in the raw report below) |
| Dropped updates | 0 in the synchronous trial batches |
| Narrow window | 520 px compact mode: sidebar hidden behind the header toggle and the draft/composer remain visible |
| Copy fidelity | Code fixture is checked in the model and is selectable in the read-only `TextEdit`; native clipboard and pointer-driven copy were not automated in this run |

**UX target:** update dispatch p95 is below the 100 ms target. Input-to-paint latency and native clipboard copy were not measured with a pointer/keyboard automation harness and remain a manual check before release; no toolkit change is recommended from this trial.

Raw report (1280 × 700):

```
# Ponya native Slint trial
- CPU: Intel(R) Pentium(R) Silver N5030 CPU @ 1.10GHz
- Compositor/session: wayland / wayland-1 / default
- Window: 1280 physical px wide, scale factor 1.00
- Duration modelled: 10 minutes (600 s), accelerated into 10 UI batches
- Events modelled: 3600 (6 streams × 60 events/min); update dispatch p95: 0.57 ms
- RSS samples (KiB): 41708, [50132, 102532, 108360, 108440, 108444, 108448, 108448, 108448, 108448, 108448]
- Selected history fixture: 10,000 virtualized ListView rows (model load 3.35 ms)
- Dropped updates: 0; measured wall time: 0.69 s
```

## Ticket 24 re-run and native acceptance

Date: 2027-01-01. Same harness/CPU (`./target/debug/ponya-desktop --trial`, Wayland `wayland-1`, Intel Pentium Silver N5030). Synthetic data only; no provider, credential or model turn.

| Scale / window | Window px | Dispatch p95 | 10k rows model load | RSS plateau | Wall time |
|---|---|---|---|---|---|
| 1.00 | 1280 × 840 | 0.53 ms | 3.38 ms | ~110 MiB | 1.55 s |
| 1.50 | 1280 px wide | 0.41 ms | 3.05 ms | ~110 MiB | 0.79 s |
| 2.00 | 1280 px wide | 0.42 ms | 3.21 ms | ~110 MiB | 0.78 s |
| 1.00 narrow | 520 × 700 | 0.41 ms | 3.35 ms | ~110 MiB | 0.84 s |

All modelled 600 s / 6 streams / 3,600 events; RSS stayed flat after the first render; 0 dropped updates in the synchronous trial model. Raw reports are disposable under `/tmp/opencode/ponya-trial-24*.md`.

Native core-backed workspace smoke (`./target/debug/ponya-desktop --demo`, Hyprland/Wayland, scale 1.0, 1280 × 700, synthetic in-process adapter): the window opened with project rail, composer, footer and empty state; initial focus was in the composer; typing and Enter sent one running turn; the rail showed a glyph and `Running`, then `Turn finished`; Tab ×4 focused Stop and Return transitioned `Stopping…` → `Stopped`; composer focus was restored; a follow-up draft survived and Enter appended a second turn while the `↓ New output` indicator allowed returning to the tail. ACP/CLI footer text came from the prepared transport, and the preset button cycled the registered provider on a new chat. Screenshots/OCR output were inspected outside the repository (`/tmp/opencode/demo24-*.png`).

Unverified manual checks remain: native clipboard copy/selection, pointer-to-paint latency, screen-reader speech output, and the core-backed window (rather than the prototype) at 150%/200% scale and 520 px width. The Slint trial continues to validate layout/scale/load only; it does not establish live provider behavior.
