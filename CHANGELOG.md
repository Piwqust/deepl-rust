# Changelog

## 0.10.1 (2026-12-19)

- **Safer dependencies:** `serde_json` 1.0.157 fixes RUSTSEC-2026-0649, RUSTSEC-2026-0650 and
  RUSTSEC-2026-0659; the second could crash the app on specially made JSON. Withdrawn releases of
  `serde`, `pin-project-lite` and `sha2` are replaced.
- `deepl-rust --version` and `deepl-rust --help` now print and exit. Before, they started the app.

## 0.10.0 (2026-12-04)

### Linux (new)

- **DeepL Rust runs on Linux** (x86_64 and arm64). Each release now carries
  `DeepL-Rust-<version>-linux-<arch>.AppImage` (glibc 2.35+: Ubuntu 22.04, Debian 12, Fedora 36
  and newer) and `deepl-rust_<version>_<arch>.deb` beside the Windows and macOS files.
- **X11:** works as on Windows, Ctrl+C+C included (XInput2 raw keys), shortcuts as key grabs,
  paste back through XTest, screen capture through DeepL Rust's own overlay.
- **Wayland:** the windows run through XWayland; the shortcuts go through the desktop's
  GlobalShortcuts portal (GNOME 48+, KDE Plasma 5.27+), with an extra *Translate the selection*
  shortcut (Ctrl+Alt+C) in place of the gesture; `deepl-rust --shortcut translate|write|replace|screen`
  serves desktops without that portal. Screen capture through the desktop's screenshot dialog.
- Tray as a StatusNotifierItem (GNOME needs the AppIndicator extension), OCR through Tesseract,
  the sign-in sealed with a key in the desktop's keyring (Secret Service) or a private key file,
  XDG autostart, Linux wording in all 16 languages.
- Updates are announced on the About page; the AppImage or `.deb` is replaced by hand.
- See the README's Linux section, and `docs/LINUX_PORT.md` for what was tested where (CI on
  Xvfb) and what has not yet run on a real desktop.

## 0.9.0 (2026-12-04)

### Windows

- **Jump list:** right-click DeepL Rust on the taskbar or in Start for *Translate clipboard*,
  *Translate screen area*, *Write* and *Settings*. Each works whether or not DeepL Rust runs
  (`deepl-rust.exe --action clipboard|screen|write|settings`), in the app language.
- **Windows accent colour:** Settings → Appearance → *Accent colour* can follow the colour chosen
  in Windows (buttons, the chosen tab, selections, links) and changes with it live.
- **Mica background** (Windows 11 22H2 and later, off by default): Settings → Appearance →
  *Mica background* puts Windows 11's translucent material behind the main window; cards, menus
  and the mini window stay solid. Text in that window is smoothed in greyscale, as in other apps
  with Mica.
- **Dark tray menu:** the tray icon's menu follows the app's light or dark theme.
- **Efficiency mode:** while only the tray icon is there (no main window, mini window hidden)
  Windows runs DeepL Rust with EcoQoS; the first Ctrl+C, a shortcut or a tray click turns it off
  before any window is shown.
- **Windows notifications switch** in Settings → General.
- **Explorer with many files:** selecting several files and choosing *Translate with DeepL Rust*
  opens them as one batch; when DeepL Rust was not running, no file is lost while the first copy
  starts.
- The installed copy repairs its Start menu shortcut, Installed apps entry, Explorer entry and
  jump list on start when one of them is missing or points elsewhere.
- **Removed:** the one-time moves from the app's earlier names (Tolmach's folder and autostart,
  CopyCopy's sign-in), unused since 0.3.

### macOS (beta)

- **macOS build (beta):** `DeepL-Rust-0.9.0-macos-universal.dmg`, one `DeepL Rust.app` for Apple
  silicon and Intel, macOS 13 or later. It lives in the menu bar; `⌘C+C` translates the selection
  (a listen-only event tap feeding the same detector as Windows), the shortcuts keep Control
  (`⌃⌥W`, `⌃⌥O`, `⌃⌥T`), Apple Vision reads pictures and screen captures (`screencapture`), the
  sign-in and history are sealed with a key in the login Keychain, and HTTP runs on the system's
  TLS and proxy settings. Settings → *Permissions* shows Input Monitoring, Accessibility and
  Screen Recording with buttons to System Settings; Mac menus and `⌘` keys; *Open at login*;
  Finder's *Open With*. The app is signed ad hoc, not notarized: the README has the first-launch
  steps. It was built and checked on GitHub's macOS runners only (`docs/MACOS_PORT.md` lists what
  still needs a real Mac); a Mac build reports new versions but does not replace itself.

