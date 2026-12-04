//! One shared X11 connection for the calls that answer at once (window geometry, focus, the
//! pointer, fake keys). The system thread opens its own connection for events.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, Window};
use x11rb::rust_connection::RustConnection;

pub struct X {
    pub conn: RustConnection,
    pub root: Window,
    atoms: Mutex<HashMap<&'static str, u32>>,
}

static SHARED: OnceLock<Option<X>> = OnceLock::new();

/// The shared connection, or None without an X server (a Wayland-only session).
pub fn get() -> Option<&'static X> {
    SHARED.get_or_init(|| if super::session::has_x11() { open() } else { None }).as_ref()
}

/// A new connection of its own, for a thread that waits for events.
pub fn open() -> Option<X> {
    let (conn, screen) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    Some(X { conn, root, atoms: Mutex::new(HashMap::new()) })
}

impl X {
    pub fn atom(&self, name: &'static str) -> u32 {
        if let Some(atom) = self.atoms.lock().ok().and_then(|a| a.get(name).copied()) {
            return atom;
        }
        let atom = self
            .conn
            .intern_atom(false, name.as_bytes())
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(0);
        if atom != 0 {
            if let Ok(mut atoms) = self.atoms.lock() {
                atoms.insert(name, atom);
            }
        }
        atom
    }

    /// A property made of 32-bit values (CARDINAL, WINDOW, ATOM).
    pub fn u32s(&self, window: Window, property: &'static str) -> Vec<u32> {
        let atom = self.atom(property);
        self.conn
            .get_property(false, window, atom, AtomEnum::ANY, 0, 4096)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect()))
            .unwrap_or_default()
    }

    /// A message to the window manager about one of our windows (EWMH).
    pub fn tell_wm(&self, window: Window, message: &'static str, data: [u32; 5]) {
        let event = ClientMessageEvent::new(32, window, self.atom(message), data);
        let _ = self.conn.send_event(false, self.root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, event);
        let _ = self.conn.flush();
    }

    /// The window that has the focus, as the window manager reports it.
    pub fn active_window(&self) -> Window {
        self.u32s(self.root, "_NET_ACTIVE_WINDOW").first().copied().unwrap_or(0)
    }

    /// The process that owns a window, from `_NET_WM_PID`.
    pub fn window_pid(&self, window: Window) -> Option<u32> {
        self.u32s(window, "_NET_WM_PID").first().copied().filter(|p| *p != 0)
    }

    /// Presses and releases keys through XTest, as if typed (paste back and the injected copy).
    pub fn fake_keys(&self, keys: &[(u8, bool)]) {
        use x11rb::protocol::xtest::ConnectionExt as _;
        for (code, down) in keys {
            let kind = if *down { x11rb::protocol::xproto::KEY_PRESS_EVENT } else { x11rb::protocol::xproto::KEY_RELEASE_EVENT };
            let _ = self.conn.xtest_fake_input(kind, *code, x11rb::CURRENT_TIME, self.root, 0, 0, 0);
        }
        let _ = self.conn.flush();
    }

    /// The keys held down now, as X11 keycodes (to release them before faking a shortcut).
    pub fn keys_down(&self) -> Vec<u8> {
        let Some(map) = self.conn.query_keymap().ok().and_then(|c| c.reply().ok()) else { return Vec::new() };
        let mut down = Vec::new();
        for (byte, bits) in map.keys.iter().enumerate() {
            for bit in 0..8 {
                if bits & (1 << bit) != 0 {
                    down.push((byte * 8 + bit) as u8);
                }
            }
        }
        down
    }
}

/// The program file name of a process, lower case: "firefox".
pub fn program_of(pid: u32) -> String {
    std::fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
        .or_else(|| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok().map(|c| c.trim().to_ascii_lowercase()))
        .unwrap_or_default()
}
