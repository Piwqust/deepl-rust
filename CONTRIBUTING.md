# Contributing to DeepL Rust

Contributions are welcome — especially bug fixes, UI localizations (such as an English interface), and performance improvements.

## Prerequisites

- Windows 10 or 11 (x64)
- Rust stable toolchain (`x86_64-pc-windows-msvc`) with `clippy`
- Windows SDK (for `fxc.exe`, used by GPUI to compile its DirectX shaders)

## Workspace Layout

- `core/` (`deepl-rust-core`): OAuth PKCE, MCP client over WinHTTP, Win32 Raw Input / clipboard / tray / OCR, DPAPI storage, settings, history.
- `app/` (`deepl-rust`): GPUI & GPUI Kit windows (`quick.rs`, `main_view.rs`, `hub.rs`, `widgets.rs`, `theme.rs`, `selftest.rs`).
- `vendor/gpui-pre-windows`: GPUI's Windows backend patched to allow `GPUI_RENDERER=software` (WARP).

## Checks Before Submitting a PR

```powershell
cargo clippy -p deepl-rust-core -p deepl-rust --all-targets -- -D warnings
cargo test -p deepl-rust-core -p deepl-rust
cargo build --release -p deepl-rust
```

If you changed any UI layout, animations, or window behavior, also run the off-screen self-test and inspect `report.json` and the generated PNGs:

```powershell
target\release\deepl-rust.exe --selftest $env:TEMP\deepl-rust-selftest
```

## Guidelines

- Keep `core` free of UI dependencies.
- Never put Win32 `SetWindowPos` / `ShowWindow` calls synchronously inside a GPUI update; schedule them with `hub::later`.
- Keep startup fast and tray memory low (avoid loading unnecessary heavy crates or spawning extra background threads).
- Never include personal tokens, `%LOCALAPPDATA%` files, or `target/` / `dist/` artifacts in commits.
