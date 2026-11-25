use std::mem::size_of;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, MONITORINFOF_PRIMARY,
};
use windows::core::BOOL;

use crate::utils::{
    DisplaySourceInfo, DisplayTarget, SourceRect, WindowCompatibility, WindowId, WindowSourceInfo,
};

/// Combined result of a single off-UI window and display enumeration pass.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnumerationResult {
    pub windows: Vec<WindowSourceInfo>,
    pub displays: Vec<DisplaySourceInfo>,
}

/// Decode a Win32 UTF-16 buffer up to the first NUL terminator (`0`), replacing unpaired surrogates losslessly.
pub fn decode_utf16_null_trimmed(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Compute the bounding union rectangle of all enumerated monitors for the `Entire Desktop` target.
/// Returns `None` when no monitors are present.
pub fn compute_entire_desktop_bounds(monitors: &[DisplaySourceInfo]) -> Option<SourceRect> {
    let mut iter = monitors.iter();
    let first = iter.next()?;

    let mut min_left = first.bounds.left;
    let mut min_top = first.bounds.top;
    let mut max_right = first.bounds.left.saturating_add(first.bounds.width);
    let mut max_bottom = first.bounds.top.saturating_add(first.bounds.height);

    for monitor in iter {
        let right = monitor.bounds.left.saturating_add(monitor.bounds.width);
        let bottom = monitor.bounds.top.saturating_add(monitor.bounds.height);
        min_left = min_left.min(monitor.bounds.left);
        min_top = min_top.min(monitor.bounds.top);
        max_right = max_right.max(right);
        max_bottom = max_bottom.max(bottom);
    }

    Some(SourceRect {
        left: min_left,
        top: min_top,
        width: max_right.saturating_sub(min_left),
        height: max_bottom.saturating_sub(min_top),
    })
}

/// Enumerate connected physical monitors and prepend the combined `Entire Desktop` target when at least
/// one monitor is reported. Returns an empty `Vec` safely if zero monitors are reported.
pub fn enumerate_displays() -> Vec<DisplaySourceInfo> {
    let mut monitors: Vec<DisplaySourceInfo> = Vec::new();
    let ptr = &mut monitors as *mut Vec<DisplaySourceInfo> as isize;

    // SAFETY: `ptr` points to `monitors` on this stack frame for the synchronous duration of `EnumDisplayMonitors`.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor_enum_proc), LPARAM(ptr));
    }

    if monitors.is_empty() {
        return monitors;
    }

    let mut result = Vec::with_capacity(monitors.len() + 1);
    if let Some(union_bounds) = compute_entire_desktop_bounds(&monitors) {
        let primary_dpi = monitors
            .iter()
            .find(|m| m.is_primary)
            .map(|m| m.dpi)
            .unwrap_or(96);
        let primary_scale = monitors
            .iter()
            .find(|m| m.is_primary)
            .map(|m| m.scale_percent)
            .unwrap_or(100);

        result.push(DisplaySourceInfo {
            target: DisplayTarget::EntireDesktop,
            name: format!("Entire Desktop ({} monitors)", monitors.len()),
            device_name: "VIRTUAL_DESKTOP".to_string(),
            bounds: union_bounds,
            dpi: primary_dpi,
            scale_percent: primary_scale,
            is_primary: false,
        });
    }

    result.extend(monitors);
    result
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _lprc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(0);
    }

    // SAFETY: `lparam.0` is the live `&mut Vec<DisplaySourceInfo>` passed from `enumerate_displays`.
    let monitors = unsafe { &mut *(lparam.0 as *mut Vec<DisplaySourceInfo>) };

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;

    // SAFETY: `MONITORINFOEXW` has `MONITORINFO` as its first field with `cbSize` set to `size_of::<MONITORINFOEXW>()`.
    let ok = unsafe {
        GetMonitorInfoW(
            hmonitor,
            &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
        )
    };
    if !ok.as_bool() {
        return BOOL(1);
    }

    let rect = info.monitorInfo.rcMonitor;
    let width = rect.right.saturating_sub(rect.left);
    let height = rect.bottom.saturating_sub(rect.top);
    let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
    let device_name = decode_utf16_null_trimmed(&info.szDevice);

    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    // SAFETY: `hmonitor` is a valid monitor handle provided by `EnumDisplayMonitors`.
    let dpi_res = unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    let effective_dpi = if dpi_res.is_ok() && dpi_x > 0 {
        dpi_x
    } else {
        96
    };
    let scale_percent = (effective_dpi.saturating_mul(100)) / 96;

    let display_index = monitors.len() + 1;
    let name = if is_primary {
        format!("Display {display_index} (Primary)")
    } else {
        format!("Display {display_index}")
    };

    monitors.push(DisplaySourceInfo {
        target: DisplayTarget::Monitor(hmonitor.0 as isize),
        name,
        device_name,
        bounds: SourceRect {
            left: rect.left,
            top: rect.top,
            width,
            height,
        },
        dpi: effective_dpi,
        scale_percent,
        is_primary,
    });

    BOOL(1)
}

/// Enumerate top-level windows via `EnumWindows`, preserving deterministic Z-order indices.
pub fn enumerate_windows() -> Vec<WindowSourceInfo> {
    let mut windows: Vec<WindowSourceInfo> = Vec::new();
    let ptr = &mut windows as *mut Vec<WindowSourceInfo> as isize;

    // SAFETY: `ptr` points to `windows` on this stack frame for the synchronous duration of `EnumWindows`.
    unsafe {
        let _ = EnumWindows(Some(window_enum_proc), LPARAM(ptr));
    }

    windows
}

