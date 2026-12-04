//! `sys::look` on systems other than Windows: no Windows accent palette, no Mica, no Win32 menus,
//! no EcoQoS. The same names as `look.rs`, so the app calls them without asking which system runs.

pub fn windows_build() -> u32 {
    0
}

pub fn mica_supported() -> bool {
    false
}

pub fn accent_palette() -> Option<[u32; 7]> {
    None
}

pub fn set_menus_dark(_dark: bool) {}

pub fn apply_menu_theme() {}

pub fn set_efficiency(_on: bool) {}

pub fn efficiency_on() -> bool {
    false
}
