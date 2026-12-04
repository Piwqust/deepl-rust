//! The mini window after Ctrl+C+C, laid out as DeepL's MiniDeepLView with its two pages,
//! QuickTranslateMiniDeepLPage and QuickWriteMiniDeepLPage.
//!
//! It is created once, off screen, and later only moved and shown with Win32 calls, so it
//! appears within a frame and never flashes.

use std::time::Duration;

use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::searchable_list::{SearchableGroup, SearchableVec};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, Disableable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use deepl_rust_core::deepl::WriteMode;
use deepl_rust_core::{diff, i18n, lang};
use deepl_rust_core::sys::hook::{self, Gesture, Trigger};
use deepl_rust_core::sys::window as win;
use crate::platform::HWND;

use crate::hub::{self, hub, hub_mut, Lang, ListKind, Owner, STYLE_KEYS, TONE_KEYS};
use crate::theme::pal;
use crate::widgets::{answer_area, button, chip, icon_button, ico, problem, rise, tab, toast, TabType, Toast, Flip, Changes, arrive, EXIT, TOAST_FOR};

gpui_kit::actions!(quick, [CopyResult, EditInApp, ReplaceSource, CloseQuick]);

pub type LangDelegate = SearchableVec<SearchableGroup<Lang>>;
pub type LangSelect = SelectState<LangDelegate>;

/// Ctrl on Windows and Linux, Cmd on macOS. `KeyBinding::new` panics on GPUI's `secondary-`
/// alias (only `KeyBinding::load` resolves it), so the modifier is spelled out per system.
#[cfg(not(target_os = "macos"))]
const COPY: &str = "ctrl-c";
#[cfg(not(target_os = "macos"))]
const EDIT: &str = "ctrl-e";
#[cfg(not(target_os = "macos"))]
const REPLACE: &str = "ctrl-r";
#[cfg(target_os = "macos")]
const COPY: &str = "cmd-c";
#[cfg(target_os = "macos")]
const EDIT: &str = "cmd-e";
#[cfg(target_os = "macos")]
const REPLACE: &str = "cmd-r";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(COPY, CopyResult, Some("Quick")),
        KeyBinding::new(EDIT, EditInApp, Some("Quick")),
        KeyBinding::new(REPLACE, ReplaceSource, Some("Quick")),
        KeyBinding::new("escape", CloseQuick, Some("Quick")),
    ]);
}

#[derive(Clone, PartialEq)]
pub enum Status {
    Idle,
    Busy,
    Done,
    Problem { title: String, text: String, sign_in: bool, retry: bool },
}

pub struct QuickView {
    focus: FocusHandle,
    pub page: usize,
    source: String,
    result: String,
    write_highlights: Vec<std::ops::Range<usize>>,
    /// The language Auto translated into, for the dropdown's label.
    auto_target: String,
    status: Status,
    detected: String,
    source_window: isize,
    anchor: (i32, i32),
    result_box: Entity<TextareaState>,
    target: Entity<LangSelect>,
    style_open: bool,
    style_pick: Option<usize>,
    tone_pick: Option<usize>,
    toast: Option<Toast>,
    copied: bool,
    copied_task: Option<Task<()>>,
    answer_flip: Flip,
    page_changes: Changes<usize>,
    toast_task: Option<Task<()>>,
    blur_task: Option<Task<()>>,
    /// «Перевод при письме» is waiting: the translation goes straight into the source window.
    replace_only: bool,
    /// The size (physical pixels) the window was last fitted to; a different size means the owner
    /// resized it, and it is left alone until it next opens.
    fitted: Option<(i32, i32)>,
    /// The window opened above its anchor: it grows upwards, keeping its bottom edge.
    above: bool,
    pub hwnd: isize,
    _subscriptions: Vec<Subscription>,
}

pub fn lang_select(kind: ListKind, window: &mut Window, cx: &mut App) -> Entity<LangSelect> {
    let groups = hub(cx).lang_groups(kind, None);
    let current: SharedString = hub(cx).current(kind).into();
    let delegate = SearchableVec::new(groups);
    use gpui_kit::component::searchable_list::SearchableListDelegate;
    let index = delegate.position(&current);
    cx.new(|cx| SelectState::new(delegate, index, window, cx).searchable(true))
}

pub fn refresh_select(select: &Entity<LangSelect>, groups: Vec<SearchableGroup<Lang>>, current: String, window: &mut Window, cx: &mut App) {
    let current: SharedString = current.into();
    select.update(cx, |s, cx| {
        s.set_items(SearchableVec::new(groups), window, cx);
        s.set_selected_value(&current, window, cx);
    });
}

