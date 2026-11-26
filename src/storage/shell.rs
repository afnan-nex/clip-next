use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

/// Safe container/media file extensions allowed for history rename, relink, and `ShellExecuteW` open (`WR-02`).
pub const ALLOWED_MEDIA_EXTENSIONS: &[&str] = &["mp4", "mkv", "webm", "mov", "avi", "ts", "m4v"];

const WINDOWS_RESERVED_DEVICES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validate a user-supplied filename for safe same-directory renaming (`T-07-02`).
///
/// Rejects path traversal tokens (`..`, `/`, `\`, `:`), illegal Windows filename characters,
/// trailing dots/spaces, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`,
/// `COM1..9`, `LPT1..9`). Appends `.{expected_ext}` when the input has no extension.
pub fn validate_safe_filename(input: &str, expected_ext: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Filename cannot be empty.".to_owned());
    }

    if trimmed.contains("..") {
        return Err("Filename cannot contain '..'.".to_owned());
    }

    for ch in trimmed.chars() {
        if matches!(ch, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*') || ch < ' ' {
            return Err(format!(
                "Filename contains an illegal Windows character: '{}'.",
                ch.escape_default()
            ));
        }
    }

    if trimmed.ends_with('.') || trimmed.ends_with(' ') {
        return Err("Filename cannot end with a dot or space.".to_owned());
    }

    let normalized_expected_ext = expected_ext.trim().trim_start_matches('.').to_ascii_lowercase();

    let final_name = if let Some((stem, ext)) = trimmed.rsplit_once('.') {
        if stem.is_empty() {
            return Err("Filename stem cannot be empty.".to_owned());
        }
        if ext.is_empty() || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("File extension must be alphanumeric.".to_owned());
        }
        trimmed.to_owned()
    } else if normalized_expected_ext.is_empty() {
        trimmed.to_owned()
    } else {
        format!("{trimmed}.{normalized_expected_ext}")
    };

    let device_stem = final_name
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if WINDOWS_RESERVED_DEVICES.contains(&device_stem.as_str()) {
        return Err(format!(
            "'{device_stem}' is a reserved Windows device name."
        ));
    }

    Ok(final_name)
}

/// Validate that `path` has an allowed media extension (`WR-02`).
pub fn validate_media_extension(path: &Path) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    if let Some(ext) = ext
        && ALLOWED_MEDIA_EXTENSIONS.contains(&ext.as_str())
    {
        return Ok(());
    }
    Err(format!(
        "Unsupported media file extension for '{}'. Allowed: {}.",
        path.display(),
        ALLOWED_MEDIA_EXTENSIONS.join(", ")
    ))
}

struct ComApartmentGuard(bool);

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Open a media file or directory using Win32 `ShellExecuteW` (`"open"`) without shell interpolation (`T-07-01`).
///
/// Initializes COM (`COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE`) on the calling thread
/// and restricts non-directory targets to [`ALLOWED_MEDIA_EXTENSIONS`] (`WR-02`).
pub fn shell_open_path(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("Path does not exist: {}", path.display()));
    }
    if !path.is_dir() {
        validate_media_extension(path)?;
    }

    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let _com_guard = ComApartmentGuard(com_hr.is_ok());

    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let hinst = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    if (hinst.0 as isize) > 32 {
        Ok(())
    } else {
        Err(format!(
            "ShellExecuteW failed for '{}' with code {}.",
            path.display(),
            hinst.0 as isize
        ))
    }
}

fn resolve_explorer_exe() -> PathBuf {
    if let Some(root) = std::env::var_os("SystemRoot")
        && !root.is_empty()
    {
        let candidate = PathBuf::from(root).join("explorer.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(r"C:\Windows\explorer.exe")
}

fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    const VERBATIM_PREFIX: [u16; 4] = [92, 92, 63, 92]; // `\\?\`
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.starts_with(&VERBATIM_PREFIX) {
        PathBuf::from(OsString::from_wide(&wide[4..]))
    } else {
        path.to_path_buf()
    }
}

/// Reveal and select an existing file in Windows Explorer via discrete arguments (`T-07-01`).
pub fn shell_reveal_in_explorer(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("File does not exist: {}", path.display()));
    }

    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let clean_path = strip_windows_verbatim_prefix(&canonical);

    let mut select_arg = OsString::from("/select,");
    select_arg.push(clean_path.as_os_str());

    let explorer = resolve_explorer_exe();
    Command::new(&explorer)
        .arg(&select_arg)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to launch '{}': {e}", explorer.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn validate_safe_filename_accepts_valid_stems_and_extensions() {
        assert_eq!(
            validate_safe_filename("my_recording", "mp4").unwrap(),
            "my_recording.mp4"
        );
        assert_eq!(
            validate_safe_filename("  clip-01.MP4  ", ".mp4").unwrap(),
            "clip-01.MP4"
        );
        assert_eq!(
            validate_safe_filename("demo.clip.mkv", "mkv").unwrap(),
            "demo.clip.mkv"
        );
        assert_eq!(
            validate_safe_filename("plain_name", "").unwrap(),
            "plain_name"
        );
    }

    #[test]
    fn validate_safe_filename_rejects_traversal_and_illegal_chars() {
        assert!(validate_safe_filename("", "mp4").is_err());
        assert!(validate_safe_filename("   ", "mp4").is_err());
        assert!(validate_safe_filename("..//evil", "mp4").is_err());
        assert!(validate_safe_filename("foo..bar", "mp4").is_err());
        assert!(validate_safe_filename("dir/file", "mp4").is_err());
        assert!(validate_safe_filename(r"dir\file", "mp4").is_err());
        assert!(validate_safe_filename("C:file", "mp4").is_err());
        assert!(validate_safe_filename("bad<name>", "mp4").is_err());
        assert!(validate_safe_filename("bad|name?", "mp4").is_err());
        assert!(validate_safe_filename("bad*name\"", "mp4").is_err());
        assert!(validate_safe_filename("bad\x07name", "mp4").is_err());
    }

    #[test]
    fn validate_safe_filename_rejects_trailing_dot_or_space_and_empty_stem() {
        assert!(validate_safe_filename("clip.", "mp4").is_err());
        assert!(validate_safe_filename(".mp4", "mp4").is_err());
        assert!(validate_safe_filename("clip.mp4.", "mp4").is_err());
    }

    #[test]
    fn validate_safe_filename_rejects_reserved_windows_device_names() {
        assert!(validate_safe_filename("CON", "mp4").is_err());
        assert!(validate_safe_filename("nul.mp4", "mp4").is_err());
        assert!(validate_safe_filename("Prn.txt", "mp4").is_err());
        assert!(validate_safe_filename("aux", "mp4").is_err());
        assert!(validate_safe_filename("COM1", "mp4").is_err());
        assert!(validate_safe_filename("lpt9.mkv", "mkv").is_err());
    }

    #[test]
    fn shell_actions_reject_missing_paths_before_spawning() {
        let missing = PathBuf::from(r"C:\definitely_missing_universal_recorder_file_12345.mp4");
        assert!(shell_open_path(&missing).is_err());
        assert!(shell_reveal_in_explorer(&missing).is_err());
    }
}
