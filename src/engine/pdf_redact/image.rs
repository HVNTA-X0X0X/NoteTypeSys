//! Clearing the part of a picture that lies under a mark.

use hayro::vello_cpu::kurbo::{Affine, Point};
use image::{DynamicImage, ExtendedColorType, ImageEncoder};
use lopdf::{Dictionary, Document, Object, Stream};

use super::super::pdf_files::{entry, follow, list};
use super::{Area, pack, plain};

/// The pixels under one mark: a row and its columns from, up to.
pub(super) type Rows = Vec<(u32, u32, u32)>;

/// Which pixels lie under each of `marks`, for a picture that `m` puts on the page. In PDF a
/// picture is one unit wide and high, with its first row at the top.
pub(super) fn covered(m: Affine, (w, h): (u32, u32), marks: &[Area]) -> Vec<Rows> {
    if m.determinant().abs() < 1e-9 || w == 0 || h == 0 {
        return Vec::new();
    }
    // From pixels to the page, and back
    let there = m * Affine::new([1.0 / f64::from(w), 0.0, 0.0, -1.0 / f64::from(h), 0.0, 1.0]);
    let back = there.inverse();
    let [a, b, c, d, ..] = there.as_coeffs();
    let straight = (b.abs() + c.abs()) < 1e-6 || (a.abs() + d.abs()) < 1e-6;
    // Half a pixel, measured on the page
    let (px, py) = ((a.abs() + c.abs()) / 2.0, (b.abs() + d.abs()) / 2.0);
    let mut out = Vec::new();
    for mark in marks {
        // What only just touches is not under it.
        let mark = mark.inset(0.02);
        let corners = mark.corners().map(|p| back * p);
        let side = |f: fn(&Point) -> f64, end: u32| {
            let all = corners.iter().map(f);
            let low = all.clone().fold(f64::INFINITY, f64::min).floor();
            let high = all.fold(f64::NEG_INFINITY, f64::max).ceil();
            let end = f64::from(end);
            (low.clamp(0.0, end) as u32, high.clamp(0.0, end) as u32)
        };
        let ((x0, x1), (y0, y1)) = (side(|p| p.x, w), side(|p| p.y, h));
        if x0 >= x1 || y0 >= y1 {
            continue;
        }
        let mut rows = Rows::new();
        if straight {
            rows.extend((y0..y1).map(|y| (y, x0, x1)));
        } else {
            let wide = mark.inset2(-px, -py);
            for y in y0..y1 {
                let under = |x: &u32| {
                    wide.holds(there * Point::new(f64::from(*x) + 0.5, f64::from(y) + 0.5))
                };
                let first = (x0..x1).find(under);
                if let Some(first) = first {
                    let last = (first..x1).rev().find(under).unwrap_or(first);
                    rows.push((y, first, last + 1));
                }
            }
        }
        if !rows.is_empty() {
            out.push(rows);
        }
    }
    out
}

/// Samples in rows, as a PDF has them.
struct Raster {
    data: Vec<u8>,
    bits: usize,
    row: usize,
}

impl Raster {
    fn pixel(&self, x: u32, y: u32) -> impl Iterator<Item = bool> + '_ {
        let at = y as usize * self.row * 8 + x as usize * self.bits;
        (at..at + self.bits).map(|i| self.data[i / 8] >> (7 - i % 8) & 1 == 1)
    }

    /// Whether every pixel under the mark is the same, so that nothing can be seen there.
    fn plain(&self, rows: &Rows) -> bool {
        let Some(&(y, x, _)) = rows.first() else {
            return true;
        };
        if self.bits.is_multiple_of(8) {
            let n = self.bits / 8;
            let at = |x: u32, y: u32| y as usize * self.row + x as usize * n;
            let first = &self.data[at(x, y)..at(x, y) + n];
            return rows.iter().all(|&(y, a, b)| {
                let line = &self.data[at(a, y)..at(b, y)];
                line.chunks_exact(n).all(|p| p == first)
            });
        }
        let first: Vec<bool> = self.pixel(x, y).collect();
        rows.iter()
            .all(|&(y, a, b)| (a..b).all(|x| self.pixel(x, y).eq(first.iter().copied())))
    }

    fn clear(&mut self, rows: &Rows) {
        for &(y, a, b) in rows {
            let line = y as usize * self.row * 8;
            let (from, to) = (line + a as usize * self.bits, line + b as usize * self.bits);
            for i in from..to {
                if i % 8 == 0 && i + 8 <= to {
                    self.data[i / 8] = 0;
                } else {
                    self.data[i / 8] &= !(0x80 >> (i % 8));
                }
            }
        }
    }
}

