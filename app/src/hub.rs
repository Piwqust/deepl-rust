//! What both windows share: the settings, the history, the account and the network thread. The
//! keyboard thread and the network thread send their news here; the hub routes each answer to the
//! window that asked for it.
//!
//! Rule that keeps this safe: a window never updates the other window (or itself through the
//! hub) while it is being updated; it defers the call with `cx.defer`.

use std::path::PathBuf;
use std::time::Duration;

use futures::channel::mpsc::UnboundedSender;
use gpui_kit::component::searchable_list::{SearchableGroup, SearchableListItem};
use gpui_kit::*;

use deepl_rust_core::account::Info;
use deepl_rust_core::deepl::WriteMode;
use deepl_rust_core::history::{Entry, History};
use deepl_rust_core::{i18n, lang, update};
use deepl_rust_core::settings::Settings;
use deepl_rust_core::store::Store;
use deepl_rust_core::sys::hook::{self, Gesture, SysEvent, TrayCommand, Trigger};
use deepl_rust_core::sys::{capture, clip, install, look, ocr, shell, window as win};
use deepl_rust_core::worker::{Event, Job, Worker};

use crate::main_view::MainView;
use crate::quick::QuickView;

/// DeepL Write's styles and tones, resolved in the active UI language.
pub const STYLE_KEYS: &[&str] = &["academic", "business", "casual", "simple"];
pub const TONE_KEYS: &[&str] = &["confident", "diplomatic", "enthusiastic", "friendly"];
pub const CHAR_LIMIT: usize = 5000;

pub fn style_name(code: &str) -> String {
    i18n::tr(&format!("style.{code}"))
}

pub fn tone_name(code: &str) -> String {
    i18n::tr(&format!("tone.{code}"))
}

pub fn styles() -> Vec<(&'static str, String)> {
    STYLE_KEYS.iter().map(|c| (*c, style_name(c))).collect()
}

pub fn tones() -> Vec<(&'static str, String)> {
    TONE_KEYS.iter().map(|c| (*c, tone_name(c))).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owner {
    Quick,
    Main,
    Write,
}

/// Which language list is meant.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ListKind {
    Source,
    Target,
    WriteLang,
    FileTarget,
    ImageTarget,
    Main,
    Second,
}

pub enum Msg {
    Sys(SysEvent),
    Net(Event),
    Recognised { result: Result<String, String>, anchor: (i32, i32), millis: u64 },
}

/// One row of a language list.
#[derive(Clone, Debug)]
pub struct Lang {
    pub code: SharedString,
    pub name: SharedString,
}

impl SearchableListItem for Lang {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.name.clone()
    }

    fn value(&self) -> &SharedString {
        &self.code
    }

    fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty() || self.name.to_lowercase().contains(&query) || self.code.to_lowercase().starts_with(&query)
    }
}

pub struct Hub {
    pub store: Store,
    pub settings: Settings,
    pub history: History,
    pub worker: Worker,
    pub tx: UnboundedSender<Msg>,
    pub info: Info,
    pub signed_in: bool,
    pub signing_in: bool,
    pub attempt: u64,
    next_id: u64,
    /// The newest request of each window; older answers are stale and ignored.
    requests: Vec<(Owner, u64)>,
    pub after_sign_in: Option<Owner>,
    pub quick: Option<(AnyWindowHandle, Entity<QuickView>)>,
    pub main: Option<(AnyWindowHandle, Entity<MainView>)>,
    /// Frees the hidden main window after a while in the tray (see `release_main_later`).
    pub release_task: Option<Task<()>>,
    /// The texts of a released main window, put back when it is made again.
    pub draft: Option<crate::main_view::Draft>,
    /// Self-test: windows stay off screen and never take the focus.
    pub offscreen: bool,
    pub dark: bool,
    /// Files handed over by File Explorer, waiting to be opened as one batch.
    pub pending_files: Vec<PathBuf>,
    save_history: Option<Task<()>>,
    pub update: UpdateState,
    update_task: Option<Task<()>>,
}

/// Where an update stands, for the About page.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    Downloading(String),
    /// Installed on disk; runs after the restart.
    Ready(String),
    /// A newer release exists; macOS shows it with a link instead of installing it.
    #[cfg_attr(windows, allow(dead_code))]
    Available(String),
    Current,
    Failed(String),
}

impl Global for Hub {}

