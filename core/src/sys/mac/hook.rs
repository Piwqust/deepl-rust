//! The system side on macOS: the Cmd+C+C gesture, the global shortcuts, the menu-bar icon and the
//! fetch of the selected text, with the same public names as the Windows `hook.rs`.
//!
//! * Keys: a listen-only Quartz event tap on its own thread feeds the shared `keys::Detector`,
//!   with Cmd standing in for Ctrl (Input Monitoring permission). The tap only observes: it never
//!   delays or changes another program's keystrokes, and events DeepL Rust posts are ignored.
//! * Shortcuts: Carbon hot keys through `global-hotkey` (no permission), on the main thread.
//! * Menu bar: an `NSStatusItem` with a menu, on the main thread.
//! * Fetch, as on Windows (DeepL's FetchShortcutText): note the pasteboard's change count at the
//!   first Cmd+C, wait for the modifiers to be released, press Cmd+C on the owner's behalf if the
//!   pasteboard has not changed (Accessibility permission), then wait up to a second for new text.
//!   Unlike Windows, only a real change of the pasteboard counts: a copy arriving from another
//!   device (Universal Clipboard) without the keys being pressed never starts a translation.
//! * One running copy: a second start reaches the first through a socket in the data folder.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop};
use core_graphics::event::{
    CGEvent, CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType, EventField,
};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use global_hotkey::hotkey::{Code, HotKey, Modifiers as HotMods};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, sel, AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSStatusBar, NSStatusItem,
    NSVariableStatusItemLength, NSWorkspace,
};
use objc2_foundation::{NSData, NSSize, NSString};

pub use super::events::*;
use super::clip;
use super::keys::{Detector, Modifiers, Press};
use super::mac::{on_main, permissions::Permission};
use super::neutral::{HWND, RECT};
use crate::settings::Hotkey;
use crate::util::tick;

/// DeepL: WaitForModifierRelease 200 ms; a shortcut like Ctrl+Option+W is held longer, so it gets more.
const WAIT_MODIFIERS_GESTURE_MS: u64 = 200;
const WAIT_MODIFIERS_SHORTCUT_MS: u64 = 800;
/// DeepL: TimeoutDurationForClipboardListening.
const LISTEN_MS: u64 = 1000;
/// DeepL: the change count noted at the first Cmd+C stays usable for the window plus 2 s.
const BASELINE_FRESH_MS: u64 = super::keys::WINDOW_MS + 2000;
const POLL: Duration = Duration::from_millis(10);

/// macOS virtual key codes (Carbon's kVK_ANSI_*).
pub const KEY_C: u16 = 8;
pub const KEY_V: u16 = 9;
/// The Windows virtual key the shared detector knows for C.
const VK_C: u16 = 0x43;

/// The menu-bar icon: a monochrome template that macOS tints for light and dark menu bars.
const TRAY_ICON: &[u8] = include_bytes!("../../../../assets/tray-mac.png");

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);
type Emit = Box<dyn Fn(SysEvent) + Send>;

static EMIT: Mutex<Option<Emit>> = Mutex::new(None);
static STATE: Mutex<Option<State>> = Mutex::new(None);
static TOOLTIP: Mutex<String> = Mutex::new(String::new());
/// The mini window while it is shown, and where it is: a mouse button pressed outside is reported.
static WATCHED: AtomicIsize = AtomicIsize::new(0);
static WATCHED_RECT: Mutex<RECT> = Mutex::new(RECT { left: 0, top: 0, right: 0, bottom: 0 });
static POLLING: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The event tap's mach port, to switch it back on when macOS pauses it.
static TAP_PORT: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    WaitModifiers,
    Listening,
}

struct Pending {
    trigger: Trigger,
    started: u64,
    stage: Stage,
    deadline: u64,
    baseline: u32,
    injected: bool,
    source_pid: i32,
    anchor: (i32, i32),
}

#[derive(Default)]
struct State {
    detector: Detector,
    /// The pasteboard's change count at the first Cmd+C, and when it was noted.
    baseline: Option<(u32, u64)>,
    pending: Option<Pending>,
}

