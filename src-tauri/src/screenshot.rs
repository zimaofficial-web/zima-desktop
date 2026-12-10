//! A picture of the whole screen, saved as PNG: « Send screenshot to phone » (Zima Link).

use std::path::Path;

/// Captures every screen into `path` (PNG).
pub fn capture(path: &Path) -> Result<(), String> {
    imp::capture(path)
}

#[cfg(windows)]
mod imp {
    use std::path::Path;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY,
        SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};

    pub fn capture(path: &Path) -> Result<(), String> {
        let rgba = unsafe {
            let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            if w <= 0 || h <= 0 {
                return Err("no screen to capture".into());
            }
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err("screen capture failed".into());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !bits.is_null() => b,
                _ => {
                    let _ = DeleteDC(dc);
                    return Err("screen capture failed".into());
                }
            };
            let old = SelectObject(dc, bmp.into());
            let screen = GetDC(None);
            let ok = BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY | CAPTUREBLT).is_ok();
            ReleaseDC(None, screen);
            let pixels = ok.then(|| std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]).collect::<Vec<u8>>());
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            (pixels.ok_or("screen capture failed")?, w as u32, h as u32)
        };
        image::save_buffer(path, &rgba.0, rgba.1, rgba.2, image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::Path;
    use std::process::Command;

    /// The system's own tools, tried in turn (fixed arguments, never a shell).
    pub fn capture(path: &Path) -> Result<(), String> {
        let out = path.to_string_lossy().to_string();
        let tools: Vec<(&str, Vec<&str>)> = if cfg!(target_os = "macos") {
            vec![("screencapture", vec!["-x", &out])]
        } else {
            vec![("grim", vec![&out]), ("gnome-screenshot", vec!["-f", &out]), ("spectacle", vec!["-b", "-n", "-f", "-o", &out]), ("import", vec!["-window", "root", &out])]
        };
        for (tool, args) in tools {
            if Command::new(tool).args(&args).status().map(|s| s.success()).unwrap_or(false) && path.exists() {
                return Ok(());
            }
        }
        Err("no screenshot tool found (install grim or gnome-screenshot)".into())
    }
}
