pub mod pacer;
pub mod pipe_writer;
pub mod presets;
pub mod recovery;
pub mod state;

pub use pacer::{
    MAX_FPS, MIN_FPS, QpcCfrPacer, RecordingFrameSlot, compute_target_dimensions,
    ensure_even_dimension, normalize_bgra_frame, validate_fps,
};
pub use pipe_writer::{BoundedPipeQueue, NamedPipeVideoWriter, PipeProgress, PipeStopReport};
pub use presets::{
    ContainerFormat, RecordingEncodeConfig, VideoCodec, build_ffmpeg_output_args,
    build_ffmpeg_recording_args, is_hardware_encoder, resolve_encoder_chain,
    validate_container_codec,
};
pub use recovery::{
    RecordingFilePaths, RecoveryOutcome, allocate_unique_recording_paths,
    allocate_unique_recording_paths_with_stem, finalize_atomic_rename, recover_partial_recording,
};
pub use state::{QualityPreset, RecordingState, RecordingTelemetry};