type Tray = (Retained<NSStatusItem>, Retained<TrayTarget>);
type Hotkeys = (GlobalHotKeyManager, Vec<(HotKey, HotkeyAction)>);

thread_local! {
    // Main-thread objects: the status item with its menu target, and the hot-key manager.
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    static HOTKEYS: RefCell<Option<Hotkeys>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HotkeyAction {
    Write,
    Screen,
    Replace,
}

/// Files from Finder that arrived before `start`.
static EARLY_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Files to translate from Finder ("Open With", a drop on the Dock icon).
pub fn deliver_files(files: Vec<PathBuf>) {
    if files.is_empty() {
        return;
    }
    let started = EMIT.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    if started {
        emit(SysEvent::OpenFiles(files));
    } else {
        EARLY_FILES.lock().unwrap_or_else(|e| e.into_inner()).extend(files);
    }
}

fn emit(event: SysEvent) {
    if let Some(emit) = EMIT.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        emit(event);
    }
}

fn config() -> Config {
    CONFIG.lock().ok().and_then(|c| c.clone()).unwrap_or(Config { inject_copy: true, ..Config::default() })
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(slot.get_or_insert_with(State::default))
}

/// Starts the keyboard watch, the shortcuts, the menu-bar icon and the listener for a second
/// start. Returns once they are set up. Never fails for a missing permission: the Settings page
/// shows what is missing.
pub fn start(tray: bool, emit_event: impl Fn(SysEvent) + Send + 'static) -> Result<(), String> {
    *EMIT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(emit_event));
    // Files Finder handed over while the app was still starting.
    let early = std::mem::take(&mut *EARLY_FILES.lock().unwrap_or_else(|e| e.into_inner()));
    if !early.is_empty() {
        emit(SysEvent::OpenFiles(early));
    }
    RUNNING.store(true, Ordering::SeqCst);
    if tray {
        // The tray flag is false only for the self-test and the bench, which must not watch keys.
        start_key_tap();
        listen_for_second_start();
    }
    on_main(move || {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if tray {
            add_tray(mtm);
        }
        register_hotkeys();
    });
    Ok(())
}

/// New settings for the system side; the shortcuts are registered again.
pub fn configure(new: Config) {
    if let Ok(mut slot) = CONFIG.lock() {
        *slot = Some(new);
    }
    on_main(register_hotkeys);
}

pub fn set_tooltip(text: &str) {
    if let Ok(mut tooltip) = TOOLTIP.lock() {
        *tooltip = text.to_string();
    }
    on_main(|| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        TRAY.with(|tray| {
            if let Some((item, _)) = tray.borrow().as_ref() {
                if let Some(button) = item.button(mtm) {
                    button.setToolTip(Some(&NSString::from_str(&tooltip_text())));
                }
            }
        });
    });
}

fn tooltip_text() -> String {
    let tooltip = TOOLTIP.lock().map(|t| t.clone()).unwrap_or_default();
    if tooltip.is_empty() { crate::i18n::tr("tray.ready") } else { tooltip }
}

// ------------------------------------------------------------ one running copy

fn socket_path() -> PathBuf {
    crate::store::Store::default_dir().join("instance.sock")
}

fn send_to_running(message: &str) -> bool {
    match UnixStream::connect(socket_path()) {
        Ok(mut stream) => stream.write_all(message.as_bytes()).is_ok(),
        Err(_) => false,
    }
}

/// Asks an already running DeepL Rust to show its window. Returns false if none runs.
pub fn signal_running_instance() -> bool {
    send_to_running("show")
}

/// True if another DeepL Rust runs for this user.
pub fn running() -> bool {
    UnixStream::connect(socket_path()).is_ok()
}

/// Hands an action (`clipboard`, `screen`, `write`, `settings`, `open`) to the running copy.
pub fn send_action(name: &str) -> bool {
    send_to_running(&format!("action\n{name}"))
}

