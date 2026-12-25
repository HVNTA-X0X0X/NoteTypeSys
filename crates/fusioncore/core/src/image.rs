use crate::lifecycle::{OcrError, Result};

/// Default maximum image dimension matching `Windows.Media.Ocr.OcrEngine.MaxImageDimension`
/// spirit while keeping memory bounded for notetaking captures.
pub const DEFAULT_MAX_IMAGE_DIMENSION: u32 = 2600;

/// Supported pixel layouts mirroring `SoftwareBitmap` / `Microsoft.Graphics.Imaging.ImageBuffer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Gray8,
    Rgb8,
    Rgba8,
    Bgra8,
}

impl PixelFormat {
    #[inline]
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            PixelFormat::Gray8 => 1,
            PixelFormat::Rgb8 => 3,
            PixelFormat::Rgba8 | PixelFormat::Bgra8 => 4,
        }
    }
}

/// Owned, stride-aware image buffer.
#[derive(Debug, Clone)]
pub struct ImageBuffer {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub format: PixelFormat,
    pub data: Vec<u8>,
}

/// Downscaled image together with scale factors needed to back-project coordinates
/// onto the caller's original image dimensions.
#[derive(Debug, Clone)]
pub struct ScaledImage {
    pub image: ImageBuffer,
    pub scale_x: f32,
    pub scale_y: f32,
}

impl ImageBuffer {
    pub fn new(width: u32, height: u32, format: PixelFormat, data: Vec<u8>) -> Result<Self> {
        let stride = width as usize * format.bytes_per_pixel();
        Self::with_stride(width, height, stride, format, data)
    }

