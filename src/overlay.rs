use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, TRUE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
};
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    GetMonitorInfoW, GetWindowRgn, MonitorFromWindow, OffsetRgn, SetWindowRgn, HBRUSH, HRGN,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, RGN_AND, RGN_DIFF,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, FindWindowW,
    GetAncestor, GetClassNameW, GetForegroundWindow, GetSystemMetrics, GetWindow, GetWindowLongW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    LoadCursorW, RegisterClassExW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
    CHILDID_SELF, CS_HREDRAW, CS_VREDRAW, EVENT_OBJECT_FOCUS, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_SYSTEM_CAPTUREEND, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MENUPOPUPEND,
    EVENT_SYSTEM_MENUPOPUPSTART, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MOVESIZEEND,
    EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_SWITCHEND, GA_ROOT, GWL_STYLE, GW_OWNER,
    HTTRANSPARENT, HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, OBJID_WINDOW, SM_CXVIRTUALSCREEN,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_DISPLAYCHANGE, WM_NCHITTEST, WNDCLASSEXW, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
};

use crate::config::to_wide;

const MAX_CUTOUT_RECTS: usize = 24;
const MAX_PINNED_WINDOWS: usize = 8;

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

const CLS_SHELL_TRAY: [u16; 14] = to_wide_const(b"Shell_TrayWnd");
const CLS_SHELL_SEC_TRAY: [u16; 23] = to_wide_const(b"Shell_SecondaryTrayWnd");

static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static FLYOUT_HWND: AtomicIsize = AtomicIsize::new(0);
static LAST_FG_HWND: AtomicIsize = AtomicIsize::new(0);
static PREVIEW_HWND: AtomicIsize = AtomicIsize::new(0);
static IS_ENABLED: AtomicIsize = AtomicIsize::new(1);
static DIM_TASKBAR: AtomicIsize = AtomicIsize::new(0);
static INACTIVE_MONITORS_ONLY: AtomicIsize = AtomicIsize::new(0);
static LOC_HOOK: AtomicIsize = AtomicIsize::new(0);
static LOC_HOOK_PID: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy)]
struct CutoutShape {
    hwnd: isize,
    rect: RECT,
    ellipse: i32,
    use_window_rgn: bool,
}

impl CutoutShape {
    const fn zero() -> Self {
        Self {
            hwnd: 0,
            rect: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            ellipse: 0,
            use_window_rgn: false,
        }
    }
}

#[derive(Clone, Copy)]
struct CutoutCache {
    visible: bool,
    last_fg: isize,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    count: usize,
    shapes: [CutoutShape; MAX_CUTOUT_RECTS],
}

impl CutoutCache {
    const fn empty() -> Self {
        Self {
            visible: false,
            last_fg: 0,
            vx: 0,
            vy: 0,
            vw: 0,
            vh: 0,
            count: 0,
            shapes: [CutoutShape::zero(); MAX_CUTOUT_RECTS],
        }
    }
}

