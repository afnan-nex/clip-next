# Phase 3: Capture Proof of Concept & Minimized-Window Freshness Validation - Discussion Log

> **Audit trail only.** Do not use as input to planning, research, or execution agents.
> Decisions are captured in CONTEXT.md — this log preserves the alternatives considered.

**Date:** 2026-11-25
**Phase:** 3-Capture Proof of Concept & Minimized-Window Freshness Validation
**Areas discussed:** Preview Lifecycle, Minimized Probing & Frozen Thresholds, WGC Border & Cursor Defaults, Preview Surface & Downscaling

---

## Preview Lifecycle

| Option | Description | Selected |
|--------|-------------|----------|
| Auto-start preview when a source is selected (when preview_enabled = true), with a Toggle Preview button | Immediate live preview while respecting preview_enabled setting | ✓ |
| Manual Start/Stop Preview button only | Zero capture overhead until clicked | |

---

## Minimized Probing & Frozen Thresholds

| Option | Description | Selected |
|--------|-------------|----------|
| WGC primary -> PrintWindow(500ms timeout) if minimized & stale > 1.5s -> Frozen if unchanged/black > 2.5s | Fast, honest detection without false positives | ✓ |
| Conservative thresholds (PrintWindow probe after 3s, Frozen after 5s) | Fewer transient warnings on static apps | |

---

## WGC Border & Cursor Defaults

| Option | Description | Selected |
|--------|-------------|----------|
| Hide Windows 11 yellow WGC border (when IsBorderRequired supported) & bind cursor to settings.recording.cursor_visible | Cleanest preview/capture where OS permits | ✓ |
| Keep Windows WGC capture border visible by default | Standard Win10/11 indicator | |

---

## Preview Surface & Downscaling

| Option | Description | Selected |
|--------|-------------|----------|
| Live Preview + 6-state diagnostics on Dashboard & Capture Sources, downscaled to <= 960x540 in PreviewSlot | Fulfills Dashboard preview while keeping GPU upload cheap | ✓ |
| Dashboard preview only at native source resolution | Higher upload cost, no preview on Sources | |
