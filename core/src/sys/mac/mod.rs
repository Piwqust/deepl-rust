//! Helpers shared by the macOS modules: the main thread, the privacy permissions, the Keychain,
//! process memory and language names. The modules that stand in for the Windows ones live next to
//! this file (`clip.rs`, `window.rs`, `hook.rs`, ...) and are mounted by `sys/mod.rs`.

pub mod keychain;
pub mod permissions;

use std::ffi::c_void;

/// Whether this is the main thread, the only one AppKit windows, menus and the status item accept.
pub fn is_main_thread() -> bool {
    unsafe { libc::pthread_main_np() == 1 }
}

#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}

extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

extern "C" fn run_boxed(context: *mut c_void) {
    let job = unsafe { Box::from_raw(context as *mut Box<dyn FnOnce() + Send>) };
    job();
}

/// Runs `job` on the main thread: now if this is the main thread, otherwise as soon as the main
/// run loop gets to it (GPUI's run loop serves the main dispatch queue).
pub fn on_main(job: impl FnOnce() + Send + 'static) {
    if is_main_thread() {
        job();
        return;
    }
    let boxed: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(job));
    unsafe { dispatch_async_f(&_dispatch_main_q, Box::into_raw(boxed) as *mut c_void, run_boxed) };
}

/// Like `on_main`, but always later, even on the main thread: for work that must not run inside
/// the caller (an AppKit callback, a GPUI update).
pub fn on_main_later(job: impl FnOnce() + Send + 'static) {
    let boxed: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(job));
    unsafe { dispatch_async_f(&_dispatch_main_q, Box::into_raw(boxed) as *mut c_void, run_boxed) };
}

/// A language's name in the system's language ("Hindi", "хинди"), for the languages DeepL offers
/// beyond the app's own table.
pub fn language_name(code: &str) -> Option<String> {
    use objc2_foundation::{NSLocale, NSString};
    let locale = NSLocale::currentLocale();
    let name = locale.localizedStringForLanguageCode(&NSString::from_str(&code.to_ascii_lowercase()))?.to_string();
    if name.is_empty() || name.eq_ignore_ascii_case(code) {
        return None;
    }
    let mut chars = name.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// (resident memory, physical footprint) in megabytes. The footprint is what Activity Monitor
/// shows in its Memory column.
pub fn memory_mb() -> (f64, f64) {
    let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, &mut info as *mut _ as *mut libc::rusage_info_t)
    } == 0;
    if !ok {
        return (0.0, 0.0);
    }
    let mb = |bytes: u64| (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0;
    (mb(info.ri_resident_size), mb(info.ri_phys_footprint))
}

extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
}

/// Returns the free pages of every malloc zone to the system.
pub fn trim_memory() {
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}
