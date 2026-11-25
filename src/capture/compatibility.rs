use crate::capture::minimized_capture::MinimizedProbeOutcome;
use crate::utils::{ActiveBackend, CaptureStatus, WindowCompatibility};

/// Full UI-facing descriptor for any of the 6 canonical `CaptureStatus` states (`CAP-04`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureStatusDescriptor {
    pub status: CaptureStatus,
    pub label: &'static str,
    pub guidance: &'static str,
    pub restore_suggested: bool,
    pub is_capturing: bool,
}

/// Maps static pre-capture window metadata and preview toggle state into an initial `CaptureStatus`.
pub fn classify_static_window_status(
    compatibility: WindowCompatibility,
    _preview_enabled: bool,
) -> CaptureStatus {
    match compatibility {
        WindowCompatibility::ElevatedUipi => CaptureStatus::Limited,
        WindowCompatibility::Ready | WindowCompatibility::MinimizedExperimental => {
            CaptureStatus::Available
        }
    }
}

/// Maps a minimized `PrintWindow` probe outcome + black/stale flag into a `CaptureStatus`.
pub fn classify_minimized_probe_status(
    outcome: &MinimizedProbeOutcome,
    is_black_or_stale: bool,
) -> CaptureStatus {
    match outcome {
        MinimizedProbeOutcome::Frame { .. } => {
            if is_black_or_stale {
                CaptureStatus::Frozen
            } else {
                CaptureStatus::Limited
            }
        }
        MinimizedProbeOutcome::TimedOut
        | MinimizedProbeOutcome::Hung
        | MinimizedProbeOutcome::Failed => CaptureStatus::Frozen,
        MinimizedProbeOutcome::InvalidWindow => CaptureStatus::Interrupted,
    }
}

/// Returns honest user-facing guidance for each of the 6 `CaptureStatus` states (`CAP-04`, `D-03`).
pub fn status_guidance(
    status: CaptureStatus,
    backend: ActiveBackend,
    restore_suggested: bool,
) -> &'static str {
    match status {
        CaptureStatus::Available => "Source ready. Enable preview or start recording.",
        CaptureStatus::Active => match backend {
            ActiveBackend::Dxgi => "Capturing display via DXGI Desktop Duplication.",
            ActiveBackend::Wgc => "Capturing live frames via Windows Graphics Capture.",
            ActiveBackend::PrintWindow => "Capturing via PrintWindow.",
            ActiveBackend::None => "Capture active.",
        },
        CaptureStatus::Limited => match backend {
            ActiveBackend::PrintWindow => {
                "Minimized window captured via PrintWindow fallback (reduced FPS)."
            }
            _ => "Capture running in limited compatibility mode (UIPI/minimized/recovery).",
        },
        CaptureStatus::Frozen => {
            if restore_suggested {
                "Window appears frozen or minimized without updates. Restore Window to resume live capture."
            } else {
                "No fresh frames received for 2.5s. Restore Window or verify source."
            }
        }
        CaptureStatus::Unsupported => {
            "Target is protected (DRM/UIPI) or unsupported by capture APIs."
        }
        CaptureStatus::Interrupted => {
            "Capture interrupted (window closed, display disconnected, or access lost)."
        }
    }
}

/// Builds a complete `CaptureStatusDescriptor` for any `CaptureStatus` state.
pub fn describe_status(
    status: CaptureStatus,
    backend: ActiveBackend,
    restore_suggested: bool,
) -> CaptureStatusDescriptor {
    let is_capturing = matches!(status, CaptureStatus::Active | CaptureStatus::Limited);
    CaptureStatusDescriptor {
        status,
        label: status.label(),
        guidance: status_guidance(status, backend, restore_suggested),
        restore_suggested: restore_suggested || matches!(status, CaptureStatus::Frozen),
        is_capturing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_six_capture_statuses_have_distinct_labels_and_guidance() {
        let all = [
            CaptureStatus::Available,
            CaptureStatus::Active,
            CaptureStatus::Limited,
            CaptureStatus::Frozen,
            CaptureStatus::Unsupported,
            CaptureStatus::Interrupted,
        ];

        for status in all {
            let desc = describe_status(status, ActiveBackend::Wgc, status == CaptureStatus::Frozen);
            assert_eq!(desc.status, status);
            assert!(!desc.label.is_empty());
            assert!(!desc.guidance.is_empty());
        }

        let frozen = describe_status(CaptureStatus::Frozen, ActiveBackend::PrintWindow, true);
        assert!(frozen.guidance.contains("Restore Window"));
        assert!(frozen.restore_suggested);
        assert!(!frozen.is_capturing);

        let limited = describe_status(CaptureStatus::Limited, ActiveBackend::PrintWindow, false);
        assert!(limited.is_capturing);
        assert!(!limited.restore_suggested);
    }

    #[test]
    fn static_and_probe_classifications_map_cleanly() {
        assert_eq!(
            classify_static_window_status(WindowCompatibility::ElevatedUipi, true),
            CaptureStatus::Limited
        );
        assert_eq!(
            classify_static_window_status(WindowCompatibility::Ready, false),
            CaptureStatus::Available
        );
        assert_eq!(
            classify_minimized_probe_status(&MinimizedProbeOutcome::InvalidWindow, false),
            CaptureStatus::Interrupted
        );
        assert_eq!(
            classify_minimized_probe_status(&MinimizedProbeOutcome::Hung, false),
            CaptureStatus::Frozen
        );
        assert_eq!(
            classify_minimized_probe_status(
                &MinimizedProbeOutcome::Frame {
                    width: 4,
                    height: 4,
                    bgra: vec![0; 64]
                },
                false
            ),
            CaptureStatus::Limited
        );
    }
}
