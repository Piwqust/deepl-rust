//! Control of the app's own windows on Linux, whatever framework draws them, through X11 (an X11
//! session, or XWayland on a Wayland desktop; see `linux/session.rs`). A handle is the X11 window
//! id. With native Wayland windows nothing here can move or hide a window: the calls do nothing
//! and the compositor places the windows itself.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt as _, InputFocus, MapState, StackMode};

use super::linux::x11;

pub use super::neutral::{HWND, RECT};

/// The X11 id behind a handle (none for a native Wayland window).
fn id(window: HWND) -> Option<u32> {
    u32::try_from(window as usize).ok().filter(|w| *w != 0)
}

/// The X11 window behind any window that reports a raw window handle. A native Wayland window
/// has no id; it gets a stand-in above the 32-bit range so the app treats it as created.
pub fn hwnd_of(window: &impl HasWindowHandle) -> Option<HWND> {
    let raw = window.window_handle().ok()?;
    match raw.as_raw() {
        RawWindowHandle::Xcb(h) => Some(h.window.get() as usize as HWND),
        RawWindowHandle::Xlib(h) => Some(h.window as usize as HWND),
        RawWindowHandle::Wayland(h) => Some((h.surface.as_ptr() as usize | (1 << 63)) as HWND),
        _ => None,
    }
}

fn x_of(window: HWND) -> Option<(&'static x11::X, u32)> {
    Some((x11::get()?, id(window)?))
}

pub fn is_visible(window: HWND) -> bool {
    let Some((x, w)) = x_of(window) else { return !window.is_null() };
    x.conn
        .get_window_attributes(w)
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some_and(|a| a.map_state == MapState::VIEWABLE)
}

pub fn hide(window: HWND) {
    if let Some((x, w)) = x_of(window) {
        let _ = x.conn.unmap_window(w);
        let _ = x.conn.flush();
    }
}

/// 96 times the desktop's scale: Xft.dpi where set (GNOME, KDE and most desktops write it).
pub fn dpi(_window: HWND) -> u32 {
    use std::sync::OnceLock;
    static DPI: OnceLock<u32> = OnceLock::new();
    *DPI.get_or_init(|| {
        let from_env = std::env::var("GDK_SCALE").ok().and_then(|s| s.parse::<f32>().ok()).map(|s| (s * 96.0) as u32);
        let from_x = x11::get().and_then(|x| {
            let db = x11rb::resource_manager::new_from_default(&x.conn).ok()?;
            db.get_value::<u32>("Xft.dpi", "").ok().flatten()
        });
        from_x.or(from_env).unwrap_or(96).max(96)
    })
}

/// The work area (screen minus panels) of the monitor that holds a point.
pub fn work_area(point: (i32, i32)) -> RECT {
    let Some(x) = x11::get() else { return RECT { left: 0, top: 0, right: 1920, bottom: 1080 } };
    let monitor = monitors(x).into_iter().find(|m| point.0 >= m.left && point.0 < m.right && point.1 >= m.top && point.1 < m.bottom);
    let screen = x.conn.setup().roots.first().map(|s| RECT { left: 0, top: 0, right: s.width_in_pixels as i32, bottom: s.height_in_pixels as i32 });
    let mut area = monitor.or(screen).unwrap_or(RECT { left: 0, top: 0, right: 1920, bottom: 1080 });
    // _NET_WORKAREA covers all monitors together; its panels cut the edges of the one we are on.
    let work = x.u32s(x.root, "_NET_WORKAREA");
    if work.len() >= 4 {
        let (wl, wt) = (work[0] as i32, work[1] as i32);
        let (wr, wb) = (wl + work[2] as i32, wt + work[3] as i32);
        area = RECT { left: area.left.max(wl), top: area.top.max(wt), right: area.right.min(wr), bottom: area.bottom.min(wb) };
        if area.right <= area.left || area.bottom <= area.top {
            area = monitor.unwrap_or(area);
        }
    }
    area
}

fn monitors(x: &x11::X) -> Vec<RECT> {
    use x11rb::protocol::randr::ConnectionExt as _;
    x.conn
        .randr_get_monitors(x.root, true)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| {
            r.monitors
                .iter()
                .map(|m| RECT { left: m.x as i32, top: m.y as i32, right: m.x as i32 + m.width as i32, bottom: m.y as i32 + m.height as i32 })
                .collect()
        })
        .unwrap_or_default()
}

pub fn dpi_at(_point: (i32, i32)) -> u32 {
    dpi(std::ptr::null_mut())
}

/// Where a window of this size goes so that it sits below the anchor and stays on its screen.
/// Above the anchor if there is no room below. (The same geometry as on Windows.)
pub fn place_near(anchor: (i32, i32), size: (i32, i32), area: RECT, gap: i32) -> (i32, i32) {
    let (width, height) = size;
    let x = (anchor.0 - width / 5).min(area.right - width - gap).max(area.left + gap);
    let below = anchor.1 + gap;
    let y = if below + height <= area.bottom - gap { below } else { (anchor.1 - height - gap * 3).max(area.top + gap) };
    (x, y)
}

pub fn set_bounds(window: HWND, x: i32, y: i32, width: i32, height: i32) {
    if let Some((c, w)) = x_of(window) {
        let aux = ConfigureWindowAux::new().x(x).y(y).width(width.max(1) as u32).height(height.max(1) as u32);
        let _ = c.conn.configure_window(w, &aux);
        let _ = c.conn.flush();
    }
}

