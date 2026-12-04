//! The system thread on Linux: the tray icon (StatusNotifierItem over D-Bus), the Ctrl+C+C gesture,
//! the global shortcuts and the selected-text fetch, with the same events as on Windows.
//!
//! * X11 session: XInput2 raw key events of the root window feed the shared `keys::Detector`, as
//!   Raw Input does on Windows (observing only, never in the way of other programs' keys; keys
//!   that XTest fakes are ignored). Shortcuts are key grabs on the root window.
//! * Wayland desktop: no program may watch the keyboard, so there is no gesture. Shortcuts go
//!   through the GlobalShortcuts portal, which adds one more, "translate the selection", since the
//!   gesture is missing; the desktop may bind other keys and lets the owner change them.
//!
//! The fetch follows DeepL's steps as on Windows: note the clipboard's change counter, wait for
//! the modifiers to be released, press Ctrl+C on the owner's behalf if nothing was copied (X11
//! programs only), and listen up to a second. Where nothing arrives, the PRIMARY selection (the
//! text that is highlighted) stands in, which Linux has and Windows has not.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;

pub use super::events::*;

use super::clip;
use super::neutral::HWND;
use super::keys::{Detector, Modifiers, Press};
use super::linux::{instance, keymap, session, x11};
use crate::settings::Hotkey;
use crate::util::tick;

/// DeepL: WaitForModifierRelease 200 ms; a shortcut like Ctrl+Alt+W is held longer, so it gets more.
const WAIT_MODIFIERS_GESTURE_MS: u64 = 200;
const WAIT_MODIFIERS_SHORTCUT_MS: u64 = 800;
/// DeepL: TimeoutDurationForClipboardListening.
const LISTEN_MS: u64 = 1000;
/// DeepL: the counter noted at the first Ctrl+C stays usable for the window plus 2 s.
const BASELINE_FRESH_MS: u64 = super::keys::WINDOW_MS + 2000;
const POLL_MS: u64 = 10;

/// The mini window while it is shown: a mouse button pressed outside it is reported.
static WATCHED: AtomicIsize = AtomicIsize::new(0);
static STOPPING: AtomicBool = AtomicBool::new(false);
static FETCHING: AtomicBool = AtomicBool::new(false);
/// The X11 window that wakes the system thread (configure, stop).
static WAKE_WINDOW: AtomicU32 = AtomicU32::new(0);

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

type Emit = Box<dyn Fn(SysEvent) + Send>;
static EMIT: Mutex<Option<Emit>> = Mutex::new(None);

fn emit(event: SysEvent) {
    if let Some(emit) = EMIT.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        emit(event);
    }
}

fn config() -> Config {
    CONFIG.lock().ok().and_then(|c| c.clone()).unwrap_or(Config { inject_copy: true, ..Config::default() })
}

/// The counter noted at the first Ctrl+C, and when.
static BASELINE: Mutex<Option<(u32, u64)>> = Mutex::new(None);

