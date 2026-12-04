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
    /// `window` without Mica's transparency: the mini window, which has no backdrop.
    pub solid_window: Hsla,
}

/// What Windows adds to the palette: the owner's accent shades and the Mica backdrop.
#[derive(Clone, Copy, Default)]
pub struct Look {
    /// `[light3, light2, light1, accent, dark1, dark2, dark3]` as 0xRRGGBB, from Windows.
    pub accent: Option<[u32; 7]>,
    pub mica: bool,
}

/// `0xRRGGBB` with an alpha byte.
fn with_alpha(hex: u32, alpha: u32) -> Hsla {
    ca(hex << 8 | (alpha & 0xff))
}

/// Black or white text, whichever reads better on `hex`.
fn text_on(hex: u32) -> Hsla {
    let channel = |shift: u32| {
        let v = ((hex >> shift) & 0xff) as f32 / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let luminance = 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0);
    if luminance > 0.4 { c(0x000000) } else { c(0xffffff) }
}

impl Global for Pal {}

impl Pal {
    pub fn new(dark: bool, look: Look) -> Pal {
        let pick = |light: u32, dark_value: u32| if dark { c(dark_value) } else { c(light) };
        let mut p = Pal {
            dark,
            app: pick(0xfafafa, 0x141416),
            page: pick(0xffffff, 0x1c1c20),
            window: pick(0xf5f5f7, 0x141416),
            surface: pick(0xffffff, 0x232328),
            border: pick(0xe6e6ea, 0x2f2f36),
            line: pick(0xe2e2e7, 0x2d2d34),
            dropbox: pick(0xf6f6f8, 0x18181c),
            bar: pick(0xf6f6f8, 0x19191d),
            swap: pick(0xf3f3f6, 0x232328),
            text: pick(0x1a1a1e, 0xf2f2f5),
            muted: pick(0x64646e, 0xa1a1aa),
            placeholder: pick(0x8c8c96, 0x7c7c86),
            accent: pick(0xd64026, 0xf06449),
            accent_hover: pick(0xb8311b, 0xf47b63),
            accent_pressed: pick(0x962514, 0xe04f36),
            on_accent: c(0xffffff),
            active: pick(0xfff1ee, 0x3b1d17),
            active_text: pick(0xb8311b, 0xff9a85),
            basic: pick(0xffffff, 0x232328),
            basic_hover: pick(0xf5f5f7, 0x2e2e34),
            basic_pressed: pick(0xeaecef, 0x1a1a1f),
            basic_border: pick(0xdcdce2, 0x383842),
            ghost_hover: if dark { ca(0xffffff14) } else { ca(0x0000000d) },
            ghost_pressed: if dark { ca(0xffffff22) } else { ca(0x00000018) },
            disabled: if dark { ca(0xffffff14) } else { ca(0x0000000a) },
            disabled_text: if dark { ca(0xffffff59) } else { ca(0x00000040) },
            danger: pick(0xc34331, 0xff9f93),
            success: pick(0x0d8a5f, 0x3dd9a4),
            webkey: pick(0xeaeaee, 0x32323a),
            webkey_text: pick(0x2a2a32, 0xe4e4ea),
            toast: pick(0x1f1f24, 0x2c2c34),
            change: pick(0x0d8a5f, 0x3dd9a4),
            change_soft: if dark { ca(0x3dd9a426) } else { ca(0x9cf7d166) },
            solid_window: pick(0xf5f5f7, 0x141416),
        };
        // Windows 11 uses the darker shades on light backgrounds and the lighter ones on dark.
        if let Some(shades) = look.accent {
            let (accent, hover, pressed) = if dark { (shades[1], shades[0], shades[2]) } else { (shades[4], shades[5], shades[6]) };
            p.accent = c(accent);
            p.accent_hover = c(hover);
            p.accent_pressed = c(pressed);
            p.on_accent = text_on(accent);
            p.active = with_alpha(accent, if dark { 0x33 } else { 0x1f });
            p.active_text = c(if dark { shades[0] } else { shades[5] });
        }
        // Mica: the window's own areas let the backdrop through; cards, menus and fields stay solid.
        if look.mica {
            let clear = ca(0x00000000);
            p.app = clear;
            p.window = clear;
            p.page = if dark { with_alpha(0x1c1c20, 0x80) } else { with_alpha(0xffffff, 0xb3) };
            p.bar = if dark { with_alpha(0x19191d, 0x66) } else { with_alpha(0xf6f6f8, 0x99) };
            p.dropbox = if dark { with_alpha(0x18181c, 0x66) } else { with_alpha(0xf6f6f8, 0x99) };
        }
        p
    }
}

pub fn pal(cx: &App) -> Pal {
    *cx.global::<Pal>()
}

/// Puts the Rust Terracotta + Warm Stone palette on GPUI Kit and redraws every window.
pub fn apply(dark: bool, font_size: f32, look: Look, cx: &mut App) {
    let p = Pal::new(dark, look);
    cx.set_global(p);
    Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    Theme::update(cx, |t| {
        t.font_family = crate::platform::UI_FONT.into();
        t.font_size = px(font_size);
        t.radius = px(8.);
        t.radius_lg = px(12.);
        t.shadow = true;
        t.background = p.window;
        t.foreground = p.text;
        t.border = p.border;
        t.input = p.basic_border;
        t.ring = p.accent;
        t.caret = p.text;
        t.muted = p.solid_window;
        t.muted_foreground = p.muted;
        t.primary = p.accent;
        t.primary_hover = p.accent_hover;
        t.primary_active = p.accent_pressed;
        t.primary_foreground = p.on_accent;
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
        t.accent = if dark { ca(0xffffff14) } else { p.ghost_hover };
        t.accent_foreground = p.text;
        t.popover = p.surface;
        t.popover_foreground = p.text;
        t.list_hover = p.basic_hover;
        t.list_active = p.active;
        t.list_active_border = p.accent;
        t.selection = match look.accent {
            Some(shades) => with_alpha(if dark { shades[1] } else { shades[4] }, if dark { 0x59 } else { 0x33 }),
            None if dark => ca(0xf0644959),
            None => ca(0xd6402633),
        };
        t.link = match look.accent {
            Some(shades) => c(if dark { shades[0] } else { shades[5] }),
            None if dark => c(0xff8c75),
            None => p.accent,
        };
        t.danger = c(0xc42b1c);
        t.danger_active = c(0x9b2316);
        t.danger_foreground = c(0xffffff);
        t.success = p.success;
        t.switch = p.placeholder;
        t.title_bar = p.app;
        t.title_bar_border = p.line;
        t.skeleton = if dark { c(0x2f2f36) } else { c(0xe6e6ea) };
        t.scrollbar_thumb = if dark { c(0x52525c) } else { c(0xc8c8d0) };
        t.scrollbar_thumb_hover = if dark { c(0x767682) } else { c(0x9898a2) };
    });
}
