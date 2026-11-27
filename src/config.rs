use std::ptr::null_mut;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const SUBKEY_SETTINGS: &str = "Software\\FocusDim";
const SUBKEY_RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const SUBKEY_PERSONALIZE: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const SUBKEY_DWM: &str = "Software\\Microsoft\\Windows\\DWM";
const APP_NAME: &str = "FocusDim";

#[derive(Clone, Copy, Debug)]
pub struct AppConfig {
    pub enabled: bool,
    pub opacity_percent: u8,
    pub dim_taskbar: bool,
    pub inactive_monitors_only: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            opacity_percent: 40,
            dim_taskbar: false,
            inactive_monitors_only: false,
        }
    }
}

impl AppConfig {
    /// Converts opacity percentage (5-90) to Win32 layered window alpha (0-255).
    pub fn alpha(&self) -> u8 {
        let pct = self.opacity_percent.clamp(5, 90) as u16;
        ((pct * 255) / 100) as u8
    }

    pub fn load() -> Self {
        let mut cfg = Self::default();
        let subkey = to_wide(SUBKEY_SETTINGS);
        let mut hkey: HKEY = null_mut();

        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
                == ERROR_SUCCESS
            {
                if let Some(val) = read_dword(hkey, "Enabled") {
                    cfg.enabled = val != 0;
                }
                if let Some(val) = read_dword(hkey, "OpacityPercent") {
                    cfg.opacity_percent = (val as u8).clamp(5, 90);
                }
                if let Some(val) = read_dword(hkey, "DimTaskbar") {
                    cfg.dim_taskbar = val != 0;
                }
                if let Some(val) = read_dword(hkey, "InactiveMonitorsOnly") {
                    cfg.inactive_monitors_only = val != 0;
                }
                RegCloseKey(hkey);
            }
        }
        cfg
    }

    pub fn save(&self) {
        let subkey = to_wide(SUBKEY_SETTINGS);
        let mut hkey: HKEY = null_mut();

        unsafe {
            if RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey) == ERROR_SUCCESS {
                write_dword(hkey, "Enabled", if self.enabled { 1 } else { 0 });
                write_dword(hkey, "OpacityPercent", self.opacity_percent as u32);
                write_dword(hkey, "DimTaskbar", if self.dim_taskbar { 1 } else { 0 });
                write_dword(
                    hkey,
                    "InactiveMonitorsOnly",
                    if self.inactive_monitors_only { 1 } else { 0 },
                );
                RegCloseKey(hkey);
            }
        }
    }
}

pub fn is_windows_dark_mode() -> bool {
    let subkey = to_wide(SUBKEY_PERSONALIZE);
    let mut hkey: HKEY = null_mut();
    let mut dark = true;

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            == ERROR_SUCCESS
        {
            if let Some(val) = read_dword(hkey, "SystemUsesLightTheme") {
                dark = val == 0;
            } else if let Some(val) = read_dword(hkey, "AppsUseLightTheme") {
                dark = val == 0;
            }
            RegCloseKey(hkey);
        }
    }
    dark
}

/// Returns the user's Windows accent color as (r, g, b).
pub fn windows_accent_rgb(dark_mode: bool) -> (u8, u8, u8) {
    let subkey = to_wide(SUBKEY_DWM);
    let mut hkey: HKEY = null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            == ERROR_SUCCESS
        {
            if let Some(abgr) = read_dword(hkey, "AccentColor") {
                RegCloseKey(hkey);
                let r = (abgr & 0xFF) as u8;
                let g = ((abgr >> 8) & 0xFF) as u8;
                let b = ((abgr >> 16) & 0xFF) as u8;
                return adjust_accent_contrast((r, g, b), dark_mode);
            }
            RegCloseKey(hkey);
        }
    }

    if dark_mode {
        (96, 205, 255) // Windows 11 Dark Mode default blue (#60CDFF)
    } else {
        (0, 103, 192) // Windows 11 Light Mode default blue (#0067C0)
    }
}

