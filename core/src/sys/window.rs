//! Windows-side control of the application's windows, whatever framework draws them: DeepL Rust
//! creates each window once and hides and shows it with plain Win32 calls, so the mini window
//! appears within one frame and keeps its state.

use std::ptr::null_mut;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The Win32 handle behind any window that reports a raw window handle.
pub fn hwnd_of(window: &impl HasWindowHandle) -> Option<HWND> {
    let raw = window.window_handle().ok()?;
    match raw.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as HWND),
        _ => None,
    }
}

pub fn is_visible(window: HWND) -> bool {
    unsafe { IsWindowVisible(window) != 0 }
}

pub fn hide(window: HWND) {
    unsafe { ShowWindow(window, SW_HIDE) };
}

pub fn dpi(window: HWND) -> u32 {
    unsafe { GetDpiForWindow(window).max(96) }
}

/// The work area (screen minus taskbar) of the monitor that holds a point.
pub fn work_area(point: (i32, i32)) -> RECT {
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(POINT { x: point.0, y: point.1 }, MONITOR_DEFAULTTONEAREST), &mut info);
        info.rcWork
    }
}

pub fn dpi_at(point: (i32, i32)) -> u32 {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: point.0, y: point.1 }, MONITOR_DEFAULTTONEAREST);
        let (mut x, mut y) = (96u32, 96u32);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) == 0 { x.max(96) } else { 96 }
    }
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
    unsafe { SetWindowPos(window, null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE) };
}

pub fn bounds(window: HWND) -> RECT {
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        GetWindowRect(window, &mut rect);
        rect
    }
}

/// Shows a window and takes the keyboard focus from whichever program has it. Windows lets only
/// the foreground thread hand over focus, so DeepL Rust borrows its input queue for a moment.
pub fn show_focused(window: HWND, topmost: bool) {
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        } else {
            ShowWindow(window, SW_SHOW);
        }
        let other = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let mine = GetCurrentThreadId();
        let attached = other != 0 && other != mine && AttachThreadInput(mine, other, 1) != 0;
        let keep = SWP_NOMOVE | SWP_NOSIZE;
        SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, keep);
        if !topmost {
            SetWindowPos(window, HWND_NOTOPMOST, 0, 0, 0, 0, keep);
        }
        SetForegroundWindow(window);
        BringWindowToTop(window);
        if attached {
            AttachThreadInput(mine, other, 0);
        }
    }
}

/// Windows 11's rounded corners and frame shadow for a window without a system frame.
pub fn round_corners(window: HWND) {
    let round: i32 = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32);
    }
}

pub fn is_maximized(window: HWND) -> bool {
    unsafe { IsZoomed(window) != 0 || IsIconic(window) != 0 }
}

/// The mouse position on screen.
pub fn cursor() -> (i32, i32) {
    let mut point = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut point) };
    (point.x, point.y)
}

pub fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}

/// No taskbar button for this window (the self-test's windows).
pub fn hide_from_taskbar(window: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(window, GWL_EXSTYLE, ((style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW) as isize);
    }
}

/// Shows a window where it is, without taking the focus (the self-test's off-screen windows).
pub fn show_quietly(window: HWND) {
    unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
}

/// Whether Windows itself uses the dark theme for apps.
pub fn system_dark() -> bool {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let key = crate::util::wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = crate::util::wide("AppsUseLightTheme");
    let mut value = 1u32;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(),
            &mut value as *mut u32 as *mut _, &mut size)
    };
    status == 0 && value == 0
}

fn key_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// Puts text into another program: the translation goes to the clipboard, the program gets the
/// focus back and receives Ctrl+V, as if the owner pressed it.
pub fn paste_into(target: HWND) {
    unsafe {
        if target.is_null() || IsWindow(target) == 0 {
            return;
        }
        SetForegroundWindow(target);
    }
    // Give the program a moment to take the focus before the keystroke arrives.
    std::thread::sleep(std::time::Duration::from_millis(70));
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
        },
    };
    // Release any modifier still held from the triggering shortcut (Ctrl+Alt+T, Ctrl+R, etc.).
    let mut inputs = Vec::new();
    for vk in [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN, VK_CONTROL] {
        if key_down(vk) {
            inputs.push(key(vk, true));
        }
    }
    inputs.extend([key(VK_CONTROL, false), key(0x56, false), key(0x56, true), key(VK_CONTROL, true)]);
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_stays_on_screen() {
        let area = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        assert_eq!(place_near((500, 300), (400, 200), area, 8), (420, 308));
        // Near the right edge: pulled left.
        assert_eq!(place_near((1900, 300), (400, 200), area, 8).0, 1920 - 400 - 8);
        // Near the bottom: above the anchor.
        let (_, y) = place_near((500, 1000), (400, 200), area, 8);
        assert!(y + 200 <= 1000);
    }
}
