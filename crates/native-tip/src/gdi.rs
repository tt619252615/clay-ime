//! GDI text rasterizer and DIB helper for the layered windows (candidate
//! strip in the input method, desktop mascot in clay-mascot.exe).
use super::skin::{Canvas, TextRaster};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub unsafe fn dib(width: i32, height: i32) -> (HDC, HBITMAP, HGDIOBJ, *mut u8) {
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width;
    bmi.bmiHeader.biHeight = -height;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut bits = std::ptr::null_mut();
    let bitmap = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    let old = SelectObject(dc, bitmap);
    (dc, bitmap, old, bits as *mut u8)
}
/// Grayscale coverage at 2x avoids jagged small glyphs on a layered window.
/// ClearType's RGB fringes cannot be safely composited onto transparency.
const RASTER_SCALE: i32 = 2;
unsafe fn font(height: i32, bold: bool) -> HFONT {
    CreateFontW(
        -height * RASTER_SCALE,
        0,
        0,
        0,
        if bold { 600 } else { 400 },
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        ANTIALIASED_QUALITY as u32,
        DEFAULT_PITCH as u32,
        wide("Microsoft YaHei UI").as_ptr(),
    )
}
unsafe fn measure(value: &str, height: i32, bold: bool) -> i32 {
    if value.is_empty() {
        return 0;
    }
    let dc = CreateCompatibleDC(std::ptr::null_mut());
    let font = font(height, bold);
    let old_font = SelectObject(dc, font);
    let utf16: Vec<u16> = value.encode_utf16().collect();
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(dc, utf16.as_ptr(), utf16.len() as i32, &mut size);
    SelectObject(dc, old_font);
    DeleteObject(font);
    DeleteDC(dc);
    (size.cx + RASTER_SCALE - 1) / RASTER_SCALE
}
#[allow(clippy::too_many_arguments)]
unsafe fn text(
    canvas: &mut Canvas,
    value: &str,
    rect: [i32; 4],
    height: i32,
    color: [u8; 3],
    bold: bool,
    align: u32,
) {
    let [l, t, r, b] = rect;
    let w = (r - l).max(1);
    let h = (b - t).max(1);
    let rw = w * RASTER_SCALE;
    let rh = h * RASTER_SCALE;
    let (dc, bitmap, old, bits) = dib(rw, rh);
    if bits.is_null() {
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        return;
    }
    std::ptr::write_bytes(bits, 0, (rw * rh * 4) as usize);
    let font = font(height, bold);
    let old_font = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, 0x00ffffff);
    let mut bounds = RECT {
        left: 0,
        top: 0,
        right: rw,
        bottom: rh,
    };
    let mut utf16 = wide(value);
    DrawTextW(
        dc,
        utf16.as_mut_ptr(),
        (utf16.len() - 1) as i32,
        &mut bounds,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | align,
    );
    GdiFlush();
    let mask = std::slice::from_raw_parts(bits, (rw * rh * 4) as usize);
    let samples = (RASTER_SCALE * RASTER_SCALE) as f32 * 255.0;
    for y in 0..h {
        for x in 0..w {
            let mut coverage = 0u32;
            for dy in 0..RASTER_SCALE {
                for dx in 0..RASTER_SCALE {
                    let i = (((y * RASTER_SCALE + dy) * rw + x * RASTER_SCALE + dx) * 4) as usize;
                    coverage += mask[i].max(mask[i + 1]).max(mask[i + 2]) as u32;
                }
            }
            if coverage > 0 {
                canvas.over(l + x, t + y, color, coverage as f32 / samples);
            }
        }
    }
    SelectObject(dc, old_font);
    DeleteObject(font);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
}
pub struct Gdi;
impl TextRaster for Gdi {
    fn measure(&mut self, value: &str, px: i32, bold: bool) -> i32 {
        unsafe { measure(value, px, bold) }
    }
    fn draw(
        &mut self,
        canvas: &mut Canvas,
        value: &str,
        rect: [i32; 4],
        px: i32,
        color: [u8; 3],
        bold: bool,
        center: bool,
    ) {
        unsafe {
            text(
                canvas,
                value,
                rect,
                px,
                color,
                bold,
                if center { DT_CENTER } else { DT_LEFT },
            )
        }
    }
}