    pub fn with_stride(
        width: u32,
        height: u32,
        stride: usize,
        format: PixelFormat,
        data: Vec<u8>,
    ) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(OcrError::ImageNotSupported(
                "image width and height must be non-zero".into(),
            ));
        }
        let min_stride = width as usize * format.bytes_per_pixel();
        if stride < min_stride {
            return Err(OcrError::ImageNotSupported(format!(
                "stride {stride} is smaller than row byte width {min_stride}"
            )));
        }
        let required = stride
            .checked_mul(height as usize)
            .ok_or_else(|| OcrError::ImageSizeNotSupported("buffer size overflow".into()))?;
        if data.len() < required {
            return Err(OcrError::ImageNotSupported(format!(
                "buffer len {} < required {required}",
                data.len()
            )));
        }
        Ok(Self {
            width,
            height,
            stride,
            format,
            data,
        })
    }

    /// Zero-copy view of row `y` respecting stride.
    #[inline]
    pub fn row(&self, y: u32) -> &[u8] {
        let start = y as usize * self.stride;
        let len = self.width as usize * self.format.bytes_per_pixel();
        &self.data[start..start + len]
    }

    /// Validate against `max_dimension` (mirrors `OcrEngine.MaxImageDimension`).
    pub fn validate_dimensions(&self, max_dimension: u32) -> Result<()> {
        if self.width > max_dimension || self.height > max_dimension {
            return Err(OcrError::ImageSizeNotSupported(format!(
                "{}x{} exceeds max_image_dimension {max_dimension}",
                self.width, self.height
            )));
        }
        Ok(())
    }

    /// Aspect-preserving nearest/bilinear downscale to fit within `max_dimension`.
    /// Returns scale factors `(orig_w / new_w, orig_h / new_h)` for coordinate back-projection.
    pub fn downscale_to_fit(&self, max_dimension: u32) -> Result<ScaledImage> {
        let max_side = self.width.max(self.height);
        if max_side <= max_dimension {
            return Ok(ScaledImage {
                image: self.clone(),
                scale_x: 1.0,
                scale_y: 1.0,
            });
        }
        let ratio = max_dimension as f32 / max_side as f32;
        let new_w = ((self.width as f32 * ratio).round() as u32).max(1);
        let new_h = ((self.height as f32 * ratio).round() as u32).max(1);
        let bpp = self.format.bytes_per_pixel();
        let mut out = vec![0u8; new_w as usize * new_h as usize * bpp];

        let inv_sx = self.width as f32 / new_w as f32;
        let inv_sy = self.height as f32 / new_h as f32;

        for dy in 0..new_h {
            let sy = ((dy as f32 + 0.5) * inv_sy - 0.5).clamp(0.0, (self.height - 1) as f32);
            let y0 = sy.floor() as u32;
            let y1 = (y0 + 1).min(self.height - 1);
            let wy = sy - y0 as f32;
            let r0 = self.row(y0);
            let r1 = self.row(y1);

            for dx in 0..new_w {
                let sx = ((dx as f32 + 0.5) * inv_sx - 0.5).clamp(0.0, (self.width - 1) as f32);
                let x0 = sx.floor() as u32;
                let x1 = (x0 + 1).min(self.width - 1);
                let wx = sx - x0 as f32;
                let dst = (dy as usize * new_w as usize + dx as usize) * bpp;

                for c in 0..bpp {
                    let v00 = r0[x0 as usize * bpp + c] as f32;
                    let v10 = r0[x1 as usize * bpp + c] as f32;
                    let v01 = r1[x0 as usize * bpp + c] as f32;
                    let v11 = r1[x1 as usize * bpp + c] as f32;
                    let top = v00 + (v10 - v00) * wx;
                    let bot = v01 + (v11 - v01) * wx;
                    out[dst + c] = (top + (bot - top) * wy).round().clamp(0.0, 255.0) as u8;
                }
            }
        }

        let image = Self::new(new_w, new_h, self.format, out)?;
        Ok(ScaledImage {
            image,
            scale_x: inv_sx,
            scale_y: inv_sy,
        })
    }

    /// Crop an axis-aligned pixel region clamped to image bounds.
    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Result<Self> {
        let x0 = x.min(self.width.saturating_sub(1));
        let y0 = y.min(self.height.saturating_sub(1));
        let cw = width.min(self.width - x0).max(1);
        let ch = height.min(self.height - y0).max(1);
        let bpp = self.format.bytes_per_pixel();
        let mut out = vec![0u8; cw as usize * ch as usize * bpp];
        for row_idx in 0..ch {
            let src_row = self.row(y0 + row_idx);
            let src_start = x0 as usize * bpp;
            let dst_start = row_idx as usize * cw as usize * bpp;
            let len = cw as usize * bpp;
            out[dst_start..dst_start + len].copy_from_slice(&src_row[src_start..src_start + len]);
        }
        Self::new(cw, ch, self.format, out)
    }

    /// Convert pixel at `(x, y)` to grayscale luma `[0, 255]`.
    #[inline]
    pub fn luma_at(&self, x: u32, y: u32) -> u8 {
        let row = self.row(y);
        let bpp = self.format.bytes_per_pixel();
        let i = x as usize * bpp;
        match self.format {
            PixelFormat::Gray8 => row[i],
            PixelFormat::Rgb8 | PixelFormat::Rgba8 => {
                ((row[i] as u32 * 77 + row[i + 1] as u32 * 150 + row[i + 2] as u32 * 29) >> 8) as u8
            }
            PixelFormat::Bgra8 => {
                ((row[i + 2] as u32 * 77 + row[i + 1] as u32 * 150 + row[i] as u32 * 29) >> 8) as u8
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stride_slice_and_crop() {
        let mut buf = vec![0u8; 4 * 2 + 8]; // stride 8 for width 4 Gray8
        buf[0..4].copy_from_slice(&[10, 20, 30, 40]);
        buf[8..12].copy_from_slice(&[50, 60, 70, 80]);
        let img = ImageBuffer::with_stride(4, 2, 8, PixelFormat::Gray8, buf).unwrap();
        assert_eq!(img.row(0), &[10, 20, 30, 40]);
        assert_eq!(img.row(1), &[50, 60, 70, 80]);
        let cropped = img.crop(1, 0, 2, 2).unwrap();
        assert_eq!(cropped.row(0), &[20, 30]);
        assert_eq!(cropped.row(1), &[60, 70]);
    }

    #[test]
    fn downscale_and_back_project() {
        let data = vec![200u8; 100 * 50];
        let img = ImageBuffer::new(100, 50, PixelFormat::Gray8, data).unwrap();
        let scaled = img.downscale_to_fit(50).unwrap();
        assert_eq!(scaled.image.width, 50);
        assert_eq!(scaled.image.height, 25);
        assert!((scaled.scale_x - 2.0).abs() < 1e-4);
        assert!((scaled.scale_y - 2.0).abs() < 1e-4);
    }
}
