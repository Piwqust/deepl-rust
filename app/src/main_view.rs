//! The main window: custom title bar with segmented tabs (Text, Write, Images, Files, Voice,
//! History), workspace views, and card-based Settings with 16 official DeepL UI languages.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, Disableable, Sizable, TitleBar};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use deepl_rust_core::deepl::WriteMode;
use deepl_rust_core::diff;
use deepl_rust_core::{history, i18n, lang, update};
use deepl_rust_core::settings::{Hotkey, Settings, DEFAULT_REPLACE_HOTKEY, DEFAULT_SCREEN_HOTKEY, DEFAULT_WRITE_HOTKEY};
// Linux shows neither the Explorer menu switch nor the Install row.
#[cfg(not(target_os = "linux"))]
use deepl_rust_core::sys::install;
use deepl_rust_core::sys::{hook, ocr, shell, window as win};
use deepl_rust_core::util::{self, snippet};
use deepl_rust_core::worker::{self, DocState, Job, Save};
use crate::platform::{self, Pick, HWND};

use crate::hub::{self, hub, hub_mut, seconds, Lang, ListKind, Owner, UpdateState, CHAR_LIMIT, STYLE_KEYS, TONE_KEYS};
use crate::quick::{lang_select, refresh_select, LangDelegate, LangSelect};
use crate::theme::pal;
use crate::widgets::{answer_area, badges, button, heading, hline, icon_button, ico, keys, problem, rise, section, setting_row, tab, toast, TabType, Toast, Flip, Changes, arrive, arrive_flow, new_row, tool_icon, vline, webkey, ease_enter, ENTER, EXIT, TOAST_FOR};

fn pages() -> Vec<(&'static str, String)> {
    vec![
        ("translate", i18n::tr("tab.text")),
        ("write", i18n::tr("tab.write")),
        ("photo", i18n::tr("tab.images")),
        ("file", i18n::tr("tab.files")),
        ("mic", i18n::tr("tab.voice")),
        ("history", i18n::tr("tab.history")),
    ]
}
pub const VOICE_PAGE: usize = 4;
pub const HISTORY_PAGE: usize = 5;
pub const SETTINGS_PAGE: usize = 6;
const ACCOUNT_SECTION: usize = 5;
/// The longest pause after typing before the text goes to DeepL.
const LIVE_PAUSE_MS: u64 = 350;
/// Top and horizontal padding inside the editor panes.
const TEXTAREA_TOP: f32 = 18.;
const TEXTAREA_SIDE: f32 = 23.;

fn section_defs() -> Vec<(&'static str, String)> {
    vec![
        ("settings", i18n::tr("settings.general")),
        ("keyboard", i18n::tr("settings.shortcuts")),
        ("file", i18n::tr("settings.files_translation")),
        ("sparkle", i18n::tr("settings.appearance")),
        ("shield", i18n::tr("settings.advanced")),
        ("user", i18n::tr("settings.account")),
        ("info", i18n::tr("settings.about")),
        // macOS asks the owner for three permissions the Windows app never needs.
        #[cfg(target_os = "macos")]
        ("check", i18n::tr("settings.permissions")),
    ]
}

/// The settings section of the Mac's permissions, last in the list but shown second.
#[cfg(target_os = "macos")]
pub const PERMISSIONS_SECTION: usize = 7;

fn formality_items() -> Vec<(&'static str, String)> {
    vec![
        ("default", i18n::tr("formality.default")),
        ("prefer_more", i18n::tr("formality.more")),
        ("prefer_less", i18n::tr("formality.less")),
    ]
}

type ChoiceSelect = SelectState<Vec<Lang>>;

/// What the owner typed and got, kept while the hidden main window is released.
pub struct Draft {
    source: String,
    result: String,
    write_source: String,
    write_result: String,
}

struct FileJob {
    id: u64,
    path: PathBuf,
    target: String,
    state: DocState,
    image: bool,
    /// For a picture or a text file translated as text: what was read and its translation.
    text: Option<(String, String)>,
    /// When it joined the list, so that only a new row rises into place.
    added: std::time::Instant,
}

pub struct MainView {
    pub page: usize,
    focus: FocusHandle,
    hwnd: isize,
    shown_once: bool,
    hidden_for_capture: bool,

    source: Entity<TextareaState>,
    result: Entity<TextareaState>,
    source_lang: Entity<LangSelect>,
    target_lang: Entity<LangSelect>,
    busy: bool,
    status: String,
    error: Option<(String, bool)>,
    detected: Option<String>,
    result_text: String,
    chars: usize,
    sent: Option<(String, String, String)>,
    live_task: Option<Task<()>>,

    write_input: Entity<TextareaState>,
    write_lang: Entity<LangSelect>,
    write_style: Entity<ChoiceSelect>,
    write_tone: Entity<ChoiceSelect>,
    write_mode: usize,
    write_busy: bool,
    write_status: String,
    write_error: Option<(String, bool)>,
    write_source: String,
    write_result: String,
    write_highlights: Vec<std::ops::Range<usize>>,

    file_lang: Entity<LangSelect>,
    image_lang: Entity<LangSelect>,
    file_target: String,
    image_target: String,
    files: Vec<FileJob>,
    preview: Option<PathBuf>,

    history_search: Entity<InputState>,
    history_query: String,
    /// «Очистить» was pressed once; the second press deletes.
    clear_armed: bool,

    section: usize,
    recording: Option<u8>,
    blocked_input: Entity<InputState>,
    main_lang: Entity<LangSelect>,
    second_lang: Entity<LangSelect>,
    ui_lang: Entity<ChoiceSelect>,

    toast: Option<Toast>,
    toast_task: Option<Task<()>>,
    /// «Скопировать перевод» shows a tick for a moment after it copied.
    copied: bool,
    copied_task: Option<Task<()>>,
    write_copied: bool,
    write_copied_task: Option<Task<()>>,
    answer_flip: Flip,
    write_flip: Flip,
    page_changes: Changes<usize>,
    section_changes: Changes<usize>,
    history_changes: Changes<bool>,

    /// DeepL's «Вы действительно хотите завершить приложение?» is open, and its checkbox.
    quit_ask: bool,
    quit_remember: bool,
    /// The history page shows only the saved (starred) translations.
    saved_only: bool,
    proxy_input: Entity<InputState>,
    proxy_user_input: Entity<InputState>,
    proxy_password_input: Entity<InputState>,
    /// «Восстановить все настройки по умолчанию» was pressed once.
    reset_armed: bool,
    /// Windows' recognition languages, read once when the section is first shown.
    ocr_languages: Option<Vec<(String, String)>>,
    _subscriptions: Vec<Subscription>,
}

fn choices(list: &[(&str, String)], none: &str) -> Vec<Lang> {
    std::iter::once(Lang { code: "default".into(), name: none.to_string().into() })
        .chain(list.iter().map(|(c, n)| Lang { code: c.to_string().into(), name: n.clone().into() }))
        .collect()
}

fn choice_select(list: &[(&str, String)], none: &str, current: &str, window: &mut Window, cx: &mut App) -> Entity<ChoiceSelect> {
    let items = choices(list, none);
    let index = items.iter().position(|l| l.code.as_ref() == current).map(|i| gpui_kit::component::IndexPath::default().row(i));
    cx.new(|cx| SelectState::new(items, index, window, cx))
}

fn plain_select(list: &[(&str, &str)], current: &str, window: &mut Window, cx: &mut App) -> Entity<ChoiceSelect> {
    let items: Vec<Lang> = list.iter().map(|(c, n)| Lang { code: c.to_string().into(), name: n.to_string().into() }).collect();
    let index = items.iter().position(|l| l.code.as_ref() == current).map(|i| gpui_kit::component::IndexPath::default().row(i));
    cx.new(|cx| SelectState::new(items, index, window, cx))
}

/// A GPUI key press as a global shortcut; None for modifiers alone or keys a shortcut cannot use.
fn hotkey_of(keystroke: &Keystroke) -> Option<Hotkey> {
    let m = &keystroke.modifiers;
    let key = keystroke.key.as_str();
    let text = match key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        Some(n @ 1..=12) => char::from_u32(0xF704 + n - 1)?.to_string(),
        _ => key.to_string(),
    };
    Hotkey::from_event(&text, m.control, m.alt, m.shift, m.platform)
}

