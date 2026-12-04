//! DeepL's controls (Views.UI): buttons 36 high with 12×6 padding, radius 4, semibold 14 and
//! a 20 px icon; tabs 32 high with a light blue fill and a blue border when chosen; ghost squares
//! of 32 and 36 px; key caps; the toast; setting rows.
//!
//! Hover and press light up in the same frame, as in Windows. What moves, and why, is in the
//! motion section below.

use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::assets;
use crate::theme::Pal;

pub fn ico(name: &str) -> Icon {
    Icon::empty().path(assets::icon(name))
}

/// The Kit sizes a button's icon at three quarters of the button's size: 26⅔ gives DeepL's 20.
const ICON_20: f32 = 80. / 3.;

/// BasicButtonStyle: white (dark: Gray800) with a 1 px border; `.primary()`, `.ghost()` and
/// `.danger()` turn it into DeepL's other styles.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).with_size(px(ICON_20)).h(px(36.)).px(px(12.)).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD)
}

/// SmallIconOnlyGhostButton: a 32 px square with a 20 px icon.
pub fn icon_button(id: impl Into<ElementId>, icon: &str, help: impl Into<SharedString>) -> Button {
    Button::new(id).ghost().icon(ico(icon)).with_size(px(ICON_20)).size(px(32.)).tooltip(help)
}

/// A 36 px tool square (the translator's bottom bar).
pub fn tool_icon(id: impl Into<ElementId>, icon: &str, help: impl Into<SharedString>) -> Button {
    Button::new(id).ghost().icon(ico(icon)).with_size(px(ICON_20)).size(px(36.)).tooltip(help)
}

/// How a tab writes its label.
#[derive(Clone, Copy)]
pub enum TabType {
    /// The main window's title bar: regular 15.
    Title,
    /// Everywhere else: semibold 14.
    Ui,
}

/// NavigationOneWayToggleButton: segmented-pill tab with subtle accent border & fill when selected.
pub fn tab(id: impl Into<ElementId>, label: &str, icon: &str, checked: bool, height: f32, kind: TabType, p: Pal) -> Stateful<Div> {
    let ink = if checked { p.active_text } else { p.muted };
    let (size, semibold) = match kind {
        TabType::Title => (14., true),
        TabType::Ui => (13.5, true),
    };
    h_flex()
        .id(id.into())
        .flex_none()
        .h(px(height))
        .px(px(12.))
        .gap(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(if checked { p.accent.opacity(0.45) } else { gpui_kit::transparent_black() })
        .when(checked, |this| this.bg(p.active))
        .when(!checked, |this| this.hover(|s| s.bg(p.ghost_hover).text_color(p.text)).active(|s| s.bg(p.ghost_pressed)))
        .text_color(ink)
        .text_size(px(size))
        .when(semibold, |this| this.font_weight(FontWeight::SEMIBOLD))
        .child(ico(icon).size(px(18.)).text_color(ink))
        .child(label.to_string())
}

/// KeyIcon in tooltips and settings: refined rounded 6px stone key cap.
pub fn keycap(label: &str) -> impl IntoElement {
    div()
        .px(px(6.))
        .py(px(2.))
        .min_w(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(0xd4d4dc))
        .bg(rgb(0xf2f2f6))
        .text_color(rgb(0x2a2a32))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .child(label.to_string())
}

pub fn keys(list: &[&str]) -> impl IntoElement {
    h_flex().gap(px(4.)).children(list.iter().map(|k| keycap(k)))
}

/// The key caps of the translator page ("Ctrl + C + C"): rounded pill blocks with bold letters.
pub fn webkey(label: &str, p: Pal) -> impl IntoElement {
    div()
        .px(px(8.))
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .border_1()
        .border_color(p.border)
        .bg(p.webkey)
        .text_color(p.webkey_text)
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .child(label.to_string())
}

/// A file type badge as DeepL's files page draws them.
pub fn badge(label: &str, color: u32) -> impl IntoElement {
    div()
        .px(px(5.))
        .h(px(18.))
        .flex()
        .items_center()
        .rounded(px(3.))
        .bg(rgb(color))
        .text_color(gpui_kit::white())
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .child(label.to_string())
}

pub fn badges(list: &[(&str, u32)], gap: f32) -> impl IntoElement {
    h_flex().gap(px(gap)).children(list.iter().map(|(l, c)| badge(l, *c)))
}

// ------------------------------------------------------------ motion
//
// Motion answers a question or it is cut. Pages, tabs, settings sections and the mini window on
// Ctrl+C+C appear at once: they are used all day, mostly from the keyboard, and speed wins there.
// What moves is what the owner causes now and then: an answer arriving, a message, a dialog, a
// panel. Enters ease out in about 200 ms, exits are shorter and quieter, only opacity and a few
// pixels of travel change. With Windows' «Показывать анимацию» off nothing travels; fades stay.

/// Enter: the fast start reads as an instant answer to the click.
pub const ENTER: Duration = Duration::from_millis(200);
/// Exit: the owner has already moved on.
pub const EXIT: Duration = Duration::from_millis(140);

/// Windows' own «Показывать анимацию в Windows» (Специальные возможности → Визуальные эффекты).
/// Cached briefly so 60fps animations do not query SystemParametersInfoW on every frame.
#[cfg(windows)]
pub fn motion() -> bool {
    use std::cell::Cell;
    use std::time::Instant;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    let now = Instant::now();
    if let Some((at, on)) = CACHE.with(|c| c.get()) {
        if now.saturating_duration_since(at) < Duration::from_secs(2) {
            return on;
        }
    }
    let mut on: i32 = 1;
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut _, 0);
    }
    let enabled = on != 0;
    CACHE.with(|c| c.set(Some((now, enabled))));
    enabled
}