impl Hub {
    pub fn new(store: Store, worker: Worker, tx: UnboundedSender<Msg>, signed_in: bool, offscreen: bool) -> Hub {
        Hub {
            settings: Settings::load(&store),
            history: History::load(&store),
            store,
            worker,
            tx,
            info: Info::default(),
            signed_in,
            signing_in: false,
            attempt: 0,
            next_id: 0,
            requests: Vec::new(),
            after_sign_in: None,
            quick: None,
            main: None,
            release_task: None,
            draft: None,
            offscreen,
            dark: false,
            pending_files: Vec::new(),
            save_history: None,
            update: UpdateState::Idle,
            update_task: None,
        }
    }

    pub fn next_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn new_request(&mut self, owner: Owner) -> u64 {
        let id = self.next_id();
        self.requests.retain(|(o, _)| *o != owner);
        self.requests.push((owner, id));
        id
    }

    pub fn cancel_request(&mut self, owner: Owner) {
        self.requests.retain(|(o, _)| *o != owner);
    }

    fn take_owner(&mut self, id: u64) -> Option<Owner> {
        let owner = self.requests.iter().find(|(_, i)| *i == id).map(|(o, _)| *o);
        self.requests.retain(|(_, i)| *i != id);
        owner
    }

    pub fn translate_job(&self, id: u64, text: String, choice: String) -> Job {
        let s = &self.settings;
        Job::Translate { id, text, choice, source: s.source.clone(), pair: (s.main.clone(), s.second.clone()), formality: s.formality.clone() }
    }

    pub fn write_job(&self, id: u64, mode: WriteMode, text: String) -> Job {
        let s = &self.settings;
        Job::Write { id, mode, text, lang: s.write_lang.clone(), style: s.write_style.clone(), tone: s.write_tone.clone() }
    }

    pub fn save_settings(&self) {
        self.settings.save(&self.store);
    }

    /// The target languages the account offers, in DeepL Rust's order.
    pub fn targets(&self) -> Vec<String> {
        let server = &self.info.targets;
        let supported = |code: &str| server.is_empty() || server.iter().any(|s| s.eq_ignore_ascii_case(code));
        let mut codes: Vec<String> = lang::LANGUAGES.iter().map(|(c, _)| c.to_string()).filter(|c| supported(c)).collect();
        for code in server {
            if !codes.iter().any(|c| c.eq_ignore_ascii_case(code)) {
                codes.push(code.clone());
            }
        }
        codes
    }

    pub fn auto_label(&self) -> String {
        i18n::fmt2("lang.auto_pair", &short(&self.settings.main), &short(&self.settings.second))
    }

    pub fn style_label(&self) -> Option<String> {
        STYLE_KEYS.contains(&self.settings.write_style.as_str()).then(|| style_name(&self.settings.write_style))
    }

    pub fn tone_label(&self) -> Option<String> {
        TONE_KEYS.contains(&self.settings.write_tone.as_str()).then(|| tone_name(&self.settings.write_tone))
    }

    /// A language list as DeepL groups it: suggested languages first, then all.
    /// `current` is the list's chosen code; `auto` renames the Auto row (the mini window shows
    /// the language Auto picked).
    pub fn lang_groups(&self, kind: ListKind, auto: Option<String>) -> Vec<SearchableGroup<Lang>> {
        let s = &self.settings;
        let row = |code: &str, name: String| Lang { code: code.to_string().into(), name: name.into() };
        let usual: Vec<String> = [s.main.clone(), s.second.clone()].into_iter().chain(s.recent.clone()).collect();
        let mut seen: Vec<String> = Vec::new();
        let mut suggest = |codes: Vec<String>| -> Vec<Lang> {
            let mut out = Vec::new();
            for code in codes {
                if !seen.contains(&code) {
                    seen.push(code.clone());
                    out.push(row(&code, lang::name(&code)));
                }
            }
            out
        };
        let all_targets = || self.targets().into_iter().map(|c| row(&c, lang::name(&c))).collect::<Vec<_>>();
        let (suggested, all): (Vec<Lang>, Vec<Lang>) = match kind {
            ListKind::Target => {
                let mut first = vec![row("auto", auto.unwrap_or_else(|| self.auto_label()))];
                first.extend(suggest(usual));
                (first, all_targets())
            }
            ListKind::FileTarget | ListKind::ImageTarget => (suggest(usual), all_targets()),
            ListKind::Main | ListKind::Second => (Vec::new(), all_targets()),
            ListKind::Source => {
                let mut first = vec![row("auto", i18n::tr("lang.detect"))];
                first.extend(suggest(s.recent.iter().map(|c| lang::base(c)).collect()));
                (first, lang::sources().into_iter().map(|(c, n)| row(&c, n)).collect())
            }
            ListKind::WriteLang => (
                vec![row("auto", i18n::tr("lang.detect"))],
                lang::WRITE_LANGUAGES.iter().map(|c| row(c, lang::name(c))).collect(),
            ),
        };
        let mut groups = Vec::new();
        if !suggested.is_empty() {
            groups.push(SearchableGroup::new(i18n::tr("lang.suggested")).items(suggested));
        }
        groups.push(SearchableGroup::new(i18n::tr("lang.all")).items(all));
        groups
    }

