//! Handwriting as PDF drawing commands. A page can hold hundreds of thousands of curves, so they
//! are written straight as text, one page per core, without an object for every number.

use super::*;
use crate::engine::smoothing::{centre_line, compute_sample_radius_mm};
use crate::model::ink::DashStyle;
use std::io::Write as _;

/// Drawing commands as the text they are in the file.
#[derive(Default)]
pub(super) struct Commands(pub Vec<u8>);

impl Commands {
    /// To a thousandth of a point, which is finer than any printer sets a dot.
    fn number(&mut self, v: f32) {
        let mut n = if v.is_finite() {
            (f64::from(v) * 1000.0).round() as i64
        } else {
            0
        };
        if n < 0 {
            self.0.push(b'-');
            n = -n;
        }
        let _ = write!(self.0, "{}", n / 1000);
        let mut rest = n % 1000;
        if rest > 0 {
            self.0.push(b'.');
            let mut place = 100;
            while rest > 0 {
                self.0.push(b'0' + (rest / place) as u8);
                rest %= place;
                place /= 10;
            }
        }
        self.0.push(b' ');
    }

    fn put(&mut self, values: &[f32], what: &str) {
        for v in values {
            self.number(*v);
        }
        self.0.extend_from_slice(what.as_bytes());
        self.0.push(b'\n');
    }

    fn colour(&mut self, c: RgbaColor, what: &str) {
        self.put(&[c.r, c.g, c.b].map(|v| f32::from(v) / 255.0), what);
    }

    fn opacity(&mut self, alpha: u8) {
        let _ = writeln!(self.0, "/{} gs", opacity_name(alpha));
    }

    fn path(&mut self, points: &[(f32, f32)], page_h_pt: f32) {
        for (i, &(x, y)) in points.iter().enumerate() {
            let to = [x * PT_PER_MM, page_h_pt - y * PT_PER_MM];
            self.put(&to, if i == 0 { "m" } else { "l" });
        }
    }

    /// The strokes of a page: markers first, as they lie under the pens.
    pub fn strokes(
        &mut self,
        strokes: &[Stroke],
        page_h_pt: f32,
        ocg_tags: &HashMap<uuid::Uuid, String>,
    ) {
        for markers in [true, false] {
            for stroke in strokes {
                if (stroke.tool == PenTool::Highlighter) != markers {
                    continue;
                }
                let tag = stroke.layer_id.and_then(|id| ocg_tags.get(&id));
                if let Some(tag) = tag {
                    let _ = writeln!(self.0, "/OC /{tag} BDC");
                }
                self.stroke(stroke, page_h_pt);
                if tag.is_some() {
                    self.put(&[], "EMC");
                }
            }
        }
    }

    pub fn stroke(&mut self, stroke: &Stroke, page_h_pt: f32) {
        let samples = &stroke.samples;
        let Some(start) = samples.first() else {
            return;
        };
        let c = stroke.color;
        if let Some(fill) = stroke.fill_color() {
            self.colour(c, "rg");
            self.opacity(fill.a);
            self.path(&centre_line(stroke), page_h_pt);
            self.put(&[], "f");
        }
        self.opacity(c.a);
        self.colour(c, "RG");
        if stroke.dash != DashStyle::Solid && samples.len() >= 2 {
            self.put(&[stroke.base_width_mm * PT_PER_MM], "w");
            let line = centre_line(stroke);
            let width = stroke.base_width_mm;
            for dash in crate::model::shapes::apply_dash(&line, false, stroke.dash, width) {
                self.path(&dash, page_h_pt);
            }
            self.put(&[], "S");
            return;
        }
        let width = |i| {
            let base = stroke.base_width_mm;
            2. * PT_PER_MM * compute_sample_radius_mm(stroke.tool, base, samples, i)
        };
        let at = |i: usize| {
            let s = &samples[i.min(samples.len() - 1)];
            [s.x * PT_PER_MM, page_h_pt - s.y * PT_PER_MM]
        };
        let first = [start.x * PT_PER_MM, page_h_pt - start.y * PT_PER_MM];
        let mut here = width(0);
        // See-through paths are painted in one go, or their joints would come out darker.
        let varies = samples.len() > 2 && !stroke.tool.is_highlighter() && c.a == 255;
        if !varies {
            self.put(&[here], "w");
            self.put(&first, "m");
        }
        match samples.len() {
            1 => self.put(&[first[0] + 0.1, first[1]], "l"),
            2 => self.put(&at(1), "l"),
            n => {
                let mut last = None;
                for i in 0..n - 1 {
                    let (p0, p1, p2, p3) = (at(i.saturating_sub(1)), at(i), at(i + 1), at(i + 2));
                    if varies {
                        let next = width(i + 1);
                        let wide = (here + next) * 0.5;
                        here = next;
                        // Parts of the same width stay one line.
                        let same = (wide * 1000.0).round() as i64;
                        if last != Some(same) {
                            if last.is_some() {
                                self.put(&[], "S");
                            }
                            self.put(&[wide], "w");
                            self.put(&p1, "m");
                            last = Some(same);
                        }
                    }
                    // A Catmull-Rom segment is exactly this cubic curve.
                    let curve = [
                        p1[0] + (p2[0] - p0[0]) / 6.0,
                        p1[1] + (p2[1] - p0[1]) / 6.0,
                        p2[0] - (p3[0] - p1[0]) / 6.0,
                        p2[1] - (p3[1] - p1[1]) / 6.0,
                        p2[0],
                        p2[1],
                    ];
                    self.put(&curve, "c");
                }
            }
        }
        self.put(&[], "S");
    }
}

