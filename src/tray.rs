use std::cell::RefCell;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassExW, HICON, IDC_ARROW, WM_CLOSE, WM_DESTROY, WM_HOTKEY,
    WM_LBUTTONUP, WM_MBUTTONUP, WM_RBUTTONUP, WM_USER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use crate::config::{is_autostart_enabled, set_autostart, to_wide, AppConfig};
use crate::flyout::{
    create_flyout, destroy_flyout, sync_flyout_state, toggle_flyout, FlyoutSnapshot,
};
use crate::icon::create_tray_icon;
use crate::overlay::OverlayController;

const WM_TRAY_ICON: u32 = WM_USER + 1;
const HOTKEY_TOGGLE_ID: i32 = 1;
const HOTKEY_PIN_ID: i32 = 2;
const TRAY_ICON_ID: u32 = 1;

struct TrayState {
    hwnd: HWND,
    flyout_hwnd: HWND,
    config: AppConfig,
    overlay: Option<OverlayController>,
    icon_active: HICON,
    icon_paused: HICON,
}

thread_local! {
    static STATE: RefCell<Option<TrayState>> = const { RefCell::new(None) };
}

pub const TRAY_CLASS_NAME: &str = "FocusDimTrayClass";

pub fn init_tray_and_overlay() -> Option<HWND> {
    unsafe {
        let hinstance = GetModuleHandleW(null_mut());
        let class_name = to_wide(TRAY_CLASS_NAME);

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            to_wide("FocusDim").as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );

        if hwnd.is_null() {
            return None;
        }

        let config = AppConfig::load();
        let overlay = OverlayController::create(
            hwnd,
            config.enabled,
            config.dim_taskbar,
            config.inactive_monitors_only,
            config.alpha(),
        );
        let initial_snap = FlyoutSnapshot {
            enabled: config.enabled,
            opacity: config.opacity_percent,
            inactive_monitors_only: config.inactive_monitors_only,
            dim_taskbar: config.dim_taskbar,
            autostart: is_autostart_enabled(),
            pinned_count: 0,
            current_pinned: false,
        };
        let flyout_hwnd = create_flyout(
            initial_snap,
            |pct| preview_opacity(pct),
            |pct| commit_opacity(pct),
            || toggle_enabled_from_flyout(),
            || toggle_monitors_from_flyout(),
            || toggle_dim_taskbar_from_flyout(),
            || toggle_autostart_from_flyout(),
            || toggle_pin_from_flyout(),
            || clear_pins_from_flyout(),
            move || {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            },
        );
        if let Some(ov) = &overlay {
            ov.set_flyout_hwnd(flyout_hwnd);
        }

        let icon_active = create_tray_icon(true);
        let icon_paused = create_tray_icon(false);

        RegisterHotKey(
            hwnd,
            HOTKEY_TOGGLE_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'D' as u32,
        );
        RegisterHotKey(
            hwnd,
            HOTKEY_PIN_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            'P' as u32,
        );

        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ICON_ID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        nid.hIcon = if config.enabled {
            icon_active
        } else {
            icon_paused
        };
        write_tooltip(&mut nid.szTip, &tooltip_text(&config));
        Shell_NotifyIconW(NIM_ADD, &nid);

        STATE.with(|s| {
            *s.borrow_mut() = Some(TrayState {
                hwnd,
                flyout_hwnd,
                config,
                overlay,
                icon_active,
                icon_paused,
            });
        });

        Some(hwnd)
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    match msg {
        WM_TRAY_ICON => {
            let event = (lparam & 0xFFFF) as u32;
            if event == WM_LBUTTONUP || event == WM_RBUTTONUP {
                toggle_flyout(current_snapshot());
            } else if event == WM_MBUTTONUP {
                toggle_enabled();
            }
            0
        }
        WM_HOTKEY => {
            let id = wparam as i32;
            if id == HOTKEY_TOGGLE_ID {
                toggle_enabled();
            } else if id == HOTKEY_PIN_ID {
                toggle_pin_from_hotkey();
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            cleanup_tray(hwnd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn current_snapshot() -> FlyoutSnapshot {
    STATE.with(|s| {
        s.borrow()
            .as_ref()
            .map(|st| {
                let (pinned_count, current_pinned) = st
                    .overlay
                    .as_ref()
                    .map(|ov| ov.pin_status())
                    .unwrap_or((0, false));
                FlyoutSnapshot {
                    enabled: st.config.enabled,
                    opacity: st.config.opacity_percent,
                    inactive_monitors_only: st.config.inactive_monitors_only,
                    dim_taskbar: st.config.dim_taskbar,
                    autostart: is_autostart_enabled(),
                    pinned_count,
                    current_pinned,
                }
            })
            .unwrap_or(FlyoutSnapshot {
                enabled: true,
                opacity: 40,
                inactive_monitors_only: false,
                dim_taskbar: false,
                autostart: false,
                pinned_count: 0,
                current_pinned: false,
            })
    })
}

fn toggle_enabled() {
    let updated = STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            state.config.enabled = !state.config.enabled;
            state.config.save();
            if let Some(overlay) = &state.overlay {
                overlay.set_enabled(state.config.enabled);
            }
            update_tray_icon(state);
            true
        } else {
            false
        }
    });
    if updated {
        sync_flyout_state(current_snapshot());
    }
}

fn toggle_pin_from_hotkey() {
    let changed = STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            if let Some(overlay) = &state.overlay {
                overlay.toggle_pin_current();
                return true;
            }
        }
        false
    });
    if changed {
        sync_flyout_state(current_snapshot());
    }
}

