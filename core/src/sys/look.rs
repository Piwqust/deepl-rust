//! How Windows looks and runs around DeepL Rust: the build (Mica needs Windows 11 22H2), the
//! accent colour the owner picked in Settings → Personalisation, dark Win32 menus for the tray,
//! and EcoQoS ("efficiency mode") while DeepL Rust only waits in the tray.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RRF_RT_REG_SZ};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
};

use crate::util::wide;

/// The Windows build number, 0 if it cannot be read.
pub fn windows_build() -> u32 {
    let key = wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let name = wide("CurrentBuildNumber");
    let mut buffer = [0u16; 32];
    let mut size = (buffer.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), buffer.as_mut_ptr() as *mut _, &mut size)
    };
    if status != 0 {
        return 0;
    }
    let len = (size as usize / 2).saturating_sub(1).min(buffer.len());
    String::from_utf16_lossy(&buffer[..len]).trim().parse().unwrap_or(0)
}

/// Mica as a window backdrop (`DWMWA_SYSTEMBACKDROP_TYPE`) exists from Windows 11 22H2.
pub fn mica_supported() -> bool {
    windows_build() >= 22621
}

/// The accent shades Windows derives from the owner's accent colour, as `0xRRGGBB`:
/// `[light3, light2, light1, accent, dark1, dark2, dark3]`. None before Windows 10 or if unset.
pub fn accent_palette() -> Option<[u32; 7]> {
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent");
    let name = wide("AccentPalette");
    let mut bytes = [0u8; 32];
    let mut size = bytes.len() as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_BINARY, null_mut(), bytes.as_mut_ptr() as *mut _, &mut size)
    };
    if status != 0 || size < 28 {
        return None;
    }
    Some(palette_from_bytes(&bytes))
}

/// The registry keeps eight RGBA entries; the eighth is unused.
fn palette_from_bytes(bytes: &[u8]) -> [u32; 7] {
    let mut out = [0u32; 7];
    for (i, slot) in out.iter_mut().enumerate() {
        let c = &bytes[i * 4..i * 4 + 4];
        *slot = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
    }
    out
}

static MENUS_DARK: AtomicBool = AtomicBool::new(false);

/// Whether Win32 popup menus (the tray menu) should be dark. Applied the next time a menu opens.
pub fn set_menus_dark(dark: bool) {
    MENUS_DARK.store(dark, Ordering::SeqCst);
}

/// Puts the process's Win32 menus into the remembered theme. Windows has no public switch for
/// this; Explorer, Notepad and Terminal use the same two uxtheme exports (ordinals 135 and 136,
/// present since Windows 10 1903). Without them nothing changes.
pub fn apply_menu_theme() {
    type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemes = unsafe extern "system" fn();
    const FORCE_DARK: i32 = 2;
    const FORCE_LIGHT: i32 = 3;
    unsafe {
        let module = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if module.is_null() {
            return;
        }
        let (Some(set_mode), Some(flush)) = (GetProcAddress(module, 135 as _), GetProcAddress(module, 136 as _)) else {
            return;
        };
        let set_mode: SetPreferredAppMode = std::mem::transmute(set_mode);
        let flush: FlushMenuThemes = std::mem::transmute(flush);
        set_mode(if MENUS_DARK.load(Ordering::SeqCst) { FORCE_DARK } else { FORCE_LIGHT });
        flush();
    }
}

static EFFICIENT: AtomicBool = AtomicBool::new(false);

/// EcoQoS on or off. On while DeepL Rust only waits in the tray: Windows then runs it on the
/// efficient cores at low clocks. Off as soon as a window is wanted, so nothing feels slower.
pub fn set_efficiency(on: bool) {
    if EFFICIENT.swap(on, Ordering::SeqCst) == on {
        return;
    }
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
    };
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const _,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

pub fn efficiency_on() -> bool {
    EFFICIENT.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_palette_reads_rgb_and_skips_alpha() {
        let mut bytes = [0u8; 32];
        bytes[12..16].copy_from_slice(&[0x00, 0x78, 0xd4, 0xff]);
        let palette = palette_from_bytes(&bytes);
        assert_eq!(palette[3], 0x0078d4);
    }

    #[test]
    fn this_windows_has_a_build_number() {
        assert!(windows_build() > 10000);
    }
}