    pub fn current(&self, kind: ListKind) -> String {
        let s = &self.settings;
        match kind {
            ListKind::Source => s.source.clone(),
            ListKind::Target => s.target.clone(),
            ListKind::WriteLang => s.write_lang.clone(),
            ListKind::Main => s.main.clone(),
            ListKind::Second => s.second.clone(),
            ListKind::FileTarget | ListKind::ImageTarget => s.recent.first().cloned().unwrap_or_else(|| s.main.clone()),
        }
    }

    pub fn copy(&self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        clip::write(std::ptr::null_mut(), text)
    }
}

pub fn short(code: &str) -> String {
    let name = lang::name(code);
    name.split(" (").next().unwrap_or(&name).to_lowercase()
}

pub fn seconds(millis: u64) -> String {
    i18n::fmt1("unit.sec", &format!("{:.2}", millis as f64 / 1000.0))
}

pub fn hub(cx: &App) -> &Hub {
    cx.global::<Hub>()
}

pub fn hub_mut(cx: &mut App) -> &mut Hub {
    cx.global_mut::<Hub>()
}

/// Runs `f` on the mini window, if it exists. Never call it from inside the mini window's update.
pub fn with_quick(cx: &mut App, f: impl FnOnce(&mut QuickView, &mut Window, &mut Context<QuickView>)) {
    let Some((handle, view)) = hub(cx).quick.clone() else { return };
    let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| f(v, window, cx)));
}

/// Runs `f` on the main window, if it exists. Never call it from inside the main window's update.
pub fn with_main(cx: &mut App, f: impl FnOnce(&mut MainView, &mut Window, &mut Context<MainView>)) {
    let Some((handle, view)) = hub(cx).main.clone() else { return };
    let _ = handle.update(cx, |_, window, cx| view.update(cx, |v, cx| f(v, window, cx)));
}

/// Runs Win32 calls that make Windows message a window at once (moving, showing, hiding,
/// activating). They must run outside GPUI's own update: inside it GPUI cannot take in the news
/// those messages carry, and the window keeps drawing at its old size or misses its activation.
pub fn later(cx: &App, f: impl FnOnce() + 'static) {
    cx.spawn(async move |_: &mut AsyncApp| f()).detach();
}

pub fn send(job: Job, cx: &App) {
    hub(cx).worker.send(job);
}

/// The proxy password, encrypted with DPAPI like the sign-in.
pub const PROXY_SECRET: &str = "proxy.bin";

pub fn push_hook_config(cx: &App) {
    let s = &hub(cx).settings;
    hook::GESTURE_ON.store(s.gesture, std::sync::atomic::Ordering::SeqCst);
    hook::configure(hook::Config {
        inject_copy: s.inject_copy,
        blocked_apps: s.blocked_apps.clone(),
        write_hotkey: s.write_hotkey,
        screen_hotkey: s.screen_hotkey,
        replace_hotkey: s.replace_hotkey,
    });
    deepl_rust_core::sys::ocr::set_languages(&s.ocr_langs);
    let password = if s.proxy_user.is_empty() { Vec::new() } else { hub(cx).store.read_secret(PROXY_SECRET).unwrap_or_default() };
    deepl_rust_core::net::http::set_proxy(&s.proxy, &s.proxy_user, &String::from_utf8_lossy(&password));
    hook::set_tooltip(&i18n::tr(if !hub(cx).signed_in {
        "tray.sign_in"
    } else if !s.gesture {
        "tray.off"
    } else {
        "tray.ready"
    }));
}

pub fn set_ui_language(code: &str, cx: &mut App) {
    let canonical = i18n::set(code);
    {
        let h = hub_mut(cx);
        h.settings.ui_lang = canonical.to_string();
        h.save_settings();
    }
    push_hook_config(cx);
    let label = i18n::tr("shell.translate_with");
    std::thread::spawn(move || install::relabel(&label));
    cx.defer(|cx| {
        with_quick(cx, |v, window, cx| v.language_changed(window, cx));
        with_main(cx, |v, window, cx| v.language_changed(window, cx));
        cx.refresh_windows();
    });
}

