//! The system thread: a hidden window that watches the keyboard through Raw Input, owns the global
//! shortcuts and the tray icon, and fetches the selected text the way DeepL does
//! (ViewModels.Clipboard: DefaultShortcutTracker, PreShortcutClipboardSequence, FetchShortcutText):
//!
//! 1. At the first Ctrl+C the clipboard's sequence number is noted.
//! 2. After the gesture or a shortcut, wait until the modifiers are released (up to 200 ms).
//! 3. If the clipboard has not changed since step 1, press Ctrl+C on the owner's behalf.
//! 4. Listen to the clipboard for up to one second; a newer sequence number means new text.
//!
//! Raw Input only observes: it never stands in the way of other programs' keystrokes. Keystrokes
//! that programs send (DeepL Rust's own included) carry no device and are ignored.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::DataExchange::AddClipboardFormatListener;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::clip;
use super::keys::{Detector, Modifiers, Press};
use crate::settings::Hotkey;
use crate::util::{copy_into, tick, wide};

const CLASS: &str = "DeepLRustSystemWindow";
const WM_TRAY: u32 = WM_APP + 1;
const WM_REFRESH_TRAY: u32 = WM_APP + 2;
const WM_STOP: u32 = WM_APP + 3;
const WM_SHOW_REQUEST: u32 = WM_APP + 4;
const WM_RECONFIGURE: u32 = WM_APP + 5;
const WM_QUIT_REQUEST: u32 = WM_APP + 6;
const WM_WATCH_MOUSE: u32 = WM_APP + 7;
// Tray events with NOTIFYICON_VERSION_4: a click or Enter on the icon.
const NIN_SELECT: u32 = WM_USER;
const NIN_KEYSELECT: u32 = WM_USER + 1;

const TIMER_FETCH: usize = 1;
const POLL_MS: u32 = 10;
/// DeepL: WaitForModifierRelease 200 ms; a shortcut like Ctrl+Alt+W is held longer, so it gets more.
const WAIT_MODIFIERS_GESTURE_MS: u64 = 200;
const WAIT_MODIFIERS_SHORTCUT_MS: u64 = 800;
/// DeepL: TimeoutDurationForClipboardListening.
const LISTEN_MS: u64 = 1000;
/// DeepL: the sequence noted at the first Ctrl+C stays usable for the window plus 2 s.
const BASELINE_FRESH_MS: u64 = super::keys::WINDOW_MS + 2000;

const HOTKEY_WRITE: i32 = 1;
const HOTKEY_SCREEN: i32 = 2;
const HOTKEY_REPLACE: i32 = 3;

const MENU_OPEN: usize = 1;
const MENU_CLIPBOARD: usize = 2;
const MENU_GESTURE: usize = 3;
const MENU_SETTINGS: usize = 4;
const MENU_QUIT: usize = 5;
const MENU_SCREEN: usize = 6;

/// Whether Ctrl+C+C is acted on.
pub static GESTURE_ON: AtomicBool = AtomicBool::new(true);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The mini window while it is shown: a mouse button pressed outside it is reported.
static WATCHED: AtomicIsize = AtomicIsize::new(0);
static TOOLTIP: Mutex<String> = Mutex::new(String::new());
/// F24 presses seen; the self-test sends this harmless key to prove Raw Input works.
pub static F24_SEEN: AtomicU32 = AtomicU32::new(0);

/// What the system thread needs from the settings.
#[derive(Clone, Default)]
pub struct Config {
    pub inject_copy: bool,
    pub blocked_apps: Vec<String>,
    pub write_hotkey: Option<Hotkey>,
    pub screen_hotkey: Option<Hotkey>,
    pub replace_hotkey: Option<Hotkey>,
}

static CONFIG: Mutex<Option<Config>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// Ctrl+C+C.
    Gesture,
    /// The "rewrite selected text" shortcut.
    Write,
    /// «Перевод при письме»: the translation replaces the selected text, no window.
    Replace,
}

