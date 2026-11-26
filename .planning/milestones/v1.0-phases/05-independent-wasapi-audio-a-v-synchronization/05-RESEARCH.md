# Phase 5: Independent WASAPI Audio & A/V Synchronization - Research

**Researched:** 2026-11-25
**Domain:** Windows WASAPI Loopback & Microphone Capture, Lock-Free Audio Ring Buffers & Resampling, Multi-Pipe FFmpeg Muxing & QPC A/V Sync
**Confidence:** HIGH

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
- **D-01:** Support all 5 audio output modes (`Combined`, `Separate tracks`, `System only`, `Mic only`, `None`). Keep system loopback and microphone as **independent** PCM streams (`-f f32le -ar <rate> -ac 2`): in `Combined` mode feed both pipes and mix in FFmpeg via `-filter_complex "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=0:normalize=0[aout]" -map 0:v -map "[aout]"`; in `Separate tracks` mode map both pipes as separate audio tracks (`-map 0:v -map 1:a -map 2:a`); in `System only` / `Mic only` feed one audio pipe; in `None` omit audio pipes. Use `aac` for MP4 and `aac` or `libopus` for MKV.
- **D-02:** When an active playback or microphone device is disconnected or invalidated (`AUDCLNT_E_DEVICE_INVALIDATED`) during recording, **never crash or abort the recording**: immediately synthesize QPC-paced silence on that stream to keep A/V alignment intact, attempt clean device re-open (or re-bind to the new default endpoint when `"default"` is selected), and surface a non-blocking Audio status warning in the UI and `logs/`.
- **D-03:** Normalize each WASAPI stream independently to stereo `f32le` at `settings.audio.sample_rate` (default `48000` Hz) using lock-free `ringbuf` SPSC FIFOs and `rubato` + `audioadapter-buffers` resampling when device native rate differs from target rate, apply mute and microphone input gain safely (with soft clipping/clamping to `[-1.0, 1.0]`), and synthesize QPC-paced silence frames during loopback idle periods (`AUDCLNT_S_BUFFER_EMPTY` / `AUDCLNT_BUFFERFLAGS_SILENT`) as well as across `Paused` -> `Recording` resume so audio and video remain locked to `QpcClock`.
- **D-04:** Wire the **Audio** view with playback & microphone endpoint selectors (including `"default"`), enable/disable toggles, mute toggles, microphone input gain slider, independent real-time peak/RMS meters (updated via lock-free atomic/snapshot state without blocking audio threads), audio output mode selector (all 5 modes), and device health status; also surface compact audio mode & live peak/RMS meters on **Recording** and **Dashboard**, keeping zero `windows` crate imports in `src/ui/*`.

### the agent's Discretion
- Exact module layout under `src/audio/` (e.g. `devices.rs`, `loopback.rs`, `microphone.rs`, `resampler.rs`, `mixer.rs`, `meters.rs`, `pipe_writer.rs`, `mod.rs`) and `wasapi 0.27.0` / `rubato 5.1.0` / `ringbuf 0.6.0` integration details.
- Exact `IMMNotificationClient` / `DeviceEventCallbacks` hot-plug refresh debouncing.

