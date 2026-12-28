//! The recognition pipeline: one pass over a page in which every engine does only what it is best
//! at. PP-OCRv6 finds and reads all lines; the others are consulted for the lines it cannot
//! handle, and [`crate::arbitrate`] decides whose reading stands.
use std::sync::Arc;
use std::time::{Duration, Instant};

use fusion_ocr_backends::manifest::{
    MODEL_LANGUAGE_PACKS, MODEL_PPFORMULANET_M, MODEL_PPOCR_V6_SMALL, MODEL_TEXTELLER,
    MODEL_TROCR_HANDWRITING, MODEL_UVDOC,
};
use fusion_ocr_backends::{
    normalize_latex, LineRecognizer, RecognitionOutput, Script, ScriptEngine, TesseractEngine,
    TextDetector,
};
use fusion_ocr_core::Point2D;
use fusion_ocr_core::{
    Affine, CancellationToken, FeatureReadyState, ImageBuffer, LineStyle, OcrProfile, Quad,
    RecognizedLine, RecognizedText, RecognizedWord, Rect, Result, SourceEngine, Telemetry,
};
use fusion_ocr_preprocess::{
    compute_crop_hash, crop_line, estimate_text_angle, rotate_expand, rotate_quarter,
    sauvola_binarize, split_word_spans, strip_ruled_paper, to_dark_on_light, warp_quad, Bend,
    LineBox, Mesh, PageMap,
};

use fusion_ocr_vlm::{PaddleOcrVlClient, VlmTask};

use crate::arbitrate::{
    density, explained_confidence, foreign_runs, from_words, is_mathematical, is_suspicious,
    latex_is_text, looks_like_data, looks_like_math, merge_readings, script_fit, similarity, words,
    Verdict, Word,
};
use crate::classifier::StylePrediction;
use crate::engine::FusionOcrEngine;
use crate::formula::{find_formulas, formula_filling_page, Formula, Piece};
use crate::fusion::sort_and_merge_lines;

/// Reading of one line crop; positions are relative to the crop, so it can be cached and reused
/// when the line moves.
#[derive(Debug, Clone)]
pub(crate) struct LineReading {
    out: RecognitionOutput,
    source: SourceEngine,
    style: LineStyle,
    style_confidence: f32,
    /// Similarity in `[0, 1]` when a second reader also read this line.
    agreement: Option<f32>,
}

struct PreparedLine {
    quad: Quad,
    color: ImageBuffer,
    bin: ImageBuffer,
    hash: u64,
    style: StylePrediction,
}

impl PreparedLine {
    fn explained(&self, out: &RecognitionOutput) -> f32 {
        explained_confidence(out, self.color.width, self.color.height)
    }

    fn suspicious(&self, out: &RecognitionOutput) -> bool {
        is_suspicious(out, self.color.width, self.color.height)
    }
}

/// A page read by the fast engines.
struct PageReading {
    bin: ImageBuffer,
    lines: Vec<PreparedLine>,
    readings: Vec<LineReading>,
    formulas: Vec<Formula>,
    /// Lines that did not come from the cache.
    fresh: Vec<usize>,
}

/// A recognized page still in the coordinates of the straightened working image.
pub(crate) struct Analysis {
    pub lines: Vec<RecognizedLine>,
    /// Maps working-image coordinates to the caller's image.
    pub back: PageMap,
    /// Binarized working image, for structure detection.
    pub bin: ImageBuffer,
    pub angle: f32,
    pub telemetry: Telemetry,
}

impl Analysis {
    pub fn into_text(mut self) -> RecognizedText {
        for line in &mut self.lines {
            map_line(line, &self.back);
        }
        let mut res = RecognizedText::new(self.lines, Some(self.angle));
        res.telemetry = self.telemetry;
        res
    }
}

pub(crate) fn map_line(line: &mut RecognizedLine, m: &PageMap) {
    line.quad = line.quad.map(|p| m.apply(p));
    line.rect = line.quad.bounding_rect();
    for w in &mut line.words {
        w.quad = w.quad.map(|p| m.apply(p));
        w.rect = w.quad.bounding_rect();
    }
}

/// Pictures read by the VLM sidecar per page in the balanced profile, each with one formula or
/// several lines.
const MAX_VLM_READS: usize = 6;
const LINES_PER_PICTURE: usize = 4;
/// PP-OCRv6 confidence that handwriting hardly ever reaches.
const SURELY_PRINT: f32 = 0.985;
/// How long a missing sidecar is not looked for again, since looking takes time.
const SIDECAR_RETRY: Duration = Duration::from_secs(10);
/// TexTeller confidence from which it reads formulas better than the sidecar does.
const VLM_FORMULA_LIMIT: f32 = 0.95;
/// A script reading this good is taken without trying further scripts.
const SCRIPT_CERTAIN: f32 = 0.75;
/// Weakest script reading worth preferring over a doubtful PP-OCRv6 one.
const SCRIPT_PLAUSIBLE: f32 = 0.45;

/// Weakest TrOCR reading worth looking at. Below this it was mostly invented: of 180 lines in French,
/// German and Vietnamese 134 fell under it, but only one of 60 English ones.
const TROCR_PLAUSIBLE: f32 = 0.70;

/// Similarity two readings of the same line reach unless one of them is invented.
const RELATED: f32 = 0.40;
/// Characters per line height of width. Cursive reaches 7; inventions run to 12 and more.
const MAX_DENSITY: f32 = 8.0;
/// PP-OCRv6 confidence below which its text says nothing about what the line holds. The sidecar was
/// right about all 42 handwritten tuning lines it read differently.
const READABLE: f32 = 0.70;

/// Engines able to read each script, in order of preference.
type InstalledScripts = Vec<(Script, Vec<Arc<dyn ScriptEngine>>)>;

struct ScriptReading {
    script: Script,
    fit: f32,
    out: RecognitionOutput,
    source: SourceEngine,
}

/// How often UVDoc looks at a page in a photo.
const SHEET_PASSES: usize = 3;

/// A page turned the right way up, as read by the fast recognizer.
struct Upright {
    page: ImageBuffer,
    /// Maps `page` to the caller's image.
    back: PageMap,
    angle: f32,
    read: PageReading,
}

impl Upright {
    /// Amount of text that was read with some certainty.
    fn legible(&self) -> f32 {
        let sure = |r: &&LineReading| r.out.confidence > 0.6;
        self.read
            .readings
            .iter()
            .filter(sure)
            .map(|r| r.out.confidence * r.out.text.trim().chars().count() as f32)
            .sum()
    }

    /// The text with some margin, as a mesh on the caller's image; the whole image if hardly any
    /// text was read.
    fn text_frame(&self, max_side: u32) -> Option<Mesh> {
        let (w, h) = (self.page.width as f32 - 1.0, self.page.height as f32 - 1.0);
        let mut sheet = Rect::new(0.0, 0.0, w, h);
        let boxes = self.read.lines.iter().map(|l| l.quad.bounding_rect());
        if self.legible() >= 20.0 {
            if let Some(text) = boxes.reduce(|a, b| a.union(&b)) {
                let (mx, my) = (0.06 * text.width, 0.06 * text.height);
                let (l, t) = ((text.x - mx).max(0.0), (text.y - my).max(0.0));
                sheet = Rect::new(
                    l,
                    t,
                    (text.right() + mx).min(w) - l,
                    (text.bottom() + my).min(h) - t,
                );
            }
        }
        let (l, t, r, b) = (sheet.x, sheet.y, sheet.right(), sheet.bottom());
        let corners =
            [(l, t), (r, t), (l, b), (r, b)].map(|(x, y)| self.back.apply(Point2D::new(x, y)));
        Mesh::new(corners.to_vec(), 2, max_side)
    }
}

/// Whether the upper or lower edge of the image may run through a line.
fn touches_edge(line: &PreparedLine, height: f32) -> bool {
    let b = line.quad.bounding_rect();
    b.y <= 1.5 || b.y + b.height >= height - 1.5
}

/// Slices of lines at the edge of the image, which would be read as nonsense. Only lines next to
/// whole ones are judged, since a crop of a single line may well be tight.
fn cut_off(lines: &[PreparedLine], readings: &[LineReading], height: f32) -> Vec<usize> {
    let tall = |l: &PreparedLine| l.color.height as f32;
    let mut whole: Vec<f32> = (0..lines.len())
        .filter(|&i| !touches_edge(&lines[i], height) && readings[i].out.confidence > 0.6)
        .map(|i| tall(&lines[i]))
        .collect();
    whole.sort_by(f32::total_cmp);
    let Some(&usual) = whole.get(whole.len() / 2) else {
        return Vec::new();
    };
    (0..lines.len())
        .filter(|&i| {
            let sure = readings[i].out.confidence;
            touches_edge(&lines[i], height)
                && (sure < 0.80 || sure < 0.95 && tall(&lines[i]) < 0.6 * usual)
        })
        .collect()
}

