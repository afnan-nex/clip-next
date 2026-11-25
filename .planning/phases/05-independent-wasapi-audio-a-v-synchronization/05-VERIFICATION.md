---
phase: 05-independent-wasapi-audio-a-v-synchronization
verified: 2026-11-25T23:39:00Z
status: passed
score: 6/6 requirements verified (4/4 locked decisions verified)
---

# Phase 5: Independent WASAPI Audio & A/V Synchronization — Verification Report

**Phase Goal:** Capture system playback audio and microphone input independently via WASAPI with live peak/RMS metering, hot-unplug resilience, QPC silence synthesis, and drift-free A/V synchronization across all 5 audio output modes.
**Verified:** 2026-11-25T23:39:00Z
**Status:** `passed`
**Re-verification:** No — initial verification

## Goal Achievement

### Requirements Verification Matrix (`AUD-01`..`AUD-06`)

| Requirement | Description | Status | Codebase Evidence |
| ----------- | ----------- | ------ | ----------------- |
| **AUD-01** | Enumerate, select (including default), enable/disable, and mute Windows playback devices for WASAPI loopback | ✓ VERIFIED | `src/audio/devices.rs` (`enumerate_playback_devices`, `resolve_endpoint`, `start_device_watcher`), `src/audio/capture.rs` (`AudioStreamKind::SystemLoopback`), `src/ui/audio.rs` (playback endpoint combo, enable/mute toggles), `audio::devices::tests::enumerate_endpoints_smoke` |
| **AUD-02** | Enumerate, select (including default), enable/disable, mute, and adjust input gain for WASAPI microphone devices | ✓ VERIFIED | `src/audio/devices.rs` (`enumerate_microphone_devices`, `resolve_endpoint`), `src/audio/meters.rs` (`apply_gain_and_mute` with `0..=200%` clamp + soft-clipping), `src/ui/audio.rs` (mic endpoint combo, enable/mute/gain slider) |
| **AUD-03** | Real-time peak/RMS volume meters for system audio and microphone independently | ✓ VERIFIED | `src/audio/meters.rs` (`AtomicAudioMeters` using lock-free `AtomicU32`), `src/audio/mod.rs` (`AudioCaptureManager::telemetry_snapshot`), `src/ui/mod.rs` (`render_audio_meter_bar`, `render_compact_audio_summary`), `audio::meters::tests::peak_rms_and_decay`, `lock_free_atomic_snapshot_is_send_sync` |
| **AUD-04** | Detect `AUDCLNT_E_DEVICE_INVALIDATED` and recover/report cleanly without crashing an active recording | ✓ VERIFIED | `src/audio/capture.rs` (`AUDCLNT_E_DEVICE_INVALIDATED_HRESULT = 0x8889_0004`, `classify_wasapi_error`, `run_wasapi_worker_loop` setting `AudioStreamHealth::DisconnectedRecovering` + non-blocking warning + bounded backoff `250..=2000 ms` while `QpcAudioPacer` synthesizes silence), `audio::capture::tests::device_invalidated_classification_and_backoff_bounds` |
| **AUD-05** | Keep system & mic independent, synthesize QPC-paced silence (`AUDCLNT_S_BUFFER_EMPTY` / `AUDCLNT_BUFFERFLAGS_SILENT`), resample mismatched formats, and sync via shared QPC clock | ✓ VERIFIED | `src/audio/resampler.rs` (`StereoResampler` via `rubato::Fft<f32>` + `audioadapter-buffers`, `normalize_to_stereo_f32`), `src/audio/capture.rs` (independent `ur-audio-sys` / `ur-audio-mic` MTA threads + bounded `ringbuf` SPSC), `src/audio/pacer.rs` (`QpcAudioPacer` 20 ms chunks, zeroed silence synthesis, pause/resume anchor shift), `src/recorder/mod.rs` (`ur-audio-pacer` thread) |
| **AUD-06** | Select any of the 5 audio output modes (`Combined`, `SeparateTracks`, `SystemOnly`, `MicOnly`, `None`) | ✓ VERIFIED | `src/utils/types.rs` (`AudioOutputMode::ALL`), `src/recorder/presets.rs` (`build_ffmpeg_output_args` with `amix`, `-map 0:v -map 1:a -map 2:a`, single-track, and video-only, `aac` / `libopus`), `src/ui/audio.rs`, `tests/recording_pipeline.rs::all_five_audio_output_modes_mux_expected_streams_with_bundled_ffmpeg` |

### Locked Decisions Matrix (`D-01`..`D-04`)

