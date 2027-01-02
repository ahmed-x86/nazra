//! Facade that picks the right OS-specific desktop-integration module at
//! compile time. `desktop_linux.rs` covers Linux (`.desktop` files,
//! xdg-mime, xdg-user-dir, xdg-email, CUPS); `desktop_windows.rs` covers
//! Windows (the Registry's file associations, the native file dialog, the
//! shell's print/open verbs, the clipboard). Both export functions with
//! identical names and signatures, so every other file in the program
//! (`main.rs` in particular) calls `desktop::whatever(...)` without ever
//! needing a `#[cfg(...)]` of its own.

#[cfg(target_os = "windows")]
#[path = "desktop_windows.rs"]
mod desktop_windows;
#[cfg(target_os = "windows")]
pub use desktop_windows::*;

#[cfg(not(target_os = "windows"))]
#[path = "desktop_linux.rs"]
mod desktop_linux;
#[cfg(not(target_os = "windows"))]
pub use desktop_linux::*;
