use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint,
    SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
    DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, HDC, HFONT, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_LEFT,
    VK_RIGHT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClientRect, GetCursorPos, IsWindowVisible, LoadCursorW,
    RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowPos, ShowWindow, HCURSOR, HTCLIENT,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, SWP_SHOWWINDOW, SW_HIDE, WA_INACTIVE, WM_ACTIVATE,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_PAINT, WM_SETCURSOR, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::config::{is_packaged_msix, is_windows_dark_mode, to_wide, windows_accent_rgb};

const WM_MOUSELEAVE: u32 = 0x02A3;
const FLYOUT_W_DIP: i32 = 320;
const FLYOUT_H_DIP: i32 = 294;
const MIN_OPACITY: u8 = 5;
const MAX_OPACITY: u8 = 90;

static LAST_DISMISS_TICK: AtomicU64 = AtomicU64::new(0);

const fn to_wide_const<const N: usize>(s: &[u8]) -> [u16; N] {
    assert!(s.len() < N);
    let mut out = [0u16; N];
    let mut i = 0;
    while i < s.len() {
        out[i] = s[i] as u16;
        i += 1;
    }
    out
}

const TXT_TITLE: [u16; 9] = to_wide_const(b"FocusDim");
const TXT_EXIT: [u16; 5] = to_wide_const(b"Exit");
const TXT_ROW_ENABLE: [u16; 28] = to_wide_const(b"Focus Dimming  (Ctrl+Alt+D)");
const TXT_ROW_MONITORS: [u16; 20] = to_wide_const(b"Other Monitors Only");
const TXT_ROW_TASKBAR: [u16; 12] = to_wide_const(b"Dim Taskbar");
const TXT_ROW_AUTOSTART: [u16; 19] = to_wide_const(b"Start with Windows");
const TXT_ROW_AUTOSTART_MSIX: [u16; 27] = to_wide_const(b"Startup Apps  (Settings)");
const TXT_PIN_CURRENT: [u16; 25] = to_wide_const(b"Pin Window  (Ctrl+Alt+P)");
const TXT_UNPIN_CURRENT: [u16; 27] = to_wide_const(b"Unpin Window  (Ctrl+Alt+P)");
const TXT_NONE_PINNED: [u16; 9] = to_wide_const(b"0 pinned");
const TXT_SEGOE_UI: [u16; 9] = to_wide_const(b"Segoe UI");

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    None,
    Slider,
    ToggleEnabled,
    ToggleMonitors,
    ToggleTaskbar,
    ToggleAutostart,
    PinBtn,
    ClearPinsBtn,
    QuitBtn,
}

#[derive(Clone, Copy)]
pub struct FlyoutSnapshot {
    pub enabled: bool,
    pub opacity: u8,
    pub inactive_monitors_only: bool,
    pub dim_taskbar: bool,
    pub autostart: bool,
    pub pinned_count: usize,
    pub current_pinned: bool,
}

struct PaintCache {
    w: i32,
    h: i32,
    dpi: i32,
    mem_dc: HDC,
    dib: *mut c_void,
    bits: *mut u32,
    old_bmp: HGDIOBJ,
    font_title: HFONT,
    font_body: HFONT,
    font_pct: HFONT,
    font_small: HFONT,
}

impl PaintCache {
    unsafe fn ensure(
        slot: &mut Option<Self>,
        hdc: HDC,
        w: i32,
        h: i32,
        dpi: i32,
    ) -> Option<&mut Self> {
        let rebuild = match slot.as_ref() {
            Some(c) => c.w != w || c.h != h || c.dpi != dpi,
            None => true,
        };
        if rebuild {
            *slot = None;
            let mem_dc = CreateCompatibleDC(hdc);
            if mem_dc.is_null() {
                return None;
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [std::mem::zeroed(); 1],
            };
            let mut bits: *mut c_void = null_mut();
            let dib = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if dib.is_null() || bits.is_null() {
                DeleteDC(mem_dc);
                return None;
            }
            let old_bmp = SelectObject(mem_dc, dib);
            *slot = Some(Self {
                w,
                h,
                dpi,
                mem_dc,
                dib,
                bits: bits as *mut u32,
                old_bmp,
                font_title: make_font(scale(15, dpi), 600),
                font_body: make_font(scale(13, dpi), 400),
                font_pct: make_font(scale(13, dpi), 600),
                font_small: make_font(scale(12, dpi), 400),
            });
        }
        slot.as_mut()
    }
}

impl Drop for PaintCache {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() {
                if !self.old_bmp.is_null() {
                    SelectObject(self.mem_dc, self.old_bmp);
                }
                if !self.dib.is_null() {
                    DeleteObject(self.dib);
                }
                DeleteDC(self.mem_dc);
            }
            for f in [
                self.font_title,
                self.font_body,
                self.font_pct,
                self.font_small,
            ] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}

struct FlyoutState {
    hwnd: HWND,
    dpi: i32,
    snap: FlyoutSnapshot,
    palette: ThemePalette,
    paint_cache: Option<PaintCache>,
    cursor_arrow: HCURSOR,
    cursor_hand: HCURSOR,
    dragging: bool,
    hover: HoverTarget,
    tracking_leave: bool,
    on_preview: Box<dyn FnMut(u8)>,
    on_commit: Box<dyn FnMut(u8)>,
    on_toggle_enabled: Box<dyn FnMut() -> bool>,
    on_toggle_monitors: Box<dyn FnMut() -> bool>,
    on_toggle_taskbar: Box<dyn FnMut() -> bool>,
    on_toggle_autostart: Box<dyn FnMut() -> bool>,
    on_toggle_pin: Box<dyn FnMut() -> (usize, bool)>,
    on_clear_pins: Box<dyn FnMut()>,
    on_quit: Box<dyn FnMut()>,
}

