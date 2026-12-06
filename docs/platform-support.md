# Platform Support Matrix

| Feature | Windows 10/11 (x64) | Linux (x64, X11/Wayland) | macOS (Apple Silicon / Intel) |
|---|---|---|---|
| SQLite local storage | Supported (`%LOCALAPPDATA%`) | Supported (`$XDG_DATA_HOME`) | Supported (`~/Library/Application Support`) |
| Auto-capture text, URL, code | Supported (`arboard`) | Supported (`arboard`) | Supported (`arboard`) |
| Auto-capture PNG images | Supported (`arboard`) | Supported (`arboard`) | Supported (`arboard`) |
| Search, Pin, Folders | Supported | Supported | Supported |
| Global toggle shortcut (`Ctrl/Cmd+Shift+V`) | Supported | X11 supported; Wayland depends on compositor | Supported |
| Native paste simulation (`Ctrl/Cmd+V`) | Supported (`SendInput`) | X11 (`xdotool`) / Wayland (`wtype`), else copy-only fallback | Supported (`osascript`), requires Accessibility permission |
| Verification status | Compiled & tested locally | Configured in CI (`ubuntu-latest`) — not tested locally | Configured in CI (`macos-latest`) — not tested locally |