fn toggle_enabled_from_flyout() -> bool {
    STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            state.config.enabled = !state.config.enabled;
            state.config.save();
            if let Some(overlay) = &state.overlay {
                overlay.set_enabled(state.config.enabled);
            }
            update_tray_icon(state);
            state.config.enabled
        } else {
            true
        }
    })
}

fn toggle_monitors_from_flyout() -> bool {
    STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            state.config.inactive_monitors_only = !state.config.inactive_monitors_only;
            state.config.save();
            if let Some(overlay) = &state.overlay {
                overlay.set_inactive_monitors_only(state.config.inactive_monitors_only);
            }
            state.config.inactive_monitors_only
        } else {
            false
        }
    })
}

fn toggle_dim_taskbar_from_flyout() -> bool {
    STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            state.config.dim_taskbar = !state.config.dim_taskbar;
            state.config.save();
            if let Some(overlay) = &state.overlay {
                overlay.set_dim_taskbar(state.config.dim_taskbar);
            }
            state.config.dim_taskbar
        } else {
            false
        }
    })
}

fn toggle_autostart_from_flyout() -> bool {
    let next = !is_autostart_enabled();
    set_autostart(next);
    next
}

fn toggle_pin_from_flyout() -> (usize, bool) {
    STATE.with(|s| {
        s.borrow()
            .as_ref()
            .and_then(|st| st.overlay.as_ref().map(|ov| ov.toggle_pin_current()))
            .unwrap_or((0, false))
    })
}

fn clear_pins_from_flyout() {
    STATE.with(|s| {
        if let Some(st) = s.borrow().as_ref() {
            if let Some(ov) = &st.overlay {
                ov.clear_pins();
            }
        }
    });
}

fn preview_opacity(pct: u8) {
    STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            let was_disabled = !state.config.enabled;
            state.config.opacity_percent = pct.clamp(5, 90);
            state.config.enabled = true;
            if let Some(overlay) = &state.overlay {
                overlay.set_alpha(state.config.alpha());
                if was_disabled {
                    overlay.set_enabled(true);
                }
            }
            if was_disabled {
                update_tray_icon(state);
            }
        }
    });
}

fn commit_opacity(pct: u8) {
    STATE.with(|s| {
        if let Some(state) = s.borrow_mut().as_mut() {
            state.config.opacity_percent = pct.clamp(5, 90);
            state.config.enabled = true;
            state.config.save();
            if let Some(overlay) = &state.overlay {
                overlay.set_alpha(state.config.alpha());
                overlay.set_enabled(true);
            }
            update_tray_icon(state);
        }
    });
}

fn update_tray_icon(state: &TrayState) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = state.hwnd;
        nid.uID = TRAY_ICON_ID;
        nid.uFlags = NIF_ICON | NIF_TIP;
        nid.hIcon = if state.config.enabled {
            state.icon_active
        } else {
            state.icon_paused
        };
        write_tooltip(&mut nid.szTip, &tooltip_text(&state.config));
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

unsafe fn cleanup_tray(hwnd: HWND) {
    UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ID);
    UnregisterHotKey(hwnd, HOTKEY_PIN_ID);

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ICON_ID;
    Shell_NotifyIconW(NIM_DELETE, &nid);

    destroy_flyout();

    STATE.with(|s| {
        if let Some(mut state) = s.borrow_mut().take() {
            if !state.flyout_hwnd.is_null() {
                DestroyWindow(state.flyout_hwnd);
            }
            state.overlay.take();
            if !state.icon_active.is_null() {
                DestroyIcon(state.icon_active);
            }
            if !state.icon_paused.is_null() {
                DestroyIcon(state.icon_paused);
            }
        }
    });
}

fn tooltip_text(cfg: &AppConfig) -> String {
    if cfg.enabled {
        format!("FocusDim — Active ({}%)\nClick for menu • Ctrl+Alt+D", cfg.opacity_percent)
    } else {
        "FocusDim — Paused\nClick for menu • Ctrl+Alt+D".to_string()
    }
}

fn write_tooltip(dst: &mut [u16; 128], text: &str) {
    let encoded: Vec<u16> = text.encode_utf16().collect();
    let len = encoded.len().min(dst.len() - 1);
    dst[..len].copy_from_slice(&encoded[..len]);
    dst[len] = 0;
}
