# Phase 5: Independent WASAPI Audio & A/V Synchronization — Context

**Gathered:** 2026-11-25
**Status:** Ready for planning
**Requirements:** AUD-01, AUD-02, AUD-03, AUD-04, AUD-05, AUD-06

<domain>
## Phase Boundary

Capture Windows system playback audio (WASAPI loopback) and microphone input independently with endpoint enumeration, enable/disable/mute/gain controls, real-time peak/RMS metering, `AUDCLNT_E_DEVICE_INVALIDATED` resilience, QPC-paced silence synthesis (`AUDCLNT_S_BUFFER_EMPTY` / `AUDCLNT_BUFFERFLAGS_SILENT`), `ringbuf` + `rubato` sample-rate normalization, independent per-stream named-pipe writers (`ur_audio_sys_<pid>_<seq>` / `ur_audio_mic_<pid>_<seq>`), and all 5 audio output modes (`Combined`, `Separate tracks`, `System only`, `Mic only`, `None`) muxed cleanly into MP4 (`AAC`) and MKV (`AAC`/`Opus`).

Target-size compression & history SQLite DB belong to Phase 6 (`CMP-*`, `HIS-01`), full 7-view UI polish/shortcuts belong to Phase 7, and GPU NV12 + 30-minute soak testing belong to Phase 8.
</domain>

<decisions>
## Implementation Decisions

### Independent Audio Pipes & 5 Output Modes (`AUD-06`, `REC-02`)
- **D-01:** Support all 5 audio output modes (`Combined`, `Separate tracks`, `System only`, `Mic only`, `None`). Keep system loopback and microphone as **independent** PCM streams (`-f f32le -ar <rate> -ac 2`): in `Combined` mode feed both pipes and mix in FFmpeg via `-filter_complex "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=0:normalize=0[aout]" -map 0:v -map "[aout]"`; in `Separate tracks` mode map both pipes as separate audio tracks (`-map 0:v -map 1:a -map 2:a`); in `System only` / `Mic only` feed one audio pipe; in `None` omit audio pipes. Use `aac` for MP4 and `aac` or `libopus` for MKV.

### Device Disconnection & Recovery (`AUD-04`)
- **D-02:** When an active playback or microphone device is disconnected or invalidated (`AUDCLNT_E_DEVICE_INVALIDATED`) during recording, **never crash or abort the recording**: immediately synthesize QPC-paced silence on that stream to keep A/V alignment intact, attempt clean device re-open (or re-bind to the new default endpoint when `"default"` is selected), and surface a non-blocking Audio status warning in the UI and `logs/`.

### Sample Rate, Channel Normalization & QPC A/V Sync (`AUD-05`)
- **D-03:** Normalize each WASAPI stream independently to stereo `f32le` at `settings.audio.sample_rate` (default `48000` Hz) using lock-free `ringbuf` SPSC FIFOs and `rubato` + `audioadapter-buffers` resampling when device native rate differs from target rate, apply mute and microphone input gain safely (with soft clipping/clamping to `[-1.0, 1.0]`), and synthesize QPC-paced silence frames during loopback idle periods (`AUDCLNT_S_BUFFER_EMPTY` / `AUDCLNT_BUFFERFLAGS_SILENT`) as well as across `Paused` -> `Recording` resume so audio and video remain locked to `QpcClock`.

### Live Peak/RMS Metering & Audio UI Controls (`AUD-01`, `AUD-02`, `AUD-03`, `AUD-06`)
- **D-04:** Wire the **Audio** view with playback & microphone endpoint selectors (including `"default"`), enable/disable toggles, mute toggles, microphone input gain slider, independent real-time peak/RMS meters (updated via lock-free atomic/snapshot state without blocking audio threads), audio output mode selector (all 5 modes), and device health status; also surface compact audio mode & live peak/RMS meters on **Recording** and **Dashboard**, keeping zero `windows` crate imports in `src/ui/*`.

### the agent's Discretion
- Exact module layout under `src/audio/` (e.g. `devices.rs`, `loopback.rs`, `microphone.rs`, `resampler.rs`, `mixer.rs`, `meters.rs`, `pipe_writer.rs`, `mod.rs`) and `wasapi 0.27.0` / `rubato 5.1.0` / `ringbuf 0.6.0` integration details.
- Exact `IMMNotificationClient` / `DeviceEventCallbacks` hot-plug refresh debouncing.
</decisions>

<canonical_refs>
## Canonical References

- `prd.txt` — §3.9 (Audio Capture & 5 Modes), §13 (AudioSettings), §14.4 (QPC A/V Synchronization & Silence Synthesis)
- `.planning/REQUIREMENTS.md` — `AUD-01`..`AUD-06`
- `.planning/ROADMAP.md` — Phase 5 Goal & Success Criteria
- `src/storage/config.rs` — `AudioSettings` (`system_audio_enabled`, `microphone_enabled`, `microphone_device`, `system_audio_device`, `separate_audio_tracks`, `sample_rate`)
- `src/recorder/mod.rs`, `src/recorder/pacer.rs`, `src/recorder/presets.rs` — Phase 4 recording session & QPC CFR pacer
</canonical_refs>

<deferred>
## Deferred Ideas

- Target-size compression & persistent recording history SQLite database (Phase 6)
- Full 7-view UI polish, global hotkeys, and system tray (Phase 7)
- GPU-assisted BGRA-to-NV12 conversion & 30+ minute endurance soak tests (Phase 8)
</deferred>
