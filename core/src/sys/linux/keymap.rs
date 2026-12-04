//! Keys between the settings' format (Windows virtual keys and MOD_* flags, shared by every
//! platform) and Linux: X11 keycodes, X modifier masks and the portal's shortcut strings.
//!
//! Keys are matched by their physical position (the evdev code, which X11 reports as code + 8),
//! as Windows does for Ctrl+C: the gesture then works in a Cyrillic or Greek layout too.

/// Windows MOD_* flags, as the settings store them.
pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

/// X11 modifier masks.
pub const X_SHIFT: u16 = 1;
pub const X_LOCK: u16 = 2;
pub const X_CONTROL: u16 = 4;
pub const X_MOD1: u16 = 8;
pub const X_MOD2: u16 = 16;
pub const X_MOD4: u16 = 64;

/// (Windows virtual key, evdev code, name in the XDG shortcut format).
const KEYS: &[(u16, u8, &str)] = &[
    (0x41, 30, "a"), (0x42, 48, "b"), (0x43, 46, "c"), (0x44, 32, "d"), (0x45, 18, "e"), (0x46, 33, "f"),
    (0x47, 34, "g"), (0x48, 35, "h"), (0x49, 23, "i"), (0x4A, 36, "j"), (0x4B, 37, "k"), (0x4C, 38, "l"),
    (0x4D, 50, "m"), (0x4E, 49, "n"), (0x4F, 24, "o"), (0x50, 25, "p"), (0x51, 16, "q"), (0x52, 19, "r"),
    (0x53, 31, "s"), (0x54, 20, "t"), (0x55, 22, "u"), (0x56, 47, "v"), (0x57, 17, "w"), (0x58, 45, "x"),
    (0x59, 21, "y"), (0x5A, 44, "z"),
    (0x30, 11, "0"), (0x31, 2, "1"), (0x32, 3, "2"), (0x33, 4, "3"), (0x34, 5, "4"), (0x35, 6, "5"),
    (0x36, 7, "6"), (0x37, 8, "7"), (0x38, 9, "8"), (0x39, 10, "9"),
    (0x70, 59, "F1"), (0x71, 60, "F2"), (0x72, 61, "F3"), (0x73, 62, "F4"), (0x74, 63, "F5"), (0x75, 64, "F6"),
    (0x76, 65, "F7"), (0x77, 66, "F8"), (0x78, 67, "F9"), (0x79, 68, "F10"), (0x7A, 87, "F11"), (0x7B, 88, "F12"),
    (0x7C, 183, "F13"), (0x7D, 184, "F14"), (0x7E, 185, "F15"), (0x7F, 186, "F16"), (0x80, 187, "F17"),
    (0x81, 188, "F18"), (0x82, 189, "F19"), (0x83, 190, "F20"), (0x84, 191, "F21"), (0x85, 192, "F22"),
    (0x86, 193, "F23"), (0x87, 194, "F24"),
    (0x20, 57, "space"), (0x0D, 28, "Return"), (0x09, 15, "Tab"), (0x1B, 1, "Escape"), (0x08, 14, "BackSpace"),
    (0x2D, 110, "Insert"), (0x2E, 111, "Delete"), (0x24, 102, "Home"), (0x23, 107, "End"),
    (0x21, 104, "Page_Up"), (0x22, 109, "Page_Down"), (0x25, 105, "Left"), (0x26, 103, "Up"),
    (0x27, 106, "Right"), (0x28, 108, "Down"), (0x2C, 99, "Print"), (0x13, 119, "Pause"),
    (0x60, 82, "KP_0"), (0x61, 79, "KP_1"), (0x62, 80, "KP_2"), (0x63, 81, "KP_3"), (0x64, 75, "KP_4"),
    (0x65, 76, "KP_5"), (0x66, 77, "KP_6"), (0x67, 71, "KP_7"), (0x68, 72, "KP_8"), (0x69, 73, "KP_9"),
    (0xBA, 39, "semicolon"), (0xBB, 13, "equal"), (0xBC, 51, "comma"), (0xBD, 12, "minus"), (0xBE, 52, "period"),
    (0xBF, 53, "slash"), (0xC0, 41, "grave"), (0xDB, 26, "bracketleft"), (0xDC, 43, "backslash"),
    (0xDD, 27, "bracketright"), (0xDE, 40, "apostrophe"),
    // Modifiers, left and right, as Raw Input reports them.
    (0xA2, 29, "Control_L"), (0xA3, 97, "Control_R"), (0xA0, 42, "Shift_L"), (0xA1, 54, "Shift_R"),
    (0xA4, 56, "Alt_L"), (0xA5, 100, "Alt_R"), (0x5B, 125, "Super_L"), (0x5C, 126, "Super_R"),
];

