//! `deepl-rust.exe --selftest <folder>`: builds both windows off screen, without focus or taskbar
//! buttons, fills them with sample content, saves a picture of every screen (PrintWindow reads
//! GPUI's DirectX windows even off screen) and writes a report with timings and memory. It uses
//! no network and no account: its data folder is a fresh one inside <folder>.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::*;
use serde_json::{json, Value};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::Xps::PrintWindow;

use deepl_rust_core::sys::hook::{self, Gesture, Trigger};
use deepl_rust_core::sys::window as win;

use crate::hub::{self, hub, hub_mut};
use crate::main_view::SETTINGS_PAGE;

type Step = Box<dyn Fn(&mut App, &Path, &mut Value)>;

fn quick_hwnd(cx: &App) -> HWND {
    hub(cx).quick.as_ref().map(|(_, v)| v.read(cx).hwnd).unwrap_or(0) as HWND
}

fn main_hwnd(cx: &App) -> HWND {
    hub(cx).main.as_ref().map(|(_, v)| v.read(cx).hwnd_value()).unwrap_or(0) as HWND
}

fn set_theme(dark: bool, cx: &mut App) {
    hub_mut(cx).settings.theme = if dark { "dark" } else { "light" }.into();
    hub::apply_theme(cx);
}

fn main_page(page: usize, section: usize, cx: &mut App) {
    hub::with_main(cx, |v, _, cx| v.test_page(page, section, cx));
}