thread_local! {
    static CACHE: RefCell<CutoutCache> = const { RefCell::new(CutoutCache::empty()) };
    static PINNED: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

pub struct OverlayController {
    hwnd: HWND,
    hooks: Vec<HWINEVENTHOOK>,
}

impl OverlayController {
    pub fn create(
        tray_hwnd: HWND,
        enabled: bool,
        dim_taskbar: bool,
        inactive_monitors_only: bool,
        alpha: u8,
    ) -> Option<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(null_mut());
            let class_name = to_wide("FocusDimOverlayClass");
            let black_brush: HBRUSH = CreateSolidBrush(0x00_000000);

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(overlay_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: black_brush,
                lpszMenuName: null_mut(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);

            let (vx, vy, vw, vh) = query_virtual_screen_rect();
            CACHE.with(|c| {
                let mut cache = c.borrow_mut();
                cache.vx = vx;
                cache.vy = vy;
                cache.vw = vw;
                cache.vh = vh;
            });

            let ex_style = WS_EX_TOPMOST
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE;

            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                null_mut(),
                WS_POPUP,
                vx,
                vy,
                vw,
                vh,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );

            if hwnd.is_null() {
                return None;
            }

            SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);

            OVERLAY_HWND.store(hwnd as isize, Ordering::SeqCst);
            TRAY_HWND.store(tray_hwnd as isize, Ordering::SeqCst);
            IS_ENABLED.store(if enabled { 1 } else { 0 }, Ordering::SeqCst);
            DIM_TASKBAR.store(if dim_taskbar { 1 } else { 0 }, Ordering::SeqCst);
            INACTIVE_MONITORS_ONLY.store(if inactive_monitors_only { 1 } else { 0 }, Ordering::SeqCst);

            let hook_events = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_SYSTEM_SWITCHEND, EVENT_SYSTEM_SWITCHEND),
                (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
                (EVENT_SYSTEM_CAPTUREEND, EVENT_SYSTEM_CAPTUREEND),
                (EVENT_SYSTEM_MENUPOPUPSTART, EVENT_SYSTEM_MENUPOPUPEND),
                (EVENT_OBJECT_FOCUS, EVENT_OBJECT_FOCUS),
            ];

            let mut hooks = Vec::with_capacity(hook_events.len());
            for (min_ev, max_ev) in hook_events {
                let h = SetWinEventHook(
                    min_ev,
                    max_ev,
                    null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if !h.is_null() {
                    hooks.push(h);
                }
            }

            let ctrl = Self { hwnd, hooks };
            ctrl.refresh();
            Some(ctrl)
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        IS_ENABLED.store(if enabled { 1 } else { 0 }, Ordering::SeqCst);
        self.refresh();
    }

    pub fn set_dim_taskbar(&self, dim_taskbar: bool) {
        DIM_TASKBAR.store(if dim_taskbar { 1 } else { 0 }, Ordering::SeqCst);
        self.refresh();
    }

    pub fn set_inactive_monitors_only(&self, inactive_only: bool) {
        INACTIVE_MONITORS_ONLY.store(if inactive_only { 1 } else { 0 }, Ordering::SeqCst);
        self.refresh();
    }

    pub fn toggle_pin_current(&self) -> (usize, bool) {
        unsafe {
            let candidate = resolve_pinnable_target();
            if candidate.is_null() {
                return self.pin_status();
            }
            let id = candidate as isize;
            let status = PINNED.with(|p| {
                let mut list = p.borrow_mut();
                list.retain(|&h| IsWindow(h as HWND) != 0);
                if let Some(pos) = list.iter().position(|&h| h == id) {
                    list.remove(pos);
                    (list.len(), false)
                } else {
                    if list.len() >= MAX_PINNED_WINDOWS {
                        list.remove(0);
                    }
                    list.push(id);
                    (list.len(), true)
                }
            });
            self.refresh();
            status
        }
    }

    pub fn clear_pins(&self) {
        PINNED.with(|p| p.borrow_mut().clear());
        self.refresh();
    }

    pub fn pin_status(&self) -> (usize, bool) {
        unsafe {
            let target = resolve_pinnable_target() as isize;
            PINNED.with(|p| {
                let mut list = p.borrow_mut();
                list.retain(|&h| IsWindow(h as HWND) != 0);
                let is_pinned = target != 0 && list.contains(&target);
                (list.len(), is_pinned)
            })
        }
    }

    pub fn set_alpha(&self, alpha: u8) {
        unsafe {
            SetLayeredWindowAttributes(self.hwnd, 0, alpha, LWA_ALPHA);
        }
    }

    pub fn set_flyout_hwnd(&self, flyout_hwnd: HWND) {
        FLYOUT_HWND.store(flyout_hwnd as isize, Ordering::SeqCst);
    }

    pub fn refresh(&self) {
        update_overlay_cutout();
    }
}

impl Drop for OverlayController {
    fn drop(&mut self) {
        unsafe {
            for h in self.hooks.drain(..) {
                UnhookWinEvent(h);
            }
            clear_location_hook();
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
            OVERLAY_HWND.store(0, Ordering::SeqCst);
            FLYOUT_HWND.store(0, Ordering::SeqCst);
            LAST_FG_HWND.store(0, Ordering::SeqCst);
            PREVIEW_HWND.store(0, Ordering::SeqCst);
            PINNED.with(|p| p.borrow_mut().clear());
        }
    }
}

