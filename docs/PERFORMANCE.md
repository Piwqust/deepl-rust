# Performance

Measured 2026-12-02 on Windows 11 Pro (Intel i9-14900K, 64 GB RAM, NVIDIA RTX 4080, 125% display scale). Release build of DeepL Rust 0.6.0 (`cargo build --release`, fat LTO, single codegen unit, `panic = "abort"`). Raw results: [measurements/](measurements).

## How

`deepl-rust.exe --bench <folder>` starts the app as it starts with Windows (into the tray: the mini window made and hidden, no main window), off screen and without keyboard hooks, then records:

1. time from `main` to ready windows;
2. memory right after start;
3. memory 3 s later, after unused memory is returned to Windows (`trim_memory`);
4. time to create the main window and memory with it open;
5. memory after the hidden main window is released.

"Committed" is private commit charge; "working set" is active physical RAM (matching Task Manager's "Memory" column).

## Results

| | WARP (default), 0.6.0, 3 runs | WARP (default), 0.5.0, 3 runs | GPU (`GPUI_RENDERER=gpu`), 0.3.0 |
|---|---|---|---|
| Start to ready windows | **56.6–82.9 ms (median 60.0 ms)** | 60–71 ms | 265 ms |
| In the tray: working set / committed | **1.1–1.3 / 47–49 MB (median 48.0 MB)** | 1.1–1.4 / 41–42 MB | 1.2 / 91 MB |
| Making the main window | **9.2–15.4 ms (median 12.0 ms)** | 10–14 ms | 25 ms |
| Main window open: committed | **80.0–84.7 MB (median 81.1 MB)** | 70–74 MB | 107 MB |
| Main window released: committed | **49.4–67.2 MB** | 56 MB | 106 MB |

Files: `measurements/bench-0.6-1.json` … `bench-0.6-3.json`, `bench-0.5-1.json` … `bench-0.5-3.json`, `bench-1.json` … `bench-6.json`, `bench-gpu-0.3.json`. Steady-state starts consistently land around 60–83 ms.

Self-test (`--selftest`, both windows drawn off screen): Ctrl+C+C handled and mini window ready in **1.3 ms**; **59.5 MB** committed across 25 rendered screens (`measurements/selftest-report.json`).

DeepL for Windows 26.11.1 on the same PC, idle in the tray: 5 processes, 895–972 MB committed,
840–950 MB working set.

## What changed for these numbers

| Change | Effect |
|---|---|
| Software rendering (WARP) instead of the GPU driver | start 265 → 60–71 ms; tray 91 → 42 MB committed. NVIDIA's user-mode driver maps ~200 MB of DLLs and allocates its own buffers in every process that opens a Direct3D device |
| Main window made on first use, not at start | a start into the tray skips it entirely; making it costs ~10–14 ms |
| Hidden main window released after 3 minutes in the tray, texts kept | 70 → 56 MB committed |
| `trim_memory` when going to the tray | working set ~49 MB → ~1 MB; pages come back on demand |
| Mini window kept made and hidden | Ctrl+C+C only fills and shows it: 1–2 ms |
| Cached Write diff highlights, cached motion & clipboard atoms, flat LCS table | zero per-frame allocations during 60 fps transitions and list filtering |

## Not measured

- DeepL's start time.
- Machines without a discrete GPU (integrated graphics drivers are smaller, so the gap between WARP
  and the GPU is likely smaller there).
