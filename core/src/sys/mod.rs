//! Everything that talks to the operating system. One implementation per system, chosen when the
//! crate is compiled: the Windows files stay where they always were, and every other system has a
//! folder of its own whose files export the same public names (docs/MACOS_PORT.md, section 4).
//! The app calls free functions (`clip::read`, `window::show_focused`, `shell::open_url`) and never
//! learns which system it runs on.

// Shared by every system: the Ctrl+C+C detector is pure logic.
pub mod keys;

// Windows: the original files, untouched.
#[cfg(windows)]
pub mod capture;
#[cfg(windows)]
pub mod clip;
#[cfg(windows)]
pub mod hook;
#[cfg(windows)]
pub mod install;
#[cfg(windows)]
pub mod look;
#[cfg(windows)]
pub mod ocr;
#[cfg(windows)]
pub mod shell;
#[cfg(windows)]
pub mod window;

// The look and power helpers (accent, Mica, dark menus, EcoQoS) are Windows features; other
// systems get neutral answers.
#[cfg(not(windows))]
#[path = "look_stub.rs"]
pub mod look;

// Shared by the systems other than Windows: stand-ins for the Win32 types that appear in the
// public signatures, the types of the system thread's events, and the selected-text fetch.
#[cfg(not(windows))]
pub mod neutral;
#[cfg(not(windows))]
pub mod events;

// macOS: AppKit, Quartz events, Vision and the Keychain.
#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(target_os = "macos")]
#[path = "mac/capture.rs"]
pub mod capture;
#[cfg(target_os = "macos")]
#[path = "mac/clip.rs"]
pub mod clip;
#[cfg(target_os = "macos")]
#[path = "mac/hook.rs"]
pub mod hook;
#[cfg(target_os = "macos")]
#[path = "mac/install.rs"]
pub mod install;
#[cfg(target_os = "macos")]
#[path = "mac/ocr.rs"]
pub mod ocr;
#[cfg(target_os = "macos")]
#[path = "mac/shell.rs"]
pub mod shell;
#[cfg(target_os = "macos")]
#[path = "mac/window.rs"]
pub mod window;

// Linux: X11 (or XWayland) and the XDG desktop portals, StatusNotifierItem, Tesseract, the
// Secret Service (docs/LINUX_PORT.md).
#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
pub mod linux;
#[cfg(target_os = "linux")]
#[path = "linux/capture.rs"]
pub mod capture;
#[cfg(target_os = "linux")]
#[path = "linux/clip.rs"]
pub mod clip;
#[cfg(target_os = "linux")]
#[path = "linux/hook.rs"]
pub mod hook;
#[cfg(target_os = "linux")]
#[path = "linux/install.rs"]
pub mod install;
#[cfg(target_os = "linux")]
#[path = "linux/ocr.rs"]
pub mod ocr;
#[cfg(target_os = "linux")]
#[path = "linux/shell.rs"]
pub mod shell;
#[cfg(target_os = "linux")]
#[path = "linux/window.rs"]
pub mod window;