#[derive(Debug, Clone)]
pub struct Gesture {
    pub trigger: Trigger,
    pub text: Option<String>,
    /// The clipboard content was marked private by the program that copied it.
    pub private: bool,
    /// The window the text came from, to paste the result back into it.
    pub source_window: isize,
    /// Where to show the mini window: the text caret if the program reports it, else the mouse.
    pub anchor: (i32, i32),
    pub millis_to_text: u64,
    /// DeepL Rust pressed Ctrl+C itself to get the text.
    pub injected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Open,
    TranslateClipboard,
    ScreenCapture,
    ToggleGesture,
    Settings,
    Quit,
    /// From the taskbar jump list: the Write page.
    Write,
}

impl TrayCommand {
    /// The `--action <name>` names the taskbar jump list starts DeepL Rust with.
    pub fn from_action(name: &str) -> Option<TrayCommand> {
        Some(match name {
            "clipboard" => TrayCommand::TranslateClipboard,
            "screen" => TrayCommand::ScreenCapture,
            "write" => TrayCommand::Write,
            "settings" => TrayCommand::Settings,
            "open" => TrayCommand::Open,
            _ => return None,
        })
    }
}

pub enum SysEvent {
    FirstPress,
    Gesture(Gesture),
    ScreenShortcut,
    Tray(TrayCommand),
    /// A shortcut could not be registered: another program owns it.
    HotkeyTaken(String),
    /// A mouse button went down outside the watched window (see `watch_clicks`).
    ClickOutside,
    /// Files to translate, handed over by a second start (File Explorer's "Translate with DeepL Rust").
    OpenFiles(Vec<std::path::PathBuf>),
    /// The owner changed the accent colour or light/dark mode in Windows' settings.
    ColorsChanged,
}

/// `COPYDATASTRUCT::dwData` of a jump list action sent by `send_action`.
const COPY_ACTION: usize = 0x4452_4132;

/// `COPYDATASTRUCT::dwData` of a file list sent by `send_files`.
const COPY_FILES: usize = 0x4452_4631;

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
    source_window: isize,
    anchor: (i32, i32),
}