/// For single-line strips, return the full ink bounding box if detected boxes cover < 35% of it.
fn full_strip_box(page: &ImageBuffer, quads: &[Quad]) -> Option<Quad> {
    let (w, h) = (page.width, page.height);
    let mut lumas: Vec<u8> = Vec::with_capacity(((w / 4) * (h / 4)) as usize);
    for y in (0..h).step_by(4) {
        for x in (0..w).step_by(4) {
            lumas.push(page.luma_at(x, y));
        }
    }
    if lumas.is_empty() {
        return None;
    }
    lumas.sort_unstable();
    let paper = lumas[lumas.len() * 9 / 10];
    let thresh = paper.saturating_sub(15);
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0u32, h, 0u32);
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            if page.luma_at(x, y) < thresh {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let ink_w = (x1 - x0 + 1) as f32;
    let max_det_w = quads
        .iter()
        .map(|q| q.bounding_rect().width)
        .fold(0.0f32, f32::max);
    if max_det_w >= 0.35 * ink_w || (max_det_w > 0.0 && ink_w < 2.0 * max_det_w) {
        return None;
    }
    let px0 = x0.saturating_sub(4) as f32;
    let py0 = y0.saturating_sub(4) as f32;
    let px1 = (x1 + 5).min(w) as f32;
    let py1 = (y1 + 5).min(h) as f32;
    Some(Quad::from_rect(Rect::new(px0, py0, px1 - px0, py1 - py0)))
}

/// Isolated low-confidence 1-character specks beside normal lines.
fn drop_specks(lines: &[PreparedLine], readings: &[LineReading]) -> Vec<usize> {
    let mut normal: Vec<f32> = lines
        .iter()
        .zip(readings)
        .filter(|(_, r)| {
            r.out.text.chars().filter(|c| !c.is_whitespace()).count() >= 2
                && r.out.confidence >= 0.70
        })
        .map(|(l, _)| l.color.height as f32)
        .collect();
    if normal.len() < 2 {
        return Vec::new();
    }
    normal.sort_by(f32::total_cmp);
    let usual = normal[normal.len() / 2];
    (0..lines.len())
        .filter(|&i| {
            let (w, h) = (lines[i].color.width as f32, lines[i].color.height as f32);
            let chars = readings[i]
                .out
                .text
                .chars()
                .filter(|c| !c.is_whitespace())
                .count();
            w < 0.75 * usual && h < 0.75 * usual && chars <= 1 && readings[i].out.confidence < 0.88
        })
        .collect()
}

/// Whether an image is a photo rather than a scan, a screenshot or an exported page, whose
/// background has the same brightness everywhere.
fn is_photo(img: &ImageBuffer) -> bool {
    let mut tones = [0u32; 32];
    let step = (img.width.max(img.height) / 400).max(1) as usize;
    let mut all = 0;
    for y in (0..img.height).step_by(step) {
        for x in (0..img.width).step_by(step) {
            tones[img.luma_at(x, y) as usize / 8] += 1;
            all += 1;
        }
    }
    let common = tones.windows(2).map(|w| w[0] + w[1]).max().unwrap_or(0);
    (common as f32) < 0.6 * all as f32
}

impl FusionOcrEngine {
    pub(crate) fn analyse(
        &mut self,
        image: &ImageBuffer,
        cancel: &CancellationToken,
    ) -> Result<Analysis> {
        let t_total = Instant::now();
        let mut tm = Telemetry::default();
        cancel.check()?;
        let scaled = image.downscale_to_fit(self.config.max_image_dimension)?;
        let back = PageMap::from(Affine::scale(scaled.scale_x, scaled.scale_y));
        let mut found = self.read_upright(scaled.image, back, &mut tm, cancel)?;
        if let Some(sheet) = self.find_sheet(image, &found, &mut tm)? {
            let flat = self.read_upright(sheet.flatten(image)?, sheet.into(), &mut tm, cancel)?;
            if flat.legible() > found.legible() {
                found = flat;
                tm.page_flattened = true;
            }
        }
        let Upright {
            page,
            back,
            angle,
            mut read,
        } = found;

        // The slow engines run once the page is known to be the right way up.
        self.refine(&page, &mut read, &mut tm, cancel)?;

        let t = Instant::now();
        let bin = read.bin;
        let lines: Vec<RecognizedLine> = read
            .lines
            .iter()
            .zip(read.readings)
            .filter(|(_, r)| !r.out.text.trim().is_empty())
            .map(|(p, r)| self.build_line(p, r))
            .filter(|l| {
                if matches!(l.style, LineStyle::MathDisplay | LineStyle::MathInline) {
                    return true;
                }
                let avg = l.avg_confidence();
                let chars = l.text.chars().filter(|c| !c.is_whitespace()).count();
                !(avg < 0.35 || (avg < 0.48 && chars <= 4))
            })
            .collect();
        let lines = sort_and_merge_lines(lines, self.config.nms_iou_threshold);
        tm.fusion_ms = ms(t);
        // PP-FormulaNet alone is larger than the default budget, so it goes again after the page.
        let evicted = self.registry.evict_until_free(0);
        self.release_models(&evicted);
        tm.total_ms = ms(t_total);
        Ok(Analysis {
            lines,
            back,
            bin,
            angle,
            telemetry: tm,
        })
    }

    /// In a photo, the sheet of paper that holds the text read so far.
    fn find_sheet(
        &mut self,
        image: &ImageBuffer,
        found: &Upright,
        tm: &mut Telemetry,
    ) -> Result<Option<Mesh>> {
        if !self.uvdoc.has_weights() || !self.config.enable_preprocess || !is_photo(image) {
            return Ok(None);
        }
        let t = Instant::now();
        let Some(start) = found.text_frame(self.config.max_image_dimension) else {
            return Ok(None);
        };
        self.use_model(MODEL_UVDOC)?;
        let sheet =
            self.uvdoc
                .find_sheet(image, start, SHEET_PASSES, self.config.max_image_dimension)?;
        tm.preprocess_ms += ms(t);
        Ok(sheet)
    }

    /// Straighten a page, turn it the right way up and read it with the fast recognizer.
    fn read_upright(
        &mut self,
        mut page: ImageBuffer,
        mut back: PageMap,
        tm: &mut Telemetry,
        cancel: &CancellationToken,
    ) -> Result<Upright> {
        // Straighten the page and remove notebook ruling.
        let t = Instant::now();
        let mut angle = 0.0;
        if self.config.enable_preprocess {
            // Ruling confuses the angle estimate, so measure on the cleaned page. Recognition
            // copes with horizontal lines better than with the gaps their removal leaves, but
            // needs square grids gone.
            let clean = strip_ruled_paper(&page)?;
            let measure = clean.as_ref().map_or(&page, |c| &c.image);
            angle = estimate_text_angle(
                &sauvola_binarize(&to_dark_on_light(measure)?, 15, 0.22)?,
                15.0,
            );
            let mut cleaned = false;
            if let Some(c) = clean.filter(|c| c.is_grid) {
                page = c.image;
                cleaned = true;
            }
            if angle.abs() >= 0.5 {
                let (rotated, m) = rotate_expand(&page, -angle)?;
                (page, back) = (rotated, back.after(&m));
                if !cleaned {
                    if let Some(c) = strip_ruled_paper(&page)?.filter(|c| c.is_grid) {
                        page = c.image;
                    }
                }
            } else {
                angle = 0.0;
            }
        }
        tm.preprocess_ms += ms(t);
        cancel.check()?;

        let t = Instant::now();
        // Curved lines would mislead the orientation check, so flatten first. A page lying on its
        // side shows its curves only once it is turned.
        let mut boxes = self.detect_flattened(&mut page, &mut back)?;
        let turns = self.quarter_turns(&page, &boxes, tm)?;
        if turns != 0 {
            let (rotated, m) = rotate_quarter(&page, turns)?;
            (page, back) = (rotated, back.after(&m));
            angle += [0.0, 90.0, 180.0, -90.0][turns as usize];
            boxes = self.detect_flattened(&mut page, &mut back)?;
        }
        tm.detect_ms += ms(t);
        cancel.check()?;

        let mut read = self.read_page(&page, &boxes, tm, cancel)?;
        // The orientation classifier can miss an upside-down page. If hardly anything was
        // readable, try the other way up and keep whichever reads better.
        if turns == 0 && self.ppocr.has_weights() {
            let quality = page_quality(&read.lines, &read.readings);
            if quality.is_some_and(|q| q < 0.65) {
                let (rotated, m) = rotate_quarter(&page, 2)?;
                let (boxes, _) = self.detect_lines(&rotated)?;
                let flipped = self.read_page(&rotated, &boxes, tm, cancel)?;
                if page_quality(&flipped.lines, &flipped.readings) > quality.map(|q| q + 0.10) {
                    read = flipped;
                    page = rotated;
                    back = back.after(&m);
                    angle += 180.0;
                }
            }
        }
        Ok(Upright {
            page,
            back,
            angle,
            read,
        })
    }