impl QuickView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> QuickView {
        let result_box = cx.new(|cx| TextareaState::new(window, cx));
        let target = lang_select(ListKind::Target, window, cx);
        let mut subscriptions = vec![cx.subscribe_in(&target, window, |this, _, event: &SelectEvent<LangDelegate>, window, cx| {
            if let SelectEvent::Confirm(Some(code)) = event {
                let code = code.to_string();
                cx.defer_in(window, move |this, window, cx| this.set_target(&code, window, cx));
            }
            let _ = this;
        })];
        subscriptions.push(cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.lost_focus(cx);
            }
        }));
        let s = &hub(cx).settings;
        QuickView {
            focus: cx.focus_handle(),
            page: 0,
            source: String::new(),
            result: String::new(),
            write_highlights: Vec::new(),
            auto_target: String::new(),
            status: Status::Idle,
            detected: String::new(),
            source_window: 0,
            anchor: (0, 0),
            result_box,
            target,
            style_open: false,
            style_pick: STYLE_KEYS.iter().position(|c| *c == s.write_style),
            tone_pick: TONE_KEYS.iter().position(|c| *c == s.write_tone),
            toast: None,
            copied: false,
            copied_task: None,
            answer_flip: Flip::default(),
            page_changes: Changes::default(),
            toast_task: None,
            blur_task: None,
            replace_only: false,
            fitted: None,
            above: false,
            hwnd: win::hwnd_of(window).map(|h| h as isize).unwrap_or(0),
            _subscriptions: subscriptions,
        }
    }

    fn hwnd(&self) -> HWND {
        self.hwnd as HWND
    }

    pub fn is_shown(&self) -> bool {
        self.hwnd != 0 && win::is_visible(self.hwnd())
    }

    // ------------------------------------------------------------ showing and hiding

    /// After Ctrl+C+C or the rewrite shortcut. The window appears at once; the result follows.
    pub fn on_gesture(&mut self, gesture: Gesture, window: &mut Window, cx: &mut Context<Self>) {
        let page = if gesture.trigger == Trigger::Write { 1 } else { 0 };
        let (opens_window, ignore_empty) = {
            let s = &hub(cx).settings;
            (s.gesture_opens == "window", s.ignore_empty)
        };
        hub(cx).store.log(&format!("{:?}: {} characters after {} ms; DeepL Rust copied: {}; private: {}", gesture.trigger,
            gesture.text.as_ref().map(|t| t.chars().count()).unwrap_or(0), gesture.millis_to_text, gesture.injected, gesture.private));
        // The window to paste into changes only with the content shown: a gesture that is ignored,
        // or whose text goes to the main window, leaves «Заменить» pointing where it pointed.
        let Some(text) = gesture.text else {
            if ignore_empty && !gesture.private {
                return;
            }
            self.source_window = gesture.source_window;
            self.anchor = gesture.anchor;
            self.style_open = false;
            let message = i18n::tr(if gesture.private {
                "problem.private_clipboard"
            } else {
                "problem.empty_clipboard"
            });
            self.source.clear();
            self.result.clear();
            self.page = 0;
            hub_mut(cx).cancel_request(Owner::Quick);
            self.status = Status::Problem { title: i18n::tr("problem.not_copied_title"), text: message, sign_in: false, retry: false };
            self.present(window, cx);
            return;
        };
        if opens_window {
            if page == 1 {
                hub::open_write_with(text, None, cx);
            } else {
                hub::open_translator_with(text, None, cx);
            }
            return;
        }
        self.source_window = gesture.source_window;
        self.anchor = gesture.anchor;
        self.style_open = false;
        self.source = text;
        self.result.clear();
        self.write_highlights.clear();
        self.page = page;
        self.auto_target.clear();
        self.refresh_target(window, cx);
        // «Перевод при письме»: no window unless something goes wrong.
        self.replace_only = gesture.trigger == Trigger::Replace && self.source_window != 0;
        self.run(window, cx);
        if !self.replace_only || self.status != Status::Busy {
            self.replace_only = false;
            self.present(window, cx);
        }
    }

    /// Sends the text to DeepL for the open page.
    pub fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.source.trim().is_empty() {
            return;
        }
        if !hub(cx).signed_in {
            hub_mut(cx).after_sign_in = Some(Owner::Quick);
            self.status = Status::Problem {
                title: i18n::tr("problem.sign_in_title"),
                text: i18n::tr("problem.sign_in_quick_body"),
                sign_in: true,
                retry: false,
            };
            cx.notify();
            return;
        }
        let id = hub_mut(cx).new_request(Owner::Quick);
        self.result.clear();
        self.write_highlights.clear();
        self.detected.clear();
        self.status = Status::Busy;
        let job = if self.page == 1 {
            hub(cx).write_job(id, WriteMode::Rephrase, self.source.clone())
        } else {
            let choice = hub(cx).settings.target.clone();
            hub(cx).translate_job(id, self.source.clone(), choice)
        };
        hub::send(job, cx);
        self.result_box.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    fn present(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        if hub(cx).offscreen || self.hwnd == 0 {
            return;
        }
        let scale = win::dpi_at(self.anchor) as f32 / 96.0;
        let area = win::work_area(self.anchor);
        let (width, height) = if hub(cx).settings.popup_fit {
            let (w, h) = self.fit_size(area, scale, window);
            ((w * scale) as i32, (h * scale) as i32)
        } else {
            let s = &hub(cx).settings;
            ((s.popup_width as f32 * scale) as i32, (s.popup_height as f32 * scale) as i32)
        };
        let (x, y) = win::place_near(self.anchor, (width, height), area, (8.0 * scale) as i32);
        self.above = y < self.anchor.1;
        self.fitted = Some((width, height));
        let hwnd = self.hwnd;
        hook::watch_clicks(hwnd);
        hub::later(cx, move || {
            win::set_bounds(hwnd as HWND, x, y, width, height);
            // Moving to another monitor may change the scale; set the bounds once more after it.
            win::set_bounds(hwnd as HWND, x, y, width, height);
            win::show_focused(hwnd as HWND, true);
        });
        self.focus.focus(window, cx);
    }

    /// Shows the window again where it was (after the sign-in in the browser).
    pub fn bring_back(&mut self, cx: &mut Context<Self>) {
        if !hub(cx).offscreen && self.is_shown() {
            let hwnd = self.hwnd;
            hub::later(cx, move || win::show_focused(hwnd as HWND, true));
        }
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.style_open = false;
        hook::watch_clicks(0);
        if hub(cx).offscreen || !self.is_shown() {
            return;
        }
        crate::hub::efficiency_soon(cx);
        if !hub(cx).settings.popup_fit {
            // DeepL keeps the size the owner gave the window.
            let rect = win::bounds(self.hwnd());
            let scale = win::dpi(self.hwnd()) as f32 / 96.0;
            {
                let s = &mut hub_mut(cx).settings;
                s.popup_width = ((rect.right - rect.left) as f32 / scale).round().max(MIN_W) as u32;
                s.popup_height = ((rect.bottom - rect.top) as f32 / scale).round().max(320.0) as u32;
            }
            hub(cx).save_settings();
        }
        let hwnd = self.hwnd;
        hub::later(cx, move || win::hide(hwnd as HWND));
    }

    /// The system thread saw a mouse button go down outside the window.
    pub fn clicked_outside(&mut self, cx: &mut Context<Self>) {
        if !hub(cx).settings.popup_hides_on_blur || hub(cx).signing_in || hub(cx).offscreen {
            return;
        }
        if self.is_shown() {
            self.hide(cx);
        }
    }

    // ------------------------------------------------------------ size

    /// The size (logical pixels) that shows the current text whole, as far as the screen allows:
    /// a word or two gets a small window, a page of text a large one that scrolls.
    fn fit_size(&self, area: crate::platform::RECT, scale: f32, window: &mut Window) -> (f32, f32) {
        let area_w = (area.right - area.left) as f32 / scale;
        let area_h = (area.bottom - area.top) as f32 / scale;
        let max_w = (area_w * 0.6).clamp(MIN_W, MAX_W);
        let (chrome_w, chrome_h, min_h) = if self.page == 1 { WRITE_CHROME } else { TRANSLATE_CHROME };
        let max_h = (area_h * 0.85).max(min_h);
        let text = if self.status == Status::Done && !self.result.is_empty() { &self.result } else { &self.source };
        let problem = matches!(self.status, Status::Problem { .. });
        let text = text.trim_end();
        if problem || text.is_empty() {
            let h = if problem { chrome_h + PROBLEM_H } else { min_h };
            return (MIN_W, h.max(min_h).min(max_h));
        }
        let text: SharedString = text.replace("\r\n", "\n").replace('\r', "\n").into();
        let (longest, total, _) = measure(&text, None, window);
        // A wide, low block reads best: about three times as wide as high, never wider than the
        // longest line or the screen allows.
        let ideal = (total * LINE * 3.0).sqrt();
        let content_w = ideal.min(longest + 4.0).max(MIN_W - chrome_w).min(max_w - chrome_w);
        // A little narrower than the real box, so that a rounding difference adds a line of
        // space rather than a scroll bar.
        let (_, _, lines) = measure(&text, Some(content_w - 6.0), window);
        let mut h = chrome_h + (lines.max(1) as f32 * LINE).max(LINE * 2.0);
        if self.page == 1 && self.style_open {
            h = h.max(STYLE_PANEL_H);
        }
        (content_w + chrome_w, h.max(min_h).min(max_h))
    }

    /// Fits a shown window to its text again, after the answer arrived or the page changed.
    fn refit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !hub(cx).settings.popup_fit || hub(cx).offscreen || !self.is_shown() {
            return;
        }
        let rect = win::bounds(self.hwnd());
        let (cur_w, cur_h) = (rect.right - rect.left, rect.bottom - rect.top);
        if let Some((w, h)) = self.fitted {
            if (cur_w - w).abs() > 2 || (cur_h - h).abs() > 2 {
                return;
            }
        }
        let scale = win::dpi(self.hwnd()) as f32 / 96.0;
        let area = win::work_area((rect.left + cur_w / 2, rect.top + cur_h / 2));
        let (w, h) = self.fit_size(area, scale, window);
        let (w, h) = ((w * scale) as i32, (h * scale) as i32);
        if (w, h) == (cur_w, cur_h) {
            return;
        }
        let gap = (8.0 * scale) as i32;
        let x = rect.left.min(area.right - w - gap).max(area.left + gap);
        let y = if self.above { rect.bottom - h } else { rect.top };
        let y = y.min(area.bottom - h - gap).max(area.top + gap);
        self.fitted = Some((w, h));
        let hwnd = self.hwnd;
        hub::later(cx, move || win::set_bounds(hwnd as HWND, x, y, w, h));
    }

    fn lost_focus(&mut self, cx: &mut Context<Self>) {
        if !hub(cx).settings.popup_hides_on_blur || hub(cx).signing_in || hub(cx).offscreen {
            return;
        }
        // A click inside may briefly bounce the focus; look once more a moment later.
        self.blur_task = Some(cx.spawn(async move |this: WeakEntity<QuickView>, cx: &mut AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(60)).await;
            let _ = this.update(cx, |this, cx| {
                if this.is_shown() && win::foreground() != this.hwnd() {
                    this.hide(cx);
                }
            });
        }));
    }

    // ------------------------------------------------------------ answers

    pub fn translated(&mut self, text: String, detected: Option<String>, target: String, window: &mut Window, cx: &mut Context<Self>) {
        self.auto_target = target.clone();
        self.result = text.clone();
        self.status = Status::Done;
        self.result_box.update(cx, |s, cx| s.set_value(text.clone(), window, cx));
        self.refresh_target(window, cx);
        let from = detected.unwrap_or_default();
        hub::remember("translate", &self.source.clone(), &text, &from, &target, cx);
        cx.notify();
        self.refit(window, cx);
        if std::mem::take(&mut self.replace_only) {
            if hub(cx).copy(&text) {
                let target = self.source_window;
                std::thread::spawn(move || win::paste_into(target as HWND));
                hub(cx).store.log("translation replaced the selection");
            } else {
                self.toast(&i18n::tr("toast.clipboard_busy"), cx);
                self.present(window, cx);
            }
        }
    }

    pub fn written(&mut self, text: String, detected: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.write_highlights = diff::changed_ranges(&self.source, &text);
        self.result = text.clone();
        self.status = Status::Done;
        self.detected = detected.as_deref().map(|c| i18n::fmt1("write.detected", &lang::name(c))).unwrap_or_default();
        let code = detected.unwrap_or_default();
        hub::remember("rephrase", &self.source.clone(), &text, &code, &code, cx);
        cx.notify();
        self.refit(window, cx);
    }

    pub fn failed(&mut self, message: &str, need_sign_in: bool, window: &mut Window, cx: &mut Context<Self>) {
        let title = i18n::tr(if need_sign_in {
            "problem.signed_out"
        } else if self.page == 1 {
            "problem.write_failed"
        } else {
            "problem.translate_failed"
        });
        self.status = Status::Problem { title, text: message.into(), sign_in: need_sign_in, retry: true };
        cx.notify();
        if std::mem::take(&mut self.replace_only) {
            self.present(window, cx);
        } else {
            self.refit(window, cx);
        }
    }

    pub fn account_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_target(window, cx);
        cx.notify();
    }

    pub fn language_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_target(window, cx);
        cx.notify();
    }

    // ------------------------------------------------------------ actions

    fn set_target(&mut self, code: &str, window: &mut Window, cx: &mut Context<Self>) {
        {
            let s = &mut hub_mut(cx).settings;
            s.target = code.to_string();
            s.note_recent(code);
        }
        hub(cx).save_settings();
        self.auto_target.clear();
        self.refresh_target(window, cx);
        cx.defer(|cx| hub::with_main(cx, |v, window, cx| v.refresh_lists(window, cx)));
        self.run(window, cx);
        self.focus.focus(window, cx);
    }

    pub fn refresh_target(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let auto = (hub(cx).settings.target == "auto" && !self.auto_target.is_empty())
            .then(|| i18n::fmt1("lang.auto_picked", &lang::name(&self.auto_target)));
        let groups = hub(cx).lang_groups(ListKind::Target, auto);
        let current = hub(cx).settings.target.clone();
        refresh_select(&self.target, groups, current, window, cx);
    }

    fn choose_page(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if page == self.page {
            return;
        }
        self.page = page;
        self.style_open = false;
        self.run(window, cx);
        self.refit(window, cx);
    }

    fn on_copy(&mut self, _: &CopyResult, _: &mut Window, cx: &mut Context<Self>) {
        if self.status == Status::Done && hub(cx).copy(&self.result) {
            self.toast(&i18n::tr("toast.copied"), cx);
            // The icon answers where the click was; Ctrl+C gets the same tick.
            self.copied = true;
            self.copied_task = Some(cx.spawn(async move |this: WeakEntity<QuickView>, cx: &mut AsyncApp| {
                cx.background_executor().timer(Duration::from_millis(1500)).await;
                let _ = this.update(cx, |this, cx| {
                    this.copied = false;
                    cx.notify();
                });
            }));
        }
    }

    fn on_close(&mut self, _: &CloseQuick, _: &mut Window, cx: &mut Context<Self>) {
        if self.style_open {
            self.style_open = false;
            cx.notify();
        } else {
            self.hide(cx);
        }
    }

    fn on_replace(&mut self, _: &ReplaceSource, _: &mut Window, cx: &mut Context<Self>) {
        if self.status != Status::Done || self.result.is_empty() {
            return;
        }
        if self.source_window == 0 {
            self.toast(&i18n::tr("btn.replace_disabled_tip"), cx);
            return;
        }
        if !hub(cx).copy(&self.result) {
            self.toast(&i18n::tr("toast.clipboard_busy"), cx);
            return;
        }
        self.hide(cx);
        let target = self.source_window;
        std::thread::spawn(move || win::paste_into(target as HWND));
        hub(cx).store.log("result pasted back");
    }

    fn on_edit(&mut self, _: &EditInApp, _: &mut Window, cx: &mut Context<Self>) {
        let source = self.source.clone();
        let result = (self.status == Status::Done && !self.result.is_empty()).then(|| self.result.clone());
        self.hide(cx);
        if self.page == 1 {
            hub::open_write_with(source, result, cx);
        } else {
            hub::open_translator_with(source, result, cx);
        }
    }

    fn apply_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        {
            let s = &mut hub_mut(cx).settings;
            s.write_style = self.style_pick.and_then(|i| STYLE_KEYS.get(i)).map(|c| c.to_string()).unwrap_or_else(|| "default".into());
            s.write_tone = self.tone_pick.and_then(|i| TONE_KEYS.get(i)).map(|c| c.to_string()).unwrap_or_else(|| "default".into());
        }
        hub(cx).save_settings();
        self.style_open = false;
        cx.defer(|cx| hub::with_main(cx, |v, window, cx| v.refresh_lists(window, cx)));
        self.run(window, cx);
        self.refit(window, cx);
    }

    pub fn toast(&mut self, text: &str, cx: &mut Context<Self>) {
        let n = self.toast.as_ref().map(|t| t.n + 1).unwrap_or(0);
        self.toast = Some(Toast { text: text.to_string().into(), n, leaving: false });
        self.toast_task = Some(cx.spawn(async move |this: WeakEntity<QuickView>, cx: &mut AsyncApp| {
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

    // ------------------------------------------------------------ self-test

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn test_show(&mut self, page: usize, source: &str, result: Option<&str>, style_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.source = source.to_string();
        self.source_window = 1;
        self.style_open = style_open;
        match result {
            Some(text) => {
                self.result = text.to_string();
                self.status = Status::Done;
                if page == 0 {
                    self.write_highlights.clear();
                    self.auto_target = "DE".into();
                    self.result_box.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
                    self.refresh_target(window, cx);
                } else {
                    self.write_highlights = diff::changed_ranges(&self.source, text);
                    self.detected = i18n::fmt1("write.detected", &lang::name("EN"));
                }
            }
            None => {
                self.write_highlights.clear();
                self.status = Status::Busy;
            }
        }
        cx.notify();
        if hub(cx).settings.popup_fit && self.hwnd != 0 {
            // Off screen, in place: the self-test photographs the fitted size.
            let rect = win::bounds(self.hwnd());
            let scale = win::dpi(self.hwnd()) as f32 / 96.0;
            let area = crate::platform::RECT { left: 0, top: 0, right: (1920.0 * scale) as i32, bottom: (1040.0 * scale) as i32 };
            let (w, h) = self.fit_size(area, scale, window);
            let hwnd = self.hwnd;
            hub::later(cx, move || win::set_bounds(hwnd as HWND, rect.left, rect.top, (w * scale) as i32, (h * scale) as i32));
        }
    }

    // ------------------------------------------------------------ drawing
    //
    // DeepL's MiniDeepLView value for value: margins 12, the tab pill with a 1 px Border.Default
    // frame, radius 8 and padding 2; the translation box with radius 6 and 8,8,4,8 padding; Basic
    // «Скопировать» and «Редактировать», Primary «Заменить».

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let write_ok = { let h = hub(cx); !h.signed_in || h.info.write || h.info.targets.is_empty() };
        let tab_defs = [(i18n::tr("tab.translator"), "translate"), (i18n::tr("tab.write"), "write")];
        let tabs: Vec<_> = tab_defs
            .into_iter()
            .enumerate()
            .map(|(i, (label, icon))| {
                let t = tab(ElementId::NamedInteger("quick-tab".into(), i as u64), &label, icon, self.page == i, 34., TabType::Ui, p);
                let t = if i == 1 && !write_ok {
                    let tip = i18n::tr("write.unavailable");
                    t.opacity(0.4).tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                } else {
                    t.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.choose_page(i, window, cx)))
                };
                div().p(px(2.)).child(t)
            })
            .collect();
        let settings_tip = i18n::tr("menu.settings");
        let close_tip = i18n::tr("btn.close");
        h_flex()
            .w_full()
            .p(px(12.))
            .items_center()
            .child(img("app/logo.png").size(px(20.)).rounded(px(5.)).mr(px(8.)))
            .child(h_flex().flex_none().p(px(2.)).rounded(px(10.)).bg(p.surface).border_1().border_color(p.border).children(tabs))
            // The empty part of the header moves the window.
            .child(div().id("quick-drag").flex_1().h(px(38.)).on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move()))
            .child(icon_button("quick-settings", "settings", settings_tip).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.hide(cx);
                hub::open_settings(0, cx);
            })))
            .child(div().w(px(8.)))
            .child(
                icon_button("quick-close", "close", close_tip.clone())
                    .tooltip_with_action(close_tip, &CloseQuick, Some("Quick"))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.hide(cx))),
            )
    }

    fn problem_box(&self, title: &str, text: &str, sign_in: bool, retry: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        // Red only for a real failure; "sign in" is a step, not a fault.
        problem(title, text, p, retry && !sign_in).child(
            h_flex()
                .gap(px(8.))
                .pt(px(8.))
                .when(sign_in, |this| {
                    this.child(button("quick-sign-in", i18n::tr("btn.sign_in")).primary().on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        hub_mut(cx).after_sign_in = Some(Owner::Quick);
                        hub::start_sign_in(cx);
                    })))
                })
                .when(!sign_in && retry, |this| {
                    this.child(button("quick-retry", i18n::tr("btn.retry")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.run(window, cx))))
                })
                .when(!sign_in, |this| {
                    this.child(button("quick-open", i18n::tr("btn.open_app")).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.on_edit(&EditInApp, window, cx))))
                }),
        )
        .with_animation("quick-problem", Animation::new(crate::widgets::ENTER).with_easing(crate::widgets::ease_enter), |el, d| el.opacity(d))
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.status == Status::Done && !self.result.is_empty();
        let can_replace = ready && self.source_window != 0;
        let replace_tip = i18n::tr(if self.source_window != 0 { "btn.replace_tip" } else { "btn.replace_disabled_tip" });
        h_flex()
            .w_full()
            .pt(px(12.))
            .child(
                button("quick-copy", i18n::tr("btn.copy"))
                    .icon(ico(if self.copied { "check" } else { "copy" }))
                    .disabled(!ready)
                    .tooltip_with_action(i18n::tr("btn.copy_result"), &CopyResult, Some("Quick"))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.on_copy(&CopyResult, window, cx))),
            )
            .child(div().w(px(10.)))
            .child(
                button("quick-edit", i18n::tr("btn.edit_in_app"))
                    .icon(ico("app-edit"))
                    .disabled(self.source.is_empty())
                    .tooltip_with_action(i18n::tr("btn.edit_in_app_tip"), &EditInApp, Some("Quick"))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.on_edit(&EditInApp, window, cx))),
            )
            .child(div().flex_1())
            .child(
                button("quick-replace", i18n::tr("btn.replace"))
                    .primary()
                    .icon(ico("replace"))
                    .disabled(!can_replace)
                    .tooltip_with_action(replace_tip, &ReplaceSource, Some("Quick"))
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.on_replace(&ReplaceSource, window, cx))),
            )
    }

    /// Surface card with 1px Border.Default frame and 10px radius; the answer fades to 0.2 under the
    /// spinner ring while a new request is in flight.
    fn result_box(&self, content: AnyElement, cx: &App) -> impl IntoElement {
        let p = pal(cx);
        let busy = self.status == Status::Busy;
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .rounded(px(10.))
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .p(px(2.))
            .overflow_hidden()
            .child(answer_area(content, busy, &self.answer_flip, p))
    }

    fn translator(&self, menu_h: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let top = h_flex().pb(px(10.)).child(
            Select::new(&self.target)
                .w(px(270.))
                .h(px(38.))
                .menu_width(px(300.))
                .menu_max_h(menu_h)
                .search_placeholder(i18n::tr("lang.search"))
                .highlight_matches(true),
        );
        if let Status::Problem { title, text, sign_in, retry } = &self.status {
            return v_flex().size_full().min_h_0().child(top).child(self.problem_box(title, text, *sign_in, *retry, cx)).into_any_element();
        }
        let shown = div()
            .size_full()
            .pr(px(4.))
            .child(Textarea::new(&self.result_box).appearance(false).readonly(true).h_full().text_size(px(16.)).line_height(px(24.)))
            .into_any_element();
        v_flex().size_full().min_h_0().child(top).child(self.result_box(shown, cx)).child(self.footer(cx)).into_any_element()
    }

    fn write_result(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let highlight = HighlightStyle { color: Some(p.change), background_color: Some(p.change_soft), ..Default::default() };
        let runs: Vec<_> = self.write_highlights.iter().cloned().map(|r| (r, highlight)).collect();
        div()
            .id("quick-write-text")
            .size_full()
            .overflow_y_scroll()
            .pt(px(8.))
            .pr(px(4.))
            .pb(px(8.))
            .pl(px(8.))
            .text_size(px(16.))
            .line_height(px(24.))
            .text_color(p.text)
            .child(StyledText::new(self.result.clone()).with_highlights(runs))
            .into_any_element()
    }

    fn style_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal(cx);
        let styles: Vec<_> = hub::styles()
            .into_iter()
            .enumerate()
            .map(|(i, (_, name))| {
                chip(ElementId::NamedInteger("style".into(), i as u64), &name, self.style_pick == Some(i), p).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.style_pick = if this.style_pick == Some(i) { None } else { Some(i) };
                    this.tone_pick = None;
                    cx.notify();
                }))
            })
            .collect();
        let tones: Vec<_> = hub::tones()
            .into_iter()
            .enumerate()
            .map(|(i, (_, name))| {
                chip(ElementId::NamedInteger("tone".into(), i as u64), &name, self.tone_pick == Some(i), p).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.tone_pick = if this.tone_pick == Some(i) { None } else { Some(i) };
                    this.style_pick = None;
                    cx.notify();
                }))
            })
            .collect();
        let title = |text: String| div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(text);
        let picked = self.style_pick.is_some() || self.tone_pick.is_some();
        // Fits whole into the smallest mini window (520×320): both rows of chips and the buttons.
        v_flex()
            .size_full()
            .px(px(12.))
            .pt(px(10.))
            .pb(px(8.))
            .child(
                v_flex()
                    .id("quick-style-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(title(i18n::tr("write.choose_style_title")))
                    .child(h_flex().flex_wrap().gap(px(6.)).pt(px(6.)).pb(px(8.)).children(styles))
                    .child(title(i18n::tr("write.choose_tone_title")))
                    .child(h_flex().flex_wrap().gap(px(6.)).pt(px(6.)).children(tones)),
            )
            .child(
                h_flex()
                    .pt(px(6.))
                    .child(button("style-reset", i18n::tr("btn.reset")).ghost().h(px(32.)).disabled(!picked).on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.style_pick = None;
                        this.tone_pick = None;
                        cx.notify();
                    })))
                    .child(div().flex_1())
                    .child(button("style-apply", i18n::tr("btn.apply")).primary().h(px(32.)).on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.apply_style(window, cx)))),
            )
            .into_any_element()
    }

    fn writer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        let style_label = {
            let h = hub(cx);
            h.style_label()
                .or(h.tone_label())
                .map(|s| format!("{}{}", i18n::tr("write.style_prefix"), s))
                .unwrap_or_else(|| i18n::tr("write.style"))
        };
        let style_ok = { let l = hub(cx).settings.write_lang.clone(); l == "auto" || deepl_rust_core::lang::STYLE_LANGUAGES.contains(&l.as_str()) };
        if let Status::Problem { title, text, sign_in, retry } = &self.status {
            return v_flex().size_full().min_h_0().child(self.problem_box(title, text, *sign_in, *retry, cx)).into_any_element();
        }
        let open = self.style_open;
        let tip = i18n::tr("write.choose_style_tip");
        let style_button = h_flex()
            .id("quick-style")
            .h(px(36.))
            .px(px(12.))
            .gap(px(6.))
            .rounded(px(8.))
            .border_1()
            .border_color(if open { p.accent } else { gpui_kit::transparent_black() })
            .when(open, |this| this.bg(p.active).text_color(p.active_text))
            .when(!open, |this| this.text_color(p.text).hover(|s| s.bg(p.ghost_hover)).active(|s| s.bg(p.ghost_pressed)))
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(style_label)
            .child(ico(if open { "chevron-up" } else { "chevron" }).size(px(16.)))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.style_open = !this.style_open;
                if this.style_open {
                    // The main window may have changed the style since; start from what is saved.
                    let s = &hub(cx).settings;
                    this.style_pick = STYLE_KEYS.iter().position(|c| *c == s.write_style);
                    this.tone_pick = TONE_KEYS.iter().position(|c| *c == s.write_tone);
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, window, cx| this.refit(window, cx)));
        // The style panel drops from its button above: a short fade with a few pixels of travel.
        let content = if open { rise(div().size_full().child(self.style_panel(cx)), "style-panel", -4.).into_any_element() } else { self.write_result(cx) };
        v_flex()
            .size_full()
            .min_h_0()
            .child(
                h_flex()
                    .h(px(36.))
                    .mb(px(12.))
                    .child(div().flex_1().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.muted).child(self.detected.clone()))
                    .when(style_ok, |this| this.child(style_button)),
            )
            .child(self.result_box(content, cx))
            .when(!open, |this| this.child(self.footer(cx)))
            .into_any_element()
    }
}