struct State {
    detector: Detector,
    /// Clipboard sequence at the first Ctrl+C, and when it was noted.
    baseline: Option<(u32, u64)>,
    last_change: u64,
    pending: Option<Pending>,
    emit: Box<dyn Fn(SysEvent)>,
    taskbar_created: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Starts the thread and returns once its window exists, or with the reason it could not start.
pub fn start(tray: bool, emit: impl Fn(SysEvent) + Send + 'static) -> Result<(), String> {
    let (ready, wait) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("system".into())
        .spawn(move || {
            let created = unsafe { create_window() };
            match created {
                Ok(window) => {
                    STATE.with(|state| {
                        *state.borrow_mut() = Some(State {
                            detector: Detector::default(),
                            baseline: None,
                            last_change: 0,
                            pending: None,
                            emit: Box::new(emit),
                            taskbar_created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
                        })
                    });
                    WINDOW.store(window as isize, Ordering::SeqCst);
                    if tray {
                        unsafe { add_tray(window, NIM_ADD) };
                    }
                    unsafe { register_hotkeys(window) };
                    let _ = ready.send(Ok(()));
                    unsafe { pump() };
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            }
        })
        .map_err(|e| e.to_string())?;
    wait.recv().map_err(|e| e.to_string())?
}

/// New settings for the thread; the shortcuts are registered again.
pub fn configure(config: Config) {
    if let Ok(mut slot) = CONFIG.lock() {
        *slot = Some(config);
    }
    post(WM_RECONFIGURE);
}

fn config() -> Config {
    CONFIG.lock().ok().and_then(|c| c.clone()).unwrap_or(Config { inject_copy: true, ..Config::default() })
}

pub fn set_tooltip(text: &str) {
    if let Ok(mut tooltip) = TOOLTIP.lock() {
        *tooltip = text.to_string();
    }
    post(WM_REFRESH_TRAY);
}

/// Asks an already running DeepL Rust to show its window. Returns false if none runs.
pub fn signal_running_instance() -> bool {
    unsafe {
        let running = FindWindowW(wide(CLASS).as_ptr(), null());
        !running.is_null() && PostMessageW(running, WM_SHOW_REQUEST, 0, 0) != 0
    }
}

/// True if another DeepL Rust runs in this Windows session.
pub fn running() -> bool {
    unsafe { !FindWindowW(wide(CLASS).as_ptr(), null()).is_null() }
}

/// Hands files to the running DeepL Rust to translate. Returns false if none runs or it did not
/// take them.
pub fn send_files(files: &[std::path::PathBuf]) -> bool {
    let text = files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("\n");
    send_copydata(COPY_FILES, &text)
}

/// Hands a jump list action (`clipboard`, `screen`, `write`, `settings`) to the running copy.
pub fn send_action(name: &str) -> bool {
    send_copydata(COPY_ACTION, name)
}

fn send_copydata(kind: usize, text: &str) -> bool {
    let data: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let running = FindWindowW(wide(CLASS).as_ptr(), null());
        if running.is_null() {
            return false;
        }
        // The running copy brings its window up; Windows lets it take the foreground from us.
        AllowSetForegroundWindow(ASFW_ANY);
        let copy = windows_sys::Win32::System::DataExchange::COPYDATASTRUCT {
            dwData: kind,
            cbData: (data.len() * 2) as u32,
            lpData: data.as_ptr() as *mut c_void,
        };
        let mut result = 0usize;
        SendMessageTimeoutW(running, WM_COPYDATA, 0, &copy as *const _ as LPARAM, SMTO_ABORTIFHUNG, 5000, &mut result) != 0 && result == 1
    }
}

/// Asks an already running DeepL Rust to quit, as its tray menu would. Returns false if none runs.
pub fn signal_quit() -> bool {
    unsafe {
        let running = FindWindowW(wide(CLASS).as_ptr(), null());
        !running.is_null() && PostMessageW(running, WM_QUIT_REQUEST, 0, 0) != 0
    }
}

/// Reports mouse clicks outside `window` (0: stop). The mouse is read through Raw Input only
/// while a window is watched, so the system thread is not woken by every move the rest of the time.
pub fn watch_clicks(window: isize) {
    if WATCHED.swap(window, Ordering::SeqCst) != window {
        post(WM_WATCH_MOUSE);
    }
}

/// Removes the tray icon and ends the thread.
pub fn stop() {
    post(WM_STOP);
}

fn post(message: u32) {
    let window = WINDOW.load(Ordering::SeqCst);
    if window != 0 {
        unsafe { PostMessageW(window as HWND, message, 0, 0) };
    }
}

unsafe fn create_window() -> Result<HWND, String> {
    let instance = GetModuleHandleW(null());
    let class = wide(CLASS);
    let definition = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    RegisterClassExW(&definition);
    // A real top-level window that is never shown: Raw Input with INPUTSINK is reliable on it.
    let window = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), wide("DeepL Rust").as_ptr(), WS_POPUP,
        0, 0, 0, 0, null_mut(), null_mut(), instance, null());
    if window.is_null() {
        return Err(crate::i18n::fmt1("err.sys_window", &GetLastError().to_string()));
    }
    let device = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
    if RegisterRawInputDevices(&device, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) == 0 {
        return Err(crate::i18n::fmt1("err.raw_input", &GetLastError().to_string()));
    }
    if AddClipboardFormatListener(window) == 0 {
        return Err(crate::i18n::fmt1("err.clip_listener", &GetLastError().to_string()));
    }
    Ok(window)
}

unsafe fn register_hotkeys(window: HWND) {
    UnregisterHotKey(window, HOTKEY_WRITE);
    UnregisterHotKey(window, HOTKEY_SCREEN);
    UnregisterHotKey(window, HOTKEY_REPLACE);
    let config = config();
    for (id, hotkey) in [(HOTKEY_WRITE, config.write_hotkey), (HOTKEY_SCREEN, config.screen_hotkey), (HOTKEY_REPLACE, config.replace_hotkey)] {
        let Some(hotkey) = hotkey else { continue };
        if RegisterHotKey(window, id, hotkey.mods | MOD_NOREPEAT, hotkey.vk) == 0 {
            emit(SysEvent::HotkeyTaken(hotkey.label()));
        }
    }
}

unsafe fn pump() {
    let mut message: MSG = std::mem::zeroed();
    while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
}

