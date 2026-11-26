# Phase 6 Discussion Log

**Date:** 2026-11-26
**Phase:** 6 — Target-Size Compression Engine & Recording History Metadata
**Requirements:** CMP-01, CMP-02, CMP-03, CMP-04, HIS-01

## Decisions Recorded

1. **Target-Size Overhead & Verification (`CMP-02`, `CMP-04`):**
   - Selected: Reserve configurable safety margin (default 2% + container overhead), verify final byte size, and if target is exceeded offer a one-click tighter re-encode rather than silently deleting (`D-02`, `D-04`).
2. **Two-Pass Software vs Hardware Multipass (`CMP-03`):**
   - Selected: Software encoders run true 2-pass (`-pass 1`/`-pass 2` with per-job temp passlogs); hardware encoders use native multipass/VBR + `maxrate`/`bufsize` with SW 2-pass fallback on error (`D-03`).
3. **History Persistence (`HIS-01`):**
   - Selected: Atomic-write `history.json` behind a SQLite-ready `HistoryStore` trait, automatically recording completed captures and linking compressed outputs without deleting originals (`D-05`).
4. **Compression UI Surface (`CMP-01`..`CMP-04`):**
   - Selected: Wire full **Compression** view (file picker, FFprobe summary, 4-mode selector, MP4/MKV/WebM & encoder options, live bitrate/size estimate & feasibility warning, async progress + Cancel, and result summary) (`D-06`).