/// Starts the threads and returns once they run, or with the reason they could not start.
pub fn start(tray: bool, emit_event: impl Fn(SysEvent) + Send + 'static) -> Result<(), String> {
    *EMIT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(emit_event));
    STOPPING.store(false, Ordering::SeqCst);
    instance::listen(|request| match request.split_once('\n').map_or(request, |(command, _)| command) {
        "files" => {
            let files: Vec<std::path::PathBuf> = request.lines().skip(1).filter(|l| !l.is_empty()).map(std::path::PathBuf::from).collect();
            if !files.is_empty() {
                emit(SysEvent::OpenFiles(files));
            }
        }
        "action" => {
            if let Some(command) = request.lines().nth(1).and_then(|name| TrayCommand::from_action(name.trim())) {
                emit(SysEvent::Tray(command));
            }
        }
        "show" => emit(SysEvent::Tray(TrayCommand::Open)),
        "quit" => emit(SysEvent::Tray(TrayCommand::Quit)),
        // From `deepl-rust --shortcut translate` and the like, which a desktop's own shortcut can run.
        "translate" => on_shortcut(Which::Translate),
        "write" => on_shortcut(Which::Write),
        "replace" => on_shortcut(Which::Replace),
        "screen" => on_shortcut(Which::Screen),
        _ => {}
    });
    if tray {
        tray::show();
    }
    if session::has_x11() {
        let (ready, wait) = std::sync::mpsc::channel::<Result<(), String>>();
        std::thread::Builder::new()
            .name("system".into())
            .spawn(move || x_thread(ready))
            .map_err(|e| e.to_string())?;
        // An X11 problem must not stop the app: it still has its windows, the tray and the portal.
        let _ = wait.recv();
    }
    if session::is_wayland() && tray {
        std::thread::Builder::new().name("shortcuts".into()).spawn(portal_shortcuts).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// New settings for the threads; the shortcuts are grabbed again.
pub fn configure(config: Config) {
    if let Ok(mut slot) = CONFIG.lock() {
        *slot = Some(config);
    }
    tray::refresh();
    wake();
}

pub fn set_tooltip(text: &str) {
    tray::set_tooltip(text);
}

/// Asks an already running DeepL Rust to show its window. Returns false if none runs.
pub fn signal_running_instance() -> bool {
    instance::send("show")
}

/// Hands an action (`clipboard`, `screen`, `write`, `settings`, `open`) to the running copy.
pub fn send_action(name: &str) -> bool {
    instance::send(&format!("action\n{name}"))
}

/// Whether a DeepL Rust already runs (its single-instance socket answers).
pub fn running() -> bool {
    instance::running()
}

/// Hands files to the running DeepL Rust to translate. Returns false if none runs.
pub fn send_files(files: &[std::path::PathBuf]) -> bool {
    let list = files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("\n");
    instance::send(&format!("files\n{list}"))
}

/// Asks the running DeepL Rust to act as if a shortcut was pressed: "translate", "write",
/// "replace" or "screen". Returns false if none runs.
pub fn signal_command(command: &str) -> bool {
    instance::send(command)
}

/// Asks an already running DeepL Rust to quit, as its tray menu would. Returns false if none runs.
pub fn signal_quit() -> bool {
    instance::send("quit")
}

/// Reports mouse clicks outside `window` (0: stop).
pub fn watch_clicks(window: isize) {
    WATCHED.store(window, Ordering::SeqCst);
}

/// Removes the tray icon and ends the threads.
pub fn stop() {
    STOPPING.store(true, Ordering::SeqCst);
    tray::hide();
    wake();
}

/// Wakes the system thread with a message to its own window.
fn wake() {
    let window = WAKE_WINDOW.load(Ordering::SeqCst);
    let Some(x) = x11::get().filter(|_| window != 0) else { return };
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask};
    let event = ClientMessageEvent::new(32, window, x.atom("DEEPL_RUST_WAKE"), [0u32; 5]);
    let _ = x.conn.send_event(false, window, EventMask::NO_EVENT, event);
    let _ = x.conn.flush();
}

/// The file name of the program that owns a window, lower case: "firefox". X11 windows only.
pub fn window_program(window: HWND) -> String {
    let Some(x) = x11::get() else { return String::new() };
    u32::try_from(window as usize).ok().and_then(|w| x.window_pid(w)).map(x11::program_of).unwrap_or_default()
}