    fn read_page(
        &mut self,
        page: &ImageBuffer,
        boxes: &[Quad],
        tm: &mut Telemetry,
        cancel: &CancellationToken,
    ) -> Result<PageReading> {
        let t = Instant::now();
        let gray = to_dark_on_light(page)?;
        let bin = if self.config.enable_preprocess {
            // Structure detection must not see notebook lines.
            let gray = strip_ruled_paper(&gray)?.map_or(gray, |c| c.image);
            sauvola_binarize(&gray, 15, 0.22)?
        } else {
            gray
        };
        let lines = self.prepare_lines(page, &bin, boxes, cancel)?;
        tm.classify_ms += ms(t);
        let t = Instant::now();
        let (mut readings, formulas, mut fresh) = self.read_lines(&lines, &bin, tm, cancel)?;
        let cut = cut_off(&lines, &readings, page.height as f32);
        // An empty text leaves no line on the page, while the numbering of the lines stays valid.
        cut.iter()
            .for_each(|&i| readings[i].out = RecognitionOutput::default());
        fresh.retain(|i| !cut.contains(i));
        let specks = drop_specks(&lines, &readings);
        specks
            .iter()
            .for_each(|&i| readings[i].out = RecognitionOutput::default());
        fresh.retain(|i| !specks.contains(i));
        tm.recognize_ms += ms(t);
        Ok(PageReading {
            bin,
            lines,
            readings,
            formulas,
            fresh,
        })
    }

    /// Bring in the specialised engines: formulas first, then the sidecar, then TrOCR for the lines
    /// that are still doubtful.
    fn refine(
        &mut self,
        page: &ImageBuffer,
        read: &mut PageReading,
        tm: &mut Telemetry,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let t = Instant::now();
        let mut replaced = vec![false; read.lines.len()];
        let mut found = Vec::new();
        let mut budget = match self.config.profile {
            OcrProfile::FastNote => 0,
            OcrProfile::BalancedNote => MAX_VLM_READS,
            _ => usize::MAX,
        };
        for f in std::mem::take(&mut read.formulas) {
            cancel.check()?;
            // The page was already read as a single formula.
            if f.lines.iter().any(|&i| replaced[i]) {
                continue;
            }
            if let Some(new) = self.read_formula_region(page, &read.bin, &f, &mut budget, tm)? {
                f.lines.iter().for_each(|&i| replaced[i] = true);
                found.push(new);
            }
        }
        if self.config.profile != OcrProfile::FastNote {
            let rest: Vec<usize> = read
                .fresh
                .iter()
                .copied()
                .filter(|&i| !replaced[i])
                .collect();
            self.read_with_vlm(
                &read.lines,
                &mut read.readings,
                &rest,
                &mut budget,
                tm,
                cancel,
            )?;
            self.read_handwriting(&read.lines, &mut read.readings, &rest, tm, cancel)?;
        }
        if self.config.enable_line_cache {
            for &i in &read.fresh {
                self.cache
                    .insert(read.lines[i].hash, read.readings[i].clone());
            }
        }
        let mut keep = replaced.iter().map(|r| !r);
        read.lines.retain(|_| keep.next().unwrap_or(true));
        let mut keep = replaced.iter().map(|r| !r);
        read.readings.retain(|_| keep.next().unwrap_or(true));
        for (line, reading) in found {
            read.lines.push(line);
            read.readings.push(reading);
        }
        tm.recognize_ms += ms(t);
        Ok(())
    }

    /// Note that a model is about to run, making room for it within the memory budget.
    fn use_model(&mut self, id: &str) -> Result<()> {
        let evicted = self.registry.touch(id)?;
        self.release_models(&evicted);
        Ok(())
    }

    pub(crate) fn release_models(&self, ids: &[String]) {
        for id in ids {
            match id.as_str() {
                MODEL_PPOCR_V6_SMALL => self.ppocr.release(),
                MODEL_LANGUAGE_PACKS => self.script_engines.iter().for_each(|e| e.release()),
                MODEL_TROCR_HANDWRITING => self.trocr.release(),
                MODEL_TEXTELLER => self.texteller.release(),
                MODEL_PPFORMULANET_M => self.formulanet.release(),
                MODEL_UVDOC => self.uvdoc.release(),
                _ => {}
            }
        }
    }

    /// Find the text lines, first flattening the page if they are curved.
    fn detect_flattened(&self, page: &mut ImageBuffer, back: &mut PageMap) -> Result<Vec<Quad>> {
        let (boxes, bend) = self.detect_lines(page)?;
        let Some(bend) = bend.filter(|_| self.config.enable_preprocess && !back.is_bent()) else {
            return Ok(boxes);
        };
        *page = bend.flatten(page)?;
        back.flatten(bend);
        Ok(self.detect_lines(page)?.0)
    }

    /// Boxes of the text lines, and how the page is bent if its lines are curved.
    fn detect_lines(&self, page: &ImageBuffer) -> Result<(Vec<Quad>, Option<Bend>)> {
        // The classical detector used without weights expects a binary image.
        let regions =
            if self.ppocr.has_weights() && is_photo(page) && page.width.max(page.height) > 1200 {
                self.ppocr.detect_with_side(page, 1280.0)?
            } else if self.ppocr.has_weights() || !self.config.enable_preprocess {
                self.ppocr.detect(page)?
            } else {
                self.ppocr
                    .detect(&sauvola_binarize(&to_dark_on_light(page)?, 15, 0.22)?)?
            };
        let mut heights: Vec<f32> = regions.iter().map(|r| r.thickness).collect();
        heights.sort_by(f32::total_cmp);
        let bend = heights.get(heights.len() / 2).and_then(|&h| {
            let centres: Vec<_> = regions.iter().map(|r| r.centre.clone()).collect();
            Bend::fit(&centres, page.width, page.height, h)
        });
        let mut quads: Vec<Quad> = regions.into_iter().map(|r| r.quad).collect();
        separate_lines(&mut quads);
        // On single-line strips, recover the full ink extent if the detector clipped faint cursive.
        if page.width > 4 * page.height && page.height <= 320 {
            if let Some(full) = full_strip_box(page, &quads) {
                quads = vec![full];
            }
        }
        Ok((quads, bend))
    }

    /// Clockwise quarter turns that make the page upright.
    fn quarter_turns(
        &mut self,
        page: &ImageBuffer,
        boxes: &[Quad],
        tm: &mut Telemetry,
    ) -> Result<u32> {
        if !self.ppocr.has_weights() || boxes.is_empty() {
            return Ok(0);
        }
        let mut longest: Vec<Quad> = boxes.to_vec();
        longest.sort_by(|a, b| b.area().total_cmp(&a.area()));
        let tall = |q: &Quad| {
            let r = q.bounding_rect();
            r.height > 2.0 * r.width
        };
        let tall_area: f32 = boxes.iter().filter(|q| tall(q)).map(Quad::area).sum();
        let sideways = tall_area > 0.6 * boxes.iter().map(Quad::area).sum::<f32>();

        let candidates: [u32; 2] = if sideways {
            longest.retain(tall);
            [3, 1]
        } else {
            longest.truncate(9);
            let crops: Vec<ImageBuffer> = longest
                .iter()
                .map(|q| crop_quad(page, q))
                .collect::<Result<_>>()?;
            if !self
                .ppocr
                .page_is_upside_down(&crops.iter().collect::<Vec<_>>())?
            {
                return Ok(0);
            }
            [0, 2]
        };
        // Let recognition settle it on a few lines, since the classifier alone is unreliable.
        longest.truncate(3);
        let mut views: Vec<(u32, Vec<ImageBuffer>, f32)> = Vec::new();
        for turns in candidates {
            let crops: Vec<ImageBuffer> = longest
                .iter()
                .map(|q| Ok(rotate_quarter(&crop_quad(page, q)?, turns)?.0))
                .collect::<Result<_>>()?;
            let (outs, calls) = self
                .ppocr
                .recognize_batch(&crops.iter().collect::<Vec<_>>(), "")?;
            tm.rec_batches += calls;
            let score: f32 = outs
                .iter()
                .zip(&crops)
                .map(|(o, c)| explained_confidence(o, c.width, c.height))
                .sum::<f32>()
                / crops.len() as f32;
            views.push((turns, crops, score));
        }
        // Text in a script PP-OCRv6 cannot read looks equally bad both ways, so ask the others.
        if views.iter().all(|v| v.2 < 0.88) {
            let installed = self.installed_scripts();
            for (_, crops, score) in &mut views {
                let best = probe_scripts(&installed, &crops.iter().take(2).collect::<Vec<_>>());
                let mean = best.iter().flatten().map(|r| r.fit).sum::<f32>() / best.len() as f32;
                *score = score.max(mean);
            }
        }
        let best = views
            .iter()
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .expect("two candidates");
        // Without clear evidence leave an upright page alone.
        Ok(if best.2 > views[0].2 + 0.05 {
            best.0
        } else {
            candidates[0]
        })
    }