/// macOS: Accessibility → Display → Reduce motion, cached the same way.
#[cfg(target_os = "macos")]
pub fn motion() -> bool {
    use std::cell::Cell;
    use std::time::Instant;
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    let now = Instant::now();
    if let Some((at, on)) = CACHE.with(|c| c.get()) {
        if now.saturating_duration_since(at) < Duration::from_secs(2) {
            return on;
        }
    }
    let enabled = !objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    CACHE.with(|c| c.set(Some((now, enabled))));
    enabled
}

/// Linux: GNOME's "Animations" switch (org.gnome.desktop.interface enable-animations), read once;
/// other desktops have no common setting, so motion stays on.
#[cfg(target_os = "linux")]
pub fn motion() -> bool {
    use std::sync::OnceLock;
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "enable-animations"])
            .stderr(std::process::Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() != "false")
            .unwrap_or(true)
    })
}

/// Emil Kowalski's default enter curve, cubic-bezier(0.32, 0.72, 0, 1): quick out of the gate,
/// long gentle settle.
pub fn ease_enter(t: f32) -> f32 {
    cubic_bezier(0.32, 0.72, 0.0, 1.0, t)
}

/// A CSS-style cubic Bézier from (0,0) to (1,1): solves x(s) = t by Newton's method, returns y(s).
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    let curve = |a: f32, b: f32, s: f32| 3. * a * s * (1. - s) * (1. - s) + 3. * b * s * s * (1. - s) + s * s * s;
    let slope = |a: f32, b: f32, s: f32| 3. * a * (1. - s) * (1. - s) + 6. * (b - a) * s * (1. - s) + 3. * (1. - b) * s * s;
    let mut s = t;
    for _ in 0..8 {
        let dx = curve(x1, x2, s) - t;
        let d = slope(x1, x2, s);
        if dx.abs() < 1e-4 || d.abs() < 1e-6 {
            break;
        }
        s = (s - dx / d).clamp(0., 1.);
    }
    curve(y1, y2, s)
}

/// Fades in and rises `travel` pixels into place. The element must not depend on its own
/// position for layout: the offset is `top` on a relative box, so nothing around it moves.
pub fn rise<E: Styled + IntoElement + 'static>(el: E, id: impl Into<ElementId>, travel: f32) -> AnimationElement<E> {
    let travel = if motion() { travel } else { 0. };
    el.with_animation(id, Animation::new(ENTER).with_easing(ease_enter), move |el, d| el.opacity(d).relative().top(px(travel * (1. - d))))
}

/// The dark pill DeepL shows for a moment at the bottom ("Скопировано").
#[derive(Clone)]
pub struct Toast {
    pub text: SharedString,
    pub n: u64,
    /// Its time is up: it fades out, then goes.
    pub leaving: bool,
}