thread_local! {
    static FLYOUT: RefCell<Option<FlyoutState>> = const { RefCell::new(None) };
}

pub fn create_flyout(
    initial: FlyoutSnapshot,
    on_preview: impl FnMut(u8) + 'static,
    on_commit: impl FnMut(u8) + 'static,
    on_toggle_enabled: impl FnMut() -> bool + 'static,
    on_toggle_monitors: impl FnMut() -> bool + 'static,
    on_toggle_taskbar: impl FnMut() -> bool + 'static,
    on_toggle_autostart: impl FnMut() -> bool + 'static,
    on_toggle_pin: impl FnMut() -> (usize, bool) + 'static,
    on_clear_pins: impl FnMut() + 'static,
    on_quit: impl FnMut() + 'static,
) -> HWND {
    unsafe {
        let hinstance = GetModuleHandleW(null_mut());
        let class_name = to_wide("FocusDimFlyoutClass");
        let cursor_arrow = LoadCursorW(null_mut(), IDC_ARROW);
        let cursor_hand = LoadCursorW(null_mut(), IDC_HAND);

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(flyout_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: cursor_arrow,
            hbrBackground: null_mut(),
            lpszMenuName: null_mut(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            TXT_TITLE.as_ptr(),
            WS_POPUP,
            0,
            0,
            FLYOUT_W_DIP,
            FLYOUT_H_DIP,
            null_mut(),
            null_mut(),
            hinstance,
            null_mut(),
        );

        if !hwnd.is_null() {
            let dark = is_windows_dark_mode();
            apply_dwm_frame(hwnd, dark);

            let dpi = query_dpi(hwnd);
            FLYOUT.with(|f| {
                *f.borrow_mut() = Some(FlyoutState {
                    hwnd,
                    dpi,
                    snap: FlyoutSnapshot {
                        opacity: initial.opacity.clamp(MIN_OPACITY, MAX_OPACITY),
                        ..initial
                    },
                    palette: ThemePalette::from_mode(dark),
                    paint_cache: None,
                    cursor_arrow,
                    cursor_hand,
                    dragging: false,
                    hover: HoverTarget::None,
                    tracking_leave: false,
                    on_preview: Box::new(on_preview),
                    on_commit: Box::new(on_commit),
                    on_toggle_enabled: Box::new(on_toggle_enabled),
                    on_toggle_monitors: Box::new(on_toggle_monitors),
                    on_toggle_taskbar: Box::new(on_toggle_taskbar),
                    on_toggle_autostart: Box::new(on_toggle_autostart),
                    on_toggle_pin: Box::new(on_toggle_pin),
                    on_clear_pins: Box::new(on_clear_pins),
                    on_quit: Box::new(on_quit),
                });
            });
        }

        hwnd
    }
}

unsafe fn apply_dwm_frame(hwnd: HWND, dark_mode: bool) {
    let corner_pref = DWMWCP_ROUND as u32;
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        &corner_pref as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );
    let dark_val: i32 = if dark_mode { 1 } else { 0 };
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &dark_val as *const i32 as *const c_void,
        std::mem::size_of::<i32>() as u32,
    );
    let border_bgr: u32 = if dark_mode { 0x00_3E3E3E } else { 0x00_DCDCDC };
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR as u32,
        &border_bgr as *const u32 as *const c_void,
        std::mem::size_of::<u32>() as u32,
    );
}

pub fn toggle_flyout(snap: FlyoutSnapshot) {
    FLYOUT.with(|f| {
        if let Some(st) = f.borrow_mut().as_mut() {
            unsafe {
                if IsWindowVisible(st.hwnd) != 0 {
                    ShowWindow(st.hwnd, SW_HIDE);
                    return;
                }
                let now = GetTickCount64();
                let dismissed = LAST_DISMISS_TICK.load(Ordering::Relaxed);
                if now.saturating_sub(dismissed) < 250 {
                    return;
                }
            }

            st.snap = FlyoutSnapshot {
                opacity: snap.opacity.clamp(MIN_OPACITY, MAX_OPACITY),
                ..snap
            };
            st.dragging = false;
            st.hover = HoverTarget::None;

            unsafe {
                let dark = is_windows_dark_mode();
                st.palette = ThemePalette::from_mode(dark);
                apply_dwm_frame(st.hwnd, dark);

                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);

                let dpi = query_dpi(st.hwnd);
                st.dpi = dpi;
                let w = scale(FLYOUT_W_DIP, dpi);
                let h = scale(FLYOUT_H_DIP, dpi);
                let margin = scale(12, dpi);

                let work = monitor_work_area(pt);
                let x = (pt.x - w / 2)
                    .clamp(work.left + margin, (work.right - w - margin).max(work.left));
                let y = (work.bottom - h - margin)
                    .clamp(work.top + margin, (work.bottom - h - margin).max(work.top));

                SetWindowPos(st.hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
                SetForegroundWindow(st.hwnd);
                InvalidateRect(st.hwnd, null_mut(), 0);
            }
        }
    });
}

