//! macOS control of the application's windows, the counterpart of the Win32 calls on Windows: the
//! windows are created once by GPUI and then hidden, moved and shown through AppKit, so the mini
//! window appears at once and keeps its state.
//!
//! A window handle is the `NSView` that GPUI reports through raw-window-handle. Coordinates are
//! points with the origin at the top left of the main screen and y growing downwards, as on
//! Windows; `dpi` is always 96 because AppKit already works in points.

use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{ClassType, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSPanel, NSRunningApplication, NSScreen, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSUserDefaults};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub use super::neutral::{HWND, RECT};

/// The views handed out by `hwnd_of`, to find which one is in front.
static KNOWN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// The window handle (the GPUI content view) behind any window that reports a raw window handle.
pub fn hwnd_of(window: &impl HasWindowHandle) -> Option<HWND> {
    let raw = window.window_handle().ok()?;
    match raw.as_raw() {
        RawWindowHandle::AppKit(appkit) => {
            let view = appkit.ns_view.as_ptr();
            let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
            if !known.contains(&(view as usize)) {
                known.push(view as usize);
            }
            Some(view as HWND)
        }
        _ => None,
    }
}

/// The AppKit window of a handle, on the main thread only.
fn ns_window(window: HWND, _mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    if window.is_null() {
        return None;
    }
    // SAFETY: handles come from `hwnd_of`, and GPUI keeps its windows (and views) for the life
    // of the app: DeepL Rust hides them and never closes them.
    let view: &NSView = unsafe { &*(window as *const NSView) };
    view.window()
}

fn with_window<R>(window: HWND, fallback: R, f: impl FnOnce(&NSWindow, MainThreadMarker) -> R) -> R {
    let Some(mtm) = MainThreadMarker::new() else { return fallback };
    match ns_window(window, mtm) {
        Some(w) => f(&w, mtm),
        None => fallback,
    }
}

/// The height of the main screen, which turns AppKit's bottom-up y into the top-down y used here.
fn primary_height(mtm: MainThreadMarker) -> f64 {
    NSScreen::screens(mtm).firstObject().map(|s| s.frame().size.height).unwrap_or(0.0)
}

fn to_rect(frame: NSRect, height: f64) -> RECT {
    let top = height - (frame.origin.y + frame.size.height);
    RECT {
        left: frame.origin.x.round() as i32,
        top: top.round() as i32,
        right: (frame.origin.x + frame.size.width).round() as i32,
        bottom: (top + frame.size.height).round() as i32,
    }
}

fn to_frame(x: i32, y: i32, width: i32, height: i32, screen_height: f64) -> NSRect {
    NSRect::new(
        NSPoint::new(x as f64, screen_height - y as f64 - height as f64),
        NSSize::new(width.max(1) as f64, height.max(1) as f64),
    )
}

pub fn is_visible(window: HWND) -> bool {
    with_window(window, false, |w, _| w.isVisible())
}

/// Hides a window. When the main window goes, the app leaves the Dock and the app switcher again
/// and lives in the menu bar only.
pub fn hide(window: HWND) {
    with_window(window, (), |w, mtm| {
        w.orderOut(None);
        if !w.isKindOfClass(NSPanel::class()) {
            NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        }
    });
}

pub fn dpi(_window: HWND) -> u32 {
    96
}

/// The visible area (screen minus menu bar and Dock) of the screen that holds a point.
pub fn work_area(point: (i32, i32)) -> RECT {
    let Some(mtm) = MainThreadMarker::new() else {
        return RECT { left: 0, top: 0, right: 1440, bottom: 900 };
    };
    let height = primary_height(mtm);
    let screens = NSScreen::screens(mtm);
    let mut best: Option<RECT> = None;
    for screen in screens.iter() {
        let whole = to_rect(screen.frame(), height);
        let visible = to_rect(screen.visibleFrame(), height);
        if point.0 >= whole.left && point.0 < whole.right && point.1 >= whole.top && point.1 < whole.bottom {
            return visible;
        }
        best.get_or_insert(visible);
    }
    best.unwrap_or(RECT { left: 0, top: 0, right: 1440, bottom: 900 })
}

pub fn dpi_at(_point: (i32, i32)) -> u32 {
    96
}

