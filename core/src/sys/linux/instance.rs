//! One running copy per user: a lock file held with `flock` for the life of the process, and a
//! Unix socket beside it through which a second start asks the first to show its window or quit.
//! Both live in `$XDG_RUNTIME_DIR`, which only this user can enter.

use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| std::env::temp_dir().join(format!("deepl-rust-{}", unsafe { libc::getuid() })))
}

fn lock_path() -> PathBuf {
    runtime_dir().join("deepl-rust.lock")
}

fn socket_path() -> PathBuf {
    runtime_dir().join("deepl-rust.sock")
}

static LOCK: OnceLock<std::fs::File> = OnceLock::new();

/// Takes the lock. False if another copy holds it.
pub fn acquire() -> bool {
    if LOCK.get().is_some() {
        return true;
    }
    let dir = runtime_dir();
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if dir.starts_with(std::env::temp_dir()) {
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    let Ok(file) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(lock_path()) else {
        // No place for a lock: better two copies than none.
        return true;
    };
    let taken = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    if taken {
        let _ = LOCK.set(file);
    }
    taken
}

/// Listens for requests from later starts on a thread of its own: a command on the first line
/// ("show", "quit", "files", ...), anything it carries on the lines after.
pub fn listen(on_request: impl Fn(&str) + Send + 'static) {
    let path = socket_path();
    // Holding the lock means any socket file left there is stale.
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return };
    let _ = std::thread::Builder::new().name("instance".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let mut text = String::new();
            if stream.take(1 << 20).read_to_string(&mut text).is_ok() {
                on_request(text.trim_end());
            }
        }
    });
}

/// Whether another copy listens.
pub fn running() -> bool {
    UnixStream::connect(socket_path()).is_ok()
}

/// Sends a request to the running copy. False if none listens.
pub fn send(request: &str) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket_path()) else { return false };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    stream.write_all(request.as_bytes()).is_ok()
}
