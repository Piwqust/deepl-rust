//! Picking an area of the screen, as DeepL's screen-capture translation does: the screen freezes
//! under a dark veil, the owner drags a rectangle, Esc or a right click cancels. Returns the pixels
//! of the rectangle (BGRA, top row first) and where it was.

use std::cell::RefCell;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::util::wide;

pub struct Shot {
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The rectangle on the screen, in physical pixels.
    pub rect: RECT,
}

struct Session {
    size: (i32, i32),
    hint_area: RECT,
    screen: HDC,
    dimmed: HDC,
    start: Option<POINT>,
    current: POINT,
    done: bool,
    chosen: Option<RECT>,
    hint: Vec<u16>,
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

fn normalized(a: POINT, b: POINT) -> RECT {
    RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x), bottom: a.y.max(b.y) }
}

/// Runs its own message loop until the owner has chosen or cancelled.
pub fn pick_area() -> Option<Shot> {
    unsafe {
        let origin = POINT { x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let size = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let desktop = GetDC(null_mut());
        let screen = CreateCompatibleDC(desktop);
        let screen_bitmap = CreateCompatibleBitmap(desktop, size.0, size.1);
        let old_screen = SelectObject(screen, screen_bitmap as _);
        BitBlt(screen, 0, 0, size.0, size.1, desktop, origin.x, origin.y, SRCCOPY | CAPTUREBLT);
        // The veil: the frozen screen under 45 % black.
        let dimmed = CreateCompatibleDC(desktop);
        let dimmed_bitmap = CreateCompatibleBitmap(desktop, size.0, size.1);
        let old_dimmed = SelectObject(dimmed, dimmed_bitmap as _);
        BitBlt(dimmed, 0, 0, size.0, size.1, screen, 0, 0, SRCCOPY);
        let black = CreateCompatibleDC(desktop);
        let black_bitmap = CreateCompatibleBitmap(desktop, 1, 1);
        let old_black = SelectObject(black, black_bitmap as _);
        SetPixel(black, 0, 0, 0);
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 115, AlphaFormat: 0 };
        AlphaBlend(dimmed, 0, 0, size.0, size.1, black, 0, 0, 1, 1, blend);
        SelectObject(black, old_black);
        DeleteObject(black_bitmap as _);
        DeleteDC(black);
        ReleaseDC(null_mut(), desktop);

        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let mut monitor: MONITORINFO = std::mem::zeroed();
        monitor.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let hint_area = if GetMonitorInfoW(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0 {
            RECT {
                left: monitor.rcWork.left - origin.x,
                top: monitor.rcWork.top - origin.y,
                right: monitor.rcWork.right - origin.x,
                bottom: monitor.rcWork.bottom - origin.y,
            }
        } else {
            RECT { left: 0, top: 0, right: size.0, bottom: size.1 }
        };

        SESSION.with(|s| {
            *s.borrow_mut() = Some(Session {
                size,
                hint_area,
                screen,
                dimmed,
                start: None,
                current: POINT { x: 0, y: 0 },
                done: false,
                chosen: None,
                hint: wide("Выберите область для снимка экрана. Нажмите Escape для отмены."),
            })
        });

        let instance = GetModuleHandleW(null());
        let class = wide("DeepLRustCapture");
        let definition = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&definition);
        let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.as_ptr(), wide("DeepL Rust").as_ptr(), WS_POPUP,
            origin.x, origin.y, size.0, size.1, null_mut(), null_mut(), instance, null());
        let mut result = None;
        if !window.is_null() {
            ShowWindow(window, SW_SHOW);
            SetForegroundWindow(window);
            SetFocus(window);
            let mut message: MSG = std::mem::zeroed();
            while !SESSION.with(|s| s.borrow().as_ref().is_none_or(|s| s.done)) {
                if GetMessageW(&mut message, null_mut(), 0, 0) <= 0 {
                    break;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            DestroyWindow(window);
            result = SESSION.with(|s| s.borrow().as_ref().and_then(|s| s.chosen)).and_then(|rect| copy_pixels(screen, rect, origin));
        }

        SESSION.with(|s| *s.borrow_mut() = None);
        SelectObject(screen, old_screen);
        DeleteObject(screen_bitmap as _);
        DeleteDC(screen);
        SelectObject(dimmed, old_dimmed);
        DeleteObject(dimmed_bitmap as _);
        DeleteDC(dimmed);
        result
    }
}

/// `rect` is in window coordinates; the result carries screen coordinates.
unsafe fn copy_pixels(screen: HDC, rect: RECT, origin: POINT) -> Option<Shot> {
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width < 4 || height < 4 {
        return None;
    }
    let part = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, width, height);
    let old = SelectObject(part, bitmap as _);
    BitBlt(part, 0, 0, width, height, screen, rect.left, rect.top, SRCCOPY);
    SelectObject(part, old);
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    // Negative height: rows top first.
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bgra = vec![0u8; (width * height * 4) as usize];
    let lines = GetDIBits(part, bitmap, 0, height as u32, bgra.as_mut_ptr() as *mut _, &mut info, DIB_RGB_COLORS);
    DeleteObject(bitmap as _);
    DeleteDC(part);
    if lines == 0 {
        return None;
    }
    // GDI leaves alpha at zero; OCR expects opaque pixels.
    for pixel in bgra.chunks_mut(4) {
        pixel[3] = 255;
    }
    Some(Shot {
        bgra,
        width: width as u32,
        height: height as u32,
        rect: RECT { left: rect.left + origin.x, top: rect.top + origin.y, right: rect.right + origin.x, bottom: rect.bottom + origin.y },
    })
}