### Deferred Ideas (OUT OF SCOPE)
- Target-size compression & persistent recording history SQLite database (Phase 6)
- Full 7-view UI polish, global hotkeys, and system tray (Phase 7)
- GPU-assisted BGRA-to-NV12 conversion & 30+ minute endurance soak tests (Phase 8)
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| AUD-01 | User can enumerate, select (including default), enable/disable, and mute Windows playback devices for WASAPI loopback system audio capture | `wasapi 0.27.0` `DeviceEnumerator::new()` + `get_device_collection(&Direction::Render)` + `get_default_device(&Direction::Render)` + `Device::get_id()` / `get_friendlyname()`; `AudioSettings` mute toggle + `Audio` UI view |
| AUD-02 | User can enumerate, select (including default), enable/disable, mute, and adjust input gain for WASAPI microphone devices | `wasapi 0.27.0` `get_device_collection(&Direction::Capture)` + `get_default_device(&Direction::Capture)`; gain applied safely with `tanh`/clamp to `[-1.0, 1.0]` |
| AUD-03 | Application displays real-time peak/RMS volume meters for system audio and microphone independently | Lock-free `AtomicU32` (`f32::to_bits`) peak/RMS meter state updated in audio capture/processing path and read by `AppSnapshot` / UI at 60 Hz without blocking |
| AUD-04 | Application detects audio device disconnection (`AUDCLNT_E_DEVICE_INVALIDATED`) and recovers or reports status cleanly without crashing an active recording | Catch `AUDCLNT_E_DEVICE_INVALIDATED` (`0x88890004`), immediately emit QPC-paced silence, retry device open/re-bind with backoff, publish warning to `AppSnapshot` + `tracing::warn!` |
| AUD-05 | Application keeps system audio and microphone streams independent, synthesizes QPC-paced silence during loopback idle periods (`AUDCLNT_S_BUFFER_EMPTY` / `AUDCLNT_BUFFERFLAGS_SILENT`), resamples mismatched formats, and synchronizes audio with video via a shared monotonic QPC clock | `ringbuf 0.6.0` `HeapRb::<f32>` SPSC FIFO + `rubato 5.1.0` (`Fft`/`Async`) + `audioadapter-buffers 5.1.1` + shared `QpcClock` sample-position pacer emitting exact `f32le` stereo chunks |
| AUD-06 | User can select any of the 5 audio output modes: combined track, separate system + microphone tracks, system audio only, microphone only, or no audio | `AudioOutputMode` enum mapping `AudioSettings` to 0/1/2 `\\.\pipe\ur_audio_{sys,mic}_<pid>_<seq>` pipes and FFmpeg `-filter_complex amix` / `-map` args |
</phase_requirements>

## Project Constraints (from GEMINI.md)

- **Language & UI:** Rust with `egui`/`eframe` (`0.37.0`) — native, lightweight, zero CDN/remote asset dependencies, zero `windows` crate imports in `src/ui/*`.
- **Windows APIs:** `windows 0.62.2` + `wasapi 0.27.0` (depends directly on `windows ^0.62.2`, zero duplicate `windows` crate versions). Strict COM STA UI / COM MTA worker thread isolation (`ComMtaGuard::enter_mta()` / `wasapi::initialize_mta()`).
- **Media Pipeline:** Bundled `bin/ffmpeg.exe` and `bin/ffprobe.exe` invoked as managed subprocesses with `CREATE_NO_WINDOW` (`0x0800_0000`), discrete argument vectors (no shell injection), and `tokio::net::windows::named_pipe::ServerOptions` named pipes.
- **Reliability & Safety:** Bounded queues (drop/overwrite stale data rather than unbounded memory growth), non-blocking UI thread, never silently overwrite existing recordings.
- **Pre-approved Stack (GEMINI.md):** `wasapi = "0.27.0"`, `rubato = "5.1.0"`, `audioadapter-buffers = "5.1.1"`, `ringbuf = "0.6.0"`, `bytemuck = "1.25.2"`.

## Summary

Phase 5 adds independent WASAPI loopback (system playback) and microphone capture to Universal Recorder without disturbing the Phase 4 video recording pipeline. The architecture keeps system audio and microphone capture on dedicated COM MTA worker threads (`wasapi::initialize_mta()`), pushing normalized stereo `f32` samples into lock-free `ringbuf 0.6.0` `HeapRb` SPSC queues. A QPC-synchronized audio pacer consumes each ring buffer, resamples via `rubato 5.1.0` + `audioadapter-buffers 5.1.1` when the device's native sample rate differs from `settings.audio.sample_rate` (default `48000` Hz), synthesizes zeroed `f32le` frames whenever loopback is idle (`AUDCLNT_S_BUFFER_EMPTY`, `AUDCLNT_BUFFERFLAGS_SILENT`, or `AUDCLNT_E_DEVICE_INVALIDATED`), and feeds independent named pipes (`\\.\pipe\ur_audio_sys_<pid>_<seq>` and `\\.\pipe\ur_audio_mic_<pid>_<seq>`) into `ffmpeg.exe`.