impl MainView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> MainView {
        let source = cx.new(|cx| TextareaState::new(window, cx).placeholder(i18n::tr("tr.placeholder")));
        let result = cx.new(|cx| TextareaState::new(window, cx));
        let write_input = cx.new(|cx| TextareaState::new(window, cx).placeholder(i18n::tr("write.placeholder")));
        let history_search = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("history.search")));
        let blocked_input = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("adv.blocked_ph")));
        let source_lang = lang_select(ListKind::Source, window, cx);
        let target_lang = lang_select(ListKind::Target, window, cx);
        let write_lang = lang_select(ListKind::WriteLang, window, cx);
        let file_lang = lang_select(ListKind::FileTarget, window, cx);
        let image_lang = lang_select(ListKind::ImageTarget, window, cx);
        let main_lang = lang_select(ListKind::Main, window, cx);
        let second_lang = lang_select(ListKind::Second, window, cx);
        let (style, tone, ui_lang_code) = {
            let s = &hub(cx).settings;
            (s.write_style.clone(), s.write_tone.clone(), s.ui_lang.clone())
        };
        let write_style = choice_select(&hub::styles(), &i18n::tr("write.no_style"), &style, window, cx);
        let write_tone = choice_select(&hub::tones(), &i18n::tr("write.no_tone"), &tone, window, cx);
        let ui_lang = plain_select(i18n::UI_LANGS, &ui_lang_code, window, cx);
        let first = hub(cx).current(ListKind::FileTarget);
        let (proxy, proxy_user) = {
            let s = &hub(cx).settings;
            (s.proxy.clone(), s.proxy_user.clone())
        };
        let proxy_input = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("adv.proxy_ph")).default_value(proxy));
        let proxy_user_input = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("adv.proxy_user")).default_value(proxy_user));
        let proxy_password_input = cx.new(|cx| InputState::new(window, cx).placeholder(i18n::tr("adv.proxy_pass")).masked(true));

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(&source, window, |this, state, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                let text = state.read(cx).value().to_string();
                this.source_edited(text, window, cx);
            }
        }));
        subscriptions.push(cx.subscribe_in(&history_search, window, |this, state, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.history_query = state.read(cx).value().to_string();
                cx.notify();
            }
        }));
        subscriptions.push(cx.subscribe_in(&blocked_input, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.add_blocked(window, cx);
            }
        }));
        for (select, kind) in [
            (&source_lang, ListKind::Source),
            (&target_lang, ListKind::Target),
            (&write_lang, ListKind::WriteLang),
            (&file_lang, ListKind::FileTarget),
            (&image_lang, ListKind::ImageTarget),
            (&main_lang, ListKind::Main),
            (&second_lang, ListKind::Second),
        ] {
            subscriptions.push(cx.subscribe_in(select, window, move |_, _, event: &SelectEvent<LangDelegate>, window, cx| {
                if let SelectEvent::Confirm(Some(code)) = event {
                    let code = code.to_string();
                    cx.defer_in(window, move |this, window, cx| this.language_chosen(kind, &code, window, cx));
                }
            }));
        }
        // "Как в Windows": follow the system when it switches between light and dark.
        subscriptions.push(cx.observe_window_appearance(window, |_, _, cx| {
            if hub(cx).settings.theme == "system" {
                cx.defer(hub::apply_theme);
            }
        }));
        for (select, is_style) in [(&write_style, true), (&write_tone, false)] {
            subscriptions.push(cx.subscribe_in(select, window, move |_, _, event: &SelectEvent<Vec<Lang>>, window, cx| {
                if let SelectEvent::Confirm(Some(code)) = event {
                    let code = code.to_string();
                    cx.defer_in(window, move |this, window, cx| this.style_chosen(is_style, &code, window, cx));
                }
            }));
        }
        subscriptions.push(cx.subscribe_in(&ui_lang, window, |_, _, event: &SelectEvent<Vec<Lang>>, _, cx| {
            if let SelectEvent::Confirm(Some(code)) = event {
                let code = code.to_string();
                cx.defer(move |cx| hub::set_ui_language(&code, cx));
            }
        }));

        let draft = hub_mut(cx).draft.take();
        let mut view = MainView {
            page: 0,
            focus: cx.focus_handle(),
            hwnd: win::hwnd_of(window).map(|h| h as isize).unwrap_or(0),
            shown_once: false,
            hidden_for_capture: false,
            source,
            result,
            source_lang,
            target_lang,
            busy: false,
            status: String::new(),
            error: None,
            detected: None,
            result_text: String::new(),
            chars: 0,
            sent: None,
            live_task: None,
            write_input,
            write_lang,
            write_style,
            write_tone,
            write_mode: 1,
            write_busy: false,
            write_status: String::new(),
            write_error: None,
            write_source: String::new(),
            write_result: String::new(),
            write_highlights: Vec::new(),
            file_lang,
            image_lang,
            file_target: first.clone(),
            image_target: first,
            files: Vec::new(),
            preview: None,
            history_search,
            history_query: String::new(),
            clear_armed: false,
            section: 0,
            recording: None,
            blocked_input,
            main_lang,
            second_lang,
            ui_lang,
            toast: None,
            toast_task: None,
            copied: false,
            copied_task: None,
            write_copied: false,
            write_copied_task: None,
            answer_flip: Flip::default(),
            write_flip: Flip::default(),
            page_changes: Changes::default(),
            section_changes: Changes::default(),
            history_changes: Changes::default(),
            quit_ask: false,
            quit_remember: false,
            saved_only: false,
            proxy_input,
            proxy_user_input,
            proxy_password_input,
            reset_armed: false,
            ocr_languages: None,
            _subscriptions: subscriptions,
        };
        if let Some(draft) = draft {
            view.restore(draft, window, cx);
        }
        view
    }

    fn hwnd(&self) -> HWND {
        self.hwnd as HWND
    }

    pub fn is_shown(&self) -> bool {
        self.hwnd != 0 && win::is_visible(self.hwnd())
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn hwnd_value(&self) -> isize {
        self.hwnd
    }

    // ------------------------------------------------------------ showing and hiding

    pub fn open(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.clear_armed = false;
        cx.notify();
        if hub(cx).offscreen || self.hwnd == 0 {
            return;
        }
        let mut place = None;
        if !self.shown_once {
            self.shown_once = true;
            let (width, height) = {
                let s = &hub(cx).settings;
                (s.window_width as f32, s.window_height as f32)
            };
            let anchor = win::cursor();
            let scale = win::dpi_at(anchor) as f32 / 96.0;
            let size = ((width * scale) as i32, (height * scale) as i32);
            let area = win::work_area(anchor);
            let x = area.left + ((area.right - area.left) - size.0).max(0) / 2;
            let y = area.top + ((area.bottom - area.top) - size.1).max(0) / 2;
            place = Some((x, y, size.0, size.1));
        }
        let hwnd = self.hwnd;
        hub::later(cx, move || {
            if let Some((x, y, w, h)) = place {
                // Moving to another monitor may change the scale; set the bounds once more after it.
                win::set_bounds(hwnd as HWND, x, y, w, h);
                win::set_bounds(hwnd as HWND, x, y, w, h);
            }
            win::show_focused(hwnd as HWND, false);
        });
        if page == 0 {
            self.source.update(cx, |s, cx| s.focus(window, cx));
        } else if page == 1 {
            self.write_input.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.focus.focus(window, cx);
        }
    }

    pub fn open_settings(&mut self, section: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.section = section;
        self.section_shown();
        self.open(SETTINGS_PAGE, window, cx);
    }

    pub fn remember_size(&mut self, cx: &mut Context<Self>) {
        if self.hwnd == 0 || hub(cx).offscreen || !self.is_shown() || win::is_maximized(self.hwnd()) {
            return;
        }
        let rect = win::bounds(self.hwnd());
        let scale = win::dpi(self.hwnd()) as f32 / 96.0;
        let s = &mut hub_mut(cx).settings;
        s.window_width = ((rect.right - rect.left) as f32 / scale) as u32;
        s.window_height = ((rect.bottom - rect.top) as f32 / scale) as u32;
    }

    /// The close button: the window goes to the tray, or the program quits, as the owner chose.
    pub fn close_requested(&mut self, cx: &mut Context<Self>) {
        match hub(cx).settings.close.as_str() {
            "quit" => {
                cx.defer(hub::quit);
                return;
            }
            "ask" if self.is_shown() && !self.quit_ask => {
                self.quit_ask = true;
                self.quit_remember = false;
                cx.notify();
                return;
            }
            _ => {}
        }
        self.quit_ask = false;
        self.remember_size(cx);
        hub(cx).save_settings();
        hub::flush_history(cx);
        if !hub(cx).offscreen {
            let hwnd = self.hwnd;
            hub::later(cx, move || {
                win::hide(hwnd as HWND);
                deepl_rust_core::util::trim_memory();
            });
            cx.defer(hub::release_main_later);
        }
    }

    pub fn draft(&self, cx: &App) -> Draft {
        Draft {
            source: self.source.read(cx).value().to_string(),
            result: self.result_text.clone(),
            write_source: self.write_input.read(cx).value().to_string(),
            write_result: self.write_result.clone(),
        }
    }

    /// Puts back the texts of the window released before this one.
    fn restore(&mut self, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        self.chars = draft.source.chars().count();
        self.source.update(cx, |s, cx| s.set_value(draft.source, window, cx));
        if !draft.result.is_empty() {
            self.show_result(&draft.result, window, cx);
        }
        self.write_input.update(cx, |s, cx| s.set_value(draft.write_source.clone(), window, cx));
        self.write_highlights = diff::changed_ranges(&draft.write_source, &draft.write_result);
        self.write_source = draft.write_source;
        self.write_result = draft.write_result;
    }

    /// Something is still running that the window must be there for when it ends.
    pub fn is_working(&self) -> bool {
        self.busy || self.write_busy || self.files.iter().any(|f| matches!(f.state, DocState::Working { .. }))
    }

    pub fn hide_for_capture(&mut self, cx: &mut Context<Self>) {
        self.hidden_for_capture = self.is_shown();
        if self.hidden_for_capture {
            let hwnd = self.hwnd;
            hub::later(cx, move || win::hide(hwnd as HWND));
        }
    }

    pub fn restore_after_capture(&mut self, cx: &mut Context<Self>) {
        if self.hidden_for_capture {
            self.hidden_for_capture = false;
            let hwnd = self.hwnd;
            hub::later(cx, move || win::show_focused(hwnd as HWND, false));
        }
    }

    pub fn toast(&mut self, text: &str, cx: &mut Context<Self>) {
        let n = self.toast.as_ref().map(|t| t.n + 1).unwrap_or(0);
        self.toast = Some(Toast { text: text.to_string().into(), n, leaving: false });
        self.toast_task = Some(cx.spawn(async move |this: WeakEntity<MainView>, cx: &mut AsyncApp| {
            cx.background_executor().timer(TOAST_FOR).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(t) = this.toast.as_mut() {
                    t.leaving = true;
                }
                cx.notify();
            });
            cx.background_executor().timer(EXIT).await;
            let _ = this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The copy icon turns into a tick for 1.5 s: the answer is where the click was.
    fn flash_copied(&mut self, cx: &mut Context<Self>) {
        self.copied = true;
        self.copied_task = Some(cx.spawn(async move |this: WeakEntity<MainView>, cx: &mut AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn flash_write_copied(&mut self, cx: &mut Context<Self>) {
        self.write_copied = true;
        self.write_copied_task = Some(cx.spawn(async move |this: WeakEntity<MainView>, cx: &mut AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |this, cx| {
                this.write_copied = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn account_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_lists(window, cx);
        cx.notify();
    }

    pub fn history_changed(&mut self, cx: &mut Context<Self>) {
        if self.page == HISTORY_PAGE {
            cx.notify();
        }
    }

    pub fn language_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_lists(window, cx);
        cx.notify();
    }

    /// Every language list again: after a choice elsewhere, a UI language change, or when the account's list arrives.
    pub fn refresh_lists(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (select, kind) in [
            (self.source_lang.clone(), ListKind::Source),
            (self.target_lang.clone(), ListKind::Target),
            (self.write_lang.clone(), ListKind::WriteLang),
            (self.main_lang.clone(), ListKind::Main),
            (self.second_lang.clone(), ListKind::Second),
        ] {
            let groups = hub(cx).lang_groups(kind, None);
            let current = hub(cx).current(kind);
            refresh_select(&select, groups, current, window, cx);
        }
        for (select, kind, current) in [
            (self.file_lang.clone(), ListKind::FileTarget, self.file_target.clone()),
            (self.image_lang.clone(), ListKind::ImageTarget, self.image_target.clone()),
        ] {
            let groups = hub(cx).lang_groups(kind, None);
            refresh_select(&select, groups, current, window, cx);
        }
        let (style, tone, ui_lang) = {
            let s = &hub(cx).settings;
            (
                SharedString::from(s.write_style.clone()),
                SharedString::from(s.write_tone.clone()),
                SharedString::from(s.ui_lang.clone()),
            )
        };
        let style_items = choices(&hub::styles(), &i18n::tr("write.no_style"));
        let tone_items = choices(&hub::tones(), &i18n::tr("write.no_tone"));
        self.write_style.update(cx, |s, cx| {
            s.set_items(style_items, window, cx);
            s.set_selected_value(&style, window, cx);
        });
        self.write_tone.update(cx, |s, cx| {
            s.set_items(tone_items, window, cx);
            s.set_selected_value(&tone, window, cx);
        });
        self.ui_lang.update(cx, |s, cx| s.set_selected_value(&ui_lang, window, cx));
        let _ = (STYLE_KEYS, TONE_KEYS);
    }

    fn language_chosen(&mut self, kind: ListKind, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        match kind {
            ListKind::Source => {
                hub_mut(cx).settings.source = code.to_string();
                hub(cx).save_settings();
                self.detected = None;
                self.translate(true, window, cx);
            }
            ListKind::Target => {
                let s = &mut hub_mut(cx).settings;
                s.target = code.to_string();
                s.note_recent(code);
                hub(cx).save_settings();
                cx.defer(|cx| hub::with_quick(cx, |v, window, cx| v.refresh_target(window, cx)));
                self.translate(true, window, cx);
            }
            ListKind::WriteLang => {
                hub_mut(cx).settings.write_lang = code.to_string();
                hub(cx).save_settings();
                self.rerun_write(window, cx);
            }
            ListKind::FileTarget => {
                self.file_target = code.to_string();
                hub_mut(cx).settings.note_recent(code);
                hub(cx).save_settings();
            }
            ListKind::ImageTarget => {
                self.image_target = code.to_string();
                hub_mut(cx).settings.note_recent(code);
                hub(cx).save_settings();
            }
            ListKind::Main => {
                hub_mut(cx).settings.main = code.to_string();
                hub(cx).save_settings();
                cx.defer(|cx| hub::with_quick(cx, |v, window, cx| v.refresh_target(window, cx)));
            }
            ListKind::Second => {
                hub_mut(cx).settings.second = code.to_string();
                hub(cx).save_settings();
                cx.defer(|cx| hub::with_quick(cx, |v, window, cx| v.refresh_target(window, cx)));
            }
        }
        self.refresh_lists(window, cx);
        cx.notify();
    }

    fn style_chosen(&mut self, is_style: bool, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        {
            let s = &mut hub_mut(cx).settings;
            // DeepL takes a style or a tone, not both.
            if is_style {
                s.write_style = code.to_string();
                s.write_tone = "default".into();
            } else {
                s.write_tone = code.to_string();
                s.write_style = "default".into();
            }
        }
        hub(cx).save_settings();
        self.refresh_lists(window, cx);
        self.rerun_write(window, cx);
    }

    // ------------------------------------------------------------ translator

    pub fn translate_text(&mut self, source: String, result: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open(0, window, cx);
        self.source.update(cx, |s, cx| s.set_value(source.clone(), window, cx));
        self.chars = source.chars().count();
        match result {
            Some(result) => {
                self.settle_translator(cx);
                self.show_result(&result, window, cx);
                let s = &hub(cx).settings;
                self.sent = Some((source, s.target.clone(), s.source.clone()));
            }
            None => self.translate(true, window, cx),
        }
    }

    fn show_result(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.result_text = text.to_string();
        self.result.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
    }

    /// A finished pair of text and result is put in place: whatever was still on its way, and
    /// whatever went wrong before, no longer belongs to it.
    fn settle_translator(&mut self, cx: &mut Context<Self>) {
        hub_mut(cx).cancel_request(Owner::Main);
        self.live_task = None;
        self.busy = false;
        self.error = None;
    }

    fn settle_writer(&mut self, cx: &mut Context<Self>) {
        hub_mut(cx).cancel_request(Owner::Write);
        self.write_busy = false;
        self.write_error = None;
    }

    fn source_edited(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.chars = text.chars().count();
        if text.trim().is_empty() {
            self.live_task = None;
            hub_mut(cx).cancel_request(Owner::Main);
            self.show_result("", window, cx);
            self.status.clear();
            self.error = None;
            self.busy = false;
            self.sent = None;
            self.detected = None;
            cx.notify();
            return;
        }
        // An answer still on its way belongs to the old text: drop it, so that it neither shows
        // next to the new text nor goes into the history with it.
        hub_mut(cx).cancel_request(Owner::Main);
        self.busy = false;
        self.sent = None;
        cx.notify();
        if !hub(cx).settings.live {
            return;
        }
        let delay = hub(cx).settings.live_delay_ms.min(LIVE_PAUSE_MS);
        self.live_task = Some(cx.spawn_in(window, async move |this: WeakEntity<MainView>, cx: &mut AsyncWindowContext| {
            cx.background_executor().timer(Duration::from_millis(delay)).await;
            let _ = this.update_in(cx, |this, window, cx| this.translate(false, window, cx));
        }));
    }

    /// `force`: translate even if this exact text was already sent (the owner asked explicitly).
    pub fn translate(&mut self, force: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.live_task = None;
        let text = self.source.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        let (choice, source) = {
            let s = &hub(cx).settings;
            (s.target.clone(), s.source.clone())
        };
        let key = (text.clone(), choice.clone(), source);
        if !force && self.sent.as_ref() == Some(&key) {
            return;
        }
        self.error = None;
        if !hub(cx).signed_in {
            hub_mut(cx).after_sign_in = Some(Owner::Main);
            self.error = Some((i18n::tr("problem.sign_in_main_body"), true));
            cx.notify();
            return;
        }
        self.sent = Some(key);
        let id = hub_mut(cx).new_request(Owner::Main);
        self.busy = true;
        self.status.clear();
        let job = hub(cx).translate_job(id, text, choice);
        hub::send(job, cx);
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn translated(&mut self, text: String, detected: Option<String>, target: String, millis: u64, formality_lost: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = false;
        self.show_result(&text, window, cx);
        let mut status = match &detected {
            Some(source) => format!("{} → {} · {}", lang::name(source), lang::name(&target), seconds(millis)),
            None => format!("→ {} · {}", lang::name(&target), seconds(millis)),
        };
        if formality_lost {
            status.push_str(&i18n::tr("tr.formality_free_note"));
        }
        self.status = status;
        self.detected = detected.clone();
        let source = self.source.read(cx).value().to_string();
        hub::remember("translate", &source, &text, &detected.unwrap_or_default(), &target, cx);
        cx.notify();
    }

    pub fn failed(&mut self, owner: Owner, message: &str, need_sign_in: bool, _: &mut Window, cx: &mut Context<Self>) {
        match owner {
            Owner::Main => {
                self.busy = false;
                self.status.clear();
                self.error = Some((message.to_string(), need_sign_in));
                self.sent = None;
            }
            Owner::Write => {
                self.write_busy = false;
                self.write_status.clear();
                self.write_error = Some((message.to_string(), need_sign_in));
            }
            Owner::Quick => {}
        }
        cx.notify();
    }

    fn swap_languages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (source, target) = {
            let s = &hub(cx).settings;
            (s.source.clone(), s.target.clone())
        };
        let new_source = if target == "auto" { "auto".to_string() } else { lang::base(&target) };
        let old_source = if source == "auto" { self.detected.clone() } else { Some(source) };
        let new_target = match old_source {
            Some(code) => hub(cx).targets().into_iter().find(|c| lang::base(c) == lang::base(&code)).unwrap_or_else(|| "auto".into()),
            None => "auto".into(),
        };
        {
            let s = &mut hub_mut(cx).settings;
            s.source = new_source;
            s.target = new_target;
        }
        hub(cx).save_settings();
        self.detected = None;
        let result = self.result_text.clone();
        if !result.is_empty() {
            self.source.update(cx, |s, cx| s.set_value(result.clone(), window, cx));
            self.chars = result.chars().count();
            self.show_result("", window, cx);
        }
        self.refresh_lists(window, cx);
        cx.defer(|cx| hub::with_quick(cx, |v, window, cx| v.refresh_target(window, cx)));
        self.translate(true, window, cx);
    }

    // ------------------------------------------------------------ DeepL Write

    pub fn write_text(&mut self, source: String, result: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.open(1, window, cx);
        self.write_input.update(cx, |s, cx| s.set_value(source.clone(), window, cx));
        self.write_mode = 1;
        match result {
            Some(result) => {
                self.settle_writer(cx);
                self.write_highlights = diff::changed_ranges(&source, &result);
                self.write_source = source;
                self.write_result = result;
                self.write_status.clear();
                cx.notify();
            }
            None => self.write_run(window, cx),
        }
    }

    fn rerun_write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.write_result.is_empty() {
            self.write_run(window, cx);
        }
        cx.defer(|cx| {
            hub::with_quick(cx, |v, window, cx| {
                if v.page == 1 && v.is_shown() {
                    v.run(window, cx);
                }
            })
        });
    }

    pub fn write_run(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.write_input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        self.write_error = None;
        if !hub(cx).signed_in {
            hub_mut(cx).after_sign_in = Some(Owner::Write);
            self.write_error = Some((i18n::tr("problem.sign_in_write_body"), true));
            cx.notify();
            return;
        }
        self.write_source = text.clone();
        let id = hub_mut(cx).new_request(Owner::Write);
        let mode = if self.write_mode == 0 { WriteMode::Correct } else { WriteMode::Rephrase };
        self.write_busy = true;
        self.write_status.clear();
        let job = hub(cx).write_job(id, mode, text);
        hub::send(job, cx);
        cx.notify();
    }

    pub fn written(&mut self, text: String, detected: Option<String>, millis: u64, _: &mut Window, cx: &mut Context<Self>) {
        self.write_busy = false;
        self.write_highlights = diff::changed_ranges(&self.write_source, &text);
        self.write_result = text.clone();
        let changed = diff::count_changed(&self.write_source, &text);
        let time = seconds(millis);
        let label = if changed == 0 {
            i18n::fmt1("write.no_errors", &time)
        } else {
            i18n::fmt2("write.changed_n", &time, &i18n::count_words(changed))
        };
        self.write_status = match detected.as_deref() {
            Some(code) => format!("{} · {label}", i18n::fmt1("write.detected", &lang::name(code))),
            None => label,
        };
        let kind = if self.write_mode == 0 { "correct" } else { "rephrase" };
        let code = detected.unwrap_or_default();
        let source = self.write_source.clone();
        hub::remember(kind, &source, &text, &code, &code, cx);
        cx.notify();
    }

    // ------------------------------------------------------------ files and images

    pub fn files_given(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        for path in files {
            if shell::is_document(&path) {
                let image = shell::is_image(&path);
                self.open(if image { 2 } else { 3 }, window, cx);
                self.translate_file(path, image, cx);
            } else {
                self.toast(&i18n::tr("toast.unsupported_file"), cx);
            }
        }
    }

    fn pick_file(&mut self, image: bool, window: &mut Window, cx: &mut Context<Self>) {
        let kind = if image { Pick::Image } else { Pick::Document };
        platform::pick_in(kind, self.hwnd, self, window, cx, |this, path, window, cx| this.files_given(vec![path], window, cx));
    }

    fn translate_file(&mut self, path: PathBuf, image: bool, cx: &mut Context<Self>) {
        if !hub(cx).signed_in {
            self.toast(&i18n::tr("toast.sign_in_first"), cx);
            self.section = 5;
            self.page = SETTINGS_PAGE;
            return;
        }
        // Pictures are read by Windows and translated as text, so DeepL's 3 MB limit for images does
        // not apply; the translation of a picture or a text file is saved as a .txt file.
        let target = if image { self.image_target.clone() } else { self.file_target.clone() };
        let settings = hub(cx).settings.clone();
        let as_text = image || shell::is_text_file(&path);
        let suggested = if as_text { worker::output_path(&path.with_extension("txt"), &target, None) } else { worker::output_path(&path, &target, None) };
        let save = match settings.download.as_str() {
            "folder" if !settings.download_folder.is_empty() => Save::Folder(PathBuf::from(&settings.download_folder)),
            "ask" => {
                platform::pick(Pick::Save(suggested), self.hwnd, self, cx, move |this, file, cx| {
                    this.start_file(path, image, target, Save::Exact(file), cx)
                });
                return;
            }
            _ => Save::Beside,
        };
        self.start_file(path, image, target, save, cx);
    }

    fn start_file(&mut self, path: PathBuf, image: bool, target: String, save: Save, cx: &mut Context<Self>) {
        let settings = hub(cx).settings.clone();
        let id = hub_mut(cx).next_id();
        self.files.insert(0, FileJob { id, path: path.clone(), target: target.clone(), state: DocState::Uploading, image, text: None, added: std::time::Instant::now() });
        hub::send(Job::Document { id, path, target, formality: settings.formality, save }, cx);
        cx.notify();
    }

    pub fn document(&mut self, id: u64, state: DocState, window: &mut Window, cx: &mut Context<Self>) {
        let done = matches!(state, DocState::Done { .. });
        let failed = matches!(state, DocState::Failed(_));
        let mut image = false;
        // A file takes a while; if the owner went elsewhere meanwhile, Windows tells them.
        if (done || failed) && !window.is_window_active() {
            let source = self.files.iter().find(|f| f.id == id).map(|f| f.path.clone());
            let name = source.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            match &state {
                DocState::Done { path } => {
                    let shown = path.display().to_string();
                    hub::notify(
                        &format!("file-{id}"),
                        i18n::tr("notify.file_done"),
                        name,
                        vec![(format!("open:{shown}"), i18n::tr("btn.open")), (format!("reveal:{shown}"), i18n::tr("btn.show_in_folder"))],
                        cx,
                    );
                }
                DocState::Failed(reason) => hub::notify(&format!("file-{id}"), i18n::tr("notify.file_failed"), format!("{name}\n{reason}"), vec![], cx),
                _ => {}
            }
        }
        if let Some(job) = self.files.iter_mut().find(|f| f.id == id) {
            job.state = state;
            image = job.image;
        }
        if done {
            if image {
                // DeepL's own translation of a picture is a picture; DeepL Rust's is the text under it in the list.
                self.preview = self.files.iter().find(|f| f.id == id).map(|f| match &f.state {
                    DocState::Done { path } if shell::is_image(path) => path.clone(),
                    _ => f.path.clone(),
                });
                self.toast(&i18n::tr("toast.image_done"), cx);
            } else {
                self.toast(&i18n::tr("toast.file_done"), cx);
            }
        } else if failed {
            self.toast(&i18n::tr(if image { "toast.image_failed" } else { "toast.file_failed" }), cx);
        }
        cx.notify();
    }

    /// A picture Windows could not read goes to DeepL's own image translation, which spends the
    /// plan's file allowance; only on the owner's press.
    fn send_to_deepl(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some((path, target)) = self.files.iter().find(|f| f.id == id).map(|f| (f.path.clone(), f.target.clone())) else {
            return;
        };
        let settings = hub(cx).settings.clone();
        let save = match settings.download.as_str() {
            "folder" if !settings.download_folder.is_empty() => Save::Folder(PathBuf::from(&settings.download_folder)),
            "ask" => {
                let suggested = worker::output_path(&path, &target, None);
                platform::pick(Pick::Save(suggested), self.hwnd, self, cx, move |this, file, cx| {
                    this.send_file_to_deepl(id, path, target, Save::Exact(file), cx)
                });
                return;
            }
            _ => Save::Beside,
        };
        self.send_file_to_deepl(id, path, target, save, cx);
    }

    fn send_file_to_deepl(&mut self, id: u64, path: PathBuf, target: String, save: Save, cx: &mut Context<Self>) {
        let settings = hub(cx).settings.clone();
        if let Some(job) = self.files.iter_mut().find(|f| f.id == id) {
            job.state = DocState::Uploading;
        }
        hub::send(Job::DocumentByDeepl { id, path, target, formality: settings.formality, save }, cx);
        cx.notify();
    }

    /// The text read from a picture or a text file and its translation, before the file is done.
    pub fn file_text(&mut self, id: u64, source: String, text: String, cx: &mut Context<Self>) {
        if let Some(job) = self.files.iter_mut().find(|f| f.id == id) {
            job.text = Some((source, text));
        }
        cx.notify();
    }

    // ------------------------------------------------------------ history

    fn open_history(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = hub(cx).history.get(id).cloned() else { return };
        if entry.kind == "translate" {
            self.page = 0;
            self.settle_translator(cx);
            self.source.update(cx, |s, cx| s.set_value(entry.source.clone(), window, cx));
            self.chars = entry.source.chars().count();
            self.show_result(&entry.result.clone(), window, cx);
            self.status = i18n::fmt2("history.from_history_pair", &lang::name(&entry.from), &lang::name(&entry.to));
            // The entry's own source language, so that swapping turns this very pair around.
            self.detected = (!entry.from.is_empty()).then(|| entry.from.clone());
            let s = &hub(cx).settings;
            self.sent = Some((entry.source, s.target.clone(), s.source.clone()));
        } else {
            self.page = 1;
            self.settle_writer(cx);
            self.write_input.update(cx, |s, cx| s.set_value(entry.source.clone(), window, cx));
            self.write_highlights = diff::changed_ranges(&entry.source, &entry.result);
            self.write_source = entry.source;
            self.write_result = entry.result;
            self.write_status = i18n::tr("history.from_history");
            self.write_mode = if entry.kind == "correct" { 0 } else { 1 };
        }
        cx.notify();
    }

    // ------------------------------------------------------------ settings

    fn changed(&mut self, cx: &mut Context<Self>) {
        hub(cx).save_settings();
        hub::push_hook_config(cx);
        cx.notify();
    }

    fn add_blocked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.blocked_input.read(cx).value().trim().to_lowercase();
        if name.is_empty() {
            return;
        }
        let name = if name.ends_with(".exe") { name } else { format!("{name}.exe") };
        let list = &mut hub_mut(cx).settings.blocked_apps;
        if !list.contains(&name) {
            list.push(name);
        }
        self.blocked_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.changed(cx);
    }

    /// Ctrl+Enter translates or improves at once, without waiting for the pause after typing.
    fn run_now(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &event.keystroke.modifiers;
        if self.recording.is_some() || event.keystroke.key != "enter" || !(m.control || m.platform) || m.alt || m.shift {
            return;
        }
        match self.page {
            0 => self.translate(true, window, cx),
            1 => self.write_run(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.quit_ask && event.keystroke.key == "escape" {
            self.quit_ask = false;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let Some(slot) = self.recording else { return };
        if event.keystroke.key == "escape" {
            self.recording = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        // Modifiers alone produce no usable key yet: keep waiting.
        let Some(hotkey) = hotkey_of(&event.keystroke) else { return };
        cx.stop_propagation();
        {
            let s = &mut hub_mut(cx).settings;
            *slot_of(s, slot) = Some(hotkey);
        }
        self.recording = None;
        self.changed(cx);
        self.toast(&i18n::fmt1("toast.hotkey_saved", &hotkey.label()), cx);
    }

    // ------------------------------------------------------------ self-test

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn test_fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = "The meeting was moved to Monday morning. Please send me the report before Friday.";
        self.source.update(cx, |s, cx| s.set_value(source, window, cx));
        self.chars = source.chars().count();
        self.show_result("Das Treffen wurde auf Montagmorgen verschoben. Bitte senden Sie mir den Bericht vor Freitag.", window, cx);
        self.status = format!("{} → {} · {}", lang::name("EN"), lang::name("DE"), seconds(410));
        self.detected = Some("EN".into());
        let before = "Their going to the office tomorow, but they has not sent the report yet.";
        self.write_input.update(cx, |s, cx| s.set_value(before, window, cx));
        self.write_source = before.into();
        self.write_result = "They're going to the office tomorrow, but they haven't sent the report yet.".into();
        self.write_highlights = diff::changed_ranges(&self.write_source, &self.write_result);
        self.write_status = format!("{} · {}", i18n::fmt1("write.detected", &lang::name("EN-US")), i18n::fmt2("write.changed_n", &seconds(620), &i18n::count_words(4)));
        self.files = vec![
            FileJob { id: 9001, path: "C:\\Documents\\Supply_Agreement.docx".into(), target: "DE".into(), state: DocState::Done { path: "C:\\Documents\\Supply_Agreement (DE).docx".into() }, image: false, text: None, added: std::time::Instant::now() },
            FileJob { id: 9002, path: "C:\\Documents\\Presentation_Q4.pptx".into(), target: "FR".into(), state: DocState::Working { label: i18n::tr("status.translating"), seconds_left: Some(12) }, image: false, text: None, added: std::time::Instant::now() },
        ];
        cx.notify();
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn test_page(&mut self, page: usize, section: usize, cx: &mut Context<Self>) {
        self.page = page;
        self.section = section;
        self.section_shown();
        cx.notify();
    }

    /// The page and the settings section in view, for the self-test's clicks.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn test_where(&self) -> (usize, usize) {
        (self.page, self.section)
    }

    // ------------------------------------------------------------ drawing
    //
    // DeepL's main window as its own window draws it (measured on DeepL 26.11.1): a 45 px title bar
    // on Background.App with the tabs (32 high, DeepL's tab style), a 1 px line, then the
    // translator's page: a 60 px language bar with the languages in the middle and the swap square
    // between them, a line, two halves split by a 1 px line, and the tool bar at the bottom.

    /// The page in view has its own «Войти» (an error that needs sign-in, or the account section).
    fn page_asks_sign_in(&self) -> bool {
        match self.page {
            0 => matches!(self.error, Some((_, true))),
            1 => matches!(self.write_error, Some((_, true))),
            SETTINGS_PAGE => self.section == ACCOUNT_SECTION,
            _ => false,
        }
    }

    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let signed_in = hub(cx).signed_in;
        let tabs: Vec<_> = pages()
            .into_iter()
            .enumerate()
            .map(|(i, (icon, label))| {
                tab(ElementId::NamedInteger("main-tab".into(), i as u64), &label, icon, self.page == i, 30., TabType::Title, p)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open(i, window, cx)))
            })
            .collect();
        let menu_tip = i18n::tr("menu.tooltip");
        let settings_tip = i18n::tr("menu.settings");
        let account_tip = i18n::tr("menu.account");
        TitleBar::new().h(px(48.)).pl(px(platform::TITLE_BAR_START)).child(
            h_flex()
                .h_full()
                .w_full()
                .gap(px(4.))
                .items_center()
                .child(div().occlude().child(icon_button("main-menu", "menu", menu_tip).dropdown_menu(main_menu)))
                .child(img("app/logo.png").size(px(22.)).rounded(px(5.)).mx(px(4.)))
                .child(
                    h_flex()
                        .occlude()
                        .flex_none()
                        .p(px(3.))
                        .gap(px(2.))
                        .rounded(px(10.))
                        .bg(p.window)
                        .border_1()
                        .border_color(p.border)
                        .children(tabs),
                )
                .child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
                .when(signed_in, |this| {
                    this.child(icon_button("main-settings", "settings", settings_tip).occlude().on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open(SETTINGS_PAGE, window, cx))))
                        .child(div().w(px(6.)))
                        .child(
                            div()
                                .id("avatar")
                                .occlude()
                                .size(px(32.))
                                .flex_none()
                                .rounded_full()
                                .bg(p.accent)
                                .hover(|s| s.bg(p.accent_hover))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(ico("user").size(px(18.)).text_color(p.on_accent))
                                .tooltip(move |window, cx| Tooltip::new(account_tip.clone()).build(window, cx))
                                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_settings(ACCOUNT_SECTION, window, cx))),
                        )
                        .child(div().w(px(8.)))
                })
                .when(!signed_in && !self.page_asks_sign_in(), |this| {
                    this.child(button("sign-in", i18n::tr("btn.sign_in")).primary().occlude().on_click(cx.listener(|_, _: &ClickEvent, _, cx| hub::start_sign_in(cx)))).child(div().w(px(8.)))
                }),
        )
    }

    fn lang_select(&self, state: &Entity<LangSelect>, right: bool, width: f32) -> Select<LangDelegate> {
        Select::new(state)
            .appearance(false)
            .w(px(width))
            .h(px(40.))
            .px(px(10.))
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .when(right, |s| s.text_right())
            .menu_width(px(300.))
            .menu_max_h(px(450.))
            .search_placeholder(i18n::tr("lang.search"))
            .highlight_matches(true)
    }

    /// The 56 px band with the languages in the middle, a line under it.
    fn lang_bar(&self, center: impl IntoElement, right: Option<AnyElement>, cx: &App) -> impl IntoElement {
        let p = pal(cx);
        v_flex()
            .w_full()
            .flex_none()
            .child(
                h_flex()
                    .w_full()
                    .h(px(56.))
                    .px(px(16.))
                    .child(div().flex_1())
                    .child(center)
                    .child(h_flex().flex_1().justify_end().children(right)),
            )
            .child(hline(p))
    }

    fn swap_square(&self, enabled: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let tip = i18n::tr("lang.swap");
        div()
            .id("swap")
            .size(px(36.))
            .flex_none()
            .rounded(px(8.))
            .bg(p.swap)
            .flex()
            .items_center()
            .justify_center()
            .child(ico("swap").size(px(20.)).text_color(if enabled { p.text } else { p.disabled_text }))
            .when(enabled, |this| {
                this.hover(|s| s.bg(p.ghost_hover))
                    .active(|s| s.bg(p.ghost_pressed))
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.swap_languages(window, cx)))
            })
    }

    /// Two halves split by a 1 px line.
    fn halves(&self, left: impl IntoElement, right: impl IntoElement, cx: &App) -> impl IntoElement {
        let p = pal(cx);
        h_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(div().relative().flex_1().min_w_0().h_full().child(left))
            .child(vline(p))
            .child(div().relative().flex_1().min_w_0().h_full().child(right))
    }

    /// The tool bar along the bottom of DeepL's translator.
    fn tool_bar(&self, left: impl IntoElement, right: impl IntoElement, cx: &App) -> impl IntoElement {
        let p = pal(cx);
        h_flex().w_full().flex_none().h(px(46.)).px(px(16.)).gap(px(8.)).bg(p.bar).child(h_flex().flex_1().min_w_0().child(left)).child(right)
    }

    fn translator(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let empty = self.chars == 0;
        let center = h_flex()
            .gap(px(12.))
            .child(self.lang_select(&self.source_lang, true, 250.))
            .child(self.swap_square(true, cx))
            .child(self.lang_select(&self.target_lang, false, 250.));

        let left = div()
            .size_full()
            .child(
                div()
                    .size_full()
                    .pt(px(TEXTAREA_TOP))
                    .px(px(TEXTAREA_SIDE))
                    .pb(px(6.))
                    .child(Textarea::new(&self.source).appearance(false).h_full().text_size(px(20.)).line_height(px(30.))),
            )
            .when(empty, |this| {
                // DeepL's hint under the placeholder and its drop box for whole files.
                this.child(
                    h_flex()
                        .absolute()
                        .top(px(70.))
                        .left(px(32.))
                        .gap(px(6.))
                        .text_size(px(16.))
                        .text_color(p.placeholder)
                        .child(i18n::tr("tr.hint_or_press"))
                        .child(webkey(platform::COPY_MODIFIER, p))
                        .child("+")
                        .child(webkey("C", p))
                        .child("+")
                        .child(webkey("C", p)),
                )
                .child(
                    h_flex().absolute().left_0().right_0().bottom(px(48.)).justify_center().child(
                        v_flex()
                            .id("drop-box")
                            .px(px(32.))
                            .py(px(22.))
                            .gap(px(14.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.dropbox)
                            .items_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(p.basic_hover))
                            .child(badges(&[("docx", 0x2b7cd3), ("pptx", 0xd35230), ("pdf", 0xe5533d), ("xlsx", 0x1e7e45), ("txt", 0x6f6f6f), ("html", 0x6f6f6f)], 6.))
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .text_size(px(16.))
                                    .text_color(p.muted)
                                    .child(i18n::tr("tr.drop_to_translate_1"))
                                    .child(div().font_weight(FontWeight::BOLD).child(i18n::tr("tr.drop_to_translate_2")))
                                    .child(i18n::tr("tr.drop_to_translate_3")),
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_file(false, window, cx))),
                    ),
                )
            });

        let right: AnyElement = if let Some((message, sign_in)) = &self.error {
            problem(&i18n::tr(if *sign_in { "problem.need_sign_in" } else { "problem.translate_failed" }), message, p, !*sign_in)
                .child(h_flex().pt(px(8.)).child(if *sign_in {
                    button("tr-sign-in", i18n::tr("btn.sign_in")).primary().on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        hub_mut(cx).after_sign_in = Some(Owner::Main);
                        hub::start_sign_in(cx);
                    }))
                } else {
                    button("tr-retry", i18n::tr("btn.retry")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.translate(true, window, cx)))
                }))
                .with_animation("tr-problem", Animation::new(ENTER).with_easing(ease_enter), |el, d| el.opacity(d))
                .into_any_element()
        } else if self.result_text.is_empty() && !self.busy {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .child(div().text_size(px(16.)).text_color(p.muted).child(i18n::tr("tr.faster_title")))
                .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("tr.faster_sub")))
                .into_any_element()
        } else {
            answer_area(
                div()
                    .size_full()
                    .pt(px(TEXTAREA_TOP))
                    .px(px(TEXTAREA_SIDE))
                    .pb(px(6.))
                    .child(Textarea::new(&self.result).appearance(false).readonly(true).h_full().text_size(px(20.)).line_height(px(30.))),
                self.busy, &self.answer_flip, p)
            .into_any_element()
        };

        let status = match (&self.detected, hub(cx).settings.source.as_str()) {
            _ if !self.status.is_empty() => self.status.clone(),
            (Some(code), "auto") => i18n::fmt1("lang.detected", &lang::name(code)),
            _ => String::new(),
        };
        let over = self.chars > CHAR_LIMIT;
        let formalities = formality_items();
        let formality_label = {
            let current = hub(cx).settings.formality.clone();
            match formalities.iter().find(|(c, _)| *c == current) {
                Some((_, label)) if current != "default" => label.clone(),
                _ => i18n::tr("tr.formality"),
            }
        };
        v_flex()
            .size_full()
            .child(self.lang_bar(center, None, cx))
            .child(self.halves(left, right, cx))
            .child(self.tool_bar(
                h_flex()
                    .w_full()
                    .gap(px(16.))
                    .text_size(px(14.))
                    .child(div().flex_none().text_color(if over { p.danger } else { p.muted }).child(format!("{} / {}", self.chars, CHAR_LIMIT)))
                    .child(div().flex_1().min_w_0().truncate().text_color(p.muted).child(status)),
                h_flex()
                    .gap(px(4.))
                    .child(
                        button("tr-formality", formality_label)
                            .ghost()
                            .tooltip(i18n::tr("tr.formality"))
                            .dropdown_menu(|menu, _, cx| {
                                let current = hub(cx).settings.formality.clone();
                                let mut menu = menu.min_w(px(240.));
                                for (code, label) in formality_items() {
                                    menu = menu.item(PopupMenuItem::new(label).checked(current == code).on_click(move |_, _, cx| {
                                        cx.defer(move |cx| hub::with_main(cx, move |v, window, cx| v.set_formality(code, window, cx)));
                                    }));
                                }
                                menu
                            }),
                    )
                    .child(tool_icon("tr-clear", "close", i18n::tr("btn.clear")).disabled(empty).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.source.update(cx, |s, cx| s.set_value("", window, cx));
                        this.source_edited(String::new(), window, cx);
                    })))
                    .child(tool_icon("tr-copy", if self.copied { "check" } else { "copy" }, i18n::tr("btn.copy_translation")).disabled(self.result_text.is_empty()).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let text = this.result_text.clone();
                        if hub(cx).copy(&text) {
                            this.toast(&i18n::tr("toast.copied"), cx);
                            this.flash_copied(cx);
                        }
                    }))),
                cx,
            ))
    }

    fn writer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let style_ok = { let l = hub(cx).settings.write_lang.clone(); l == "auto" || lang::STYLE_LANGUAGES.contains(&l.as_str()) };
        let empty = self.write_input.read(cx).value().is_empty();
        let center = h_flex().gap(px(12.)).child(self.lang_select(&self.write_lang, true, 250.)).child(self.swap_square(false, cx));
        let mode_defs = [(i18n::tr("write.correct"), "spell"), (i18n::tr("write.improve"), "sparkle")];
        let modes = h_flex().gap(px(4.)).children(mode_defs.into_iter().enumerate().map(|(i, (label, icon))| {
            tab(ElementId::NamedInteger("w-mode".into(), i as u64), &label, icon, self.write_mode == i, 32., TabType::Ui, p).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.write_mode = i;
                this.write_run(window, cx);
            }))
        }));

        let left = div()
            .size_full()
            .child(
                div()
                    .size_full()
                    .pt(px(TEXTAREA_TOP))
                    .px(px(TEXTAREA_SIDE))
                    .pb(px(6.))
                    .child(Textarea::new(&self.write_input).appearance(false).h_full().text_size(px(20.)).line_height(px(30.))),
            )
            .when(empty, |this| {
                this.child(
                    div()
                        .absolute()
                        .top(px(100.))
                        .left(px(32.))
                        .right(px(32.))
                        .text_size(px(16.))
                        .line_height(px(24.))
                        .text_color(p.placeholder)
                        .child(i18n::tr("write.hint")),
                )
            });

        let highlight = HighlightStyle { color: Some(p.change), background_color: Some(p.change_soft), ..Default::default() };
        let right: AnyElement = if let Some((message, sign_in)) = &self.write_error {
            problem(&i18n::tr(if *sign_in { "problem.need_sign_in" } else { "problem.write_failed" }), message, p, !*sign_in)
                .child(h_flex().pt(px(8.)).child(if *sign_in {
                    button("w-sign-in", i18n::tr("btn.sign_in")).primary().on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        hub_mut(cx).after_sign_in = Some(Owner::Write);
                        hub::start_sign_in(cx);
                    }))
                } else {
                    button("w-retry", i18n::tr("btn.retry")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.write_run(window, cx)))
                }))
                .with_animation("w-problem", Animation::new(ENTER).with_easing(ease_enter), |el, d| el.opacity(d))
                .into_any_element()
        } else if self.write_result.is_empty() && !self.write_busy {
            div().into_any_element()
        } else {
            let runs: Vec<_> = self.write_highlights.iter().cloned().map(|r| (r, highlight)).collect();
            answer_area(
                div()
                    .id("w-result")
                    .size_full()
                    .overflow_y_scroll()
                    .pt(px(26.))
                    .px(px(32.))
                    .pb(px(16.))
                    .text_size(px(20.))
                    .line_height(px(30.))
                    .text_color(p.text)
                    .child(StyledText::new(self.write_result.clone()).with_highlights(runs)),
                self.write_busy, &self.write_flip, p)
            .into_any_element()
        };

        let style_select = |state: &Entity<ChoiceSelect>, prefix: String| {
            div().w(px(195.)).flex_none().child(
                Select::new(state).appearance(false).w_full().h(px(36.)).px(px(10.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).title_prefix(prefix).menu_width(px(220.))
            )
        };
        v_flex()
            .size_full()
            .child(self.lang_bar(center, Some(modes.into_any_element()), cx))
            .child(self.halves(left, right, cx))
            .child(self.tool_bar(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .when(style_ok && self.write_mode == 1, |this| {
                        this.child(style_select(&self.write_style, i18n::tr("write.style_prefix")))
                            .child(style_select(&self.write_tone, i18n::tr("write.tone_prefix")))
                    })
                    .child(div().flex_1().min_w_0().truncate().text_size(px(14.)).text_color(p.muted).child(self.write_status.clone())),
                h_flex()
                    .gap(px(4.))
                    .child(tool_icon("w-use", "replace", i18n::tr("write.use_improved")).disabled(self.write_result.is_empty()).on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        let text = this.write_result.clone();
                        this.write_input.update(cx, |s, cx| s.set_value(text.clone(), window, cx));
                        this.write_source = text;
                        this.write_highlights = diff::changed_ranges(&this.write_source, &this.write_result);
                        cx.notify();
                    })))
                    .child(tool_icon("w-copy", if self.write_copied { "check" } else { "copy" }, i18n::tr("btn.copy")).disabled(self.write_result.is_empty()).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let text = this.write_result.clone();
                        if hub(cx).copy(&text) {
                            this.toast(&i18n::tr("toast.copied"), cx);
                            this.flash_write_copied(cx);
                        }
                    })))
                    .child(div().w(px(8.)))
                    .child(button("w-run", i18n::tr("write.improve")).primary().icon(ico("write")).disabled(empty).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.write_run(window, cx)))),
                cx,
            ))
    }

    fn job_list(&self, image: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let rows: Vec<AnyElement> = self
            .files
            .iter()
            .filter(|f| f.image == image)
            .map(|f| {
                let (label, working, done, failed) = match &f.state {
                    DocState::Uploading => (i18n::tr("files.uploading"), true, false, false),
                    DocState::Working { label, seconds_left } => (
                        match seconds_left {
                            Some(s) if *s > 0 => i18n::fmt2("files.eta", label, &s.to_string()),
                            _ => format!("{label}…"),
                        },
                        true,
                        false,
                        false,
                    ),
                    DocState::Downloading => (i18n::tr("files.downloading"), true, false, false),
                    DocState::Done { path } => (i18n::fmt1("files.done", path.file_name().and_then(|n| n.to_str()).unwrap_or("")), false, true, false),
                    DocState::Failed(message) => (message.clone(), false, false, true),
                };
                let id = f.id;
                let name = f.path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let by_deepl_tip = i18n::tr("files.by_deepl_tip");
                let no_text_msg = worker::no_text_in_picture();
                // A picture or a text file translated as text shows its translation right here.
                let translated = f.text.clone().filter(|_| done).map(|(source, text)| {
                    let copied = text.clone();
                    v_flex()
                        .w_full()
                        .gap(px(8.))
                        .pt(px(10.))
                        .child(hline(p))
                        .child(
                            div()
                                .id(ElementId::NamedInteger("file-text".into(), id))
                                .max_h(px(240.))
                                .overflow_y_scroll()
                                .text_size(px(16.))
                                .line_height(px(24.))
                                .text_color(p.text)
                                .child(text.clone()),
                        )
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .child(button(ElementId::NamedInteger("file-copy".into(), id), i18n::tr("btn.copy_translation")).icon(ico("copy")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    if hub(cx).copy(&copied) {
                                        this.toast(&i18n::tr("toast.copied"), cx);
                                    }
                                })))
                                .child(button(ElementId::NamedInteger("file-edit".into(), id), i18n::tr("btn.open_in_translator")).icon(ico("app-edit")).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.translate_text(source.clone(), Some(text.clone()), window, cx);
                                }))),
                        )
                });
                let row = v_flex()
                    .w_full()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(
                        h_flex()
                            .w_full()
                            .gap(px(12.))
                            .child(ico(if image { "photo" } else { "file" }).size(px(20.)).text_color(p.muted))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.))
                                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).truncate().child(name))
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .text_color(if failed { p.danger } else if done { p.success } else { p.muted })
                                            .child(format!("{} · {label}", lang::name(&f.target))),
                                    ),
                            )
                            .when(working, |this| this.child(Spinner::new().with_size(px(18.)).color(p.accent)))
                            .when(matches!(&f.state, DocState::Failed(m) if *m == no_text_msg), |this| {
                                this.child(
                                    button(ElementId::NamedInteger("by-deepl".into(), id), i18n::tr("files.by_deepl"))
                                        .tooltip(by_deepl_tip.clone())
                                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.send_to_deepl(id, cx))),
                                )
                            })
                            .when(done, |this| {
                                this.child(button(ElementId::NamedInteger("open".into(), id), i18n::tr("btn.open")).icon(ico("open")).on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.file_action(id, false))))
                                    .child(tool_icon(ElementId::NamedInteger("folder".into(), id), "folder", i18n::tr("btn.show_in_folder")).on_click(cx.listener(move |this, _: &ClickEvent, _, _| this.file_action(id, true))))
                            }),
                    )
                    .children(translated);
                new_row(row, f.added, id)
            })
            .collect();
        v_flex().w_full().gap(px(8.)).children(rows)
    }

    fn file_langs(&self, image: bool, cx: &App) -> impl IntoElement {
        let p = pal(cx);
        h_flex()
            .gap(px(12.))
            .child(div().px(px(10.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("lang.detect")))
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(p.placeholder).child("→"))
            .child(self.lang_select(if image { &self.image_lang } else { &self.file_lang }, false, 250.))
    }

    fn images_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let langs = self.file_langs(true, cx);
        v_flex()
            .size_full()
            .child(v_flex().w_full().flex_none().child(h_flex().w_full().h(px(56.)).px(px(16.)).child(langs)).child(hline(p)))
            .child(
                v_flex()
                    .id("images-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(24.))
                    .gap(px(16.))
                    .child(
                        v_flex()
                            .id("drop-image")
                            .w_full()
                            .flex_none()
                            .h(px(400.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.dropbox)
                            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(p.active))
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.files_given(paths.paths().to_vec(), window, cx)))
                            .items_center()
                            .justify_center()
                            .gap(px(14.))
                            .child(ico("photo").size(px(44.)).text_color(p.text))
                            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("images.drop")))
                            .child(div().w(px(270.)).h(px(1.)).bg(p.line))
                            .child(button("upload-image", i18n::tr("images.upload")).primary().w(px(312.)).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_file(true, window, cx))))
                            .child(button("capture-screen", i18n::tr("images.capture")).icon(ico("scan")).w(px(312.)).on_click(cx.listener(|_, _: &ClickEvent, _, cx| hub::screen_capture(cx))))
                            .child(div().text_size(px(14.)).text_color(p.muted).child(i18n::tr("images.formats"))),
                    )
                    .when_some(self.preview.clone(), |this, path| {
                        this.child(rise(
                            div()
                                .flex()
                                .flex_none()
                                .justify_center()
                                .p(px(8.))
                                .rounded(px(10.))
                                .border_1()
                                .border_color(p.line)
                                .child(img(path).max_h(px(320.)).object_fit(ObjectFit::Contain)),
                            "image-preview",
                            6.,
                        ))
                    })
                    .child(self.job_list(true, cx)),
            )
    }

    fn files_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let center = self.file_langs(false, cx);
        let (fill, fill_hover, ink) = if p.dark { (rgb(0xffffff).into(), rgb(0xe5e5e5).into(), rgb(0x141416).into()) } else { (p.accent, p.accent_hover, gpui_kit::white()) };
        let pick: Hsla = fill;
        v_flex()
            .size_full()
            .child(self.lang_bar(center, None, cx))
            .child(
                v_flex()
                    .id("files-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(24.))
                    .gap(px(20.))
                    .child(
                        v_flex()
                            .id("drop-file")
                            .w_full()
                            .flex_none()
                            .h(px(330.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.dropbox)
                            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(p.active))
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.files_given(paths.paths().to_vec(), window, cx)))
                            .items_center()
                            .justify_center()
                            .gap(px(18.))
                            .child(badges(&[("pdf", 0xe5533d), ("docx", 0x2b7cd3), ("pptx", 0xd35230), ("xlsx", 0x1e7e45), ("txt", 0x6f6f6f)], 10.))
                            .child(div().text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("files.drop")))
                            .child(
                                div()
                                    .id("pick-file")
                                    .h(px(46.))
                                    .px(px(20.))
                                    .flex()
                                    .items_center()
                                    .rounded(px(8.))
                                    .bg(pick)
                                    .hover(move |s| s.bg(fill_hover))
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(ink)
                                    .child(i18n::tr("files.browse"))
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.pick_file(false, window, cx))),
                            )
                            .child(div().text_size(px(14.)).text_color(p.muted).child(i18n::tr("files.formats"))),
                    )
                    .child(self.job_list(false, cx)),
            )
    }

    fn file_action(&self, id: u64, folder: bool) {
        let path = self.files.iter().find(|f| f.id == id).and_then(|f| match &f.state {
            DocState::Done { path } => Some(path.clone()),
            _ => None,
        });
        if let Some(path) = path {
            if folder {
                shell::show_in_folder(&path);
            } else {
                shell::open_path(&path);
            }
        }
    }

    fn clear_history(&self, id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let (gone, kept) = {
            let entries = hub(cx).history.entries();
            let kept = entries.iter().filter(|e| e.starred).count();
            (entries.len() - kept, kept)
        };
        if !self.clear_armed || gone == 0 {
            return button(id, i18n::tr("btn.clear"))
                .icon(ico("trash"))
                .disabled(gone == 0)
                .tooltip(i18n::tr(if kept > 0 { "history.keep_starred_tip" } else { "history.clear_all_tip" }))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.clear_armed = true;
                    cx.notify();
                }))
                .into_any_element();
        }
        let what = i18n::fmt1("history.delete_n", &gone.to_string());
        let done = if kept > 0 { i18n::fmt1("history.cleared_kept", &kept.to_string()) } else { i18n::tr("history.cleared") };
        h_flex()
            .gap(px(8.))
            .child(button("clear-cancel", i18n::tr("btn.cancel")).ghost().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.clear_armed = false;
                cx.notify();
            })))
            .child(button("clear-sure", what).danger().icon(ico("trash")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.clear_armed = false;
                hub_mut(cx).history.clear();
                hub::history_changed(cx);
                hub::flush_history(cx);
                this.toast(&done, cx);
            })))
            .into_any_element()
    }

    fn history_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let now = util::now();
        let (total, enabled, entries) = {
            let h = hub(cx);
            let saved_only = self.saved_only;
            (h.history.entries().len(), h.settings.history, h.history.search(&self.history_query).into_iter().filter(|e| !saved_only || e.starred).cloned().collect::<Vec<_>>())
        };
        let saved_total = hub(cx).history.entries().iter().filter(|e| e.starred).count();
        let shown = entries.len();
        let star_remove_tip = i18n::tr("history.star_remove");
        let star_add_tip = i18n::tr("history.star_add");
        let copy_tip = i18n::tr("btn.copy_result");
        let del_tip = i18n::tr("history.delete");
        let rows = entries.into_iter().map(|e| {
            let id = e.id;
            let result_copy = e.result.clone();
            let langs = match e.kind.as_str() {
                "correct" => i18n::tr("history.kind_correct"),
                "rephrase" => i18n::tr("history.kind_rephrase"),
                _ => format!("{} → {}", if e.from.is_empty() { "?".to_string() } else { lang::name(&e.from) }, lang::name(&e.to)),
            };
            let meta = format!(
                "{langs} · {} · {}",
                util::ago(e.time, now),
                i18n::fmt1("history.chars", &e.source.chars().count().to_string()),
            );
            v_flex()
                .id(ElementId::NamedInteger("history".into(), id))
                .w_full()
                .gap(px(6.))
                .px(px(18.))
                .py(px(14.))
                .rounded(px(10.))
                .border_1()
                .border_color(p.border)
                .bg(p.surface)
                .hover(|s| s.bg(p.basic_hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open_history(id, window, cx)))
                .child(
                    h_flex()
                        .gap(px(4.))
                        .child(div().flex_1().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(p.muted).child(meta))
                        .child(
                            tool_icon(ElementId::NamedInteger("hcopy".into(), id), "copy", copy_tip.clone())
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    if hub(cx).copy(&result_copy) {
                                        this.toast(&i18n::tr("toast.copied"), cx);
                                    }
                                })),
                        )
                        .child(
                            tool_icon(ElementId::NamedInteger("star".into(), id), if e.starred { "star-filled" } else { "star" }, if e.starred { star_remove_tip.clone() } else { star_add_tip.clone() })
                                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    hub_mut(cx).history.toggle_star(id);
                                    hub::history_changed(cx);
                                    cx.notify();
                                })),
                        )
                        .child(tool_icon(ElementId::NamedInteger("del".into(), id), "trash", del_tip.clone()).on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            hub_mut(cx).history.remove(id);
                            hub::history_changed(cx);
                            cx.notify();
                        }))),
                )
                .child(div().text_size(px(15.)).line_height(px(22.)).font_weight(FontWeight::MEDIUM).text_color(p.text).child(snippet(&e.source, 220)))
                .child(div().text_size(px(15.)).line_height(px(22.)).text_color(p.muted).child(snippet(&e.result, 220)))
        }).collect::<Vec<_>>();
        let empty: Option<AnyElement> = if self.saved_only && saved_total == 0 {
            Some(problem(&i18n::tr("history.nothing_saved"), &i18n::tr("history.nothing_saved_sub"), p, false).h(px(240.)).into_any_element())
        } else if !enabled && !self.saved_only {
            Some(
                problem(&i18n::tr("history.off_title"), &i18n::tr("history.off_sub"), p, false)
                    .h(px(240.))
                    .child(h_flex().pt(px(8.)).child(button("history-on", i18n::tr("history.enable_btn")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        hub_mut(cx).settings.history = true;
                        this.changed(cx);
                    }))))
                    .into_any_element(),
            )
        } else if total == 0 {
            Some(problem(&i18n::tr("history.empty_title"), &i18n::tr("history.empty_sub"), p, false).h(px(240.)).into_any_element())
        } else if shown == 0 {
            Some(problem(&i18n::tr("history.no_matches_title"), &i18n::tr("history.no_matches_sub"), p, false).h(px(240.)).into_any_element())
        } else {
            None
        };
        let clear = self.clear_history("history-clear", cx);
        let hist_tab = i18n::tr("tab.history");
        let saved_tab = i18n::tr("tab.saved");
        v_flex()
            .size_full()
            .bg(p.window)
            .child(
                v_flex()
                    .w_full()
                    .flex_none()
                    .bg(p.page)
                    .child(
                        h_flex()
                            .w_full()
                            .h(px(56.))
                            .px(px(24.))
                            .gap(px(12.))
                            .child(
                                h_flex()
                                    .gap(px(4.))
                                    .child(tab("hist-all", &hist_tab, "history", !self.saved_only, 32., TabType::Ui, p).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.saved_only = false;
                                        cx.notify();
                                    })))
                                    .child(tab("hist-saved", &saved_tab, "star", self.saved_only, 32., TabType::Ui, p).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.saved_only = true;
                                        this.clear_armed = false;
                                        cx.notify();
                                    }))),
                            )
                            .child(div().text_size(px(14.)).text_color(p.muted).child(if self.saved_only {
                                i18n::count_saved(saved_total)
                            } else {
                                i18n::count_entries(total)
                            }))
                            .child(div().flex_1())
                            .child(div().w(px(260.)).child(Input::new(&self.history_search).cleanable(true)))
                            .child(if self.saved_only {
                                button("saved-export", i18n::tr("btn.export")).icon(ico("export")).disabled(saved_total == 0).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export_saved(cx))).into_any_element()
                            } else {
                                clear
                            }),
                    )
                    .child(hline(p)),
            )
            .child(div().flex_1().min_h_0().w_full().child(arrive(v_flex().id("history-list").size_full().overflow_y_scroll().p(px(24.)).gap(px(10.)).children(rows).children(empty), &self.history_changes, self.saved_only, "history-view", 4.)))
    }

    fn settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
        let mut defs: Vec<(usize, (&'static str, String))> = section_defs().into_iter().enumerate().collect();
        #[cfg(target_os = "macos")]
        if let Some(permissions) = defs.pop() {
            defs.insert(1, permissions);
        }
        let nav = defs
            .into_iter()
            .map(|(i, (icon, label))| {
                let on = self.section == i;
                let ink = if on { p.active_text } else { p.text };
                h_flex()
                    .id(ElementId::NamedInteger("section".into(), i as u64))
                    .w_full()
                    .h(px(38.))
                    .px(px(12.))
                    .gap(px(10.))
                    .rounded(px(8.))
                    .border_1()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(on, |d| d.bg(p.active).border_color(p.accent.opacity(0.45)).text_color(p.active_text))
                    .when(!on, |d| d.border_color(gpui_kit::transparent_black()).text_color(p.text).hover(|s| s.bg(p.ghost_hover)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.section = i;
                        this.recording = None;
                        this.clear_armed = false;
                        this.reset_armed = false;
                        this.section_shown();
                        cx.notify();
                    }))
                    .child(ico(icon).size(px(16.)).text_color(ink))
                    .child(label)
            })
            .collect::<Vec<_>>();
        let body: AnyElement = match self.section {
            0 => self.general(cx).into_any_element(),
            1 => self.shortcuts(cx).into_any_element(),
            2 => v_flex().gap(px(24.)).child(self.translation_settings(cx)).child(self.files_settings(cx)).child(self.ocr_settings(cx)).into_any_element(),
            3 => self.looks(cx).into_any_element(),
            4 => self.advanced(cx).into_any_element(),
            5 => self.account(cx).into_any_element(),
            #[cfg(target_os = "macos")]
            PERMISSIONS_SECTION => self.permissions(cx).into_any_element(),
            _ => self.about(cx).into_any_element(),
        };
        h_flex()
            .size_full()
            .items_stretch()
            .bg(p.window)
            .child(v_flex().w(px(240.)).flex_none().h_full().gap(px(4.)).p(px(12.)).bg(p.app).children(nav))
            .child(vline(p))
            .child(
                div()
                    .id("settings-body")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .px(px(32.))
                    .pt(px(24.))
                    .child(arrive_flow(v_flex().max_w(px(760.)).w_full().pb(px(28.)).child(body), &self.section_changes, self.section, "section", 4.)),
            )
    }

    fn switch(&self, id: &'static str, on: bool, cx: &mut Context<Self>, set: fn(&mut deepl_rust_core::settings::Settings, bool)) -> Switch {
        Switch::new(id).checked(on).on_click(cx.listener(move |this, checked: &bool, _, cx| {
            set(&mut hub_mut(cx).settings, *checked);
            this.changed(cx);
        }))
    }

    /// Input Monitoring, Accessibility and Screen Recording: what each is for, whether macOS
    /// allows it now, and a button to its pane in System Settings. The page reads the state each
    /// time it is drawn, so it is current when the owner comes back from System Settings.
    #[cfg(target_os = "macos")]
    fn permissions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use deepl_rust_core::sys::mac::permissions::{Permission, ALL};
        let p = pal(cx);
        let rows = ALL
            .iter()
            .map(|permission| {
                let permission: Permission = *permission;
                let key = permission.key();
                let granted = permission.granted();
                let state = i18n::tr(if granted { "perm.granted" } else { "perm.missing" });
                let about = format!("{} {}", i18n::tr(&format!("perm.{key}_desc")), state);
                let control = button(SharedString::from(format!("perm-{key}")), i18n::tr("perm.open"))
                    .icon(ico(if granted { "check" } else { "open" }))
                    .when(!granted, |b| b.primary())
                    .on_click(move |_, _, _| permission.open_settings());
                setting_row(&i18n::tr(&format!("perm.{key}")), &about, control, p).into_any_element()
            })
            .collect::<Vec<_>>();
        v_flex()
            .gap(px(16.))
            .child(div().text_size(px(14.)).text_color(p.muted).child(i18n::tr("perm.intro")))
            .child(section(&i18n::tr("settings.permissions"), rows, p))
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(button("perm-refresh", i18n::tr("perm.refresh")).icon(ico("refresh")).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.notify())))
                    .child(button("perm-restart", i18n::tr("perm.restart")).icon(ico("retry")).on_click(|_, _, cx| platform::restart(cx))),
            )
            .child(div().text_size(px(13.)).text_color(p.muted).child(i18n::tr("perm.restart_note")))
    }

    fn general(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = hub(cx).settings.clone();
        let autostart = shell::autostart_enabled();
        let lang_picker = Select::new(&self.ui_lang)
            .w(px(230.))
            .h(px(36.))
            .menu_width(px(250.))
            .menu_max_h(px(360.));
        section(
            &i18n::tr("settings.general"),
            vec![
                setting_row(&i18n::tr("set.ui_lang"), &i18n::tr("set.ui_lang_desc"), lang_picker, p).into_any_element(),
                setting_row(&i18n::tr("set.gesture"), &i18n::tr("set.gesture_desc"), self.switch("gesture", s.gesture, cx, |s, v| s.gesture = v), p).into_any_element(),
                setting_row(
                    &i18n::tr("set.opens"),
                    &i18n::tr("set.opens_desc"),
                    RadioGroup::vertical("opens")
                        .selected_index(Some(if s.gesture_opens == "window" { 1 } else { 0 }))
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            hub_mut(cx).settings.gesture_opens = if *index == 1 { "window".into() } else { "popup".into() };
                            this.changed(cx);
                        }))
                        .child(Radio::new("opens-popup").label(i18n::tr("set.opens_popup")))
                        .child(Radio::new("opens-window").label(i18n::tr("set.opens_app"))),
                    p,
                )
                .into_any_element(),
                setting_row(&i18n::tr("set.inject_copy"), &i18n::tr("set.inject_copy_desc"), self.switch("inject", s.inject_copy, cx, |s, v| s.inject_copy = v), p).into_any_element(),
                setting_row(&i18n::tr("set.ignore_empty"), &i18n::tr("set.ignore_empty_desc"), self.switch("ignore-empty", s.ignore_empty, cx, |s, v| s.ignore_empty = v), p).into_any_element(),
                setting_row(&i18n::tr("set.blur_hide"), &i18n::tr("set.blur_hide_desc"), self.switch("blur-hide", s.popup_hides_on_blur, cx, |s, v| s.popup_hides_on_blur = v), p).into_any_element(),
                setting_row(&i18n::tr("set.popup_fit"), &i18n::tr("set.popup_fit_desc"), self.switch("popup-fit", s.popup_fit, cx, |s, v| s.popup_fit = v), p).into_any_element(),
                setting_row(
                    &i18n::tr("set.autostart"),
                    &i18n::tr("set.autostart_desc"),
                    Switch::new("autostart").checked(autostart).on_click(cx.listener(|this, checked: &bool, _, cx| {
                        if let Err(e) = shell::set_autostart(*checked) {
                            this.toast(&e, cx);
                        }
                        cx.notify();
                    })),
                    p,
                )
                .into_any_element(),
                setting_row(&i18n::tr("set.notifications"), &i18n::tr("set.notifications_desc"), self.switch("notifications", s.notifications, cx, |s, v| s.notifications = v), p).into_any_element(),
                // File Explorer only; Finder's "Open With" needs no switch.
                #[cfg(windows)]
                setting_row(
                    &i18n::tr("set.explorer_menu"),
                    &i18n::tr("set.explorer_menu_desc"),
                    Switch::new("explorer-menu").checked(install::explorer_menu_enabled()).on_click(cx.listener(|_, checked: &bool, _, cx| {
                        install::set_explorer_menu(*checked, &i18n::tr("shell.translate_with"));
                        cx.notify();
                    })),
                    p,
                )
                .into_any_element(),
                setting_row(
                    &i18n::tr("set.close"),
                    &i18n::tr("set.close_desc"),
                    RadioGroup::vertical("close")
                        .selected_index(Some(match s.close.as_str() { "quit" => 1, "ask" => 2, _ => 0 }))
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            hub_mut(cx).settings.close = ["keep", "quit", "ask"][(*index).min(2)].into();
                            this.changed(cx);
                        }))
                        .child(Radio::new("close-keep").label(i18n::tr("set.close_keep")))
                        .child(Radio::new("close-quit").label(i18n::tr("set.close_quit")))
                        .child(Radio::new("close-ask").label(i18n::tr("set.close_ask"))),
                    p,
                )
                .into_any_element(),
            ],
            p,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn shortcut_row(&self, slot: u8, title: &str, about: &str, hotkey: Option<Hotkey>, default: Hotkey, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let recording = self.recording == Some(slot);
        let label = hotkey.map(|h| h.label()).unwrap_or_else(|| i18n::tr("sc.off"));
        let parts: Vec<String> = label.split(" + ").map(|s| s.to_string()).collect();
        let part_refs: Vec<&str> = parts.iter().map(|s| s.as_str()).collect();
        setting_row(
            title,
            about,
            h_flex()
                .gap(px(8.))
                .child(if recording {
                    div().text_size(px(14.)).text_color(p.active_text).child(i18n::tr("sc.press_keys")).into_any_element()
                } else {
                    keys(&part_refs).into_any_element()
                })
                .child(button(ElementId::NamedInteger("rec".into(), slot as u64), i18n::tr(if recording { "btn.cancel" } else { "btn.change" })).on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.recording = if this.recording == Some(slot) { None } else { Some(slot) };
                    this.focus.focus(window, cx);
                    cx.notify();
                })))
                .child(button(ElementId::NamedInteger("off".into(), slot as u64), i18n::tr(if hotkey.is_some() { "btn.disable" } else { "btn.enable" })).ghost().on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let target = slot_of(&mut hub_mut(cx).settings, slot);
                    *target = if target.is_some() { None } else { Some(default) };
                    this.changed(cx);
                }))),
            p,
        )
        .into_any_element()
    }

    fn shortcuts(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = hub(cx).settings.clone();
        let rows = vec![
            setting_row(&i18n::tr("sc.translate"), &i18n::tr("sc.translate_desc"), keys(&[platform::COPY_MODIFIER, "C", "C"]), p).into_any_element(),
            self.shortcut_row(1, &i18n::tr("sc.write"), &i18n::tr("sc.write_desc"), s.write_hotkey, DEFAULT_WRITE_HOTKEY, cx),
            self.shortcut_row(2, &i18n::tr("sc.screen"), &i18n::tr("sc.screen_desc"), s.screen_hotkey, DEFAULT_SCREEN_HOTKEY, cx),
            self.shortcut_row(3, &i18n::tr("sc.replace"), &i18n::tr("sc.replace_desc"), s.replace_hotkey, DEFAULT_REPLACE_HOTKEY, cx),
        ];
        v_flex()
            .child(section(&i18n::tr("settings.shortcuts"), rows, p))
            .child(h_flex().pt(px(16.)).child(button("shortcuts-reset", i18n::tr("sc.reset_all")).icon(ico("retry")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                {
                    let s = &mut hub_mut(cx).settings;
                    let d = Settings::default();
                    s.gesture = d.gesture;
                    s.write_hotkey = d.write_hotkey;
                    s.screen_hotkey = d.screen_hotkey;
                    s.replace_hotkey = d.replace_hotkey;
                }
                this.recording = None;
                this.changed(cx);
                this.toast(&i18n::tr("toast.shortcuts_reset"), cx);
            }))))
    }

    fn advanced(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = hub(cx).settings.clone();
        let remove_tip = i18n::tr("btn.remove");
        let blocked = s.blocked_apps.iter().cloned().enumerate().map(|(i, name)| {
            h_flex()
                .w_full()
                .gap(px(8.))
                .pl(px(12.))
                .h(px(36.))
                .rounded(px(8.))
                .border_1()
                .border_color(p.border)
                .bg(p.surface)
                .child(div().flex_1().text_size(px(14.)).text_color(p.text).child(name))
                .child(icon_button(ElementId::NamedInteger("unblock".into(), i as u64), "close", remove_tip.clone()).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let list = &mut hub_mut(cx).settings.blocked_apps;
                    if i < list.len() {
                        list.remove(i);
                    }
                    this.changed(cx);
                })))
        }).collect::<Vec<_>>();
        let nothing = blocked.is_empty().then(|| div().text_size(px(14.)).text_color(p.muted).child(i18n::tr("adv.no_blocked")));
        let reset_armed = self.reset_armed;
        let proxy_hint = if s.proxy.is_empty() {
            i18n::tr("adv.proxy_system")
        } else {
            i18n::fmt1("adv.proxy_custom", &s.proxy)
        };
        v_flex()
            .gap(px(8.))
            .child(heading(&i18n::tr("settings.advanced"), p))
            .child(
                v_flex()
                    .w_full()
                    .p(px(16.))
                    .gap(px(10.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("adv.blocked")))
                    .child(div().text_size(px(14.)).text_color(p.muted).child(i18n::tr("adv.blocked_desc")))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(div().w(px(260.)).child(Input::new(&self.blocked_input)))
                            .child(button("block-add", i18n::tr("btn.add")).icon(ico("plus")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add_blocked(window, cx))))
                            .child(button("block-pick", i18n::tr("adv.pick_apps")).icon(ico("list")).dropdown_menu(|menu, _, cx| {
                                let blocked = hub(cx).settings.blocked_apps.clone();
                                let names: Vec<String> = hook::running_programs().into_iter().filter(|n| !blocked.contains(n)).collect();
                                let mut menu = menu.min_w(px(260.)).max_h(px(360.)).scrollable(true);
                                if names.is_empty() {
                                    menu = menu.item(PopupMenuItem::new(i18n::tr("adv.all_picked")).disabled(true));
                                }
                                for name in names {
                                    menu = menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, cx| {
                                        let name = name.clone();
                                        cx.defer(move |cx| {
                                            let list = &mut hub_mut(cx).settings.blocked_apps;
                                            if !list.contains(&name) {
                                                list.push(name);
                                            }
                                            hub(cx).save_settings();
                                            hub::push_hook_config(cx);
                                            cx.refresh_windows();
                                        });
                                    }));
                                }
                                menu
                            })),
                    )
                    .child(v_flex().gap(px(4.)).children(blocked).children(nothing)),
            )
            .child(
                v_flex()
                    .w_full()
                    .p(px(16.))
                    .mt(px(8.))
                    .gap(px(10.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("adv.proxy")))
                    .child(div().text_size(px(14.)).text_color(p.muted).child(proxy_hint))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .flex_wrap()
                            .child(div().w(px(220.)).child(Input::new(&self.proxy_input)))
                            .child(div().w(px(170.)).child(Input::new(&self.proxy_user_input)))
                            .child(div().w(px(170.)).child(Input::new(&self.proxy_password_input).mask_toggle()))
                            .child(button("proxy-save", i18n::tr("btn.save")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.save_proxy(window, cx)))),
                    ),
            )
            .child(div().pt(px(12.)))
            .child(section(
                &i18n::tr("adv.maintenance"),
                vec![
                    setting_row(
                        &i18n::tr("adv.log_export"),
                        &i18n::tr("adv.log_desc"),
                        button("log-export", i18n::tr("btn.export")).icon(ico("export")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export_log(cx))),
                        p,
                    )
                    .into_any_element(),
                    setting_row(
                        &i18n::tr("adv.reset"),
                        &i18n::tr(if reset_armed { "adv.reset_armed" } else { "adv.reset_desc" }),
                        h_flex()
                            .gap(px(8.))
                            .child(if reset_armed {
                                button("reset-all", i18n::tr("adv.reset_confirm")).danger().on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.reset_settings(window, cx)))
                            } else {
                                button("reset-all", i18n::tr("adv.reset_btn")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.reset_armed = true;
                                    cx.notify();
                                }))
                            })
                            .when(reset_armed, |this| {
                                this.child(button("reset-cancel", i18n::tr("btn.cancel")).ghost().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.reset_armed = false;
                                    cx.notify();
                                })))
                            }),
                        p,
                    )
                    .into_any_element(),
                ],
                p,
            ))
    }


    /// Reads Windows' recognition languages the first time «Файлы и перевод» is shown.
    fn section_shown(&mut self) {
        if self.section == 2 && self.ocr_languages.is_none() {
            self.ocr_languages = Some(ocr::languages());
        }
    }

    fn quit_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let remember = self.quit_remember;
        div()
            .id("quit-dialog")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0., 0., 0., 0.35))
            .occlude()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.quit_ask = false;
                cx.notify();
            }))
            .with_animation("quit-dim", Animation::new(ENTER).with_easing(ease_enter), |el, d| el.opacity(d))
            .child(rise(
                v_flex()
                    .id("quit-card-inner")
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w(px(440.))
                    .gap(px(12.))
                    .p(px(24.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .shadow_lg()
                    .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("quit.title")))
                    .child(div().text_size(px(14.)).text_color(p.muted).child(i18n::tr("quit.desc")))
                    .child(
                        Checkbox::new("quit-remember").checked(remember).label(i18n::tr("quit.remember")).on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.quit_remember = *checked;
                            cx.notify();
                        })),
                    )
                    .child(
                        h_flex()
                            .pt(px(8.))
                            .gap(px(8.))
                            .justify_end()
                            .child(button("quit-keep", i18n::tr("set.close_keep")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if this.quit_remember {
                                    hub_mut(cx).settings.close = "keep".into();
                                }
                                this.quit_ask = false;
                                let saved = std::mem::replace(&mut hub_mut(cx).settings.close, "keep".into());
                                this.close_requested(cx);
                                hub_mut(cx).settings.close = saved;
                                hub(cx).save_settings();
                                cx.notify();
                            })))
                            .child(button("quit-now", i18n::tr("quit.now")).primary().on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                if this.quit_remember {
                                    hub_mut(cx).settings.close = "quit".into();
                                }
                                this.quit_ask = false;
                                cx.defer(hub::quit);
                            }))),
                    ),
                "quit-card",
                8.,
            ))
            .into_any_element()
    }

    fn voice_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let card = |eyebrow: String, title: &str, points: [String; 3]| {
            v_flex()
                .flex_1()
                .min_w(px(260.))
                .gap(px(8.))
                .p(px(24.))
                .rounded(px(12.))
                .border_1()
                .border_color(p.border)
                .bg(p.surface)
                .child(div().text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(eyebrow))
                .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title.to_string()))
                .children(points.into_iter().map(|t| h_flex().gap(px(8.)).items_start().child(ico("check").size(px(16.)).text_color(p.success)).child(div().text_size(px(14.)).text_color(p.text).child(t))))
        };
        div().id("voice").size_full().overflow_y_scroll().child(
            v_flex()
                .max_w(px(900.))
                .mx_auto()
                .p(px(32.))
                .gap(px(16.))
                .child(div().text_size(px(28.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("voice.title")))
                .child(div().text_size(px(16.)).text_color(p.muted).child(i18n::tr("voice.desc")))
                .child(
                    h_flex()
                        .gap(px(16.))
                        .flex_wrap()
                        .child(card(
                            i18n::tr("voice.meetings_eyebrow"),
                            "DeepL Voice for Online Meetings",
                            [i18n::tr("voice.meetings_1"), i18n::tr("voice.meetings_2"), i18n::tr("voice.meetings_3")],
                        ))
                        .child(card(
                            i18n::tr("voice.convo_eyebrow"),
                            "DeepL Voice for In-Person Conversations",
                            [i18n::tr("voice.convo_1"), i18n::tr("voice.convo_2"), i18n::tr("voice.convo_3")],
                        )),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .child(button("voice-get", i18n::tr("voice.get")).primary().icon(ico("download")).on_click(|_, _, _| {
                            shell::open_url("https://www.deepl.com/voice");
                        }))
                        .child(button("voice-more", i18n::tr("voice.more")).ghost().icon(ico("open")).on_click(|_, _, _| {
                            shell::open_url("https://support.deepl.com");
                        })),
                ),
        )
    }

    fn set_formality(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        hub_mut(cx).settings.formality = code.to_string();
        self.changed(cx);
        self.translate(true, window, cx);
    }

    fn export_saved(&mut self, cx: &mut Context<Self>) {
        let csv = {
            let h = hub(cx);
            let saved = h.history.entries().iter().filter(|e| e.starred).collect::<Vec<_>>();
            history::to_csv(&saved)
        };
        platform::pick(Pick::Save(PathBuf::from(i18n::tr("history.saved_csv"))), self.hwnd, self, cx, move |this, target, cx| {
            match std::fs::write(&target, csv) {
                Ok(()) => {
                    this.toast(&i18n::tr("toast.saved_exported"), cx);
                    shell::show_in_folder(&target);
                }
                Err(e) => this.toast(&i18n::fmt1("toast.file_write_err", &e.to_string()), cx),
            }
        });
    }

    fn save_proxy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let address = self.proxy_input.read(cx).value().trim().to_string();
        let user = self.proxy_user_input.read(cx).value().trim().to_string();
        let password = self.proxy_password_input.read(cx).value().to_string();
        if !address.is_empty() && !address.rsplit_once(':').is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok()) {
            self.toast(&i18n::tr("toast.proxy_invalid"), cx);
            return;
        }
        {
            let s = &mut hub_mut(cx).settings;
            s.proxy = address.clone();
            s.proxy_user = user.clone();
        }
        let store = hub(cx).store.clone();
        if user.is_empty() {
            let _ = std::fs::remove_file(store.path(hub::PROXY_SECRET));
        } else if !password.is_empty() {
            if let Err(e) = store.write_secret(hub::PROXY_SECRET, password.as_bytes()) {
                self.toast(&e, cx);
                return;
            }
        }
        self.proxy_password_input.update(cx, |s, cx| s.set_value("", window, cx));
        self.changed(cx);
        self.toast(&i18n::tr(if address.is_empty() { "toast.proxy_system" } else { "toast.proxy_saved" }), cx);
    }

    fn export_log(&mut self, cx: &mut Context<Self>) {
        let log = hub(cx).store.path("log.txt");
        if !log.exists() {
            self.toast(&i18n::tr("toast.log_empty"), cx);
            return;
        }
        platform::pick(Pick::Save(PathBuf::from("deepl-rust-log.txt")), self.hwnd, self, cx, move |this, target, cx| {
            match std::fs::copy(&log, &target) {
                Ok(_) => {
                    this.toast(&i18n::tr("toast.log_exported"), cx);
                    shell::show_in_folder(&target);
                }
                Err(_) => this.toast(&i18n::tr("toast.log_export_err"), cx),
            }
        });
    }

    fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = shell::set_autostart(false);
        let keep_size = {
            let s = &hub(cx).settings;
            (s.window_width, s.window_height, s.welcomed)
        };
        {
            let s = &mut hub_mut(cx).settings;
            *s = Settings::default();
            (s.window_width, s.window_height, s.welcomed) = keep_size;
        }
        i18n::set(&hub(cx).settings.ui_lang);
        let store = hub(cx).store.clone();
        let _ = std::fs::remove_file(store.path(hub::PROXY_SECRET));
        for input in [self.proxy_input.clone(), self.proxy_user_input.clone(), self.proxy_password_input.clone()] {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.reset_armed = false;
        self.file_target = hub(cx).current(ListKind::FileTarget);
        self.image_target = hub(cx).current(ListKind::ImageTarget);
        self.changed(cx);
        self.refresh_lists(window, cx);
        cx.defer(|cx| hub::with_quick(cx, |v, window, cx| v.language_changed(window, cx)));
        cx.defer(hub::apply_theme);
        self.toast(&i18n::tr("toast.settings_reset"), cx);
    }

    fn ocr_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let chosen = hub(cx).settings.ocr_langs.clone();
        let languages = self.ocr_languages.clone().unwrap_or_default();
        let chips = languages.into_iter().enumerate().map(|(i, (tag, name))| {
            let on = chosen.contains(&tag);
            let full = !on && chosen.len() >= 3;
            let b = button(ElementId::NamedInteger("ocr-lang".into(), i as u64), name).disabled(full);
            let b = if on { b.primary() } else { b };
            b.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let list = &mut hub_mut(cx).settings.ocr_langs;
                if let Some(index) = list.iter().position(|t| *t == tag) {
                    list.remove(index);
                } else if list.len() < 3 {
                    list.push(tag.clone());
                }
                this.changed(cx);
            }))
        }).collect::<Vec<_>>();
        let about = if chosen.is_empty() {
            i18n::tr("ocr.default_desc")
        } else {
            i18n::fmt1("ocr.chosen_desc", &chosen.len().to_string())
        };
        v_flex()
            .gap(px(8.))
            .child(heading(&i18n::tr("ocr.title"), p))
            .child(
                v_flex()
                    .w_full()
                    .p(px(16.))
                    .gap(px(10.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(div().text_size(px(14.)).text_color(p.muted).child(about))
                    .child(h_flex().gap(px(8.)).flex_wrap().children(chips)),
            )
    }

    fn translation_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = hub(cx).settings.clone();
        let formalities = formality_items();
        let formality = formalities.iter().position(|(c, _)| *c == s.formality).unwrap_or(0);
        let lang_box = |state: &Entity<LangSelect>| Select::new(state).w(px(260.)).h(px(36.)).menu_width(px(300.)).menu_max_h(px(360.)).search_placeholder(i18n::tr("lang.search")).highlight_matches(true);
        section(
            &i18n::tr("trset.title"),
            vec![
                setting_row(&i18n::tr("trset.main_lang"), &i18n::tr("trset.main_lang_desc"), lang_box(&self.main_lang), p).into_any_element(),
                setting_row(&i18n::tr("trset.second_lang"), &i18n::tr("trset.second_lang_desc"), lang_box(&self.second_lang), p).into_any_element(),
                setting_row(
                    &i18n::tr("tr.formality"),
                    &i18n::tr("trset.formality_desc"),
                    RadioGroup::vertical("formality")
                        .selected_index(Some(formality))
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            hub_mut(cx).settings.formality = formality_items().get(*index).map(|(c, _)| (*c).to_string()).unwrap_or_else(|| "default".into());
                            this.changed(cx);
                        }))
                        .children(formalities.into_iter().enumerate().map(|(i, (_, label))| Radio::new(ElementId::NamedInteger("formality".into(), i as u64)).label(label))),
                    p,
                )
                .into_any_element(),
                setting_row(&i18n::tr("trset.live"), &i18n::tr("trset.live_desc"), self.switch("live", s.live, cx, |s, v| s.live = v), p).into_any_element(),
            ],
            p,
        )
    }

    fn looks(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = hub(cx).settings.clone();
        let theme = match s.theme.as_str() { "light" => 1, "dark" => 2, _ => 0 };
        let font = if s.font_size <= 14 { 0 } else if s.font_size >= 18 { 2 } else { 1 };
        let mica_supported = deepl_rust_core::sys::look::mica_supported();
        section(
            &i18n::tr("settings.appearance"),
            vec![
                setting_row(
                    &i18n::tr("look.theme"),
                    &i18n::tr("look.theme_desc"),
                    RadioGroup::vertical("theme")
                        .selected_index(Some(theme))
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            hub_mut(cx).settings.theme = ["system", "light", "dark"][(*index).min(2)].into();
                            this.changed(cx);
                            cx.defer(hub::apply_theme);
                        }))
                        .child(Radio::new("theme-system").label(i18n::tr("look.theme_system")))
                        .child(Radio::new("theme-light").label(i18n::tr("look.theme_light")))
                        .child(Radio::new("theme-dark").label(i18n::tr("look.theme_dark"))),
                    p,
                )
                .into_any_element(),
                // WARP is Windows' software renderer; macOS always draws with Metal.
                #[cfg(windows)]
                setting_row(
                    &i18n::tr("look.accent"),
                    &i18n::tr("look.accent_desc"),
                    RadioGroup::vertical("accent")
                        .selected_index(Some(if s.accent == "windows" { 1 } else { 0 }))
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            hub_mut(cx).settings.accent = if *index == 1 { "windows".into() } else { "deepl".into() };
                            this.changed(cx);
                            cx.defer(hub::apply_theme);
                        }))
                        .child(Radio::new("accent-deepl").label(i18n::tr("look.accent_deepl")))
                        .child(Radio::new("accent-windows").label(i18n::tr("look.accent_windows"))),
                    p,
                )
                .into_any_element(),
                setting_row(
                    &i18n::tr("look.mica"),
                    &i18n::tr(if mica_supported { "look.mica_desc" } else { "look.mica_unsupported" }),
                    Switch::new("mica").checked(s.mica && mica_supported).disabled(!mica_supported).on_click(cx.listener(|this, checked: &bool, _, cx| {
                        hub_mut(cx).settings.mica = *checked;
                        this.changed(cx);
                        cx.defer(hub::apply_theme);
                    })),
                    p,
                )
                .into_any_element(),
                setting_row(
                    &i18n::tr("look.renderer"),
                    &i18n::tr("look.renderer_desc"),
                    RadioGroup::vertical("renderer")
                        .selected_index(Some(if s.renderer == "gpu" { 1 } else { 0 }))
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            hub_mut(cx).settings.renderer = if *index == 1 { "gpu".into() } else { "software".into() };
                            this.changed(cx);
                            this.toast(&i18n::tr("toast.restart_renderer"), cx);
                        }))
                        .child(Radio::new("renderer-software").label(i18n::tr("look.renderer_sw")))
                        .child(Radio::new("renderer-gpu").label(i18n::tr("look.renderer_gpu"))),
                    p,
                )
                .into_any_element(),
                setting_row(
                    &i18n::tr("look.font_size"),
                    &i18n::tr("look.font_desc"),
                    RadioGroup::vertical("font")
                        .selected_index(Some(font))
                        .on_click(cx.listener(|this, index: &usize, _, cx| {
                            hub_mut(cx).settings.font_size = [14, 16, 18][(*index).min(2)];
                            this.changed(cx);
                            cx.defer(hub::apply_theme);
                        }))
                        .child(Radio::new("font-s").label(i18n::tr("look.font_s")))
                        .child(Radio::new("font-m").label(i18n::tr("look.font_m")))
                        .child(Radio::new("font-l").label(i18n::tr("look.font_l"))),
                    p,
                )
                .into_any_element(),
            ],
            p,
        )
    }

    fn files_settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let s = hub(cx).settings.clone();
        let download = match s.download.as_str() { "ask" => 1, "folder" => 2, _ => 0 };
        let total = hub(cx).history.entries().len();
        let folder_about = if download == 2 && !s.download_folder.is_empty() { s.download_folder.clone() } else { i18n::tr("fset.download_desc") };
        let clear = self.clear_history("history-wipe", cx);
        section(
            &i18n::tr("fset.title"),
            vec![
                v_flex()
                    .child(setting_row(
                        &i18n::tr("fset.download_folder"),
                        &folder_about,
                        RadioGroup::vertical("download")
                            .selected_index(Some(download))
                            .on_click(cx.listener(|this, index: &usize, _, cx| {
                                if *index == 2 && hub(cx).settings.download_folder.is_empty() {
                                    platform::pick(Pick::Folder, this.hwnd, this, cx, |this, folder, cx| {
                                        let s = &mut hub_mut(cx).settings;
                                        s.download_folder = folder.display().to_string();
                                        s.download = "folder".into();
                                        this.changed(cx);
                                    });
                                    return;
                                }
                                hub_mut(cx).settings.download = ["same", "ask", "folder"][(*index).min(2)].into();
                                this.changed(cx);
                            }))
                            .child(Radio::new("dl-same").label(i18n::tr("fset.dl_same")))
                            .child(Radio::new("dl-ask").label(i18n::tr("fset.dl_ask")))
                            .child(Radio::new("dl-folder").label(i18n::tr("fset.dl_folder"))),
                        p,
                    ))
                    .when(download == 2, |this| {
                        this.child(h_flex().pb(px(14.)).child(button("dl-pick", i18n::tr("fset.pick_folder")).icon(ico("folder")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            platform::pick(Pick::Folder, this.hwnd, this, cx, |this, folder, cx| {
                                hub_mut(cx).settings.download_folder = folder.display().to_string();
                                this.changed(cx);
                            });
                        }))))
                    })
                    .into_any_element(),
                setting_row(&i18n::tr("fset.history"), &i18n::tr("fset.history_desc"), self.switch("history", s.history, cx, |s, v| s.history = v), p).into_any_element(),
                setting_row(&i18n::tr("fset.clear_history"), &i18n::fmt1("fset.clear_count", &i18n::count_entries(total)), clear, p).into_any_element(),
            ],
            p,
        )
    }

    fn account(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let h = hub(cx);
        let (signed_in, signing_in, info) = (h.signed_in, h.signing_in, h.info.clone());
        let line = if signed_in {
            let mut parts = vec![i18n::tr("acc.cap_translate")];
            if info.write {
                parts.push("Write".to_string());
            }
            if info.documents {
                parts.push(i18n::tr("acc.cap_docs"));
            }
            if info.targets.is_empty() {
                i18n::tr("acc.kept_alive")
            } else {
                i18n::fmt2("acc.available", &parts.join(", "), &info.targets.len().to_string())
            }
        } else if signing_in {
            i18n::tr("acc.signing_in")
        } else {
            i18n::tr("acc.signed_out_desc")
        };
        v_flex()
            .gap(px(12.))
            .child(heading(&i18n::tr("settings.account"), p))
            .child(
                h_flex()
                    .gap(px(16.))
                    .p(px(18.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(
                        div()
                            .size(px(42.))
                            .flex_none()
                            .rounded_full()
                            .bg(if signed_in { p.accent } else { p.disabled })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(ico("user").size(px(20.)).text_color(if signed_in { p.on_accent } else { p.muted })),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(i18n::tr(if signed_in { "acc.signed_in" } else { "acc.signed_out" })),
                            )
                            .child(div().text_size(px(14.)).text_color(p.muted).child(line)),
                    )
                    .child(if signed_in {
                        button("sign-out", i18n::tr("btn.sign_out")).on_click(cx.listener(|_, _: &ClickEvent, _, cx| hub::send(Job::SignOut, cx)))
                    } else {
                        button("account-sign-in", i18n::tr(if signing_in { "btn.cancel_sign_in" } else { "btn.sign_in" })).primary().on_click(cx.listener(|_, _: &ClickEvent, _, cx| hub::start_sign_in(cx)))
                    }),
            )
            .child(div().text_size(px(12.)).text_color(p.muted).child(i18n::tr("acc.note")))
    }

    fn about(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let dir = hub(cx).store.dir().clone();
        let dir_label = if hub(cx).offscreen {
            "%LOCALAPPDATA%\\DeepLRust".to_string()
        } else {
            dir.display().to_string()
        };
        let (working, private) = util::memory_mb();
        let version = i18n::fmt2("about.subtitle", env!("CARGO_PKG_VERSION"), crate::KIT_VERSION);
        let state = hub(cx).update.clone();
        let update_line = match &state {
            UpdateState::Idle => i18n::tr("about.updates_desc"),
            UpdateState::Checking => i18n::tr("upd.checking"),
            UpdateState::Downloading(v) => i18n::fmt1("upd.downloading", v),
            UpdateState::Ready(v) => i18n::fmt1("upd.ready", v),
            UpdateState::Available(v) => i18n::fmt1("upd.available", v),
            UpdateState::Current => i18n::tr("upd.none"),
            UpdateState::Failed(e) => i18n::fmt1("upd.err", e),
        };
        let checking = matches!(state, UpdateState::Checking | UpdateState::Downloading(_));
        let ready = matches!(state, UpdateState::Ready(_));
        let auto_update = hub(cx).settings.auto_update;
        #[cfg(not(target_os = "linux"))]
        let exe = std::env::current_exe().unwrap_or_default();
        #[cfg(not(target_os = "linux"))]
        let installed = install::is_installed_copy(&exe);
        #[cfg(not(target_os = "linux"))]
        let install_line = if installed {
            i18n::fmt1("about.installed", &install::install_dir().display().to_string())
        } else {
            i18n::fmt1("about.portable", &exe.parent().map(|d| d.display().to_string()).unwrap_or_default())
        };
        v_flex()
            .gap(px(16.))
            .child(
                h_flex()
                    .gap(px(16.))
                    .p(px(20.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .items_center()
                    .child(img("app/logo.png").size(px(54.)).rounded(px(12.)))
                    .child(
                        v_flex()
                            .gap(px(4.))
                            .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i18n::tr("app.name")))
                            .child(div().text_size(px(14.)).text_color(p.muted).child(version.clone())),
                    ),
            )
            .child(section(
                &i18n::tr("settings.about"),
                vec![
                    setting_row(
                        &i18n::tr("about.version"),
                        &version,
                        button("version-copy", i18n::tr("btn.copy")).icon(ico("copy")).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let text = format!("DeepL Rust {}", env!("CARGO_PKG_VERSION"));
                            if hub(cx).copy(&text) {
                                this.toast(&i18n::tr("toast.copied_clipboard"), cx);
                            }
                        })),
                        p,
                    )
                    .into_any_element(),
                    setting_row(
                        &i18n::tr("about.updates"),
                        &update_line,
                        h_flex()
                            .gap(px(8.))
                            .when(ready, |this| {
                                this.child(button("update-restart", i18n::tr("upd.restart")).primary().on_click(|_, _, cx| hub::restart_for_update(cx)))
                            })
                            .when(!ready, |this| {
                                this.child(button("update-check", i18n::tr(if checking { "upd.checking" } else { "about.check_updates" })).disabled(checking).on_click(|_, _, cx| hub::check_for_update(cx)))
                            })
                            .child(button("update-page", i18n::tr("about.releases")).icon(ico("open")).ghost().on_click(|_, _, _| {
                                shell::open_url(&update::releases_page());
                            })),
                        p,
                    )
                    .into_any_element(),
                    setting_row(&i18n::tr("set.auto_update"), &i18n::tr("set.auto_update_desc"), self.switch("auto-update", auto_update, cx, |s, v| s.auto_update = v), p).into_any_element(),
                    // Linux installs through the .deb, or the AppImage stays where the owner put it.
                    #[cfg(not(target_os = "linux"))]
                    setting_row(
                        &i18n::tr("about.install"),
                        &install_line,
                        h_flex().when(!installed, |this| {
                            this.child(button("install-now", i18n::tr("btn.install")).primary().on_click(|_, _, cx| hub::install_now(cx)))
                        }),
                        p,
                    )
                    .into_any_element(),
                    setting_row(
                        &i18n::tr("about.license"),
                        &i18n::tr("about.license_desc"),
                        button("license", i18n::tr("btn.open")).icon(ico("open")).ghost().on_click(|_, _, _| {
                            shell::open_url(&format!("https://github.com/{}/blob/main/LICENSE", update::repository()));
                        }),
                        p,
                    )
                    .into_any_element(),
                    setting_row(&i18n::tr("about.memory"), &i18n::fmt2("about.memory_fmt", &format!("{private:.1}"), &format!("{working:.1}")), div(), p).into_any_element(),
                    setting_row(
                        &i18n::tr("about.data_dir"),
                        &dir_label,
                        button("open-data", i18n::tr("btn.open")).icon(ico("folder")).on_click(move |_, _, _| {
                            shell::open_path(&dir);
                        }),
                        p,
                    )
                    .into_any_element(),
                    setting_row(
                        &i18n::tr("about.quit"),
                        &i18n::tr("about.quit_desc"),
                        button("quit", i18n::tr("btn.quit")).icon(ico("power")).on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.defer(hub::quit))),
                        p,
                    )
                    .into_any_element(),
                ],
                p,
            ))
    }
}

