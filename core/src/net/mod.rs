// HTTP: WinHTTP on Windows, reqwest on macOS and Linux; both export the same `Http`, `Response`, `Body`.
#[cfg(windows)]
pub mod http;
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "http_reqwest.rs"]
pub mod http;
pub mod mcp;
pub mod oauth;
pub mod url;
