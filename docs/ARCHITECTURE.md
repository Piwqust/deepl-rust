# Architecture

DeepL Rust is one Windows executable. It talks to DeepL only through DeepL's official
[MCP server](https://developers.deepl.com/docs/mcp), signed in with the user's own DeepL account
(OAuth in the user's browser, no API key). There is no web engine inside: the windows are drawn by
[GPUI](https://github.com/zed-industries/zed) with [GPUI Kit](https://github.com/longbridge/gpui-kit)
components.

```
 keyboard (Raw Input) ─┐
 clipboard listener ───┼─► system thread: hidden Win32 window, Ctrl+C+C detector, hotkeys, tray
                       │        │ Msg::Sys
                       │        ▼
                       │   UI thread (GPUI): Hub ── mini window (QuickView) ── main window (MainView)
                       │        │ Job                 ▲ Event
                       │        ▼                     │
                       └── network thread: Account (tokens, DPAPI) → MCP JSON-RPC → WinHTTP
```

| Crate / folder | What it holds |
|---|---|
| `core/` (`deepl-rust-core`) | everything without a window: `net/` (WinHTTP, OAuth with PKCE, MCP), `deepl.rs` (typed DeepL operations), `i18n.rs` + `locales/` (16 official DeepL UI languages), `account.rs`, `worker.rs` (network thread, newest request wins), `sys/` (Ctrl+C+C, hotkeys, tray, clipboard, OCR, screen capture, shell), `settings.rs`, `history.rs`, `store.rs` (files in `%LOCALAPPDATA%\DeepLRust`, DPAPI) |
| `app/` (`deepl-rust`) | the windows: `main.rs` (start-up, modes), `hub.rs` (shared state, routing of answers, live language switching), `quick.rs` (mini window), `main_view.rs` (main window and settings), `theme.rs` (Rust Terracotta + Warm Stone light/dark palette over GPUI Kit), `widgets.rs`, `selftest.rs` (`--selftest`, `--bench`) |
| `assets/` | the Rust-crimson squircle app icon (`deepl-rust.ico/.png`) and the Lucide icons used by the windows |
| `vendor/gpui-pre-windows` | GPUI's Windows backend with the WARP option (see `vendor/README.md`) |

## What makes it fast and small

- **One process, no browser.** DeepL's own app is .NET + WPF + Chromium (CefSharp) in five processes.
- **Software rendering by default.** The windows are drawn with WARP; a GPU driver alone brings more
  than 100 MB into a process. Switchable in the settings.
- **The mini window exists before it is needed.** Ctrl+C+C only fills and shows it: about 1 ms from
  the gesture to the window being ready.
- **The main window is made on first use** (about 10–14 ms) and given back three minutes after it goes to
  the tray; what was typed is kept and put back.
- **Memory goes back to Windows in the tray** (`util::trim_memory`: heap compaction and an empty
  working set), never between Ctrl+C+C and the mini window.
- **Raw Input, not a keyboard hook.** The app never sits in the path of other programs' keystrokes.
- **The network thread keeps one WinHTTP session** (HTTP/2, keep-alive) and warms the connection, so
  translations after the first one skip the TLS handshake. A new request replaces a queued old one.

## Motion

Motion answers a question or it is cut (`app/src/widgets.rs`, section «motion»).

| What | Motion | Why |
|---|---|---|
| Tabs, pages, settings sections, History / Saved | the new view settles in 180 ms with 4–6 px of rise | short enough for a tab clicked all day, long enough to read as one view replacing another |
| A new file or image preview | rises into place once, 200 ms | the eye finds what was just added |
| Mini window on Ctrl+C+C | none, it is just shown | the core action, many times a day |
| Translation on its way | old text fades to 0.2 in 150 ms; the ring appears only after 200 ms | an answer that quick never flickers a spinner |
| Translation arrived | fades from 0.2 to 1 in 180 ms, `cubic-bezier(0.32, 0.72, 0, 1)` | the eye is led to the new text |
| Toast | in 200 ms with 8 px of rise, out 140 ms | exits are shorter and quieter than enters |
| Quit dialog | backdrop and card together, 200 ms, card rises 8 px | paired elements share timing |
| Style panel, error messages | fade (panel drops 4 px from its button) | they appear because of a click |
| Copy button | the icon turns into a check mark for 1.5 s | the answer stays right where you clicked |

Animations are tied to the moment state changed (`Changes`), not to an element appearing: GPUI
replays an element's animation whenever it comes back into view, and a page shown again must
draw at rest. With Windows' "Animation effects" disabled nothing travels; fades stay.

## Pitfalls (checked)

1. Win32 calls that message a window at once (`SetWindowPos`, `ShowWindow`, activation) run outside
   GPUI's update, through `hub::later`; inside it GPUI misses the news and draws at the old size.
2. Windows are created hidden and placed before they are shown, so nothing flashes.
3. Kit's `TitleBar` is a drag area from end to end; everything clickable in it needs `.occlude()`,
   on a wrapper for a button that opens a menu. The self-test asks `WM_NCHITTEST` to prove it.
4. `use gpui_kit::*` brings GPUI's `test` macro: test modules import by name.
5. Lazy iterators holding `cx.listener` borrow `cx`: collect rows into a `Vec` first.
6. `set_value` on Kit inputs emits no change event.
7. `PrintWindow(hwnd, dc, 2)` captures GPUI windows even off screen; the self-test parks windows at
   -32000 and never activates them.

## Self-test and benchmark

- `deepl-rust.exe --selftest <folder>`: both windows off screen, no focus, no taskbar button, no
  keyboard hooks; snapshots of every screen, hit tests of the title bar, posted clicks, memory.
- `deepl-rust.exe --bench <folder>`: a start into the tray, measured: time to ready windows, memory at
  start, in the tray, with the main window, after it is given back. Writes `bench.json`.

Both use their own data folder (`<folder>\selftest-data`) and touch nothing else.