pub fn sync_flyout_state(snap: FlyoutSnapshot) {
    FLYOUT.with(|f| {
        if let Some(st) = f.borrow_mut().as_mut() {
            st.snap = FlyoutSnapshot {
                opacity: snap.opacity.clamp(MIN_OPACITY, MAX_OPACITY),
                ..snap
            };
            unsafe {
                if IsWindowVisible(st.hwnd) != 0 {
                    InvalidateRect(st.hwnd, null_mut(), 0);
                }
            }
        }
    });
}

pub fn destroy_flyout() {
    FLYOUT.with(|f| {
        f.borrow_mut().take();
    });
}

#[inline]
fn scale(dip: i32, dpi: i32) -> i32 {
    (dip * dpi) / 96
}

unsafe fn query_dpi(hwnd: HWND) -> i32 {
    let d = GetDpiForWindow(hwnd) as i32;
    if d > 0 {
        d
    } else {
        96
    }
}

unsafe fn monitor_work_area(pt: POINT) -> RECT {
    let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if !hmon.is_null() && GetMonitorInfoW(hmon, &mut mi) != 0 {
        mi.rcWork
    } else {
        RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }
}

struct Layout {
    header_rect: RECT,
    quit_rect: RECT,
    slider_card: RECT,
    track_rect: RECT,
    thumb_radius: i32,
    row_enabled: RECT,
    row_monitors: RECT,
    row_taskbar: RECT,
    row_autostart: RECT,
    pin_rect: RECT,
    clear_pins_rect: RECT,
    switch_w: i32,
    switch_h: i32,
}

fn compute_layout(w: i32, dpi: i32) -> Layout {
    let pad = scale(14, dpi);
    let s = |d| scale(d, dpi);

    let header_rect = RECT {
        left: pad,
        top: s(10),
        right: w - pad,
        bottom: s(36),
    };
    let quit_rect = RECT {
        left: w - pad - s(46),
        top: s(11),
        right: w - pad,
        bottom: s(33),
    };

    let slider_card = RECT {
        left: pad,
        top: s(42),
        right: w - pad,
        bottom: s(94),
    };
    let track_y = s(66);
    let track_h = s(4);
    let track_rect = RECT {
        left: slider_card.left + s(40),
        top: track_y,
        right: slider_card.right - s(48),
        bottom: track_y + track_h,
    };

    let row_h = s(34);
    let gap = s(2);
    let r1_top = s(102);
    let row_enabled = RECT {
        left: pad,
        top: r1_top,
        right: w - pad,
        bottom: r1_top + row_h,
    };
    let row_monitors = RECT {
        left: pad,
        top: r1_top + row_h + gap,
        right: w - pad,
        bottom: r1_top + row_h * 2 + gap,
    };
    let row_taskbar = RECT {
        left: pad,
        top: r1_top + (row_h + gap) * 2,
        right: w - pad,
        bottom: r1_top + (row_h + gap) * 2 + row_h,
    };
    let row_autostart = RECT {
        left: pad,
        top: r1_top + (row_h + gap) * 3,
        right: w - pad,
        bottom: r1_top + (row_h + gap) * 3 + row_h,
    };

    let footer_top = s(252);
    let footer_bottom = s(282);
    let clear_pins_rect = RECT {
        left: w - pad - s(76),
        top: footer_top,
        right: w - pad,
        bottom: footer_bottom,
    };
    let pin_rect = RECT {
        left: pad,
        top: footer_top,
        right: clear_pins_rect.left - s(8),
        bottom: footer_bottom,
    };

    Layout {
        header_rect,
        quit_rect,
        slider_card,
        track_rect,
        thumb_radius: s(9),
        row_enabled,
        row_monitors,
        row_taskbar,
        row_autostart,
        pin_rect,
        clear_pins_rect,
        switch_w: s(40),
        switch_h: s(20),
    }
}

fn opacity_from_x(x: i32, track: &RECT) -> u8 {
    let span = (track.right - track.left).max(1);
    let clamped = (x - track.left).clamp(0, span);
    let pct = MIN_OPACITY as i32
        + ((clamped as f32 / span as f32) * (MAX_OPACITY - MIN_OPACITY) as f32).round() as i32;
    (pct as u8).clamp(MIN_OPACITY, MAX_OPACITY)
}

fn x_from_opacity(opacity: u8, track: &RECT) -> i32 {
    let span = (track.right - track.left).max(1);
    let frac = (opacity.clamp(MIN_OPACITY, MAX_OPACITY) - MIN_OPACITY) as f32
        / (MAX_OPACITY - MIN_OPACITY) as f32;
    track.left + (frac * span as f32).round() as i32
}

