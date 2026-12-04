//! Tests against a real X server: the Linux CI job runs the core tests under Xvfb. Without
//! `DISPLAY` (a developer's Wayland-only shell, Windows, macOS) they return at once.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, WindowClass};

use super::{keymap, x11};
use crate::settings::Hotkey;
use crate::sys::{clip, hook, window};

fn display() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty())
}

fn wait_for(rx: &mpsc::Receiver<String>, want: &str) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        if let Ok(event) = rx.recv_timeout(Duration::from_millis(100)) {
            let done = event == want;
            seen.push(event);
            if done {
                return seen;
            }
        }
    }
    panic!("no {want:?}; saw {seen:?}");
}

#[test]
fn windows_and_clipboard_on_x11() {
    if !display() {
        return;
    }
    let x = x11::open().expect("X connection");
    let id = x.conn.generate_id().unwrap();
    x.conn
        .create_window(0, id, x.root, 10, 10, 200, 100, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new())
        .unwrap();
    x.conn.map_window(id).unwrap();
    x.conn.get_input_focus().unwrap().reply().unwrap();
    let handle = id as usize as window::HWND;

    window::set_bounds(handle, 50, 60, 300, 150);
    let rect = window::bounds(handle);
    assert_eq!((rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top), (50, 60, 300, 150));
    assert!(window::is_visible(handle));
    window::hide(handle);
    assert!(!window::is_visible(handle));
    window::show_quietly(handle);
    assert!(window::is_visible(handle));
    assert!(window::dpi(handle) >= 96);
    let area = window::work_area((5, 5));
    assert!(area.right > area.left && area.bottom > area.top, "{area:?}");

    // The change counter follows XFixes; a write is a change, and the text comes back.
    let before = clip::sequence();
    std::thread::sleep(Duration::from_millis(300));
    assert!(clip::write(std::ptr::null_mut(), "Привет, Linux\r\nline two"));
    let deadline = Instant::now() + Duration::from_secs(2);
    while clip::sequence() == before && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_ne!(clip::sequence(), before, "no XFixes change seen");
    match clip::read(std::ptr::null_mut()) {
        clip::Read::Text(text) => assert_eq!(text, "Привет, Linux\nline two"),
        _ => panic!("clipboard text not read back"),
    }
    assert!(!clip::is_private());
}

#[test]
fn gesture_and_shortcut_on_x11() {
    if !display() {
        return;
    }
    let (tx, rx) = mpsc::channel::<String>();
    hook::configure(hook::Config {
        inject_copy: false,
        write_hotkey: Some(Hotkey::new(keymap::MOD_CONTROL | keymap::MOD_ALT, 0x57)),
        ..hook::Config::default()
    });
    hook::start(false, move |event| {
        let text = match event {
            hook::SysEvent::FirstPress => "first".to_string(),
            hook::SysEvent::Gesture(g) => format!("gesture:{:?}", g.trigger),
            hook::SysEvent::HotkeyTaken(s) => format!("taken:{s}"),
            _ => "other".to_string(),
        };
        let _ = tx.send(text);
    })
    .expect("system thread");
    std::thread::sleep(Duration::from_millis(300));
    let x = x11::get().expect("shared X connection");
    let code = |vk: u32| keymap::keycode_of(vk).unwrap();
    let (ctrl, alt, c, w) = (code(0xA2), code(0xA4), code(0x43), code(0x57));

    // Ctrl+C+C, as XInput2 raw keys.
    x.fake_keys(&[(ctrl, true), (c, true), (c, false)]);
    std::thread::sleep(Duration::from_millis(60));
    x.fake_keys(&[(c, true), (c, false), (ctrl, false)]);
    let seen = wait_for(&rx, "gesture:Gesture");
    assert!(seen.contains(&"first".to_string()), "{seen:?}");

    // Ctrl+Alt+W, through the key grab on the root window.
    std::thread::sleep(Duration::from_millis(300));
    x.fake_keys(&[(ctrl, true), (alt, true), (w, true), (w, false), (alt, false), (ctrl, false)]);
    wait_for(&rx, "gesture:Write");
    hook::stop();
}