unsafe fn paint(window: HWND) {
    let mut paint: PAINTSTRUCT = std::mem::zeroed();
    let target = BeginPaint(window, &mut paint);
    SESSION.with(|s| {
        let s = s.borrow();
        let Some(s) = s.as_ref() else { return };
        // Drawn off screen first, so the selection never flickers.
        let buffer = CreateCompatibleDC(target);
        let bitmap = CreateCompatibleBitmap(target, s.size.0, s.size.1);
        let old = SelectObject(buffer, bitmap as _);
        BitBlt(buffer, 0, 0, s.size.0, s.size.1, s.dimmed, 0, 0, SRCCOPY);
        if let Some(start) = s.start {
            let r = normalized(start, s.current);
            BitBlt(buffer, r.left, r.top, r.right - r.left, r.bottom - r.top, s.screen, r.left, r.top, SRCCOPY);
            // DeepL's selection border is white (ScreenCaptureView.Selection.Border).
            let pen = CreatePen(PS_SOLID, 2, 0x00FF_FFFF);
            let old_pen = SelectObject(buffer, pen as _);
            let old_brush = SelectObject(buffer, GetStockObject(NULL_BRUSH));
            Rectangle(buffer, r.left, r.top, r.right, r.bottom);
            SelectObject(buffer, old_brush);
            SelectObject(buffer, old_pen);
            DeleteObject(pen as _);
        } else {
            // A hint panel in DeepL's colours (ScreenCapturePanel: Gray700 with white text), centered on the active monitor.
            let mon_w = s.hint_area.right - s.hint_area.left;
            let width = 620.min((mon_w - 32).max(200));
            let left = s.hint_area.left + (mon_w - width) / 2;
            let top = s.hint_area.top + 40;
            let panel = RECT { left, top, right: left + width, bottom: top + 52 };
            let brush = CreateSolidBrush(0x003E_3E3E);
            FillRect(buffer, &panel, brush);
            DeleteObject(brush as _);
            SetBkMode(buffer, TRANSPARENT as i32);
            SetTextColor(buffer, 0x00FF_FFFF);
            let font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0,
                wide("Segoe UI").as_ptr());
            let old_font = SelectObject(buffer, font as _);
            let mut text_rect = panel;
            DrawTextW(buffer, s.hint.as_ptr(), -1, &mut text_rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            SelectObject(buffer, old_font);
            DeleteObject(font as _);
        }
        BitBlt(target, 0, 0, s.size.0, s.size.1, buffer, 0, 0, SRCCOPY);
        SelectObject(buffer, old);
        DeleteObject(bitmap as _);
        DeleteDC(buffer);
    });
    EndPaint(window, &paint);
}

fn point(lparam: LPARAM) -> POINT {
    POINT { x: (lparam & 0xFFFF) as i16 as i32, y: ((lparam >> 16) & 0xFFFF) as i16 as i32 }
}

fn finish(chosen: Option<RECT>) {
    SESSION.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.done = true;
            s.chosen = chosen;
        }
    });
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => {
            paint(window);
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            let at = point(lparam);
            SESSION.with(|s| {
                if let Some(s) = s.borrow_mut().as_mut() {
                    s.start = Some(at);
                    s.current = at;
                }
            });
            SetCapture(window);
            InvalidateRect(window, null(), 0);
            0
        }
        WM_MOUSEMOVE => {
            let at = point(lparam);
            let dragging = SESSION.with(|s| {
                let mut s = s.borrow_mut();
                let s = s.as_mut()?;
                s.current = at;
                s.start
            });
            if dragging.is_some() {
                InvalidateRect(window, null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            let rect = SESSION.with(|s| s.borrow().as_ref().and_then(|s| s.start.map(|start| normalized(start, point(lparam)))));
            finish(rect);
            0
        }
        WM_RBUTTONUP => {
            finish(None);
            0
        }
        WM_KEYDOWN if wparam == 0x1B => {
            finish(None);
            0
        }
        WM_KILLFOCUS => {
            // Another window took over (Alt+Tab): give up, like DeepL.
            let dragging = SESSION.with(|s| s.borrow().as_ref().is_some_and(|s| s.start.is_some()));
            if !dragging {
                finish(None);
            }
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}