/// The programs that have a window now, for «Выбрать приложения» in the block list: lower-case
/// file names, sorted, without this app. X11 windows only (Wayland does not list other programs).
pub fn running_programs() -> Vec<String> {
    let Some(x) = x11::get() else { return Vec::new() };
    let own = std::process::id();
    let mut names: Vec<String> = x
        .u32s(x.root, "_NET_CLIENT_LIST")
        .into_iter()
        .filter_map(|w| x.window_pid(w))
        .filter(|pid| *pid != own)
        .map(x11::program_of)
        .filter(|n| !n.is_empty())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Ctrl+C with every modifier the owner may still hold released first (X11 programs only).
pub fn send_copy() {
    if let Some(x) = x11::get() {
        super::window::send_shortcut(x, 0x43);
    }
}

fn any_modifier_down() -> bool {
    let Some(x) = x11::get() else { return false };
    x.keys_down().into_iter().any(|k| keymap::modifier_flag(keymap::vk_of(k as u32)) != 0)
}

/// Starts the fetch of the selected text on a thread of its own; one at a time.
fn begin_fetch(trigger: Trigger, first_press: u64) {
    if FETCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let started = std::thread::Builder::new().name("fetch".into()).spawn(move || {
        fetch(trigger, first_press);
        FETCHING.store(false, Ordering::SeqCst);
    });
    if started.is_err() {
        FETCHING.store(false, Ordering::SeqCst);
    }
}

fn fetch(trigger: Trigger, first_press: u64) {
    let x = x11::get();
    let source = x.map(|x| x.active_window()).unwrap_or(0);
    // In DeepL Rust's own windows the keys are just copying.
    if source != 0 && x.and_then(|x| x.window_pid(source)) == Some(std::process::id()) {
        return;
    }
    let program = window_program(source as usize as HWND);
    if !program.is_empty() && config().blocked_apps.contains(&program) {
        return;
    }
    let now = tick();
    let noted = BASELINE.lock().unwrap_or_else(|e| e.into_inner()).take();
    let baseline = noted
        .filter(|(_, at)| trigger == Trigger::Gesture && now.saturating_sub(*at) <= BASELINE_FRESH_MS)
        .map(|(sequence, _)| sequence)
        .unwrap_or_else(clip::sequence);
    let (cx, cy) = super::window::cursor();
    let anchor = (cx, cy + 12);
    let started = first_press.min(now);

    // Wait for the owner to let go of the keys; a copy pressed meanwhile is the text.
    let wait = if trigger == Trigger::Gesture { WAIT_MODIFIERS_GESTURE_MS } else { WAIT_MODIFIERS_SHORTCUT_MS };
    let deadline = now + wait;
    while any_modifier_down() && tick() < deadline && clip::sequence() == baseline {
        std::thread::sleep(std::time::Duration::from_millis(POLL_MS));
    }
    // The portal's translate shortcut on Wayland: the highlighted text is what the owner means.
    let wayland_translate = trigger == Trigger::Gesture && session::is_wayland();
    if wayland_translate {
        if let Some(text) = clip::read_primary() {
            return finish(trigger, Some(text), false, false, source, anchor, started);
        }
    }
    // X11 programs can be sent Ctrl+C; under Wayland only those that run through XWayland.
    let can_inject = x.is_some() && source != 0;
    let inject = can_inject && clip::sequence() == baseline && (trigger != Trigger::Gesture || config().inject_copy) && !wayland_translate;
    if inject {
        send_copy();
    }
    // The Wayland shortcut reads what is on the clipboard now; everything else waits for a copy.
    let listen = if wayland_translate { 0 } else if inject || trigger == Trigger::Gesture { LISTEN_MS } else { 0 };
    let listen_until = tick() + listen;
    loop {
        if clip::sequence() != baseline || wayland_translate {
            match clip::read(std::ptr::null_mut()) {
                clip::Read::Busy if tick() <= listen_until => {}
                clip::Read::Text(text) => return finish(trigger, Some(text), false, inject, source, anchor, started),
                clip::Read::Private => return finish(trigger, None, true, inject, source, anchor, started),
                _ => break,
            }
        }
        if tick() > listen_until {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(POLL_MS));
    }
    // Nothing was copied: what is highlighted stands in (PRIMARY).
    let text = if trigger == Trigger::Gesture && !wayland_translate { None } else { clip::read_primary() };
    finish(trigger, text, false, inject, source, anchor, started);
}

fn finish(trigger: Trigger, text: Option<String>, private: bool, injected: bool, source: u32, anchor: (i32, i32), started: u64) {
    emit(SysEvent::Gesture(Gesture {
        trigger,
        text: text.filter(|t| !t.trim().is_empty()),
        private,
        source_window: source as isize,
        anchor,
        millis_to_text: tick().saturating_sub(started),
        injected,
    }));
}

/// The key events of the X11 session: raw keys for the gesture, grabbed keys for the shortcuts,
/// raw buttons for clicks outside the mini window.
fn x_thread(ready: std::sync::mpsc::Sender<Result<(), String>>) {
    use x11rb::connection::Connection;
    use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
    use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, WindowClass};
    use x11rb::protocol::Event;

    let Some(x) = x11::open() else {
        let _ = ready.send(Err("X11".into()));
        return;
    };
    let conn = &x.conn;
    let Ok(window) = conn.generate_id() else { return };
    if conn.create_window(0, window, x.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new()).is_err() {
        let _ = ready.send(Err("X11 window".into()));
        return;
    }
    WAKE_WINDOW.store(window, Ordering::SeqCst);

    let xi2 = conn.xinput_xi_query_version(2, 0).ok().and_then(|c| c.reply().ok()).is_some_and(|v| v.major_version >= 2);
    // Keys that XTest fakes (DeepL Rust's own Ctrl+C and Ctrl+V among them) do not count.
    let mut fake_devices: Vec<u16> = Vec::new();
    if xi2 {
        // The Xvfb tests type through XTest, so they must see those keys.
        if let Some(devices) = (!cfg!(test)).then(|| conn.xinput_xi_query_device(xinput::Device::ALL).ok()).flatten().and_then(|c| c.reply().ok()) {
            fake_devices = devices
                .infos
                .iter()
                .filter(|d| String::from_utf8_lossy(&d.name).contains("XTEST"))
                .map(|d| d.deviceid)
                .collect();
        }
        let mask = XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_KEY_RELEASE | XIEventMask::RAW_BUTTON_PRESS;
        let _ = conn.xinput_xi_select_events(x.root, &[xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![mask] }]);
    }
    let grabs_here = session::kind() == session::Kind::X11;
    let mut grabbed = if grabs_here { grab_hotkeys(&x) } else { Vec::new() };
    let _ = conn.flush();
    let _ = ready.send(Ok(()));

    let mut detector = Detector::default();
    let mut held: u32 = 0;
    let wake = x.atom("DEEPL_RUST_WAKE");
    while let Ok(event) = conn.wait_for_event() {
        if STOPPING.load(Ordering::SeqCst) {
            break;
        }
        match event {
            Event::XinputRawKeyPress(e) if !fake_devices.contains(&e.sourceid) => on_raw_key(&mut detector, &mut held, e.detail, true),
            Event::XinputRawKeyRelease(e) if !fake_devices.contains(&e.sourceid) => on_raw_key(&mut detector, &mut held, e.detail, false),
            Event::XinputRawButtonPress(_) => on_click(),
            Event::KeyPress(e) => {
                let state = u16::from(e.state) & !(keymap::X_LOCK | keymap::X_MOD2);
                if let Some((_, _, which)) = grabbed.iter().find(|(code, mask, _)| *code == e.detail && *mask == state) {
                    on_shortcut(*which);
                }
            }
            Event::ClientMessage(e) if e.type_ == wake && grabs_here => {
                ungrab_hotkeys(&x, &grabbed);
                grabbed = grab_hotkeys(&x);
                let _ = conn.flush();
            }
            _ => {}
        }
    }
    ungrab_hotkeys(&x, &grabbed);
    let _ = conn.flush();
}

