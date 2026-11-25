use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_CLOAKED_SHELL, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongPtrW,
    GetWindowPlacement, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, MONITORINFOF_PRIMARY, WINDOWPLACEMENT,
    WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

use crate::utils::{
    DisplaySourceInfo, DisplayTarget, SourceRect, WindowCompatibility, WindowId, WindowSourceInfo,
};

/// RAII guard for Win32 kernel `HANDLE`s (process, token) ensuring `CloseHandle` on drop.
struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is a valid owned Win32 kernel handle.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Classify whether a window's `DWMWA_CLOAKED` flags represent a hidden shell/virtual-desktop ghost.
/// Minimized UWP apps are cloaked with `DWM_CLOAKED_SHELL` and must be preserved by default (D-01).
pub fn classify_cloaked_window(cloaked: u32, is_minimized: bool) -> bool {
    cloaked != 0 && !(is_minimized && (cloaked & DWM_CLOAKED_SHELL) != 0)
}

/// Map process elevation and minimized state to an honest static `WindowCompatibility` badge (D-05).
pub fn classify_compatibility(is_elevated: bool, is_minimized: bool) -> WindowCompatibility {
    if is_elevated {
        WindowCompatibility::ElevatedUipi
    } else if is_minimized {
        WindowCompatibility::MinimizedExperimental
    } else {
        WindowCompatibility::Ready
    }
}

/// Determine whether a window should be unconditionally excluded (`None`) or kept with
/// `Some(is_tool_or_hidden)` for default vs. "Show tool/hidden windows" filtering (D-01).
pub fn should_exclude_by_default(
    self_pid: u32,
    pid: u32,
    rect: SourceRect,
    is_visible: bool,
    is_cloaked_ghost: bool,
    is_tool_window: bool,
    title: &str,
) -> Option<bool> {
    if pid == self_pid || rect.width <= 0 || rect.height <= 0 {
        return None;
    }

    let is_tool_or_hidden =
        !is_visible || is_cloaked_ghost || is_tool_window || title.trim().is_empty();
    Some(is_tool_or_hidden)
}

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

struct WindowEnumContext {
    self_pid: u32,
    windows: Vec<WindowSourceInfo>,
}

struct UwpChildSearch {
    parent_pid: u32,
    core_window_pid: Option<u32>,
    fallback_child_pid: Option<u32>,
}

fn rect_to_source_rect(rect: RECT) -> SourceRect {
    SourceRect {
        left: rect.left,
        top: rect.top,
        width: rect.right.saturating_sub(rect.left),
        height: rect.bottom.saturating_sub(rect.top),
    }
}

fn query_window_title(hwnd: HWND) -> String {
    // SAFETY: `GetWindowTextLengthW` queries the title length for `hwnd`.
    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    if title_len <= 0 {
        return String::new();
    }

    let mut title_buf = vec![0u16; (title_len as usize).saturating_add(1)];
    // SAFETY: `title_buf` has capacity `title_len + 1`.
    let copied = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    if copied <= 0 {
        return String::new();
    }
    decode_utf16_null_trimmed(&title_buf[..copied as usize])
}

fn query_window_class(hwnd: HWND) -> String {
    let mut class_buf = [0u16; 256];
    // SAFETY: `class_buf` is a stack buffer of 256 `u16` elements.
    let copied = unsafe { GetClassNameW(hwnd, &mut class_buf) };
    if copied <= 0 {
        return String::new();
    }
    decode_utf16_null_trimmed(&class_buf[..copied as usize])
}

