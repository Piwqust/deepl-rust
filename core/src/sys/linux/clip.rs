//! The clipboard on Linux: reading the copied text, writing a translation, the PRIMARY selection
//! (the text selected anywhere, no copy needed), and a change counter that stands in for Windows'
//! clipboard sequence number.
//!
//! X11 has no sequence number, so a watcher thread counts XFixes ownership changes of CLIPBOARD
//! and asks each new owner for its formats: KeePassXC and other password managers mark their
//! copies with `x-kde-passwordManagerHint`, which counts as private. On a Wayland desktop without
//! X11 the counter is a hash of the current text, read when asked.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, Once};

use arboard::{Clipboard, GetExtLinux, LinuxClipboardKind, SetExtLinux};

use super::neutral::HWND;

const MAX_CHARS: usize = 2_000_000;

pub enum Read {
    Text(String),
    NoText,
    /// The copying program asked watchers to ignore this content.
    Private,
    /// The clipboard could not be reached right now; try again shortly.
    Busy,
}

/// One clipboard object for the life of the process: on X11 it owns what the app copies, and
/// dropping it would hand the text to a clipboard manager or lose it.
static CLIPBOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

fn with_clipboard<T>(f: impl FnOnce(&mut Clipboard) -> T) -> Option<T> {
    let mut slot = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
    if slot.is_none() {
        *slot = Clipboard::new().ok();
    }
    slot.as_mut().map(f)
}

static SEQUENCE: AtomicU32 = AtomicU32::new(1);
static PRIVATE: AtomicBool = AtomicBool::new(false);
static WATCH: Once = Once::new();

/// Starts the X11 watcher once. False without X11.
fn watching() -> bool {
    if !super::linux::session::has_x11() {
        return false;
    }
    WATCH.call_once(|| {
        let _ = std::thread::Builder::new().name("clipboard".into()).spawn(watch);
    });
    true
}

fn watch() {
    use x11rb::connection::Connection;
    use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
    use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, WindowClass};
    use x11rb::protocol::Event;

    let Some(x) = super::linux::x11::open() else { return };
    if x.conn.xfixes_query_version(5, 0).ok().and_then(|c| c.reply().ok()).is_none() {
        return;
    }
    let Ok(window) = x.conn.generate_id() else { return };
    let created = x.conn.create_window(0, window, x.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new());
    if created.is_err() {
        return;
    }
    let clipboard = x.atom("CLIPBOARD");
    let targets = x.atom("TARGETS");
    let property = x.atom("DEEPL_RUST_TARGETS");
    let hint = x.atom("x-kde-passwordManagerHint");
    let mask = SelectionEventMask::SET_SELECTION_OWNER | SelectionEventMask::SELECTION_WINDOW_DESTROY
        | SelectionEventMask::SELECTION_CLIENT_CLOSE;
    let _ = x.conn.xfixes_select_selection_input(window, clipboard, mask);
    let _ = x.conn.flush();
    while let Ok(event) = x.conn.wait_for_event() {
        match event {
            Event::XfixesSelectionNotify(e) if e.selection == clipboard => {
                PRIVATE.store(false, Ordering::SeqCst);
                SEQUENCE.fetch_add(1, Ordering::SeqCst);
                let _ = x.conn.convert_selection(window, clipboard, targets, property, e.selection_timestamp);
                let _ = x.conn.flush();
            }
            Event::SelectionNotify(e) if e.property == property => {
                let atoms = x.u32s(window, "DEEPL_RUST_TARGETS");
                PRIVATE.store(hint != 0 && atoms.contains(&hint), Ordering::SeqCst);
            }
            _ => {}
        }
    }
}

pub fn is_private() -> bool {
    watching() && PRIVATE.load(Ordering::SeqCst)
}

fn limit(text: String) -> String {
    if text.len() <= MAX_CHARS {
        return text;
    }
    text.chars().take(MAX_CHARS).collect()
}

pub fn read(_owner: HWND) -> Read {
    if is_private() {
        return Read::Private;
    }
    match with_clipboard(|c| c.get_text()) {
        Some(Ok(text)) => Read::Text(limit(text).replace("\r\n", "\n")),
        Some(Err(arboard::Error::ContentNotAvailable)) => Read::NoText,
        Some(Err(arboard::Error::ClipboardOccupied)) => Read::Busy,
        _ => Read::NoText,
    }
}

/// The text selected in any program (X11 PRIMARY, or the Wayland primary selection where the
/// desktop offers it): what the owner highlighted, without copying it.
pub fn read_primary() -> Option<String> {
    with_clipboard(|c| c.get().clipboard(LinuxClipboardKind::Primary).text())?
        .ok()
        .map(limit)
        .filter(|t| !t.trim().is_empty())
}

pub fn write(_owner: HWND, text: &str) -> bool {
    let text = text.replace("\r\n", "\n");
    for attempt in 0..4u64 {
        if let Some(Ok(())) = with_clipboard(|c| c.set().clipboard(LinuxClipboardKind::Clipboard).text(text.clone())) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10 + attempt * 10));
    }
    false
}

pub fn sequence() -> u32 {
    if watching() {
        return SEQUENCE.load(Ordering::SeqCst);
    }
    // No change notifications: the text itself tells whether it changed.
    let text = match with_clipboard(|c| c.get_text()) {
        Some(Ok(text)) => text,
        _ => String::new(),
    };
    text.bytes().fold(2_166_136_261u32, |hash, b| (hash ^ b as u32).wrapping_mul(16_777_619))
}

/// The current clipboard text, for "translate what is copied".
pub fn read_now() -> Option<String> {
    match read(std::ptr::null_mut()) {
        Read::Text(text) => Some(text),
        _ => None,
    }
}
