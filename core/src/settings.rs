//! The owner's choices, kept in settings.json. Unknown or missing fields fall back to defaults,
//! so an older or hand-edited file never stops the program. The set of options follows DeepL's
//! preferences.

use serde::{Deserialize, Serialize};

use crate::store::Store;

const FILE: &str = "settings.json";

/// A global shortcut: Win32 modifier flags (MOD_ALT 1, MOD_CONTROL 2, MOD_SHIFT 4, MOD_WIN 8) and a
/// virtual key.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Hotkey {
    pub mods: u32,
    pub vk: u32,
}

impl Hotkey {
    pub const fn new(mods: u32, vk: u32) -> Hotkey {
        Hotkey { mods, vk }
    }

    /// "Ctrl + Alt + W", as DeepL writes shortcuts.
    #[cfg(not(target_os = "macos"))]
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.mods & 2 != 0 {
            parts.push("Ctrl".into());
        }
        if self.mods & 1 != 0 {
            parts.push("Alt".into());
        }
        if self.mods & 4 != 0 {
            parts.push("Shift".into());
        }
        if self.mods & 8 != 0 {
            parts.push("Win".into());
        }
        parts.push(key_name(self.vk));
        parts.join(" + ")
    }

    /// "⌃⌥W", as macOS writes shortcuts: Control, Option, Shift, Command, then the key. The Win
    /// flag of the settings file stands for Command.
    #[cfg(target_os = "macos")]
    pub fn label(&self) -> String {
        let mut label = String::new();
        for (flag, glyph) in [(2, '⌃'), (1, '⌥'), (4, '⇧'), (8, '⌘')] {
            if self.mods & flag != 0 {
                label.push(glyph);
            }
        }
        label.push_str(&key_name(self.vk));
        label
    }

    /// From what the shortcut field reports: the key's text and the modifiers held.
    pub fn from_event(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<Hotkey> {
        let mods = (alt as u32) | ((ctrl as u32) << 1) | ((shift as u32) << 2) | ((win as u32) << 3);
        if mods == 0 {
            return None;
        }
        let vk = vk_of(text)?;
        Some(Hotkey { mods, vk })
    }
}

fn key_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(String::from).unwrap_or_default(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        _ => format!("#{vk}"),
    }
}