/// Hands files to the running DeepL Rust to translate. Returns false if none runs.
pub fn send_files(files: &[PathBuf]) -> bool {
    let list = files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("
");
    send_to_running(&format!("files
{list}"))
}

/// Asks an already running DeepL Rust to quit, as its menu would. Returns false if none runs.
pub fn signal_quit() -> bool {
    send_to_running("quit")
}

fn listen_for_second_start() {
    let path = socket_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // Only one copy gets this far (`shell::single_instance`), so a socket left by a crash is stale.
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return };
    let _ = std::thread::Builder::new().name("instance".into()).spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let mut message = String::new();
            let _ = stream.take(256 * 1024).read_to_string(&mut message);
            match message.trim() {
                "show" => emit(SysEvent::Tray(TrayCommand::Open)),
                "quit" => emit(SysEvent::Tray(TrayCommand::Quit)),
                other => {
                    if let Some(name) = other.strip_prefix("action\n") {
                        if let Some(command) = TrayCommand::from_action(name.trim()) {
                            emit(SysEvent::Tray(command));
                        }
                    } else if let Some(list) = other.strip_prefix("files
") {
                        let files: Vec<PathBuf> = list.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect();
                        if !files.is_empty() {
                            emit(SysEvent::OpenFiles(files));
                        }
                    }
                }
            }
        }
    });
}

/// Reports mouse clicks outside `window` (0: stop).
pub fn watch_clicks(window: isize) {
    WATCHED.store(window, Ordering::SeqCst);
    if window != 0 {
        window_moved(window as HWND);
    }
}

/// `window::set_bounds` moved a window; keep the watched rectangle current.
pub fn window_moved(window: HWND) {
    if WATCHED.load(Ordering::SeqCst) == window as isize && !window.is_null() {
        *WATCHED_RECT.lock().unwrap_or_else(|e| e.into_inner()) = super::window::bounds(window);
    }
}

/// Removes the menu-bar icon and the shortcuts.
pub fn stop() {
    RUNNING.store(false, Ordering::SeqCst);
    let _ = std::fs::remove_file(socket_path());
    on_main(|| {
        TRAY.with(|tray| {
            if let Some((item, _)) = tray.borrow_mut().take() {
                NSStatusBar::systemStatusBar().removeStatusItem(&item);
            }
        });
        HOTKEYS.with(|slot| {
            if let Some((manager, keys)) = slot.borrow_mut().take() {
                for (hotkey, _) in keys {
                    let _ = manager.unregister(hotkey);
                }
            }
        });
    });
}

// ------------------------------------------------------------ keyboard watch

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapEnable(tap: *mut std::ffi::c_void, enable: bool);
    fn CGEventSourceFlagsState(state: i32) -> u64;
}

const FLAG_SHIFT: u64 = 0x0002_0000;
const FLAG_CONTROL: u64 = 0x0004_0000;
const FLAG_OPTION: u64 = 0x0008_0000;
const FLAG_COMMAND: u64 = 0x0010_0000;

fn start_key_tap() {
    if !Permission::InputMonitoring.granted() {
        // The first start asks; macOS applies the answer after the app starts again.
        Permission::InputMonitoring.request();
        return;
    }
    let _ = std::thread::Builder::new().name("keys".into()).spawn(|| {
        let own_pid = std::process::id() as i64;
        let tap = CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::TailAppendEventTap,
            CGEventTapOptions::ListenOnly,
            vec![
                CGEventType::KeyDown,
                CGEventType::KeyUp,
                CGEventType::LeftMouseDown,
                CGEventType::RightMouseDown,
                CGEventType::OtherMouseDown,
            ],
            move |_proxy, kind, event| {
                on_event(kind, event, own_pid);
                None
            },
        );
        let Ok(tap) = tap else { return };
        let Ok(source) = tap.mach_port.create_runloop_source(0) else { return };
        TAP_PORT.store(objc2_core_foundation_ptr(&tap), Ordering::SeqCst);
        CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopCommonModes });
        tap.enable();
        CFRunLoop::run_current();
        drop(tap);
    });
}

fn objc2_core_foundation_ptr(tap: &CGEventTap) -> *mut std::ffi::c_void {
    use core_foundation::base::TCFType;
    tap.mach_port.as_concrete_TypeRef() as *mut std::ffi::c_void
}