pub fn apply_theme(cx: &mut App) {
    let (theme, size) = {
        let s = &hub(cx).settings;
        (s.theme.clone(), s.font_size)
    };
    let dark = match theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => win::system_dark(),
    };
    hub_mut(cx).dark = dark;
    let look = current_look(cx);
    look::set_menus_dark(dark);
    crate::theme::apply(dark, if size >= 18 { 15. } else if size <= 14 { 13. } else { 14. }, look, cx);
    let backdrop = main_backdrop(cx);
    with_main(cx, move |_, window, _| window.set_background_appearance(backdrop));
    cx.refresh_windows();
}

/// The accent and Mica as the settings ask and this Windows allows.
fn current_look(cx: &App) -> crate::theme::Look {
    let s = &hub(cx).settings;
    crate::theme::Look {
        accent: if s.accent == "windows" { look::accent_palette() } else { None },
        mica: s.mica && !hub(cx).offscreen && look::mica_supported(),
    }
}

/// What DWM draws behind the main window.
pub fn main_backdrop(cx: &App) -> WindowBackgroundAppearance {
    if current_look(cx).mica { WindowBackgroundAppearance::MicaBackdrop } else { WindowBackgroundAppearance::Opaque }
}

/// Checks for EcoQoS a second later, once a hide or release has settled.
pub fn efficiency_soon(cx: &App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(Duration::from_secs(1)).await;
        cx.update(|cx| update_efficiency(cx));
    })
    .detach();
}

/// EcoQoS while nothing but the tray is there: no main window and the mini window hidden.
pub fn update_efficiency(cx: &App) {
    let h = hub(cx);
    let quick_shown = h.quick.as_ref().is_some_and(|(_, quick)| quick.read(cx).is_shown());
    look::set_efficiency(h.main.is_none() && !quick_shown && !h.offscreen);
}

/// Remembers a translation or a rewrite; the file is written a moment later.
pub fn remember(kind: &str, source: &str, result: &str, from: &str, to: &str, cx: &mut App) {
    let h = hub(cx);
    if !h.settings.history || source.trim().is_empty() || result.trim().is_empty() {
        return;
    }
    let limit = h.settings.history_limit;
    hub_mut(cx).history.add(
        Entry {
            id: 0,
            time: deepl_rust_core::util::now(),
            kind: kind.into(),
            source: source.into(),
            result: result.into(),
            from: from.into(),
            to: to.into(),
            starred: false,
        },
        limit,
    );
    history_changed(cx);
}

pub fn history_changed(cx: &mut App) {
    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(Duration::from_secs(2)).await;
        cx.update(flush_history);
    });
    hub_mut(cx).save_history = Some(task);
    cx.defer(|cx| with_main(cx, |v, _, cx| v.history_changed(cx)));
}

pub fn flush_history(cx: &mut App) {
    let h = hub_mut(cx);
    let store = h.store.clone();
    h.history.save(&store);
}

/// A short message in whichever window is on screen.
pub fn toast(text: &str, cx: &mut App) {
    let text = text.to_string();
    cx.defer(move |cx| {
        with_quick(cx, |v, _, cx| v.toast(&text, cx));
        with_main(cx, |v, _, cx| v.toast(&text, cx));
    });
}

pub fn start_sign_in(cx: &mut App) {
    let h = hub_mut(cx);
    if h.signing_in {
        h.signing_in = false;
        h.worker.cancelled.store(h.attempt, std::sync::atomic::Ordering::SeqCst);
    } else {
        h.attempt += 1;
        h.signing_in = true;
        let attempt = h.attempt;
        h.worker.send(Job::SignIn { attempt });
        toast(&i18n::tr("toast.opening_browser"), cx);
    }
    account_changed(cx);
}

pub fn account_changed(cx: &mut App) {
    push_hook_config(cx);
    cx.defer(|cx| {
        with_quick(cx, |v, window, cx| v.account_changed(window, cx));
        with_main(cx, |v, window, cx| v.account_changed(window, cx));
    });
}

/// Runs `f` on the main window, making the window first if it does not exist yet. The main
/// window is made on first use, not at start: a start in the tray needs only the mini window.
pub fn show_main(cx: &mut App, f: impl FnOnce(&mut MainView, &mut Window, &mut Context<MainView>) + 'static) {
    hub_mut(cx).release_task = None;
    if hub(cx).main.is_none() {
        let started = std::time::Instant::now();
        if let Err(e) = crate::create_main(cx) {
            hub(cx).store.log(&format!("main window not made: {e}"));
            return;
        }
        hub(cx).store.log(&format!("main window made in {} ms", started.elapsed().as_millis()));
    }
    with_main(cx, f);
}