/// The content of one page: what lies under the ink, the ink, and what lies over it.
pub(super) struct Sheet<'a> {
    pub id: ObjectId,
    pub under: Vec<Operation>,
    pub strokes: &'a [Stroke],
    pub over: Vec<Operation>,
    pub height_pt: f32,
}

impl Sheet<'_> {
    fn stream(&mut self, ocg_tags: &HashMap<uuid::Uuid, String>) -> Result<Stream, String> {
        let text = |operations| {
            let content = Content { operations };
            content.encode().map_err(|e| e.to_string())
        };
        let mut all = Commands(text(std::mem::take(&mut self.under))?);
        all.0.push(b'\n');
        all.strokes(self.strokes, self.height_pt, ocg_tags);
        all.0.extend(text(std::mem::take(&mut self.over))?);
        let mut dict = Dictionary::new();
        Ok(match flate_compress(&all.0) {
            Some(small) if small.len() + 19 < all.0.len() => {
                dict.set("Filter", "FlateDecode");
                Stream::new(dict, small)
            }
            _ => Stream::new(dict, all.0),
        })
    }
}

/// Writes every page on all cores and puts the results into the document.
pub(super) fn write_sheets(
    doc: &mut Document,
    mut sheets: Vec<Sheet>,
    ocg_tags: &HashMap<uuid::Uuid, String>,
) -> Result<(), String> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = cores.min(sheets.len()).max(1);
    let waiting = std::sync::Mutex::new(sheets.iter_mut());
    let done = std::thread::scope(|s| {
        let work = || {
            let mut done = Vec::new();
            loop {
                let next = waiting.lock().unwrap_or_else(|e| e.into_inner()).next();
                let Some(sheet) = next else {
                    return Ok::<_, String>(done);
                };
                done.push((sheet.id, sheet.stream(ocg_tags)?));
            }
        };
        let others: Vec<_> = (1..threads).map(|_| s.spawn(work)).collect();
        let mut done = work()?;
        for other in others {
            done.extend(other.join().map_err(|_| "Failed to export PDF")??);
        }
        Ok::<_, String>(done)
    })?;
    for (id, stream) in done {
        doc.objects.insert(id, Object::Stream(stream));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ink::StrokeSample;

    #[test]
    fn numbers_are_short_and_exact() {
        let mut c = Commands::default();
        c.put(&[0.0, 1.5, -0.25, 100.0, 12.3456, -0.0004, f32::NAN], "x");
        let text = String::from_utf8(c.0).unwrap();
        assert_eq!(text, "0 1.5 -0.25 100 12.346 0 0 x\n");
    }

    #[test]
    fn a_line_of_one_width_stays_in_one_piece() {
        let line = |pressure: fn(usize) -> f32| {
            let samples = (0..6).map(|i| StrokeSample {
                x: i as f32 * 4.0,
                y: 10.0,
                pressure: pressure(i),
                ..Default::default()
            });
            let stroke = Stroke {
                tool: PenTool::FountainPen,
                samples: std::sync::Arc::new(samples.collect()),
                ..Default::default()
            };
            let mut c = Commands::default();
            c.stroke(&stroke, 800.0);
            let text = String::from_utf8(c.0).unwrap();
            let count = |what: &str| text.lines().filter(|l| l.ends_with(what)).count();
            (count(" c"), count(" m"), count("S"))
        };
        let (curves, parts, painted) = line(|_| 0.5);
        assert_eq!(curves, 5);
        assert!(parts < 5 && parts == painted, "{parts} {painted}");
        let (curves, parts, painted) = line(|i| 0.1 + 0.15 * i as f32);
        assert_eq!((curves, parts, painted), (5, 5, 5));
    }
}