fn on_raw_key(detector: &mut Detector, held: &mut u32, keycode: u32, down: bool) {
    let vk = keymap::vk_of(keycode);
    if vk == 0x87 {
        F24_SEEN.fetch_add(1, Ordering::SeqCst);
        return;
    }
    let flag = keymap::modifier_flag(vk);
    if flag != 0 {
        if down {
            *held |= flag;
        } else {
            *held &= !flag;
        }
    }
    let modifiers = Modifiers {
        ctrl: *held & keymap::MOD_CONTROL != 0,
        alt: *held & keymap::MOD_ALT != 0,
        win: *held & keymap::MOD_WIN != 0,
        shift: *held & keymap::MOD_SHIFT != 0,
    };
    let now = tick();
    let press = detector.on_key(vk, down, modifiers, now);
    if !GESTURE_ON.load(Ordering::SeqCst) {
        return;
    }
    match press {
        Some(Press::First) => {
            *BASELINE.lock().unwrap_or_else(|e| e.into_inner()) = Some((clip::sequence(), now));
            emit(SysEvent::FirstPress);
        }
        Some(Press::Gesture { first }) => begin_fetch(Trigger::Gesture, first),
        None => {}
    }
}

fn on_click() {
    let watched = WATCHED.load(Ordering::SeqCst);
    let watched = watched as usize as HWND;
    if watched.is_null() || !super::window::is_visible(watched) {
        return;
    }
    let (px, py) = super::window::cursor();
    let rect = super::window::bounds(watched);
    let inside = px >= rect.left && px < rect.right && py >= rect.top && py < rect.bottom;
    if !inside {
        emit(SysEvent::ClickOutside);
    }
}

#[derive(Clone, Copy)]
enum Which {
    Write,
    Screen,
    Replace,
    Translate,
}