/// Letters (Latin or the Russian layout's keys), digits and F1–F12 (private-use U+F704 and up).
fn vk_of(text: &str) -> Option<u32> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    // The control characters that Ctrl+letter produces.
    if ('\u{1}'..='\u{1A}').contains(&c) {
        return Some(0x40 + c as u32);
    }
    if c.is_ascii_alphabetic() {
        return Some(c.to_ascii_uppercase() as u32);
    }
    if c.is_ascii_digit() {
        return Some(c as u32);
    }
    if ('\u{F704}'..='\u{F70F}').contains(&c) {
        return Some(0x70 + (c as u32 - 0xF704));
    }
    const RUSSIAN: &str = "йцукенгшщзхъфывапролджэячсмитьбю";
    const LATIN: &str = "QWERTYUIOP[]ASDFGHJKL;'ZXCVBNM,.";
    let lower = c.to_lowercase().next()?;
    let index = RUSSIAN.chars().position(|r| r == lower)?;
    let key = LATIN.chars().nth(index)?;
    key.is_ascii_alphabetic().then_some(key as u32)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "auto" or a target code.
    pub target: String,
    /// "auto" or a source code.
    pub source: String,
    /// The Auto pair: text in `main` goes into `second`, everything else into `main`.
    pub main: String,
    pub second: String,
    pub formality: String,
    /// Languages chosen recently in the language lists, newest first.
    pub recent: Vec<String>,
    /// Ctrl+C+C watches the keyboard.
    pub gesture: bool,
    /// Where shortcuts open their result: "popup" or "window".
    pub gesture_opens: String,
    /// Do nothing when a shortcut finds no selected text.
    pub ignore_empty: bool,
    /// After Ctrl+C+C, press Ctrl+C once more if the program did not copy (as DeepL does).
    pub inject_copy: bool,
    pub write_hotkey: Option<Hotkey>,
    pub screen_hotkey: Option<Hotkey>,
    /// «Translate while writing»: translate the selected text and put the translation in its place.
    pub replace_hotkey: Option<Hotkey>,
    /// Program file names in which shortcuts are ignored, lower case.
    pub blocked_apps: Vec<String>,
    /// The main window's close button: "keep" (stay in the tray), "quit" or "ask".
    pub close: String,
    /// Translate while typing in the main window.
    pub live: bool,
    pub live_delay_ms: u64,
    /// Interface language code (one of `i18n::UI_LANGS`), defaulting to `"en"`.
    pub ui_lang: String,
    /// "system", "light" or "dark".
    pub theme: String,
    pub font_size: u32,
    /// The mini window hides when it loses focus or the mouse is pressed outside it.
    pub popup_hides_on_blur: bool,
    /// The mini window takes the size of its text; off: the size the owner last gave it.
    pub popup_fit: bool,
    /// Download and install new releases from GitHub on its own.
    pub auto_update: bool,
    /// Windows notifications (toasts) for files finished in the background and for updates.
    pub notifications: bool,
    /// Windows 11's Mica material behind the main window.
    pub mica: bool,
    /// "deepl": DeepL Rust's own red; "windows": the accent colour chosen in Windows.
    pub accent: String,
    pub history: bool,
    pub history_limit: usize,
    pub write_style: String,
    pub write_tone: String,
    pub write_lang: String,
    /// Translated files: "same" folder as the original, "ask", or "folder".
    pub download: String,
    pub download_folder: String,
    pub window_width: u32,
    pub window_height: u32,
    pub popup_width: u32,
    pub popup_height: u32,
    pub welcomed: bool,
    /// Up to three Windows OCR languages (BCP-47 tags) for pictures and screen captures; empty:
    /// the languages of the Windows profile.
    pub ocr_langs: Vec<String>,
    /// A proxy for DeepL, "host:port"; empty: the system's proxy settings. The password, if any,
    /// is kept apart, encrypted (proxy.bin).
    pub proxy: String,
    pub proxy_user: String,
    /// How the windows are drawn: "software" (Windows' WARP: less memory, a faster start) or
    /// "gpu" (the graphics card). Read once at start.
    pub renderer: String,
}

pub const DEFAULT_WRITE_HOTKEY: Hotkey = Hotkey::new(2 | 1, 0x57); // Ctrl + Alt + W
pub const DEFAULT_SCREEN_HOTKEY: Hotkey = Hotkey::new(2 | 1, 0x4F); // Ctrl + Alt + O
pub const DEFAULT_REPLACE_HOTKEY: Hotkey = Hotkey::new(2 | 1, 0x54); // Ctrl + Alt + T

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            target: "auto".into(),
            source: "auto".into(),
            main: "EN-US".into(),
            second: "DE".into(),
            formality: "default".into(),
            recent: Vec::new(),
            gesture: true,
            gesture_opens: "popup".into(),
            ignore_empty: false,
            inject_copy: true,
            write_hotkey: Some(DEFAULT_WRITE_HOTKEY),
            screen_hotkey: Some(DEFAULT_SCREEN_HOTKEY),
            // Off until chosen: it replaces text in other programs.
            replace_hotkey: None,
            blocked_apps: Vec::new(),
            close: "keep".into(),
            live: true,
            live_delay_ms: 650,
            ui_lang: "en".into(),
            theme: "system".into(),
            font_size: 16,
            popup_hides_on_blur: true,
            popup_fit: true,
            auto_update: true,
            notifications: true,
            mica: false,
            accent: "deepl".into(),
            history: true,
            history_limit: 500,
            write_style: "default".into(),
            write_tone: "default".into(),
            write_lang: "auto".into(),
            download: "same".into(),
            download_folder: String::new(),
            window_width: 1100,
            window_height: 680,
            popup_width: 520,
            popup_height: 320,
            welcomed: false,
            ocr_langs: Vec::new(),
            proxy: String::new(),
            proxy_user: String::new(),
            renderer: "software".into(),
        }
    }
}

