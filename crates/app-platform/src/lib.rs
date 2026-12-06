pub mod clipboard;
pub mod paths;
pub mod traits;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "linux")]
pub use linux::NativePasteSimulator;
#[cfg(target_os = "macos")]
pub use macos::NativePasteSimulator;
#[cfg(target_os = "windows")]
pub use windows::NativePasteSimulator;

pub use clipboard::ArboardClipboardProvider;
pub use paths::AppPaths;
pub use traits::{
    ClipboardProvider, ClipboardSnapshot, PasteSimulationOutcome, PasteSimulator, PlatformError,
    PlatformResult,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_platform_paths_without_panicking() {
        let paths = AppPaths::resolve().expect("platform paths");
        assert!(paths.db_path.ends_with("clipnext.db"));
        assert!(paths.images_dir.ends_with("images"));
    }
}