fn on_shortcut(which: Which) {
    match which {
        Which::Write => begin_fetch(Trigger::Write, tick()),
        Which::Replace => begin_fetch(Trigger::Replace, tick()),
        Which::Translate => begin_fetch(Trigger::Gesture, tick()),
        Which::Screen => emit(SysEvent::ScreenShortcut),
    }
}

/// Grabs the configured shortcuts on the root window, with Caps Lock and Num Lock either way.
/// Returns (keycode, modifier mask, which) for each grab that held.
fn grab_hotkeys(x: &x11::X) -> Vec<(u8, u16, Which)> {
    use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask};
    let config = config();
    let mut grabbed = Vec::new();
    for (which, hotkey) in [(Which::Write, config.write_hotkey), (Which::Screen, config.screen_hotkey), (Which::Replace, config.replace_hotkey)] {
        let Some(hotkey) = hotkey else { continue };
        let Some(code) = keymap::keycode_of(hotkey.vk) else {
            emit(SysEvent::HotkeyTaken(hotkey.label()));
            continue;
        };
        let mask = keymap::x_mask(hotkey.mods);
        let mut ok = true;
        for variant in keymap::lock_variants(mask) {
            let result = x.conn.grab_key(true, x.root, ModMask::from(variant), code, GrabMode::ASYNC, GrabMode::ASYNC);
            ok &= result.map(|c| c.check().is_ok()).unwrap_or(false);
        }
        if ok {
            grabbed.push((code, mask, which));
        } else {
            for variant in keymap::lock_variants(mask) {
                let _ = x.conn.ungrab_key(code, x.root, ModMask::from(variant));
            }
            emit(SysEvent::HotkeyTaken(hotkey.label()));
        }
    }
    grabbed
}

fn ungrab_hotkeys(x: &x11::X, grabbed: &[(u8, u16, Which)]) {
    use x11rb::protocol::xproto::{ConnectionExt as _, ModMask};
    for (code, mask, _) in grabbed {
        for variant in keymap::lock_variants(*mask) {
            let _ = x.conn.ungrab_key(*code, x.root, ModMask::from(variant));
        }
    }
}

/// Wayland: the shortcuts through the GlobalShortcuts portal, for the life of the app. The
/// desktop keeps the owner's bindings per app id; a shortcut switched off in the settings is
/// still bound but ignored.
fn portal_shortcuts() {
    use crate::settings::{DEFAULT_REPLACE_HOTKEY, DEFAULT_SCREEN_HOTKEY, DEFAULT_WRITE_HOTKEY};
    let config = config();
    let trigger = |hotkey: Option<Hotkey>, fallback: Hotkey| {
        let hotkey = hotkey.unwrap_or(fallback);
        keymap::portal_trigger(hotkey.mods, hotkey.vk).unwrap_or_default()
    };
    let bindings = vec![
        ("translate", crate::i18n::tr("sc.translate_selection"), "CTRL+ALT+c".to_string()),
        ("write", crate::i18n::tr("sc.write"), trigger(config.write_hotkey, DEFAULT_WRITE_HOTKEY)),
        ("screen", crate::i18n::tr("tray.screen"), trigger(config.screen_hotkey, DEFAULT_SCREEN_HOTKEY)),
        ("replace", crate::i18n::tr("sc.replace"), trigger(config.replace_hotkey, DEFAULT_REPLACE_HOTKEY)),
    ];
    let result = super::linux::portal::run_shortcuts(bindings, |_, _| {}, |id| {
        if STOPPING.load(Ordering::SeqCst) {
            return;
        }
        let config = self::config();
        match id {
            "translate" if GESTURE_ON.load(Ordering::SeqCst) => on_shortcut(Which::Translate),
            "write" if config.write_hotkey.is_some() => on_shortcut(Which::Write),
            "screen" if config.screen_hotkey.is_some() => on_shortcut(Which::Screen),
            "replace" if config.replace_hotkey.is_some() => on_shortcut(Which::Replace),
            _ => {}
        }
    });
    // No portal (sway and other wlroots desktops, older GNOME), or the desktop refused: the
    // owner binds a shortcut of the desktop to `deepl-rust --shortcut translate` and the like.
    let _ = result;
}

/// The tray icon: a StatusNotifierItem, shown by KDE, Xfce, Cinnamon, MATE, LXQt, most tiling
/// panels, and GNOME with the AppIndicator extension.
mod tray {
    use std::sync::Mutex;

    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::{CheckmarkItem, StandardItem};
    use ksni::{Icon, MenuItem, ToolTip};

