use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Creates a crisp 16x16 tray icon programmatically (no external .ico file required).
/// When `active` is true, renders a bright focused inner square inside a dimmed frame.
/// When `active` is false, renders a muted/paused outline.
pub fn create_tray_icon(active: bool) -> HICON {
    const SIZE: i32 = 16;
    let mut pixels = [0u32; (SIZE * SIZE) as usize];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let idx = (y * SIZE + x) as usize;
            let on_outer_border = x == 1 || x == 14 || y == 1 || y == 14;
            let in_outer_box = (1..=14).contains(&x) && (1..=14).contains(&y);
            let in_inner_focus = (5..=10).contains(&x) && (5..=10).contains(&y);
            let on_inner_border = (x == 5 || x == 10 || y == 5 || y == 10) && in_inner_focus;

            let argb: u32 = if active {
                if in_inner_focus {
                    // Bright crisp white/cyan-tinted focus core
                    if on_inner_border {
                        0xFF_FFFFFF
                    } else {
                        0xFF_E0F2FE
                    }
                } else if on_outer_border {
                    0xCC_64748B
                } else if in_outer_box {
                    // Dimmed background
                    0xB0_1E293B
                } else {
                    0x00_000000
                }
            } else if on_outer_border || on_inner_border {
                // Muted gray outline when paused
                0xCC_94A3B8
            } else {
                0x00_000000
            };

            pixels[idx] = argb;
        }
    }

    unsafe {
        let hdc = GetDC(null_mut());
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE, // top-down DIB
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

        let mut bits: *mut std::ffi::c_void = null_mut();
        let hbm_color = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), hdc);

        if hbm_color.is_null() || bits.is_null() {
            return null_mut();
        }

        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u32, pixels.len());

        // 1-bpp monochrome mask (all zeros since alpha channel is in the 32-bpp DIB)
        let mask_bits = [0u8; 32];
        let hbm_mask = CreateBitmap(SIZE, SIZE, 1, 1, mask_bits.as_ptr() as *const _);

        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };

        let hicon = CreateIconIndirect(&ii);
        DeleteObject(hbm_color);
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask);
        }
        hicon
    }
}