Three critical implementation details were verified against the actual crate APIs and bundled `ffmpeg.exe` 9.0.2:
1. **`rubato 5.1.0` API breaking change:** Pre-1.0 `SincFixedIn` was unified into `rubato::Async::<f32>::new(...)`, and `Fft::<f32>::new(rate_in, rate_out, chunk_size, channels, FixedSync::Input)` dropped the old `sub_chunks` argument. Using `audioadapter_buffers::direct::InterleavedSlice` / `InterleavedSliceMut` with `process_into_buffer` avoids per-chunk heap allocations.
2. **Multi-pipe FFmpeg deadlock prevention:** FFmpeg opens `-i` inputs sequentially (`0:v`, `1:a`, `2:a`). All `ServerOptions::create(&pipe_name)` instances must be created before spawning `ffmpeg.exe`, and all `server.connect()` futures must be awaited **concurrently** (`tokio::try_join!`) raced against `child.wait()` and `cancel_token.cancelled()`.
3. **WASAPI loopback direction & silence synthesis:** Loopback capture opens a `Direction::Render` device, calls `device.get_iaudioclient()`, and initializes with `Direction::Capture` + `StreamMode::EventsShared { autoconvert: true, buffer_duration_hns }`. Because Windows stops signaling loopback events when no audio is playing, the capture loop must wait with a short timeout (e.g., 20 ms) and let the QPC audio pacer emit exact sample-counted silence so audio never falls behind video.

**Primary recommendation:** Implement `src/audio/` (`devices.rs`, `capture.rs`, `resampler.rs`, `meters.rs`, `pacer.rs`, `pipe_writer.rs`, `mod.rs`) using `wasapi 0.27.0`, `ringbuf 0.6.0`, `rubato 5.1.0`, `audioadapter-buffers 5.1.1`, and `bytemuck 1.25.2`, and extend `NamedPipeVideoWriter` / `RecordingSessionHandle` to support 0, 1, or 2 concurrent audio pipes across all 5 `AudioOutputMode` variants.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Audio endpoint enumeration & hot-plug (`IMMNotificationClient`) | Audio Worker (COM MTA) | Coordinator (`src/app.rs`) | WinRT/COM audio enumeration must run off the STA UI thread; coordinator debounces updates into `AppSnapshot` |
| WASAPI loopback & mic capture (`wasapi 0.27.0`) | Dedicated Audio Threads (COM MTA) | — | Event-driven `IAudioCaptureClient` loops must never block UI or video pacer |
| Lock-free SPSC buffering, resampling & QPC silence pacing | Audio Pacer / Processing (`src/audio/`) | `QpcClock` (`src/utils/clock.rs`) | Shared monotonic QPC timeline keeps audio sample counts locked to video frames across idle/pause/device-loss |
| Live peak/RMS metering | Audio Capture / Pacer | UI (`src/ui/audio.rs`, `recording.rs`, `dashboard.rs`) | Lock-free `AtomicU32` snapshots allow 60 Hz UI rendering with zero mutex contention on audio threads |
| Multi-pipe FFmpeg muxing (`amix` / `-map`) | Recorder / Subprocess (`src/recorder/`) | Bundled `ffmpeg.exe` 9.0.2 | Process-isolated FFmpeg handles AAC/Opus encoding and `amix` mixing over independent named pipes |

## Standard Stack

### Core
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| `wasapi` | `0.27.0` | Safe WASAPI loopback, mic capture, enumeration, and `DeviceEventCallbacks` | Built directly on `windows ^0.62.2` (zero duplicate `windows` crate versions in `Cargo.lock`) [VERIFIED: crates.io] |
| `ringbuf` | `0.6.0` | Lock-free wait-free SPSC `HeapRb::<f32>` FIFO | Separates real-time WASAPI capture threads from resampling/pipe threads without locks or allocations [VERIFIED: crates.io] |
| `rubato` | `5.1.0` | High-quality sample rate conversion (`Fft` / `Async`) | Normalizes mismatched 44.1/48/96 kHz device rates to `settings.audio.sample_rate` [VERIFIED: crates.io] |
| `audioadapter-buffers` | `5.1.1` | Zero-copy `InterleavedSlice` / `InterleavedOwned` adapters for `rubato 5.x` | Required by `rubato 5.1.0` `Resampler::process_into_buffer` [VERIFIED: crates.io] |
| `bytemuck` | `1.25.2` | Zero-copy `&[f32]` to `&[u8]` byte slice casting | Writes `f32le` PCM buffers to Windows named pipes without intermediate copies [ASSUMED: pre-approved in GEMINI.md] |