unsafe fn resolve_pinnable_target() -> HWND {
    let fg = effective_foreground();
    let overlay = OVERLAY_HWND.load(Ordering::Relaxed) as HWND;
    let tray = TRAY_HWND.load(Ordering::Relaxed) as HWND;
    let flyout = FLYOUT_HWND.load(Ordering::Relaxed) as HWND;

    let candidate = if fg.is_null() || fg == flyout || fg == tray || fg == overlay {
        PREVIEW_HWND.load(Ordering::Relaxed) as HWND
    } else {
        fg
    };

    if candidate.is_null()
        || candidate == overlay
        || candidate == tray
        || candidate == flyout
        || IsWindow(candidate) == 0
        || IsWindowVisible(candidate) == 0
    {
        return null_mut();
    }

    let mut cls_buf = [0u16; 64];
    let cls_len = window_class_buf(candidate, &mut cls_buf);
    if is_desktop_or_shell_popup(&cls_buf[..cls_len]) {
        return null_mut();
    }
    candidate
}

unsafe fn clear_location_hook() {
    let old = LOC_HOOK.swap(0, Ordering::SeqCst) as HWINEVENTHOOK;
    if !old.is_null() {
        UnhookWinEvent(old);
    }
    LOC_HOOK_PID.store(0, Ordering::SeqCst);
}

unsafe fn sync_location_hook(fg: HWND) {
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(fg, &mut pid);
    if pid == 0 {
        clear_location_hook();
        return;
    }
    let prev_pid = LOC_HOOK_PID.load(Ordering::Relaxed) as u32;
    if pid == prev_pid && LOC_HOOK.load(Ordering::Relaxed) != 0 {
        return;
    }
    clear_location_hook();
    let h = SetWinEventHook(
        EVENT_OBJECT_LOCATIONCHANGE,
        EVENT_OBJECT_LOCATIONCHANGE,
        null_mut(),
        Some(win_event_proc),
        pid,
        0,
        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
    );
    if !h.is_null() {
        LOC_HOOK.store(h as isize, Ordering::SeqCst);
        LOC_HOOK_PID.store(pid as isize, Ordering::SeqCst);
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if event == EVENT_OBJECT_LOCATIONCHANGE {
        let last_fg = LAST_FG_HWND.load(Ordering::Relaxed) as HWND;
        if id_object != OBJID_WINDOW || id_child != CHILDID_SELF as i32 || hwnd != last_fg {
            return;
        }
    } else if event == EVENT_OBJECT_FOCUS {
        let fg = effective_foreground();
        let last_fg = LAST_FG_HWND.load(Ordering::Relaxed) as HWND;
        if fg == last_fg {
            return;
        }
    }

    update_overlay_cutout();
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    if msg == WM_DISPLAYCHANGE {
        let (vx, vy, vw, vh) = query_virtual_screen_rect();
        CACHE.with(|c| {
            let mut cache = c.borrow_mut();
            cache.vx = vx;
            cache.vy = vy;
            cache.vw = vw;
            cache.vh = vh;
            cache.count = 0; // force region rebuild on display change
        });
        SetWindowPos(hwnd, HWND_TOPMOST, vx, vy, vw, vh, SWP_NOACTIVATE);
        update_overlay_cutout();
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn query_virtual_screen_rect() -> (i32, i32, i32, i32) {
    (
        GetSystemMetrics(SM_XVIRTUALSCREEN),
        GetSystemMetrics(SM_YVIRTUALSCREEN),
        GetSystemMetrics(SM_CXVIRTUALSCREEN),
        GetSystemMetrics(SM_CYVIRTUALSCREEN),
    )
}

unsafe fn effective_foreground() -> HWND {
    let fg = GetForegroundWindow();
    if fg.is_null() {
        return null_mut();
    }
    let root = GetAncestor(fg, GA_ROOT);
    if !root.is_null() {
        root
    } else {
        fg
    }
}

unsafe fn hide_overlay(overlay: HWND) {
    let should_hide = CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        if !cache.visible {
            return false;
        }
        cache.visible = false;
        cache.last_fg = 0;
        cache.count = 0;
        true
    });
    if should_hide {
        ShowWindow(overlay, SW_HIDE);
    }
}

fn shapes_equal(a: &[CutoutShape], b: &[CutoutShape]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).all(|(x, y)| {
        !x.use_window_rgn
            && !y.use_window_rgn
            && x.hwnd == y.hwnd
            && x.ellipse == y.ellipse
            && x.rect.left == y.rect.left
            && x.rect.top == y.rect.top
            && x.rect.right == y.rect.right
            && x.rect.bottom == y.rect.bottom
    })
}