fn app_icon() -> HICON {
    unsafe {
        let instance = GetModuleHandleW(null());
        let small = GetSystemMetrics(SM_CXSMICON);
        // MAKEINTRESOURCE(1): the icon that build.rs embeds.
        let resource = std::ptr::without_provenance::<u16>(1);
        let icon = LoadImageW(instance, resource, IMAGE_ICON, small, small, LR_DEFAULTCOLOR | LR_SHARED);
        if icon.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { icon as HICON }
    }
}

unsafe fn add_tray(window: HWND, action: NOTIFY_ICON_MESSAGE) {
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = 1;
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = app_icon();
    let tooltip = TOOLTIP.lock().map(|t| t.clone()).unwrap_or_default();
    let default_tip = crate::i18n::tr("tray.ready");
    copy_into(&mut data.szTip, if tooltip.is_empty() { &default_tip } else { &tooltip });
    Shell_NotifyIconW(action, &data);
    if action == NIM_ADD {
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &data);
    }
}

unsafe fn remove_tray(window: HWND) {
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &data);
}

fn emit(event: SysEvent) {
    STATE.with(|state| {
        if let Some(state) = state.borrow().as_ref() {
            (state.emit)(event);
        }
    });
}

unsafe fn tray_menu(window: HWND) {
    super::look::apply_menu_theme();
    let menu = CreatePopupMenu();
    let add = |id: usize, text: &str, flags: u32| {
        AppendMenuW(menu, MF_STRING | flags, id, wide(text).as_ptr());
    };
    add(MENU_OPEN, &crate::i18n::tr("tray.open"), 0);
    add(MENU_CLIPBOARD, &crate::i18n::tr("tray.clipboard"), 0);
    add(MENU_SCREEN, &crate::i18n::tr("tray.screen"), 0);
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add(MENU_GESTURE, "Ctrl+C+C", if GESTURE_ON.load(Ordering::SeqCst) { MF_CHECKED } else { 0 });
    add(MENU_SETTINGS, &crate::i18n::tr("menu.settings"), 0);
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add(MENU_QUIT, &crate::i18n::tr("btn.quit"), 0);
    SetMenuDefaultItem(menu, MENU_OPEN as u32, 0);
    let mut cursor = POINT { x: 0, y: 0 };
    GetCursorPos(&mut cursor);
    // Without these two calls the menu would not close on a click elsewhere.
    SetForegroundWindow(window);
    let chosen = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY, cursor.x, cursor.y, 0, window, null());
    PostMessageW(window, WM_NULL, 0, 0);
    DestroyMenu(menu);
    let command = match chosen as usize {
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

fn key_down(key: u16) -> bool {
    unsafe { (GetAsyncKeyState(key as i32) as u16 & 0x8000) != 0 }
}

fn any_modifier_down() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].iter().any(|k| key_down(*k))
}

unsafe fn on_raw_input(window: HWND, handle: HRAWINPUT) {
    let mut input: RAWINPUT = std::mem::zeroed();
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let read = GetRawInputData(handle, RID_INPUT, &mut input as *mut _ as *mut c_void, &mut size,
        std::mem::size_of::<RAWINPUTHEADER>() as u32);
    if read == u32::MAX {
        return;
    }
    if input.header.dwType == RIM_TYPEMOUSE {
        on_mouse(input.data.mouse.Anonymous.Anonymous.usButtonFlags as u32);
        return;
    }
    if input.header.dwType != RIM_TYPEKEYBOARD {
        return;
    }
    let key = input.data.keyboard.VKey;
    let down = input.data.keyboard.Flags & RI_KEY_BREAK as u16 == 0;
    if key == 0x87 {
        F24_SEEN.fetch_add(1, Ordering::SeqCst);
        return;
    }
    // Keystrokes sent by programs have no device; DeepL also drops them from the count.
    if input.header.hDevice.is_null() {
        return;
    }
    let modifiers = Modifiers {
        ctrl: key_down(VK_CONTROL),
        alt: key_down(VK_MENU),
        win: key_down(VK_LWIN) || key_down(VK_RWIN),
        shift: key_down(VK_SHIFT),
    };
    let now = tick();
    let press = STATE.with(|state| {
        state.borrow_mut().as_mut().and_then(|s| s.detector.on_key(key, down, modifiers, now))
    });
    if !GESTURE_ON.load(Ordering::SeqCst) {
        return;
    }
    match press {
        Some(Press::First) => {
            STATE.with(|state| {
                if let Some(state) = state.borrow_mut().as_mut() {
                    state.baseline = Some((clip::sequence(), now));
                }
            });
            emit(SysEvent::FirstPress);
        }
        Some(Press::Gesture { first }) => begin_fetch(window, Trigger::Gesture, first),
        None => {}
    }
}

