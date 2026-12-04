//! The types of the system thread, for the systems other than Windows. They are the same as the
//! ones in the Windows `hook.rs` (which stays untouched), so the app handles every system alike;
//! each system's `hook` module re-exports them. Keep the two in step.

use std::sync::atomic::{AtomicBool, AtomicU32};

use crate::settings::Hotkey;

/// Whether the copy gesture (Ctrl+C+C, on macOS Cmd+C+C) is acted on.
pub static GESTURE_ON: AtomicBool = AtomicBool::new(true);
/// Presses of the self-test's probe key seen by the keyboard watch (Windows only uses it).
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// The copy gesture.
    Gesture,
    /// The "rewrite selected text" shortcut.
    Write,
    /// The translation replaces the selected text, no window.
    Replace,
}

#[derive(Debug, Clone)]
pub struct Gesture {
    pub trigger: Trigger,
    pub text: Option<String>,
    /// The clipboard content was marked private by the program that copied it.
    pub private: bool,
    /// The program the text came from, to paste the result back into it (on macOS its process id).
    pub source_window: isize,
    /// Where to show the mini window: the text caret if the program reports it, else the mouse.
    pub anchor: (i32, i32),
    pub millis_to_text: u64,
    /// DeepL Rust pressed the copy shortcut itself to get the text.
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
    /// From a jump list action or a second start's `--action write`: the Write page.
    Write,
}

impl TrayCommand {
    /// The `--action <name>` names (the Windows jump list's, and a second start's on every system).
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
    /// Files to translate, handed over by a second start or by Finder's "Open With".
    OpenFiles(Vec<std::path::PathBuf>),
    /// The system's accent colour or light/dark mode changed (Windows reports it; kept for parity).
    #[allow(dead_code)]
    ColorsChanged,
}