fn update_overlay_cutout() {
    let overlay = OVERLAY_HWND.load(Ordering::Relaxed) as HWND;
    if overlay.is_null() {
        return;
    }

    unsafe {
        if IS_ENABLED.load(Ordering::Relaxed) == 0 {
            hide_overlay(overlay);
            return;
        }

        let fg = effective_foreground();
        let tray = TRAY_HWND.load(Ordering::Relaxed) as HWND;
        let flyout = FLYOUT_HWND.load(Ordering::Relaxed) as HWND;

        if fg.is_null()
            || fg == overlay
            || fg == tray
            || IsWindow(fg) == 0
            || IsWindowVisible(fg) == 0
            || IsIconic(fg) != 0
            || is_cloaked(fg)
        {
            if fg == tray {
                hide_overlay(overlay);
            }
            return;
        }

        let mut list = CutoutList::new();
        let (vx, vy, vw, vh) = CACHE.with(|c| {
            let cache = c.borrow();
            (cache.vx, cache.vy, cache.vw, cache.vh)
        });

        if !flyout.is_null() && fg == flyout {
            LAST_FG_HWND.store(fg as isize, Ordering::Relaxed);
            let Some(fly_shape) = measure_window_shape(flyout) else {
                return;
            };
            list.push(fly_shape);

            let prev = PREVIEW_HWND.load(Ordering::Relaxed) as HWND;
            let prev_valid = !prev.is_null()
                && IsWindow(prev) != 0
                && IsWindowVisible(prev) != 0
                && IsIconic(prev) == 0
                && !is_cloaked(prev);

            if prev_valid {
                if INACTIVE_MONITORS_ONLY.load(Ordering::Relaxed) != 0 {
                    if let Some(mon_rc) = monitor_rect_for_window(prev) {
                        list.push(CutoutShape {
                            hwnd: prev as isize,
                            rect: mon_rc,
                            ellipse: 0,
                            use_window_rgn: false,
                        });
                    }
                } else if let Some(prev_shape) = measure_window_shape(prev) {
                    list.push(prev_shape);
                }
            }

            collect_pinned_windows(&mut list, prev);

            if DIM_TASKBAR.load(Ordering::Relaxed) == 0 {
                collect_taskbars(&mut list);
            }
            apply_cutout_list(overlay, fg, vx, vy, vw, vh, &list);
            return;
        }

        let mut cls_buf = [0u16; 64];
        let cls_len = window_class_buf(fg, &mut cls_buf);
        let cls = &cls_buf[..cls_len];

        if is_desktop_or_shell_popup(cls) {
            LAST_FG_HWND.store(0, Ordering::Relaxed);
            clear_location_hook();
            if eq_utf16(cls, b"Progman") || eq_utf16(cls, b"WorkerW") {
                PREVIEW_HWND.store(0, Ordering::Relaxed);
            }
            hide_overlay(overlay);
            return;
        }

        let Some(fg_shape) = measure_window_shape(fg) else {
            return;
        };

        LAST_FG_HWND.store(fg as isize, Ordering::Relaxed);
        PREVIEW_HWND.store(fg as isize, Ordering::Relaxed);
        sync_location_hook(fg);

        if INACTIVE_MONITORS_ONLY.load(Ordering::Relaxed) != 0 {
            if let Some(mon_rc) = monitor_rect_for_window(fg) {
                list.push(CutoutShape {
                    hwnd: fg as isize,
                    rect: mon_rc,
                    ellipse: 0,
                    use_window_rgn: false,
                });
            } else {
                list.push(fg_shape);
            }
        } else {
            list.push(fg_shape);

            let mut ctx = PopupEnumCtx {
                overlay,
                fg,
                list: &mut list,
            };
            EnumWindows(
                Some(collect_owned_or_menu_popups),
                &mut ctx as *mut PopupEnumCtx as LPARAM,
            );
        }

        collect_pinned_windows(&mut list, fg);

        if DIM_TASKBAR.load(Ordering::Relaxed) == 0 {
            collect_taskbars(&mut list);
        }

        apply_cutout_list(overlay, fg, vx, vy, vw, vh, &list);
    }
}