pub fn steps() -> Vec<Step> {
    let snap_quick = |name: &'static str| -> Step { Box::new(move |cx, dir, report| snap(quick_hwnd(cx), dir, name, report)) };
    let snap_main = |name: &'static str| -> Step { Box::new(move |cx, dir, report| snap(main_hwnd(cx), dir, name, report)) };
    vec![
        Box::new(|cx, _, report| {
            deepl_rust_core::i18n::set("en");
            report["layout_start"] = json!(layout(cx));
            press_f24();
            set_theme(false, cx);
            hub::with_quick(cx, |v, window, cx| {
                v.test_show(0, "The meeting was moved to Monday morning. Please send me the report before Friday.",
                    Some("Das Treffen wurde auf Montagmorgen verschoben. Bitte senden Sie mir den Bericht vor Freitag."), false, window, cx)
            });
        }),
        snap_quick("quick-translate-light"),
        Box::new(|cx, _, _| set_theme(true, cx)),
        snap_quick("quick-translate-dark"),
        Box::new(|cx, _, _| {
            set_theme(false, cx);
            hub::with_quick(cx, |v, window, cx| v.test_show(0, "Hi", Some("Привет"), false, window, cx));
        }),
        snap_quick("quick-translate-short"),
        Box::new(|cx, _, _| {
            let long = "Das Treffen wurde auf Montagmorgen verschoben, weil mehrere Kollegen noch auf Dienstreise sind und erst am Wochenende zurückkehren. \
                Bitte senden Sie mir den Bericht vor Freitag, damit ich genug Zeit habe, ihn durchzulesen und meine Anmerkungen vorzubereiten. \
                Falls Sie Fragen zu den Zahlen im dritten Abschnitt haben, schreiben Sie mir einfach eine kurze Nachricht.\n\n\
                Außerdem möchte ich daran erinnern, dass die neue Version der Präsentation bis Mittwoch fertig sein muss. \
                Die Kunden erwarten eine klare Übersicht über die Ergebnisse des letzten Quartals und einen realistischen Plan für das nächste Jahr.";
            hub::with_quick(cx, |v, window, cx| v.test_show(0, long, Some(long), false, window, cx));
        }),
        snap_quick("quick-translate-long"),
        Box::new(|cx, _, _| {
            set_theme(false, cx);
            hub::with_quick(cx, |v, window, cx| v.test_show(0, "Loading", None, false, window, cx));
        }),
        snap_quick("quick-busy"),
        Box::new(|cx, _, _| {
            hub::with_quick(cx, |v, window, cx| {
                v.test_show(1, "Their going to the office tomorow, but they has not sent the report yet.",
                    Some("They're going to the office tomorrow, but they haven't sent the report yet."), false, window, cx)
            });
        }),
        snap_quick("quick-write"),
        Box::new(|cx, _, _| {
            hub::with_quick(cx, |v, window, cx| {
                v.test_show(1, "Their going to the office tomorow.", Some("They're going to the office tomorrow."), true, window, cx)
            });
        }),
        snap_quick("quick-write-style"),
        Box::new(|cx, _, report| {
            // A gesture while signed out: measures the way from the gesture to the window content.
            let at = Instant::now();
            let gesture = Gesture { trigger: Trigger::Gesture, text: Some("Hello world, this is a test of the mini window.".into()), private: false,
                source_window: 0, anchor: (0, 0), millis_to_text: 0, injected: false };
            hub::with_quick(cx, |v, window, cx| v.on_gesture(gesture, window, cx));
            report["gesture_handled_ms"] = json!(at.elapsed().as_secs_f64() * 1000.0);
        }),
        snap_quick("quick-sign-in"),
        Box::new(|cx, _, _| main_page(0, 0, cx)),
        snap_main("main-empty-light"),
        Box::new(|cx, _, _| set_theme(true, cx)),
        snap_main("main-empty-dark"),
        Box::new(|cx, _, _| {
            set_theme(false, cx);
            hub::with_main(cx, |v, window, cx| v.test_fill(window, cx));
            main_page(0, 0, cx);
        }),
        snap_main("main-translate-light"),
        Box::new(|cx, _, _| set_theme(true, cx)),
        snap_main("main-translate-dark"),
        Box::new(|cx, _, _| main_page(1, 0, cx)),
        snap_main("main-write-dark"),
        Box::new(|cx, _, _| set_theme(false, cx)),
        snap_main("main-write-light"),
        Box::new(|cx, _, _| main_page(2, 0, cx)),
        snap_main("main-images"),
        Box::new(|cx, _, _| main_page(3, 0, cx)),
        snap_main("main-documents"),
        Box::new(|cx, _, _| {
            for (source, result) in [
                ("Good morning", "Guten Morgen"),
                ("The invoice is attached.", "Die Rechnung ist beigefügt."),
                ("Could you check the numbers again?", "Könnten Sie die Zahlen noch einmal überprüfen?"),
            ] {
                hub::remember("translate", source, result, "EN", "DE", cx);
            }
            main_page(5, 0, cx);
        }),
        snap_main("main-history"),
        Box::new(|cx, _, _| main_page(4, 0, cx)),
        snap_main("main-voice"),
        Box::new(|cx, _, _| main_page(6, 0, cx)),
        snap_main("settings-general"),
        Box::new(|cx, _, _| main_page(6, 1, cx)),
        snap_main("settings-shortcuts"),
        Box::new(|cx, _, _| main_page(6, 2, cx)),
        snap_main("settings-files-translation"),
        Box::new(|cx, _, _| main_page(6, 3, cx)),
        snap_main("settings-looks"),
        // The same with this PC's Windows accent colour, light and dark.
        Box::new(|cx, _, _| {
            hub_mut(cx).settings.accent = "windows".into();
            hub::apply_theme(cx);
        }),
        snap_main("settings-looks-accent"),
        Box::new(|cx, _, _| {
            set_theme(true, cx);
            main_page(0, 0, cx);
        }),
        snap_main("main-translate-accent-dark"),
        Box::new(|cx, _, _| {
            hub_mut(cx).settings.accent = "deepl".into();
            set_theme(false, cx);
            main_page(6, 4, cx);
        }),
        snap_main("settings-advanced"),
        Box::new(|cx, _, _| main_page(6, 6, cx)),
        snap_main("settings-about"),
        Box::new(|cx, _, _| main_page(6, 5, cx)),
        snap_main("settings-account"),
        // Clicks, posted to the windows as Windows would deliver them (the real cursor stays put):
        // a title bar tab, the menu button (a Kit Button), a settings section, the mini window's tab.
        Box::new(|cx, _, _| {
            main_page(0, 0, cx);
            hub::with_quick(cx, |v, window, cx| v.test_show(0, "Hello", Some("Hallo"), false, window, cx));
        }),
        // What Windows is told each part of the main window is (client, caption, a window button):
        // a mouse move first, since GPUI answers from the element under the last pointer position.
        Box::new(|cx, _, _| hover(main_hwnd(cx), 500., 400.)),
        Box::new(|cx, _, _| hit_test("hit_main_page", main_hwnd(cx), 500., 400.)),
        Box::new(|cx, _, _| hover(main_hwnd(cx), 200., 24.)),
        Box::new(|cx, _, _| hit_test("hit_main_tab", main_hwnd(cx), 200., 24.)),
        Box::new(|cx, _, _| hover(main_hwnd(cx), 24., 24.)),
        Box::new(|cx, _, _| hit_test("hit_main_menu_button", main_hwnd(cx), 24., 24.)),
        Box::new(|cx, _, _| hover(main_hwnd(cx), 800., 24.)),
        Box::new(|cx, _, _| hit_test("hit_main_title_space", main_hwnd(cx), 800., 24.)),
        Box::new(|cx, _, _| hover(main_hwnd(cx), window_width(main_hwnd(cx)) - 17., 24.)),
        Box::new(|cx, _, _| hit_test("hit_main_close", main_hwnd(cx), window_width(main_hwnd(cx)) - 17., 24.)),
        // "Sign in" sits left of the three window buttons.
        Box::new(|cx, _, _| hover(main_hwnd(cx), window_width(main_hwnd(cx)) - 150., 24.)),
        Box::new(|cx, _, _| hit_test("hit_main_sign_in", main_hwnd(cx), window_width(main_hwnd(cx)) - 150., 24.)),
        Box::new(|cx, _, _| hover(quick_hwnd(cx), 200., 34.)),
        Box::new(|cx, _, _| hit_test("hit_quick_tab", quick_hwnd(cx), 200., 34.)),
        Box::new(|cx, _, _| hover(main_hwnd(cx), 500., 400.)),
        Box::new(|cx, _, _| hit_test("hit_main_page_again", main_hwnd(cx), 500., 400.)),
        Box::new(|_, _, report| {
            for (name, answer) in HITS.lock().map(|h| h.clone()).unwrap_or_default() {
                report[name] = json!(answer);
            }
        }),
        Box::new(|cx, _, _| click(main_hwnd(cx), 200., 24.)),
        Box::new(|cx, _, report| {
            report["click_main_tab"] = json!(main_where(cx).0 == 1);
            set_theme(true, cx);
            click(main_hwnd(cx), 24., 24.);
        }),
        Box::new(|cx, dir, report| snap(main_hwnd(cx), dir, "main-menu", report)),
        Box::new(|cx, _, _| {
            set_theme(false, cx);
            // Escape closes the menu; then straight to the settings for the section click.
            press_escape(main_hwnd(cx));
            main_page(6, 0, cx);
        }),
        Box::new(|cx, _, _| {
            press_escape(main_hwnd(cx));
            main_page(0, 0, cx);
        }),
        Box::new(|cx, _, _| click(main_hwnd(cx), 400., 76.)),
        Box::new(|cx, dir, report| snap(main_hwnd(cx), dir, "main-select-open", report)),
        Box::new(|cx, _, _| {
            press_escape(main_hwnd(cx));
            main_page(6, 0, cx);
        }),
        Box::new(|cx, _, _| click(main_hwnd(cx), 80., 120.)),
        Box::new(|cx, _, report| {
            report["click_settings_section"] = json!(main_where(cx) == (SETTINGS_PAGE, 1));
            click(quick_hwnd(cx), 200., 34.);
        }),
        Box::new(|cx, _, report| {
            let page = hub(cx).quick.as_ref().map(|(_, v)| v.read(cx).page).unwrap_or(0);
            report["click_quick_tab"] = json!(page == 1);
        }),
        Box::new(|cx, dir, report| {
            let seen = hook::F24_SEEN.load(std::sync::atomic::Ordering::SeqCst);
            report["raw_input_f24_events"] = json!(seen);
            report["raw_input_ok"] = json!(seen >= 2);
            let (working, private) = deepl_rust_core::util::memory_mb();
            report["memory_working_set_mb"] = json!(working);
            report["memory_private_mb"] = json!(private);
            report["layout"] = json!(layout(cx));
            let fg = win::foreground();
            let ours = fg == quick_hwnd(cx) || fg == main_hwnd(cx);
            report["foreground_is_ours"] = json!(ours);
            let _ = std::fs::write(dir.join("report.json"), serde_json::to_string_pretty(report).unwrap_or_default());
            hook::stop();
            cx.quit();
        }),
    ]
}