fn adjust_accent_contrast((r, g, b): (u8, u8, u8), dark_mode: bool) -> (u8, u8, u8) {
    // Perceived luminance
    let lum = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
    if dark_mode && lum < 95.0 {
        // Lighten overly dark accent slightly so it reads clearly on dark surfaces
        let mix = |c: u8| -> u8 { (c as f32 + (255.0 - c as f32) * 0.35).round() as u8 };
        (mix(r), mix(g), mix(b))
    } else if !dark_mode && lum > 175.0 {
        // Darken overly bright accent slightly on light surfaces
        let mix = |c: u8| -> u8 { (c as f32 * 0.72).round() as u8 };
        (mix(r), mix(g), mix(b))
    } else {
        (r, g, b)
    }
}

pub fn is_packaged_msix() -> bool {
    unsafe {
        let mut len: u32 = 0;
        // ERROR_INSUFFICIENT_BUFFER (122) means a package identity exists;
        // APPMODEL_ERROR_NO_PACKAGE (15700) means portable / unpackaged EXE.
        GetCurrentPackageFullName(&mut len, null_mut()) == 122
    }
}

pub fn open_startup_settings() {
    unsafe {
        ShellExecuteW(
            null_mut(),
            to_wide("open").as_ptr(),
            to_wide("ms-settings:startupapps").as_ptr(),
            null_mut(),
            null_mut(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn is_autostart_enabled() -> bool {
    if is_packaged_msix() {
        return false;
    }
    let subkey = to_wide(SUBKEY_RUN);
    let name = to_wide(APP_NAME);
    let mut hkey: HKEY = null_mut();
    let mut exists = false;

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey)
            == ERROR_SUCCESS
        {
            let mut size = 0u32;
            if RegQueryValueExW(
                hkey,
                name.as_ptr(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut size,
            ) == ERROR_SUCCESS
            {
                exists = size > 0;
            }
            RegCloseKey(hkey);
        }
    }
    exists
}

pub fn set_autostart(enable: bool) {
    if is_packaged_msix() {
        open_startup_settings();
        return;
    }
    let subkey = to_wide(SUBKEY_RUN);
    let name = to_wide(APP_NAME);
    let mut hkey: HKEY = null_mut();

    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey)
            == ERROR_SUCCESS
        {
            if enable {
                let mut buf = [0u16; 1024];
                let len = GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), buf.len() as u32);
                if len > 0 && (len as usize) < buf.len() - 2 {
                    let path = String::from_utf16_lossy(&buf[..len as usize]);
                    let quoted = to_wide(&format!("\"{}\"", path));
                    let byte_len = (quoted.len() * 2) as u32;
                    RegSetValueExW(
                        hkey,
                        name.as_ptr(),
                        0,
                        REG_SZ,
                        quoted.as_ptr() as *const u8,
                        byte_len,
                    );
                }
            } else {
                RegDeleteValueW(hkey, name.as_ptr());
            }
            RegCloseKey(hkey);
        }
    }
}

unsafe fn read_dword(hkey: HKEY, name: &str) -> Option<u32> {
    let wide = to_wide(name);
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let mut reg_type = 0u32;
    if RegQueryValueExW(
        hkey,
        wide.as_ptr(),
        null_mut(),
        &mut reg_type,
        &mut val as *mut u32 as *mut u8,
        &mut size,
    ) == ERROR_SUCCESS
        && reg_type == REG_DWORD
    {
        Some(val)
    } else {
        None
    }
}

unsafe fn write_dword(hkey: HKEY, name: &str, val: u32) {
    let wide = to_wide(name);
    RegSetValueExW(
        hkey,
        wide.as_ptr(),
        0,
        REG_DWORD,
        &val as *const u32 as *const u8,
        std::mem::size_of::<u32>() as u32,
    );
}

pub fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
