//! MarginNote-Style Bidirectional Excerpt Mind-Map & Global Screen-Snip Helper.
//!
//! Links draggable concept cards on an infinite mind-map canvas back to exact source
//! `(notebook_id, page_index, excerpt_text)` anchors so clicking any card jumps straight to the page.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::model::ink::RgbaColor;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExcerptNode {
    pub id: Uuid,
    pub title: String,
    pub excerpt: String,
    pub source_notebook_id: Uuid,
    pub source_page_index: usize,
    pub x: f32,
    pub y: f32,
    pub color: RgbaColor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Uuid>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExcerptMindMap {
    pub nodes: Vec<ExcerptNode>,
}

impl ExcerptMindMap {
    pub fn add_excerpt(
        &mut self,
        title: impl Into<String>,
        excerpt: impl Into<String>,
        source_notebook_id: Uuid,
        source_page_index: usize,
        parent_id: Option<Uuid>,
    ) -> Uuid {
        let id = Uuid::new_v4();
        let idx = self.nodes.len() as f32;
        let (x, y) = if let Some(pid) = parent_id
            && let Some(p) = self.nodes.iter().find(|n| n.id == pid)
        {
            (p.x + 210.0, p.y + (idx * 36.0) % 144.0)
        } else {
            (
                40.0 + (idx % 3.0) * 210.0,
                40.0 + (idx / 3.0).floor() * 110.0,
            )
        };
        let palette = [
            RgbaColor::rgb(0, 122, 255),
            RgbaColor::rgb(52, 199, 89),
            RgbaColor::rgb(255, 149, 0),
            RgbaColor::rgb(175, 82, 222),
        ];
        self.nodes.push(ExcerptNode {
            id,
            title: title.into(),
            excerpt: excerpt.into(),
            source_notebook_id,
            source_page_index,
            x,
            y,
            color: palette[self.nodes.len() % palette.len()],
            parent_id,
        });
        id
    }
}

/// Capture an RGBA PNG of the primary desktop screen on Windows (pure Win32 GDI, zero external tools)
/// for the Global Quick-Capture & Math Snip workflow.
pub fn capture_primary_screen_png() -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, RGBQUAD, ReleaseDC, SRCCOPY,
        SelectObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

    // SAFETY: Standard Win32 GDI desktop framebuffer capture with deterministic RAII cleanup.
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        if w <= 0 || h <= 0 {
            return Err("Invalid desktop dimensions".to_owned());
        }
        let hdc_screen = GetDC(std::ptr::null_mut());
        if hdc_screen.is_null() {
            return Err("GetDC failed".to_owned());
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        let hbm = CreateCompatibleBitmap(hdc_screen, w, h);
        let old = SelectObject(hdc_mem, hbm);
        let blt_ok = BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, 0, 0, SRCCOPY) != 0;
        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let mut bmi = BITMAPINFO {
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
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let got = if blt_ok {
            GetDIBits(
                hdc_mem,
                hbm,
                0,
                h as u32,
                bgra.as_mut_ptr() as *mut _,
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };
        SelectObject(hdc_mem, old);
        DeleteObject(hbm);
        DeleteDC(hdc_mem);
        ReleaseDC(std::ptr::null_mut(), hdc_screen);
        if got == 0 {
            return Err("GDI screen capture failed".to_owned());
        }
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            px[3] = 255;
        }
        let img = image::RgbaImage::from_raw(w as u32, h as u32, bgra)
            .ok_or_else(|| "Failed to build RGBA image".to_owned())?;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| format!("Encode screen PNG: {e}"))?;
        Ok(png)
    }
}