/// How long a hidden main window is kept ready before its memory is given back.
const RELEASE_AFTER: std::time::Duration = std::time::Duration::from_secs(180);

/// After the main window goes to the tray: a reopen within a few minutes is instant; after that
/// the window is closed for real and Windows gets its memory (GPU surfaces, text layouts) back.
pub fn release_main_later(cx: &mut App) {
    if hub(cx).offscreen {
        return;
    }
    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(RELEASE_AFTER).await;
        cx.update(release_main_now);
    });
    hub_mut(cx).release_task = Some(task);
}

/// Closes the hidden main window for real, unless it is in view or still working.
pub fn release_main_now(cx: &mut App) {
    let Some((handle, view)) = hub(cx).main.clone() else { return };
    if view.read(cx).is_shown() || view.read(cx).is_working() {
        return;
    }
    let draft = view.update(cx, |v, cx| {
        v.remember_size(cx);
        v.draft(cx)
    });
    hub(cx).save_settings();
    let h = hub_mut(cx);
    h.draft = Some(draft);
    h.main = None;
    let _ = handle.update(cx, |_, window, _| window.remove_window());
    hub(cx).store.log("main window released");
    later(cx, deepl_rust_core::util::trim_memory);
    efficiency_soon(cx);
}

pub fn open_main(page: usize, cx: &mut App) {
    cx.defer(move |cx| show_main(cx, move |v, window, cx| v.open(page, window, cx)));
}

/// Files from File Explorer arrive one start at a time (Explorer runs the command once per
/// selected file); those that come within a moment of each other are opened as one batch.
fn queue_files(files: Vec<PathBuf>, cx: &mut App) {
    let first = hub(cx).pending_files.is_empty();
    hub_mut(cx).pending_files.extend(files);
    if first {
        cx.spawn(async move |cx: &mut AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(400)).await;
            cx.update(|cx| {
                let batch = std::mem::take(&mut hub_mut(cx).pending_files);
                open_files(batch, cx);
            });
        })
        .detach();
    }
}

/// Files to translate, from File Explorer or a second start.
pub fn open_files(files: Vec<PathBuf>, cx: &mut App) {
    cx.defer(move |cx| show_main(cx, move |v, window, cx| v.files_given(files, window, cx)));
}

/// A Windows notification (toast) in the notification centre. Only for news that arrives while
/// no DeepL Rust window is in front: inside the app the in-window toast says it.
pub fn notify(tag: &str, title: String, body: String, actions: Vec<(String, String)>, cx: &App) {
    if !hub(cx).settings.notifications || hub(cx).offscreen {
        return;
    }
    cx.show_system_notification(SystemNotification {
        tag: tag.to_string().into(),
        title: title.into(),
        body: body.into(),
        actions: actions.into_iter().map(|(id, label)| SystemNotificationAction { id: id.into(), label: label.into() }).collect(),
    });
}

/// After an update restarted DeepL Rust: which version it is now, with a link to what changed.
pub fn notify_updated(cx: &App) {
    notify(
        "updated",
        i18n::fmt1("notify.updated", &update::current_version()),
        i18n::tr("notify.updated_body"),
        vec![("whats-new".into(), i18n::tr("notify.whats_new"))],
        cx,
    );
}

/// A click on a toast or one of its buttons. Action ids: `open:<path>`, `reveal:<path>`,
/// `whats-new`; the body of a file toast shows the files page.
pub fn notification_response(response: SystemNotificationResponse, cx: &mut App) {
    match response.action_id.as_deref() {
        Some(action) if action.starts_with("open:") => {
            shell::open_path(std::path::Path::new(&action["open:".len()..]));
        }
        Some(action) if action.starts_with("reveal:") => {
            shell::show_in_folder(std::path::Path::new(&action["reveal:".len()..]));
        }
        Some("whats-new") => {
            shell::open_url(&update::releases_page());
        }
        _ if response.tag.starts_with("file") => open_main(3, cx),
        _ => {}
    }
}

pub fn open_settings(section: usize, cx: &mut App) {
    cx.defer(move |cx| show_main(cx, move |v, window, cx| v.open_settings(section, window, cx)));
}

pub fn open_translator_with(source: String, result: Option<String>, cx: &mut App) {
    cx.defer(move |cx| show_main(cx, move |v, window, cx| v.translate_text(source, result, window, cx)));
}