**Installation (`Cargo.toml` additions):**
```toml
wasapi = "0.27.0"
rubato = "5.1.0"
audioadapter-buffers = "5.1.1"
ringbuf = "0.6.0"
bytemuck = "1.25.2"
```

## Package Legitimacy Audit

| Package | Registry | Age | Downloads | Source Repo | Verdict | Disposition |
|---------|----------|-----|-----------|-------------|---------|-------------|
| `wasapi` | crates.io | 5 yrs | 22,435/wk | `github.com/HEnquist/wasapi-rs` | [OK] | Approved |
| `rubato` | crates.io | 6 yrs | 504,204/wk | `github.com/HEnquist/rubato` | [OK] | Approved |
| `audioadapter-buffers` | crates.io | 1 yr | 279,867/wk | `github.com/HEnquist/audioadapter-buffers-rs` | [OK] | Approved |
| `ringbuf` | crates.io | 7 yrs | 626,632/wk | `github.com/agerasev/ringbuf.git` | [OK] | Approved |

**Packages removed due to [SLOP] verdict:** none
**Packages flagged as suspicious [SUS]:** none

## Architecture Patterns

### System Architecture Diagram

```
[Playback Endpoint] --(WASAPI Loopback, COM MTA)--> [RingBuf SPSC] --\
                                                                     +--> [QPC Audio Pacer + Rubato SRC + Gain/Mute + Meters]
[Mic Endpoint]      --(WASAPI Capture,  COM MTA)--> [RingBuf SPSC] --/         |                        |
                                                                               v                        v
                                                                   [\\.\pipe\ur_audio_sys]   [\\.\pipe\ur_audio_mic]
                                                                               |                        |
[Video Source]      --(QpcCfrPacer, BGRA)---------> [\\.\pipe\ur_video] -------+--------> [ffmpeg.exe 9.0.2] --> MP4 / MKV
```

### Recommended Project Structure
```
src/audio/
├── mod.rs           # AudioOutputMode, AudioManagerHandle, public re-exports
├── devices.rs       # Playback & mic enumeration + DeviceEventCallbacks hot-plug
├── capture.rs       # Shared WASAPI capture loop (loopback + mic), AUDCLNT_E_DEVICE_INVALIDATED recovery
├── resampler.rs     # Channel normalization (mono/multich -> stereo f32) + rubato 5.1.0 SRC
├── meters.rs        # Lock-free AtomicU32 peak/RMS meters & gain/soft-clipping
├── pacer.rs         # QPC-anchored sample-position pacer & silence synthesis
└── pipe_writer.rs   # Multi-pipe FFmpeg startup (concurrent connect!) & audio BoundedPipeQueue
```

### Pattern 1: `wasapi 0.27.0` Loopback & Microphone Capture
**What:** Initialize COM MTA per audio thread, open `Direction::Render` (for loopback) or `Direction::Capture` (for mic), query `get_mixformat()` / `get_device_period()`, initialize with `Direction::Capture` + `StreamMode::EventsShared { autoconvert: true, buffer_duration_hns }`, and wait on `set_get_eventhandle()` with a 20 ms timeout.
```rust
// Source: docs.rs/wasapi/0.27.0 [CITED: docs.rs]
wasapi::initialize_mta()?;
let enumerator = wasapi::DeviceEnumerator::new()?;
let device = enumerator.get_default_device(wasapi::Direction::Render, wasapi::Role::Console)?;
let mut audio_client = device.get_iaudioclient()?;
let mix_fmt = audio_client.get_mixformat()?;
let (default_period, _min_period) = audio_client.get_device_period()?;
let mode = wasapi::StreamMode::EventsShared {
    autoconvert: true,
    buffer_duration_hns: default_period.max(200_000),
};
audio_client.initialize_client(&mix_fmt, wasapi::Direction::Capture, mode, None)?;
let event_handle = audio_client.set_get_eventhandle()?;
let capture_client = audio_client.get_audiocaptureclient()?;
audio_client.start_stream()?;
```

