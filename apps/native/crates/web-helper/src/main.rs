//! The helper as a program of its own, as Linux and macOS start it, and as cargo builds it on Windows, where the one that
//! ships is CEF's starter with this crate as its library (`althar_web_helper::run`).

// On Windows the helper has no console, nor have the subprocesses Chromium starts from it: started by a window, a
// console program would open one of its own. Its lines still go through the pipes it is started with.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    std::process::exit(althar_web_helper::run(std::ptr::null_mut()));
}
