# Phase 5 Discussion Log

**Date:** 2026-11-25
**Phase:** 5 — Independent WASAPI Audio & A/V Synchronization
**Requirements:** AUD-01, AUD-02, AUD-03, AUD-04, AUD-05, AUD-06

## Decisions Recorded

1. **Combined Track Mixing vs Separate Tracks (`AUD-06`):**
   - Selected: Keep two independent PCM named pipes and let FFmpeg mix them via `amix` (`normalize=0`) in `Combined` mode, and map them as separate audio streams in `Separate tracks` mode (`D-01`).
2. **Audio Device Hot-Unplug Recovery (`AUD-04`):**
   - Selected: Synthesize QPC-paced silence on the invalidated stream so recording continues without crashing, attempt reconnect/re-bind default device, and show an Audio status warning (`D-02`).
3. **Sample Rate & Channel Normalization (`AUD-05`):**
   - Selected: Normalize each stream to stereo `f32le` at `settings.audio.sample_rate` (default `48 kHz`) via lock-free `ringbuf` + `rubato` resampling before writing to its dedicated named pipe (`D-03`).
4. **Live Metering & UI Scope (`AUD-01`..`AUD-03`, `AUD-06`):**
   - Selected: Wire full **Audio** view (device selectors, enable/mute, mic gain, live peak/RMS meters, 5 audio modes, device status) + compact audio mode & meters on **Recording**/**Dashboard** (`D-04`).