/// What GPUI and Windows each think the windows' sizes are.
pub fn layout(cx: &mut App) -> Vec<String> {
    let mut out = Vec::new();
    for (name, hwnd) in [("quick", quick_hwnd(cx)), ("main", main_hwnd(cx))] {
        let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client) };
        let rect = win::bounds(hwnd);
        out.push(format!("{name}: window {}x{} at {},{}; client {}x{}; dpi {}", rect.right - rect.left, rect.bottom - rect.top, rect.left, rect.top,
            client.right, client.bottom, win::dpi(hwnd)));
    }
    hub::with_quick(cx, |_, window, _| out.push(format!("quick viewport {:?} scale {}", window.viewport_size(), window.scale_factor())));
    hub::with_main(cx, |_, window, _| out.push(format!("main viewport {:?} scale {}", window.viewport_size(), window.scale_factor())));
    out
}

/// Puts a window far off screen and shows it there without activating it.
pub fn park(window: HWND, width: i32, height: i32) {
    win::hide_from_taskbar(window);
    win::set_bounds(window, -32000, -32000, width, height);
    win::show_quietly(window);
}

pub fn run_steps(dir: PathBuf, mut report: Value, cx: &mut App) {
    let steps = steps();
    cx.spawn(async move |cx: &mut AsyncApp| {
        for step in steps {
            // Long enough for the fade-ins to finish before a picture is taken.
            cx.background_executor().timer(Duration::from_millis(450)).await;
            cx.update(|cx| step(cx, &dir, &mut report));
        }
    })
    .detach();
    // A watchdog, so that a stuck test never stays running.
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(Duration::from_secs(60)).await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

fn main_where(cx: &mut App) -> (usize, usize) {
    hub(cx).main.as_ref().map(|(_, v)| v.read(cx).test_where()).unwrap_or((0, 0))
}

fn to_device(window: HWND, x: f32, y: f32) -> (i32, i32) {
    let scale = win::dpi(window) as f32 / 96.0;
    ((x * scale) as i32, (y * scale) as i32)
}

fn window_width(window: HWND) -> f32 {
    let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(window, &mut client) };
    client.right as f32 / (win::dpi(window) as f32 / 96.0)
}