#[inline]
fn point_in_rect(x: i32, y: i32, r: &RECT) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn hit_test(x: i32, y: i32, layout: &Layout, dpi: i32, pinned_count: usize) -> HoverTarget {
    let slop = scale(12, dpi);
    let slider_hit = RECT {
        left: layout.track_rect.left - slop,
        top: layout.track_rect.top - slop,
        right: layout.track_rect.right + slop,
        bottom: layout.track_rect.bottom + slop,
    };
    if point_in_rect(x, y, &slider_hit) {
        HoverTarget::Slider
    } else if point_in_rect(x, y, &layout.quit_rect) {
        HoverTarget::QuitBtn
    } else if point_in_rect(x, y, &layout.row_enabled) {
        HoverTarget::ToggleEnabled
    } else if point_in_rect(x, y, &layout.row_monitors) {
        HoverTarget::ToggleMonitors
    } else if point_in_rect(x, y, &layout.row_taskbar) {
        HoverTarget::ToggleTaskbar
    } else if point_in_rect(x, y, &layout.row_autostart) {
        HoverTarget::ToggleAutostart
    } else if point_in_rect(x, y, &layout.pin_rect) {
        HoverTarget::PinBtn
    } else if pinned_count > 0 && point_in_rect(x, y, &layout.clear_pins_rect) {
        HoverTarget::ClearPinsBtn
    } else {
        HoverTarget::None
    }
}