unsafe extern "system" fn window_enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(0);
    }

    // SAFETY: `lparam.0` is the live `&mut Vec<WindowSourceInfo>` passed from `enumerate_windows`.
    let windows = unsafe { &mut *(lparam.0 as *mut Vec<WindowSourceInfo>) };

    // SAFETY: `hwnd` is a valid top-level window handle provided by `EnumWindows`.
    let is_visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    if !is_visible {
        return BOOL(1);
    }

    // SAFETY: `GetWindowTextLengthW` queries the title length for `hwnd`.
    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    if title_len <= 0 {
        return BOOL(1);
    }

    let mut title_buf = vec![0u16; (title_len as usize).saturating_add(1)];
    // SAFETY: `title_buf` has capacity `title_len + 1`.
    let copied = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    if copied <= 0 {
        return BOOL(1);
    }
    let title = decode_utf16_null_trimmed(&title_buf[..copied as usize]);
    if title.trim().is_empty() {
        return BOOL(1);
    }

    let mut pid = 0u32;
    // SAFETY: `GetWindowThreadProcessId` writes the owning PID to `pid`.
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }

    let mut rect = RECT::default();
    // SAFETY: `GetWindowRect` writes the window bounding box to `rect`.
    let bounds = if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        SourceRect {
            left: rect.left,
            top: rect.top,
            width: rect.right.saturating_sub(rect.left),
            height: rect.bottom.saturating_sub(rect.top),
        }
    } else {
        SourceRect::default()
    };

    // SAFETY: `IsIconic` checks minimized state for `hwnd`.
    let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
    let compatibility = if is_minimized {
        WindowCompatibility::MinimizedExperimental
    } else {
        WindowCompatibility::Ready
    };

    let z_order = windows.len();
    windows.push(WindowSourceInfo {
        id: WindowId(hwnd.0 as isize),
        title,
        process_name: format!("pid:{pid}"),
        exe_path: None,
        pid,
        bounds,
        is_minimized,
        is_visible,
        is_tool_or_hidden: false,
        is_elevated: false,
        compatibility,
        icon: None,
        icon_key: pid as u64,
        z_order,
    });

    BOOL(1)
}

/// Enumerate both displays and running windows in one pass.
pub fn enumerate_all() -> EnumerationResult {
    EnumerationResult {
        displays: enumerate_displays(),
        windows: enumerate_windows(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_utf16_handles_nul_empty_and_unpaired_surrogates() {
        assert_eq!(decode_utf16_null_trimmed(&[]), "");
        assert_eq!(decode_utf16_null_trimmed(&[0, b'a' as u16]), "");

        let ascii_with_nul = [b'H' as u16, b'i' as u16, 0, b'X' as u16];
        assert_eq!(decode_utf16_null_trimmed(&ascii_with_nul), "Hi");

        // Unpaired high surrogate 0xD800 followed by 'A' and NUL
        let unpaired = [0xD800, b'A' as u16, 0];
        let decoded = decode_utf16_null_trimmed(&unpaired);
        assert_eq!(decoded, "\u{FFFD}A");
    }

    #[test]
    fn compute_entire_desktop_bounds_handles_empty_single_and_adjacent_monitors() {
        assert_eq!(compute_entire_desktop_bounds(&[]), None);

        let single = vec![DisplaySourceInfo {
            target: DisplayTarget::Monitor(1),
            name: "Display 1 (Primary)".to_string(),
            device_name: r"\\.\DISPLAY1".to_string(),
            bounds: SourceRect {
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
            },
            dpi: 96,
            scale_percent: 100,
            is_primary: true,
        }];
        assert_eq!(
            compute_entire_desktop_bounds(&single),
            Some(SourceRect {
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
            })
        );

        let dual = vec![
            DisplaySourceInfo {
                target: DisplayTarget::Monitor(1),
                name: "Display 1".to_string(),
                device_name: r"\\.\DISPLAY1".to_string(),
                bounds: SourceRect {
                    left: -1920,
                    top: 0,
                    width: 1920,
                    height: 1080,
                },
                dpi: 96,
                scale_percent: 100,
                is_primary: false,
            },
            DisplaySourceInfo {
                target: DisplayTarget::Monitor(2),
                name: "Display 2 (Primary)".to_string(),
                device_name: r"\\.\DISPLAY2".to_string(),
                bounds: SourceRect {
                    left: 0,
                    top: 0,
                    width: 2560,
                    height: 1440,
                },
                dpi: 120,
                scale_percent: 125,
                is_primary: true,
            },
        ];
        assert_eq!(
            compute_entire_desktop_bounds(&dual),
            Some(SourceRect {
                left: -1920,
                top: 0,
                width: 4480,
                height: 1440,
            })
        );
    }

    #[test]
    fn enumerate_all_smoke_preserves_z_order() {
        let result = enumerate_all();

        for (idx, win) in result.windows.iter().enumerate() {
            assert_eq!(win.z_order, idx);
            assert!(!win.title.trim().is_empty());
        }

        if let Some(first_display) = result.displays.first() {
            assert_eq!(first_display.target, DisplayTarget::EntireDesktop);
            assert!(result.displays.len() >= 2);
        }
    }
}
