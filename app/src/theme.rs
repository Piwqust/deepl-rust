//! DeepL's colours for Windows (light and dark palettes), laid over GPUI Kit's theme so
//! the Kit's buttons, lists and fields wear them too.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{px, rgb, rgba, App, Global, Hsla};

fn c(hex: u32) -> Hsla {
    rgb(hex).into()
}

fn ca(hex: u32) -> Hsla {
    rgba(hex).into()
}

/// DeepL's semantic colours for one theme.
#[derive(Clone, Copy)]
pub struct Pal {
    pub dark: bool,
    /// Background.App: the title bar, the drop boxes, the settings list.
    pub app: Hsla,
    /// The translator's page.
    pub page: Hsla,
    /// MainWindow.Background / QuickTranslate.Background.
    pub window: Hsla,
    /// QuickTranslate.Translation.Background.
    pub surface: Hsla,
    /// Border.Default.
    pub border: Hsla,
    /// The translator's dividing lines.
    pub line: Hsla,
    /// DeepL's drop boxes: the file box on the translator, the Images page.
    pub dropbox: Hsla,
    /// The translator's bottom tool bar.
    pub bar: Hsla,
    pub swap: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub placeholder: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_pressed: Hsla,
    /// Text on the accent: Blue50.
    pub on_accent: Hsla,
    /// Background.Action.Active: a chosen tab.
    pub active: Hsla,
    pub active_text: Hsla,
    pub basic: Hsla,
    pub basic_hover: Hsla,
    pub basic_pressed: Hsla,
    pub basic_border: Hsla,
    pub ghost_hover: Hsla,
    pub ghost_pressed: Hsla,
    pub disabled: Hsla,
    pub disabled_text: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub webkey: Hsla,
    pub webkey_text: Hsla,
    pub toast: Hsla,
    pub change: Hsla,
    pub change_soft: Hsla,
}

impl Global for Pal {}

impl Pal {
    pub fn new(dark: bool) -> Pal {
        let pick = |light: u32, dark_value: u32| if dark { c(dark_value) } else { c(light) };
        Pal {
            dark,
            app: pick(0xffffff, 0x191919),
            page: pick(0xffffff, 0x292929),
            window: pick(0xf5f5f5, 0x292929),
            surface: pick(0xffffff, 0x292929),
            border: pick(0xe5e5e5, 0x3e3e3e),
            line: pick(0xe5e5e5, 0x555555),
            dropbox: pick(0xf5f5f5, 0x191919),
            bar: pick(0xf5f5f5, 0x3e3e3e),
            swap: pick(0xf5f5f5, 0x252525),
            text: pick(0x292929, 0xf5f5f5),
            muted: pick(0x6f6f6f, 0xc6c6c6),
            placeholder: pick(0x8e8e8e, 0xababab),
            accent: c(0x0070c9),
            accent_hover: c(0x0053a9),
            accent_pressed: c(0x00388d),
            on_accent: c(0xedf6ff),
            active: pick(0xedf6ff, 0x00388d),
            active_text: pick(0x0053a9, 0xedf6ff),
            basic: pick(0xffffff, 0x292929),
            basic_hover: pick(0xf5f5f5, 0x3e3e3e),
            basic_pressed: pick(0xe5e5e5, 0x191919),
            basic_border: pick(0xe5e5e5, 0x555555),
            ghost_hover: if dark { ca(0x00000026) } else { ca(0x0000000d) },
            ghost_pressed: if dark { ca(0x00000040) } else { ca(0x0000001a) },
            disabled: if dark { ca(0x00000026) } else { ca(0x00000008) },
            disabled_text: if dark { ca(0xffffff59) } else { ca(0x00000040) },
            danger: pick(0xc34331, 0xffb2a7),
            success: pick(0x007f59, 0x43dea9),
            webkey: pick(0xe5e5e5, 0x555555),
            webkey_text: pick(0x3e3e3e, 0xe5e5e5),
            toast: c(0x555555),
            change: pick(0x007f59, 0x43dea9),
            change_soft: if dark { ca(0x43dea926) } else { ca(0x9cf7d166) },
        }
    }
}

pub fn pal(cx: &App) -> Pal {
    *cx.global::<Pal>()
}

/// Puts DeepL's colours on the Kit for the light or the dark scheme and redraws every window.
pub fn apply(dark: bool, font_size: f32, cx: &mut App) {
    let p = Pal::new(dark);
    cx.set_global(p);
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |t| {
        t.font_family = "Segoe UI".into();
        t.font_size = px(font_size);
        // DeepL rounds its controls by 4 and its boxes and pop-ups by 8.
        t.radius = px(4.);
        t.radius_lg = px(8.);
        t.shadow = true;
        t.background = p.window;
        t.foreground = p.text;
        t.border = p.border;
        t.input = p.basic_border;
        t.ring = p.accent;
        t.caret = p.text;
        t.muted = p.window;
        t.muted_foreground = p.muted;
        t.primary = p.accent;
        t.primary_hover = p.accent_hover;
        t.primary_active = p.accent_pressed;
        t.primary_foreground = p.on_accent;
        // The Kit's default button is DeepL's Basic button: white (dark: Gray800) with a 1 px border.
        t.button = p.basic;
        t.button_hover = p.basic_hover;
        t.button_active = p.basic_pressed;
        t.button_foreground = p.text;
        t.button_primary = p.accent;
        t.button_primary_hover = p.accent_hover;
        t.button_primary_active = p.accent_pressed;
        t.button_primary_foreground = p.on_accent;
        t.button_danger = c(0xc34331);
        t.button_danger_hover = c(0xa93626);
        t.button_danger_active = c(0x8f2b1d);
        t.button_danger_foreground = c(0xffffff);
        t.secondary = p.basic;
        t.secondary_hover = p.basic_hover;
        t.secondary_active = p.basic_pressed;
        t.secondary_foreground = p.text;
        // A ghost button lights up with the accent (the Kit halves it in the dark scheme).
        t.accent = if dark { ca(0x0000004d) } else { p.ghost_hover };
        t.accent_foreground = p.text;
        t.popover = p.surface;
        t.popover_foreground = p.text;
        t.list_hover = p.basic_hover;
        t.list_active = p.active;
        t.list_active_border = p.accent;
        t.selection = if dark { ca(0x60afff66) } else { ca(0x0070c940) };
        t.link = if dark { c(0x60afff) } else { p.accent };
        // The close button of the title bar turns Windows red when hovered.
        t.danger = c(0xc42b1c);
        t.danger_active = c(0x9b2316);
        t.danger_foreground = c(0xffffff);
        t.success = p.success;
        t.switch = p.placeholder;
        t.title_bar = p.app;
        t.title_bar_border = p.line;
        t.skeleton = if dark { c(0x3e3e3e) } else { c(0xe5e5e5) };
        t.scrollbar_thumb = if dark { c(0x8e8e8e) } else { c(0xc6c6c6) };
        t.scrollbar_thumb_hover = if dark { c(0xababab) } else { c(0x8e8e8e) };
    });
}