unsafe fn apply_cutout_list(
    overlay: HWND,
    fg: HWND,
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    list: &CutoutList,
) {
    let fg_id = fg as isize;
    let (need_show_or_zorder, need_rgn) = CACHE.with(|c| {
        let cache = c.borrow();
        let same_rgn = cache.visible && shapes_equal(&cache.shapes[..cache.count], list.slice());
        let same_fg = cache.visible && cache.last_fg == fg_id;
        (!same_fg, !same_rgn)
    });

    if !need_show_or_zorder && !need_rgn {
        return;
    }

    if need_rgn {
        let full_rgn = CreateRectRgn(0, 0, vw, vh);
        if full_rgn.is_null() {
            return;
        }
        for shape in list.slice() {
            subtract_window_shape(full_rgn, *shape, vx, vy);
        }
        if SetWindowRgn(overlay, full_rgn, TRUE) == 0 {
            DeleteObject(full_rgn);
        }
    }

    if need_show_or_zorder {
        SetWindowPos(
            overlay,
            HWND_TOPMOST,
            vx,
            vy,
            vw,
            vh,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        ShowWindow(overlay, SW_SHOWNOACTIVATE);
    }

    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        cache.visible = true;
        cache.last_fg = fg_id;
        cache.count = list.len;
        cache.shapes[..list.len].copy_from_slice(list.slice());
    });
}

struct CutoutList {
    shapes: [CutoutShape; MAX_CUTOUT_RECTS],
    len: usize,
}

impl CutoutList {
    fn new() -> Self {
        Self {
            shapes: [CutoutShape::zero(); MAX_CUTOUT_RECTS],
            len: 0,
        }
    }

    fn push(&mut self, s: CutoutShape) {
        if self.len < MAX_CUTOUT_RECTS {
            self.shapes[self.len] = s;
            self.len += 1;
        }
    }

    fn slice(&self) -> &[CutoutShape] {
        &self.shapes[..self.len]
    }
}

struct PopupEnumCtx<'a> {
    overlay: HWND,
    fg: HWND,
    list: &'a mut CutoutList,
}

unsafe extern "system" fn collect_owned_or_menu_popups(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam as *mut PopupEnumCtx);
    if hwnd == ctx.fg {
        return 0; // Stop once we reach the foreground window in Z-order.
    }
    if hwnd == ctx.overlay || IsWindowVisible(hwnd) == 0 {
        return 1;
    }

    // Fast owner/class checks before paying for DWM cloaked check.
    let is_owned = GetWindow(hwnd, GW_OWNER) == ctx.fg;
    let is_popup_menu = if !is_owned {
        is_transient_popup_class(hwnd)
    } else {
        false
    };

    if (is_owned || is_popup_menu) && !is_cloaked(hwnd) {
        if let Some(shape) = measure_window_shape(hwnd) {
            ctx.list.push(shape);
        }
    }
    1
}

unsafe fn collect_pinned_windows(list: &mut CutoutList, exclude: HWND) {
    PINNED.with(|p| {
        let mut pinned = p.borrow_mut();
        pinned.retain(|&h| IsWindow(h as HWND) != 0);
        for &raw in pinned.iter() {
            let hwnd = raw as HWND;
            if hwnd == exclude
                || IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || is_cloaked(hwnd)
            {
                continue;
            }
            if let Some(shape) = measure_window_shape(hwnd) {
                list.push(shape);
            }
        }
    });
}

