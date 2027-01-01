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