## 0.8.0 (2026-12-04)

- **Installs itself like a Windows app:** the downloaded `deepl-rust.exe` copies itself into
  `%LOCALAPPDATA%\Programs\DeepL Rust` on first start (per user, no administrator rights), adds a
  Start menu shortcut and an entry in Settings → Apps → Installed apps, and restarts from there.
  *Uninstall* there closes the running copy, removes the shortcut, the Explorer menu, start with
  Windows and the program folder, and asks whether to delete history and sign-in as well
  (`deepl-rust.exe --uninstall [--quiet]`). The release zip carries a `portable` marker and stays
  portable; Settings → About shows which kind is running and offers *Install* to a portable copy.
- **One app to Windows:** the windows, the Start menu shortcut and the notifications share the
  AppUserModelID `DeepLRust`, so a pinned taskbar icon and the running windows are one button.
- **"Translate with DeepL Rust" in File Explorer** for every document and picture type DeepL Rust
  translates (on Windows 11 under *Show more options*). The file goes to the running copy, which
  opens the Files or Images page and starts at once. Settings → General turns the entry off; it
  follows the app language.
- **Windows notifications:** a file translation that finishes or fails while no DeepL Rust window
  is in front shows a toast with *Open* and *Show in folder*; after an automatic update a toast
  names the new version with a link to what changed.

## 0.7.0 (2026-12-03)

- **Mini window fits its text:** after `Ctrl+C+C` the window takes the size of the text: a word or
  two gets a compact window, a page of text a tall one (up to 85 % of the screen) that scrolls.
  It grows again when the answer arrives, keeps its top edge (or its bottom edge when it opened
  above the selection), and leaves a size the owner set by hand alone until it next opens.
  Settings → General → *Fit the mini window to the text* turns it off.
- **Click outside closes the mini window:** a mouse button pressed anywhere outside it hides it,
  even when Windows did not hand it the focus. The mouse is read through Raw Input only while the
  window is open.
- **Automatic updates from GitHub:** a minute after start and every six hours DeepL Rust looks at the
  latest release, downloads `deepl-rust.exe`, checks it against the published SHA-256, puts it in
  place of the running file and restarts into it once no window is open. About shows the state and
  a *Restart now* button; Settings → About → *Update automatically* turns it off.
- `deepl-rust.exe --quit` closes a running copy; `tools/deploy.ps1` builds, installs into
  `%LOCALAPPDATA%\Programs\DeepL Rust` and restarts it.

## 0.6.0 (2026-12-02)

- **100% English default & 16 official DeepL UI languages:**
  - Switched the primary app language and GitHub documentation to English (`ui_lang: "en"` default; `EN-US` ⇄ `DE` default Auto pair).
  - Added full compile-time embedded UI localization (`tolmach/core/src/i18n.rs` + `core/locales/*.json`, 478 keys each) matching all 16 official DeepL desktop locales: `en`, `de`, `es`, `fr`, `it`, `ja`, `ko`, `nl`, `pl`, `pt-BR`, `pt-PT`, `ru`, `tr`, `uk`, `zh-Hans`, `zh-Hant`.
  - Added a live **App language** selector in **Settings → General** that updates window headers, tabs, language names, buttons, dialogs, and system tray menus immediately without restarting.
- **Visual & UX redesign:**
  - Redesigned the app icon as a sleek Rust Crimson-to-Ember squircle (`#E45235 → #9C1F10`) housing the white DeepL hexagon cutout.
  - Refreshed the light and dark palette (Rust Terracotta + Warm Stone), rounded 8 px / 12 px geometry, segmented pill navigation tabs in the 48 px main title bar and Quick popup header, icon-badged Settings sidebar, rounded Settings cards, About hero brand card, and History cards with one-click Copy buttons.
  - Updated `--selftest` screenshots and `--bench` measurements across the redesigned UI (`60 ms` median cold start, `1.3 ms` popup gesture response).
  - Removed `README.ru.md` and redesigned the GitHub `README.md` and SVG graphics in English.

