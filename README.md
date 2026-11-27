# FocusDim

An ultra-lightweight, zero-bloat Windows utility that dims everything on your screen except your active window.

Built in pure Rust + Win32 (`windows-sys`) as a single ~160 KB standalone executable with zero external runtime dependencies and ~0% idle CPU usage.

![License](https://img.shields.io/badge/license-MIT-blue.svg)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D4.svg)
![Language](https://img.shields.io/badge/built%20with-Rust-orange.svg)

![FocusDim Preview](assets/preview.png)

## Features

- **Shape-aware topmost cutout** — hugs Windows 11 rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE`), DPI scaling, and custom window regions (`GetWindowRgn`), while staying reliable across normal, UWP, and elevated apps
- **Native Windows 11 flyout** — automatically adapts to your Windows Light/Dark theme and system accent color with anti-aliased controls
- **Live opacity slider (`5%`–`90%`)** — drag, scroll, or press `←` / `→` to adjust dimming intensity in real time
- **Other Monitors Only mode** — keep your entire active monitor bright and dim only secondary/inactive monitors
- **Pin Windows (`Ctrl + Alt + P`)** — keep up to 8 chosen windows (e.g., PiP video, reference docs, music player) always bright even when switching focus
- **Dim Taskbar toggle** — choose whether the Windows taskbar stays bright or dims with the background
- **Start with Windows** & persistent settings in Registry (`HKCU\Software\FocusDim`)

## Controls & Shortcuts

| Action | How |
|---|---|
| Open controls & slider | **Left-click** or **Right-click** the system tray icon |
| Toggle dimming on/off | **`Ctrl + Alt + D`** or **Middle-click** the tray icon |
| Pin / unpin active window | **`Ctrl + Alt + P`** or **Pin Window** button in the flyout |
| Fine-tune opacity | Drag slider, scroll wheel, or **`←`** / **`→`** inside the flyout |

## Download

Grab the latest `focusdim.exe` (or `.zip`) from the [Releases](../../releases) page — no installer required.

## Build from Source

```powershell
cargo test
cargo build --release
```

The standalone binary will be created at `target/release/focusdim.exe`.

## How It Works

- Uses `SetWinEventHook` (no polling loop) with active-PID-scoped `EVENT_OBJECT_LOCATIONCHANGE` tracking so background animations and mouse movement wake nothing when idle.
- Renders a click-through `WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE` overlay spanning the virtual screen and punches exact cutouts (`SetWindowRgn`) for the active window, its owned popups/menus, pinned windows, and optionally the taskbar.
- Automatically hides on Desktop, Start Menu, Alt+Tab, Taskbar focus, and Windows 11 XAML Shell popups.

## License

[MIT](LICENSE)
