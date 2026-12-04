<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
  <img alt="DeepL Rust — fast native DeepL client for Windows" src="docs/assets/banner-light.svg" width="100%">
</picture>

<br/>

[![Release](https://img.shields.io/github/v/release/Piwqust/deepl-rust?color=d64026&style=for-the-badge)](https://github.com/Piwqust/deepl-rust/releases/latest)
[![Platform](https://img.shields.io/badge/Windows_10%2F11-x64-1a1a1e?style=for-the-badge&logo=windows)](https://github.com/Piwqust/deepl-rust/releases)
[![Languages](https://img.shields.io/badge/UI_Languages-16_Official-b8311b?style=for-the-badge)](#16-official-deepl-ui-languages)
[![License](https://img.shields.io/badge/License-MIT-0d8a5f?style=for-the-badge)](LICENSE)

<h3>Fast, lightweight Windows desktop client for DeepL — written in Rust with GPUI.</h3>

<p>
  <strong>One 17.1 MB executable.</strong> No Electron, no Chromium, no .NET runtime, and no API key required.<br/>
  Sign in with your own free or Pro DeepL account via DeepL's official MCP server, select text in any Windows app, and press <kbd>Ctrl</kbd>+<kbd>C</kbd>+<kbd>C</kbd>.
</p>

<br/>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/quick-translate-dark.png">
  <img alt="DeepL Rust mini popup" src="docs/screenshots/quick-translate-light.png" width="460">
</picture>

</div>

---

## Why DeepL Rust?

The official DeepL for Windows client bundles .NET, WPF, and Chromium (CefSharp) across 5 background processes consuming nearly a gigabyte of RAM. **DeepL Rust** replaces it with a single static Rust binary rendered natively with [GPUI](https://github.com/zed-industries/zed) over Windows WARP/Direct3D 11.

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/compare-dark.svg">
  <img alt="DeepL for Windows vs DeepL Rust comparison chart" src="docs/assets/compare-light.svg" width="760">
</picture>
</div>

| Metric *(Windows 11, same machine)* | Official DeepL 26.11 | **DeepL Rust 0.6.0** |
|---|---:|---:|
| **Cold startup to ready windows** | ~1–2 s | **60 ms** *(median of 3 runs)* |
| **Tray idle RAM (committed / working set)** | 895–972 MB / ~880 MB | **48 MB / 1.3 MB** |
| **OS processes in background** | 5 processes | **1 process** |
| **Files on disk** | 415 files | **1 executable (17.1 MB)** |
| **Ctrl+C+C popup response** | ~50–150 ms | **1.3 ms** |
| **UI locales built in** | 11 | **16 official DeepL locales** |

Full benchmark methodology & raw JSON logs: [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md).

---

## Features

- **Instant `Ctrl+C+C` Popup** — Highlight text anywhere in Windows and double-tap `Ctrl+C`. A lightweight floating popup translates immediately, remembers your Auto pair (`English ⇄ German`, etc.), and lets you **Copy**, **Open in app**, or **Replace** in place.
- **DeepL Write & Diff Highlights** — Built-in **Correct** and **Improve** modes with word-level emerald diff highlighting, 4 writing styles (*Academic, Business, Casual, Simple*), and 4 tones (*Confident, Diplomatic, Enthusiastic, Friendly*).
- **Documents & Image OCR** — Drag & drop `DOCX`, `PPTX`, `XLSX`, `PDF`, `HTML`, `TXT`, `PNG`, `JPEG`, and more. Images and plain `.txt` files run through Windows OCR locally first so you save document quota, with an instant *"Translate with DeepL"* fallback for stylized fonts.
- **Screen Region Capture** — Global shortcut (`Ctrl+Alt+O`) freezes the screen, captures any region, runs Windows OCR locally, and translates in the popup.
- **Translate While Writing** — Optional global shortcut (`Ctrl+Alt+T`) that translates selected text inside any editor and pastes the result directly back into place.
- **Local History & Saved CSV Export** — Searchable encrypted history cards stored strictly on your machine (`%LOCALAPPDATA%\DeepLRust`), one-click Copy & Star, and Excel-ready UTF-8 CSV export.
- **Privacy & Security** — OAuth 2.0 + PKCE browser sign-in (DeepL Rust never touches your password), session tokens & proxy credentials sealed with Windows **DPAPI**, app blocklist for password managers, and Raw Input instead of invasive low-level keyboard hooks.

---

## 16 Official DeepL UI Languages

DeepL Rust defaults to **English** and embeds complete compile-time translations (`core/locales/`, 478 strings including localized language names, plural rules, tray menus, and Windows dialogs) matching the official DeepL desktop app. Switch live in **Settings → General → App language** with zero restart:

| Code | Language | Code | Language |
|---|---|---|---|
| `en` | **English** *(default)* | `pl` | Polski |
| `de` | Deutsch | `pt-BR` | Português (Brasil) |
| `es` | Español | `pt-PT` | Português (Portugal) |
| `fr` | Français | `ru` | Русский |
| `it` | Italiano | `tr` | Türkçe |
| `ja` | 日本語 | `uk` | Українська |
| `ko` | 한국어 | `zh-Hans` | 中文（简体） |
| `nl` | Nederlands | `zh-Hant` | 中文（繁體） |

---

## Interface Gallery

<details open>
<summary><strong>Main Translator &amp; Dark Mode</strong></summary>
<br/>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/main-translate-dark.png">
  <img alt="DeepL Rust main translator" src="docs/screenshots/main-translate-light.png" width="100%">
</picture>
</details>

<details>
<summary><strong>DeepL Write, Documents, History &amp; Settings</strong></summary>
<br/>

| DeepL Write | Documents &amp; Files |
|---|---|
| ![DeepL Write](docs/screenshots/main-write-light.png) | ![Documents](docs/screenshots/main-documents.png) |

| History Cards | General Settings &amp; App Language |
|---|---|
| ![History](docs/screenshots/main-history.png) | ![General Settings](docs/screenshots/settings-general.png) |

</details>

---

## Installation

1. Download **`deepl-rust.exe`** from the [**Latest Release**](https://github.com/Piwqust/deepl-rust/releases/latest).
2. Close the official DeepL desktop app if it is running so `Ctrl+C+C` does not trigger both apps.
3. Run `deepl-rust.exe` and click **Sign in** to connect your DeepL account via browser OAuth.

On its first start the exe installs itself for your Windows user, with no administrator rights and no installer:

- the program goes to `%LOCALAPPDATA%\Programs\DeepL Rust` and keeps itself up to date from GitHub releases;
- **DeepL Rust** appears in the Start menu (pin it to Start or the taskbar like any app) and in **Settings → Apps → Installed apps**, where *Uninstall* removes it and asks whether to keep your history and sign-in;
- File Explorer gets **Translate with DeepL Rust** on documents and pictures (on Windows 11 under *Show more options*); Settings → General turns it off;
- a file that finishes translating while you work elsewhere shows a Windows notification with *Open* and *Show in folder*.
- right-click its taskbar or Start icon for *Translate clipboard*, *Translate screen area*, *Write* and *Settings*;
- Settings → Appearance can follow your Windows accent colour and put Windows 11's Mica material behind the main window.

> **Portable instead:** take `deepl-rust-vX.Y.Z-windows-x64.zip`. A file named `portable` next to the exe (the zip has one) or the `--portable` flag keeps it where it is, with no Start menu entry and no registry changes. Settings, encrypted OAuth tokens and history live in `%LOCALAPPDATA%\DeepLRust` either way. Settings → About → *Install* turns a portable copy into an installed one.

---

## Keyboard Shortcuts

| Action | Default Shortcut | Customizable |
|---|---|---|
| Translate selected text | <kbd>Ctrl</kbd> + <kbd>C</kbd> + <kbd>C</kbd> | Toggle & options |
| Rewrite with DeepL Write | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd> | Yes |
| Capture & translate screen region | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>O</kbd> | Yes |
| Translate while writing (replace) | Disabled *(suggested <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>T</kbd>)* | Yes |
| Translate immediately | <kbd>Ctrl</kbd> + <kbd>Enter</kbd> | Built-in |

---

## Building from Source

Requires Windows 10/11 (x64) and [Rust](https://rustup.rs/) 1.85+.

```powershell
# Check lints and run all 50 unit tests
cargo clippy -p deepl-rust-core -p deepl-rust --all-targets -- -D warnings
cargo test -p deepl-rust-core -p deepl-rust

# Build portable release binary (fat LTO)
cargo build --release -p deepl-rust

# Automated UI self-test & benchmark
.\target\release\deepl-rust.exe --selftest "$env:TEMP\deepl-rust-selftest"
.\target\release\deepl-rust.exe --bench "$env:TEMP\deepl-rust-bench"
```

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the crate map, Win32/GPUI architecture, and motion system details.

---

## License & Disclaimer

Released under the [MIT License](LICENSE). Third-party notices and vendored dependencies are documented in [`NOTICE.md`](NOTICE.md) and [`vendor/README.md`](vendor/README.md).

**Unofficial project:** DeepL Rust is not affiliated with, endorsed by, or sponsored by DeepL SE. All translations run against DeepL's official MCP endpoint using your own DeepL account.
