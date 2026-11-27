#![windows_subsystem = "windows"]

mod config;
mod flyout;
mod icon;
mod overlay;
mod tray;

use std::ptr::null_mut;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowW, GetMessageW, TranslateMessage, MSG,
};

use config::to_wide;
use tray::{init_tray_and_overlay, TRAY_CLASS_NAME};

fn main() {
    unsafe {
        // Ensure physical-pixel coordinates across mixed-DPI multi-monitor setups.
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // Prevent launching duplicate instances.
        let existing = FindWindowW(to_wide(TRAY_CLASS_NAME).as_ptr(), null_mut());
        if !existing.is_null() {
            return;
        }

        if init_tray_and_overlay().is_none() {
            return;
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
