# Linux port

## 0. Status (2026-12-04): a Linux build exists

The plan below (sections 1 to 8, written 2026-12-02 when **no** Linux build existed) has been
carried out as far as the first release: DeepL Rust builds for Linux on the platform seam of
[`MACOS_PORT.md`](MACOS_PORT.md) section 4, in `core/src/sys/linux/`, and ships as an AppImage and
a `.deb` for x86_64 and arm64 beside the Windows files of each release. This section says what is
there, and, honestly, what was only compiled and what actually ran.

### What was built

| Area | Linux implementation | File |
|---|---|---|
| Session | X11, or Wayland with the app's windows on XWayland (`DEEPL_RUST_WAYLAND=1`: native Wayland) | `linux/session.rs` |
| Windows | X11 calls on GPUI's window id: place, size, hide (unmap), show and focus (EWMH), work area (RandR + `_NET_WORKAREA`), Xft.dpi; GPUI maps every new window, so the app unmaps the hidden ones itself | `linux/window.rs`, `app/src/main.rs` |
| Tray | StatusNotifierItem through `ksni` (D-Bus, no GTK), menu as on Windows; waits for a watcher where none runs (stock GNOME) | `linux/hook.rs` (`tray`) |
| Ctrl+C+C | XInput2 raw keys on the root window into the shared `keys::Detector`, keys matched by physical position (evdev codes), XTest keys ignored | `linux/hook.rs`, `linux/keymap.rs` |
| Shortcuts | X11: key grabs on the root (with Caps/Num Lock variants). Wayland: GlobalShortcuts portal (host app registered with the portal's registry first), with one extra "translate the selection" shortcut since the gesture is missing. Everywhere: `deepl-rust --shortcut translate|write|replace|screen` for a desktop's own shortcut | `linux/hook.rs`, `linux/portal.rs` |
| Selected text | DeepL's fetch steps as on Windows, with an XFixes change counter for the clipboard sequence; Ctrl+C injected through XTest only into X11 windows; the PRIMARY selection when nothing was copied (and first, for the Wayland shortcut) | `linux/hook.rs`, `linux/clip.rs` |
| Clipboard | `arboard` (X11, Wayland data-control); `x-kde-passwordManagerHint` marks a private copy | `linux/clip.rs` |
| Paste back | XTest Ctrl+V into X11 windows; elsewhere the translation stays on the clipboard | `linux/window.rs` |
| Screen capture | X11: own frozen-screen overlay with a drag rectangle (as on Windows). Wayland: Screenshot portal, interactive | `linux/capture.rs` |
| OCR | the `tesseract` program (layout mode, then block mode for a lone word, then a plain grey copy) | `linux/ocr.rs` |
| Sealed store | ChaCha20-Poly1305 with a key in the Secret Service (`oo7`), else a 0600 key file; files in `$XDG_DATA_HOME/deepl-rust` | `linux/seal.rs`, `store.rs` |
| Shell | XDG autostart file, `xdg-open`, FileManager1 `ShowItems`, file dialogs through the FileChooser portal, else zenity or kdialog | `linux/shell.rs` |
| One instance | `flock` on a lock file and a Unix socket in `$XDG_RUNTIME_DIR` (show, quit, files, shortcut commands) | `linux/instance.rs` |
| Install | none: the `.deb` or the AppImage is the install; the updater only says "Version X available" | `linux/install.rs` |
| HTTP | the shared `net/http_reqwest.rs` on rustls (system roots and webpki roots) | `core/Cargo.toml` |
| Wording | `core/locales/linux/*.json` over the shared texts, 16 languages (tray, proxy, keyring, Tesseract, autostart) | `core/src/i18n.rs` |
| Packaging | `.desktop` (`io.github.piwqust.DeepLRust`), AppStream metainfo, hicolor icons; AppImage via appimagetool, `.deb` via dpkg-deb with dpkg-shlibdeps dependencies | `packaging/linux/` |

### What ran, and where

| Check | Where | Result |
|---|---|---|
| `cargo clippy -D warnings` (core and app), `cargo test` (core and app) | Ubuntu 22.04 CI (`linux` job) and AlmaLinux 9 (WSL) | passes |
| Xvfb tests: Ctrl+C+C through XInput2 raw keys, Ctrl+Alt+W through the root key grab, window place/size/hide/show and work area, clipboard write/read and the XFixes change counter | Xvfb on CI and WSL (`core/src/sys/linux/xvfb_test.rs`); the keys are typed with XTest, which the test build accepts | passes |
| Tesseract OCR on a rendered word ("HELLO", and "HI", which layout mode alone misses) | CI and WSL with `tesseract-ocr-eng` | passes |
| Sealed store round trip, key file mode 0600, tampering detected | CI and WSL | passes |
| The release binary starts on Xvfb with a private D-Bus session, makes its windows, hands a second start over to the first, and quits on `--quit` | CI x86_64 (`packaging/linux/smoke.sh`) and WSL; arm64 runs it in the release job | passes on x86_64 |
| The settings window renders (lavapipe software Vulkan on Xvfb) | WSL; screenshot: [`screenshots/linux-settings-xvfb.png`](screenshots/linux-settings-xvfb.png) | renders, mini window hidden |
| AppImage and `.deb` are built; `dpkg-deb --info` reads the package (Depends from dpkg-shlibdeps: libc6 >= 2.35, libxcb1, libxkbcommon, plus the libraries GPUI opens at run time) | CI x86_64 | builds; never installed on a desktop yet |

### Compiled only, not run anywhere yet

These need a real desktop session (a panel, a portal backend, a keyring, a window manager), which
neither CI nor WSL has:

* the tray icon and its menu (needs a StatusNotifierWatcher: KDE, Xfce, GNOME with AppIndicator);
* the GlobalShortcuts, Screenshot and FileChooser portals (GNOME, KDE);
* the Secret Service key (GNOME Keyring, KWallet): only the file fallback ran;
* focus and stacking under a real window manager (EWMH `_NET_ACTIVE_WINDOW`, `_NET_WM_STATE`), the
  mini window at the pointer, click-outside closing;
* paste back and the injected Ctrl+C into another program (XTest into a focused X11 window);
* the X11 capture overlay (needs a pointer drag), the private-clipboard flag from KeePassXC;
* sign-in and translation against DeepL (needs an account; the HTTP client is the macOS one);
* the AppImage and the `.deb` installed on a desktop distribution, and the autostart entry;
* native Wayland windows (`DEEPL_RUST_WAYLAND=1`);
* aarch64 beyond its CI smoke run.

The next step is the QA matrix of section 3, row 20: GNOME Wayland, KDE Wayland, one X11 desktop.

## The plan, as assessed on 2026-12-02

Kept as written then, before any Linux build: nothing had been compiled for Linux (see [How this was checked](#7-how-this-was-checked)). Written 2026-12-02 against
`main` at `87f40da` (v0.6.0), as a companion to [`MACOS_PORT.md`](MACOS_PORT.md); the platform seam
(`cfg` modules with the existing function names, neutral types, Windows files untouched) is
described in section 4 of that file and is not repeated here.

## 1. Verdict

A Linux build is feasible, and it is a **different product shape**, not a copy of the Windows one.
GPUI has a Linux backend of the same version as the Windows one (`gpui-pre-linux 0.3.15`, X11 and
Wayland both on by default, already in `Cargo.lock`), so the windows are not the problem. The
problem is that the app is built on three things Wayland deliberately forbids to ordinary programs:

1. watching the keyboard while another program has focus (the Ctrl+C+C gesture),
2. reading the selection or clipboard while another program has focus,
3. typing into another program (Ctrl+C injected to fetch text, Ctrl+V to put the translation back),

and one more it cannot do: placing a window at a chosen screen position (the mini window next to
the caret or pointer).

| | |
|---|---|
| Effort | **55 to 90 working days**, one developer, if macOS is not done first. About 8 to 12 days less if the macOS M0 seam, HTTP, secret-sealing and fetch-state-machine work already exists, because that work is shared. |
| What works where | X11 sessions: everything, including the gesture. Wayland (GNOME 48+, KDE Plasma 5.27+): hotkeys through the XDG portal, "Translate clipboard", OCR of files and screenshots; selected-text fetch and paste-back only where the compositor allows it. |
| Hardware and CI | Any Linux PC or VM per desktop under test. CI: GitHub `ubuntu-22.04` or `ubuntu-24.04` (x86_64) and `ubuntu-24.04-arm` (aarch64), free for public repositories. |
| Binary | Per architecture. AppImage and `.deb` first, Flatpak later. |
| Recommended first milestone | L1 in section 5: about 12 to 16 days after the shared M0. |

### The three biggest risks

1. **Wayland removes the core interaction.** A global double-tap of a key cannot be received on
   Wayland: the GlobalShortcuts portal binds chords the user confirms, not key sequences, and the
   fallback (reading `/dev/input` through the `input` group) is not acceptable as a default. Under
   XWayland an X grab sees only keys going to X11 windows, and recent GNOME no longer honours
   XWayland-side global grabs at all. Reading the selection from the background needs
   `ext-data-control-v1` or `wlr-data-control`; KDE and wlroots compositors have them, **GNOME's
   Mutter implements neither**. Injecting keys needs the RemoteDesktop portal (a consent dialog) or
   libei. The honest result: the Ctrl+C+C gesture exists on X11 only, and elsewhere the flow is
   "press a hotkey, or use the tray, with text already on the clipboard".
2. **Window placement and focus.** On Wayland a client cannot set its own position; the compositor
   decides, unless the compositor offers `wlr-layer-shell` (GPUI binds it when present; GNOME does
   not offer it). On X11, GPUI makes `PopUp` windows override-redirect, which window managers do not
   give keyboard focus, so Esc and typing in the mini window need explicit focus handling. The
   "appears at the caret" behaviour is X11-only.
3. **Fragmentation of the environment.** Stock GNOME shows no tray icon without an AppIndicator
   extension; there is no OS OCR (Tesseract must be built or shipped, with language data); the
   Linux renderer is wgpu and needs a Vulkan or GL driver (virtual machines and old GPUs fall back
   to slow software rendering, and the Windows memory and start-up figures do not apply); and
   glibc and library versions differ between distributions. The QA matrix is the largest single
   cost.

## 2. What differs from macOS

* GPUI already supplies, through `ashpd` portals, the file open and save dialogs, `open_url`,
  `reveal_path`, the dark-mode setting and idle inhibit. Missing portal implementation gives an
  explicit error string in GPUI's source ("Couldn't open file picker due to missing
  xdg-desktop-portal implementation").
* There is **no operating-system permission model** like macOS's: on X11 anything may read keys
  and screens. On Wayland the portals ask the user at first use and remember (a restore token).
* There are **two window systems at run time**. The platform layer must pick a backend for global
  keys, clipboard and key injection from `XDG_SESSION_TYPE` and the compositor's advertised
  protocols. This is the one place a small private trait is justified.
* An app id and an installed `.desktop` file matter: from `xdg-desktop-portal` 1.21 the
  GlobalShortcuts portal refuses a session without an app id ("An app id is required").

## 3. Module table

| # | Module | Windows today | Linux equivalent | Limits | Days |
|---|---|---|---|---|---|
| 1 | Windows and popup (`sys/window.rs`, `quick.rs`) | Win32 `HWND`, `SetWindowPos`, focus stealing via `AttachThreadInput` | GPUI draws. X11: move with `ConfigureWindow`, focus with `_NET_ACTIVE_WINDOW` / `XSetInputFocus` (the `PopUp` kind is override-redirect with `_NET_WM_WINDOW_TYPE_NOTIFICATION`). Wayland: xdg toplevel placed by the compositor, or `wlr-layer-shell` where offered; activation by `xdg-activation` token. | No caret or pointer placement on GNOME Wayland; show centered or let the compositor choose | 4 to 7 |
| 2 | Tray (`hook.rs`) | `Shell_NotifyIconW` | StatusNotifierItem over D-Bus: the `ksni` crate or `tray-icon` with its `ksni` feature (no GTK). | Stock GNOME has no tray without the AppIndicator extension; then the main window must remain the way in, and a notification says the shortcuts are active | 2 to 3 |
| 3 | Ctrl+C+C gesture (`hook.rs`, `keys.rs`) | Raw Input, `RIDEV_INPUTSINK` | X11: XInput2 `XI_RawKeyPress` and `XI_RawKeyRelease` on the root window (`x11rb`), fed to the existing `Detector`; no permission, but it is a key logger by construction, so show a visible "watching keys" indicator and do not store keys. Wayland: not possible without `evdev` and the `input` group; do not enable by default. | X11 sessions only | 3 to 4 |
| 4 | Global shortcuts (`RegisterHotKey`) | `WM_HOTKEY` | X11: key grab on the root window (`global-hotkey` crate). Wayland: `org.freedesktop.portal.GlobalShortcuts` through `ashpd` (GNOME 48+, KDE Plasma 5.27+, Hyprland). The user confirms the binding; the desktop may change the keys; bindings persist per app id. | Needs an app id and installed `.desktop`; not available on sway and most wlroots compositors | 3 to 4 |
| 5 | Selected-text fetch (`hook.rs` state machine) | Timer, optional injected Ctrl+C, wait for the clipboard sequence number | Shared extracted state machine (see macOS row 5) with a Linux source of text: X11 PRIMARY selection or clipboard through XFixes selection-notify (no sequence number exists, count the notifications); Wayland with data-control: `wl_data_device` selection through `ext-data-control-v1` or `wlr-data-control`; Wayland without it (GNOME): only the clipboard, read after the app's own window is focused. | Selected-text-without-copy only where PRIMARY or data-control exists | 4 to 6 |
| 6 | Clipboard (`sys/clip.rs`) | Sequence number, `ExcludeClipboardContentFromMonitorProcessing` | GPUI has clipboard read and write; background reads as above. Private copies are marked by the MIME type `x-kde-passwordManagerHint` (set by KeePassXC; verify per password manager). | Different on X11, KDE Wayland, wlroots and GNOME | 4 to 6 |
| 7 | Source app, caret, block list | Foreground `HWND`, `GetGUIThreadInfo`, exe name | X11: `_NET_ACTIVE_WINDOW` then `WM_CLASS` / `_NET_WM_PID` for the block list; caret has no standard source, use the pointer. Wayland: the focused program is not exposed to clients, so no block list and no caret. | Block list is X11-only; document it | 1 to 3 |
| 8 | Screen capture (`sys/capture.rs`) | GDI copy, dim, drag | X11: `XGetImage` on the root plus an own overlay window. Wayland: `org.freedesktop.portal.Screenshot` with `interactive` (area selection is the desktop's own UI; portal interface v3 adds an `Area` target) via `ashpd`, result is a PNG file, fed to OCR. | The portal asks consent on first use | 4 to 6 |
| 9 | OCR (`sys/ocr.rs`) | `Windows.Media.Ocr` | No OS engine. Tesseract through `tesseract-rs` (system `libtesseract` via pkg-config, or built-in with embedded data). Language list = installed traineddata; ship English, offer others as a download or as distro packages; up to 3 languages as today. The pure helpers (`join_paragraphs`, `shrink`, `plain_copy`, `upscale`) are shared and matter more here, since Tesseract is weaker on stylised text than Windows OCR. | Quality and footprint differ from Windows; add about 15 MB per language of data | 4 to 6 |
| 10 | Secret storage (`store.rs`) | DPAPI | Secret Service over D-Bus with the `oo7` crate (GNOME Keyring, KWallet, oo7-daemon; encrypted-file backend with the Secret portal inside a sandbox) holding a random key, plus AEAD sealing of files, the same scheme as macOS. No keyring running (headless, minimal window managers): encrypted file with a key beside it, which is obfuscation only, and the app must say so. Files in `$XDG_DATA_HOME/deepl-rust` (default `~/.local/share`). | Weaker guarantee without a keyring | 2 to 3 |
| 11 | HTTP (`net/http.rs`) | WinHTTP | `reqwest::blocking` with rustls and the platform certificate verifier, so no dependency on a distribution's OpenSSL version; same code as macOS apart from the TLS feature. Proxy: the app's own setting plus the standard environment variables; GNOME or KDE proxy settings are not read automatically. | System proxy setting is not honoured | 1 to 3 |
| 12 | Shell (`sys/shell.rs`) | Run key, mutex, `ShellExecuteW`, pickers | Autostart: `~/.config/autostart/deepl-rust.desktop` (inside Flatpak: the Background portal). One instance: a D-Bus well-known name through `zbus` (a second start calls `Activate` on the first). Open URL, reveal, pickers: GPUI (OpenURI and FileChooser portals); "show in folder": `org.freedesktop.FileManager1.ShowItems`. Pickers are async, as on macOS. | Requires a running portal | 3 to 4 |
| 13 | Paste back and injected copy (`SendInput`) | Ctrl+C, Ctrl+V | X11: XTest fake key events through `x11rb`. Wayland: `org.freedesktop.portal.RemoteDesktop` with libei (`ConnectToEIS`), consent dialog on first use and a stored restore token; wlroots compositors: virtual-keyboard protocol. | "Replace" is X11 plus consenting GNOME and KDE; elsewhere the translation stays on the clipboard | 3 to 5 |
| 14 | UI conventions | Win32 caption buttons, Segoe UI | GPUI draws its own title bar (client-side decorations); fractional scaling and HiDPI; system fonts; key bindings; app id and icon theme integration. | | 2 to 4 |
| 15 | Process helpers (`util.rs`) | tick count, working set, heap compaction | `clock_gettime(CLOCK_MONOTONIC)`, `/proc/self/statm`, `malloc_trim(0)`; locale names from the locale database | | 0.5 |
| 16 | Strings | "Windows OCR", "tray", "DPAPI", Ctrl labels | "system tray where available", "Tesseract", "Secret Service"; shortcut labels | | 1 |
| 17 | Self-test and bench | `PrintWindow`, `WM_NCHITTEST` | Stays `#[cfg(windows)]`; a Linux version needs an offscreen render path | deferrable | 3 to 5 |
| 18 | Shared seam (M0) | | Same as macOS M0; counted once | | 0 to 3 |
| 19 | Packaging and CI | single exe, zip, `windows-latest` | See section 6 | | 3 to 5 |
| 20 | QA matrix | | GNOME Wayland, KDE Wayland, one X11 desktop, one wlroots compositor, a VM with software rendering, aarch64 | | 6 to 10 |

Sum of the ranges: 53.5 to 88.5 days, including the deferrable self-test port (3 to 5).

## 4. What the user sees (permissions and setup)

| Situation | What happens |
|---|---|
| Wayland, first hotkey registration | The desktop shows its own dialog (GNOME) or binds silently and lists it in Settings (KDE). The user may be given different keys. The app must show the key the desktop actually bound. |
| Wayland, injecting keys or reading selection through the RemoteDesktop portal | A consent dialog "allow this app to control your computer"; the app stores the restore token and asks no more until revoked. |
| Wayland, screenshot | Consent on first use; area selection UI is the desktop's. |
| X11 | No prompts. The app must say plainly that the gesture reads keys. |
| No tray | A one-time notice that the app runs in the background and how to open it. |
| No keyring | A notice that sign-in data is stored without a keyring. |

## 5. Milestones

**L0: the shared seam**, identical to macOS M0 (about 2 to 3 days, once for both platforms); a Linux
CI job runs `cargo check`, `clippy -D warnings` and the pure tests.

**L1, recommended first milestone (about 12 to 16 days): a window app that works everywhere.**
Windows and popup on X11 and Wayland, HTTP, Secret Service with the file fallback, shell (autostart,
open, pickers), tray where the desktop offers one, **Translate clipboard** from the tray or from a
portal hotkey, mini window shown centered on Wayland and at the pointer on X11, history. No OCR, no
capture, no injection. It runs on every desktop and shows what the Linux product honestly is.

**L2: X11 depth** (rows 3, 5, 6, 7, 13: gesture, selection, paste back, block list). **L3: Wayland
depth** (portal hotkeys done in L1; data-control, libei, portal screenshot). **L4: OCR** (row 9) and
capture (row 8). **L5: AppImage, `.deb`, release CI.** **L6: QA matrix.** The product decision
that must come before L2: whether the gesture on Linux is X11-only and documented as such.

## 6. Packaging, CI and the binary

* **CI.** `ubuntu-24.04` (x86_64) and `ubuntu-24.04-arm` (aarch64), free for public repositories.
  Build on the oldest runner image still offered (`ubuntu-22.04` until it is retired, which
  endoflife.date lists for April 2027) so the binary runs on the oldest glibc worth supporting.
  Install the build dependencies GPUI needs (Wayland, xkbcommon, xcb, fontconfig, Vulkan headers)
  with `apt`; the exact list is learned on the first CI run.
* **Formats.** AppImage (closest to the single-file Windows exe; needs FUSE 2 on some newer
  distributions), `.deb` (declares its library dependencies), `tar.gz`. Flatpak later: portals fit
  it well, but the tray needs `--talk-name=org.kde.StatusNotifierWatcher`, raw key reading needs
  `--socket=x11` and so exposes keys to the sandbox, and Flathub review takes time.
* **Static linking is not an option:** GPUI needs the system's windowing and graphics libraries.
  Tesseract can be built in or linked from the distribution; decide at L4.
* **Install integration.** A `.desktop` file with a reverse-DNS app id (needed by the
  GlobalShortcuts portal), icons in the hicolor theme from `assets/deepl-rust.png`, and an AppStream
  metainfo file for software centres.
* **Signing.** No platform signing exists; publish SHA-256 sums beside the assets, as the Windows
  release does, and optionally a GPG signature.
* **Updates.** `update.rs` only checks GitHub for a newer tag and opens the releases page; that
  works unchanged. Package-manager updates are a later decision.

## 7. How this was checked

* Read in full: the same Windows modules listed in `MACOS_PORT.md`.
* GPUI's Linux backend was read in the local crate cache (`gpui-pre-linux 0.3.15`): features
  `wayland` and `x11` are default; the Wayland client binds `xdg-activation` and, if offered,
  `wlr-layer-shell`; `PopUp` on X11 is override-redirect with `_NET_WM_WINDOW_TYPE_NOTIFICATION`
  and windows are moved with `ConfigureWindow`; file dialogs and `open_url` go through `ashpd`
  portals.
* Desktop facts come from public sources read in this session: the XDG Desktop Portal
  documentation (GlobalShortcuts, RemoteDesktop, Screenshot), the Electron global-shortcut
  documentation, the Wayland clipboard-manager compatibility reports for Mutter, KWin and
  wlroots compositors, the Flatpak desktop-integration documentation, and crate pages for `ksni`,
  `tray-icon`, `oo7` and `tesseract-rs`. Compositor support changes between releases; re-check
  before building on any one row.
* **Not done:** no Linux target was added, nothing was compiled or run, and no spike was written
  for Linux. The macOS spike (`spikes/macos-seams/`) was possible from Windows because Apple's
  bindings are plain Rust; the Linux equivalents (`x11rb`, `ashpd`, `oo7`, Tesseract) pull system
  libraries or D-Bus code and are better checked on a Linux runner.
* No code in `core/` or `app/` was changed; the Windows tests and lints were not re-run for that
  reason.

## 8. Open questions for the owner

1. Is an X11-only gesture acceptable, with portal hotkeys and "Translate clipboard" as the
   Wayland story?
2. Which desktops are in scope for the first release (GNOME and KDE on Wayland, one X11 desktop)?
3. Is bundling Tesseract (and which languages) acceptable for size, or should it use the
   distribution's package?
4. AppImage and `.deb` first, Flatpak later?
5. A reverse-DNS app id (for example `io.github.piwqust.deepl-rust`); it must match the `.desktop`
   file and cannot change without resetting users' shortcut bindings.