unsafe extern "system" fn flyout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            let hit = (lparam & 0xFFFF) as u16 as i32;
            if hit == HTCLIENT as i32 {
                let cursor = FLYOUT.with(|f| {
                    f.borrow().as_ref().map(|st| {
                        if st.hover != HoverTarget::None || st.dragging {
                            st.cursor_hand
                        } else {
                            st.cursor_arrow
                        }
                    })
                });
                if let Some(c) = cursor {
                    SetCursor(c);
                }
                1
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) as u32 == WA_INACTIVE {
                FLYOUT.with(|f| {
                    if let Some(st) = f.borrow_mut().as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            ReleaseCapture();
                            let op = st.snap.opacity;
                            (st.on_commit)(op);
                        }
                        st.hover = HoverTarget::None;
                        st.tracking_leave = false;
                    }
                });
                LAST_DISMISS_TICK.store(GetTickCount64(), Ordering::Relaxed);
                ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

            let mut client: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut client);

            let mut should_quit = false;
            FLYOUT.with(|f| {
                if let Some(st) = f.borrow_mut().as_mut() {
                    let layout = compute_layout(client.right, st.dpi);
                    match hit_test(x, y, &layout, st.dpi, st.snap.pinned_count) {
                        HoverTarget::Slider => {
                            st.dragging = true;
                            SetCapture(hwnd);
                            let pct = opacity_from_x(x, &layout.track_rect);
                            st.snap.opacity = pct;
                            st.snap.enabled = true;
                            (st.on_preview)(pct);
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                        HoverTarget::ToggleEnabled => {
                            st.snap.enabled = (st.on_toggle_enabled)();
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                        HoverTarget::ToggleMonitors => {
                            st.snap.inactive_monitors_only = (st.on_toggle_monitors)();
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                        HoverTarget::ToggleTaskbar => {
                            st.snap.dim_taskbar = (st.on_toggle_taskbar)();
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                        HoverTarget::ToggleAutostart => {
                            st.snap.autostart = (st.on_toggle_autostart)();
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                        HoverTarget::PinBtn => {
                            let (count, cur_pinned) = (st.on_toggle_pin)();
                            st.snap.pinned_count = count;
                            st.snap.current_pinned = cur_pinned;
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                        HoverTarget::ClearPinsBtn => {
                            (st.on_clear_pins)();
                            st.snap.pinned_count = 0;
                            st.snap.current_pinned = false;
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                        HoverTarget::QuitBtn => {
                            should_quit = true;
                        }
                        HoverTarget::None => {}
                    }
                }
            });
            if should_quit {
                ShowWindow(hwnd, SW_HIDE);
                FLYOUT.with(|f| {
                    if let Some(st) = f.borrow_mut().as_mut() {
                        (st.on_quit)();
                    }
                });
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let mut client: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut client);

            FLYOUT.with(|f| {
                if let Some(st) = f.borrow_mut().as_mut() {
                    if !st.tracking_leave {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        if TrackMouseEvent(&mut tme) != 0 {
                            st.tracking_leave = true;
                        }
                    }

                    let layout = compute_layout(client.right, st.dpi);
                    if st.dragging {
                        let pct = opacity_from_x(x, &layout.track_rect);
                        if pct != st.snap.opacity {
                            st.snap.opacity = pct;
                            (st.on_preview)(pct);
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                    } else {
                        let next_hover = hit_test(x, y, &layout, st.dpi, st.snap.pinned_count);
                        if next_hover != st.hover {
                            st.hover = next_hover;
                            SetCursor(if next_hover != HoverTarget::None {
                                st.cursor_hand
                            } else {
                                st.cursor_arrow
                            });
                            InvalidateRect(hwnd, null_mut(), 0);
                        }
                    }
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            FLYOUT.with(|f| {
                if let Some(st) = f.borrow_mut().as_mut() {
                    st.tracking_leave = false;
                    if !st.dragging && st.hover != HoverTarget::None {
                        st.hover = HoverTarget::None;
                        InvalidateRect(hwnd, null_mut(), 0);
                    }
                }
            });
            0
        }
        WM_LBUTTONUP => {
            FLYOUT.with(|f| {
                if let Some(st) = f.borrow_mut().as_mut() {
                    if st.dragging {
                        st.dragging = false;
                        ReleaseCapture();
                        let pct = st.snap.opacity;
                        (st.on_commit)(pct);
                        InvalidateRect(hwnd, null_mut(), 0);
                    }
                }
            });
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            let step: i32 = if delta > 0 { 3 } else { -3 };
            adjust_opacity_by(hwnd, step);
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_ESCAPE {
                ShowWindow(hwnd, SW_HIDE);
            } else if vk == VK_LEFT {
                adjust_opacity_by(hwnd, -2);
            } else if vk == VK_RIGHT {
                adjust_opacity_by(hwnd, 2);
            }
            0
        }
        WM_PAINT => {
            paint_flyout(hwnd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn adjust_opacity_by(hwnd: HWND, delta: i32) {
    FLYOUT.with(|f| {
        if let Some(st) = f.borrow_mut().as_mut() {
            let next =
                (st.snap.opacity as i32 + delta).clamp(MIN_OPACITY as i32, MAX_OPACITY as i32) as u8;
            if next != st.snap.opacity || !st.snap.enabled {
                st.snap.opacity = next;
                st.snap.enabled = true;
                (st.on_commit)(next);
                InvalidateRect(hwnd, null_mut(), 0);
            }
        }
    });
}

#[derive(Clone, Copy)]
struct Rgba(u8, u8, u8, u8);

impl Rgba {
    #[inline]
    fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b, 255)
    }

    #[inline]
    fn pack_opaque(self) -> u32 {
        0xFF_000000 | ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | (self.2 as u32)
    }

    #[inline]
    fn colorref(self) -> u32 {
        (self.0 as u32) | ((self.1 as u32) << 8) | ((self.2 as u32) << 16)
    }
}

struct Canvas<'a> {
    w: i32,
    h: i32,
    pixels: &'a mut [u32],
}

impl<'a> Canvas<'a> {
    #[inline]
    fn clear(&mut self, c: Rgba) {
        self.pixels.fill(c.pack_opaque());
    }

    #[inline]
    fn blend_pixel(&mut self, x: i32, y: i32, c: Rgba, cov: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || cov <= 0.0 {
            return;
        }
        let idx = (y * self.w + x) as usize;
        if cov >= 1.0 && c.3 == 255 {
            self.pixels[idx] = c.pack_opaque();
            return;
        }
        let a = (cov.clamp(0.0, 1.0) * (c.3 as f32 * (1.0 / 255.0))).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let dst = self.pixels[idx];
        let dr = ((dst >> 16) & 0xFF) as f32;
        let dg = ((dst >> 8) & 0xFF) as f32;
        let db = (dst & 0xFF) as f32;

        let inv = 1.0 - a;
        let rr = (c.0 as f32 * a + dr * inv).round() as u32;
        let rg = (c.1 as f32 * a + dg * inv).round() as u32;
        let rb = (c.2 as f32 * a + db * inv).round() as u32;
        self.pixels[idx] = 0xFF_000000 | (rr << 16) | (rg << 8) | rb;
    }

    fn fill_rounded_rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, c: Rgba) {
        let hw = (x1 - x0) * 0.5;
        let hh = (y1 - y0) * 0.5;
        let rad = r.min(hw).min(hh).max(0.0);
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let bx = (hw - rad).max(0.0);
        let by = (hh - rad).max(0.0);
        let opaque = c.pack_opaque();

        let min_x = (x0.floor() as i32 - 1).max(0);
        let max_x = (x1.ceil() as i32 + 1).min(self.w - 1);
        let min_y = (y0.floor() as i32 - 1).max(0);
        let max_y = (y1.ceil() as i32 + 1).min(self.h - 1);

        for py in min_y..=max_y {
            let dy = (py as f32 + 0.5 - cy).abs() - by;
            let row_off = (py * self.w) as usize;
            for px in min_x..=max_x {
                let dx = (px as f32 + 0.5 - cx).abs() - bx;
                let dist = if dx > 0.0 && dy > 0.0 {
                    dx.hypot(dy) - rad
                } else {
                    dx.max(dy) - rad
                };
                if dist <= -0.5 {
                    self.pixels[row_off + px as usize] = opaque;
                } else if dist < 0.5 {
                    self.blend_pixel(px, py, c, 0.5 - dist);
                }
            }
        }
    }

    fn stroke_rounded_rect(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        r: f32,
        thickness: f32,
        c: Rgba,
    ) {
        let hw = (x1 - x0) * 0.5;
        let hh = (y1 - y0) * 0.5;
        let rad = r.min(hw).min(hh).max(0.0);
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        let bx = (hw - rad).max(0.0);
        let by = (hh - rad).max(0.0);
        let half_t = thickness * 0.5;

        let min_x = (x0.floor() as i32 - 2).max(0);
        let max_x = (x1.ceil() as i32 + 2).min(self.w - 1);
        let min_y = (y0.floor() as i32 - 2).max(0);
        let max_y = (y1.ceil() as i32 + 2).min(self.h - 1);

        for py in min_y..=max_y {
            let dy = (py as f32 + 0.5 - cy).abs() - by;
            for px in min_x..=max_x {
                let dx = (px as f32 + 0.5 - cx).abs() - bx;
                let signed = if dx > 0.0 && dy > 0.0 {
                    dx.hypot(dy) - rad
                } else {
                    dx.max(dy) - rad
                };
                let dist = signed.abs() - half_t;
                if dist < 0.5 {
                    self.blend_pixel(px, py, c, (0.5 - dist).clamp(0.0, 1.0));
                }
            }
        }
    }

    fn fill_circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        let min_x = ((cx - r).floor() as i32 - 1).max(0);
        let max_x = ((cx + r).ceil() as i32 + 1).min(self.w - 1);
        let min_y = ((cy - r).floor() as i32 - 1).max(0);
        let max_y = ((cy + r).ceil() as i32 + 1).min(self.h - 1);
        let opaque = c.pack_opaque();

        for py in min_y..=max_y {
            let dy = py as f32 + 0.5 - cy;
            let row_off = (py * self.w) as usize;
            for px in min_x..=max_x {
                let dx = px as f32 + 0.5 - cx;
                let dist = dx.hypot(dy) - r;
                if dist <= -0.5 {
                    self.pixels[row_off + px as usize] = opaque;
                } else if dist < 0.5 {
                    self.blend_pixel(px, py, c, 0.5 - dist);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ThemePalette {
    bg: Rgba,
    card_bg: Rgba,
    card_border: Rgba,
    hover_bg: Rgba,
    text_primary: Rgba,
    text_secondary: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    track_bg: Rgba,
    thumb_outer: Rgba,
    thumb_border: Rgba,
    switch_off_border: Rgba,
    switch_off_knob: Rgba,
}

impl ThemePalette {
    fn from_mode(dark: bool) -> Self {
        let (ar, ag, ab) = windows_accent_rgb(dark);
        let accent = Rgba::rgb(ar, ag, ab);
        let accent_lum = 0.299 * ar as f32 + 0.587 * ag as f32 + 0.114 * ab as f32;
        let on_accent = if accent_lum > 140.0 {
            Rgba::rgb(16, 16, 16)
        } else {
            Rgba::rgb(255, 255, 255)
        };

        if dark {
            Self {
                bg: Rgba::rgb(32, 32, 32),
                card_bg: Rgba::rgb(43, 43, 43),
                card_border: Rgba::rgb(56, 56, 56),
                hover_bg: Rgba::rgb(53, 53, 53),
                text_primary: Rgba::rgb(255, 255, 255),
                text_secondary: Rgba::rgb(180, 180, 180),
                accent,
                on_accent,
                track_bg: Rgba::rgb(154, 154, 154),
                thumb_outer: Rgba::rgb(69, 69, 69),
                thumb_border: Rgba::rgb(92, 92, 92),
                switch_off_border: Rgba::rgb(158, 158, 158),
                switch_off_knob: Rgba::rgb(208, 208, 208),
            }
        } else {
            Self {
                bg: Rgba::rgb(243, 243, 243),
                card_bg: Rgba::rgb(255, 255, 255),
                card_border: Rgba::rgb(229, 229, 229),
                hover_bg: Rgba::rgb(234, 234, 234),
                text_primary: Rgba::rgb(26, 26, 26),
                text_secondary: Rgba::rgb(96, 96, 96),
                accent,
                on_accent,
                track_bg: Rgba::rgb(138, 138, 138),
                thumb_outer: Rgba::rgb(255, 255, 255),
                thumb_border: Rgba::rgb(204, 204, 204),
                switch_off_border: Rgba::rgb(118, 118, 118),
                switch_off_knob: Rgba::rgb(96, 96, 96),
            }
        }
    }
}

fn format_pct_wide(pct: u8, buf: &mut [u16; 5]) -> usize {
    if pct >= 10 {
        buf[0] = (b'0' + pct / 10) as u16;
        buf[1] = (b'0' + pct % 10) as u16;
        buf[2] = b'%' as u16;
        buf[3] = 0;
        3
    } else {
        buf[0] = (b'0' + pct) as u16;
        buf[1] = b'%' as u16;
        buf[2] = 0;
        2
    }
}

fn format_clear_pins_wide(count: usize, buf: &mut [u16; 12]) -> usize {
    let prefix = b"Clear (";
    for (i, &b) in prefix.iter().enumerate() {
        buf[i] = b as u16;
    }
    let digit = ((count.min(9) as u8) + b'0') as u16;
    buf[7] = digit;
    buf[8] = b')' as u16;
    buf[9] = 0;
    9
}

unsafe fn paint_flyout(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);

    FLYOUT.with(|f| {
        let mut borrow = f.borrow_mut();
        let Some(st) = borrow.as_mut() else {
            EndPaint(hwnd, &mut ps);
            return;
        };

        let dpi = st.dpi;
        let snap = st.snap;
        let hover = st.hover;
        let dragging = st.dragging;
        let pal = st.palette;

        let Some(cache) = PaintCache::ensure(&mut st.paint_cache, hdc, w, h, dpi) else {
            EndPaint(hwnd, &mut ps);
            return;
        };

        let pixel_slice = std::slice::from_raw_parts_mut(cache.bits, (w * h) as usize);
        let layout = compute_layout(w, dpi);
        let s = |d| scale(d, dpi) as f32;

        {
            let mut canvas = Canvas {
                w,
                h,
                pixels: pixel_slice,
            };
            canvas.clear(pal.bg);

            if hover == HoverTarget::QuitBtn {
                canvas.fill_rounded_rect(
                    layout.quit_rect.left as f32,
                    layout.quit_rect.top as f32,
                    layout.quit_rect.right as f32,
                    layout.quit_rect.bottom as f32,
                    s(4),
                    pal.hover_bg,
                );
            }

            let sc = &layout.slider_card;
            canvas.fill_rounded_rect(
                sc.left as f32,
                sc.top as f32,
                sc.right as f32,
                sc.bottom as f32,
                s(6),
                pal.card_bg,
            );
            canvas.stroke_rounded_rect(
                sc.left as f32,
                sc.top as f32,
                sc.right as f32,
                sc.bottom as f32,
                s(6),
                1.0,
                pal.card_border,
            );

            let icon_cx = (sc.left + scale(21, dpi)) as f32;
            let icon_cy = ((sc.top + sc.bottom) / 2) as f32;
            canvas.fill_circle(icon_cx, icon_cy, s(4), pal.text_primary);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let rx = icon_cx + ang.cos() * s(7);
                let ry = icon_cy + ang.sin() * s(7);
                canvas.fill_circle(rx, ry, s(1).max(1.0), pal.text_secondary);
            }

            let tr = &layout.track_rect;
            let tr_r = ((tr.bottom - tr.top) as f32) * 0.5;
            canvas.fill_rounded_rect(
                tr.left as f32,
                tr.top as f32,
                tr.right as f32,
                tr.bottom as f32,
                tr_r,
                pal.track_bg,
            );

            let thumb_x = x_from_opacity(snap.opacity, tr) as f32;
            let fill_color = if snap.enabled {
                pal.accent
            } else {
                pal.text_secondary
            };
            canvas.fill_rounded_rect(
                tr.left as f32,
                tr.top as f32,
                thumb_x.max(tr.left as f32 + tr_r * 2.0),
                tr.bottom as f32,
                tr_r,
                fill_color,
            );

            let thumb_cy = ((tr.top + tr.bottom) as f32) * 0.5;
            let outer_r = layout.thumb_radius as f32;
            canvas.fill_circle(thumb_x, thumb_cy, outer_r, pal.thumb_border);
            canvas.fill_circle(thumb_x, thumb_cy, (outer_r - 1.0).max(2.0), pal.thumb_outer);
            let inner_r = if dragging {
                s(4)
            } else if hover == HoverTarget::Slider {
                s(6)
            } else {
                s(5)
            };
            canvas.fill_circle(thumb_x, thumb_cy, inner_r.min(outer_r - 2.0), fill_color);

            let rows = [
                (HoverTarget::ToggleEnabled, layout.row_enabled, snap.enabled),
                (
                    HoverTarget::ToggleMonitors,
                    layout.row_monitors,
                    snap.inactive_monitors_only,
                ),
                (HoverTarget::ToggleTaskbar, layout.row_taskbar, snap.dim_taskbar),
                (HoverTarget::ToggleAutostart, layout.row_autostart, snap.autostart),
            ];

            for (target, r, is_on) in rows {
                if hover == target {
                    canvas.fill_rounded_rect(
                        r.left as f32,
                        r.top as f32,
                        r.right as f32,
                        r.bottom as f32,
                        s(5),
                        pal.hover_bg,
                    );
                }

                let sw_x1 = (r.right - scale(8, dpi)) as f32;
                let sw_x0 = sw_x1 - layout.switch_w as f32;
                let sw_cy = ((r.top + r.bottom) as f32) * 0.5;
                let sw_y0 = sw_cy - (layout.switch_h as f32) * 0.5;
                let sw_y1 = sw_cy + (layout.switch_h as f32) * 0.5;
                let sw_r = (layout.switch_h as f32) * 0.5;

                if is_on {
                    canvas.fill_rounded_rect(sw_x0, sw_y0, sw_x1, sw_y1, sw_r, pal.accent);
                    let knob_r = if hover == target { s(7) } else { s(6) };
                    canvas.fill_circle(sw_x1 - sw_r, sw_cy, knob_r, pal.on_accent);
                } else {
                    canvas.stroke_rounded_rect(
                        sw_x0,
                        sw_y0,
                        sw_x1,
                        sw_y1,
                        sw_r,
                        1.5,
                        pal.switch_off_border,
                    );
                    let knob_r = if hover == target { s(7) } else { s(6) };
                    canvas.fill_circle(sw_x0 + sw_r, sw_cy, knob_r, pal.switch_off_knob);
                }
            }

            // Footer pin button & clear button
            let pr = &layout.pin_rect;
            let pin_bg = if snap.current_pinned {
                pal.accent
            } else if hover == HoverTarget::PinBtn {
                pal.hover_bg
            } else {
                pal.card_bg
            };
            canvas.fill_rounded_rect(
                pr.left as f32,
                pr.top as f32,
                pr.right as f32,
                pr.bottom as f32,
                s(5),
                pin_bg,
            );
            if !snap.current_pinned {
                canvas.stroke_rounded_rect(
                    pr.left as f32,
                    pr.top as f32,
                    pr.right as f32,
                    pr.bottom as f32,
                    s(5),
                    1.0,
                    pal.card_border,
                );
            }

            if snap.pinned_count > 0 {
                let cr = &layout.clear_pins_rect;
                let clear_bg = if hover == HoverTarget::ClearPinsBtn {
                    pal.hover_bg
                } else {
                    pal.card_bg
                };
                canvas.fill_rounded_rect(
                    cr.left as f32,
                    cr.top as f32,
                    cr.right as f32,
                    cr.bottom as f32,
                    s(5),
                    clear_bg,
                );
                canvas.stroke_rounded_rect(
                    cr.left as f32,
                    cr.top as f32,
                    cr.right as f32,
                    cr.bottom as f32,
                    s(5),
                    1.0,
                    pal.card_border,
                );
            }
        }

        let mem_dc = cache.mem_dc;
        SetBkMode(mem_dc, TRANSPARENT as i32);

        let old_font = SelectObject(mem_dc, cache.font_title);
        SetTextColor(mem_dc, pal.text_primary.colorref());
        let mut title_rc = layout.header_rect;
        DrawTextW(
            mem_dc,
            TXT_TITLE.as_ptr(),
            -1,
            &mut title_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        SelectObject(mem_dc, cache.font_small);
        SetTextColor(
            mem_dc,
            if hover == HoverTarget::QuitBtn {
                pal.text_primary.colorref()
            } else {
                pal.text_secondary.colorref()
            },
        );
        let mut quit_rc = layout.quit_rect;
        DrawTextW(
            mem_dc,
            TXT_EXIT.as_ptr(),
            -1,
            &mut quit_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        SelectObject(mem_dc, cache.font_pct);
        SetTextColor(mem_dc, pal.text_primary.colorref());
        let mut pct_rc = RECT {
            left: layout.track_rect.right + scale(4, dpi),
            top: layout.slider_card.top,
            right: layout.slider_card.right - scale(10, dpi),
            bottom: layout.slider_card.bottom,
        };
        let mut pct_buf = [0u16; 5];
        let pct_len = format_pct_wide(snap.opacity, &mut pct_buf);
        DrawTextW(
            mem_dc,
            pct_buf.as_ptr(),
            pct_len as i32,
            &mut pct_rc,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );

        SelectObject(mem_dc, cache.font_body);
        SetTextColor(mem_dc, pal.text_primary.colorref());
        let text_pad = scale(10, dpi);
        let autostart_label: &[u16] = if is_packaged_msix() {
            &TXT_ROW_AUTOSTART_MSIX
        } else {
            &TXT_ROW_AUTOSTART
        };
        let labels: [(RECT, &[u16]); 4] = [
            (layout.row_enabled, &TXT_ROW_ENABLE),
            (layout.row_monitors, &TXT_ROW_MONITORS),
            (layout.row_taskbar, &TXT_ROW_TASKBAR),
            (layout.row_autostart, autostart_label),
        ];
        for (r, label) in labels {
            let mut lr = RECT {
                left: r.left + text_pad,
                top: r.top,
                right: r.right - layout.switch_w - scale(16, dpi),
                bottom: r.bottom,
            };
            DrawTextW(
                mem_dc,
                label.as_ptr(),
                -1,
                &mut lr,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // Pin button text + Clear / count text
        SelectObject(mem_dc, cache.font_small);
        SetTextColor(
            mem_dc,
            if snap.current_pinned {
                pal.on_accent.colorref()
            } else {
                pal.text_primary.colorref()
            },
        );
        let mut pin_rc = layout.pin_rect;
        let pin_ptr = if snap.current_pinned {
            TXT_UNPIN_CURRENT.as_ptr()
        } else {
            TXT_PIN_CURRENT.as_ptr()
        };
        DrawTextW(
            mem_dc,
            pin_ptr,
            -1,
            &mut pin_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let mut clear_rc = layout.clear_pins_rect;
        if snap.pinned_count > 0 {
            SetTextColor(mem_dc, pal.text_primary.colorref());
            let mut clr_buf = [0u16; 12];
            let clr_len = format_clear_pins_wide(snap.pinned_count, &mut clr_buf);
            DrawTextW(
                mem_dc,
                clr_buf.as_ptr(),
                clr_len as i32,
                &mut clear_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        } else {
            SetTextColor(mem_dc, pal.text_secondary.colorref());
            DrawTextW(
                mem_dc,
                TXT_NONE_PINNED.as_ptr(),
                -1,
                &mut clear_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        SelectObject(mem_dc, old_font);
        BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
        EndPaint(hwnd, &ps);
    });
}

unsafe fn make_font(height: i32, weight: i32) -> HFONT {
    CreateFontW(
        -height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_SWISS) as u32,
        TXT_SEGOE_UI.as_ptr(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slider_math_bounds_and_roundtrip() {
        let track = RECT {
            left: 20,
            top: 70,
            right: 260,
            bottom: 74,
        };
        assert_eq!(opacity_from_x(0, &track), MIN_OPACITY);
        assert_eq!(opacity_from_x(20, &track), MIN_OPACITY);
        assert_eq!(opacity_from_x(260, &track), MAX_OPACITY);
        assert_eq!(opacity_from_x(400, &track), MAX_OPACITY);

        for pct in [5u8, 25, 40, 65, 90] {
            let x = x_from_opacity(pct, &track);
            assert_eq!(opacity_from_x(x, &track), pct);
        }
    }

    #[test]
    fn test_pct_formatting_zero_alloc() {
        let mut buf = [0u16; 5];
        assert_eq!(format_pct_wide(5, &mut buf), 2);
        assert_eq!(&buf[..2], &[b'5' as u16, b'%' as u16]);
        assert_eq!(format_pct_wide(40, &mut buf), 3);
        assert_eq!(&buf[..3], &[b'4' as u16, b'0' as u16, b'%' as u16]);
    }
}