pub fn toast(text: Option<&Toast>, p: Pal) -> AnyElement {
    let Some(t) = text.cloned() else {
        return div().into_any_element();
    };
    let travel = if motion() { 8. } else { 0. };
    let pill = div()
        .px(px(14.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(p.toast)
        .text_color(gpui_kit::white())
        .text_size(px(14.))
        .shadow_md()
        .child(t.text);
    let animated = if t.leaving {
        pill.with_animation(ElementId::NamedInteger("toast-out".into(), t.n), Animation::new(EXIT).with_easing(ease_out_quint()), move |el, d| {
            el.opacity(1. - d).relative().top(px(-travel * 0.5 * d))
        })
    } else {
        pill.with_animation(ElementId::NamedInteger("toast-in".into(), t.n), Animation::new(ENTER).with_easing(ease_enter), move |el, d| {
            el.opacity(d).relative().top(px(travel * (1. - d)))
        })
    };
    div().absolute().bottom(px(64.)).left_0().right_0().flex().justify_center().child(animated).into_any_element()
}

/// How long a toast stays before it starts to leave.
pub const TOAST_FOR: Duration = Duration::from_millis(1800);

/// When a value shown on screen last changed: a page, a section, a busy flag. GPUI replays an
/// element's animation whenever the element comes back into view, so motion is tied to the moment
/// the value changed instead, and something shown again later draws at rest.
pub struct Changes<T: PartialEq + Copy> {
    seen: std::cell::Cell<Option<(T, Option<std::time::Instant>, u64)>>,
}

impl<T: PartialEq + Copy> Default for Changes<T> {
    fn default() -> Self {
        Changes { seen: std::cell::Cell::new(None) }
    }
}

impl<T: PartialEq + Copy> Changes<T> {
    /// (time since the last change, a number that grows with each change). The first look counts
    /// as long ago: nothing animates on first paint.
    pub fn check(&self, value: T) -> (Duration, u64) {
        let now = std::time::Instant::now();
        match self.seen.get() {
            Some((was, Some(at), n)) if was == value => (now.saturating_duration_since(at), n),
            Some((was, None, n)) if was == value => (Duration::from_secs(10), n),
            Some((_, _, n)) => {
                self.seen.set(Some((value, Some(now), n + 1)));
                (Duration::ZERO, n + 1)
            }
            None => {
                self.seen.set(Some((value, None, 0)));
                (Duration::from_secs(10), 0)
            }
        }
    }
}

pub type Flip = Changes<bool>;

/// How long a page or a section takes to settle after a switch: quick enough for a tab clicked
/// all day, long enough to read as one surface replacing another.
pub const SWITCH: Duration = Duration::from_millis(180);

/// Content that just replaced other content fades in and rises `travel` px; at rest otherwise.
pub fn arrive<T: PartialEq + Copy>(content: impl IntoElement, changes: &Changes<T>, value: T, name: &'static str, travel: f32) -> AnyElement {
    let (since, n) = changes.check(value);
    let body = v_flex().size_full().min_h_0().child(content);
    if since >= SWITCH {
        return body.into_any_element();
    }
    let travel = if motion() { travel } else { 0. };
    body.with_animation(ElementId::NamedInteger(name.into(), n), Animation::new(SWITCH).with_easing(ease_enter), move |el, d| {
        el.opacity(d).relative().top(px(travel * (1. - d)))
    })
    .into_any_element()
}

/// Flow variant of `arrive` for scrollable containers where height must grow with content.
pub fn arrive_flow<T: PartialEq + Copy>(content: impl IntoElement, changes: &Changes<T>, value: T, name: &'static str, travel: f32) -> AnyElement {
    let (since, n) = changes.check(value);
    let body = v_flex().w_full().child(content);
    if since >= SWITCH {
        return body.into_any_element();
    }
    let travel = if motion() { travel } else { 0. };
    body.with_animation(ElementId::NamedInteger(name.into(), n), Animation::new(SWITCH).with_easing(ease_enter), move |el, d| {
        el.opacity(d).relative().top(px(travel * (1. - d)))
    })
    .into_any_element()
}

/// A new row in a list (a file just added): rises into place once, right after it appears.
pub fn new_row(row: impl IntoElement, added: std::time::Instant, id: u64) -> AnyElement {
    let row = div().w_full().child(row);
    if added.elapsed() >= ENTER {
        return row.into_any_element();
    }
    let travel = if motion() { 6. } else { 0. };
    row.with_animation(ElementId::NamedInteger("new-row".into(), id), Animation::new(ENTER).with_easing(ease_enter), move |el, d| {
        el.opacity(d).relative().top(px(travel * (1. - d)))
    })
    .into_any_element()
}

/// An answer that is being replaced fades to 0.2 under DeepL's 24 px ring, and the new one comes up
/// out of that. The ring waits 200 ms: an answer that quick never shows it, so nothing flickers.
pub fn answer_area(content: impl IntoElement, busy: bool, flip: &Flip, p: Pal) -> Div {
    let (since, n) = flip.check(busy);
    let fresh = |window: Duration| since < window;
    let body = div().size_full().child(content);
    let body = match (busy, fresh(Duration::from_millis(150)), fresh(Duration::from_millis(180))) {
        (true, true, _) => body
            .with_animation(ElementId::NamedInteger("answer-dim".into(), n), Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()), |el, d| el.opacity(1. - 0.8 * d))
            .into_any_element(),
        (true, false, _) => body.opacity(0.2).into_any_element(),
        (false, _, true) => body
            .with_animation(ElementId::NamedInteger("answer-in".into(), n), Animation::new(Duration::from_millis(180)).with_easing(ease_enter), |el, d| el.opacity(0.2 + 0.8 * d))
            .into_any_element(),
        (false, _, false) => body.into_any_element(),
    };
    div().relative().size_full().child(body).when(busy, |this| {
        let ring = div().absolute().inset_0().flex().items_center().justify_center().child(Spinner::new().with_size(px(24.)).color(p.accent));
        this.child(if fresh(Duration::from_millis(350)) {
            ring.with_animation(ElementId::NamedInteger("answer-ring".into(), n), Animation::new(Duration::from_millis(350)), |el, t| el.opacity(((t - 0.57) / 0.43).clamp(0., 1.)))
                .into_any_element()
        } else {
            ring.into_any_element()
        })
    })
}

/// A choice DeepL Write offers as a rounded chip.
pub fn chip(id: impl Into<ElementId>, label: &str, checked: bool, p: Pal) -> Stateful<Div> {
    div()
        .id(id.into())
        .px(px(10.))
        .h(px(28.))
        .flex()
        .items_center()
        .rounded(px(14.))
        .border_1()
        .text_size(px(12.))
        .when(checked, |this| this.border_color(p.accent).bg(p.active).text_color(p.active_text))
        .when(!checked, |this| this.border_color(p.basic_border).text_color(p.text).hover(|s| s.bg(p.ghost_hover)).active(|s| s.bg(p.ghost_pressed)))
        .child(label.to_string())
}

/// A row of a settings page: what it is (semibold), a line on what it does, the control on the right.
pub fn setting_row(title: &str, about: &str, control: impl IntoElement, p: Pal) -> impl IntoElement {
    h_flex()
        .w_full()
        .gap(px(24.))
        .py(px(14.))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title.to_string()))
                .when(!about.is_empty(), |this| this.child(div().text_size(px(14.)).text_color(p.muted).child(about.to_string()))),
        )
        .child(div().flex_shrink_0().child(control))
}

