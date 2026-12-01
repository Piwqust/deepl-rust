<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
  <img src="docs/assets/banner-light.svg" alt="DeepL Rust: the DeepL desktop app for Windows, rebuilt in Rust" width="100%">
</picture>

<p align="center">
  <a href="https://github.com/Piwqust/deepl-rust/releases/latest"><img src="https://img.shields.io/github/v/release/Piwqust/deepl-rust?style=flat-square&color=c4321d&label=download" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-3f6fb5?style=flat-square" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/Rust-stable-c4321d?style=flat-square&logo=rust&logoColor=white" alt="Rust stable">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-57534e?style=flat-square" alt="MIT license"></a>
  <a href="https://github.com/Piwqust/deepl-rust/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Piwqust/deepl-rust/ci.yml?style=flat-square&label=CI" alt="CI"></a>
</p>

<p align="center">
  <b>Select text anywhere, press <kbd>Ctrl</kbd>+<kbd>C</kbd>+<kbd>C</kbd>, read the translation.</b><br>
  Everything you use DeepL for Windows for, in one native 17 MB file that sits in the tray on 42 MB.
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#features">Features</a> ·
  <a href="#how-it-stays-small">How it stays small</a> ·
  <a href="#build">Build</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="README.ru.md">По-русски</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/main-translate-dark.png">
  <img src="docs/screenshots/main-translate-light.png" alt="The translator" width="100%">
</picture>

## Why

DeepL's own Windows app is .NET, WPF and an embedded Chromium: five processes, 415 files and close to
a gigabyte of memory, mostly to wait in the tray for Ctrl+C+C. DeepL Rust does the same job as a single
native process with no browser inside. It signs in with **your own DeepL account** (a free one works)
through DeepL's official [MCP server](https://developers.deepl.com/docs/mcp). No API key, nothing to pay.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/compare-dark.svg">
  <img src="docs/assets/compare-light.svg" alt="Memory in the tray: DeepL 895–972 MB, DeepL Rust 42 MB. Processes: 5 vs 1. Files on disk: 415 vs 1." width="100%">
</picture>

