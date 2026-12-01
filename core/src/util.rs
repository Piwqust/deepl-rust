//! Small helpers shared by every part of the program.

use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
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
pub fn tick() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    let _ = getrandom::fill(&mut buffer);
    buffer.iter().map(|b| format!("{b:02x}")).collect()
}

/// (working set, private bytes) of this process, in megabytes.
pub fn memory_mb() -> (f64, f64) {
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS, size);
        let mb = |bytes: usize| (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0;
        (mb(counters.WorkingSetSize), mb(counters.PrivateUsage))
    }
}

/// Gives memory that the app is not using right now back to Windows: compacts the heap and empties
/// the working set. Pages come back from the standby list on demand, so nothing is lost; the app
/// calls it when it goes to the tray, not between Ctrl+C+C and the mini window.
pub fn trim_memory() {
    unsafe {
        windows_sys::Win32::System::Memory::HeapCompact(windows_sys::Win32::System::Memory::GetProcessHeap(), 0);
        windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet(GetCurrentProcess());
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

/// "5 мин назад", "вчера 14:02" and so on, for the history list.
pub fn ago(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then);
    match seconds {
        0..=59 => "только что".into(),
        60..=3599 => format!("{} мин назад", seconds / 60),
        3600..=86_399 => format!("{} ч назад", seconds / 3600),
        86_400..=172_799 => "вчера".into(),
        _ => format!("{} дн назад", seconds / 86_400),
    }
}

/// Russian plural form: 1 символ, 2 символа, 5 символов.
pub fn plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    let (tens, units) = (n % 100, n % 10);
    if (11..=14).contains(&tens) {
        many
    } else if units == 1 {
        one
    } else if (2..=4).contains(&units) {
        few
    } else {
        many
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_and_plurals() {
        assert_eq!(snippet("  a\n b   c ", 10), "a b c");
        assert_eq!(snippet("abcdefghijk", 5), "abcd…");
        assert_eq!(plural(1, "символ", "символа", "символов"), "символ");
        assert_eq!(plural(3, "символ", "символа", "символов"), "символа");
        assert_eq!(plural(12, "символ", "символа", "символов"), "символов");
        assert_eq!(plural(21, "символ", "символа", "символов"), "символ");
        assert_eq!(ago(100, 100), "только что");
        assert_eq!(ago(0, 7200), "2 ч назад");
    }

    #[test]
    fn copy_into_terminates() {
        let mut buffer = [1u16; 4];
        copy_into(&mut buffer, "abcdef");
        assert_eq!(buffer, [97, 98, 99, 0]);
    }
}