fn query_window_cloaked(hwnd: HWND) -> u32 {
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` is a valid `u32` output buffer of size `size_of::<u32>()`.
    let res = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
    };
    if res.is_ok() { cloaked } else { 0 }
}

fn query_window_bounds(hwnd: HWND, is_minimized: bool) -> SourceRect {
    let mut ext_rect = RECT::default();
    // SAFETY: `ext_rect` is a valid `RECT` output buffer of size `size_of::<RECT>()`.
    let ext_ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext_rect as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
    }
    .is_ok();

    if ext_ok {
        let bounds = rect_to_source_rect(ext_rect);
        if bounds.width > 0 && bounds.height > 0 {
            return bounds;
        }
    }

    if is_minimized {
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        // SAFETY: `placement.length` is initialized to `size_of::<WINDOWPLACEMENT>()`.
        if unsafe { GetWindowPlacement(hwnd, &mut placement) }.is_ok() {
            let normal = rect_to_source_rect(placement.rcNormalPosition);
            if normal.width > 0 && normal.height > 0 {
                return normal;
            }
        }
    }

    let mut rect = RECT::default();
    // SAFETY: `GetWindowRect` writes the window bounding box to `rect`.
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        rect_to_source_rect(rect)
    } else {
        SourceRect::default()
    }
}

unsafe extern "system" fn uwp_child_enum_proc(child_hwnd: HWND, lparam: LPARAM) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(0);
    }
    // SAFETY: `lparam.0` is a live `&mut UwpChildSearch` on the caller's stack frame.
    let search = unsafe { &mut *(lparam.0 as *mut UwpChildSearch) };

    let mut child_pid = 0u32;
    // SAFETY: `GetWindowThreadProcessId` writes the child window's PID.
    unsafe {
        let _ = GetWindowThreadProcessId(child_hwnd, Some(&mut child_pid));
    }

    if child_pid != 0 && child_pid != search.parent_pid {
        let class_name = query_window_class(child_hwnd);
        if class_name == "Windows.UI.Core.CoreWindow" {
            search.core_window_pid = Some(child_pid);
            return BOOL(0);
        }
        if search.fallback_child_pid.is_none() {
            search.fallback_child_pid = Some(child_pid);
        }
    }

    BOOL(1)
}

fn resolve_uwp_child_pid(hwnd: HWND, parent_pid: u32) -> u32 {
    if query_window_class(hwnd) != "ApplicationFrameWindow" {
        return parent_pid;
    }

    let mut search = UwpChildSearch {
        parent_pid,
        core_window_pid: None,
        fallback_child_pid: None,
    };
    let ptr = &mut search as *mut UwpChildSearch as isize;

    // SAFETY: `ptr` points to `search` on this stack frame for the synchronous duration of `EnumChildWindows`.
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(uwp_child_enum_proc), LPARAM(ptr));
    }

    search
        .core_window_pid
        .or(search.fallback_child_pid)
        .unwrap_or(parent_pid)
}

fn query_process_info(pid: u32) -> (String, Option<String>, bool) {
    if pid == 0 {
        return ("unknown".to_string(), None, false);
    }

    // SAFETY: `OpenProcess` with `PROCESS_QUERY_LIMITED_INFORMATION` is read-only and requires no elevation.
    let proc_handle = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(h) => HandleGuard(h),
        Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            return (format!("pid:{pid} (protected)"), None, true);
        }
        Err(_) => {
            return (format!("pid:{pid}"), None, false);
        }
    };

    let mut path_buf = vec![0u16; 1024];
    let mut path_len = path_buf.len() as u32;
    // SAFETY: `path_buf` has capacity `path_len` `u16` elements.
    let exe_path = if unsafe {
        QueryFullProcessImageNameW(
            proc_handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(path_buf.as_mut_ptr()),
            &mut path_len,
        )
    }
    .is_ok()
    {
        let full = decode_utf16_null_trimmed(&path_buf[..path_len as usize]);
        if full.is_empty() { None } else { Some(full) }
    } else {
        None
    };

    let process_name = exe_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name())
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("pid:{pid}"));

    let mut token = HANDLE::default();
    // SAFETY: `proc_handle.0` is an open process handle; `token` receives the token handle.
    let is_elevated = match unsafe { OpenProcessToken(proc_handle.0, TOKEN_QUERY, &mut token) } {
        Ok(()) => {
            let _token_guard = HandleGuard(token);
            let mut elevation = TOKEN_ELEVATION::default();
            let mut ret_len = 0u32;
            // SAFETY: `elevation` is sized to `size_of::<TOKEN_ELEVATION>()`.
            let ok = unsafe {
                GetTokenInformation(
                    token,
                    TokenElevation,
                    Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
                    size_of::<TOKEN_ELEVATION>() as u32,
                    &mut ret_len,
                )
            };
            ok.is_ok() && elevation.TokenIsElevated != 0
        }
        Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
    };

    (process_name, exe_path, is_elevated)
}

/// Enumerate top-level windows via `EnumWindows`, preserving deterministic Z-order indices.
pub fn enumerate_windows() -> Vec<WindowSourceInfo> {
    // SAFETY: `GetCurrentProcessId` is always safe to call.
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut ctx = WindowEnumContext {
        self_pid,
        windows: Vec::new(),
    };
    let ptr = &mut ctx as *mut WindowEnumContext as isize;

    // SAFETY: `ptr` points to `ctx` on this stack frame for the synchronous duration of `EnumWindows`.
    unsafe {
        let _ = EnumWindows(Some(window_enum_proc), LPARAM(ptr));
    }

    ctx.windows
}

unsafe extern "system" fn window_enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(0);
    }

    // SAFETY: `lparam.0` is the live `&mut WindowEnumContext` passed from `enumerate_windows`.
    let ctx = unsafe { &mut *(lparam.0 as *mut WindowEnumContext) };

    let mut raw_pid = 0u32;
    // SAFETY: `GetWindowThreadProcessId` writes the owning PID to `raw_pid`.
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut raw_pid));
    }
    if raw_pid == ctx.self_pid {
        return BOOL(1);
    }

    // SAFETY: `hwnd` is a valid top-level window handle provided by `EnumWindows`.
    let is_visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    // SAFETY: `IsIconic` checks minimized state for `hwnd`.
    let is_minimized = unsafe { IsIconic(hwnd).as_bool() };
    // SAFETY: `GetWindowLongPtrW` reads extended window styles for `hwnd`.
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;

    let cloaked = query_window_cloaked(hwnd);
    let is_cloaked_ghost = classify_cloaked_window(cloaked, is_minimized);
    let bounds = query_window_bounds(hwnd, is_minimized);
    let title = query_window_title(hwnd);

    let Some(is_tool_or_hidden) = should_exclude_by_default(
        ctx.self_pid,
        raw_pid,
        bounds,
        is_visible,
        is_cloaked_ghost,
        is_tool_window,
        &title,
    ) else {
        return BOOL(1);
    };

    let effective_pid = resolve_uwp_child_pid(hwnd, raw_pid);
    if effective_pid == ctx.self_pid {
        return BOOL(1);
    }

    let (process_name, exe_path, is_elevated) = query_process_info(effective_pid);
    let compatibility = classify_compatibility(is_elevated, is_minimized);

    let z_order = ctx.windows.len();
    ctx.windows.push(WindowSourceInfo {
        id: WindowId(hwnd.0 as isize),
        title,
        process_name,
        exe_path,
        pid: effective_pid,
        bounds,
        is_minimized,
        is_visible,
        is_tool_or_hidden,
        is_elevated,
        compatibility,
        icon: None,
        icon_key: effective_pid as u64,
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
    use windows::Win32::Graphics::Dwm::{DWM_CLOAKED_APP, DWM_CLOAKED_INHERITED};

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
        let self_pid = std::process::id();

        for (idx, win) in result.windows.iter().enumerate() {
            assert_eq!(win.z_order, idx);
            assert_ne!(win.pid, self_pid);
            assert!(win.bounds.width > 0 && win.bounds.height > 0);
            if !win.is_tool_or_hidden {
                assert!(!win.title.trim().is_empty());
            }
        }

        if let Some(first_display) = result.displays.first() {
            assert_eq!(first_display.target, DisplayTarget::EntireDesktop);
            assert!(result.displays.len() >= 2);
        }
    }

    #[test]
    fn classify_cloaked_window_preserves_minimized_uwp_shell_cloak() {
        // Not cloaked -> not a ghost
        assert!(!classify_cloaked_window(0, false));
        assert!(!classify_cloaked_window(0, true));

        // DWM_CLOAKED_SHELL (0x2) when minimized -> preserved (not a ghost)
        assert!(!classify_cloaked_window(DWM_CLOAKED_SHELL, true));
        // DWM_CLOAKED_SHELL (0x2) when NOT minimized -> cloaked ghost
        assert!(classify_cloaked_window(DWM_CLOAKED_SHELL, false));

        // DWM_CLOAKED_APP (0x1) & DWM_CLOAKED_INHERITED (0x4) -> always cloaked ghost
        assert!(classify_cloaked_window(DWM_CLOAKED_APP, false));
        assert!(classify_cloaked_window(DWM_CLOAKED_APP, true));
        assert!(classify_cloaked_window(DWM_CLOAKED_INHERITED, false));
        assert!(classify_cloaked_window(DWM_CLOAKED_INHERITED, true));
    }

    #[test]
    fn classify_compatibility_maps_elevated_minimized_and_ready() {
        assert_eq!(
            classify_compatibility(true, false),
            WindowCompatibility::ElevatedUipi
        );
        assert_eq!(
            classify_compatibility(true, true),
            WindowCompatibility::ElevatedUipi
        );
        assert_eq!(
            classify_compatibility(false, true),
            WindowCompatibility::MinimizedExperimental
        );
        assert_eq!(
            classify_compatibility(false, false),
            WindowCompatibility::Ready
        );
    }

    #[test]
    fn should_exclude_by_default_filters_self_zero_area_and_marks_hidden() {
        let valid_rect = SourceRect {
            left: 0,
            top: 0,
            width: 800,
            height: 600,
        };
        let zero_rect = SourceRect {
            left: 0,
            top: 0,
            width: 0,
            height: 600,
        };

        // Self PID -> always exclude (None)
        assert_eq!(
            should_exclude_by_default(100, 100, valid_rect, true, false, false, "Self"),
            None
        );

        // Zero-area rect -> always exclude (None)
        assert_eq!(
            should_exclude_by_default(100, 200, zero_rect, true, false, false, "Zero"),
            None
        );

        // Normal visible window -> Some(false) (not tool/hidden)
        assert_eq!(
            should_exclude_by_default(100, 200, valid_rect, true, false, false, "Notepad"),
            Some(false)
        );

        // Tool window, invisible, cloaked ghost, or empty title -> Some(true) (is_tool_or_hidden)
        assert_eq!(
            should_exclude_by_default(100, 200, valid_rect, true, false, true, "Tool"),
            Some(true)
        );
        assert_eq!(
            should_exclude_by_default(100, 200, valid_rect, false, false, false, "Hidden"),
            Some(true)
        );
        assert_eq!(
            should_exclude_by_default(100, 200, valid_rect, true, true, false, "Cloaked"),
            Some(true)
        );
        assert_eq!(
            should_exclude_by_default(100, 200, valid_rect, true, false, false, "   "),
            Some(true)
        );
    }
}