pub fn bounds(window: HWND) -> RECT {
    let Some((x, w)) = x_of(window) else { return RECT::default() };
    let Some(geometry) = x.conn.get_geometry(w).ok().and_then(|c| c.reply().ok()) else { return RECT::default() };
    let origin = x
        .conn
        .translate_coordinates(w, x.root, 0, 0)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|t| (t.dst_x as i32, t.dst_y as i32))
        .unwrap_or((geometry.x as i32, geometry.y as i32));
    RECT { left: origin.0, top: origin.1, right: origin.0 + geometry.width as i32, bottom: origin.1 + geometry.height as i32 }
}

/// Shows a window, raises it and asks the window manager for the focus (EWMH, as a pager would,
/// which window managers honour without focus-stealing prevention).
pub fn show_focused(window: HWND, topmost: bool) {
    let Some((x, w)) = x_of(window) else { return };
    let _ = x.conn.map_window(w);
    let _ = x.conn.configure_window(w, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
    // _NET_WM_STATE: 1 add, 0 remove.
    x.tell_wm(w, "_NET_WM_STATE", [topmost as u32, x.atom("_NET_WM_STATE_ABOVE"), 0, 1, 0]);
    x.tell_wm(w, "_NET_ACTIVE_WINDOW", [2, x11rb::CURRENT_TIME, 0, 0, 0]);
    // A popup that the window manager does not manage takes the focus directly, once the server
    // has mapped it (focus on an unmapped window fails).
    let _ = x.conn.get_input_focus().ok().and_then(|c| c.reply().ok());
    let _ = x.conn.set_input_focus(InputFocus::PARENT, w, x11rb::CURRENT_TIME);
    let _ = x.conn.flush();
}

/// Windows 11's rounded corners; on Linux the compositor or the app's own drawing decides.
pub fn round_corners(_window: HWND) {}

pub fn is_maximized(window: HWND) -> bool {
    let Some((x, w)) = x_of(window) else { return false };
    let state = x.u32s(w, "_NET_WM_STATE");
    let has = |name: &'static str| state.contains(&x.atom(name));
    (has("_NET_WM_STATE_MAXIMIZED_VERT") && has("_NET_WM_STATE_MAXIMIZED_HORZ")) || has("_NET_WM_STATE_HIDDEN")
}

/// The mouse position on screen.
pub fn cursor() -> (i32, i32) {
    let Some(x) = x11::get() else { return (0, 0) };
    x.conn
        .query_pointer(x.root)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|p| (p.root_x as i32, p.root_y as i32))
        .unwrap_or((0, 0))
}

pub fn foreground() -> HWND {
    x11::get().map(|x| x.active_window() as usize as HWND).unwrap_or(std::ptr::null_mut())
}

/// No taskbar button for this window (the self-test's windows).
pub fn hide_from_taskbar(window: HWND) {
    if let Some((x, w)) = x_of(window) {
        x.tell_wm(w, "_NET_WM_STATE", [1, x.atom("_NET_WM_STATE_SKIP_TASKBAR"), x.atom("_NET_WM_STATE_SKIP_PAGER"), 1, 0]);
    }
}

/// Shows a window where it is, without taking the focus.
pub fn show_quietly(window: HWND) {
    if let Some((x, w)) = x_of(window) {
        let _ = x.conn.map_window(w);
        let _ = x.conn.flush();
    }
}

/// Whether the desktop prefers dark: the portal's color-scheme setting (GNOME, KDE and others),
/// else the GTK theme's name.
pub fn system_dark() -> bool {
    let scheme = super::linux::portal::block_on(async {
        let settings = ashpd::desktop::settings::Settings::new().await.ok()?;
        settings.color_scheme().await.ok()
    });
    if let Some(scheme) = scheme {
        return scheme == ashpd::desktop::settings::ColorScheme::PreferDark;
    }
    std::env::var("GTK_THEME").map(|t| t.to_ascii_lowercase().contains("dark")).unwrap_or(false)
}

/// Puts text into another program: it gets the focus back and receives Ctrl+V through XTest.
/// X11 programs only; elsewhere the translation stays on the clipboard.
pub fn paste_into(target: HWND) {
    let Some((x, w)) = x_of(target) else { return };
    x.tell_wm(w, "_NET_ACTIVE_WINDOW", [2, x11rb::CURRENT_TIME, 0, 0, 0]);
    std::thread::sleep(std::time::Duration::from_millis(70));
    send_shortcut(x, 0x56);
}

/// Ctrl + a key through XTest, with every modifier the owner still holds released first.
pub(crate) fn send_shortcut(x: &x11::X, vk: u32) {
    use super::linux::keymap::{keycode_of, modifier_flag, vk_of};
    let mut keys: Vec<(u8, bool)> = x.keys_down().into_iter().filter(|k| modifier_flag(vk_of(*k as u32)) != 0).map(|k| (k, false)).collect();
    let (Some(ctrl), Some(key)) = (keycode_of(0xA2), keycode_of(vk)) else { return };
    keys.extend([(ctrl, true), (key, true), (key, false), (ctrl, false)]);
    x.fake_keys(&keys);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_stays_on_screen() {
        let area = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        assert_eq!(place_near((500, 300), (400, 200), area, 8), (420, 308));
        assert_eq!(place_near((1900, 300), (400, 200), area, 8).0, 1920 - 400 - 8);
        let (_, y) = place_near((500, 1000), (400, 200), area, 8);
        assert!(y + 200 <= 1000);
    }
}