unsafe fn monitor_rect_for_window(hwnd: HWND) -> Option<RECT> {
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if hmon.is_null() {
        return None;
    }
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) == 0 {
        return None;
    }
    Some(mi.rcMonitor)
}

unsafe fn collect_taskbars(list: &mut CutoutList) {
    let primary = FindWindowW(CLS_SHELL_TRAY.as_ptr(), null_mut());
    if !primary.is_null() && IsWindowVisible(primary) != 0 {
        let mut rc: RECT = std::mem::zeroed();
        if GetWindowRect(primary, &mut rc) != 0 && rc.right > rc.left && rc.bottom > rc.top {
            list.push(CutoutShape {
                hwnd: primary as isize,
                rect: rc,
                ellipse: 0,
                use_window_rgn: false,
            });
        }
    }

    let mut sec = FindWindowExW(null_mut(), null_mut(), CLS_SHELL_SEC_TRAY.as_ptr(), null_mut());
    while !sec.is_null() {
        if IsWindowVisible(sec) != 0 {
            let mut rc: RECT = std::mem::zeroed();
            if GetWindowRect(sec, &mut rc) != 0 && rc.right > rc.left && rc.bottom > rc.top {
                list.push(CutoutShape {
                    hwnd: sec as isize,
                    rect: rc,
                    ellipse: 0,
                    use_window_rgn: false,
                });
            }
        }
        sec = FindWindowExW(null_mut(), sec, CLS_SHELL_SEC_TRAY.as_ptr(), null_mut());
    }
}

unsafe fn measure_window_shape(hwnd: HWND) -> Option<CutoutShape> {
    // Check if the window defines a custom non-rectangular region via SetWindowRgn.
    let probe_rgn = CreateRectRgn(0, 0, 0, 0);
    let has_custom_rgn = if !probe_rgn.is_null() {
        let kind = GetWindowRgn(hwnd, probe_rgn);
        DeleteObject(probe_rgn);
        kind > 1 // SIMPLEREGION (2) or COMPLEXREGION (3)
    } else {
        false
    };

    if has_custom_rgn {
        let mut win_rc: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut win_rc) != 0
            && win_rc.right > win_rc.left
            && win_rc.bottom > win_rc.top
        {
            return Some(CutoutShape {
                hwnd: hwnd as isize,
                rect: win_rc,
                ellipse: 0,
                use_window_rgn: true,
            });
        }
    }

    let rect = visible_window_rect(hwnd)?;
    let ellipse = window_corner_ellipse(hwnd, &rect);
    Some(CutoutShape {
        hwnd: hwnd as isize,
        rect,
        ellipse,
        use_window_rgn: false,
    })
}

unsafe fn window_corner_ellipse(hwnd: HWND, rect: &RECT) -> i32 {
    if IsZoomed(hwnd) != 0 || is_fullscreen_on_monitor(hwnd, rect) {
        return 0;
    }

    let mut pref: u32 = 0;
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        &mut pref as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    );

    let dip_radius = if hr == 0 {
        if pref == DWMWCP_DONOTROUND as u32 {
            0
        } else if pref == DWMWCP_ROUNDSMALL as u32 {
            4
        } else if pref == DWMWCP_ROUND as u32 {
            8
        } else {
            // DWMWCP_DEFAULT: Windows 11 rounds bordered/captioned top-level windows with 8 DIP.
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            if (style & (WS_CAPTION | WS_THICKFRAME)) != 0 {
                8
            } else {
                0
            }
        }
    } else {
        0
    };

    if dip_radius == 0 {
        return 0;
    }

    let dpi = GetDpiForWindow(hwnd) as i32;
    let scale_dpi = if dpi > 0 { dpi } else { 96 };
    let px_radius = (dip_radius * scale_dpi) / 96;
    px_radius * 2
}

unsafe fn is_fullscreen_on_monitor(hwnd: HWND, rect: &RECT) -> bool {
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if hmon.is_null() {
        return false;
    }
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) == 0 {
        return false;
    }
    rect.left <= mi.rcMonitor.left
        && rect.top <= mi.rcMonitor.top
        && rect.right >= mi.rcMonitor.right
        && rect.bottom >= mi.rcMonitor.bottom
}

