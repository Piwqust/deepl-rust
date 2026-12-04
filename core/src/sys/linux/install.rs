//! Installing on Linux belongs to the package: the `.deb` puts the program in `/usr/bin` with its
//! menu entry and icons, and the AppImage is one file the owner keeps where they like. So the app
//! never copies itself anywhere; these functions keep the Windows module's names and report that.

use std::path::{Path, PathBuf};

/// The window class the windows carry (GPUI's `app_id`), as on Windows.
pub const APP_ID: &str = "DeepLRust";

/// Where the `.deb` puts the program.
pub fn install_dir() -> PathBuf {
    PathBuf::from("/usr/bin")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("deepl-rust")
}

/// A copy the package manager installed (the `.deb`), not an AppImage or a build.
pub fn is_installed_copy(exe: &Path) -> bool {
    std::env::var_os("APPIMAGE").is_none() && exe.starts_with("/usr/")
}

/// Every copy stays where it is on Linux.
pub fn is_portable(_exe: &Path, _args: &[String]) -> bool {
    true
}

pub fn install_from(_exe: &Path) -> Result<PathBuf, String> {
    Err("Linux: install the .deb or keep the AppImage".into())
}

/// The package registered the menu entry and icons already.
pub fn register(_exe: &Path, _fresh: bool) -> Result<(), String> {
    Ok(())
}

pub fn unregister() {}

pub fn schedule_removal(_dir: &Path) {}

/// File Explorer's menu has no Linux counterpart here.
pub fn explorer_menu_enabled() -> bool {
    false
}

pub fn set_explorer_menu(_on: bool, _label: &str) {}

pub fn relabel_explorer_menu(_label: &str) {}

/// The Windows jump list and menu labels follow the interface language; nothing to relabel here.
pub fn relabel(_label: &str) {}