unsafe fn register_mouse(window: HWND, on: bool) {
    let device = if on {
        RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: window }
    } else {
        RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_REMOVE, hwndTarget: null_mut() }
    };
    RegisterRawInputDevices(&device, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
}

/// Any button down: left, right, middle, back or forward.
const BUTTONS_DOWN: u32 = RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_RIGHT_BUTTON_DOWN | RI_MOUSE_MIDDLE_BUTTON_DOWN
    | RI_MOUSE_BUTTON_4_DOWN | RI_MOUSE_BUTTON_5_DOWN;

unsafe fn on_mouse(buttons: u32) {
    if buttons & BUTTONS_DOWN == 0 {
        return;
    }
    let watched = WATCHED.load(Ordering::SeqCst) as HWND;
    if watched.is_null() || IsWindowVisible(watched) == 0 {
        return;
    }
    let mut cursor = POINT { x: 0, y: 0 };
    GetCursorPos(&mut cursor);
    let mut rect: RECT = std::mem::zeroed();
    GetWindowRect(watched, &mut rect);
    let inside = cursor.x >= rect.left && cursor.x < rect.right && cursor.y >= rect.top && cursor.y < rect.bottom;
    if !inside {
        emit(SysEvent::ClickOutside);
    }
}

/// The file name of the program that owns a window, lower case: "winword.exe".
pub fn window_program(window: HWND) -> String {
    unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return String::new();
        }
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buffer[..size as usize]);
        path.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase()
    }
}

/// The programs that have a visible window now, for «Выбрать приложения» in the block list:
/// lower-case file names, sorted, without this app and Windows' own shell.
pub fn running_programs() -> Vec<String> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> windows_sys::core::BOOL {
        let list = &mut *(list as *mut Vec<HWND>);
        if IsWindowVisible(window) != 0 && GetWindowTextLengthW(window) > 0 && GetWindow(window, GW_OWNER).is_null() {
            list.push(window);
        }
        1
    }
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        EnumWindows(Some(each), &mut windows as *mut Vec<HWND> as LPARAM);
    }
    let own = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase())).unwrap_or_default();
    let mut names: Vec<String> = windows.into_iter().map(window_program)
        .filter(|n| !n.is_empty() && *n != own && !["explorer.exe", "textinputhost.exe", "applicationframehost.exe", "shellexperiencehost.exe", "searchhost.exe", "startmenuexperiencehost.exe"].contains(&n.as_str()))
        .collect();
    names.sort();
    names.dedup();
    names
}

unsafe fn begin_fetch(window: HWND, trigger: Trigger, first_press: u64) {
    let foreground = GetForegroundWindow();
    let mut process = 0;
    GetWindowThreadProcessId(foreground, &mut process);
    // In DeepL Rust's own windows the keys are just copying.
    if process == GetCurrentProcessId() {
        return;
    }
    let program = window_program(foreground);
    if !program.is_empty() && config().blocked_apps.contains(&program) {
        return;
    }
    let now = tick();
    let baseline = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let state = state.as_mut()?;
        let noted = state.baseline.take()?;
        (trigger == Trigger::Gesture && now.saturating_sub(noted.1) <= BASELINE_FRESH_MS).then_some(noted.0)
    });
    // For a shortcut the clipboard has not been touched yet; the current number is the base.
    let baseline = baseline.unwrap_or_else(clip::sequence);
    let anchor = anchor_point(foreground);
    let wait = if trigger == Trigger::Gesture { WAIT_MODIFIERS_GESTURE_MS } else { WAIT_MODIFIERS_SHORTCUT_MS };
    STATE.with(|state| {
        if let Some(state) = state.borrow_mut().as_mut() {
            state.pending = Some(Pending {
                trigger,
                started: first_press.min(now),
                stage: Stage::WaitModifiers,
                deadline: now + wait,
                baseline,
                injected: false,
                source_window: foreground as isize,
                anchor,
            });
        }
    });
    SetTimer(window, TIMER_FETCH, POLL_MS, None);
    poll(window);
}

