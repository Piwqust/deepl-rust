//! Picking an area of the screen on macOS with the system's own tool: `screencapture -i` shows
//! the crosshair, the owner drags a rectangle (Space switches to a window, Esc cancels), and the
//! picture is written to a private temporary file. Needs the Screen Recording permission;
//! without it macOS captures only the desktop picture and the menu bar.

use std::process::Command;

use super::mac::permissions::Permission;
use super::neutral::RECT;

pub struct Shot {
    /// The PNG that `screencapture` wrote. `width` and `height` are 0 to say so; `ocr::recognize`
    /// reads it as an encoded picture (on Windows these are raw BGRA pixels).
    pub bgra: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Where the selection ended on the screen (the pointer), top-down points.
    pub rect: RECT,
}

/// Blocks until the owner has chosen or cancelled; run it off the UI thread.
pub fn pick_area() -> Option<Shot> {
    if !Permission::ScreenRecording.granted() {
        // The first time this shows the system prompt; the grant applies after a restart.
        Permission::ScreenRecording.request();
    }
    let file = std::env::temp_dir().join(format!("deepl-rust-capture-{}-{}.png", std::process::id(), crate::util::random_hex(6)));
    let status = Command::new("/usr/sbin/screencapture").arg("-i").arg("-x").arg("-r").arg(&file).status().ok()?;
    let data = std::fs::read(&file).ok();
    let _ = std::fs::remove_file(&file);
    if !status.success() {
        return None;
    }
    let data = data.filter(|d| !d.is_empty())?;
    let (x, y) = super::window::cursor();
    Some(Shot { bgra: data, width: 0, height: 0, rect: RECT { left: x, top: y, right: x, bottom: y } })
}