unsafe fn subtract_window_shape(target: HRGN, shape: CutoutShape, vx: i32, vy: i32) {
    if shape.use_window_rgn && shape.hwnd != 0 {
        let hwnd = shape.hwnd as HWND;
        let custom = CreateRectRgn(0, 0, 0, 0);
        if !custom.is_null() {
            let kind = GetWindowRgn(hwnd, custom);
            if kind > 1 {
                // Clip custom region against actual DWM visible bounds if available, then offset.
                OffsetRgn(custom, shape.rect.left - vx, shape.rect.top - vy);
                if let Some(vis_rc) = visible_window_rect(hwnd) {
                    let vis_rgn = CreateRectRgn(
                        vis_rc.left - vx,
                        vis_rc.top - vy,
                        vis_rc.right - vx,
                        vis_rc.bottom - vy,
                    );
                    if !vis_rgn.is_null() {
                        CombineRgn(custom, custom, vis_rgn, RGN_AND);
                        DeleteObject(vis_rgn);
                    }
                }
                CombineRgn(target, target, custom, RGN_DIFF);
                DeleteObject(custom);
                return;
            }
            DeleteObject(custom);
        }
    }

    let l = shape.rect.left - vx;
    let t = shape.rect.top - vy;
    let r = shape.rect.right - vx;
    let b = shape.rect.bottom - vy;

    let hole = if shape.ellipse > 0 {
        CreateRoundRectRgn(l, t, r + 1, b + 1, shape.ellipse + 1, shape.ellipse + 1)
    } else {
        CreateRectRgn(l, t, r, b)
    };
    if !hole.is_null() {
        CombineRgn(target, target, hole, RGN_DIFF);
        DeleteObject(hole);
    }
}

unsafe fn visible_window_rect(hwnd: HWND) -> Option<RECT> {
    let mut rect: RECT = std::mem::zeroed();
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS as u32,
        &mut rect as *mut RECT as *mut c_void,
        std::mem::size_of::<RECT>() as u32,
    );
    if hr != 0 && GetWindowRect(hwnd, &mut rect) == 0 {
        return None;
    }
    if rect.right <= rect.left || rect.bottom <= rect.top {
        return None;
    }
    Some(rect)
}

unsafe fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED as u32,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    );
    hr == 0 && cloaked != 0
}

unsafe fn window_class_buf(hwnd: HWND, buf: &mut [u16; 64]) -> usize {
    let len = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if len <= 0 {
        0
    } else {
        len as usize
    }
}

#[inline]
fn eq_utf16(slice: &[u16], ascii: &[u8]) -> bool {
    slice.len() == ascii.len()
        && slice.iter().zip(ascii.iter()).all(|(&a, &b)| a == b as u16)
}

#[inline]
fn starts_with_utf16(slice: &[u16], prefix: &[u8]) -> bool {
    slice.len() >= prefix.len()
        && slice[..prefix.len()]
            .iter()
            .zip(prefix.iter())
            .all(|(&a, &b)| a == b as u16)
}

#[inline]
fn ends_with_utf16(slice: &[u16], suffix: &[u8]) -> bool {
    slice.len() >= suffix.len()
        && slice[slice.len() - suffix.len()..]
            .iter()
            .zip(suffix.iter())
            .all(|(&a, &b)| a == b as u16)
}

unsafe fn is_transient_popup_class(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let len = window_class_buf(hwnd, &mut buf);
    let cls = &buf[..len];
    eq_utf16(cls, b"#32768")
        || eq_utf16(cls, b"ComboLBox")
        || eq_utf16(cls, b"tooltips_class32")
        || eq_utf16(cls, b"Xaml_WindowedPopupClass")
}