### Pattern 2: `rubato 5.1.0` + `audioadapter-buffers 5.1.1` Zero-Allocation Resampling
**What:** When device native sample rate != `settings.audio.sample_rate`, use `rubato::Fft::<f32>::new(rate_in, rate_out, chunk_size, 2, FixedSync::Input)` (or `rubato::Async::<f32>::new`) with `InterleavedSlice` / `InterleavedSliceMut`.
```rust
// Source: docs.rs/rubato/5.1.0 & docs.rs/audioadapter-buffers/5.1.1 [CITED: docs.rs]
use audioadapter_buffers::direct::{InterleavedSlice, InterleavedSliceMut};
use rubato::{Fft, FixedSync, Resampler};

let mut resampler = Fft::<f32>::new(rate_in, rate_out, chunk_frames, 2, FixedSync::Input)?;
let in_adapter = InterleavedSlice::new(&in_interleaved[..], 2, in_frames)?;
let mut out_adapter = InterleavedSliceMut::new(&mut out_interleaved[..], 2, out_capacity_frames)?;
let (_frames_read, frames_written) = resampler.process_into_buffer(&in_adapter, &mut out_adapter, None)?;
```

### Pattern 3: `AudioOutputMode` & Multi-Pipe FFmpeg Muxing
**What:** Map `AudioSettings` to 5 explicit output modes (`Combined`, `SeparateTracks`, `SystemOnly`, `MicOnly`, `None`), creating all named pipes before spawning `ffmpeg.exe` and awaiting all `server.connect()` futures concurrently.
- **Combined:** `-thread_queue_size 1024 -f f32le -ar <rate> -ac 2 -i <sys_pipe> -thread_queue_size 1024 -f f32le -ar <rate> -ac 2 -i <mic_pipe> -filter_complex "[1:a][2:a]amix=inputs=2:duration=longest:dropout_transition=0:normalize=0[aout]" -map 0:v -map "[aout]"`
- **Separate tracks:** `-map 0:v -map 1:a -map 2:a`
- **System only / Mic only:** 1 audio pipe, `-map 0:v -map 1:a`
- **None:** 0 audio pipes, `-map 0:v`
- **Audio codec:** `-c:a aac -b:a 192k` (MP4/MKV) or `-c:a libopus -b:a 160k` (MKV) — both `aac` and `libopus` verified present in bundled `bin/ffmpeg.exe` 9.0.2.

### Anti-Patterns to Avoid
- **Sequential `server.connect()` across multiple pipes:** FFmpeg opens `-i` inputs in order; awaiting `video_pipe.connect()` before `audio_pipe.connect()` can deadlock if FFmpeg blocks or buffers. Always use `tokio::try_join!` across all active pipe servers.
- **Blocking WASAPI callbacks on mutexes or heap allocations:** Never lock `AppSnapshot` or allocate `Vec` inside the audio capture loop; push into pre-allocated `ringbuf::HeapRb::<f32>` and update `AtomicU32` meters.
- **Using wall-clock time (`SystemTime` / `Utc::now()`) for A/V sync:** Always anchor audio sample emission to `QpcClock::now_hns()` (`src/utils/clock.rs:11-50`) matching `QpcCfrPacer`.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Sample rate conversion | Linear interpolation / custom FIR | `rubato 5.1.0` + `audioadapter-buffers 5.1.1` | Aliasing artifacts and clock-drift distortion on 44.1 kHz <-> 48 kHz streams |
| Lock-free SPSC audio queue | `Mutex<VecDeque<f32>>` | `ringbuf 0.6.0` (`HeapRb::<f32>`) | Mutex contention causes audio buffer underruns and glitches |
| Windows COM WASAPI bindings | Raw `IMMDevice` / `IAudioClient` FFI | `wasapi 0.27.0` | Handles `WAVEFORMATEXTENSIBLE`, `PROPVARIANT` friendly names, and `AUDCLNT_*` cleanly |
| Audio mixing in Rust before FFmpeg | Manual sample-by-sample Rust mixer for `Combined` | FFmpeg `amix=inputs=2:duration=longest:dropout_transition=0:normalize=0` | Keeps streams independent until muxing (`prd.txt` §14.4) and simplifies `Separate tracks` vs `Combined` |

