//! The Windows look (accent colours, Mica, dark Win32 menus, efficiency mode) for the systems
//! that have none of it: the app asks the same questions and gets the plain answers. A system
//! with its own accent colour can give this module a file of its own.

/// No Windows build number.
pub fn windows_build() -> u32 {
    0
}

pub fn mica_supported() -> bool {
    false
}

/// The app's own red stays the accent.
pub fn accent_palette() -> Option<[u32; 7]> {
    None
}

pub fn set_menus_dark(_dark: bool) {}

pub fn apply_menu_theme() {}

pub fn set_efficiency(_on: bool) {}

pub fn efficiency_on() -> bool {
    false
}