fn on_event(kind: CGEventType, event: &CGEvent, own_pid: i64) {
    match kind {
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
            let port = TAP_PORT.load(Ordering::SeqCst);
            if !port.is_null() {
                unsafe { CGEventTapEnable(port, true) };
            }
        }
        CGEventType::LeftMouseDown | CGEventType::RightMouseDown | CGEventType::OtherMouseDown => {
            if WATCHED.load(Ordering::SeqCst) == 0 {
                return;
            }
            let point = event.location();
            let (x, y) = (point.x as i32, point.y as i32);
            let rect = *WATCHED_RECT.lock().unwrap_or_else(|e| e.into_inner());
            let inside = x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom;
            if !inside {
                emit(SysEvent::ClickOutside);
            }
        }
        CGEventType::KeyDown | CGEventType::KeyUp => {
            // Keystrokes DeepL Rust posts itself are not the owner's.
            if event.get_integer_value_field(EventField::EVENT_SOURCE_UNIX_PROCESS_ID) == own_pid {
                return;
            }
            let key = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
            let down = matches!(kind, CGEventType::KeyDown);
            let flags = event.get_flags();
            let modifiers = Modifiers {
                ctrl: flags.contains(CGEventFlags::CGEventFlagCommand),
                alt: flags.contains(CGEventFlags::CGEventFlagAlternate),
                // Control is not part of the gesture on a Mac; it cancels it like Win on Windows.
                win: flags.contains(CGEventFlags::CGEventFlagControl),
                shift: flags.contains(CGEventFlags::CGEventFlagShift),
            };
            // The detector speaks Windows key codes: C is the only key it needs by name, every
            // other key only has to be "not C" (and not a modifier or a filler code).
            let vk = if key == KEY_C { VK_C } else { 0x200 | key };
            on_key(vk, down, modifiers);
        }
        _ => {}
    }
}

fn on_key(vk: u16, down: bool, modifiers: Modifiers) {
    let now = tick();
    let press = with_state(|s| s.detector.on_key(vk, down, modifiers, now));
    if !GESTURE_ON.load(Ordering::SeqCst) {
        return;
    }
    match press {
        Some(Press::First) => {
            let sequence = clip::sequence();
            with_state(|s| s.baseline = Some((sequence, now)));
            emit(SysEvent::FirstPress);
        }
        Some(Press::Gesture { first }) => begin_fetch(Trigger::Gesture, first),
        None => {}
    }
}

fn any_modifier_down() -> bool {
    // kCGEventSourceStateHIDSystemState: the keys as the hardware reports them now.
    let flags = unsafe { CGEventSourceFlagsState(1) };
    flags & (FLAG_SHIFT | FLAG_CONTROL | FLAG_OPTION | FLAG_COMMAND) != 0
}

/// Presses Cmd plus a key on the owner's behalf. The events carry only the Command flag, so a
/// modifier the owner still holds does not turn Cmd+C into Cmd+Option+C. Needs Accessibility.
pub fn post_command_key(key: u16) {
    let Ok(source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else { return };
    for down in [true, false] {
        if let Ok(event) = CGEvent::new_keyboard_event(source.clone(), key, down) {
            event.set_flags(CGEventFlags::CGEventFlagCommand);
            event.post(CGEventTapLocation::HID);
        }
    }
}

/// Cmd+C on the owner's behalf (DeepL's SendCopyKeyWithModifiersReleased).
pub fn send_copy() {
    post_command_key(KEY_C);
}

// ------------------------------------------------------------ programs

fn frontmost() -> (i32, String) {
    let workspace = NSWorkspace::sharedWorkspace();
    match workspace.frontmostApplication() {
        Some(app) => {
            let id = app.bundleIdentifier().map(|s| s.to_string().to_ascii_lowercase()).unwrap_or_default();
            (app.processIdentifier(), id)
        }
        None => (0, String::new()),
    }
}

/// The bundle id of the program with this process id, lower case: "com.apple.textedit".
pub fn window_program(window: HWND) -> String {
    let pid = window as isize as i32;
    objc2_app_kit::NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .and_then(|app| app.bundleIdentifier())
        .map(|id| id.to_string().to_ascii_lowercase())
        .unwrap_or_default()
}

/// The programs running with a Dock icon, for the block list: lower-case bundle ids, sorted,
/// without this app and the Finder.
pub fn running_programs() -> Vec<String> {
    let own = std::process::id() as i32;
    let mut names: Vec<String> = NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.processIdentifier() != own && app.activationPolicy() == objc2_app_kit::NSApplicationActivationPolicy::Regular)
        .filter_map(|app| app.bundleIdentifier().map(|id| id.to_string().to_ascii_lowercase()))
        .filter(|id| id != "com.apple.finder")
        .collect();
    names.sort();
    names.dedup();
    names
}

