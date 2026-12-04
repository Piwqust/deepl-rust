//! Plain stand-ins for the two Win32 types that appear in the public signatures of `sys`, so the
//! app's calls read the same on every system. A window handle is whatever the system's own
//! `window` module says it is (on macOS the `NSView` that GPUI reports); nothing outside that
//! module reads through it.

pub type HWND = *mut std::ffi::c_void;

/// A rectangle on the screen: left and top inclusive, right and bottom exclusive, y downwards.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
