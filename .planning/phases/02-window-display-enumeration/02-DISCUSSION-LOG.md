# Phase 2: Window & Display Enumeration - Discussion Log

> **Audit trail only.** Do not use as input to planning, research, or execution agents.
> Decisions are captured in CONTEXT.md — this log preserves the alternatives considered.

**Date:** 2026-11-25
**Phase:** 2-Window & Display Enumeration
**Areas discussed:** Window Filtering & Self-Exclusion, Auto-Refresh & Selection Stability, Displays vs Windows Layout, Icons & Compatibility Badges

---

## Window Filtering & Self-Exclusion

| Option | Description | Selected |
|--------|-------------|----------|
| Hide Universal Recorder & tool/cloaked ghosts by default, with a 'Show tool/hidden windows' toggle | Clean default list with power-user opt-in | ✓ |
| Strict filter only | Always hide self, tool windows, and cloaked ghosts with no toggle | |
| Show Universal Recorder with a 'Self-capture' warning badge + hide ghosts | Allows selecting self | |

---

## Auto-Refresh & Selection Stability

| Option | Description | Selected |
|--------|-------------|----------|
| Auto-refresh every 2.5s while on Capture Sources (toggleable), preserve selected HWND & mark closed targets 'Closed' | Responsive with low background polling and stable selection | ✓ |
| Auto-refresh every 5s across all views, auto-clear selection if closed | Global polling | |
| Manual Refresh button only | Zero automatic polling | |

---

## Displays vs Windows Layout

| Option | Description | Selected |
|--------|-------------|----------|
| Dedicated 'Displays & Monitors' cards above the 'Application Windows' table | One-click display access separate from scrolling window list | ✓ |
| Unified single table with All / Windows / Displays filter tabs | Single TableBuilder | |

---

## Icons & Compatibility Badges

| Option | Description | Selected |
|--------|-------------|----------|
| Extract & cache HICON icons inline in Title + badges: Ready, Minimized (Experimental), Elevated (UIPI) | Scannable and honest static compatibility status | ✓ |
| Text-only rows + badges in Phase 2 | Defer HICON rendering to Phase 7 | |
