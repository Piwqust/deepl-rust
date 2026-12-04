//! X11 or Wayland. Wayland forbids three things the app is built on (watching keys while another
//! program has focus, reading another program's selection, placing its own windows), so on a
//! Wayland desktop the windows run through XWayland when it exists: placement, hiding and focus
//! then work as on X11. Global keys still need the GlobalShortcuts portal there, and the Ctrl+C+C
//! gesture only sees keys typed into other X11 programs. `DEEPL_RUST_WAYLAND=1` keeps the
//! windows native Wayland instead.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A plain X11 session: everything works, including the gesture.
    X11,
    /// A Wayland session; the app's windows run through XWayland.
    XWayland,
    /// A Wayland session with native Wayland windows (no XWayland, or the owner asked for it).
    Wayland,
}

static KIND: OnceLock<Kind> = OnceLock::new();

fn detect() -> Kind {
    let has = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let wayland_session = std::env::var("XDG_SESSION_TYPE").map(|t| t.eq_ignore_ascii_case("wayland")).unwrap_or(false)
        || has("WAYLAND_DISPLAY");
    if !wayland_session {
        return Kind::X11;
    }
    let native = std::env::var("DEEPL_RUST_WAYLAND").map(|v| v == "1").unwrap_or(false);
    if has("DISPLAY") && !native {
        Kind::XWayland
    } else {
        Kind::Wayland
    }
}

/// Decides the session once. Call it first in `main`, before any thread starts: on a Wayland
/// desktop with XWayland it hides `WAYLAND_DISPLAY` so that GPUI opens X11 windows.
pub fn prepare() -> Kind {
    let kind = *KIND.get_or_init(detect);
    if kind == Kind::XWayland {
        // Sound only because `prepare` runs before the program starts any other thread.
        std::env::remove_var("WAYLAND_DISPLAY");
    }
    kind
}

pub fn kind() -> Kind {
    *KIND.get_or_init(detect)
}

/// The desktop is a Wayland one, whatever the app's own windows use.
pub fn is_wayland() -> bool {
    kind() != Kind::X11
}

/// X11 calls reach the app's own windows (X11 session or XWayland).
pub fn has_x11() -> bool {
    kind() != Kind::Wayland && std::env::var_os("DISPLAY").is_some()
}

/// A short name for the log and the About page.
pub fn describe() -> &'static str {
    match kind() {
        Kind::X11 => "X11",
        Kind::XWayland => "Wayland (XWayland windows)",
        Kind::Wayland => "Wayland",
    }
}
