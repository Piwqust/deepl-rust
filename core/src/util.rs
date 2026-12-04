//! Small helpers shared by every part of the program.

use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
#[cfg(windows)]
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
#[cfg(windows)]
use windows_sys::Win32::System::Threading::GetCurrentProcess;

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Copies text into a fixed UTF-16 buffer, cut to fit and always terminated.
pub fn copy_into(target: &mut [u16], text: &str) {
    let room = target.len().saturating_sub(1);
    let mut length = 0;
    for (slot, unit) in target.iter_mut().zip(text.encode_utf16().take(room)) {
        *slot = unit;
        length += 1;
    }
    if let Some(slot) = target.get_mut(length) {
        *slot = 0;
    }
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Milliseconds since Windows started; monotonic.
#[cfg(windows)]
pub fn tick() -> u64 {
    unsafe { GetTickCount64() }
}

/// Milliseconds on a monotonic clock. Only differences matter; the count starts high so that a
/// time noted as 0 ("never") is always long ago.
#[cfg(not(windows))]
pub fn tick() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1_000_000
}

pub fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    let _ = getrandom::fill(&mut buffer);
    buffer.iter().map(|b| format!("{b:02x}")).collect()
}

/// (working set, private bytes) of this process, in megabytes.
#[cfg(windows)]
pub fn memory_mb() -> (f64, f64) {
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size);
        let mb = |bytes: usize| (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0;
        (mb(counters.WorkingSetSize), mb(counters.PrivateUsage))
    }
}

/// (resident memory, physical footprint) of this process, in megabytes: what Activity Monitor
/// shows as "Real Memory" and "Memory".
#[cfg(target_os = "macos")]
pub fn memory_mb() -> (f64, f64) {
    crate::sys::mac::memory_mb()
}

/// Gives memory that the app is not using right now back to Windows: compacts the heap and empties
/// the working set. Pages come back from the standby list on demand, so nothing is lost; the app
/// calls it when it goes to the tray, not between Ctrl+C+C and the mini window.
#[cfg(windows)]
pub fn trim_memory() {
    unsafe {
        windows_sys::Win32::System::Memory::HeapCompact(windows_sys::Win32::System::Memory::GetProcessHeap(), 0);
        windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet(GetCurrentProcess());
    }
}

/// Hands free memory back to macOS (the malloc zones' pressure relief), when the app goes to the
/// menu bar.
#[cfg(target_os = "macos")]
pub fn trim_memory() {
    crate::sys::mac::trim_memory();
}

/// (resident memory, private memory) of this process, in megabytes, from /proc/self/statm.
#[cfg(target_os = "linux")]
pub fn memory_mb() -> (f64, f64) {
    let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let pages: Vec<f64> = statm.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as f64;
    let mb = |p: f64| (p * page / 1_048_576.0 * 10.0).round() / 10.0;
    // resident, and resident minus shared (the pages that are this process's own).
    let resident = pages.get(1).copied().unwrap_or(0.0);
    let shared = pages.get(2).copied().unwrap_or(0.0);
    (mb(resident), mb((resident - shared).max(0.0)))
}

/// Gives free heap memory back to Linux (glibc's malloc_trim), when the app goes to the tray.
#[cfg(target_os = "linux")]
pub fn trim_memory() {
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::malloc_trim(0);
    }
}

/// The first characters of a text on one line, for lists and tooltips.
pub fn snippet(text: &str, limit: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= limit {
        flat
    } else {
        let cut: String = flat.chars().take(limit.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

/// Localized relative timestamp ("just now", "5 min ago", "yesterday", etc.) for the history list.
pub fn ago(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then);
    match seconds {
        0..=59 => crate::i18n::tr("time.just_now"),
        60..=3599 => crate::i18n::fmt1("time.min_ago", &(seconds / 60).to_string()),
        3600..=86_399 => crate::i18n::fmt1("time.hr_ago", &(seconds / 3600).to_string()),
        86_400..=172_799 => crate::i18n::tr("time.yesterday"),
        _ => crate::i18n::fmt1("time.days_ago", &(seconds / 86_400).to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_and_relative_times() {
        assert_eq!(snippet("  a\n b   c ", 10), "a b c");
        assert_eq!(snippet("abcdefghijk", 5), "abcd…");
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(0, 7200), "2 hr ago");
    }

    #[test]
    fn copy_into_terminates() {
        let mut buffer = [1u16; 4];
        copy_into(&mut buffer, "abcdef");
        assert_eq!(buffer, [97, 98, 99, 0]);
    }
}