fn is_desktop_or_shell_popup(cls: &[u16]) -> bool {
    starts_with_utf16(cls, b"Shell_")
        || ends_with_utf16(cls, b"XamlIsland")
        || eq_utf16(cls, b"Progman")
        || eq_utf16(cls, b"WorkerW")
        || eq_utf16(cls, b"Windows.UI.Core.CoreWindow")
        || eq_utf16(cls, b"NotifyIconOverflowWindow")
        || eq_utf16(cls, b"TopLevelWindowForOverflowXamlIsland")
        || eq_utf16(cls, b"ControlCenterWindow")
        || eq_utf16(cls, b"TaskListThumbnailWnd")
        || eq_utf16(cls, b"MultitaskingViewFrame")
        || eq_utf16(cls, b"XamlExplorerHostIslandWindow")
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, PtInRegion};

    #[test]
    fn test_round_rect_rgn_exact_edges_and_corners() {
        unsafe {
            // Test a 100x100 rect at (10, 10)..(110, 110) with 8px radius (16px ellipse)
            let rgn = CreateRoundRectRgn(10, 10, 111, 111, 17, 17);
            // Corner pixel (10, 10) must be OUTSIDE the rounded region (dimmed)
            assert_eq!(PtInRegion(rgn, 10, 10), 0);
            // Mid-top edge (60, 10) and mid-left (10, 60) must be INSIDE
            assert_ne!(PtInRegion(rgn, 60, 10), 0);
            assert_ne!(PtInRegion(rgn, 10, 60), 0);
            // Bottom-right mid edges (60, 109) and (109, 60) must be INSIDE
            assert_ne!(PtInRegion(rgn, 60, 109), 0);
            assert_ne!(PtInRegion(rgn, 109, 60), 0);
            // (110, 60) must be OUTSIDE
            assert_eq!(PtInRegion(rgn, 110, 60), 0);
            DeleteObject(rgn);
        }
    }

    #[test]
    fn test_cutout_region_excludes_foreground_window() {
        unsafe {
            let rgn = CreateRectRgn(0, 0, 1920, 1080);
            let fg_shape = CutoutShape {
                hwnd: 0,
                rect: RECT {
                    left: 200,
                    top: 150,
                    right: 1000,
                    bottom: 800,
                },
                ellipse: 16,
                use_window_rgn: false,
            };
            subtract_window_shape(rgn, fg_shape, 0, 0);

            // Center of window -> NOT dimmed
            assert_eq!(PtInRegion(rgn, 500, 400), 0);
            // Outer rounded corner pixel (200, 150) -> dimmed to hug rounded window shape
            assert_ne!(PtInRegion(rgn, 200, 150), 0);
            // Outside window -> dimmed
            assert_ne!(PtInRegion(rgn, 50, 50), 0);
            assert_ne!(PtInRegion(rgn, 1500, 500), 0);

            DeleteObject(rgn);
        }
    }

    #[test]
    fn test_cutout_region_with_negative_virtual_screen_origin() {
        unsafe {
            let rgn = CreateRectRgn(0, 0, 3840, 1080);
            let fg_shape = CutoutShape {
                hwnd: 0,
                rect: RECT {
                    left: -1720,
                    top: 100,
                    right: -920,
                    bottom: 900,
                },
                ellipse: 0,
                use_window_rgn: false,
            };
            subtract_window_shape(rgn, fg_shape, -1920, 0);

            assert_eq!(PtInRegion(rgn, 500, 500), 0);
            assert_ne!(PtInRegion(rgn, 2500, 500), 0);

            DeleteObject(rgn);
        }
    }

    #[test]
    fn test_shell_popup_detection() {
        let to_u16 = |s: &[u8]| s.iter().map(|&b| b as u16).collect::<Vec<u16>>();
        assert!(is_desktop_or_shell_popup(&to_u16(
            b"TopLevelWindowForOverflowXamlIsland"
        )));
        assert!(is_desktop_or_shell_popup(&to_u16(b"Shell_TrayWnd")));
        assert!(is_desktop_or_shell_popup(&to_u16(b"ControlCenterWindow")));
        assert!(!is_desktop_or_shell_popup(&to_u16(b"CabinetWClass")));
        assert!(!is_desktop_or_shell_popup(&to_u16(b"Chrome_WidgetWin_1")));
    }
}