// Sizes in logical pixels, measured on the drawn window (see the self-test's quick-* pictures).
const LINE: f32 = 24.0;
const MIN_W: f32 = 520.0;
const MAX_W: f32 = 860.0;
/// Width and height around the text, and the smallest height: header, language row or detected
/// language, the answer box's frame and padding, the buttons and the margins.
const TRANSLATE_CHROME: (f32, f32, f32) = (56.0, 208.0, 276.0);
const WRITE_CHROME: (f32, f32, f32) = (44.0, 208.0, 240.0);
const PROBLEM_H: f32 = 150.0;
const STYLE_PANEL_H: f32 = 340.0;
/// Where the language list starts, from the window's top, plus a margin below it.
const MENU_TOP: f32 = 130.0;

/// The longest line, the summed width of all lines unwrapped, and the number of lines drawn when
/// wrapped at `wrap` — for 16 px text, as the answer box draws it.
fn measure(text: &SharedString, wrap: Option<f32>, window: &mut Window) -> (f32, f32, usize) {
    let style = window.text_style();
    let run = TextRun { len: text.len(), font: style.font(), color: style.color, background_color: None, underline: None, strikethrough: None };
    match window.text_system().shape_text(text.clone(), px(16.), &[run], wrap.map(px), None) {
        Ok(lines) => {
            let widths = lines.iter().map(|l| f32::from(l.unwrapped_layout.width));
            let longest = widths.clone().fold(0.0, f32::max);
            let total = widths.sum();
            let count = lines.iter().map(|l| l.wrap_boundaries().len() + 1).sum();
            (longest, total, count)
        }
        // Without shaping, a rough guess: 8.5 px a character.
        Err(_) => {
            let chars = text.chars().count() as f32 * 8.5;
            let lines = wrap.map(|w| (chars / w.max(1.0)).ceil() as usize + text.lines().count()).unwrap_or(1);
            (chars, chars, lines)
        }
    }
}

impl Focusable for QuickView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for QuickView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = pal(cx);
        // The language list opens below its button and must fit in the window, however small.
        let menu_h = (window.viewport_size().height - px(MENU_TOP)).clamp(px(140.), px(320.));
        let page: AnyElement = if self.page == 1 { self.writer(cx).into_any_element() } else { self.translator(menu_h, cx).into_any_element() };
        v_flex()
            .id("quick")
            .key_context("Quick")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_close))
            .on_action(cx.listener(Self::on_replace))
            .on_action(cx.listener(Self::on_edit))
            // A file dropped on the mini window is translated in the main window.
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.hide(cx);
                hub::files_given(paths.paths().to_vec(), cx);
            }))
            .relative()
            .size_full()
            .bg(p.solid_window)
            .text_color(p.text)
            .border_1()
            .border_color(p.line)
            .child(self.header(cx))
            .child(v_flex().flex_1().min_h_0().min_w_0().w_full().px(px(12.)).pb(px(12.)).child(arrive(page, &self.page_changes, self.page, "quick-page", 4.)))
            .child(toast(self.toast.as_ref(), p))
    }
}
