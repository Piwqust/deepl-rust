//! The few places where the windows meet the operating system directly. Window handles travel
//! through the app as `isize` and become the system's handle type only at the `sys::window` calls;
//! these are the types those calls take on each system.

#[cfg(windows)]
pub use windows_sys::Win32::Foundation::{HWND, RECT};

#[cfg(not(windows))]
pub use deepl_rust_core::sys::neutral::{HWND, RECT};

/// A modal error box for a start that cannot go on.
#[cfg(windows)]
pub fn error_box(message: &str) {
    let text = deepl_rust_core::util::wide(message);
    let title = deepl_rust_core::util::wide("DeepL Rust");
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(),
            windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR);
    }
}

/// A modal error box for a start that cannot go on (an `NSAlert`).
#[cfg(target_os = "macos")]
pub fn error_box(message: &str) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSAlert, NSAlertStyle};
    use objc2_foundation::NSString;
    let Some(mtm) = MainThreadMarker::new() else { return };
    let alert = NSAlert::new(mtm);
    alert.setAlertStyle(NSAlertStyle::Critical);
    alert.setMessageText(&NSString::from_str("DeepL Rust"));
    alert.setInformativeText(&NSString::from_str(message));
    alert.runModal();
}
