# macOS port: assessment and plan

Status: plan only. **No macOS build exists**, and none was faked. The only code added is a
compile-only spike (`spikes/macos-seams/`), described in [How this was checked](#how-this-was-checked).
Written 2026-12-02 against `main` at `87f40da` (v0.6.0). Linux has its own file,
[`LINUX_PORT.md`](LINUX_PORT.md); both use the platform seam from [section 4](#4-the-smallest-seam-that-leaves-windows-alone).

## 1. Verdict

A real Mac build is a port, not a repackage. The windows are already cross-platform (GPUI has a
macOS backend of the same version as the Windows one, and `Cargo.lock` already resolves it), but
roughly a quarter of the code (about 2,700 of 11,700 lines) talks to Win32, WinHTTP, DPAPI, Raw Input
or Windows OCR, and every one of those has a different macOS model, three of them with a permission
prompt the Windows app never needed.

| | |
|---|---|
| Effort | **40 to 67 working days** for one developer with a Mac (about 8 to 13 weeks), per [section 5](#5-effort). 37 to 62 if the self-test port is deferred. |
| Hardware | One Apple-silicon Mac for development and permission testing. CI: GitHub `macos-26` runner (free for public repositories). |
| Money | Apple Developer Program, US$99 per year. Needed for signing that survives updates; see [section 7](#7-signing-notarization-ci-and-the-binary). |
| Binary | `DeepL Rust.app` in a notarized `.dmg`, universal2 (arm64 + x86_64) by default. |
| First milestone | M0 + M1 in [section 6](#6-milestones): about 12 to 15 days to a menu-bar app that signs in and translates the clipboard, with none of the permission-gated features. |

### The three biggest risks

1. **The Ctrl+C+C gesture (on Mac: Cmd+C+C) needs two TCC permissions and a restart after
   granting.** Watching keys is Input Monitoring; the injected Cmd+C is "PostEvent", which System
   Settings shows as Accessibility. Both are new first-run UX. Apps that post events have been
   rejected from the Mac App Store, so distribution is Developer ID only. This is also the
   largest single estimate (5 to 8 days) and the one with the most unknowns on real macOS 15/26.
2. **GPUI's macOS popup behaviour is unproven for this use, and GPUI is a pre-release snapshot.**
   `WindowKind::PopUp` becomes a non-activating NSPanel (good), but the app today hides, moves and
   focuses its windows with raw Win32 calls GPUI does not expose; on macOS that is raw
   `NSWindow` messages through `raw-window-handle`. Focus return for "Replace", Spaces and
   full-screen apps, and caret placement must be tried on hardware. The README's 60 ms start,
   1.3 ms popup and 48 MB tray figures are Windows/WARP measurements and will not carry over.
3. **Signing identity, TCC and the Metal toolchain.** Permission grants and Keychain access are tied
   to the code signature: an ad-hoc build loses them on every update. Developer ID signing and
   notarization need a paid account, a team API key and secrets in CI. GPUI's Metal shaders need
   the Xcode Metal toolchain, which Xcode 26 made an optional download; whether the `macos-26`
   runner image has it was reported fixed in March 2026 but is not confirmed.

## 2. What the code is today

`core/` (`deepl-rust-core`) holds everything except the windows; `app/` (`deepl-rust`) holds the
GPUI windows. Both reference `windows-sys` unconditionally, so neither compiles off Windows yet.

**Already portable, no work beyond gating:** `keys.rs` (the Ctrl+C+C `Detector`, pure, tested),
`deepl.rs`, `net/mcp.rs`, `net/oauth.rs` (plain `std::net::TcpListener` on `127.0.0.1`, PKCE),
`account.rs`, `worker.rs`, `history.rs` and `diff.rs` (logic), `i18n.rs` + `locales/`, `lang.rs`
(except one Win32 locale-name lookup), `settings.rs` (except the shortcut encoding, below),
`update.rs` (a GitHub API call), and the pure helpers inside `ocr.rs` (`join_paragraphs`, `shrink`,
`plain_copy`, `upscale`).

**Windows-bound whole files:** `sys/window.rs` (204 lines), `sys/clip.rs` (105), `sys/hook.rs`
(678), `sys/capture.rs` (298), `sys/ocr.rs` (271), `sys/shell.rs` (233), `net/http.rs` (353),
plus `app/src/selftest.rs` (526, `PrintWindow` and `WM_NCHITTEST`). **Partly bound:** `store.rs`
(DPAPI, `GetLocalTime`, `%LOCALAPPDATA%`), `util.rs` (tick count, working set, heap compaction),
`app/src/main.rs` (`MessageBoxW`, `HWND`), `quick.rs`, `main_view.rs`, `hub.rs`, `widgets.rs`
(about 45 call sites that pass an `HWND` to `sys::window`/`sys::shell`, and one
`SPI_GETCLIENTAREAANIMATION` read).

**The vendored patch** `vendor/gpui-pre-windows` (WARP software rendering) is Windows-only and
target-gated by Cargo; macOS ignores it. Nothing like it is needed or possible on Metal.

**One format to keep:** `Hotkey { mods, vk }` in `settings.json` uses Win32 modifier flags
(Alt 1, Ctrl 2, Shift 4, Win 8) and Windows virtual-key codes (letters and digits are ASCII,
F-keys `0x70..`). Keep it as the on-disk format on every platform and convert at the edges, so a
settings file moves between machines and Windows behaviour does not change.

## 3. Module table

"Days" are the low and high of the estimate in [section 5](#5-effort).

| # | Module | Windows today | macOS equivalent | Prompt the user sees | Days |
|---|---|---|---|---|---|
| 1 | Windows, popup, focus (`sys/window.rs`, `quick.rs`, `main_view.rs`) | `HWND` from `raw-window-handle`; `ShowWindow`, `SetWindowPos`, `AttachThreadInput` + `SetForegroundWindow`; DWM rounded corners; work area and DPI per monitor | GPUI draws the windows; `WindowKind::PopUp` is an `NSPanel` with `NonactivatingPanel`, pop-up level, joins all Spaces and full-screen apps (`gpui-pre-macos` `window.rs`). Hide, move and focus at once go through `RawWindowHandle::AppKit` to the `NSWindow`: `orderOut:`, `setFrame:display:`, `makeKeyAndOrderFront:`. Work area is `NSScreen.visibleFrame` (y is flipped), scale is `backingScaleFactor`. `ActivationPolicy::Accessory` while only in the menu bar, `Regular` while the main window is open (GPUI API exists). Corners and shadow are native. | none | 3 to 5 |
| 2 | Tray (`sys/hook.rs`) | `Shell_NotifyIconW`, `TrackPopupMenu`, `TaskbarCreated` | `NSStatusItem` + `NSMenu` (`objc2-app-kit`, compiled in the spike) or the `tray-icon` crate. Must be created on the main thread inside GPUI's run loop (GPUI owns `NSApplication`). Template (monochrome) icon; tooltip is `button.toolTip`. | none | 1 to 2 |
| 3 | Ctrl+C+C gesture (`hook.rs`, `keys.rs`) | Raw Input with `RIDEV_INPUTSINK` on a hidden window; `Detector` (pure) | Listen-only `CGEventTap` on the session tap, on its own thread with a `CFRunLoop` (`core-graphics`, compiled in the spike). Cmd stands in for Ctrl: the platform layer maps Cmd to the `ctrl` field and macOS key codes (`kVK_ANSI_C = 8`) to the Windows codes `Detector` knows, so `Detector` and its 8 tests stay untouched. Re-enable the tap on `TapDisabledByTimeout`. DeepL's own Mac app uses Cmd+C+C too. | **Input Monitoring.** Check `CGPreflightListenEventAccess`, ask with `CGRequestListenEventAccess`. Takes effect after a restart. | 5 to 8 (with 4) |
| 4 | Global shortcuts (`RegisterHotKey`) | `WM_HOTKEY`, `MOD_NOREPEAT` | Carbon `RegisterEventHotKey` through the `global-hotkey` crate (compiled in the spike). No permission. macOS 15.0 and 15.1 refused Option-only and Option+Shift-only combinations (error -9868); fixed in 15.2. The defaults (Ctrl+Alt+W/O/T) contain Control and are safe; validate user-chosen ones. | none | included in 3 |
| 5 | Selected-text fetch (`hook.rs` `begin_fetch`, `poll`, `finish`) | A Win32 timer drives a state machine (wait for modifiers, optionally press Ctrl+C, listen for a clipboard change); the machine itself is about 150 of the file's 678 lines | Extract the state machine into a Win32-free module driven by a tick callback; mac glue supplies `clipboard_sequence()`, `any_modifier_down()`, `send_copy()`. | none | 2 to 3 |
| 6 | Injected copy and paste (`send_copy`, `window::paste_into`) | `SendInput` for Ctrl+C and Ctrl+V after releasing held modifiers | `CGEventPost` of Cmd+C and Cmd+V from a `HIDSystemState` source (compiled in the spike). | **Accessibility** (service `PostEvent`). `CGPreflightPostEventAccess`, `CGRequestPostEventAccess`. | in 3 and 1 |
| 7 | Clipboard (`sys/clip.rs`) | `GetClipboardSequenceNumber`; formats `ExcludeClipboardContentFromMonitorProcessing` and `Clipboard Viewer Ignore` mark private copies; `CF_UNICODETEXT` | `NSPasteboard.general.changeCount`; the nspasteboard.org types `org.nspasteboard.ConcealedType` and `TransientType` mark password-manager copies; `stringForType(NSPasteboardTypeString)`; `clearContents` + `setString:forType:` (all in the spike). | Possibly a pasteboard alert on macOS 15.4+ (see [permissions](#the-permissions-the-user-will-see)) | 1 to 2 |
| 8 | Source app, caret anchor, block list (`hook.rs`) | `GetForegroundWindow`, `GetGUIThreadInfo` caret, exe file name for `blocked_apps` | `NSWorkspace.frontmostApplication` and its bundle id (spike). `blocked_apps` keeps its JSON shape and holds bundle ids on macOS. Caret: Accessibility `AXSelectedTextRange` then `AXBoundsForRange`, optional; fallback is `NSEvent.mouseLocation` plus 12 px, as on Windows. | Accessibility, only if the caret anchor is used | 2 to 3 |
| 9 | Screen capture (`sys/capture.rs`) | GDI: copy the virtual screen, dim it, drag a rectangle, `GetDIBits` | v1: run `/usr/sbin/screencapture -i -x <file>` (system crosshair, Esc cancels) and feed the PNG to OCR; about 1.5 days. v2, if the hint banner or multi-monitor behaviour is wanted: own overlay window plus ScreenCaptureKit `SCScreenshotManager.captureImage(in:)` (macOS 15.2 and later). | **Screen & System Audio Recording** | 2 to 5 |
| 10 | OCR (`sys/ocr.rs`) | `Windows.Media.Ocr`, user-profile languages, up to 3 chosen languages | Vision `VNRecognizeTextRequest`, accurate level, `recognitionLanguages` from the same BCP-47 settings, language list from `supportedRecognitionLanguages` (`objc2-vision`, compiled in the spike). A file path goes straight to `VNImageRequestHandler`; BGRA buffers go through `CGImage`. The pure helpers stay shared. | none | 2 to 3 |
| 11 | Secret storage (`store.rs`) | DPAPI (`CryptProtectData`) seals `session.bin`, `history.bin`, `proxy.bin`; files in `%LOCALAPPDATA%\DeepLRust` | A random 32-byte key in the Keychain as a generic password (`security-framework`, compiled in the spike) and AEAD sealing of the files, so large history never sits in a Keychain item. `read_secret` / `write_secret` keep their signatures. Files in `~/Library/Application Support/DeepLRust`. | Keychain prompt on unsigned or ad-hoc builds only | 1 to 2 |
| 12 | HTTP (`net/http.rs`) | WinHTTP: system proxy and certificates, HTTP/2, kept-alive session, streaming reads, custom proxy with credentials, redirects that never carry the token | `reqwest::blocking` on `native-tls` (Security.framework trust store), `http2`, `Proxy::all` + `basic_auth` for the settings proxy, a redirect policy that refuses to follow with `Authorization` (compiled in the spike). `Response::read` returns data as it arrives, which is what the `WinHttpQueryDataAvailable` trick achieves. Adds hyper/tokio to the binary. Whether reqwest picks up the macOS system proxy on its own must be tested. Alternatives: `NSURLSession` (smallest, hardest to stream) or `ureq`. | none | 2 to 3 |
| 13 | Shell (`sys/shell.rs`) | Run key for autostart, named mutex for one instance, `ShellExecuteW`, Explorer select, `GetOpenFileName`, `GetSaveFileName`, `SHBrowseForFolder` | Autostart: `SMAppService.mainApp` (macOS 13+, spike). One instance: LaunchServices; a second launch arrives as GPUI's `on_reopen`; a bare binary needs `flock` plus a socket. Open URL, open path, reveal: GPUI `open_url`, `open_with_system`, `reveal_path`. Pickers: GPUI `prompt_for_paths` / `prompt_for_new_path` (`NSOpenPanel`, `NSSavePanel`); these are async, so the call sites in `main_view.rs` need a second path on macOS. | Login Item notice | 3 to 4 |
| 14 | Process helpers (`util.rs`, `lang.rs`, `widgets.rs`) | `GetTickCount64`, working set and private bytes, `HeapCompact` + `EmptyWorkingSet`, `GetLocaleInfoEx`, `SPI_GETCLIENTAREAANIMATION` | `mach_absolute_time`, `task_info(TASK_VM_INFO)`, `malloc_zone_pressure_relief`, `NSLocale`, `NSWorkspace.accessibilityDisplayShouldReduceMotion`. System dark mode is `cx.window_appearance()` on both platforms. | none | 0.5 to 1 |
| 15 | Mac UI conventions (`main.rs`, `main_view.rs`, `quick.rs` key bindings) | `#![windows_subsystem]`, custom caption buttons, Ctrl shortcuts | App menu, Cmd+Q / W / comma, traffic-light title bar with the Kit's `TitleBar`, Ctrl to Cmd in `quick::bind_keys`, system font instead of Segoe UI. | none | 3 to 5 |
| 16 | Strings (`locales/*.json`, `Hotkey::label`) | "Ctrl + Alt + W", "Windows DPAPI", "Windows OCR", "tray" | Cmd/Option glyph labels, "menu bar", "Keychain", "Apple Vision"; about 20 keys times 16 locales, plus a label function per platform. | none | 1 to 2 |
| 17 | Self-test and bench (`app/src/selftest.rs`) | `PrintWindow`, `WM_NCHITTEST`, posted clicks, F24 probe | Stays `#[cfg(windows)]`. A macOS version would snapshot own windows with `cacheDisplay` or ScreenCaptureKit. **Deferrable.** | none | 3 to 5 |

### The permissions the user will see

| Prompt (System Settings, Privacy & Security) | Caused by | Check and ask | Notes |
|---|---|---|---|
| **Input Monitoring** | Cmd+C+C key watching (`CGEventTap`, listen-only) | `CGPreflightListenEventAccess`, `CGRequestListenEventAccess` | Apple DTS: the tap needs this, not full Accessibility. Compatible with App Sandbox. Grant takes effect on next launch. |
| **Accessibility** | Posting Cmd+C and Cmd+V (`CGEventPost`); optional caret lookup through the AX API | `CGPreflightPostEventAccess`, `CGRequestPostEventAccess`; `AXIsProcessTrustedWithOptions` for AX | PostEvent and Accessibility are different services that share one Settings row. Mac App Store review has rejected apps that do this, so ship outside the Store. |
| **Screen & System Audio Recording** | Screen capture | `CGPreflightScreenCaptureAccess`, `CGRequestScreenCaptureAccess` | Needs Quit & Reopen after granting. From macOS 15, apps that capture directly (not through the system picker) are asked again from time to time; Apple has not published the interval, reports say about monthly. Whether `screencapture -i` run by the app avoids the re-prompt must be tested. |
| Pasteboard (macOS 15.4 and later) | Reading the clipboard from the background | `NSPasteboard.accessBehavior` | Apple documents "ask on programmatic access" as the default. A bundled, ad-hoc signed background app polling `changeCount` on macOS 15.7.7 showed no alert (public report, not Apple). Re-test with a signed build on macOS 26 before promising anything. Read the text only after the gesture, never on a timer. |
| Login Items | `SMAppService` autostart | n/a | System shows an "item added" notice. |
| Keychain | Reading the stored key | n/a | Appears only when the signature changes between versions (ad-hoc builds). |

The Windows app asks for nothing, so macOS needs a **Permissions page** in Settings (three rows with a
status and a button that opens the pane, for example
`x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent`, `..._Accessibility`,
`..._ScreenCapture`) and a first-run flow. That UI is inside the Mac UI row (15).

One behaviour to design for: DeepL's own Mac app has been reported to translate on a clipboard
write from another device (Universal Clipboard) without Cmd+C being pressed. `hook.rs` counts a
clipboard change within 80 ms of the first press as new text (`last_change + 80 >= started`); on
macOS that rule must require real key events so Handoff cannot start a translation.

## 4. The smallest seam that leaves Windows alone

Principle: **one implementation per OS selected by `cfg`, free functions with the signatures the
app already calls, no traits and no runtime dispatch.** A binary targets one OS, and the app calls
free functions today (`win::show_focused(hwnd, topmost)`, `clip::read(owner)`, `shell::open_url`). A trait
would add indirection and force edits at every call site. (Linux is the exception: X11 versus
Wayland is chosen at run time inside `sys/linux`, behind a small private trait; see `LINUX_PORT.md`.)

1. **Gate the Windows dependencies.** In `core/Cargo.toml` and `app/Cargo.toml` move `windows-sys`,
   `windows` and `winresource` under `[target.'cfg(windows)'.dependencies]`. Add the macOS crates
   under `[target.'cfg(target_os = "macos")'.dependencies]` with the versions the spike proved
   (`objc2 0.6`, `objc2-foundation 0.3`, `objc2-app-kit 0.3`, `objc2-vision 0.3`,
   `objc2-service-management 0.3`, `core-graphics 0.24`, `security-framework 3`, `global-hotkey 0.7`,
   `reqwest 0.12` with `blocking`, `native-tls`, `http2`).
2. **Select modules with `cfg_attr(path)`, leaving every Windows file where it is, byte for byte.**
   In `core/src/sys/mod.rs`:

   ```rust
   // Windows: the existing file, untouched.
   #[cfg(windows)]
   pub mod clip;
   // macOS: a new file with the same function names.
   #[cfg(target_os = "macos")]
   #[path = "mac/clip.rs"]
   pub mod clip;
   ```

   `sys/mac/{clip,hook,window,shell,ocr,capture}.rs` export the same function names as the Windows
   modules. `keys.rs` stays shared. `net/http.rs` gets the same treatment (`net/http_reqwest.rs`),
   after the one edit to existing code described next.
3. **One mechanical edit to Windows code, covered by tests that already exist:** pull `Url` (parse,
   `is_loopback`, `origin`, about 60 lines and its test) out of `net/http.rs` into `net/url.rs` and
   `pub use` it from both HTTP implementations. Nothing else in a Windows file has to change.
4. **Neutral types at the boundary.** The app already stores window handles as `isize`; add
   `sys::window::Handle = isize` and put the `isize as HWND` casts in one Windows-only adapter
   (`app/src/platform.rs`) instead of at about 45 call sites. Replace `RECT` in public signatures
   (`work_area`, `bounds`, `place_near`) with a four-field `Rect` that converts from `RECT`. The
   `place_near` geometry test keeps passing and is reused on macOS.
5. **Platform-specific `Store` internals.** `Store`'s public API (`read_secret`, `write_secret`,
   `read_json`, `log`, `dir`) is unchanged; `dpapi()` and `local_app_data()` get a macOS body
   (Keychain-held key with AEAD, Application Support folder). The existing DPAPI test stays
   `#[cfg(windows)]`; a twin test runs on macOS against a temporary keychain, not the login keychain.
6. **App crate.** `#[cfg(windows)]` on `selftest`, `MessageBoxW` and `round_corners`; a macOS
   `fail()` using `NSAlert`; `main()` already branches on `--background`.
7. **CI proves Windows is unchanged:** the existing `windows-latest` job (clippy `-D warnings`,
   tests, release build) stays as is; a new `macos-26` job runs `cargo check`, `clippy` and the
   pure-logic tests of `deepl-rust-core`.

The change is large in the number of new files and small in edited Windows lines. Milestone M0
is the proof: the Windows exe behaves the same (`--selftest`, `--bench` through
`tools/sandbox.ps1` or the existing CI) and macOS compiles with stubs.

## 5. Effort

One developer who knows Rust, new to AppKit, with a Mac. Ranges are low to high working days.

| Work | Days |
|---|---|
| M0: Cargo gating, `cfg` modules, `Url` extraction, neutral types, stubs, macOS CI check | 2 to 3 |
| Windows, popup, focus, placement, paste-back focus (row 1) | 3 to 5 |
| Tray and menu (2) | 1 to 2 |
| Global keys, shortcuts, permission flow and page (3, 4, 6) | 5 to 8 |
| Fetch state machine extraction (5) | 2 to 3 |
| Clipboard (7) | 1 to 2 |
| Source app, caret, block list (8) | 2 to 3 |
| Screen capture (9) | 2 to 5 |
| OCR (10) | 2 to 3 |
| Secrets and storage (11) | 1 to 2 |
| HTTP (12) | 2 to 3 |
| Shell integration (13) | 3 to 4 |
| Mac UI conventions (15) | 3 to 5 |
| Strings (16) | 1 to 2 |
| Process helpers (14) | 0.5 to 1 |
| App bundle, icon, `Info.plist`, universal2 build | 1 to 2 |
| Sign, notarize, dmg, release CI | 2 to 3 |
| QA: macOS 13/14/15/26, permission resets, Retina and mixed-DPI monitors, Spaces and full-screen apps, Intel under Rosetta | 4 to 6 |
| Self-test and bench port (17), deferrable | 3 to 5 |
| **Total** | **40.5 to 67** |

The estimates for rows 1, 3 and 9 are the least certain: they depend on behaviour of macOS that
could only be read about here, not observed.

## 6. Milestones

**M-1, one day, on any Mac, before anything is committed to:** a throwaway GPUI window with
`WindowKind::PopUp`, `show: false`, then `orderOut`/`makeKeyAndOrderFront` from a timer; and a bundled,
ad-hoc signed binary that creates a listen-only `CGEventTap`. Answers risks 1 and 2 with evidence:
does the panel take keyboard focus without activating the app, does it sit over a full-screen app,
does the tap deliver Cmd+C+C after the Input Monitoring grant and restart.

**M0 (2 to 3 days): Windows unchanged, macOS compiles.** Section 4 steps 1 to 7. Done when the
Windows CI job passes with the same test count and a macOS CI job passes `cargo check` and
`clippy -D warnings`.

**M1 (about 10 to 12 further days), the recommended first milestone: a menu-bar app that translates
the clipboard.** Tray (2), windows and popup (1), HTTP (12), Keychain secrets (11), shell (13),
Mac conventions (15, minimum), strings (16). Sign-in through the browser, **Translate clipboard** from
the menu opens the mini window next to the pointer, Copy works, history saves. No keys, no OCR, no
capture, so no permission prompts, and nothing yet depends on Apple signing. This proves GPUI,
reqwest, the Keychain and popup behaviour on real hardware before the expensive and riskiest
work, and it is already something that can be shown.

**M2: the gesture and shortcuts** (rows 3 to 8, permissions page). **M3: OCR and screen capture**
(rows 9, 10). **M4: bundle, sign, notarize, dmg, release CI**; the site button changes only here.
**M5: QA matrix and the self-test port.** Private beta can start after M3 with an ad-hoc build,
knowing every update resets the permissions.

## 7. Signing, notarization, CI and the binary

**Account.** Apple Developer Program, US$99 per year (Apple's pricing page). Only the Account Holder
can create the Developer ID certificate. Notarization from CI uses an App Store Connect API key
that is a team key (individual keys cannot use `notarytool`).

**Why it is not optional.** Gatekeeper blocks unsigned and ad-hoc apps until the user approves
them in Privacy & Security. Worse, an ad-hoc build gets a new code identity at every build, so
Input Monitoring, Accessibility and Screen Recording grants and Keychain "always allow" do not
survive an update. A Developer ID signature (stable team id and bundle id) keeps them.

**Format.** `DeepL Rust.app` containing `Contents/MacOS/deepl-rust`, `Info.plist` and
`Resources/deepl-rust.icns` (made from `assets/deepl-rust.png` with `iconutil`), built per
architecture (`aarch64-apple-darwin`, `x86_64-apple-darwin`) and joined with `lipo` into one
universal2 executable. Shipped as a notarized, stapled `.dmg`; a `.zip` of the stapled app as a
second download. A bare binary cannot be stapled, and a zip cannot be stapled directly, so the
`.app` and the `.dmg` are stapled. Size is not measured; expect about twice the Windows exe for
universal2 (the Windows exe is 17.1 MB). If size matters, ship arm64 only. Intel Macs still run
macOS 15 and 26, and CI Intel runners exist (`macos-15-intel`, `macos-26-intel`), but Apple has said macOS 26 is the last release for
Intel Macs (not re-checked in this session).

`Info.plist`: a bundle id (decide it once, it is the TCC and Keychain identity), a minimum system
version (set to what GPUI supports and the first build proves; DeepL's own app requires macOS 15),
no `LSUIElement` (the app switches activation policy itself), and a usage string for screen
recording if ScreenCaptureKit is used. Hardened Runtime on; no sandbox; no entitlements are
expected because the app does not JIT or load third-party libraries.

**CI (new jobs, the Windows jobs stay as they are).** Runner `macos-26` (arm64), which builds both
targets; free and unlimited for a public repository. Steps:

```
1. checkout, rust toolchain with both apple-darwin targets, rust-cache
2. xcrun -f metal || xcodebuild -downloadComponent MetalToolchain   # about 700 MB, guarded
3. cargo clippy --target aarch64-apple-darwin -- -D warnings; cargo test -p deepl-rust-core
4. cargo build --release --target aarch64-apple-darwin, then x86_64-apple-darwin
5. lipo -create -output deepl-rust ...; assemble the .app; iconutil
6. temporary keychain from MACOS_CERT_P12_BASE64; codesign --options runtime --timestamp
7. ditto -c -k the app; xcrun notarytool submit --wait (API key id, issuer, .p8); stapler staple
8. hdiutil create the dmg; codesign and notarize and staple the dmg
9. sha256 and upload next to the Windows assets on the same release
```

Secrets: `MACOS_CERT_P12_BASE64`, `MACOS_CERT_PASSWORD`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER`,
`APPLE_API_KEY_P8`. `release.yml` today builds only on `windows-latest` and `update.rs` only opens
the releases page, so no updater work is needed; Sparkle is an option later, not a requirement.
`cargo check` of the real app cannot run on the owner's Windows PC (see below), so the macOS CI job
is the first place the app is compiled for Mac at all.

**Test hardware.** Any Apple-silicon Mac on macOS 15 or 26 covers development; Intel behaviour can
be checked under Rosetta; older macOS 13/14 needs a second machine or a VM.

## 8. How this was checked

* Read in full: `README.md`, `docs/ARCHITECTURE.md`, both `Cargo.toml`, `vendor/README.md`, all
  `core/src/sys/*`, `net/http.rs`, `store.rs`, `util.rs`, `update.rs`, `settings.rs`; the Win32
  call sites in `app/src`.
* GPUI's macOS backend was read in the local crate cache: `gpui-pre-macos 0.3.15` and
  `gpui-pre-apple 0.3.15` are already in `Cargo.lock` beside `gpui-pre-windows 0.3.15`.
  `PopUp` windows are `NSPanel`s (non-activating, pop-up level, all Spaces); GPUI exposes
  `set_activation_policy`, `activate`, `minimize` but no per-window hide or reposition after
  creation. It has no tray API.
* **Compile-only spike:** `spikes/macos-seams/` (own `[workspace]`, so the Windows workspace does
  not see it; `cargo metadata` on the root still lists only `deepl-rust-core` and `deepl-rust`).
  `cargo check --target aarch64-apple-darwin` from this Windows PC passes for: NSPasteboard
  (change count, private types, read, write), Vision text recognition, NSStatusItem,
  frontmost-app bundle id, Keychain generic password, listen-only `CGEventTap`, posted Cmd+C,
  Carbon hotkey registration, `SMAppService`, and a reqwest blocking GET with `native-tls`.
  A deliberate unknown function made the check fail, so it does check. It proves the crates,
  types and method names exist with those features. It does **not** link, run, or prove any
  behaviour, and it cannot show what a prompt looks like.
* **What cannot be checked here:** the real app for macOS. `gpui-pre-apple`'s build script
  generates the Metal shader library only when the *build host* is macOS, and its renderer then
  `include_bytes!`s that file, so `cargo check` of the GUI crates from Windows fails regardless
  of our code. The first real compile is on a Mac or the macOS runner.
* No code in `core/` or `app/` was changed, so `cargo test --release` and
  `cargo clippy --release --all-targets -- -D warnings` were **not** re-run: there is nothing new
  for them to see.
* The target `aarch64-apple-darwin` was added to the local Rust toolchain for the check.

### Sources

Apple Developer Forums, threads 707680 and 789896 (Input Monitoring for `CGEventTap`, PostEvent) and
820594 (Mac App Store rejection of apps that post events); `CGRequestListenEventAccess` and
`NSPasteboard.accessBehavior` documentation; Apple Developer Forums 763878 (Sequoia hotkey
restriction, fixed in 15.2); "Notarizing macOS software before distribution" and "Customizing the
notarization workflow" (Hardened Runtime, `notarytool`, `stapler`); the Apple Developer Program page
(US$99); GitHub `actions/runner-images` issues 13014 and 13080 (Metal toolchain); GitHub Docs
"GitHub-hosted runners reference"; DeepL Help Center articles on the Mac shortcuts (Cmd+C+C) and
screen capturing (Screen Recording permission); `docs.rs` for `objc2-vision`, `tray-icon`,
`security-framework`.

## 9. Open questions for the owner

1. Is there a Mac to develop and test on, and which minimum macOS (DeepL's own app needs 15)?
2. Developer ID signing from a personal or an organization account? It names the publisher in the
   Gatekeeper dialog and is the Keychain and TCC identity.
3. Bundle id (for example `io.github.piwqust.deepl-rust`): it cannot change later without
   resetting every user's permissions.
4. Default gesture on Mac: Cmd+C+C (DeepL's own) is assumed.
5. Universal2 or arm64 only?
6. When a Mac build exists, the site changes in `site/src/components/MacKey.astro` and
   `site/src/data/site.ts` (the disabled "Not available yet" key), plus the README platform badge
   and wording ("Windows desktop client", "Raw Input", "DPAPI", "Windows OCR"), `release.yml`,
   and the asset names the update check links to. None of that was touched.