pub fn open_write_with(source: String, result: Option<String>, cx: &mut App) {
    cx.defer(move |cx| show_main(cx, move |v, window, cx| v.write_text(source, result, window, cx)));
}

pub fn translate_clipboard(cx: &mut App) {
    let text = clip::read_now().filter(|t| !t.trim().is_empty());
    let gesture = Gesture { trigger: Trigger::Gesture, text, private: clip::is_private(), source_window: 0, anchor: win::cursor(), millis_to_text: 0, injected: false };
    cx.defer(move |cx| with_quick(cx, |v, window, cx| v.on_gesture(gesture, window, cx)));
}

/// The owner draws a frame on screen; the text inside it is read and translated.
pub fn screen_capture(cx: &mut App) {
    if !hub(cx).signed_in {
        toast(&i18n::tr("toast.sign_in_first"), cx);
        open_settings(5, cx);
        return;
    }
    cx.defer(|cx| {
        with_quick(cx, |v, _, cx| v.hide(cx));
        with_main(cx, |v, _, cx| v.hide_for_capture(cx));
    });
    let tx = hub(cx).tx.clone();
    cx.spawn(async move |cx: &mut AsyncApp| {
        // The windows must be gone from the screen before the screen is frozen.
        cx.background_executor().timer(Duration::from_millis(150)).await;
        let shot = cx.background_executor().spawn(async { capture::pick_area() }).await;
        cx.update(|cx| with_main(cx, |v, _, cx| v.restore_after_capture(cx)));
        let Some(shot) = shot else { return };
        let anchor = (shot.rect.left, shot.rect.bottom);
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let result = ocr::recognize(&shot.bgra, shot.width, shot.height);
            let _ = tx.unbounded_send(Msg::Recognised { result, anchor, millis: started.elapsed().as_millis() as u64 });
        });
    })
    .detach();
}

// ------------------------------------------------------------ updates

/// Where a downloaded release waits until it is put in place.
pub fn update_folder(store: &Store) -> PathBuf {
    store.dir().join("update")
}

/// The first look a minute after start, then every six hours while auto-update is on.
pub fn start_auto_update(cx: &mut App) {
    if hub(cx).offscreen {
        return;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(Duration::from_secs(60)).await;
        loop {
            cx.update(|cx| {
                if hub(cx).settings.auto_update {
                    check_for_update(cx);
                }
            });
            cx.background_executor().timer(Duration::from_secs(6 * 60 * 60)).await;
        }
    })
    .detach();
}

/// Looks for a newer release; if there is one, downloads it, checks it and puts it in place of
/// the running file. The restart follows once no window is open (or at once from the About page).
pub fn check_for_update(cx: &mut App) {
    if matches!(hub(cx).update, UpdateState::Checking | UpdateState::Downloading(_) | UpdateState::Ready(_)) {
        return;
    }
    set_update(UpdateState::Checking, cx);
    let folder = update_folder(&hub(cx).store);
    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        let found = cx.background_executor().spawn(async { update::newer_release() }).await;
        let release = match found {
            Ok(Some(release)) => release,
            Ok(None) => {
                cx.update(|cx| set_update(UpdateState::Current, cx));
                return;
            }
            Err(e) => {
                cx.update(|cx| set_update(UpdateState::Failed(e), cx));
                return;
            }
        };
        let version = release.version.clone();
        // A Mac build replaces itself only through a new .dmg from the releases page.
        if cfg!(not(windows)) {
            cx.update(|cx| {
                hub(cx).store.log(&format!("update {version}: available"));
                set_update(UpdateState::Available(version), cx);
            });
            return;
        }
        cx.update(|cx| {
            hub(cx).store.log(&format!("update {version}: downloading"));
            set_update(UpdateState::Downloading(version.clone()), cx);
        });
        let installed = cx
            .background_executor()
            .spawn(async move {
                let file = update::download(&release, &folder)?;
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                update::install(&file, &exe)
            })
            .await;
        match installed {
            Ok(()) => {
                cx.update(|cx| {
                    hub(cx).store.log(&format!("update {version}: installed, restart pending"));
                    set_update(UpdateState::Ready(version.clone()), cx);
                });
                restart_when_idle(cx).await;
            }
            Err(e) => cx.update(|cx| {
                hub(cx).store.log(&format!("update {version} failed: {e}"));
                set_update(UpdateState::Failed(e), cx);
            }),
        }
    });
    hub_mut(cx).update_task = Some(task);
}

fn set_update(state: UpdateState, cx: &mut App) {
    hub_mut(cx).update = state;
    cx.refresh_windows();
}

