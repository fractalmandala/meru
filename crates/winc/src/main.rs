//! `winc` is the entry point for the executable file; the program implementation is in `winc-app`.

// Without this, Windows will open a new console window every time winc starts.

#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
winc_app::run();

}