---
phase: 04-video-recording-pipeline-crash-safe-muxing
verified: 2026-11-25T17:25:00Z
status: passed
score: 5/5 requirements verified (5/5 locked decisions D-01..D-05 verified)
re_verification: false
---

# Phase 4: Video Recording Pipeline & Crash-Safe Muxing — Verification Report

**Phase Goal:** Users can configure video capture parameters and record any validated source into MP4 or MKV through a crash-resilient 9-state lifecycle with bounded memory and constant-frame-rate timing.
**Verified:** 2026-11-25T17:25:00Z
**Status:** `passed`
**Re-verification:** No — initial verification

---

## Goal Achievement & Requirement / Decision Matrix

| ID | Requirement / Decision | Status | Codebase Evidence |
| --- | --- | --- | --- |
| **CAP-06** / **D-01** | Capture FPS (`15`, `24`, `30`, `60`, custom `1..=120`), original or aspect-ratio-preserving even-dimension resolution scaling, and cursor visibility (`cursor_visible`) | ✓ VERIFIED | `src/recorder/pacer.rs` (`validate_fps`, `ensure_even_dimension`, `compute_target_dimensions`, `normalize_bgra_frame`, `QpcCfrPacer`), `src/storage/config.rs` (`RecordingSettings`), `src/ui/recording.rs` (FPS combo + `DragValue` `1..=120`, Resolution combo + custom `WxH`, cursor checkbox) |
| **REC-01** / **D-01** | 9-state lifecycle machine (`Idle`, `Initializing`, `Recording`, `Paused`, `Stopping`, `Finalizing`, `Completed`, `Failed`, `Recovering`), bounded drop-oldest queues, and QPC CFR pacer with Pause/Resume offset | ✓ VERIFIED | `src/recorder/state.rs` (`RecordingState::ALL` 9 variants, `can_transition_to`, `transition_to`), `src/recorder/pacer.rs` (`RecordingFrameSlot` capacity-1, `QpcCfrPacer::pause`/`resume`/`paused_accum_hns`), `src/recorder/pipe_writer.rs` (`BoundedPipeQueue` clamped `2..=16` drop-oldest), `src/recorder/mod.rs` (`RecordingSessionHandle`) |
| **REC-02** / **D-03** | Bundled `ffmpeg.exe` (`CREATE_NO_WINDOW`) fed raw BGRA over dedicated overlapped named pipe (`\\.\pipe\ur_video_<pid>_<seq>`) with `first_pipe_instance(true)`, continuous `stdout`/`stderr` draining, BT.709 color tags, and clean pipe-EOF finalization | ✓ VERIFIED | `src/recorder/pipe_writer.rs` (`ServerOptions::new().first_pipe_instance(true)`, `CREATE_NO_WINDOW = 0x0800_0000`, `-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv`, concurrent `stdout_task`/`stderr_task`, `run_pipe_writer_loop` flush + `drop(server)` EOF, 15s grace timeout) |
| **REC-03** / **D-02** | MP4 (`H.264`/`H.265`) and MKV (`H.264`/`H.265`/`AV1`) across 6 quality presets (`Very low`..`Custom`), probed HW encoders (`NVENC`, `Quick Sync`, `AMF`), automatic startup SW fallback, and mid-recording SW retry offer | ✓ VERIFIED | `src/recorder/presets.rs` (`ContainerFormat`, `VideoCodec`, `resolve_encoder_chain`, `build_ffmpeg_output_args`, all 6 `QualityPreset` tiers, `av1_amf` preset handling), `src/recorder/mod.rs` (startup fallback loop + `can_retry_software`), `src/app.rs` (`RetrySoftwareRecording`). *(Note: AAC/Opus audio muxing is explicitly deferred to Phase 5 `AUD-01`..`AUD-06` per `04-CONTEXT.md`.)* |
| **REC-04** / **D-04** | Non-overwriting `.part.<ext>` active path, atomic rename only on `Completed`, partial preservation + `Recovering` -> `Completed`/`Failed` via `-err_detect ignore_err -c copy`, and structured diagnostics | ✓ VERIFIED | `src/recorder/recovery.rs` (`allocate_unique_recording_paths`, `finalize_atomic_rename`, `recover_partial_recording` invoking `ffmpeg.exe -hide_banner -y -err_detect ignore_err -i <part> -c copy <out>` with `CREATE_NO_WINDOW` and 30s timeout, preserving partial on failure) |
| **D-05** | Recording view & compact Dashboard controls (`Start`/`Pause`/`Resume`/`Stop`, 9-state badge, elapsed timer, presets, disk pre-check, recovery banner), `preview_enabled == false` recording fix, and zero `windows` crate imports in `src/ui/*` | ✓ VERIFIED | `src/ui/recording.rs`, `src/ui/dashboard.rs`, `src/ui/mod.rs` (`recording_state_badge`, `format_elapsed_ms`, `render_recording_notice_banner`), `src/capture/mod.rs` (`start_with_recording_sink`, `set_recording_sink`), `src/app.rs` (`SetPreviewEnabled(false)` keeps `active_capture` alive during active recording; `start_recording_session` starts capture even when `preview_enabled == false`) |