    fn prepare_lines(
        &self,
        page: &ImageBuffer,
        bin: &ImageBuffer,
        boxes: &[Quad],
        cancel: &CancellationToken,
    ) -> Result<Vec<PreparedLine>> {
        let mut heights: Vec<f32> = boxes.iter().map(|q| q.bounding_rect().height).collect();
        heights.sort_by(f32::total_cmp);
        let typical = heights.get(heights.len() / 2).copied().unwrap_or(0.0);
        let prepare = |q: &Quad| -> Result<PreparedLine> {
            cancel.check()?;
            let r = q.bounding_rect();
            // Vertical text among horizontal lines is read turned on its side.
            let quad = if r.height > 2.5 * r.width && r.height > 2.0 * typical {
                Quad::new(q.top_right, q.bottom_right, q.bottom_left, q.top_left)
            } else {
                *q
            };
            let color = crop_quad(page, &quad)?;
            let bin = crop_quad(bin, &quad)?;
            Ok(PreparedLine {
                quad,
                hash: compute_crop_hash(&color),
                style: self.classifier.classify(&bin),
                color,
                bin,
            })
        };
        let workers = self.config.max_workers.max(1);
        if boxes.len() < 4 || workers == 1 {
            return boxes.iter().map(prepare).collect();
        }
        std::thread::scope(|s| {
            let handles: Vec<_> = boxes
                .chunks(boxes.len().div_ceil(workers))
                .map(|c| s.spawn(|| c.iter().map(&prepare).collect::<Result<Vec<_>>>()))
                .collect();
            let mut out = Vec::with_capacity(boxes.len());
            for h in handles {
                out.extend(h.join().map_err(|_| worker_panicked())??);
            }
            Ok(out)
        })
    }

    fn read_lines(
        &mut self,
        lines: &[PreparedLine],
        bin: &ImageBuffer,
        tm: &mut Telemetry,
        cancel: &CancellationToken,
    ) -> Result<(Vec<LineReading>, Vec<Formula>, Vec<usize>)> {
        let cache_on = self.config.enable_line_cache;
        let mut readings: Vec<Option<LineReading>> = lines
            .iter()
            .map(|l| cache_on.then(|| self.cache.get(l.hash)).flatten())
            .collect();
        let todo: Vec<usize> = (0..lines.len())
            .filter(|&i| readings[i].is_none())
            .collect();
        tm.cache_hits = lines.len() - todo.len();

        // Tier 0: PP-OCRv6 reads everything, in batches.
        self.use_model(MODEL_PPOCR_V6_SMALL)?;
        let hint = self
            .config
            .language_hints
            .first()
            .cloned()
            .unwrap_or_else(|| "en".into());
        let crops: Vec<&ImageBuffer> = todo.iter().map(|&i| &lines[i].color).collect();
        let (outs, calls) = self.ppocr.recognize_batch(&crops, &hint)?;
        tm.lines_ppocr = todo.len();
        tm.rec_batches += calls;
        for (&i, out) in todo.iter().zip(outs) {
            let style = match lines[i].style.style {
                // Pixel statistics alone mislabel clear print, so a confident read settles it.
                LineStyle::Handwritten if out.confidence < 0.90 => LineStyle::Handwritten,
                _ => LineStyle::Printed,
            };
            readings[i] = Some(LineReading {
                out,
                source: SourceEngine::PpOcrV6Small,
                style,
                style_confidence: lines[i].style.confidence,
                agreement: None,
            });
        }
        let mut readings: Vec<LineReading> = readings.into_iter().flatten().collect();
        cancel.check()?;

        // Pieces of formulas make no sense on their own, so keep them from the text engines. Long
        // unreadable lines are tried in other scripts first, because the horizontal strokes of
        // Hangul and Devanagari resemble fraction bars.
        let find = |readings: &[LineReading]| {
            let pieces: Vec<Piece> = lines
                .iter()
                .zip(readings)
                .map(|(l, r)| Piece {
                    rect: l.quad.bounding_rect(),
                    text: &r.out.text,
                    confidence: r.out.confidence,
                    foreign: l.color.width > 3 * l.color.height
                        && density(&r.out.text, l.color.width, l.color.height) < 0.8,
                    settled: matches!(
                        r.source,
                        SourceEngine::PpOcrLanguagePack
                            | SourceEngine::Tesseract
                            | SourceEngine::WindowsMediaOcr
                            | SourceEngine::WindowsAiTextRecognizer
                            | SourceEngine::TrOcr
                    ),
                })
                .collect();
            // On a page that reads well, an unclear scrap is dirt rather than a formula.
            let doubtful = pieces.iter().filter(|p| p.confidence < 0.95).count();
            let mut found = Vec::from_iter(formula_filling_page(bin, &pieces));
            found.extend(find_formulas(bin, &pieces));
            let mathematical = |i: usize| {
                pieces[i].text.contains('=')
                    || looks_like_math(pieces[i].text, pieces[i].confidence)
            };
            found.retain(|f| {
                f.certain
                    || doubtful * 3 >= pieces.len()
                    || f.lines.iter().any(|&i| mathematical(i))
            });
            found.retain(|f| !f.lines.iter().any(|&i| looks_like_data(pieces[i].text)));
            found
        };
        let with_formulas = self.config.profile != OcrProfile::FastNote
            && (self.texteller.has_weights() || self.formulanet.has_weights());
        let mut formulas = if with_formulas {
            find(&readings)
        } else {
            Vec::new()
        };
        let long = |i: usize| lines[i].color.width > 4 * lines[i].color.height;
        let outside = |formulas: &[Formula], i: usize| {
            !formulas.iter().any(|f| f.certain && f.lines.contains(&i))
        };

        let hinted = self.hinted_fallback_script();
        if self.config.profile != OcrProfile::FastNote || hinted.is_some() {
            let text: Vec<usize> = todo
                .iter()
                .copied()
                .filter(|&i| long(i) || outside(&formulas, i))
                .collect();
            self.read_other_scripts(lines, &mut readings, &text, hinted, tm, cancel)?;
            if with_formulas
                && readings
                    .iter()
                    .any(|r| r.source != SourceEngine::PpOcrV6Small)
            {
                formulas = find(&readings);
            }
        }
        Ok((readings, formulas, todo))
    }

    fn hinted_fallback_script(&self) -> Option<Script> {
        self.config
            .language_hints
            .iter()
            .filter_map(|h| Script::from_language_hint(h))
            .find(|s| Script::NEEDS_FALLBACK.contains(s))
    }

    /// Find the engines for scripts outside PP-OCRv6's character set on first use, because
    /// looking for Tesseract starts a process.
    fn script_engines(&mut self) -> Vec<Arc<dyn ScriptEngine>> {
        if !self.system_engines_checked {
            self.system_engines_checked = true;
            #[cfg(all(windows, feature = "winai"))]
            if let Ok(e) = fusion_ocr_backends::WindowsAiTextRecognizer::discover() {
                self.script_engines.push(Arc::new(e));
            }
            #[cfg(all(windows, feature = "winocr"))]
            if let Some(e) = fusion_ocr_backends::WindowsMediaOcrEngine::discover() {
                self.script_engines.push(Arc::new(e));
            }
            if self.config.enable_tesseract {
                if let Some(e) = TesseractEngine::discover() {
                    self.script_engines.push(Arc::new(e));
                }
            }
        }
        self.script_engines.clone()
    }

    fn installed_scripts(&mut self) -> InstalledScripts {
        let engines = self.script_engines();
        Script::NEEDS_FALLBACK
            .into_iter()
            .map(|s| {
                (
                    s,
                    engines
                        .iter()
                        .filter(|e| e.supports(s))
                        .cloned()
                        .collect::<Vec<_>>(),
                )
            })
            .filter(|(_, e)| !e.is_empty())
            .collect()
    }