fn main_menu(menu: PopupMenu, _: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let (signed_in, write) = { let h = hub(cx); (h.signed_in, h.info.write || h.info.targets.is_empty()) };
    let menu = menu
        .min_w(px(340.))
        .item(PopupMenuItem::element(move |_, cx| account_card(signed_in, write, cx)))
        .separator()
        .link(i18n::tr("menu.account"), "https://www.deepl.com/your-account")
        .item(PopupMenuItem::new(i18n::tr("menu.settings")).on_click(|_, _, cx| hub::open_settings(0, cx)))
        .item(PopupMenuItem::new(i18n::tr("settings.shortcuts")).on_click(|_, _, cx| hub::open_settings(1, cx)))
        .separator()
        .link(i18n::tr("menu.help"), "https://support.deepl.com")
        .item(PopupMenuItem::new(i18n::tr("settings.about")).on_click(|_, _, cx| hub::open_settings(6, cx)))
        .link(i18n::tr("menu.privacy"), "https://www.deepl.com/privacy")
        .separator();
    let menu = if signed_in {
        menu.item(PopupMenuItem::new(i18n::tr("menu.sign_out_acc")).icon(ico("power")).on_click(|_, _, cx| hub::send(Job::SignOut, cx)))
    } else {
        menu.item(PopupMenuItem::new(i18n::tr("btn.sign_in")).icon(ico("user")).on_click(|_, _, cx| hub::start_sign_in(cx)))
    };
    menu.item(PopupMenuItem::new(i18n::tr("btn.quit")).on_click(|_, _, cx| cx.defer(hub::quit)))
}