/// How many values a pixel of this colour space has.
fn parts(doc: &Document, space: &Object) -> Option<usize> {
    match follow(doc, space) {
        Object::Name(n) => match n.as_slice() {
            b"DeviceGray" | b"G" | b"CalGray" => Some(1),
            b"DeviceRGB" | b"RGB" | b"CalRGB" => Some(3),
            b"DeviceCMYK" | b"CMYK" => Some(4),
            _ => None,
        },
        Object::Array(a) => match follow(doc, a.first()?).as_name().ok()? {
            b"Indexed" | b"I" | b"Separation" | b"CalGray" => Some(1),
            b"CalRGB" | b"Lab" => Some(3),
            b"ICCBased" => {
                let profile = follow(doc, a.get(1)?).as_stream().ok()?;
                let n = entry(doc, &profile.dict, b"N")?.as_i64().ok()?;
                usize::try_from(n).ok().filter(|n| (1..=4).contains(n))
            }
            b"DeviceN" => Some(follow(doc, a.get(1)?).as_array().ok()?.len()),
            _ => parts(doc, a.first()?),
        },
        _ => None,
    }
}

/// The picture without what `m` puts under the marks, or `None` if nothing can be seen there.
/// Masks are pictures too, and may show the same.
pub(super) fn clear(
    doc: &Document,
    picture: &Stream,
    space: Option<&Object>,
    m: Affine,
    marks: &[Area],
    add: &mut dyn FnMut(Object) -> Object,
) -> Result<Option<Stream>, String> {
    let d = &picture.dict;
    let size = |key: &[u8]| {
        let n = entry(doc, d, key).and_then(|o| o.as_i64().ok());
        n.and_then(|n| u32::try_from(n).ok())
            .filter(|n| (1..65_536).contains(n))
            .ok_or("a picture without a size")
    };
    let (w, h) = (size(b"Width")?, size(b"Height")?);
    let under = covered(m, (w, h), marks);
    if under.is_empty() {
        return Ok(None);
    }
    let mut masks = Vec::new();
    for key in [&b"SMask"[..], b"Mask"] {
        if let Some(Object::Stream(mask)) = entry(doc, d, key)
            && let Some(new) = clear(doc, mask, None, m, marks, add)?
        {
            masks.push((key, add(new.into())));
        }
    }
    let filter = match entry(doc, d, b"Filter") {
        Some(Object::Name(n)) => Some(n.as_slice()),
        Some(Object::Array(a)) => a.last().and_then(|o| follow(doc, o).as_name().ok()),
        _ => None,
    };
    let mut out = if matches!(filter, Some(b"DCTDecode" | b"DCT")) {
        let data = photo(doc, picture)?;
        let photo = image::load_from_memory_with_format(&data, image::ImageFormat::Jpeg);
        let mut photo = photo.map_err(|_| "a picture that cannot be read")?;
        let colours = usize::from(photo.color().channel_count());
        let space = space.or_else(|| d.get(b"ColorSpace").ok());
        if space
            .and_then(|s| parts(doc, s))
            .is_some_and(|n| n != colours)
            || (photo.width(), photo.height()) != (w, h)
        {
            return Err("a picture in unusual colours".into());
        }
        if under.iter().all(|rows| faint(&photo, rows, true)) {
            None
        } else {
            under
                .iter()
                .for_each(|rows| paint(&mut photo, rows, [0; 3]));
            Some(Stream::new(d.clone(), jpeg(&photo)?))
        }
    } else {
        let stencil =
            entry(doc, d, b"ImageMask").is_some_and(|o| matches!(o, Object::Boolean(true)));
        let depth = entry(doc, d, b"BitsPerComponent").and_then(|o| o.as_i64().ok());
        let bits = if stencil {
            1
        } else {
            let space = space.or_else(|| d.get(b"ColorSpace").ok());
            let each = space.and_then(|s| parts(doc, s));
            let each = each.ok_or("a picture in unknown colours")?;
            let depth = depth.filter(|d| [1, 2, 4, 8, 16].contains(d));
            each * depth.ok_or("a picture in unknown colours")? as usize
        };
        let row = (w as usize * bits).div_ceil(8);
        let mut data = plain(doc, picture)?;
        // Anything after the last row would be hidden from everyone.
        data.resize(row * h as usize, 0);
        let mut raster = Raster { data, bits, row };
        if under.iter().all(|rows| raster.plain(rows)) {
            None
        } else {
            under.iter().for_each(|rows| raster.clear(rows));
            let mut dict = d.clone();
            dict.remove(b"DecodeParms");
            dict.set("Filter", "FlateDecode");
            Some(Stream::new(dict, pack(&raster.data)))
        }
    };
    if out.is_none() && !masks.is_empty() {
        out = Some(picture.clone());
    }
    if let Some(new) = &mut out {
        // Other versions of the same picture, and what else programs keep with it
        for key in [
            &b"Alternates"[..],
            b"Metadata",
            b"OPI",
            b"PieceInfo",
            b"Measure",
        ] {
            new.dict.remove(key);
        }
        for (key, mask) in masks {
            new.dict.set(key, mask);
        }
    }
    Ok(out)
}