## Common Pitfalls

### Pitfall 1: Loopback Silence Starvation (`AUDCLNT_S_BUFFER_EMPTY`)
**What goes wrong:** When Windows has no active audio playback, WASAPI loopback stops firing event notifications and `read_from_device_to_deque` returns empty packets. Without QPC-paced silence synthesis, the audio pipe receives zero bytes while video advances, causing severe A/V desync.
**How to avoid:** Wait on `event_handle.wait_for_event(20)` (20 ms timeout), and let the QPC audio pacer emit exact zeroed `f32le` stereo frames whenever `qpc_elapsed_samples > emitted_samples` and the ring buffer is empty.

### Pitfall 2: `AUDCLNT_E_DEVICE_INVALIDATED` (`0x88890004`) Crashing Recording
**What goes wrong:** Unplugging a USB headset or changing Windows audio format invalidates the `IAudioClient`.
**How to avoid:** Catch `AUDCLNT_E_DEVICE_INVALIDATED` in the capture loop, release the client, immediately let the QPC pacer emit silence, surface a non-blocking warning in `AppSnapshot`, and retry opening the configured device (or re-resolving `"default"`) with exponential backoff.

### Pitfall 3: `AppSettings` `Eq` Trait Breakage with `f32` Gain
**What goes wrong:** `AudioSettings` and `AppSettings` (`src/storage/config.rs:67-140`) derive `PartialEq, Eq`. Adding `pub microphone_gain: f32` directly would break `Eq` compilation across `config.rs` and `app.rs`.
**How to avoid:** Store `pub microphone_gain_percent: u32` (default `100`, clamped `0..=200`) with `#[serde(default = "default_mic_gain_percent")]` in `AudioSettings` (or convert to linear multiplier `gain_percent as f32 / 100.0` in the audio processor), preserving `PartialEq, Eq` and backward-compatible JSON deserialization.

### Pitfall 4: `Paused` -> `Recording` Audio Desync
**What goes wrong:** Continuing to push WASAPI samples to the audio pipe while video is paused (or letting QPC elapsed time advance across a pause) shifts audio relative to video.
**How to avoid:** Share the session `paused_flag` (`AtomicBool`) with the audio pacer: while paused, drain and discard incoming WASAPI ringbuf samples (updating live UI meters if desired, or zeroing during pause) without advancing `emitted_samples`, and shift `anchor_hns` on resume identically to `QpcCfrPacer::resume` (`src/recorder/pacer.rs`).

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| Rust / Cargo (`x86_64-pc-windows-msvc`) | Build & unit tests | ✓ | `rustc 1.100.0` / `cargo 1.100.0` | — |
| Bundled `bin/ffmpeg.exe` | Multi-pipe muxing (`aac`, `libopus`, `amix`) | ✓ | `9.0.2-essentials_build-www.gyan.dev` | — |
| Bundled `bin/ffprobe.exe` | Stream verification in tests | ✓ | `9.0.2` | — |

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `cargo test` |
| Config file | `Cargo.toml` |
| Quick run command | `cargo test --lib audio` |
| Full suite command | `cargo test` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| AUD-01, AUD-02 | Playback & mic endpoint enumeration + default resolution + `AudioSettings` roundtrip | unit | `cargo test --lib audio::devices` | ❌ Wave 0 |
| AUD-03 | Peak/RMS meter math, gain soft-clipping, lock-free atomic snapshot | unit | `cargo test --lib audio::meters` | ❌ Wave 0 |
| AUD-04 | `AUDCLNT_E_DEVICE_INVALIDATED` fallback to QPC silence without panic | unit | `cargo test --lib audio::pacer` | ❌ Wave 0 |
| AUD-05 | `rubato 5.1.0` resampling (`44100` -> `48000` Hz) + QPC silence synthesis + pause/resume sample continuity | unit | `cargo test --lib audio::resampler` | ❌ Wave 0 |
| AUD-06 | FFmpeg args + real `ffmpeg.exe` + `ffprobe.exe` multi-pipe muxing for all 5 `AudioOutputMode`s (`Combined`, `SeparateTracks`, `SystemOnly`, `MicOnly`, `None`) | integration | `cargo test --lib recorder::pipe_writer::tests` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** `cargo test --lib audio`
- **Per wave merge:** `cargo test` and `cargo clippy -- -D warnings`
- **Phase gate:** Full suite green before `/gsd-verify-work`

