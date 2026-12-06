// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(err) = clipnext_lib::run() {
        eprintln!("ClipNext fatal error: {err:#}");
        std::process::exit(1);
    }
}
