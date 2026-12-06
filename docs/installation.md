# Installation & Build Instructions

## Prerequisites

- **Rust** (stable toolchain, 1.80+)
- **Node.js** (20+) & `npm` (for building the frontend)

### Platform-Specific Build Dependencies

- **Windows 10/11**:
  - Microsoft Visual Studio C++ Build Tools
  - WebView2 Runtime (pre-installed on Windows 10/11)

- **Linux (Ubuntu/Debian example)**:
  ```bash
  sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libxdo-dev
  ```
  - Optional runtime tools for automatic paste simulation:
    - X11: `xdotool`
    - Wayland: `wtype`

- **macOS**:
  - Xcode Command Line Tools (`xcode-select --install`)
  - Grant **Accessibility** permission to ClipNext in System Settings for automatic `Cmd+V` paste simulation.

## Building from Source

```bash
npm --prefix ui-web install
npm --prefix ui-web run build
cargo build --release -p clipnext
```