/// The bottom of the text caret if the program shows a standard one, otherwise the mouse.
unsafe fn anchor_point(foreground: HWND) -> (i32, i32) {
    let thread = GetWindowThreadProcessId(foreground, null_mut());
    let mut info: GUITHREADINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    if GetGUIThreadInfo(thread, &mut info) != 0 && !info.hwndCaret.is_null() {
        let caret = info.rcCaret;
        if caret.bottom > caret.top {
            let mut point = POINT { x: caret.left, y: caret.bottom };
            if windows_sys::Win32::Graphics::Gdi::ClientToScreen(info.hwndCaret, &mut point) != 0 {
                return (point.x, point.y);
            }
        }
    }
    let mut cursor = POINT { x: 0, y: 0 };
    GetCursorPos(&mut cursor);
    (cursor.x, cursor.y + 12)
}

/// Ctrl+C with every modifier the owner may still hold released first (DeepL's
/// SendCopyKeyWithModifiersReleased).
pub fn send_copy() {
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
        },
    };
    let mut inputs = Vec::new();
    for vk in [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN] {
        if key_down(vk) {
            inputs.push(key(vk, true));
        }
    }
    inputs.extend([key(VK_CONTROL, false), key(0x43, false), key(0x43, true), key(VK_CONTROL, true)]);
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

unsafe fn poll(window: HWND) {
    let now = tick();
    let Some((stage, deadline, baseline, started, trigger, last_change)) = STATE.with(|state| {
        let state = state.borrow();
        let state = state.as_ref()?;
        let pending = state.pending.as_ref()?;
        Some((pending.stage, pending.deadline, pending.baseline, pending.started, pending.trigger, state.last_change))
    }) else {
        KillTimer(window, TIMER_FETCH);
        return;
    };
    // Raw Input can report the first press after the program already copied, so the noted number
    // may include that copy; a clipboard change at the first press counts as new text too.
    let changed = clip::sequence() != baseline || (trigger == Trigger::Gesture && last_change + 80 >= started);

    if changed {
        match clip::read(window) {
            clip::Read::Busy if now <= deadline + LISTEN_MS => return,
            result => {
                let (text, private) = match result {
                    clip::Read::Text(text) => (Some(text), false),
                    clip::Read::Private => (None, true),
                    _ => (None, false),
                };
                finish(window, text, private, now.saturating_sub(started));
                return;
            }
        }
    }

    match stage {
        Stage::WaitModifiers => {
            if any_modifier_down() && now < deadline {
                return;
            }
            // The owner's own copy may still be on its way for a gesture; shortcuts always need one.
            let inject = trigger != Trigger::Gesture || config().inject_copy;
            if inject {
                send_copy();
            }
            STATE.with(|state| {
                if let Some(pending) = state.borrow_mut().as_mut().and_then(|s| s.pending.as_mut()) {
                    pending.stage = Stage::Listening;
                    pending.deadline = now + LISTEN_MS;
                    pending.injected = inject;
                }
            });
        }
        Stage::Listening => {
            if now > deadline {
                finish(window, None, false, now.saturating_sub(started));
            }
        }
    }
}