fn hover(window: HWND, x: f32, y: f32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MOUSEMOVE};
    let (x, y) = to_device(window, x, y);
    unsafe { PostMessageW(window, WM_MOUSEMOVE, 0, (((y as u32) << 16) | (x as u32 & 0xffff)) as isize) };
}

/// Hit-test answers, asked from another thread: the window procedure runs on the UI thread, which
/// must be free (not inside a self-test step) to call back into GPUI.
static HITS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// Asks WM_NCHITTEST at a point of the client area; the answer, by name, lands in HITS.
fn hit_test(name: &'static str, window: HWND, x: f32, y: f32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_NCHITTEST};
    let (x, y) = to_device(window, x, y);
    let mut point = POINT { x, y };
    unsafe { ClientToScreen(window, &mut point) };
    let at = (((point.y as u32) & 0xffff) << 16) | (point.x as u32 & 0xffff);
    let window = window as isize;
    std::thread::spawn(move || {
        let code = unsafe { SendMessageW(window as HWND, WM_NCHITTEST, 0, at as isize) };
        let answer = match code {
            1 => "client".to_string(),
            2 => "caption".to_string(),
            8 => "minimize".to_string(),
            9 => "maximize".to_string(),
            20 => "close".to_string(),
            other => format!("code {other}"),
        };
        if let Ok(mut hits) = HITS.lock() {
            hits.push((name.to_string(), answer));
        }
    });
}

fn press_escape(window: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN, WM_KEYUP};
    unsafe {
        PostMessageW(window, WM_KEYDOWN, 0x1B, 0x0001_0001);
        PostMessageW(window, WM_KEYUP, 0x1B, 0xC001_0001u32 as isize);
    }
}

/// A left click at a point of the window, in logical pixels of its client area.
fn click(window: HWND, x: f32, y: f32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE};
    let scale = win::dpi(window) as f32 / 96.0;
    let (x, y) = ((x * scale) as u32, (y * scale) as u32);
    let at = ((y << 16) | (x & 0xffff)) as isize;
    unsafe {
        PostMessageW(window, WM_MOUSEMOVE, 0, at);
        // wParam 1: MK_LBUTTON, the left button is down.
        PostMessageW(window, WM_LBUTTONDOWN, 1, at);
        PostMessageW(window, WM_LBUTTONUP, 0, at);
    }
}

/// F24 exists on no keyboard and no program reacts to it; it only proves that the system thread
/// receives keystrokes through Raw Input.
fn press_f24() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: 0x87, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } },
    };
    let inputs = [key(false), key(true)];
    unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