| Measured on one PC | DeepL for Windows 26.11 | DeepL Rust 0.5 |
|---|---:|---:|
| Committed memory, waiting in the tray | 895–972 MB | **42 MB** |
| Committed memory, main window open | 895–972 MB | **70–74 MB** |
| Working set in the tray (Task Manager's «Memory») | 840–950 MB | **1.1 MB** |
| From launch to ready windows | not measured | **0.06–0.07 s** |
| From Ctrl+C+C to the mini window being ready | not measured | **2 ms** |
| Processes / files | 5 / 415 | **1 / 1** |

i9-14900K, RTX 4080, Windows 11; `deepl-rust.exe --bench`, three runs. Method and raw numbers:
[docs/PERFORMANCE.md](docs/PERFORMANCE.md).

## Install

1. Download `deepl-rust.exe` from the [latest release](https://github.com/Piwqust/deepl-rust/releases/latest).
2. Quit DeepL's own app, otherwise both of them answer Ctrl+C+C.
3. Run `deepl-rust.exe`, press **Войти**, sign in to DeepL in your browser and allow access.
4. Select text in any program and press C twice while holding Ctrl.

Closing the window keeps DeepL Rust in the tray. Its data lives in `%LOCALAPPDATA%\DeepLRust`: the
sign-in and the history are encrypted for your Windows account, and the log holds events and timings,
never texts or tokens.

## Features

<table>
<tr>
<td width="50%" valign="top">

**Ctrl+C+C anywhere.** The mini window opens at your text, with the translation, a language
search, Copy, Edit in the app and **Replace**, which puts the result over the selection.

</td>
<td width="50%" valign="top">

**DeepL Write.** Correct or improve, choose a style and a tone; changes are highlighted.
<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>W</kbd> on any selection.

</td>
</tr>
<tr>
<td valign="top">

**Translation while writing.** Select your own text in an editor, press a shortcut, and the
translation replaces it. Off until you turn it on.

</td>
<td valign="top">

**Text on the screen.** <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>O</kbd>, circle any text; Windows reads it
(up to three languages, with dark-theme inversion fallback) and DeepL translates it.

</td>
</tr>
<tr>
<td valign="top">

**Files and pictures.** DOCX, PPTX, XLSX, PDF and more through DeepL. Pictures and `.txt` go as text,
so they don't use DeepL's monthly document quota.

</td>
<td valign="top">

**History and Saved.** Encrypted on your PC, searchable; star what you reuse and export it to CSV.

</td>
</tr>
<tr>
<td valign="top">

**Settings laid out as DeepL's.** Start with Windows, what the close button does, your own shortcuts,
programs where shortcuts stay off, a proxy, log export, light and dark themes.

</td>
<td valign="top">

**Quiet motion.** Answers fade in, pages settle in 180 ms, a slow answer shows a ring and a quick one
never does. With Windows' «Show animations» off, nothing moves.

</td>
</tr>
</table>

<table>
<tr>
<td width="50%">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/quick-translate-dark.png">
  <img src="docs/screenshots/quick-translate-light.png" alt="The mini window" width="100%">
</picture>
</td>
<td width="50%">
<img src="docs/screenshots/quick-write-style.png" alt="Write in the mini window, with styles and tones" width="100%">
</td>
</tr>
<tr>
<td>
<img src="docs/screenshots/main-history.png" alt="History" width="100%">
</td>
<td>
<img src="docs/screenshots/main-write-light.png" alt="DeepL Write in the main window" width="100%">
</td>
</tr>
</table>

The interface is in Russian for now; English is welcome as a contribution.

## How it stays small

- **No browser inside.** One Rust process draws its own windows with [GPUI](https://github.com/zed-industries/zed)
  and [GPUI Kit](https://github.com/longbridge/gpui-kit).
- **Software rendering by default.** A GPU driver alone brings well over 100 MB into a process; WARP,
  Windows' own rasteriser, is plenty for a translator and starts three times faster. The graphics
  card is one setting away.
- **Nothing made before it's needed.** The mini window waits ready and hidden, so Ctrl+C+C only fills
  and shows it. The main window is made when you first open it (~10–14 ms) and given back after three
  minutes in the tray, with your text kept.
- **Memory returned in the tray.** When the app goes to the tray it hands unused pages back to Windows.
- **Raw Input, not a keyboard hook.** It never sits in the path of other programs' keystrokes.

More in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Build

Windows 10 or 11 (x64), Rust stable with the MSVC toolchain, and the Windows SDK (GPUI compiles its
shaders with `fxc.exe`).

```powershell
cargo build --release -p deepl-rust
```

```powershell
cargo test -p deepl-rust-core -p deepl-rust
```

```powershell
target\release\deepl-rust.exe --selftest $env:TEMP\deepl-rust-selftest
```

The self-test draws every screen off screen, takes no focus and uses its own data folder;
`--bench` measures a start into the tray the same way.

## Contributing & Security

- Contributions, bug reports and UI translations are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).
- Security notes and DPAPI storage details: [SECURITY.md](SECURITY.md).

## Questions

**Is this DeepL's app?** No. It is an independent project that talks to DeepL's public MCP server
with your own account.

**Do I need an API key or a paid plan?** No. A free DeepL account works; DeepL's own limits for it
apply (50,000 characters of text and one document a month), counted by DeepL's server.

**What isn't there?** Voice translation, glossary editing and team features: DeepL doesn't offer them
through its MCP server. The Voice page leads to DeepL Voice.

**macOS or Linux?** Not yet. The interface layer could follow, but Ctrl+C+C, the tray and OCR are
written against Windows.

## Legal

DeepL Rust is an independent, unofficial project, not affiliated with, endorsed or supported by
DeepL SE. "DeepL" is a trademark of DeepL SE and is used only to name the service the app connects to.
The app contains no DeepL code; the application icon is a Rust-red recoloring of DeepL's icon to
indicate the service it connects to. [MIT license](LICENSE); third-party notices in
[NOTICE.md](NOTICE.md).