// ------------------------------------------------------------ fetch

fn begin_fetch(trigger: Trigger, first_press: u64) {
    let (pid, program) = frontmost();
    // In DeepL Rust's own windows the keys are just copying.
    if pid == std::process::id() as i32 {
        return;
    }
    if !program.is_empty() && config().blocked_apps.contains(&program) {
        return;
    }
    let now = tick();
    let noted = with_state(|s| s.baseline.take());
    let baseline = noted
        .filter(|(_, at)| trigger == Trigger::Gesture && now.saturating_sub(*at) <= BASELINE_FRESH_MS)
        .map(|(sequence, _)| sequence)
        // For a shortcut the pasteboard has not been touched yet; the current count is the base.
        .unwrap_or_else(clip::sequence);
    let (x, y) = super::window::cursor();
    let wait = if trigger == Trigger::Gesture { WAIT_MODIFIERS_GESTURE_MS } else { WAIT_MODIFIERS_SHORTCUT_MS };
    with_state(|s| {
        s.pending = Some(Pending {
            trigger,
            started: first_press.min(now),
            stage: Stage::WaitModifiers,
            deadline: now + wait,
            baseline,
            injected: false,
            source_pid: pid,
            anchor: (x, y + 12),
        });
    });
    if !POLLING.swap(true, Ordering::SeqCst) {
        let spawned = std::thread::Builder::new().name("fetch".into()).spawn(|| {
            while poll() {
                std::thread::sleep(POLL);
            }
            POLLING.store(false, Ordering::SeqCst);
        });
        if spawned.is_err() {
            POLLING.store(false, Ordering::SeqCst);
        }
    }
}

/// One step of the fetch; false when nothing is pending any more.
fn poll() -> bool {
    let now = tick();
    let Some((stage, deadline, baseline, started, trigger)) =
        with_state(|s| s.pending.as_ref().map(|p| (p.stage, p.deadline, p.baseline, p.started, p.trigger)))
    else {
        return false;
    };
    if clip::sequence() != baseline {
        let (text, private) = match clip::read(std::ptr::null_mut()) {
            clip::Read::Text(text) => (Some(text), false),
            clip::Read::Private => (None, true),
            _ => (None, false),
        };
        finish(text, private, now.saturating_sub(started));
        return false;
    }
    match stage {
        Stage::WaitModifiers => {
            if any_modifier_down() && now < deadline {
                return true;
            }
            // The owner's own copy may still be on its way for a gesture; shortcuts always need one.
            let inject = trigger != Trigger::Gesture || config().inject_copy;
            if inject {
                send_copy();
            }
            with_state(|s| {
                if let Some(pending) = s.pending.as_mut() {
                    pending.stage = Stage::Listening;
                    pending.deadline = now + LISTEN_MS;
                    pending.injected = inject;
                }
            });
            true
        }
        Stage::Listening => {
            if now > deadline {
                finish(None, false, now.saturating_sub(started));
                return false;
            }
            true
        }
    }
}

fn finish(text: Option<String>, private: bool, millis: u64) {
    let pending = with_state(|s| s.pending.take());
    if let Some(pending) = pending {
        emit(SysEvent::Gesture(Gesture {
            trigger: pending.trigger,
            text: text.filter(|t| !t.trim().is_empty()),
            private,
            source_window: pending.source_pid as isize,
            anchor: pending.anchor,
            millis_to_text: millis,
            injected: pending.injected,
        }));
    }
}

// ------------------------------------------------------------ shortcuts

