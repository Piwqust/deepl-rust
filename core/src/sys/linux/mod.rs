//! What the Linux modules of `sys` share: which display session runs, one X11 connection, the key
//! tables between Windows virtual keys (the settings' format) and X keysyms, the desktop portals
//! and the single-instance socket. The public modules (`clip`, `hook`, `window`, ...) sit beside
//! this folder's files and keep the Windows modules' function names.

pub mod instance;
pub mod keymap;
pub mod portal;
pub mod session;
pub mod x11;
pub mod seal;
#[cfg(test)]
mod xvfb_test;