    /// Re-read lines whose script PP-OCRv6 does not know.
    ///
    /// The script is found by trial: a few of the longest doubtful lines are read in every
    /// installed script and each keeps its best fit. Scripts found this way are then applied to
    /// the remaining lines, and lines that do not fit start another round, so pages mixing
    /// scripts work too.
    fn read_other_scripts(
        &mut self,
        lines: &[PreparedLine],
        readings: &mut [LineReading],
        todo: &[usize],
        hinted: Option<Script>,
        tm: &mut Telemetry,
        cancel: &CancellationToken,
    ) -> Result<()> {
        if !self.ppocr.has_weights() {
            return Ok(());
        }
        // PP-OCRv6 has Greek letters but no accented ones, which it drops silently.
        let partial_greek = |r: &LineReading| {
            Script::dominant(&r.out.text) == Some(Script::Greek)
                && !looks_like_math(&r.out.text, r.out.confidence)
        };
        let mut open: Vec<usize> = todo
            .iter()
            .copied()
            .filter(|&i| {
                hinted.is_some()
                    || partial_greek(&readings[i])
                    || lines[i].suspicious(&readings[i].out)
            })
            .collect();
        if open.is_empty() {
            return Ok(());
        }
        let installed = self.installed_scripts();
        self.use_model(MODEL_LANGUAGE_PACKS)?;
        open.sort_by_key(|&i| {
            std::cmp::Reverse(lines[i].color.width / lines[i].color.height.max(1))
        });

        let mut best: Vec<Option<ScriptReading>> = lines.iter().map(|_| None).collect();
        let keep_best = |slot: &mut Option<ScriptReading>, new: ScriptReading| {
            if slot.as_ref().is_none_or(|b| new.fit > b.fit) {
                *slot = Some(new);
            }
        };
        // Read every open line in one script; lines that fit well are done.
        let apply =
            |script: Script, open: &mut Vec<usize>, best: &mut Vec<Option<ScriptReading>>| {
                let crops: Vec<&ImageBuffer> = open.iter().map(|&i| &lines[i].color).collect();
                for (&i, r) in open.iter().zip(read_in_script(&installed, script, &crops)) {
                    keep_best(&mut best[i], r);
                }
                open.retain(|&i| best[i].as_ref().is_none_or(|b| b.fit < SCRIPT_CERTAIN));
            };
        // Start with the hinted or most recently seen script; it is usually right.
        if let Some(s) = hinted.or(self.page_script) {
            apply(s, &mut open, &mut best);
        }
        let mut misses = 0;
        while !open.is_empty() && misses < 2 {
            cancel.check()?;
            let sample: Vec<usize> = open.drain(..open.len().min(3)).collect();
            let crops: Vec<&ImageBuffer> = sample.iter().map(|&i| &lines[i].color).collect();
            let mut found: Vec<Script> = Vec::new();
            for (&i, r) in sample.iter().zip(probe_scripts(&installed, &crops)) {
                let Some(r) = r else { continue };
                if r.fit >= 0.60 && !found.contains(&r.script) {
                    found.push(r.script);
                }
                keep_best(&mut best[i], r);
            }
            misses += usize::from(found.is_empty());
            for s in found {
                if !open.is_empty() {
                    apply(s, &mut open, &mut best);
                }
            }
        }

        let better: Vec<(usize, ScriptReading)> = best
            .into_iter()
            .enumerate()
            .filter_map(|(i, b)| Some((i, b?)))
            .filter(|(i, b)| {
                let c = &lines[*i].color;
                let non_ws = b.out.text.chars().filter(|ch| !ch.is_whitespace()).count();
                // Reject 1-2 char non-Latin hallucinations on wide crops or single-line strips.
                if b.script != Script::Latin
                    && non_ws < 3
                    && (lines.len() == 1
                        || (c.width > 2 * c.height
                            && density(&b.out.text, c.width, c.height) < 0.35))
                {
                    return false;
                }
                let base = lines[*i].explained(&readings[*i].out)
                    * if partial_greek(&readings[*i]) {
                        0.6
                    } else {
                        1.0
                    };
                b.fit >= SCRIPT_PLAUSIBLE && b.fit > base
            })
            .collect();
        // Specks and stamps on a readable page resemble a letter or two of some script.
        let readable = readings
            .iter()
            .filter(|r| r.source == SourceEngine::PpOcrV6Small && r.out.confidence >= 0.95)
            .count();
        let letters = |s: Script| -> usize {
            let of = |b: &ScriptReading| {
                b.out
                    .text
                    .chars()
                    .filter(|&c| Script::of_char(c) == Some(s))
                    .count()
            };
            better
                .iter()
                .filter(|(_, b)| b.script == s)
                .map(|(_, b)| of(b))
                .sum()
        };
        let stray: Vec<Script> = Script::NEEDS_FALLBACK
            .into_iter()
            .filter(|&s| readable >= 3 && letters(s) < 8)
            .collect();
        let mut tally: Vec<(Script, usize)> = Vec::new();
        for (i, b) in better {
            if stray.contains(&b.script) {
                continue;
            }
            match tally.iter_mut().find(|t| t.0 == b.script) {
                Some(t) => t.1 += 1,
                None => tally.push((b.script, 1)),
            }
            accept(&mut readings[i], b.out, b.source);
        }

        // Short lines of look-alike letters pass the doubt test on their own. When the page is
        // mostly in one such script, check the remaining lines against it too.
        if let Some(&(script, n)) = tally.iter().max_by_key(|t| t.1) {
            // Greek letters resemble Cyrillic and Latin ones too much to try them first on the next page.
            self.page_script = Some(script).filter(|&s| s != Script::Greek);
            let rest: Vec<usize> = todo
                .iter()
                .copied()
                .filter(|&i| readings[i].source == SourceEngine::PpOcrV6Small)
                .filter(|&i| readings[i].out.text.chars().any(char::is_alphabetic))
                .collect();
            if n * 2 >= todo.len() && !rest.is_empty() {
                let crops: Vec<&ImageBuffer> = rest.iter().map(|&i| &lines[i].color).collect();
                for (&i, r) in rest.iter().zip(read_in_script(&installed, script, &crops)) {
                    if r.fit + 0.10 > lines[i].explained(&readings[i].out) {
                        accept(&mut readings[i], r.out, r.source);
                    }
                }
            }
        }
        self.reread_latin_words(lines, readings, todo, tm)?;
        tm.lines_script_fallback = todo
            .iter()
            .filter(|&&i| readings[i].source != SourceEngine::PpOcrV6Small)
            .count();
        let engines = self.script_engines();
        self.vote_on_doubtful_latin(lines, readings, todo, &engines, tm)
    }

    #[allow(clippy::type_complexity)]
    /// Names, brands and code inside a line of another script: cut out the words the script
    /// engine failed on and read them with PP-OCRv6, which is reliable once they stand alone.
    fn reread_latin_words(
        &mut self,
        lines: &[PreparedLine],
        readings: &mut [LineReading],
        todo: &[usize],
        tm: &mut Telemetry,
    ) -> Result<()> {
        let mut jobs: Vec<(usize, std::ops::Range<usize>, (f32, f32), ImageBuffer)> = Vec::new();
        for &i in todo {
            if matches!(
                readings[i].source,
                SourceEngine::PpOcrV6Small | SourceEngine::Fusion
            ) {
                continue;
            }
            let ws = words(&readings[i].out);
            let c = &lines[i].color;
            for run in foreign_runs(&ws) {
                let ends = ws[run.clone()].iter().filter_map(|w| w.span);
                let (a, b) = ends.fold((1.0f32, 0.0f32), |(a, b), s| (a.min(s.0), b.max(s.1)));
                // Reach to the neighbouring words, since the failed engine's own boxes are off.
                let pad = 1.2 * c.height as f32 / c.width as f32;
                let before = run
                    .start
                    .checked_sub(1)
                    .and_then(|k| ws[k].span)
                    .map_or(0.0, |s| s.1);
                let after = ws.get(run.end).and_then(|w| w.span).map_or(1.0, |s| s.0);
                let (a, b) = ((a - pad).max(before.min(a)), (b + pad).min(after.max(b)));
                let x = (a * c.width as f32) as u32;
                let w = ((b - a) * c.width as f32) as u32;
                if b > a && w >= 8 {
                    let w = w.min(c.width - x);
                    jobs.push((i, run, (a, b), c.crop(x, 0, w, c.height)?));
                }
            }
        }
        if jobs.is_empty() {
            return Ok(());
        }
        let crops: Vec<&ImageBuffer> = jobs.iter().map(|j| &j.3).collect();
        let (outs, calls) = self.ppocr.recognize_batch(&crops, "")?;
        tm.rec_batches += calls;
        // Splice from the right so that earlier ranges stay valid.
        for ((i, run, (a, b), crop), out) in jobs.iter().zip(&outs).rev() {
            let old: usize = words(&readings[*i].out)[run.clone()]
                .iter()
                .map(|w| w.text.chars().count())
                .sum();
            let count = |keep: &dyn Fn(char) -> bool| out.text.chars().filter(|&c| keep(c)).count();
            // Letters shared with Cyrillic and Greek prove nothing: "oee" is what is left of "более".
            let distinct = count(&|c| {
                Script::of_char(c) == Some(Script::Latin) && !"aceopxyABCEHKMOPTX".contains(c)
            });
            if distinct == 0
                || count(&char::is_alphabetic) < 2
                || count(&|c| !c.is_whitespace()) * 10 < old * 8
                || out.confidence < 0.90
                || density(&out.text, crop.width, crop.height) < 0.8
                || Script::Latin.purity(&out.text) < 0.99
            {
                continue;
            }
            let mut ws = words(&readings[*i].out);
            let place = |u: f32| a + (b - a) * u;
            let new = words(out).into_iter().map(|w| Word {
                span: w.span.map(|(u0, u1)| (place(u0), place(u1))),
                ..w
            });
            ws.splice(run.clone(), new);
            readings[*i].out = from_words(&ws);
            tm.lines_voted += 1;
        }
        Ok(())
    }

