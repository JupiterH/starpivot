//! 画托盘上每台设备的电量图标（Windows）。
//!
//! 用 GDI 把文字画在一张大画布上，量出笔画实际占的范围，再按托盘图标的大小缩小（多点采样，边缘平滑），
//! 这样不管字体的留白多少，数字都尽量占满图标。图标下沿一条细电量条，样式见 [`TrayStatus`]。

use std::ptr::null_mut;

use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection,
    CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC, DeleteObject, FW_BOLD, GdiFlush, OUT_TT_PRECIS,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

use crate::tray::{TrayEntry, TrayStatus};

/// 托盘图标的边长（像素），跟随系统缩放：100% 是 16，150% 是 24。
pub fn icon_size() -> u32 {
    unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as u32
}

/// 任务栏是不是浅色（Windows 设置里「选择默认 Windows 模式」为浅色）。读不到按深色。
pub fn light_taskbar() -> bool {
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = wide("SystemUsesLightTheme");
    let mut value: u32 = 0;
    let mut len = std::mem::size_of::<u32>() as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut len,
        )
    };
    err == 0 && value == 1
}

/// 图标的 RGBA 像素（size × size）。
pub fn render(entry: &TrayEntry, light: bool, size: u32) -> Vec<u8> {
    let (rgb, opacity) = color(entry.status, light);
    let n = size as usize;
    let mut alpha = vec![0f32; n * n];

    // 有百分比的设备下沿画电量条；只报档位的、有线的不画，字占满整个图标
    let pct = entry.text.parse::<u8>().ok();
    let bar = if pct.is_some() { (size / 8).max(2) as usize } else { 0 };
    let gap = if pct.is_some() { (size / 16).max(1) as usize } else { 0 };
    let text_h = n - bar - gap;
    if let Some(glyphs) = Glyphs::draw(&entry.text) {
        glyphs.fit_into(&mut alpha, n, text_h);
    }
    if let Some(p) = pct {
        let filled = ((n * usize::from(p.min(100))) as f32 / 100.0).round() as usize;
        let filled = if p > 0 { filled.max(1) } else { 0 };
        for y in n - bar..n {
            for x in 0..n {
                alpha[y * n + x] = if x < filled { 1.0 } else { 0.3 };
            }
        }
    }

    let mut out = Vec::with_capacity(n * n * 4);
    for a in alpha {
        out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], (a * opacity * 255.0).round() as u8]);
    }
    out
}

/// 各样式的颜色和不透明度。深色任务栏用亮色，浅色任务栏用深色。
fn color(status: TrayStatus, light: bool) -> ([u8; 3], f32) {
    match (status, light) {
        (TrayStatus::Normal | TrayStatus::Wired, false) => ([255, 255, 255], 1.0),
        (TrayStatus::Normal | TrayStatus::Wired, true) => ([28, 28, 28], 1.0),
        (TrayStatus::Charging, false) => ([108, 203, 95], 1.0),
        (TrayStatus::Charging, true) => ([16, 124, 16], 1.0),
        (TrayStatus::Low, false) => ([255, 105, 97], 1.0),
        (TrayStatus::Low, true) => ([196, 43, 28], 1.0),
        (TrayStatus::Offline, false) => ([170, 170, 170], 0.6),
        (TrayStatus::Offline, true) => ([90, 90, 90], 0.6),
    }
}

/// 画在大画布上的文字：每个像素的覆盖度（0–255），以及笔画的范围。
struct Glyphs {
    cover: Vec<u8>,
    width: usize,
    /// 笔画范围 [x0, x1) × [y0, y1)
    ink: (usize, usize, usize, usize),
}

const CANVAS_W: usize = 512;
const CANVAS_H: usize = 160;
const FONT_PX: i32 = 120;

impl Glyphs {
    fn draw(text: &str) -> Option<Glyphs> {
        let cover = gdi_text(text)?;
        let (mut x0, mut y0, mut x1, mut y1) = (CANVAS_W, CANVAS_H, 0, 0);
        for y in 0..CANVAS_H {
            for x in 0..CANVAS_W {
                if cover[y * CANVAS_W + x] > 24 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        (x1 > x0 && y1 > y0).then_some(Glyphs { cover, width: CANVAS_W, ink: (x0, y0, x1, y1) })
    }

    /// 等比缩放，放进图标上面 `n × h` 的区域（居中），写到 `alpha`。
    fn fit_into(&self, alpha: &mut [f32], n: usize, h: usize) {
        let (x0, y0, x1, y1) = self.ink;
        let (iw, ih) = ((x1 - x0) as f32, (y1 - y0) as f32);
        let scale = (n as f32 / iw).min(h as f32 / ih);
        let (ox, oy) = ((n as f32 - iw * scale) / 2.0, (h as f32 - ih * scale) / 2.0);
        const SS: usize = 8;
        for ty in 0..h {
            for tx in 0..n {
                let mut sum = 0u32;
                for j in 0..SS {
                    for i in 0..SS {
                        let fx = (tx as f32 + (i as f32 + 0.5) / SS as f32 - ox) / scale;
                        let fy = (ty as f32 + (j as f32 + 0.5) / SS as f32 - oy) / scale;
                        if fx < 0.0 || fy < 0.0 || fx >= iw || fy >= ih {
                            continue;
                        }
                        sum += u32::from(self.cover[(y0 + fy as usize) * self.width + x0 + fx as usize]);
                    }
                }
                alpha[ty * n + tx] = sum as f32 / (SS * SS * 255) as f32;
            }
        }
    }
}

/// 用 GDI 把白字画在黑底上，返回每个像素的亮度（就是覆盖度）。
fn gdi_text(text: &str) -> Option<Vec<u8>> {
    // 数字用 Segoe UI 粗体；汉字（档位、「线」）用微软雅黑
    let face = wide(if text.is_ascii() { "Segoe UI" } else { "Microsoft YaHei UI" });
    let chars: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: CANVAS_W as i32,
            biHeight: -(CANVAS_H as i32), // 负数：从上往下存
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old_bitmap = SelectObject(dc, bitmap);
        let font = CreateFontW(
            -FONT_PX,
            0,
            0,
            0,
            FW_BOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_TT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            DEFAULT_PITCH as u32,
            face.as_ptr(),
        );
        let old_font = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00FF_FFFF);
        TextOutW(dc, 8, 8, chars.as_ptr(), chars.len() as i32);
        GdiFlush();
        let pixels = std::slice::from_raw_parts(bits as *const u8, CANVAS_W * CANVAS_H * 4);
        // 灰度抗锯齿，三个通道一样，取绿色通道
        let cover = pixels.as_chunks::<4>().0.iter().map(|p| p[1]).collect();
        SelectObject(dc, old_font);
        DeleteObject(font);
        SelectObject(dc, old_bitmap);
        DeleteObject(bitmap);
        DeleteDC(dc);
        Some(cover)
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