fn account_card(signed_in: bool, write: bool, cx: &App) -> AnyElement {
    let p = pal(cx);
    let row = |name: String, state: String| {
        h_flex()
            .w_full()
            .px(px(16.))
            .py(px(12.))
            .child(div().flex_1().text_size(px(15.)).text_color(p.text).child(name))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(state))
    };
    let (translator, writer) = if signed_in {
        (i18n::tr("menu.state_connected"), i18n::tr(if write { "menu.state_connected" } else { "menu.state_unavailable" }))
    } else {
        let s = i18n::tr("menu.state_sign_in");
        (s.clone(), s)
    };
    v_flex()
        .w_full()
        .gap(px(10.))
        .py(px(6.))
        .child(div().text_size(px(15.)).text_color(p.text).child(i18n::tr(if signed_in { "menu.card_signed_in" } else { "menu.card_signed_out" })))
        .child(
            v_flex()
                .w_full()
                .rounded(px(8.))
                .border_1()
                .border_color(p.line)
                .child(row(i18n::tr("menu.product_translator"), translator))
                .child(div().mx(px(16.)).h(px(1.)).bg(p.line))
                .child(row(i18n::tr("menu.product_write"), writer)),
        )
        .into_any_element()
}
impl Focusable for MainView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MainView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let page: AnyElement = match self.page {
            0 => self.translator(cx).into_any_element(),
            1 => self.writer(cx).into_any_element(),
            2 => self.images_page(cx).into_any_element(),
            3 => self.files_page(cx).into_any_element(),
            VOICE_PAGE => self.voice_page(cx).into_any_element(),
            HISTORY_PAGE => self.history_page(cx).into_any_element(),
            _ => self.settings_page(cx).into_any_element(),
        };
        let quit_dialog = self.quit_ask.then(|| self.quit_dialog(cx));
        v_flex()
            .id("main")
            .key_context("Main")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::run_now))
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .size_full()
            .bg(p.page)
            .text_color(p.text)
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.files_given(paths.paths().to_vec(), window, cx)))
            .child(self.title_bar(cx))
            .child(div().flex_1().min_h_0().min_w_0().w_full().overflow_hidden().child(arrive(page, &self.page_changes, self.page, "page", 6.)))
            .child(toast(self.toast.as_ref(), p))
            .children(quit_dialog)
    }
}

/// The settings field of a recordable shortcut: 1 Write, 2 screen capture, 3 «Перевод при письме».
fn slot_of(s: &mut Settings, slot: u8) -> &mut Option<Hotkey> {
    match slot {
        1 => &mut s.write_hotkey,
        3 => &mut s.replace_hotkey,
        _ => &mut s.screen_hotkey,
    }
}