    /// Give low-confidence Latin lines a second reading and vote word by word.
    fn vote_on_doubtful_latin(
        &mut self,
        lines: &[PreparedLine],
        readings: &mut [LineReading],
        todo: &[usize],
        engines: &[Arc<dyn ScriptEngine>],
        tm: &mut Telemetry,
    ) -> Result<()> {
        // TrOCR is the better second opinion for handwriting when it is installed.
        if self.trocr.has_weights() {
            return Ok(());
        }
        let Some(engine) = engines.iter().find(|e| e.supports(Script::Latin)) else {
            return Ok(());
        };
        let pick: Vec<usize> = todo
            .iter()
            .copied()
            .filter(|&i| {
                let r = &readings[i];
                r.source == SourceEngine::PpOcrV6Small
                    && r.out.confidence < 0.90
                    && Script::dominant(&r.out.text) == Some(Script::Latin)
            })
            .collect();
        if pick.is_empty() {
            return Ok(());
        }
        let crops: Vec<&ImageBuffer> = pick.iter().map(|&i| &lines[i].color).collect();
        let outs = engine
            .recognize_lines(&crops, Script::Latin)
            .unwrap_or_default();
        for (&i, other) in pick.iter().zip(&outs) {
            self.vote(&lines[i], &mut readings[i], other, engine.source(), tm);
        }
        Ok(())
    }

    fn vote(
        &self,
        line: &PreparedLine,
        r: &mut LineReading,
        other: &RecognitionOutput,
        source: SourceEngine,
        tm: &mut Telemetry,
    ) -> Verdict {
        let sim = similarity(&r.out.text, &other.text);
        r.agreement = Some(sim);
        let (out, verdict) = merge_readings(
            &r.out,
            other,
            line.color.width,
            line.color.height,
            &self.corrector,
        );
        r.out = out;
        match verdict {
            Verdict::Base => {}
            Verdict::Other => r.source = source,
            Verdict::Voted => {
                r.source = SourceEngine::Fusion;
                tm.lines_voted += 1;
            }
        }
        verdict
    }

    /// Read a formula as a whole; `None` leaves the pieces it was found in as they are.
    fn read_formula_region(
        &mut self,
        page: &ImageBuffer,
        bin: &ImageBuffer,
        f: &Formula,
        budget: &mut usize,
        tm: &mut Telemetry,
    ) -> Result<Option<(PreparedLine, LineReading)>> {
        let pad = (0.12 * f.rect.height).clamp(3.0, 16.0);
        let (x, y) = ((f.rect.x - pad).max(0.0), (f.rect.y - pad).max(0.0));
        let quad = Quad::from_rect(Rect::new(
            x,
            y,
            (f.rect.right() + pad).min(page.width as f32) - x,
            (f.rect.bottom() + pad).min(page.height as f32) - y,
        ));
        let color = crop_quad(page, &quad)?;
        let hash = compute_crop_hash(&color);
        let cached = self
            .config
            .enable_line_cache
            .then(|| self.cache.get(hash))
            .flatten();
        // A line crop with the same pixels may be cached with its plain text.
        let reading = match cached.filter(|r| r.style == LineStyle::MathDisplay) {
            Some(r) => r,
            None => {
                let (out, source) = self.read_formula(&color, f.certain, budget, tm)?;
                let style_confidence = out.confidence;
                LineReading {
                    out,
                    source,
                    style: LineStyle::MathDisplay,
                    style_confidence,
                    agreement: None,
                }
            }
        };
        if self.config.enable_line_cache {
            self.cache.insert(hash, reading.clone());
        }
        let text = reading.out.text.trim();
        let structured = is_mathematical(text);
        let good = if f.certain {
            reading.out.confidence >= 0.80
        } else {
            reading.out.confidence >= 0.93 && structured
        };
        if !good || text.is_empty() || latex_is_text(text) {
            return Ok(None);
        }
        let bin = crop_quad(bin, &quad)?;
        let style = self.classifier.classify(&bin);
        Ok(Some((
            PreparedLine {
                quad,
                color,
                bin,
                hash,
                style,
            },
            reading,
        )))
    }

    /// TexTeller reads formulas quickly and says how sure it is; PP-FormulaNet takes over when it
    /// is not. When the sidecar runs, it reads the doubtful ones instead, since it alone copes
    /// with handwritten formulas.
    pub(crate) fn read_formula(
        &mut self,
        crop: &ImageBuffer,
        certain: bool,
        budget: &mut usize,
        tm: &mut Telemetry,
    ) -> Result<(RecognitionOutput, SourceEngine)> {
        let (lite, full) = (self.texteller.has_weights(), self.formulanet.has_weights());
        let mut best = (RecognitionOutput::default(), SourceEngine::TexTeller);
        if lite {
            self.use_model(MODEL_TEXTELLER)?;
            best.0 = self.texteller.recognize_crop(crop, "")?;
            tm.lines_texteller += 1;
        }
        let doubtful = best.0.confidence < VLM_FORMULA_LIMIT;
        // A line that only might be a formula needs some support from TexTeller first.
        if *budget > 0 && doubtful && (certain || best.0.confidence >= 0.70) {
            if let Some(vlm) = self.sidecar() {
                if let Ok(tex) = vlm.read(crop, VlmTask::Formula) {
                    *budget -= 1;
                    tm.vlm_invoked = true;
                    let tex = normalize_latex(&tex);
                    // Shown something else, it writes down some formula from a textbook.
                    let related = !lite || similarity(&tex, &best.0.text) >= RELATED;
                    if related && !tex.is_empty() && density(&tex, crop.width, crop.height) < 40.0 {
                        let out = RecognitionOutput {
                            text: tex.clone(),
                            confidence: 0.95,
                            latex: Some(tex),
                            ..Default::default()
                        };
                        return Ok((out, SourceEngine::PaddleOcrVlSidecar));
                    }
                }
            }
        }
        // PP-FormulaNet reports no confidence, so it cannot settle whether this is a formula.
        if full && certain && best.0.confidence < self.config.math_escalation_threshold {
            self.use_model(MODEL_PPFORMULANET_M)?;
            let o = self.formulanet.recognize_crop(crop, "")?;
            tm.lines_formulanet += 1;
            if o.confidence > best.0.confidence {
                best = (o, SourceEngine::PpFormulaNetPlusM);
            }
        }
        Ok(best)
    }

    /// PP-OCRv6 confidence from which a line counts as print. Among handwritten lines, a confident
    /// reading is weaker evidence of print.
    fn print_limit(&self, readings: &[LineReading], lines: &[usize]) -> f32 {
        let limit = self.config.handwriting_escalation_threshold;
        let doubtful = lines
            .iter()
            .filter(|&&i| readings[i].out.confidence < limit)
            .count();
        let handwritten = doubtful >= 2 && doubtful * 3 >= lines.len();
        match self.config.profile {
            OcrProfile::HandwritingHeavy | OcrProfile::FullDocumentVlm => limit.max(SURELY_PRINT),
            _ if handwritten => limit.max(SURELY_PRINT),
            _ => limit,
        }
    }