/// The JPEG file inside a picture, which may be packed once more.
fn photo(doc: &Document, picture: &Stream) -> Result<Vec<u8>, String> {
    let filters = list(doc, &picture.dict, b"Filter");
    if filters.len() < 2 {
        return Ok(picture.content.clone());
    }
    let mut dict = Dictionary::new();
    dict.set("Filter", filters[..filters.len() - 1].to_vec());
    plain(doc, &Stream::new(dict, picture.content.clone()))
}

pub(super) fn jpeg(photo: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
    let (w, h) = (photo.width(), photo.height());
    let done = match photo {
        DynamicImage::ImageLuma8(p) => encoder.write_image(p, w, h, ExtendedColorType::L8),
        _ => encoder.write_image(&photo.to_rgb8(), w, h, ExtendedColorType::Rgb8),
    };
    done.map_err(|e| e.to_string())?;
    Ok(out)
}

/// Whether nothing can be seen under the mark. The rim of a `photo` may carry traces of what is
/// beside it, because JPEG stores blocks of up to 16 pixels.
pub(super) fn faint(picture: &DynamicImage, rows: &Rows, photo: bool) -> bool {
    use image::GenericImageView;
    const BLOCK: u32 = 16;
    let (Some(&(y0, a, b)), Some(&(y1, ..))) = (rows.first(), rows.last()) else {
        return true;
    };
    let first = picture.get_pixel(a.midpoint(b), y0.midpoint(y1)).0;
    rows.iter().all(|&(y, a, b)| {
        let edge = y < y0 + BLOCK || y + BLOCK > y1;
        (a..b).all(|x| {
            let rim = edge || x < a + BLOCK || x + BLOCK >= b;
            let most = match (photo, rim) {
                (false, _) => 0,
                (true, false) => 6,
                (true, true) => 40,
            };
            let p = picture.get_pixel(x, y).0;
            p.iter().zip(first).all(|(p, f)| p.abs_diff(f) <= most)
        })
    })
}

pub(super) fn paint(photo: &mut DynamicImage, rows: &Rows, [r, g, b]: [u8; 3]) {
    use image::GenericImage;
    let colour = image::Rgba([r, g, b, 255]);
    for &(y, from, to) in rows {
        (from..to).for_each(|x| photo.put_pixel(x, y, colour));
    }
}