/// A key no table entry has: any other key, which still breaks the gesture as on Windows.
const VK_OTHER: u16 = 0xE8;

/// The X11 keycode of a Windows virtual key, by physical position.
pub fn keycode_of(vk: u32) -> Option<u8> {
    KEYS.iter().find(|(v, _, _)| *v as u32 == vk).map(|(_, code, _)| code + 8)
}

/// The Windows virtual key of an X11 keycode.
pub fn vk_of(keycode: u32) -> u16 {
    let evdev = keycode.saturating_sub(8);
    KEYS.iter().find(|(_, code, _)| *code as u32 == evdev).map(|(vk, _, _)| *vk).unwrap_or(VK_OTHER)
}

/// Which modifier a virtual key is, as a MOD_* flag.
pub fn modifier_flag(vk: u16) -> u32 {
    match vk {
        0xA2 | 0xA3 => MOD_CONTROL,
        0xA0 | 0xA1 => MOD_SHIFT,
        0xA4 | 0xA5 => MOD_ALT,
        0x5B | 0x5C => MOD_WIN,
        _ => 0,
    }
}

/// The X11 modifier mask of MOD_* flags.
pub fn x_mask(mods: u32) -> u16 {
    let mut mask = 0;
    if mods & MOD_CONTROL != 0 {
        mask |= X_CONTROL;
    }
    if mods & MOD_ALT != 0 {
        mask |= X_MOD1;
    }
    if mods & MOD_SHIFT != 0 {
        mask |= X_SHIFT;
    }
    if mods & MOD_WIN != 0 {
        mask |= X_MOD4;
    }
    mask
}

/// The same shortcut with Caps Lock and Num Lock on or off: X11 grabs match the mask exactly.
pub fn lock_variants(mask: u16) -> [u16; 4] {
    [mask, mask | X_LOCK, mask | X_MOD2, mask | X_LOCK | X_MOD2]
}

/// The shortcut in the XDG shortcut format the GlobalShortcuts portal takes: "CTRL+ALT+w".
pub fn portal_trigger(mods: u32, vk: u32) -> Option<String> {
    let name = KEYS.iter().find(|(v, _, _)| *v as u32 == vk).map(|(_, _, n)| *n)?;
    let mut parts = Vec::new();
    if mods & MOD_CONTROL != 0 {
        parts.push("CTRL");
    }
    if mods & MOD_ALT != 0 {
        parts.push("ALT");
    }
    if mods & MOD_SHIFT != 0 {
        parts.push("SHIFT");
    }
    if mods & MOD_WIN != 0 {
        parts.push("LOGO");
    }
    parts.push(name);
    Some(parts.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_keys_and_modifiers_round_trip() {
        // The physical C key and Insert, as X11 reports them with the evdev keycodes.
        assert_eq!(vk_of(54), 0x43);
        assert_eq!(vk_of(118), 0x2D);
        assert_eq!(keycode_of(0x43), Some(54));
        assert_eq!(modifier_flag(vk_of(37)), MOD_CONTROL);
        assert_eq!(modifier_flag(vk_of(105)), MOD_CONTROL);
        assert_eq!(vk_of(9999), VK_OTHER);
    }

    #[test]
    fn shortcut_formats() {
        assert_eq!(portal_trigger(MOD_CONTROL | MOD_ALT, 0x57).as_deref(), Some("CTRL+ALT+w"));
        assert_eq!(portal_trigger(MOD_WIN | MOD_SHIFT, 0x74).as_deref(), Some("SHIFT+LOGO+F5"));
        assert_eq!(x_mask(MOD_CONTROL | MOD_ALT), X_CONTROL | X_MOD1);
        assert_eq!(lock_variants(X_CONTROL)[3], X_CONTROL | X_LOCK | X_MOD2);
    }

    #[test]
    fn table_has_no_duplicates() {
        for (i, a) in KEYS.iter().enumerate() {
            for b in &KEYS[i + 1..] {
                assert!(a.0 != b.0 && a.1 != b.1, "{a:?} {b:?}");
            }
        }
    }
}