    /// Hand lines that look handwritten to TrOCR.
    ///
    /// PP-OCRv6 stays fairly confident while misreading handwriting, but it is almost certain of
    /// print, so its confidence tells the two apart better than pixel statistics do. TrOCR in turn
    /// turns print into invented words, which is why it only sees doubtful lines.
    fn read_handwriting(
        &mut self,
        lines: &[PreparedLine],
        readings: &mut [LineReading],
        todo: &[usize],
        tm: &mut Telemetry,
        cancel: &CancellationToken,
    ) -> Result<()> {
        if !self.trocr.has_weights() {
            return Ok(());
        }
        // TrOCR knows English only: accents and other scripts are beyond it.
        let english = |t: &str| t.chars().all(|c| !c.is_alphabetic() || c.is_ascii());
        let open: Vec<usize> = todo
            .iter()
            .copied()
            .filter(|&i| {
                let (r, c) = (&readings[i], &lines[i].color);
                // Given a speck or a number, TrOCR writes a sentence about it.
                let text = r.out.text.chars().filter(|c| c.is_alphabetic()).count() >= 3
                    || r.out.confidence < 0.60 && c.width > 5 * c.height;
                // It learned from sentences and spoils capitals and numbers,
                // except when PP-OCRv6 misreads cursive as an ALL-CAPS sentence.
                let count = |f: fn(&char) -> bool| r.out.text.chars().filter(f).count();
                let (lower, upper, digits) = (
                    count(|c| c.is_lowercase()),
                    count(|c| c.is_uppercase()),
                    count(|c| c.is_ascii_digit()),
                );
                let all_caps_cursive = upper >= 12
                    && r.out.text.split_whitespace().count() >= 4
                    && r.out.confidence < 0.92
                    && digits == 0;
                let sentence = (lower > upper && lower > 2 * digits) || all_caps_cursive;
                r.source == SourceEngine::PpOcrV6Small
                    && text
                    && (sentence || r.out.confidence < 0.60)
                    && english(&r.out.text)
            })
            .collect();
        let limit = self.print_limit(readings, &open);
        let rich_lexicon = self.corrector.len() > 1000;
        let eff_limits: Vec<f32> = open
            .iter()
            .map(|&i| {
                let has_oov = rich_lexicon
                    && words(&readings[i].out).iter().any(|w| {
                        let core = w.text.trim_matches(|c: char| !c.is_alphabetic());
                        core.chars().count() >= 5
                            && core
                                .chars()
                                .all(|c| c.is_lowercase() && c.is_ascii_alphabetic())
                            && w.confidence < 0.985
                            && !self.corrector.contains(core)
                    });
                if has_oov {
                    limit.max(0.985)
                } else {
                    limit
                }
            })
            .collect();
        for (i, eff_limit) in open.into_iter().zip(eff_limits) {
            cancel.check()?;
            if readings[i].out.confidence >= eff_limit {
                continue;
            }
            self.use_model(MODEL_TROCR_HANDWRITING)?;
            let hw = self.trocr.recognize_crop(&lines[i].color, "")?;
            tm.lines_trocr += 1;
            let c = &lines[i].color;
            let r = &mut readings[i];
            // A true reading shares letters with PP-OCRv6's, unless that one found next to nothing.
            let sim = similarity(&hw.text, &r.out.text);
            r.agreement = Some(sim);
            let blank = r.out.confidence < 0.60 && c.width > 5 * c.height;
            let related = blank || sim >= RELATED;
            let fits = density(&hw.text, c.width, c.height) < MAX_DENSITY;
            // The two confidences are not on one scale; only a much weaker TrOCR reading loses.
            if !related
                || !fits
                || hw.confidence < TROCR_PLAUSIBLE
                || hw.confidence < r.out.confidence - 0.20
            {
                continue;
            }
            // When both readers agree on line length and structure, keep any dictionary-verified
            // high-confidence PP-OCRv6 word where TrOCR produced an out-of-vocabulary word.
            let mut chosen = hw;
            if sim >= 0.65 && self.corrector.len() > 1000 {
                let bw = words(&r.out);
                let hw_words: Vec<&str> = chosen.text.split_whitespace().collect();
                if bw.len() == hw_words.len() && !bw.is_empty() {
                    let mut merged: Vec<String> = Vec::with_capacity(bw.len());
                    let mut kept_any = false;
                    for (b, h) in bw.iter().zip(&hw_words) {
                        let b_core = b.text.trim_matches(|ch: char| !ch.is_alphabetic());
                        let h_core = h.trim_matches(|ch: char| !ch.is_alphabetic());
                        let keep_base = b.confidence >= 0.92
                            && b_core.chars().count() >= 3
                            && b_core.chars().all(char::is_alphabetic)
                            && h_core.chars().all(char::is_alphabetic)
                            && self.corrector.contains(b_core)
                            && !self.corrector.contains(h_core);
                        if keep_base {
                            merged.push(b.text.clone());
                            kept_any = true;
                        } else {
                            merged.push((*h).to_string());
                        }
                    }
                    if kept_any {
                        chosen.text = merged.join(" ");
                    }
                }
            }
            r.out = chosen;
            r.source = SourceEngine::TrOcr;
            r.style = LineStyle::Handwritten;
        }
        Ok(())
    }

    /// The PaddleOCR-VL sidecar, if it is running.
    fn sidecar(&mut self) -> Option<PaddleOcrVlClient> {
        if self
            .vlm_missing
            .is_some_and(|t| t.elapsed() < SIDECAR_RETRY)
        {
            return None;
        }
        let found = self
            .vlm
            .clone()
            .filter(|v| v.ready_state() == FeatureReadyState::Ready);
        self.vlm_missing = found.is_none().then(Instant::now);
        found
    }

    /// Have PaddleOCR-VL read the lines the local engines are least sure of.
    ///
    /// It is the best reader of handwriting here but takes seconds per line without a GPU, so the
    /// number of lines is limited unless the profile asks for it.
    fn read_with_vlm(
        &mut self,
        lines: &[PreparedLine],
        readings: &mut [LineReading],
        todo: &[usize],
        budget: &mut usize,
        tm: &mut Telemetry,
        cancel: &CancellationToken,
    ) -> Result<()> {
        // A few lines on their own do not show whether they are handwritten, and are read quickly.
        let limit = if todo.len() <= LINES_PER_PICTURE {
            SURELY_PRINT
        } else {
            self.print_limit(readings, todo)
        };
        // PP-OCRv6 is at its best in Chinese and Japanese.
        let limit_for = |text: &str| match Script::dominant(text) {
            Some(Script::Cjk) => limit.min(self.config.handwriting_escalation_threshold),
            _ => limit,
        };
        let doubt = |i: usize, r: &LineReading| {
            let c = &lines[i].color;
            let unread = c.width > 2 * c.height && lines[i].explained(&r.out) < 0.50;
            match r.source {
                _ if unread => Some(0.0),
                SourceEngine::PpOcrV6Small if r.out.confidence < limit_for(&r.out.text) => {
                    Some(r.out.confidence)
                }
                _ => None,
            }
        };
        let mut hard: Vec<(f32, usize)> = todo
            .iter()
            .filter_map(|&i| doubt(i, &readings[i]).map(|d| (d, i)))
            .collect();
        hard.sort_by(|a, b| a.0.total_cmp(&b.0));
        hard.truncate(budget.saturating_mul(LINES_PER_PICTURE));
        if hard.is_empty() {
            return Ok(());
        }
        let Some(vlm) = self.sidecar() else {
            return Ok(());
        };
        // In reading order, neighbouring lines give each other context.
        hard.sort_by_key(|h| h.1);
        let mut answers = Vec::with_capacity(hard.len());
        for picture in hard.chunks(LINES_PER_PICTURE) {
            cancel.check()?;
            let crops: Vec<&ImageBuffer> = picture.iter().map(|h| &lines[h.1].color).collect();
            // A sidecar that stops answering must not fail the page.
            let Ok(texts) = vlm.read_lines(&crops) else {
                break;
            };
            *budget = budget.saturating_sub(1);
            tm.vlm_invoked = true;
            answers.extend(picture.iter().copied().zip(texts));
        }
        for ((doubt, i), text) in answers {
            let c = &lines[i].color;
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let r = &mut readings[i];
            // Language models can answer fluently and wrongly; a true reading shares letters with
            // what the other engines saw, unless they could not read the line themselves.
            let sim = similarity(&text, &r.out.text);
            r.agreement = Some(sim);
            let unread = doubt == 0.0 || c.width > 2 * c.height && r.out.confidence < READABLE;
            let related = unread || sim >= RELATED;
            if text.is_empty() || density(&text, c.width, c.height) > MAX_DENSITY || !related {
                continue;
            }
            // It reports no confidence of its own.
            r.out = RecognitionOutput {
                text,
                confidence: 0.90,
                ..Default::default()
            };
            r.source = SourceEngine::PaddleOcrVlSidecar;
        }
        Ok(())
    }