/// A settings section: its heading (semibold 18) above a rounded 12px card holding its rows.
pub fn section(title: &str, rows: Vec<AnyElement>, p: Pal) -> Div {
    let mut card = v_flex()
        .w_full()
        .rounded(px(12.))
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .px(px(16.));
    for (i, row) in rows.into_iter().enumerate() {
        if i > 0 {
            card = card.child(divider(p));
        }
        card = card.child(row);
    }
    v_flex().w_full().gap(px(8.)).child(heading(title, p)).child(card)
}

pub fn heading(text: &str, p: Pal) -> impl IntoElement {
    div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(text.to_string())
}

pub fn hline(p: Pal) -> impl IntoElement {
    div().h(px(1.)).w_full().flex_none().bg(p.line)
}

pub fn vline(p: Pal) -> impl IntoElement {
    div().w(px(1.)).h_full().flex_none().bg(p.line)
}

pub fn divider(p: Pal) -> impl IntoElement {
    div().h(px(1.)).w_full().bg(p.border)
}

/// The centred message DeepL shows in place of a result that could not be had: semibold title,
/// a line below (at most 400 wide), then the buttons.
pub fn problem(title: &str, text: &str, p: Pal, danger: bool) -> Div {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .px(px(24.))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_center()
                .text_color(if danger { p.danger } else { p.text })
                .child(title.to_string()),
        )
        .child(div().max_w(px(400.)).text_size(px(14.)).text_center().text_color(p.text).child(text.to_string()))
}
