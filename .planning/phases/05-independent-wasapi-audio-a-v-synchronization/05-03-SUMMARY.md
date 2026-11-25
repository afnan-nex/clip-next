---
phase: 05-independent-wasapi-audio-a-v-synchronization
plan: 03
subsystem: recorder
tags: [ffmpeg, named-pipes, multi-pipe, audio-muxing, qpc-pacer, aac, libopus]
dependency_graph:
  requires:
    - "05-02 (QpcAudioPacer, AudioCaptureManager, RecordingAudioConsumers)"
  provides:
    - "AudioCodec (Aac / Opus) and 5-mode AudioOutputMode FFmpeg -filter_complex / -map builders"
    - "Multi-pipe NamedPipeVideoWriter::start_with_audio_cancel with concurrent audio pipe connect+writer tasks"
    - "RecordingSessionHandle wiring shared QpcClock + paused_flag across QpcCfrPacer and QpcAudioPacer"
  affects:
    - "Phase 5 Wave 4 (AppController / Coordinator wiring and Audio UI controls)"
tech_stack:
  added: []
  patterns:
    - "All -i inputs (rawvideo + 0/1/2 f32le audio pipes) placed before output color/codec flags"
    - "Audio pipe connect() + run_pipe_writer_loop spawned concurrently before awaiting video pipe connect so FFmpeg probing input 0 never deadlocks input 1/2"
    - "Shared session_start_hns QpcClock and paused_flag across ur-pacer and ur-audio-pacer threads"
key_files:
  created: []
  modified:
    - "src/recorder/presets.rs"
    - "src/recorder/pipe_writer.rs"
    - "src/recorder/mod.rs"
    - "tests/recording_pipeline.rs"
decisions:
  - "Spawned audio pipe connect() + run_pipe_writer_loop tasks concurrently before waiting for video pipe connect(), because FFmpeg probes input 0 (rawvideo) before opening input 1/2 (audio pipes)."
  - "Moved BT.709 output color flags after all -i inputs in NamedPipeVideoWriter so they apply to the encoded output stream rather than being parsed as input options on audio pipes."
metrics:
  duration: "~10m"
  completed: "2026-11-25"
  status: complete
  commits: 2
  plan_head_before: "3256402cb4dd0fdd6d9664fe0671fd4cb6c8dc1e"
  plan_head_after: "6317d30f88b40b6dea8c4edd19f5008ed1e08dfc"
---

# Phase 5 Plan 3: Multi-Pipe FFmpeg Muxing & QPC A/V Sync Wiring Summary

Extended `presets.rs`, `pipe_writer.rs`, and `recorder/mod.rs` to mux 0, 1, or 2 independent `f32le` stereo audio named pipes (`ur_audio_sys_<pid>_<seq>`, `ur_audio_mic_<pid>_<seq>`) alongside raw BGRA video across all 5 `AudioOutputMode`s (`Combined`, `SeparateTracks`, `SystemOnly`, `MicOnly`, `None`), verified end-to-end with bundled `ffmpeg.exe` and `ffprobe.exe`.

## Tasks Completed

1. **Task 1: Extend `presets.rs` and `pipe_writer.rs` for multi-pipe audio inputs and all 5 `AudioOutputMode`s (`bb74220`)**
   - Added `AudioCodec` (`Aac`, `Opus`) and `audio_mode` / `audio_codec` fields to `RecordingEncodeConfig` in `src/recorder/presets.rs`, emitting `amix=inputs=2:duration=longest:dropout_transition=0:normalize=0[aout]` for `Combined`, `-map 0:v -map 1:a -map 2:a` for `SeparateTracks`, `-map 0:v -map 1:a` for `SystemOnly`/`MicOnly`, and `-map 0:v` for `None`.
   - Added `AudioPipeKind`, `AudioPipeSpec`, `build_audio_pipe_specs`, and `NamedPipeVideoWriter::start_with_audio_cancel` in `src/recorder/pipe_writer.rs`, creating all video/audio `ServerOptions` (`first_pipe_instance(true)`, `access_outbound(true)`) before spawning `ffmpeg.exe` and draining all audio `BoundedPipeQueue`s to EOF on `stop()`.
   - Added 3 unit tests (`all_five_audio_output_modes_emit_expected_mappings_and_filters`, `mp4_forces_aac_while_mkv_allows_aac_or_libopus`, `concurrent_multi_pipe_creation_and_try_join_connect_succeeds`).

2. **Task 2: Wire `QpcAudioPacer` into `RecordingSessionHandle` and add 5-mode `ffmpeg.exe`/`ffprobe.exe` integration tests (`6317d30`)**
   - Extended `RecordingSessionConfig` in `src/recorder/mod.rs` with `audio_mode`, `audio_codec`, `audio_sample_rate`, `system_audio_rx`, and `mic_audio_rx` (falling back to silence via empty `HeapRb` consumers when `None`).
   - Spawned `ur-audio-pacer` thread sharing `session_start_hns` (`QpcClock`) and `paused_flag` with `ur-pacer`, feeding `system_audio_queue` / `mic_audio_queue`, and updating audio queue slots on HW->SW encoder fallback.
   - Added `all_five_audio_output_modes_mux_expected_streams_with_bundled_ffmpeg` in `tests/recording_pipeline.rs`, verifying exact video/audio stream counts and `aac`/`opus` codecs via bundled `ffprobe.exe` for all 5 modes.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Avoided FFmpeg multi-pipe startup deadlock on `avformat_find_stream_info`**
- **Found during:** Task 2 (`all_five_audio_output_modes_mux_expected_streams_with_bundled_ffmpeg`)
- **Issue:** FFmpeg probes input 0 (`rawvideo`) before opening input 1/2 (`audio_sys`, `audio_mic`), so awaiting `tokio::try_join!(video.connect(), audio0.connect(), audio1.connect())` before returning `NamedPipeVideoWriter` and starting `ur-pacer` deadlocked for 5s.
- **Fix:** Spawned each audio pipe's `connect()` + `run_pipe_writer_loop` task concurrently before awaiting video pipe `connect()`, and placed BT.709 output color flags after all `-i` inputs.
- **Files modified:** `src/recorder/pipe_writer.rs`
- **Commit:** `6317d30`

## Verification

- `cargo test -j 1 --lib recorder::presets`: **5 passed, 0 failed**
- `cargo test -j 1 --lib recorder::pipe_writer`: **2 passed, 0 failed**
- `cargo test -j 1 --test recording_pipeline`: **5 passed, 0 failed**
- `cargo clippy --all-targets -j 1 -- -D warnings`: **Passed with 0 warnings and 0 errors**

## Observations for Wave 4

- `RecordingSessionConfig` now accepts `audio_mode`, `audio_codec`, `audio_sample_rate`, `system_audio_rx`, and `mic_audio_rx` directly from `AudioCaptureManager::attach_recording_streams(mode)`.
- On recording stop/failure in `src/app.rs`, remember to call `audio_capture_manager.detach_recording_streams()` so the WASAPI workers drop their SPSC producers cleanly while keeping live meters active.

## Self-Check: PASSED

- Modified files verified on disk: `src/recorder/presets.rs`, `src/recorder/pipe_writer.rs`, `src/recorder/mod.rs`, `tests/recording_pipeline.rs`.
- Commits verified in git history: `bb74220`, `6317d30`.