impl Settings {
    pub fn load(store: &Store) -> Settings {
        let mut settings: Settings = store
            .read_json(FILE)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        settings.font_size = settings.font_size.clamp(12, 22);
        settings.live_delay_ms = settings.live_delay_ms.clamp(250, 3000);
        settings.history_limit = settings.history_limit.clamp(10, 5000);
        settings.window_width = settings.window_width.clamp(820, 4000);
        settings.window_height = settings.window_height.clamp(500, 3000);
        settings.popup_width = settings.popup_width.clamp(520, 1600);
        settings.popup_height = settings.popup_height.clamp(320, 1400);
        settings.recent.truncate(5);
        settings.ocr_langs.truncate(3);
        if !["keep", "quit", "ask"].contains(&settings.close.as_str()) {
            settings.close = "keep".into();
        }
        settings.ui_lang = crate::i18n::normalize(&settings.ui_lang).into();
        settings
    }

    pub fn save(&self, store: &Store) {
        if let Ok(value) = serde_json::to_value(self) {
            if let Err(e) = store.write_json(FILE, &value) {
                store.log(&format!("settings not saved: {e}"));
            }
        }
    }

    /// Remembers a chosen language at the front of the recent list.
    pub fn note_recent(&mut self, code: &str) {
        if code == "auto" {
            return;
        }
        self.recent.retain(|c| c != code);
        self.recent.insert(0, code.to_string());
        self.recent.truncate(5);
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn partial_files_keep_defaults() {
        let store = crate::store::temp_store("settings");
        store.write_json(FILE, &json!({ "target": "DE", "font_size": 99, "unknown": true })).unwrap();
        let settings = Settings::load(&store);
        assert_eq!(settings.target, "DE");
        assert_eq!(settings.font_size, 22);
        assert_eq!(settings.main, "EN-US");
        assert_eq!(settings.ui_lang, "en");
        assert_eq!(settings.write_hotkey, Some(DEFAULT_WRITE_HOTKEY));
        settings.save(&store);
        assert_eq!(Settings::load(&store), settings);
        let _ = std::fs::remove_dir_all(store.dir());
    }

    #[test]
    fn hotkeys_from_key_events() {
        assert_eq!(Hotkey::from_event("w", true, true, false, false), Some(Hotkey::new(3, 0x57)));
        assert_eq!(Hotkey::from_event("ц", true, false, false, false), Some(Hotkey::new(2, 0x57)), "Russian layout");
        assert_eq!(Hotkey::from_event("\u{17}", true, false, false, false), Some(Hotkey::new(2, 0x57)), "Ctrl+W as a control character");
        assert_eq!(Hotkey::from_event("\u{F705}", false, false, true, false), Some(Hotkey::new(4, 0x71)));
        assert_eq!(Hotkey::from_event("w", false, false, false, false), None, "a modifier is required");
        // Each system writes shortcuts its own way (macOS: modifier glyphs, Control first).
        #[cfg(not(target_os = "macos"))]
        {
            assert_eq!(Hotkey::new(3, 0x57).label(), "Ctrl + Alt + W");
            assert_eq!(Hotkey::new(4, 0x71).label(), "Shift + F2");
        }
        #[cfg(target_os = "macos")]
        {
            assert_eq!(Hotkey::new(3, 0x57).label(), "⌃⌥W");
            assert_eq!(Hotkey::new(4, 0x71).label(), "⇧F2");
        }
    }

    #[test]
    fn recent_languages() {
        let mut settings = Settings::default();
        for code in ["DE", "FR", "DE", "auto", "ES", "IT", "PL", "UK"] {
            settings.note_recent(code);
        }
        assert_eq!(settings.recent, vec!["UK", "PL", "IT", "ES", "DE"]);
    }
}
