//! Reads the small picture out of a `.notesysnote` file. The format is in `docs/FILE_FORMAT.md`.
//! Files come from anywhere, so every length is checked before it is used.

use std::io::{Read, Seek, SeekFrom};

const MAX_PICTURE: u32 = 32 * 1024 * 1024;
/// A picture is never wider or higher.
const MAX_SIDE: u32 = 20_000;

/// The first small picture: the id of its page, and the PNG.
pub fn picture(file: &mut (impl Read + Seek)) -> Option<(String, Vec<u8>)> {
    let mut head = [0; 12];
    file.read_exact(&mut head).ok()?;
    if &head[..8] != b"NSYSNOTE" {
        return None;
    }
    // Every notebook has the picture in one of its first entries, but large ones have many.
    for _ in 0..200_000 {
        let mut tag = [0; 1];
        file.read_exact(&mut tag).ok()?;
        match tag[0] {
            1 => {
                let mut how = [0; 1];
                file.read_exact(&mut how).ok()?;
                let name = name(file)?;
                let mut n = [0; 12];
                file.read_exact(&mut n).ok()?;
                let long = |i: usize| u32::from_le_bytes([n[i], n[i + 1], n[i + 2], n[i + 3]]);
                let (raw, stored) = (long(0), long(4));
                let page = name.strip_prefix("thumbnails/");
                let Some(page) = page.and_then(|p| p.strip_suffix(".png")) else {
                    file.seek(SeekFrom::Current(i64::from(stored))).ok()?;
                    continue;
                };
                if raw > MAX_PICTURE || stored > MAX_PICTURE {
                    return None;
                }
                let mut data = vec![0; stored as usize];
                file.read_exact(&mut data).ok()?;
                let png = match how[0] {
                    0 => data,
                    1 => {
                        let mut out = Vec::new();
                        let all = flate2::read::DeflateDecoder::new(&data[..]);
                        all.take(u64::from(raw)).read_to_end(&mut out).ok()?;
                        out
                    }
                    _ => return None,
                };
                return Some((page.to_owned(), png));
            }
            2 => {
                name(file)?;
                name(file)?;
            }
            _ => return None,
        }
    }
    None
}

fn name(file: &mut impl Read) -> Option<String> {
    let mut len = [0; 2];
    file.read_exact(&mut len).ok()?;
    let mut name = vec![0; usize::from(u16::from_le_bytes(len))];
    file.read_exact(&mut name).ok()?;
    String::from_utf8(name).ok()
}

/// Rows from the top, four bytes for each point: blue, green, red, opacity.
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

pub fn decode(png: &[u8]) -> Option<Image> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png));
    reader.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = reader.read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || u64::from(w) * u64::from(h) > 60_000_000
    {
        return None;
    }
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    let step = info.color_type.samples();
    let mut bgra = Vec::with_capacity(w as usize * h as usize * 4);
    for p in data.get(..info.buffer_size())?.chunks_exact(step) {
        let (rgb, a) = match *p {
            [g] => ([g; 3], 255),
            [g, a] => ([g; 3], a),
            [r, g, b] => ([r, g, b], 255),
            [r, g, b, a] => ([r, g, b], a),
            _ => return None,
        };
        // On white paper.
        let on = |c: u8| (255 - (255 - u32::from(c)) * u32::from(a) / 255) as u8;
        bgra.extend([on(rgb[2]), on(rgb[1]), on(rgb[0]), 255]);
    }
    (bgra.len() == w as usize * h as usize * 4).then_some(Image { w, h, bgra })
}

impl Image {
    /// The upper part of it, no higher than one sheet of paper.
    pub fn first_page(mut self) -> Self {
        self.h = self.h.min(self.w * 3 / 2);
        self.bgra.truncate(self.w as usize * self.h as usize * 4);
        self
    }

    /// Made smaller, so that both sides are at most this long: every point is the mean of the
    /// ones it covers.
    pub fn fit(self, side: u32) -> Self {
        let most = self.w.max(self.h);
        if most <= side || side == 0 {
            return self;
        }
        let w = (self.w * side / most).max(1);
        let h = (self.h * side / most).max(1);
        let span = |i: u32, new: u32, old: u32| {
            let from = u64::from(i) * u64::from(old) / u64::from(new);
            let to = u64::from(i + 1) * u64::from(old) / u64::from(new);
            from as usize..to.max(from + 1) as usize
        };
        let mut bgra = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h {
            for x in 0..w {
                let (mut sum, mut n) = ([0u32; 4], 0);
                for sy in span(y, h, self.h) {
                    for sx in span(x, w, self.w) {
                        let at = (sy * self.w as usize + sx) * 4;
                        for (s, v) in sum.iter_mut().zip(&self.bgra[at..at + 4]) {
                            *s += u32::from(*v);
                        }
                        n += 1;
                    }
                }
                bgra.extend(sum.map(|s| (s / n) as u8));
            }
        }
        Self { w, h, bgra }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgb);
        let mut e = e.write_header().unwrap();
        e.write_image_data(&[10, 20, 30].repeat((w * h) as usize))
            .unwrap();
        e.finish().unwrap();
        out
    }

    fn entry(out: &mut Vec<u8>, name: &str, data: &[u8]) {
        out.extend([1, 0]);
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(name.as_bytes());
        for n in [data.len() as u32, data.len() as u32, 0] {
            out.extend(n.to_le_bytes());
        }
        out.extend(data);
    }

    #[test]
    fn the_picture_is_found_and_damage_is_not_followed() {
        let mut file = b"NSYSNOTE\x00\x02\x01\x00".to_vec();
        entry(&mut file, "manifest.json", b"{}");
        entry(&mut file, "thumbnails/a-b.png", &png(300, 500));
        file.push(0xff);
        let (page, data) = picture(&mut Cursor::new(&file)).unwrap();
        assert_eq!(page, "a-b");
        let image = decode(&data).unwrap();
        assert_eq!(
            (image.w, image.h, &image.bgra[..4]),
            (300, 500, &[30, 20, 10, 255][..])
        );
        let small = image.first_page().fit(96);
        assert_eq!((small.w, small.h), (64, 96));
        assert_eq!(small.bgra[..4], [30, 20, 10, 255]);
        for cut in 0..file.len() - 1 {
            if let Some((_, data)) = picture(&mut Cursor::new(&file[..cut])) {
                let _ = decode(&data);
            }
        }
        // It says it is far longer than it is.
        let mut lie = b"NSYSNOTE\x00\x02\x01\x00\x01\x00\x01\x00x".to_vec();
        lie.extend([0xff; 12]);
        assert!(picture(&mut Cursor::new(&lie)).is_none());
        assert!(picture(&mut Cursor::new(b"NSLOCK01 and nothing to see")).is_none());
    }
}