/// Win32 modifier flags and virtual key (the settings' format on every system) to a Carbon hot key.
/// Win stands for Cmd.
pub fn to_hotkey(hotkey: &Hotkey) -> Option<HotKey> {
    let mut mods = HotMods::empty();
    if hotkey.mods & 1 != 0 {
        mods |= HotMods::ALT;
    }
    if hotkey.mods & 2 != 0 {
        mods |= HotMods::CONTROL;
    }
    if hotkey.mods & 4 != 0 {
        mods |= HotMods::SHIFT;
    }
    if hotkey.mods & 8 != 0 {
        mods |= HotMods::SUPER;
    }
    const LETTERS: [Code; 26] = [
        Code::KeyA, Code::KeyB, Code::KeyC, Code::KeyD, Code::KeyE, Code::KeyF, Code::KeyG, Code::KeyH, Code::KeyI,
        Code::KeyJ, Code::KeyK, Code::KeyL, Code::KeyM, Code::KeyN, Code::KeyO, Code::KeyP, Code::KeyQ, Code::KeyR,
        Code::KeyS, Code::KeyT, Code::KeyU, Code::KeyV, Code::KeyW, Code::KeyX, Code::KeyY, Code::KeyZ,
    ];
    const DIGITS: [Code; 10] = [
        Code::Digit0, Code::Digit1, Code::Digit2, Code::Digit3, Code::Digit4, Code::Digit5, Code::Digit6, Code::Digit7,
        Code::Digit8, Code::Digit9,
    ];
    const FKEYS: [Code; 12] = [
        Code::F1, Code::F2, Code::F3, Code::F4, Code::F5, Code::F6, Code::F7, Code::F8, Code::F9, Code::F10, Code::F11, Code::F12,
    ];
    let code = match hotkey.vk {
        0x41..=0x5A => LETTERS[(hotkey.vk - 0x41) as usize],
        0x30..=0x39 => DIGITS[(hotkey.vk - 0x30) as usize],
        0x70..=0x7B => FKEYS[(hotkey.vk - 0x70) as usize],
        _ => return None,
    };
    Some(HotKey::new(Some(mods), code))
}

fn register_hotkeys() {
    if MainThreadMarker::new().is_none() || !RUNNING.load(Ordering::SeqCst) {
        return;
    }
    HOTKEYS.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            let Ok(manager) = GlobalHotKeyManager::new() else { return };
            GlobalHotKeyEvent::set_event_handler(Some(on_hotkey));
            *slot = Some((manager, Vec::new()));
        }
        let Some((manager, registered)) = slot.as_mut() else { return };
        for (hotkey, _) in registered.drain(..) {
            let _ = manager.unregister(hotkey);
        }
        let config = config();
        for (action, hotkey) in [
            (HotkeyAction::Write, config.write_hotkey),
            (HotkeyAction::Screen, config.screen_hotkey),
            (HotkeyAction::Replace, config.replace_hotkey),
        ] {
            let Some(hotkey) = hotkey else { continue };
            let Some(carbon) = to_hotkey(&hotkey) else { continue };
            if manager.register(carbon).is_ok() {
                registered.push((carbon, action));
            } else {
                emit(SysEvent::HotkeyTaken(hotkey.label()));
            }
        }
    });
    *HOTKEY_IDS.lock().unwrap_or_else(|e| e.into_inner()) =
        HOTKEYS.with(|slot| slot.borrow().as_ref().map(|(_, keys)| keys.iter().map(|(k, a)| (k.id(), *a)).collect()).unwrap_or_default());
}

/// The registered shortcuts by id, for the event handler (which runs without the main-thread state).
static HOTKEY_IDS: Mutex<Vec<(u32, HotkeyAction)>> = Mutex::new(Vec::new());

fn on_hotkey(event: GlobalHotKeyEvent) {
    if event.state != HotKeyState::Pressed {
        return;
    }
    let action = HOTKEY_IDS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(id, _)| *id == event.id).map(|(_, a)| *a);
    match action {
        Some(HotkeyAction::Write) => begin_fetch(Trigger::Write, tick()),
        Some(HotkeyAction::Replace) => begin_fetch(Trigger::Replace, tick()),
        Some(HotkeyAction::Screen) => emit(SysEvent::ScreenShortcut),
        None => {}
    }
}