### Wave 0 Gaps
- [ ] Add `wasapi = "0.27.0"`, `rubato = "5.1.0"`, `audioadapter-buffers = "5.1.1"`, `ringbuf = "0.6.0"`, `bytemuck = "1.25.2"` to `Cargo.toml`
- [ ] Create `src/audio/` module tree and expose `pub mod audio;` in `src/lib.rs`

## Security Domain

### Applicable ASVS Categories

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | Local desktop utility; no user accounts |
| V3 Session Management | no | Local desktop utility |
| V4 Access Control | yes | Named pipes use unique per-process/per-sequence names (`\\.\pipe\ur_audio_{sys,mic}_<pid>_<seq>`) with `first_pipe_instance(true)` and `access_inbound(false)` / `access_outbound(true)` |
| V5 Input Validation | yes | Clamp `sample_rate`, `microphone_gain_percent`, and discrete FFmpeg CLI arguments (never shell-interpolated) |
| V6 Cryptography | no | No cryptographic operations in Phase 5 |

### Known Threat Patterns for Windows Named Pipes & FFmpeg Subprocesses

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Named pipe squatting / hijacking | Tampering / Spoofing | `ServerOptions::new().first_pipe_instance(true)` with PID + monotonic sequence |
| Command-line / filter-graph injection via device names | Tampering | Never pass user-facing device friendly names into FFmpeg `-filter_complex` or CLI args; only pass internal pipe names and validated numeric parameters |
| Unbounded audio buffer growth on FFmpeg stall | Denial of Service | Bounded `ringbuf` SPSC FIFO (overwrite/drop oldest) + bounded `BoundedPipeQueue` |

## Sources

### Primary (HIGH confidence)
- `gsd-tools query package-legitimacy check --ecosystem crates` — verified `wasapi 0.27.0`, `rubato 5.1.0`, `audioadapter-buffers 5.1.1`, `ringbuf 0.6.0` all `[OK]`
- `bin/ffmpeg.exe -encoders` — verified `aac`, `aac_mf`, `libopus` present in bundled FFmpeg `9.0.2-essentials_build-www.gyan.dev`
- Existing codebase (`src/storage/config.rs:67-140`, `src/recorder/mod.rs`, `src/recorder/pipe_writer.rs`, `src/recorder/pacer.rs`, `src/utils/clock.rs`, `src/utils/types.rs`)

### Secondary (MEDIUM confidence)
- [docs.rs/wasapi/0.27.0](https://docs.rs/wasapi/0.27.0) — `initialize_mta`, `DeviceEnumerator`, `DeviceCollection`, `AudioClient::initialize_client`, `StreamMode::EventsShared`, `AudioCaptureClient::read_from_device_to_deque`, `DeviceEventCallbacks`
- [docs.rs/rubato/5.1.0](https://docs.rs/rubato/5.1.0) & [docs.rs/audioadapter-buffers/5.1.1](https://docs.rs/audioadapter-buffers/5.1.1) — `Fft::new`, `Async::new`, `FixedSync`, `InterleavedSlice`, `process_into_buffer`
- [docs.rs/ringbuf/0.6.0](https://docs.rs/ringbuf/0.6.0) — `HeapRb`, `split`, `push_slice`, `pop_slice`
- [ffmpeg.org/ffmpeg-filters.html#amix](https://ffmpeg.org/ffmpeg-filters.html#amix) — `amix=inputs=2:duration=longest:dropout_transition=0:normalize=0`

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH — all 4 crates verified `OK` via crates.io legitimacy gate and `wasapi 0.27.0` aligns with `windows 0.62.2`
- Architecture: HIGH — aligns with Phase 4 `QpcClock`, `BoundedPipeQueue`, and `RecordingSessionHandle`
- Pitfalls: HIGH — verified `rubato 5.x` breaking API changes, `Eq` derive constraint on `AudioSettings`, and multi-pipe connect deadlock prevention

**Research date:** 2026-11-25
**Valid until:** 2026-12-25
