pub mod backend;
pub mod compatibility;
pub mod display_capture;
pub mod enumeration;
pub mod frame_monitor;
pub mod minimized_capture;
pub mod preview;
pub mod window_capture;

pub use compatibility::{CaptureStatusDescriptor, describe_status, status_guidance};
pub use display_capture::DxgiDisplayCapture;
pub use frame_monitor::{
    FROZEN_THRESHOLD_HNS, FrameFreshnessMonitor, MINIMIZED_PROBE_THRESHOLD_HNS, analyze_bgra_frame,
};
pub use minimized_capture::{MinimizedProbeOutcome, probe_minimized_window};
pub use preview::{PreviewSlot, downscale_bgra_to_rgba};
pub use crate::utils::{ActiveBackend, CaptureMetrics, CaptureStatus, PreviewFrame};