/// Where a window of this size goes so that it sits below the anchor and stays on its screen.
/// Above the anchor if there is no room below.
pub fn place_near(anchor: (i32, i32), size: (i32, i32), area: RECT, gap: i32) -> (i32, i32) {
    let (width, height) = size;
    let x = (anchor.0 - width / 5).min(area.right - width - gap).max(area.left + gap);
    let below = anchor.1 + gap;
    let y = if below + height <= area.bottom - gap {
        below
    } else {
        (anchor.1 - height - gap * 3).max(area.top + gap)
    };
    (x, y)
}

pub fn set_bounds(window: HWND, x: i32, y: i32, width: i32, height: i32) {
    with_window(window, (), |w, mtm| {
        w.setFrame_display(to_frame(x, y, width, height, primary_height(mtm)), true);
    });
    super::hook::window_moved(window);
}

pub fn bounds(window: HWND) -> RECT {
    with_window(window, RECT::default(), |w, mtm| to_rect(w.frame(), primary_height(mtm)))
}

/// Shows a window and gives it the keyboard. The mini window (`topmost`) is a non-activating
/// panel: it takes the keys without making DeepL Rust the active app, so the program the text
/// came from stays in front and gets its paste back. The main window brings the app forward,
/// with a Dock icon while it is open.
pub fn show_focused(window: HWND, topmost: bool) {
    with_window(window, (), |w, mtm| {
        if w.isMiniaturized() {
            w.deminiaturize(None);
        }
        let app = NSApplication::sharedApplication(mtm);
        if topmost {
            w.orderFrontRegardless();
            w.makeKeyWindow();
        } else {
            app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
            w.makeKeyAndOrderFront(None);
        }
    });
}

/// Windows 11 needs this for frameless windows; macOS rounds and shadows them itself.
pub fn round_corners(_window: HWND) {}

pub fn is_maximized(window: HWND) -> bool {
    with_window(window, false, |w, _| w.isZoomed() || w.isMiniaturized())
}

/// The mouse position on screen, top-down points. Safe from any thread.
pub fn cursor() -> (i32, i32) {
    use core_graphics::event::CGEvent;
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
    CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
        .ok()
        .and_then(|source| CGEvent::new(source).ok())
        .map(|event| {
            let point = event.location();
            (point.x.round() as i32, point.y.round() as i32)
        })
        .unwrap_or((0, 0))
}

/// The DeepL Rust window that has the keyboard, or none (null) when another app has it.
pub fn foreground() -> HWND {
    let Some(mtm) = MainThreadMarker::new() else { return std::ptr::null_mut() };
    let Some(key) = NSApplication::sharedApplication(mtm).keyWindow() else { return std::ptr::null_mut() };
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for view in known {
        if let Some(w) = ns_window(view as HWND, mtm) {
            if Retained::as_ptr(&w) == Retained::as_ptr(&key) {
                return view as HWND;
            }
        }
    }
    std::ptr::null_mut()
}

/// Windows only (the self-test's windows); a panel has no Dock presence anyway.
pub fn hide_from_taskbar(_window: HWND) {}

/// Shows a window where it is, without taking the keyboard.
pub fn show_quietly(window: HWND) {
    with_window(window, (), |w, _| w.orderFrontRegardless());
}

/// Whether macOS uses the dark appearance. Safe from any thread.
pub fn system_dark() -> bool {
    NSUserDefaults::standardUserDefaults()
        .stringForKey(&NSString::from_str("AppleInterfaceStyle"))
        .is_some_and(|style| style.to_string().eq_ignore_ascii_case("dark"))
}

/// Puts text into another program: the translation is already on the clipboard; the program
/// (`target` is its process id) is brought forward and gets Cmd+V, as if the owner pressed it.
/// Needs the Accessibility permission; without it macOS drops the keystroke.
pub fn paste_into(target: HWND) {
    let pid = target as isize as i32;
    if pid > 0 {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            #[allow(deprecated)]
            app.activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::ActivateIgnoringOtherApps);
        }
    }
    // Give the program a moment to take the focus before the keystroke arrives.
    std::thread::sleep(std::time::Duration::from_millis(70));
    super::hook::post_command_key(super::hook::KEY_V);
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

    #[test]
    fn frames_flip_between_top_down_and_bottom_up() {
        let frame = to_frame(100, 50, 400, 300, 900.0);
        assert_eq!((frame.origin.x, frame.origin.y), (100.0, 550.0));
        assert_eq!(to_rect(frame, 900.0), RECT { left: 100, top: 50, right: 500, bottom: 350 });
    }
}