## 0.5.0 (2026-12-01)

- **Rust-red DeepL icon:** recolored directly from DeepL's original multi-resolution icon (`16×16`
  through `256×256` RGBA) to `#C4321D` with sharp alpha edges; also shown in the About section.
- **UI & layout fixes:**
  - Fixed mini-window (`QuickView`) flexbox collapse in `arrive()` that clipped multi-line translations.
  - Fixed Write bottom toolbar so `Стиль` / `Тон` dropdowns no longer crush the status line.
  - Switched Settings body transitions to `arrive_flow()` so tall sections scroll freely.
  - Dismissing the quit dialog with `Esc` or clicking the backdrop now works as expected.
  - Added copy-tick feedback (`1.5 s`) to the Write toolbar copy button and entrance rise to image previews.
  - Synchronized mini-window target languages on main/second language changes, language swap, and settings reset.
  - Filtered already-blocked apps from the «Выбрать приложения» menu and added `"ask"` save dialog support when sending failed OCR images to DeepL.
- **Reliability & performance:**
  - Fixed potential Windows boot-time `Instant` subtraction panics in `Changes::check` and `worker::start`.
  - Fixed `Trigger::Replace` («Перевод при письме») copy injection when `inject_copy` is disabled, and ensured `paste_into` releases held modifiers without blocking the UI thread.
  - Moved screen capture modal loop off the GPUI UI thread and centered the multi-monitor hint banner on the active monitor.
  - Added paragraph joining and contrast-inverted dark-theme fallback to screen-capture OCR.
  - Fixed `LR_SHARED` icon handle leak on tray tooltip refreshes, cached `SPI_GETCLIENTAREAANIMATION` and clipboard format IDs, cached Write diff highlights, flattened LCS DP buffer, and fast-pathed empty history search.
  - Cleaned dead Slint-era helpers and cropped DWM window borders from `--selftest` snapshots.
- **GitHub & docs:** refreshed banners, comparison charts, edge-to-edge screenshots, v0.5.0 benchmarks, issue/PR templates, `CONTRIBUTING.md`, and `SECURITY.md`.

## 0.4.0 (2026-12-01)

- Smooth switching: pages, settings sections, the mini window's tabs and the History / Saved
  views settle in over 180 ms with a few pixels of rise; a new file row rises into the list.
- Motion where something new appears: a translation fades up out of the old one, the busy ring
  waits 200 ms so quick answers never flicker, toasts come in and leave softly, the quit dialog
  and the style panel ease in, «Скопировать» turns into a tick. Ctrl+C+C still shows the mini
  window at once. With Windows' «Показывать анимацию» off nothing travels; fades stay.
- Rust-orange app icon.
- README with a banner, a comparison chart and screenshots in light and dark.

## 0.3.0 (2026-12-01)

First public version under the name DeepL Rust (the project was called Tolmach before).

- Renamed to DeepL Rust: `deepl-rust.exe`, red icon. Sign-in, history, settings and the
  start-with-Windows entry move over from `%LOCALAPPDATA%\Tolmach` on the first start.
- Settings laid out as DeepL's: Основные, Сочетания клавиш, Файлы и перевод, Специальные
  возможности, Расширенные, plus Аккаунт and О программе.
- New, as in DeepL: «Спрашивать каждый раз» on close with DeepL's quit dialog; «Перевод при письме»
  (translate the selected text in place, off by default, Ctrl+Alt+T); restore all shortcuts;
  block list with «Выбрать приложения» from the running programs; proxy with credentials (the
  password is kept encrypted); log export; reset all settings; recognition languages for pictures
  and screen captures (up to three); «Сохраненное» with CSV export; the «Голос» page; «Форма
  обращения» under the translation; version copy, update check against GitHub releases, licence.
- Faster and lighter: software rendering (WARP) by default, main window made on first use and given
  back in the tray, memory returned to Windows in the tray. Windows ready in about 0.09 s instead of
  0.27 s; about 42 MB committed in the tray instead of 90 MB (`docs/PERFORMANCE.md`).
- Icons replaced by Lucide (ISC); no DeepL artwork in the repository.
