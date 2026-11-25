# Phase 4 Discussion Log

**Date:** 2026-11-25
**Phase:** 4 — Video Recording Pipeline & Crash-Safe Muxing
**Requirements:** CAP-06, REC-01, REC-02, REC-03, REC-04

## Decisions Recorded

1. **CFR Pacer & Pause/Resume Timing:**
   - Selected: Duplicate last fresh frame on pacer ticks during active recording; freeze QPC PTS offset across Pause/Resume so output has zero gap or speedup (`D-01`).
2. **Hardware Encoder Failure Fallback:**
   - Selected: Auto-fallback to software encoder (`libx264`/`libx265`) on hardware init failure with informational notice; if mid-recording, preserve partial file first then offer software retry (`D-02`).
3. **Temp Files & MKV Crash Recovery:**
   - Selected: Write active recording to `.part.<ext>` temp file and atomically rename to unique final filename on `Completed`; preserve partial/MKV output on FFmpeg crash and run `ffmpeg -c copy` MKV recovery (`D-04`).
4. **Recording UI Surface Scope:**
   - Selected: Wire full **Recording** view controls + compact Start/Pause/Stop controls on **Dashboard** (`D-05`).
