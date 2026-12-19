//! OmniCRT Native entry point.
//!
//! The interactive UI is a Win32 + GDI window and exists only on Windows.
//! Protocol, logging, and data tests run on every platform through the library.

#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    {
        win32::run();
    }
    #[cfg(not(windows))]
    {
        eprintln!(
            "OmniCRT Native · 极速原生终端 is a Windows desktop program (Win32 + GDI).\n\
             Core libraries are covered by `cargo test` on this platform."
        );
    }
}

#[cfg(windows)]
mod win32;