fn snap(window: HWND, dir: &Path, name: &str, report: &mut Value) {
    let at = Instant::now();
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut origin = POINT { x: 0, y: 0 };
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(window, &mut rect);
        windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(window, &mut client);
        ClientToScreen(window, &mut origin);
    }
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let Some(rgba) = capture(window, width, height) else {
        report[format!("error_{name}")] = json!("PrintWindow failed");
        return;
    };
    let ox = (origin.x - rect.left).max(0);
    let oy = (origin.y - rect.top).max(0);
    let cw = client.right.min(width - ox).max(1);
    let ch = client.bottom.min(height - oy).max(1);
    let (out_w, out_h, cropped) = if ox > 0 || oy > 0 || cw < width || ch < height {
        let mut out = Vec::with_capacity((cw * ch * 4) as usize);
        for row in oy..(oy + ch) {
            let start = ((row * width + ox) * 4) as usize;
            let end = start + (cw * 4) as usize;
            out.extend_from_slice(&rgba[start..end]);
        }
        (cw, ch, out)
    } else {
        (width, height, rgba)
    };
    let path = dir.join(format!("{name}.png"));
    let written = write_png(&path, out_w as u32, out_h as u32, &cropped);
    if let Some(list) = report["snapshots"].as_array_mut() {
        list.push(json!({
            "name": name,
            "width": out_w,
            "height": out_h,
            "capture_ms": at.elapsed().as_secs_f64() * 1000.0,
            "saved": written.is_ok(),
            "colours": colours(&cropped),
        }));
    }
}

/// The window's pixels as RGBA, drawn by the window itself (flag 2: PW_RENDERFULLCONTENT).
fn capture(window: HWND, width: i32, height: i32) -> Option<Vec<u8>> {
    if width <= 0 || height <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(dc, bitmap as _);
        let ok = PrintWindow(window, dc, 2) != 0;
        SelectObject(dc, old);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = -height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        GetDIBits(dc, bitmap, 0, height as u32, pixels.as_mut_ptr() as _, &mut info, DIB_RGB_COLORS);
        DeleteObject(bitmap as _);
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        if !ok {
            return None;
        }
        for p in pixels.chunks_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Some(pixels)
    }
}

fn colours(rgba: &[u8]) -> usize {
    rgba.chunks(4).map(|p| (p[0], p[1], p[2])).collect::<std::collections::HashSet<_>>().len()
}

/// A PNG with uncompressed deflate blocks: no dependency, good enough for test pictures.
fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for row in rgba.chunks(width as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(if i + 1 == blocks.len() { 1 } else { 0 });
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    std::fs::write(path, png)
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in data {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for byte in data {
        a = (a + *byte as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

/// `--bench`: what a start into the tray costs and what the main window adds and gives back.
/// Off screen, no keyboard hooks, its own data folder; writes bench.json and quits.
pub fn bench(dir: PathBuf, windows_ms: f64, cx: &mut App) {
    cx.spawn(async move |cx: &mut AsyncApp| {
        let wait = |ms: u64| cx.background_executor().timer(Duration::from_millis(ms));
        let memory = || {
            let (working, private) = deepl_rust_core::util::memory_mb();
            json!({ "working_set_mb": working, "private_mb": private })
        };
        let mut report = json!({ "windows_ready_ms": windows_ms, "at_start": memory() });
        wait(3000).await;
        deepl_rust_core::util::trim_memory();
        wait(500).await;
        report["tray_idle"] = memory();
        let made = cx.update(|cx| {
            let started = Instant::now();
            let ok = crate::create_main(cx).is_ok();
            hub::with_main(cx, |v, _, cx| v.test_page(0, 0, cx));
            ok.then(|| started.elapsed().as_secs_f64() * 1000.0)
        });
        report["main_window_made_ms"] = json!(made);
        wait(1500).await;
        report["with_main_window"] = memory();
        // Parked windows count as shown; hide it as the close button would, then release it.
        if let Some(hwnd) = cx.update(|cx| hub(cx).main.as_ref().map(|(_, v)| v.read(cx).hwnd_value())) {
            win::hide(hwnd as HWND);
        }
        wait(200).await;
        cx.update(hub::release_main_now);
        wait(1500).await;
        deepl_rust_core::util::trim_memory();
        wait(500).await;
        report["after_release"] = memory();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("bench.json"), serde_json::to_string_pretty(&report).unwrap_or_default());
        cx.update(|cx| cx.quit());
    })
    .detach();
}


#[cfg(test)]
mod tests {
    // Named imports: GPUI's glob brings its own `test` macro, which shadows Rust's.
    use super::{adler32, crc32};

    #[test]
    fn checksums_match_known_values() {
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }
}
