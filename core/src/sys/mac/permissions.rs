//! The three privacy permissions the Mac app asks for. Windows asks for none of them, so the
//! Settings page shows each with its state and a button that opens its pane in System Settings.
//!
//! * Input Monitoring: watching the keyboard for Cmd+C+C (a listen-only event tap).
//! * Accessibility: pressing Cmd+C and Cmd+V on the owner's behalf (posted key events).
//! * Screen Recording: the screen-capture translation.
//!
//! macOS applies Input Monitoring and Screen Recording only after the app is started again.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    InputMonitoring,
    Accessibility,
    ScreenRecording,
}

pub const ALL: [Permission; 3] = [Permission::InputMonitoring, Permission::Accessibility, Permission::ScreenRecording];

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
    fn CGRequestPostEventAccess() -> bool;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

impl Permission {
    /// Whether macOS currently allows it. Never shows a prompt.
    pub fn granted(self) -> bool {
        unsafe {
            match self {
                Permission::InputMonitoring => CGPreflightListenEventAccess(),
                Permission::Accessibility => CGPreflightPostEventAccess() || AXIsProcessTrusted(),
                Permission::ScreenRecording => CGPreflightScreenCaptureAccess(),
            }
        }
    }

    /// Asks macOS for it: the first time a system prompt appears and the app is added to the list
    /// in System Settings; after that the call only reports the state.
    pub fn request(self) -> bool {
        unsafe {
            match self {
                Permission::InputMonitoring => CGRequestListenEventAccess(),
                Permission::Accessibility => CGRequestPostEventAccess(),
                Permission::ScreenRecording => CGRequestScreenCaptureAccess(),
            }
        }
    }

    /// The System Settings pane where the owner turns it on.
    pub fn settings_url(self) -> &'static str {
        match self {
            Permission::InputMonitoring => "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent",
            Permission::Accessibility => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
            Permission::ScreenRecording => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
        }
    }

    /// Whether macOS applies a new grant only after the app starts again.
    pub fn needs_restart(self) -> bool {
        matches!(self, Permission::InputMonitoring | Permission::ScreenRecording)
    }

    /// The key of its name and its explanation in the locales.
    pub fn key(self) -> &'static str {
        match self {
            Permission::InputMonitoring => "input",
            Permission::Accessibility => "accessibility",
            Permission::ScreenRecording => "screen",
        }
    }

    /// Asks for it and opens its System Settings pane, as the Settings page's button does.
    pub fn open_settings(self) {
        self.request();
        crate::sys::shell::open_system_url(self.settings_url());
    }
}