/// Restarts into the new version as soon as the owner is not using DeepL Rust: no window shown
/// and no request on its way.
async fn restart_when_idle(cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(Duration::from_secs(20)).await;
        let idle = cx.update(|cx| {
            let h = hub(cx);
            let quick_shown = h.quick.as_ref().map(|(_, q)| q.read(cx).is_shown()).unwrap_or(false);
            let main_shown = h.main.as_ref().map(|(_, m)| m.read(cx).is_shown()).unwrap_or(false);
            !quick_shown && !main_shown && h.requests.is_empty()
        });
        if idle {
            cx.update(restart_for_update);
            return;
        }
    }
}

/// Starts the installed new file and quits; the new copy waits for this one to end.
pub fn restart_for_update(cx: &mut App) {
    let Ok(exe) = std::env::current_exe() else { return };
    let pid = std::process::id().to_string();
    match std::process::Command::new(&exe).args(["--background", "--wait-pid", &pid]).spawn() {
        Ok(_) => {
            hub(cx).store.log("restarting into the update");
            quit(cx);
        }
        Err(e) => {
            hub(cx).store.log(&format!("restart failed: {e}"));
            set_update(UpdateState::Failed(e.to_string()), cx);
        }
    }
}

/// "Install" on the About page of a portable copy: copies it into the install folder, registers
/// it and restarts from there with the main window open. Not offered on Linux.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn install_now(cx: &mut App) {
    let Ok(exe) = std::env::current_exe() else { return };
    match install::install_from(&exe) {
        Ok(installed) => {
            let pid = std::process::id().to_string();
            match std::process::Command::new(&installed).args(["--wait-pid", &pid, "--installed"]).spawn() {
                Ok(_) => {
                    hub(cx).store.log(&format!("installed into {}", installed.display()));
                    quit(cx);
                }
                Err(e) => toast(&i18n::fmt1("err.install", &e.to_string()), cx),
            }
        }
        Err(e) => toast(&i18n::fmt1("err.install", &e), cx),
    }
}

pub fn quit(cx: &mut App) {
    flush_history(cx);
    with_main(cx, |v, _, cx| v.remember_size(cx));
    hub(cx).save_settings();
    hub(cx).store.log("quit");
    hook::stop();
    cx.quit();
}

/// Everything the other threads report ends up here.
pub fn dispatch(msg: Msg, cx: &mut App) {
    match msg {
        Msg::Sys(event) => on_sys(event, cx),
        Msg::Net(event) => on_net(event, cx),
        Msg::Recognised { result, anchor, millis } => match result {
            Ok(text) if !text.trim().is_empty() => {
                hub(cx).store.log(&format!("screen text recognised in {millis} ms"));
                let gesture = Gesture { trigger: Trigger::Gesture, text: Some(text), private: false, source_window: 0, anchor, millis_to_text: millis, injected: false };
                with_quick(cx, |v, window, cx| v.on_gesture(gesture, window, cx));
            }
            Ok(_) => toast(&i18n::tr("toast.no_text_ocr"), cx),
            Err(e) => {
                hub(cx).store.log(&format!("screen recognition failed: {e}"));
                toast(&i18n::fmt1("toast.ocr_error", &e), cx);
            }
        },
    }
}

fn on_sys(event: SysEvent, cx: &mut App) {
    // Anything from the keyboard or the tray may want a window at once: full speed first.
    if !matches!(event, SysEvent::ColorsChanged | SysEvent::ClickOutside) {
        look::set_efficiency(false);
    }
    match event {
        SysEvent::FirstPress => {
            if hub(cx).signed_in {
                send(Job::Warm, cx);
            }
        }
        SysEvent::Gesture(gesture) => with_quick(cx, |v, window, cx| v.on_gesture(gesture, window, cx)),
        SysEvent::ScreenShortcut => screen_capture(cx),
        SysEvent::ClickOutside => with_quick(cx, |v, _, cx| v.clicked_outside(cx)),
        SysEvent::OpenFiles(files) => queue_files(files, cx),
        SysEvent::ColorsChanged => apply_theme(cx),
        SysEvent::HotkeyTaken(label) => {
            hub(cx).store.log(&format!("shortcut {label} is taken by another program"));
            toast(&i18n::fmt1("toast.hotkey_taken", &label), cx);
        }
        SysEvent::Tray(command) => match command {
            TrayCommand::Open => show_main(cx, |v, window, cx| v.open(v.page, window, cx)),
            TrayCommand::TranslateClipboard => translate_clipboard(cx),
            TrayCommand::ScreenCapture => screen_capture(cx),
            TrayCommand::ToggleGesture => {
                let h = hub_mut(cx);
                h.settings.gesture = !h.settings.gesture;
                h.save_settings();
                push_hook_config(cx);
                cx.refresh_windows();
            }
            TrayCommand::Settings => open_settings(0, cx),
            TrayCommand::Write => open_main(1, cx),
            TrayCommand::Quit => quit(cx),
        },
    }
}

