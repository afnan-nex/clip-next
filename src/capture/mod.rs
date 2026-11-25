pub mod backend;
pub mod display_capture;
pub mod enumeration;
pub mod minimized_capture;
pub mod preview;
pub mod window_capture;

pub use preview::{PreviewSlot, downscale_bgra_to_rgba};
pub use crate::utils::{ActiveBackend, CaptureMetrics, CaptureStatus, PreviewFrame};
