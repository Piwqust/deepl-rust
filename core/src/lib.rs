//! DeepL Rust without a user interface: the DeepL account and its operations over MCP, the Ctrl+C+C
//! gesture and global shortcuts, the clipboard, the tray, screen text recognition, settings and
//! history. The windows live in the application crates on top of it.

// The public functions take window handles (HWND), which are raw pointers only by type: Windows
// checks every handle it is given, and nothing here reads through them.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

pub mod account;
pub mod deepl;
pub mod diff;
#[cfg(test)]
mod flow_test;
pub mod history;
pub mod i18n;
pub mod lang;
pub mod net;
pub mod settings;
pub mod store;
pub mod sys;
pub mod update;
pub mod util;
pub mod worker;