---

## Specific Codebase & Policy Checks

| Check | Result | Evidence |
| --- | --- | --- |
| Zero `windows` crate imports in `src/ui/*.rs` | ✓ PASS | `Select-String -Path "src\ui\*.rs" -Pattern "windows"` returned 0 `use windows` / `windows::` crate imports (only domain struct/field names such as `WindowSourceInfo` and `snapshot.windows`). |
| `first_pipe_instance(true)` + `CREATE_NO_WINDOW` in `pipe_writer.rs` | ✓ PASS | `src/recorder/pipe_writer.rs` lines 14, 148, 184. |
| BT.709 color metadata tags | ✓ PASS | `src/recorder/pipe_writer.rs` lines 171–178 (`-colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv`). |
| `.part.<ext>` non-overwriting atomic rename + `-err_detect ignore_err -c copy` recovery | ✓ PASS | `src/recorder/recovery.rs` (`allocate_unique_recording_paths`, `finalize_atomic_rename`, `recover_partial_recording` lines 136–146). |
| `preview_enabled == false` recording fix | ✓ PASS | `src/app.rs` lines 485–490 (`SetPreviewEnabled(false)` keeps `active_capture` running while `active_recording.is_some()`), lines 758–766 (`start_recording_session` starts `CaptureManagerHandle::start_with_recording_sink` even when `preview_enabled == false`), lines 813–817 & 854–858 (stops `active_capture` on finish/stop when `preview_enabled == false`). |
| Debt-marker anti-pattern scan (`src/recorder/*.rs`) | ✓ PASS | `Select-String -Path "src\recorder\*.rs" -Pattern "TBD|FIXME|XXX|TODO|HACK|PLACEHOLDER"` returned 0 matches. |

---

## Automated Test & Lint Output

### 1. Full Test Suite
Command: `C:\Users\Admin\.cargo\bin\cargo.exe test --all-targets -j 1`
Result: **Exit code 0 — 72 passed, 0 failed, 0 ignored**
- `src\lib.rs` unit tests: **65 passed; 0 failed** (including `recorder::state::tests`, `recorder::pacer::tests`, `recorder::presets::tests`, `recorder::recovery::tests`, `capture::tests::recording_sink_receives_frames_independently_of_preview`, `app::tests`, `utils::types::tests`, `storage::config::tests`)
- `tests\ffmpeg_discovery_tests.rs`: **3 passed; 0 failed**
- `tests\recording_pipeline.rs`: **4 passed; 0 failed** (real bundled `bin/ffmpeg.exe` & `bin/ffprobe.exe` integration tests):
  - `bundled_ffmpeg_named_pipe_bgra_records_playable_mp4` ... `ok`
  - `startup_hw_encoder_failure_falls_back_to_software_libx264` ... `ok`
  - `mkv_session_supports_pause_resume_and_clean_atomic_finalization` ... `ok`
  - `unexpected_ffmpeg_kill_preserves_and_recovers_playable_mkv` ... `ok`

### 2. Clippy Lint Gate
Command: `C:\Users\Admin\.cargo\bin\cargo.exe clippy --all-targets -j 1 -- -D warnings`
Result: **Exit code 0 — 0 warnings, 0 errors**

---

## Manual UAT Checklist (Desktop GUI Confirmation)

1. **Standard MP4 Recording & Playback:** Select a visible window in *Capture Sources*, switch to *Recording*, keep MP4 / H.264 / Balanced / 30 FPS, click **Start Recording**, interact with the target window for ~5 seconds, click **Stop**, and verify the output `.mp4` plays cleanly in Windows Media Player / VLC with correct colors (BT.709) and smooth 30 FPS timing.
2. **Pause / Resume Continuity:** Start an MKV recording, record 3 seconds, click **Pause** for 5 seconds, click **Resume** for 3 seconds, click **Stop**, and verify the resulting `.mkv` is ~6 seconds long with zero jump or speedup across the pause boundary.
3. **Preview-Disabled Recording:** Disable live preview in *Settings* / *Capture Sources*, start a recording from *Dashboard* or *Recording*, stop it, and verify the output file contains valid live frames of the selected source.
4. **Custom Resolution & Cursor Toggle:** Configure a custom resolution (e.g. `1280x720` or `1600x900`) and toggle cursor visibility off/on, confirming aspect-ratio preservation and cursor behavior in the recorded video.
5. **Hardware Fallback & Crash Recovery UI:** Verify the *Recording* and *Dashboard* notice banners display clear status, recovery file path, and **Retry with Software Encoder** when an encoder fails or FFmpeg is terminated mid-recording.
