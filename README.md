<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/banner-dark.svg">
  <img alt="DeepL Rust — fast native DeepL client for Windows" src="docs/assets/banner-light.svg" width="100%">
</picture>

<br/>

[![Release](https://img.shields.io/github/v/release/Piwqust/deepl-rust?color=d64026&style=for-the-badge)](https://github.com/Piwqust/deepl-rust/releases/latest)
[![Platform](https://img.shields.io/badge/Windows_10%2F11-x64-1a1a1e?style=for-the-badge&logo=windows)](https://github.com/Piwqust/deepl-rust/releases)
[![macOS](https://img.shields.io/badge/macOS_13+-beta-1a1a1e?style=for-the-badge&logo=apple)](#macos-beta)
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

### macOS (beta)

A universal build for Apple silicon and Intel Macs, macOS 13 Ventura or later. Windows stays the primary build; the Mac build is compiled and checked on GitHub's macOS runners and has not yet been tried on a real Mac by the maintainers, so please report what you find in [Issues](https://github.com/Piwqust/deepl-rust/issues).

1. Download **`DeepL-Rust-X.Y.Z-macos-universal.dmg`** from the [**Latest Release**](https://github.com/Piwqust/deepl-rust/releases/latest), open it and drag **DeepL Rust** onto **Applications**.
2. **First launch of an unsigned app.** The project has no paid Apple Developer ID, so the app is signed ad hoc and not notarized, and macOS refuses a plain double-click the first time. Either right-click (or Control-click) **DeepL Rust** in Applications → **Open** → **Open**; on macOS 15 and later, if no *Open* button appears, go to **System Settings → Privacy & Security** and click **Open Anyway**. Or, in Terminal:

   ```bash
   xattr -dr com.apple.quarantine "/Applications/DeepL Rust.app"
   ```

3. DeepL Rust lives in the **menu bar** (no Dock icon until its window is open). Click **Sign in** to connect your DeepL account via the browser.

**Permissions.** macOS asks before an app may watch keys, press keys or see the screen. Settings → **Permissions** shows each one with a button to its pane in System Settings → Privacy & Security:

| Permission | Needed for | Without it |
|---|---|---|
| **Input Monitoring** | Noticing <kbd>⌘</kbd>+<kbd>C</kbd>+<kbd>C</kbd> in any app (a listen-only event tap: it only observes) | The gesture does nothing; the menu bar's *Translate clipboard* still works |
| **Accessibility** | Pressing <kbd>⌘</kbd><kbd>C</kbd> to copy the selection and <kbd>⌘</kbd><kbd>V</kbd> to put a translation back | Copy the text yourself first; *Replace* cannot paste |
| **Screen Recording** | The screen-capture translation (<kbd>⌃</kbd><kbd>⌥</kbd><kbd>O</kbd>) | The capture sees only the desktop picture |

macOS applies Input Monitoring and Screen Recording only after the app starts again (Settings → Permissions → *Restart DeepL Rust*). Because every build is signed ad hoc, macOS treats each new version as a new app: after an update you may have to allow these again (remove the old entry with **−**, then add the new one). The Mac build tells you when a new version is out but does not replace itself: download the new `.dmg` from the releases page.

Your sign-in and history are encrypted with a key kept in your login **Keychain** and stored in `~/Library/Application Support/DeepLRust`. *Open at login* is in Settings → General; Finder's **Open With → DeepL Rust** translates a document or picture. To uninstall, quit DeepL Rust from the menu bar and drag it from Applications to the Bin (delete `~/Library/Application Support/DeepLRust` to remove your data too).

---

## Keyboard Shortcuts

| Action | Default Shortcut | Customizable |
|---|---|---|
| Translate selected text | <kbd>Ctrl</kbd> + <kbd>C</kbd> + <kbd>C</kbd> | Toggle & options |
| Rewrite with DeepL Write | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>W</kbd> | Yes |
| Capture & translate screen region | <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>O</kbd> | Yes |
| Translate while writing (replace) | Disabled *(suggested <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>T</kbd>)* | Yes |
| Translate immediately | <kbd>Ctrl</kbd> + <kbd>Enter</kbd> | Built-in |

On a Mac the gesture is <kbd>⌘</kbd>+<kbd>C</kbd>+<kbd>C</kbd> (as in DeepL's own Mac app) and the shortcuts keep <kbd>⌃</kbd> Control: <kbd>⌃</kbd><kbd>⌥</kbd><kbd>W</kbd>, <kbd>⌃</kbd><kbd>⌥</kbd><kbd>O</kbd>, <kbd>⌃</kbd><kbd>⌥</kbd><kbd>T</kbd>. In the mini window <kbd>⌘</kbd><kbd>C</kbd>, <kbd>⌘</kbd><kbd>E</kbd> and <kbd>⌘</kbd><kbd>R</kbd> stand for Ctrl+C, Ctrl+E and Ctrl+R.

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

On a Mac (Xcode command line tools and Rust): `cargo clippy` and `cargo test -p deepl-rust-core` as above, and `bash packaging/macos/build-app.sh 0.0.0` for the universal `.app` and `.dmg` in `dist/macos`. The platform seam and what the Mac build has and has not been checked on are in [`docs/MACOS_PORT.md`](docs/MACOS_PORT.md).

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) for the crate map, Win32/GPUI architecture, and motion system details.

---

## License & Disclaimer

Released under the [MIT License](LICENSE). Third-party notices and vendored dependencies are documented in [`NOTICE.md`](NOTICE.md) and [`vendor/README.md`](vendor/README.md).

**Unofficial project:** DeepL Rust is not affiliated with, endorsed by, or sponsored by DeepL SE. All translations run against DeepL's official MCP endpoint using your own DeepL account.
