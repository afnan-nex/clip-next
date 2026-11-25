pub mod pacer;
pub mod pipe_writer;
pub mod state;

pub use pacer::{
    MAX_FPS, MIN_FPS, QpcCfrPacer, RecordingFrameSlot, compute_target_dimensions,
    ensure_even_dimension, normalize_bgra_frame, validate_fps,
};
pub use pipe_writer::{BoundedPipeQueue, NamedPipeVideoWriter, PipeProgress, PipeStopReport};
pub use state::{QualityPreset, RecordingState, RecordingTelemetry};