fn on_net(event: Event, cx: &mut App) {
    match event {
        Event::Connected(info) => {
            hub_mut(cx).info = info;
            account_changed(cx);
        }
        Event::ConnectFailed { message, need_sign_in } => {
            if need_sign_in {
                hub_mut(cx).signed_in = false;
                account_changed(cx);
            }
            hub(cx).store.log(&format!("connect failed: {message}"));
        }
        Event::SignedIn => {
            let pending = {
                let h = hub_mut(cx);
                h.signed_in = true;
                h.signing_in = false;
                h.after_sign_in.take()
            };
            account_changed(cx);
            toast(&i18n::tr("toast.signed_in"), cx);
            match pending {
                Some(Owner::Quick) => with_quick(cx, |v, window, cx| {
                    v.run(window, cx);
                    v.bring_back(cx);
                }),
                Some(Owner::Main) => with_main(cx, |v, window, cx| v.translate(true, window, cx)),
                Some(Owner::Write) => with_main(cx, |v, window, cx| v.write_run(window, cx)),
                None => {}
            }
        }
        Event::SignInFailed { attempt, message } => {
            let current = {
                let h = hub_mut(cx);
                let current = h.signing_in && h.attempt == attempt;
                if current {
                    h.signing_in = false;
                }
                current
            };
            if current {
                account_changed(cx);
                toast(&message, cx);
            }
        }
        Event::SignedOut => {
            let h = hub_mut(cx);
            h.signed_in = false;
            h.info = Info::default();
            account_changed(cx);
            toast(&i18n::tr("toast.signed_out"), cx);
        }
        Event::Translated { id, text, detected, target, millis, ignored } => {
            let owner = hub_mut(cx).take_owner(id);
            let formality_lost = ignored.iter().any(|p| p == "formality") && hub(cx).settings.formality != "default";
            match owner {
                Some(Owner::Quick) => with_quick(cx, |v, window, cx| v.translated(text, detected, target, window, cx)),
                Some(Owner::Main) => with_main(cx, |v, window, cx| v.translated(text, detected, target, millis, formality_lost, window, cx)),
                _ => {}
            }
        }
        Event::Written { id, text, detected, millis } => {
            let owner = hub_mut(cx).take_owner(id);
            match owner {
                Some(Owner::Quick) => with_quick(cx, |v, window, cx| v.written(text, detected, window, cx)),
                Some(Owner::Write) => with_main(cx, |v, window, cx| v.written(text, detected, millis, window, cx)),
                _ => {}
            }
        }
        Event::Failed { id, message, need_sign_in } => {
            let owner = hub_mut(cx).take_owner(id);
            if need_sign_in {
                let h = hub_mut(cx);
                h.signed_in = false;
                h.after_sign_in = owner;
                account_changed(cx);
            }
            match owner {
                Some(Owner::Quick) => with_quick(cx, |v, window, cx| v.failed(&message, need_sign_in, window, cx)),
                Some(owner) => with_main(cx, |v, window, cx| v.failed(owner, &message, need_sign_in, window, cx)),
                None => {}
            }
        }
        Event::Document { id, state } => with_main(cx, |v, window, cx| v.document(id, state, window, cx)),
        Event::FileText { id, source, text } => with_main(cx, |v, _, cx| v.file_text(id, source, text, cx)),
        Event::Superseded { id } => {
            // Still the window's current request: the newer job that replaced it was another
            // window's, so this window sends its text again instead of waiting forever.
            let owner = hub_mut(cx).take_owner(id);
            match owner {
                Some(Owner::Quick) => with_quick(cx, |v, window, cx| v.run(window, cx)),
                Some(Owner::Main) => with_main(cx, |v, window, cx| v.translate(true, window, cx)),
                Some(Owner::Write) => with_main(cx, |v, window, cx| v.write_run(window, cx)),
                None => {}
            }
        }
    }
}

/// Files dropped on a window or picked in a dialog.
pub fn files_given(files: Vec<PathBuf>, cx: &mut App) {
    cx.defer(move |cx| show_main(cx, move |v, window, cx| v.files_given(files, window, cx)));
}