// ------------------------------------------------------------ menu bar

const MENU_OPEN: isize = 1;
const MENU_CLIPBOARD: isize = 2;
const MENU_GESTURE: isize = 3;
const MENU_SETTINGS: isize = 4;
const MENU_QUIT: isize = 5;
const MENU_SCREEN: isize = 6;

define_class!(
    // SAFETY: NSObject has no subclassing requirements and the class has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "DeepLRustMenuTarget"]
    struct TrayTarget;

    unsafe impl NSObjectProtocol for TrayTarget {}

    unsafe impl NSMenuDelegate for TrayTarget {
        /// The menu is built each time it opens, so its words and the gesture tick are current.
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            fill_menu(menu, self);
        }
    }

    impl TrayTarget {
        #[unsafe(method(choose:))]
        fn choose(&self, sender: &NSMenuItem) {
            let command = match sender.tag() {
                MENU_OPEN => TrayCommand::Open,
                MENU_CLIPBOARD => TrayCommand::TranslateClipboard,
                MENU_SCREEN => TrayCommand::ScreenCapture,
                MENU_GESTURE => TrayCommand::ToggleGesture,
                MENU_SETTINGS => TrayCommand::Settings,
                MENU_QUIT => TrayCommand::Quit,
                _ => return,
            };
            emit(SysEvent::Tray(command));
        }
    }
);

impl TrayTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn fill_menu(menu: &NSMenu, target: &TrayTarget) {
    let mtm = target.mtm();
    menu.removeAllItems();
    let add = |tag: isize, title: &str, on: Option<bool>| {
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(sel!(choose:)),
                &NSString::from_str(""),
            )
        };
        unsafe { item.setTarget(Some(target)) };
        item.setTag(tag);
        if let Some(on) = on {
            item.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
        }
        menu.addItem(&item);
    };
    add(MENU_OPEN, &crate::i18n::tr("tray.open"), None);
    add(MENU_CLIPBOARD, &crate::i18n::tr("tray.clipboard"), None);
    add(MENU_SCREEN, &crate::i18n::tr("tray.screen"), None);
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    add(MENU_GESTURE, "⌘C+C", Some(GESTURE_ON.load(Ordering::SeqCst)));
    add(MENU_SETTINGS, &crate::i18n::tr("menu.settings"), None);
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    add(MENU_QUIT, &crate::i18n::tr("btn.quit"), None);
}

fn add_tray(mtm: MainThreadMarker) {
    if TRAY.with(|tray| tray.borrow().is_some()) {
        return;
    }
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
    let target = TrayTarget::new(mtm);
    let menu = NSMenu::new(mtm);
    menu.setDelegate(Some(ProtocolObject::from_ref(&*target)));
    fill_menu(&menu, &target);
    item.setMenu(Some(&menu));
    if let Some(button) = item.button(mtm) {
        let data = NSData::with_bytes(TRAY_ICON);
        match NSImage::initWithData(NSImage::alloc(), &data) {
            Some(image) => {
                image.setSize(NSSize::new(18.0, 18.0));
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
            None => button.setTitle(&NSString::from_str("DeepL")),
        }
        button.setToolTip(Some(&NSString::from_str(&tooltip_text())));
    }
    TRAY.with(|tray| *tray.borrow_mut() = Some((item, target)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_map_to_carbon_keys() {
        let ctrl_option_w = to_hotkey(&Hotkey::new(2 | 1, 0x57)).unwrap();
        assert_eq!(ctrl_option_w, HotKey::new(Some(HotMods::CONTROL | HotMods::ALT), Code::KeyW));
        assert_eq!(to_hotkey(&Hotkey::new(8, 0x31)).unwrap(), HotKey::new(Some(HotMods::SUPER), Code::Digit1));
        assert_eq!(to_hotkey(&Hotkey::new(2, 0x7B)).unwrap(), HotKey::new(Some(HotMods::CONTROL), Code::F12));
        assert!(to_hotkey(&Hotkey::new(2, 0x2D)).is_none());
    }
}
