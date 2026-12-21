#![cfg_attr(windows, windows_subsystem = "windows")]

// Windows keeps its original Win32 implementation. Linux and macOS share the
// portable editor core, which is also compiled for tests on every platform.
mod storage;

#[cfg(windows)]
mod win;

#[cfg(any(not(windows), test))]
mod portable;

#[cfg(not(windows))]
mod unix;

fn main() {
    #[cfg(windows)]
    win::main();
    #[cfg(not(windows))]
    unix::main();
}