| Decision | Requirement | Status | Evidence |
| -------- | ----------- | ------ | -------- |
| **D-01** | 5 audio output modes, independent `f32le` stereo pipes (`ur_audio_sys_<pid>_<seq>`, `ur_audio_mic_<pid>_<seq>`), `amix` in `Combined`, `aac` for MP4, `aac`/`libopus` for MKV | ✓ VERIFIED | `src/recorder/presets.rs` (lines 244–308), `src/recorder/pipe_writer.rs` (`AudioPipeKind`, `start_with_audio_cancel`, concurrent pipe connect tasks + `tokio::try_join!` test), `tests/recording_pipeline.rs` |
| **D-02** | `AUDCLNT_E_DEVICE_INVALIDATED` never crashes recording; synthesizes QPC-paced silence, retries/re-binds default, surfaces non-blocking UI warning + logs | ✓ VERIFIED | `src/audio/capture.rs` (`run_wasapi_worker_loop`, `SessionExit::DeviceInvalidated`, `tracing::warn!`), `src/ui/audio.rs` (Audio Health Warning banner) |
| **D-03** | Normalize to stereo `f32le` at `settings.audio.sample_rate` via `ringbuf` + `rubato` + `audioadapter-buffers`, soft-clip gain `[-1.0, 1.0]`, QPC silence on idle & pause/resume | ✓ VERIFIED | `src/audio/resampler.rs`, `src/audio/meters.rs`, `src/audio/pacer.rs`, `src/storage/config.rs` |
| **D-04** | Audio view controls + compact meters on Recording & Dashboard; zero `windows` / `wasapi` imports in `src/ui/*` | ✓ VERIFIED | `src/ui/audio.rs`, `src/ui/recording.rs`, `src/ui/dashboard.rs`, `src/ui/mod.rs`; `Select-String -Path src\ui\*.rs -Pattern "windows\|wasapi"` found zero crate imports |

## Build, Test & Lint Verification

### `cargo test --all-targets -j 1`
- **Command:** `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1`
- **Result:** Exit code `0`
- **Summary:**
  - `src\lib.rs` unit tests: **87 passed, 0 failed**
  - `tests\ffmpeg_discovery_tests.rs`: **3 passed, 0 failed**
  - `tests\recording_pipeline.rs`: **5 passed, 0 failed** (including `all_five_audio_output_modes_mux_expected_streams_with_bundled_ffmpeg` verifying real `ffmpeg.exe` + `ffprobe.exe` output for all 5 modes)
  - **Total:** **95 passed, 0 failed**

### `cargo clippy --all-targets -j 1 -- -D warnings`
- **Command:** `C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`
- **Result:** Exit code `0` (zero warnings, zero errors)

### Anti-Pattern & Boundary Scan
- **Debt markers (`TBD|FIXME|XXX|TODO|HACK|PLACEHOLDER`)** across `src/audio/*.rs`, `src/ui/audio.rs`, `src/recorder/*.rs`: **0 matches**
- **`windows` / `wasapi` crate imports in `src/ui/*.rs`**: **0 imports**

## Manual UAT Checklist (Hardware / Subjective Checks)

The following physical-device and subjective checks are recommended for human UAT on target Windows hardware:

1. **Live Peak/RMS Meters & Gain/Mute (`AUD-01`, `AUD-02`, `AUD-03`):**
   - Open **Audio Settings**, play system audio (e.g., browser/media player), and speak into the selected microphone.
   - Verify System Audio and Microphone peak/RMS bars respond independently in real time, and toggling **Mute** or dragging **Microphone gain** (`0%–200%`) immediately affects the meters.
   - Verify compact audio meters and mode indicator also update on **Dashboard** and **Recording**.
2. **All 5 Audio Output Modes (`AUD-06`):**
   - Record short clips in `Combined`, `Separate tracks` (MKV), `System only`, `Mic only`, and `None`, and verify track counts and audible playback in VLC / media player.
3. **Hot-Unplug Resilience (`AUD-04`):**
   - Start a recording with a USB headset/mic active, physically unplug it mid-recording, verify the recording continues without crashing and displays the non-blocking **Audio Health Warning**, then plug it back in and verify recovery.
4. **Pause/Resume & A/V Lip-Sync (`AUD-05`):**
   - Record a video with speech/claps, pause for 5 seconds, resume, and verify audio and video remain synchronized with no burst or drift.

---
_Verified: 2026-11-25T23:39:00Z_
_Verifier: gsd-verifier_
