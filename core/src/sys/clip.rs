//! The clipboard: reading the copied text, writing a translation, and respecting programs that
//! ask clipboard watchers to look away (password managers mark their copies that way).

use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;

const CF_UNICODETEXT: u32 = 13;
const MAX_UNITS: usize = 2_000_000;

pub enum Read {
    Text(String),
    NoText,
    /// The copying program asked watchers to ignore this content.
    Private,
    /// Another program holds the clipboard right now; try again shortly.
    Busy,
}

fn register(name: &str) -> u32 {
    let wide = crate::util::wide(name);
    unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
}

pub fn is_private() -> bool {
    static EXCLUDE: OnceLock<u32> = OnceLock::new();
    static IGNORE: OnceLock<u32> = OnceLock::new();
    let exclude = *EXCLUDE.get_or_init(|| register("ExcludeClipboardContentFromMonitorProcessing"));
    let ignore = *IGNORE.get_or_init(|| register("Clipboard Viewer Ignore"));
    unsafe {
        (exclude != 0 && IsClipboardFormatAvailable(exclude) != 0)
            || (ignore != 0 && IsClipboardFormatAvailable(ignore) != 0)
    }
}

pub fn read(owner: HWND) -> Read {
    if is_private() {
        return Read::Private;
    }
    unsafe {
        if OpenClipboard(owner) == 0 {
            return Read::Busy;
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        let mut result = Read::NoText;
        if !handle.is_null() {
            let pointer = GlobalLock(handle) as *const u16;
            if !pointer.is_null() {
                let limit = (GlobalSize(handle) / 2).min(MAX_UNITS);
                let units = std::slice::from_raw_parts(pointer, limit);
                let end = units.iter().position(|u| *u == 0).unwrap_or(limit);
                result = Read::Text(String::from_utf16_lossy(&units[..end]).replace("\r\n", "\n"));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        result
    }
}

pub fn write(owner: HWND, text: &str) -> bool {
    let units = crate::util::wide(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
    // Another program may hold the clipboard for a moment.
    for attempt in 0..8 {
        unsafe {
            if OpenClipboard(owner) == 0 {
                std::thread::sleep(std::time::Duration::from_millis(10 + attempt * 10));
                continue;
            }
            EmptyClipboard();
            let memory = GlobalAlloc(GMEM_MOVEABLE, units.len() * 2);
            let mut done = false;
            if !memory.is_null() {
                let pointer = GlobalLock(memory) as *mut u16;
                if !pointer.is_null() {
                    std::ptr::copy_nonoverlapping(units.as_ptr(), pointer, units.len());
                    GlobalUnlock(memory);
                    done = !SetClipboardData(CF_UNICODETEXT, memory).is_null();
                }
                // On success the clipboard owns the memory.
                if !done {
                    GlobalFree(memory);
                }
            }
            CloseClipboard();
            return done;
        }
    }
    false
}

pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// The current clipboard text, for "translate what is copied".
pub fn read_now() -> Option<String> {
    match read(null_mut()) {
        Read::Text(text) => Some(text),
        _ => None,
    }
}