    fn build_line(&self, p: &PreparedLine, r: LineReading) -> RecognizedLine {
        let LineReading {
            mut out,
            source,
            style,
            style_confidence,
            agreement,
        } = r;
        let mut parsed = words(&out);
        if matches!(style, LineStyle::Printed | LineStyle::Handwritten)
            && Script::dominant(&out.text) == Some(Script::Latin)
        {
            let rich = self.corrector.len() > 1000;
            let mut changed = false;
            for w in &mut parsed {
                let (fixed, did) = self.corrector.correct_word(&w.text, w.confidence, 0.78);
                if did {
                    w.text = fixed;
                    changed = true;
                } else if rich {
                    let (fixed, did) =
                        self.corrector
                            .correct_word_strict_edit1(&w.text, w.confidence, 0.95);
                    if did {
                        w.text = fixed;
                        changed = true;
                    }
                }
            }
            if changed {
                out.text = parsed
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        let quad_of = |a: f32, b: f32| p.quad.sub_span(a, b);
        let gaps = split_word_spans(&p.bin, (p.bin.height / 5).max(3));
        let total: usize = parsed.iter().map(|w| w.text.chars().count() + 1).sum();
        let mut at = 0usize;
        let mut boxed = Vec::with_capacity(parsed.len());
        let disagree = agreement.is_some_and(|sim| sim < 0.55);
        let mut doubtful_words = 0usize;
        for (i, w) in parsed.iter().enumerate() {
            let n = w.text.chars().count() + 1;
            // Prefer aligned positions, then matching ink gaps, then an even share of the line.
            let (a, b) = match w.span {
                Some(s) => s,
                None if gaps.len() == parsed.len() => {
                    let width = p.bin.width.max(1) as f32;
                    (gaps[i].0 as f32 / width, gaps[i].1 as f32 / width)
                }
                None => (at as f32 / total as f32, (at + n - 1) as f32 / total as f32),
            };
            at += n;
            let mut word = RecognizedWord::new(&w.text, quad_of(a, b), w.confidence);
            word.doubtful =
                word.match_confidence < 0.85 || (disagree && word.match_confidence < 0.92);
            doubtful_words += usize::from(word.doubtful);
            boxed.push(word);
        }
        let explained = p.explained(&out);
        let mut line =
            RecognizedLine::new(out.text, p.quad, boxed, style, style_confidence, source);
        let avg_conf = line.avg_confidence();
        line.doubtful = avg_conf < 0.85
            || explained < 0.72
            || (disagree && avg_conf < 0.93)
            || (!line.words.is_empty() && doubtful_words * 2 >= line.words.len());
        line.latex = out.latex;
        line
    }
}

/// Mean quality of the readings on a page, weighted by line length. `None` for pages too short to
/// judge.
fn page_quality(lines: &[PreparedLine], readings: &[LineReading]) -> Option<f32> {
    let (mut sum, mut all) = (0.0, 0.0);
    for (l, r) in lines.iter().zip(readings) {
        let len = l.color.width as f32 / l.color.height.max(1) as f32;
        let q = match Script::dominant(&r.out.text) {
            Some(s) if Script::NEEDS_FALLBACK.contains(&s) => {
                script_fit(&r.out, s, l.color.width, l.color.height)
            }
            _ if l.suspicious(&r.out) => 0.5 * l.explained(&r.out),
            _ => l.explained(&r.out),
        };
        sum += q * len;
        all += len;
    }
    (all > 12.0).then(|| sum / all)
}

/// Read crops in one script with the preferred engine for it, then have the next engine try the
/// lines that did not fit well. A failing engine yields nothing rather than failing the page.
fn read_in_script(
    installed: &InstalledScripts,
    script: Script,
    crops: &[&ImageBuffer],
) -> Vec<ScriptReading> {
    let engines = installed
        .iter()
        .find(|(s, _)| *s == script)
        .map_or(&[][..], |(_, e)| e.as_slice());
    let mut best: Vec<ScriptReading> = crops
        .iter()
        .map(|_| ScriptReading {
            script,
            fit: 0.0,
            out: RecognitionOutput::default(),
            source: SourceEngine::PpOcrLanguagePack,
        })
        .collect();
    for (n, engine) in engines.iter().enumerate() {
        // Something in this script must have been found before a slower engine is worth asking.
        if n > 0 && best.iter().all(|b| b.fit < SCRIPT_PLAUSIBLE) {
            break;
        }
        let open: Vec<usize> = (0..crops.len())
            .filter(|&i| best[i].fit < SCRIPT_CERTAIN)
            .collect();
        if open.is_empty() {
            break;
        }
        let subset: Vec<&ImageBuffer> = open.iter().map(|&i| crops[i]).collect();
        let outs = engine.recognize_lines(&subset, script).unwrap_or_default();
        for (&i, out) in open.iter().zip(outs) {
            let fit = script_fit(&out, script, crops[i].width, crops[i].height);
            if fit > best[i].fit {
                best[i] = ScriptReading {
                    script,
                    fit,
                    out,
                    source: engine.source(),
                };
            }
        }
    }
    best
}

/// Scripts tried at the same time. The common ones come first and usually spare the others.
const SCRIPTS_AT_ONCE: usize = 3;

/// Read crops in the installed scripts until all of them fit one, and return each crop's best fit.
fn probe_scripts(
    installed: &InstalledScripts,
    crops: &[&ImageBuffer],
) -> Vec<Option<ScriptReading>> {
    let mut best: Vec<Option<ScriptReading>> = crops.iter().map(|_| None).collect();
    for group in installed.chunks(SCRIPTS_AT_ONCE) {
        std::thread::scope(|sc| {
            let handles: Vec<_> = group
                .iter()
                .map(|(s, _)| sc.spawn(move || read_in_script(installed, *s, crops)))
                .collect();
            for h in handles {
                for (slot, r) in best.iter_mut().zip(h.join().unwrap_or_default()) {
                    if slot.as_ref().is_none_or(|b| r.fit > b.fit) {
                        *slot = Some(r);
                    }
                }
            }
        });
        if best
            .iter()
            .flatten()
            .filter(|b| b.fit >= SCRIPT_CERTAIN)
            .count()
            == crops.len()
        {
            break;
        }
    }
    best
}

fn accept(r: &mut LineReading, out: RecognitionOutput, source: SourceEngine) {
    r.agreement = Some(similarity(&r.out.text, &out.text));
    r.out = out;
    r.source = source;
    r.style = LineStyle::Printed;
}

fn ms(t: Instant) -> f32 {
    t.elapsed().as_secs_f32() * 1000.0
}

fn worker_panicked() -> fusion_ocr_core::OcrError {
    fusion_ocr_core::OcrError::InvalidOperation("worker thread panicked".into())
}

/// The detector pads every box. In closely set print the boxes then reach into the lines above and
/// below, whose slices confuse the recogniser. Divide each such overlap between the two lines.
fn separate_lines(quads: &mut [Quad]) {
    fn y_at(a: fusion_ocr_core::Point2D, b: fusion_ocr_core::Point2D, x: f32) -> f32 {
        a.y + (b.y - a.y) * ((x - a.x) / (b.x - a.x).max(1.0)).clamp(0.0, 1.0)
    }
    // How far to move the top and bottom edge of each box inwards.
    let mut trims = vec![(0.0f32, 0.0f32); quads.len()];
    for (i, a) in quads.iter().enumerate() {
        for (j, b) in quads.iter().enumerate() {
            if i == j || a.angle_degrees().abs() > 15.0 || b.angle_degrees().abs() > 15.0 {
                continue;
            }
            let (left, right) = (
                a.top_left.x.max(b.top_left.x),
                a.top_right.x.min(b.top_right.x),
            );
            // The parts of a formula also overlap, but are not long enough to be lines of print.
            let long = |q: &Quad| q.side_lengths().0 > 6.0 * q.side_lengths().1;
            if right <= left || !long(a) || !long(b) {
                continue;
            }
            let x = (left + right) / 2.0;
            let (a_top, a_bottom) = (
                y_at(a.top_left, a.top_right, x),
                y_at(a.bottom_left, a.bottom_right, x),
            );
            let (b_top, b_bottom) = (
                y_at(b.top_left, b.top_right, x),
                y_at(b.bottom_left, b.bottom_right, x),
            );
            let (ha, hb) = (a_bottom - a_top, b_bottom - b_top);
            let overlap = a_bottom - b_top;
            let distance = (b_top + b_bottom - a_top - a_bottom) / 2.0;
            // Boxes on the same row, or of very different size, are not successive lines.
            if overlap > 0.0 && distance > 0.45 * ha.max(hb) && ha.max(hb) < 1.8 * ha.min(hb) {
                trims[i].1 = trims[i].1.max(overlap / 2.0);
                trims[j].0 = trims[j].0.max(overlap / 2.0);
            }
        }
    }
    for (q, (top, bottom)) in quads.iter_mut().zip(trims) {
        q.top_left.y += top;
        q.top_right.y += top;
        q.bottom_left.y -= bottom;
        q.bottom_right.y -= bottom;
    }
}

/// Cut out a line, resampling only when it is tilted or turned.
fn crop_quad(img: &ImageBuffer, q: &Quad) -> Result<ImageBuffer> {
    if q.angle_degrees().abs() > 0.5 {
        let (w, h) = q.side_lengths();
        warp_quad(
            img,
            *q,
            w.round().max(1.0) as u32,
            h.round().max(1.0) as u32,
        )
    } else {
        crop_line(img, &LineBox::from_rect(q.bounding_rect(), 1.0), 0)
    }
}