unsafe fn finish(window: HWND, text: Option<String>, private: bool, millis: u64) {
    KillTimer(window, TIMER_FETCH);
    let pending = STATE.with(|state| state.borrow_mut().as_mut().and_then(|s| s.pending.take()));
    if let Some(pending) = pending {
        emit(SysEvent::Gesture(Gesture {
            trigger: pending.trigger,
            text: text.filter(|t| !t.trim().is_empty()),
            private,
            source_window: pending.source_window,
            anchor: pending.anchor,
            millis_to_text: millis,
            injected: pending.injected,
        }));
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_INPUT => {
            on_raw_input(window, lparam as HRAWINPUT);
            DefWindowProcW(window, message, wparam, lparam)
        }
        WM_CLIPBOARDUPDATE => {
            STATE.with(|state| {
                if let Some(state) = state.borrow_mut().as_mut() {
                    state.last_change = tick();
                }
            });
            0
        }
        WM_TIMER if wparam == TIMER_FETCH => {
            poll(window);
            0
        }
        WM_HOTKEY => {
            match wparam as i32 {
                HOTKEY_WRITE => begin_fetch(window, Trigger::Write, tick()),
                HOTKEY_SCREEN => emit(SysEvent::ScreenShortcut),
                HOTKEY_REPLACE => begin_fetch(window, Trigger::Replace, tick()),
                _ => {}
            }
            0
        }
        WM_RECONFIGURE => {
            register_hotkeys(window);
            0
        }
        WM_TRAY => {
            // With NOTIFYICON_VERSION_4 the event is in the low word of lparam.
            match (lparam & 0xFFFF) as u32 {
                WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT => emit(SysEvent::Tray(TrayCommand::Open)),
                WM_CONTEXTMENU | WM_RBUTTONUP => tray_menu(window),
                _ => {}
            }
            0
        }
        WM_SHOW_REQUEST => {
            emit(SysEvent::Tray(TrayCommand::Open));
            0
        }
        WM_COPYDATA => {
            let copy = lparam as *const windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
            if copy.is_null() || (*copy).lpData.is_null() || ((*copy).dwData != COPY_FILES && (*copy).dwData != COPY_ACTION) {
                return 0;
            }
            let units = std::slice::from_raw_parts((*copy).lpData as *const u16, (*copy).cbData as usize / 2);
            let text = String::from_utf16_lossy(units);
            if (*copy).dwData == COPY_ACTION {
                return match TrayCommand::from_action(text.trim()) {
                    Some(command) => {
                        emit(SysEvent::Tray(command));
                        1
                    }
                    None => 0,
                };
            }
            let files: Vec<std::path::PathBuf> = text
                .split('\n')
                .filter(|line| !line.trim().is_empty())
                .map(std::path::PathBuf::from)
                .collect();
            if !files.is_empty() {
                emit(SysEvent::OpenFiles(files));
            }
            1
        }
        WM_QUIT_REQUEST => {
            emit(SysEvent::Tray(TrayCommand::Quit));
            0
        }
        WM_WATCH_MOUSE => {
            register_mouse(window, WATCHED.load(Ordering::SeqCst) != 0);
            0
        }
        WM_REFRESH_TRAY => {
            add_tray(window, NIM_MODIFY);
            0
        }
        // Broadcast when the accent colour or app light/dark mode changes in Windows' settings.
        WM_SETTINGCHANGE if lparam != 0 => {
            let name = lparam as *const u16;
            let len = (0..64).take_while(|&i| *name.add(i) != 0).count();
            if String::from_utf16_lossy(std::slice::from_raw_parts(name, len)) == "ImmersiveColorSet" {
                emit(SysEvent::ColorsChanged);
            }
            DefWindowProcW(window, message, wparam, lparam)
        }
        WM_STOP => {
            remove_tray(window);
            UnregisterHotKey(window, HOTKEY_WRITE);
            UnregisterHotKey(window, HOTKEY_SCREEN);
            UnregisterHotKey(window, HOTKEY_REPLACE);
            DestroyWindow(window);
            0
        }
        WM_DESTROY => {
            WINDOW.store(0, Ordering::SeqCst);
            PostQuitMessage(0);
            0
        }
        other => {
            let taskbar = STATE.with(|state| state.borrow().as_ref().map(|s| s.taskbar_created).unwrap_or(0));
            // Explorer restarted and lost all tray icons.
            if other == taskbar && taskbar != 0 {
                add_tray(window, NIM_ADD);
                return 0;
            }
            DefWindowProcW(window, message, wparam, lparam)
        }
    }
}
