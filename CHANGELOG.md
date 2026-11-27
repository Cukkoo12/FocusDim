# Changelog

## v0.2.0

- **Other Monitors Only mode**: Keep all windows on the active monitor bright while dimming only secondary/inactive monitors.
- **Pin Windows (`Ctrl + Alt + P`)**: Pin/unpin up to 8 windows (e.g., PiP video, reference docs) so they stay bright across focus changes, with live count & **Clear** button in the flyout.
- **Shape-aware cutouts**: Support Windows 11 rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE`), per-monitor DPI scaling, and custom `GetWindowRgn` regions.
- **Windows 11 Shell popup filtering**: Cleanly ignore Windows 11 tray overflow (`TopLevelWindowForOverflowXamlIsland`) and XAML Island shell popups.
- **GitHub Actions CI & automated Releases**.

## v0.1.0

- Initial Rust + Win32 release (`windows-sys`).
- Topmost click-through cutout overlay with zero-polling `SetWinEventHook` tracking.
- Native Windows 11 Light/Dark + Accent-synced flyout with live `5%`–`90%` opacity slider.
- `Dim Taskbar` toggle, `Ctrl + Alt + D` global hotkey, and `Start with Windows` persistence.
