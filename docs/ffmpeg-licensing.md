# FFmpeg & FFprobe Licensing and Attribution

## Application Architecture & Subprocess Isolation

Universal Recorder (`GPL-3.0-or-later`) bundles `bin/ffmpeg.exe` and `bin/ffprobe.exe` and invokes them strictly as separate managed subprocesses over standard I/O and Windows named pipes (`tokio::process::Command` with `CREATE_NO_WINDOW`). Universal Recorder does **not** link against `libavcodec`, `libavformat`, `libavutil`, or any other FFmpeg C libraries via FFI.

## Bundled FFmpeg Binary Provenance

- **Distribution:** `FFmpeg 9.0.2-essentials_build-www.gyan.dev` (64-bit static Windows build)
- **Upstream Source Revision:** FFmpeg commit `946fcce07b` (`https://github.com/FFmpeg/FFmpeg/commit/946fcce07b`)
- **Effective Binary License:** **GNU General Public License v3.0 (GPL v3)** (includes GPL components such as `libx264` and `libx265`, alongside LGPL/MIT/BSD-licensed libraries)

## Included License & Manifest Files

Every distributed copy of Universal Recorder (both the portable `.zip` archive and the Inno Setup installer) includes the following files alongside `bin/ffmpeg.exe` and `bin/ffprobe.exe`:

- `bin/licenses/ffmpeg-LICENSE.txt` — Full text of the GNU General Public License v3.0 (GPLv3).
- `bin/licenses/ffmpeg-README.txt` — Gyan.dev build manifest, compiler flags, and complete list of statically linked external libraries.
- `docs/ffmpeg-licensing.md` — This attribution and source-offer document.

## Written Source Offer & Upstream Source Retrieval (GPLv3 §6)

In accordance with Section 6 of the GNU General Public License v3.0:

1. **Corresponding Upstream FFmpeg Source Code:**
   - Official FFmpeg Git repository: `https://git.ffmpeg.org/ffmpeg.git`
   - GitHub mirror at the exact bundled revision: `https://github.com/FFmpeg/FFmpeg/commit/946fcce07b`
   - Gyan.dev build scripts, patches, and source archives: `https://www.gyan.dev/ffmpeg/builds/`
2. **Universal Recorder Source Code:**
   - Universal Recorder itself is licensed under `GPL-3.0-or-later` (see `Cargo.toml`).
3. **Written Offer:**
   - Anyone who receives a binary distribution of Universal Recorder containing `bin/ffmpeg.exe` and `bin/ffprobe.exe` may obtain the corresponding machine-readable source code for the bundled FFmpeg build from the upstream repositories listed above or by requesting a copy from the distributor, valid for at least three years from the date of distribution.