    use super::{emit, SysEvent, TrayCommand, GESTURE_ON};

    struct AppTray {
        tooltip: String,
    }

    static HANDLE: Mutex<Option<Handle<AppTray>>> = Mutex::new(None);

    fn icon() -> Vec<Icon> {
        static PNG: &[u8] = include_bytes!("../../../../assets/deepl-rust.png");
        let mut decoder = png::Decoder::new(std::io::Cursor::new(PNG));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let Ok(mut reader) = decoder.read_info() else { return Vec::new() };
        let Some(size) = reader.output_buffer_size() else { return Vec::new() };
        let mut buffer = vec![0; size];
        let Ok(info) = reader.next_frame(&mut buffer) else { return Vec::new() };
        if info.color_type != png::ColorType::Rgba {
            return Vec::new();
        }
        // 64 px is plenty for a panel and keeps the D-Bus message small.
        let step = (info.width / 64).max(1);
        let (w, h) = (info.width / step, info.height / step);
        let mut data = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 4];
                for dy in 0..step {
                    for dx in 0..step {
                        let i = (((y * step + dy) * info.width + x * step + dx) * 4) as usize;
                        for (c, s) in sum.iter_mut().enumerate() {
                            *s += buffer[i + c] as u32;
                        }
                    }
                }
                let n = step * step;
                // ARGB32 in network byte order.
                data.extend_from_slice(&[(sum[3] / n) as u8, (sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]);
            }
        }
        vec![Icon { width: w as i32, height: h as i32, data }]
    }

    impl ksni::Tray for AppTray {
        fn id(&self) -> String {
            crate::sys::shell::APP_ID.into()
        }

        fn title(&self) -> String {
            "DeepL Rust".into()
        }

        fn icon_name(&self) -> String {
            crate::sys::shell::APP_ID.into()
        }

        fn icon_pixmap(&self) -> Vec<Icon> {
            icon()
        }

        fn tool_tip(&self) -> ToolTip {
            let text = if self.tooltip.is_empty() { crate::i18n::tr("tray.ready") } else { self.tooltip.clone() };
            ToolTip { title: "DeepL Rust".into(), description: text, ..Default::default() }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            emit(SysEvent::Tray(TrayCommand::Open));
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let item = |label: String, command: TrayCommand| -> MenuItem<Self> {
                StandardItem { label, activate: Box::new(move |_: &mut Self| emit(SysEvent::Tray(command))), ..Default::default() }.into()
            };
            let mut items = vec![
                item(crate::i18n::tr("tray.open"), TrayCommand::Open),
                item(crate::i18n::tr("tray.clipboard"), TrayCommand::TranslateClipboard),
                item(crate::i18n::tr("tray.screen"), TrayCommand::ScreenCapture),
                MenuItem::Separator,
            ];
            // The gesture exists on X11 only.
            if !crate::sys::linux::session::is_wayland() {
                items.push(
                    CheckmarkItem {
                        label: "Ctrl+C+C".into(),
                        checked: GESTURE_ON.load(std::sync::atomic::Ordering::SeqCst),
                        activate: Box::new(|_: &mut Self| emit(SysEvent::Tray(TrayCommand::ToggleGesture))),
                        ..Default::default()
                    }
                    .into(),
                );
            }
            items.push(item(crate::i18n::tr("menu.settings"), TrayCommand::Settings));
            items.push(MenuItem::Separator);
            items.push(item(crate::i18n::tr("btn.quit"), TrayCommand::Quit));
            items
        }

        fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
            // Keep the item: the panel (or GNOME's extension) may come back.
            true
        }
    }

    pub fn show() {
        let mut slot = HANDLE.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return;
        }
        // Without a watcher (stock GNOME) the item waits until one appears.
        *slot = AppTray { tooltip: String::new() }.assume_sni_available(true).spawn().ok();
    }

    pub fn hide() {
        if let Some(handle) = HANDLE.lock().unwrap_or_else(|e| e.into_inner()).take() {
            handle.shutdown().wait();
        }
    }

    pub fn refresh() {
        if let Some(handle) = HANDLE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            handle.update(|_| {});
        }
    }

    pub fn set_tooltip(text: &str) {
        if let Some(handle) = HANDLE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let text = text.to_string();
            handle.update(move |tray| tray.tooltip = text);
        }
    }
}
