#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(err) = universal_recorder::run_app() {
        eprintln!("Universal Recorder failed to start: {err:?}");
        std::process::exit(1);
    }
}
