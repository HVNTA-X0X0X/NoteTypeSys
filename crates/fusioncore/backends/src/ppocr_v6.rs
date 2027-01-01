use std::sync::Arc;

use fusion_ocr_core::{ImageBuffer, OcrError, PixelFormat, Point2D, Result};
use fusion_ocr_preprocess::{sauvola_binarize, segment_lines_projection, to_grayscale};

use crate::ctc::{ctc_greedy_decode, ctc_prefix_beam_decode, CtcCharset, CtcDecoded};
use crate::dbnet::extract_quads_from_prob_map;
use crate::manifest::MODEL_PPOCR_V6_SMALL;
use crate::{
    CharSpan, DetectedRegion, LineRecognizer, OnnxSession, RecognitionOutput, TextDetector,
};

/// Fixed DirectML-friendly width buckets to minimize D3D12 shader recompilation & padding waste.
pub const WIDTH_BUCKETS: [usize; 9] = [128, 192, 256, 384, 512, 768, 1024, 1536, 2048];

#[inline]
pub fn snap_width_bucket(w: usize) -> usize {
    for &b in &WIDTH_BUCKETS {
        if w <= b {
            return b;
        }
    }
    2048
}

/// Longest side of the page given to the detector.
const DET_SIDE: f32 = 960.0;

/// Group width-sorted crop indices into mini-batches sharing the exact same width bucket.
pub fn group_crops_by_width_bucket(
    bucketed_widths: &[(usize, usize)],
    max_batch: usize,
) -> Vec<(usize, Vec<usize>)> {
    let max_b = max_batch.max(1);
    let mut batches: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut i = 0usize;
    while i < bucketed_widths.len() {
        let bucket_w = bucketed_widths[i].1;
        let max_b = max_b.min((MAX_BATCH_WIDTH / bucket_w.max(1)).max(1));
        let mut group = Vec::with_capacity(max_b);
        while i < bucketed_widths.len() && bucketed_widths[i].1 == bucket_w && group.len() < max_b {
            group.push(bucketed_widths[i].0);
            i += 1;
        }
        batches.push((bucket_w, group));
    }
    batches
}

/// Tier 0 backend: PP-OCRv6 Small (50 languages, ~31 MB ONNX).
///
/// Supports optional DBNet++ detection session (padded to multiples of 32),
/// optional 180° orientation classifier (`cls_session`), CTC recognition session,
/// and greedy vs prefix-beam CTC decoding. Falls back cleanly to classical
/// projection segmentation when weights are not loaded on disk.
pub struct PpOcrV6SmallBackend {
    det_session: Option<Arc<dyn OnnxSession>>,
    cls_session: Option<Arc<dyn OnnxSession>>,
    rec_session: Option<Arc<dyn OnnxSession>>,
    charset: CtcCharset,
    languages: Vec<String>,
    use_beam_search: bool,
    fixed_width_buckets: bool,
}

impl PpOcrV6SmallBackend {
    /// Free the memory of the models until they are needed again.
    pub fn release(&self) {
        let sessions = [&self.det_session, &self.rec_session, &self.cls_session];
        sessions.into_iter().flatten().for_each(|s| s.release());
    }

    /// Run the detector on the image resized so its longest side is at most `max_side`.
    pub fn detect_with_side(
        &self,
        image: &ImageBuffer,
        max_side: f32,
    ) -> Result<Vec<DetectedRegion>> {
        if self.det_session.is_some() {
            let longest = image.width.max(image.height) as f32;
            let scale = (max_side / longest).min(1.0);
            return self.detect_at(image, scale);
        }
        self.detect(image)
    }

    /// Run the detector on the image resized by `scale`; regions are in image coordinates.
    fn detect_at(&self, image: &ImageBuffer, scale: f32) -> Result<Vec<DetectedRegion>> {
        let Some(session) = &self.det_session else {
            return Ok(Vec::new());
        };
        let (w, h) = (image.width as usize, image.height as usize);
        // The network halves its input five times.
        let snap = |n: usize| ((n as f32 * scale / 32.0).round().max(1.0) as usize) * 32;
        let (rw, rh) = (snap(w), snap(h));
        let mut tensor = resize_rgb(image, rw, rh);
        let plane = rw * rh;
        // BGR order, as in training, with these means and deviations.
        let (red, rest) = tensor.split_at_mut(plane);
        red.swap_with_slice(&mut rest[plane..]);
        for (values, (mean, std)) in
            tensor
                .chunks_exact_mut(plane)
                .zip([(0.406, 0.225), (0.456, 0.224), (0.485, 0.229)])
        {
            values
                .iter_mut()
                .for_each(|v| *v = (*v / 255.0 - mean) / std);
        }
        let (out, shape) = session.run(&tensor, &[1, 3, rh, rw])?;
        let (oh, ow) = match shape[..] {
            [.., oh, ow] => (oh, ow),
            _ => (rh, rw),
        };
        let mut regions = extract_quads_from_prob_map(&out, ow, oh, 0.30, 0.50, 1.6, 4.0);
        let (sx, sy) = (w as f32 / ow.max(1) as f32, h as f32 / oh.max(1) as f32);
        for r in &mut regions {
            r.quad = r.quad.scale(sx, sy);
            r.thickness *= sy;
            r.centre
                .iter_mut()
                .for_each(|p| *p = Point2D::new(p.x * sx, p.y * sy));
        }
        Ok(regions)
    }

    pub fn new(languages: Vec<String>) -> Self {
        Self {
            det_session: None,
            cls_session: None,
            rec_session: None,
            charset: CtcCharset::ascii_default(),
            languages,
            use_beam_search: false,
            fixed_width_buckets: false,
        }
    }

    pub fn with_sessions(
        mut self,
        det_session: Arc<dyn OnnxSession>,
        rec_session: Arc<dyn OnnxSession>,
        charset: CtcCharset,
    ) -> Self {
        self.det_session = Some(det_session);
        self.rec_session = Some(rec_session);
        self.charset = charset;
        self
    }

    /// Attach only a recognizer, for language packs that reuse the page's detected lines.
    pub fn with_rec_session(mut self, rec: Arc<dyn OnnxSession>, charset: CtcCharset) -> Self {
        self.rec_session = Some(rec);
        self.charset = charset;
        self
    }

    pub fn with_cls_session(mut self, cls_session: Arc<dyn OnnxSession>) -> Self {
        self.cls_session = Some(cls_session);
        self
    }

    pub fn with_beam_search(mut self, enabled: bool) -> Self {
        self.use_beam_search = enabled;
        self
    }

    /// Pad every batch to a fixed width bucket (recommended for DirectML).
    pub fn with_fixed_width_buckets(mut self, enabled: bool) -> Self {
        self.fixed_width_buckets = enabled;
        self
    }

    pub fn has_weights(&self) -> bool {
        self.det_session.is_some() && self.rec_session.is_some()
    }

    pub fn active_languages(&self) -> &[String] {
        &self.languages
    }

    pub fn charset(&self) -> &CtcCharset {
        &self.charset
    }

    pub fn has_orientation_classifier(&self) -> bool {
        self.cls_session.is_some()
    }

    /// Decide whether a page is upside down by voting over its longest line crops.
    ///
    /// The 180° classifier is wrong on individual upright lines often enough that acting per line
    /// destroys text, while a page is upright or not as a whole.
    pub fn page_is_upside_down(&self, crops: &[&ImageBuffer]) -> Result<bool> {
        let Some(session) = &self.cls_session else {
            return Ok(false);
        };
        const H: usize = 48;
        const W: usize = 192;
        if crops.is_empty() {
            return Ok(false);
        }
        let plane = 3 * H * W;
        let mut tensor = vec![0.0f32; crops.len() * plane];
        for (crop, dst) in crops.iter().zip(tensor.chunks_exact_mut(plane)) {
            let w = ((crop.width as f32 / crop.height.max(1) as f32) * H as f32).ceil();
            fill_line_tensor(crop, H, (w as usize).clamp(1, W), W, dst);
        }
        let (out, _) = session.run(&tensor, &[crops.len(), 3, H, W])?;
        // Sum log-odds so confident lines outweigh doubtful ones.
        let score: f32 = out
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| (p[1].max(1e-4) / p[0].max(1e-4)).ln())
            .sum();
        Ok(score > 0.0)
    }

    /// Width in pixels a crop occupies once scaled to the model's 48 px height.
    fn scaled_width(crop: &ImageBuffer) -> usize {
        ((crop.width as f32 / crop.height.max(1) as f32) * REC_HEIGHT as f32)
            .round()
            .clamp(16.0, 2048.0) as usize
    }

    /// Recognize many crops, stacking those of similar width into `[B, 3, 48, W]` tensors.
    /// Returns outputs in input order and the number of model calls made.
    pub fn recognize_batch(
        &self,
        crops: &[&ImageBuffer],
        hint: &str,
    ) -> Result<(Vec<RecognitionOutput>, usize)> {
        let Some(session) = &self.rec_session else {
            let outs: Result<Vec<_>> = crops.iter().map(|c| self.recognize_crop(c, hint)).collect();
            return Ok((outs?, 0));
        };
        let mut order: Vec<(usize, usize)> = crops
            .iter()
            .enumerate()
            .map(|(i, c)| (i, snap_width_bucket(Self::scaled_width(c))))
            .collect();
        order.sort_by_key(|&(i, bucket)| (bucket, Self::scaled_width(crops[i])));

        let mut outs = vec![RecognitionOutput::default(); crops.len()];
        let batches = group_crops_by_width_bucket(&order, MAX_REC_BATCH);
        for (bucket, group) in &batches {
            // The model accepts any width, so on CPU pad only to the widest member. Fixed buckets
            // matter for DirectML, which compiles shaders per shape.
            let w = if self.fixed_width_buckets {
                *bucket
            } else {
                let widest = group.iter().map(|&i| Self::scaled_width(crops[i])).max();
                widest.unwrap_or(*bucket).div_ceil(8) * 8
            };
            let plane = 3 * REC_HEIGHT * w;
            let mut tensor = vec![0.0f32; group.len() * plane];
            for (&i, dst) in group.iter().zip(tensor.chunks_exact_mut(plane)) {
                fill_line_tensor(crops[i], REC_HEIGHT, Self::scaled_width(crops[i]), w, dst);
            }
            session.run_with(
                &tensor,
                &[group.len(), 3, REC_HEIGHT, w],
                &mut |logits, shape| {
                    let classes = shape.last().copied().unwrap_or(0).max(1);
                    // `[batch, time, classes]`, or `[time, classes]` for a single row.
                    let time = if shape.len() >= 3 { shape[1] } else { shape[0] };
                    for (&i, row) in group
                        .iter()
                        .zip(logits.chunks_exact((time * classes).max(1)))
                    {
                        let decoded = if self.use_beam_search {
                            ctc_prefix_beam_decode(row, time, classes, &self.charset, 5)
                        } else {
                            ctc_greedy_decode(row, time, classes, &self.charset)
                        };
                        let used = Self::scaled_width(crops[i]) as f32 / w as f32;
                        outs[i] = to_output(decoded, time, used);
                    }
                },
            )?;
        }
        Ok((outs, batches.len()))
    }
}

const REC_HEIGHT: usize = 48;
/// Larger batches stop paying off on CPU and only delay cancellation.
const MAX_REC_BATCH: usize = 8;
/// Summed width of the lines in a batch. The model returns a probability for each of 18,000 characters
/// at every position, so a batch of long lines would take hundreds of megabytes.
const MAX_BATCH_WIDTH: usize = 1024;

/// Convert CTC peaks to character spans. `used` is the fraction of the padded tensor width that
/// holds real pixels.
fn to_output(d: CtcDecoded, time_steps: usize, used: f32) -> RecognitionOutput {
    let centre = |t: usize| ((t as f32 + 0.5) / time_steps.max(1) as f32 / used.max(1e-3)).min(1.0);
    let c: Vec<f32> = d.tokens.iter().map(|t| centre(t.timestep)).collect();
    // Typical character advance, limiting how far a character reaches into empty space.
    let mut gaps: Vec<f32> = c.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_by(f32::total_cmp);
    let half = gaps.get(gaps.len() / 2).copied().unwrap_or(1.0) * 0.6;
    let chars = d
        .tokens
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let lo = if i == 0 { 0.0 } else { (c[i - 1] + c[i]) * 0.5 };
            let hi = c.get(i + 1).map_or(1.0, |n| (n + c[i]) * 0.5);
            CharSpan {
                text: t.text,
                confidence: t.confidence,
                u0: lo.max(c[i] - half),
                u1: hi.min(c[i] + half),
            }
        })
        .collect();
    RecognitionOutput {
        text: d.text,
        confidence: d.confidence,
        latex: None,
        chars,
    }
}

/// Triangle-filter weights mapping `src` samples to `dst`: bilinear when enlarging, area-averaging
/// when shrinking, so thin strokes are not skipped.
pub(crate) fn filter_weights(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src as f32 / dst as f32;
    let support = scale.max(1.0);
    (0..dst)
        .map(|i| {
            let centre = (i as f32 + 0.5) * scale;
            let lo = (centre - support).floor().max(0.0) as usize;
            let hi = ((centre + support).ceil() as usize).clamp(lo + 1, src.max(lo + 1));
            let mut w: Vec<f32> = (lo..hi)
                .map(|s| (1.0 - ((s as f32 + 0.5 - centre) / support).abs()).max(0.0))
                .collect();
            let sum: f32 = w.iter().sum();
            if sum > 0.0 {
                w.iter_mut().for_each(|v| *v /= sum);
            } else {
                w[0] = 1.0;
            }
            (lo.min(src - 1), w)
        })
        .collect()
}

/// Resize `img` to `h x content_w` as BGR scaled to `[-1, 1]` inside a zero-padded `h x full_w`
/// planar tensor.
fn fill_line_tensor(img: &ImageBuffer, h: usize, content_w: usize, full_w: usize, dst: &mut [f32]) {
    let (iw, ih) = (img.width as usize, img.height as usize);
    let content_w = content_w.min(full_w);
    let xs = filter_weights(iw, content_w);
    let ys = filter_weights(ih, h);
    let mut horiz = vec![0.0f32; 3 * ih * content_w];
    for y in 0..ih {
        for (x, (lo, w)) in xs.iter().enumerate() {
            let mut acc = [0.0f32; 3];
            for (k, &wk) in w.iter().enumerate() {
                let (r, g, b) = rgb_at(img, ((lo + k).min(iw - 1)) as u32, y as u32);
                acc[0] += wk * b as f32;
                acc[1] += wk * g as f32;
                acc[2] += wk * r as f32;
            }
            for c in 0..3 {
                horiz[(c * ih + y) * content_w + x] = acc[c];
            }
        }
    }
    for c in 0..3 {
        for (y, (lo, w)) in ys.iter().enumerate() {
            let row = &mut dst[(c * h + y) * full_w..][..content_w];
            for (k, &wk) in w.iter().enumerate() {
                let sy = (lo + k).min(ih - 1);
                let src = &horiz[(c * ih + sy) * content_w..][..content_w];
                for (o, &v) in row.iter_mut().zip(src) {
                    *o += wk * v;
                }
            }
            for o in row.iter_mut() {
                *o = *o / 127.5 - 1.0;
            }
        }
    }
}

#[inline]
/// Antialiased resize to planar RGB with values in 0..=255.
pub(crate) fn resize_rgb(img: &ImageBuffer, out_w: usize, out_h: usize) -> Vec<f32> {
    let (w, h) = (img.width as usize, img.height as usize);
    let columns = filter_weights(w, out_w);
    let rows = filter_weights(h, out_h);
    let mut narrow = vec![0.0f32; 3 * h * out_w];
    let mut line = vec![[0.0f32; 3]; w];
    for y in 0..h {
        for (x, px) in line.iter_mut().enumerate() {
            let (r, g, b) = rgb_at(img, x as u32, y as u32);
            *px = [r as f32, g as f32, b as f32];
        }
        for (x, (start, weights)) in columns.iter().enumerate() {
            let mut sum = [0.0f32; 3];
            for (px, weight) in line[*start..].iter().zip(weights) {
                sum.iter_mut().zip(px).for_each(|(s, v)| *s += v * weight);
            }
            for (c, v) in sum.into_iter().enumerate() {
                narrow[(c * h + y) * out_w + x] = v;
            }
        }
    }
    let mut out = vec![0.0f32; 3 * out_w * out_h];
    for (src, dst) in narrow
        .chunks_exact(h * out_w)
        .zip(out.chunks_exact_mut(out_w * out_h))
    {
        for (row, (start, weights)) in dst.chunks_exact_mut(out_w).zip(&rows) {
            for (k, weight) in weights.iter().enumerate() {
                for (o, v) in row.iter_mut().zip(&src[(start + k) * out_w..]) {
                    *o += v * weight;
                }
            }
        }
    }
    out
}

pub(crate) fn rgb_at(img: &ImageBuffer, x: u32, y: u32) -> (u8, u8, u8) {
    let row = img.row(y);
    let bpp = img.format.bytes_per_pixel();
    let i = x as usize * bpp;
    match img.format {
        PixelFormat::Gray8 => (row[i], row[i], row[i]),
        PixelFormat::Rgb8 | PixelFormat::Rgba8 => (row[i], row[i + 1], row[i + 2]),
        PixelFormat::Bgra8 => (row[i + 2], row[i + 1], row[i]),
    }
}

impl TextDetector for PpOcrV6SmallBackend {
    fn detect(&self, image: &ImageBuffer) -> Result<Vec<DetectedRegion>> {
        if self.det_session.is_some() {
            let longest = image.width.max(image.height) as f32;
            let scale = (DET_SIDE / longest).min(1.0);
            return self.detect_at(image, scale);
        }

        // Offline classical fallback (Tesseract-style projection segmentation).
        let gray = to_grayscale(image)?;
        let bin = sauvola_binarize(&gray, 15, 0.20)?;
        let lines = segment_lines_projection(&bin, 4);
        Ok(lines
            .into_iter()
            .map(|lb| DetectedRegion {
                centre: Vec::new(),
                thickness: lb.rect.height,
                quad: lb.quad,
                score: (0.78 + lb.ink_ratio.min(0.2)).clamp(0.0, 0.99),
            })
            .collect())
    }
}

impl LineRecognizer for PpOcrV6SmallBackend {
    fn model_id(&self) -> &str {
        MODEL_PPOCR_V6_SMALL
    }

    fn recognize_crop(&self, crop: &ImageBuffer, hint: &str) -> Result<RecognitionOutput> {
        if self.rec_session.is_some() {
            let (mut outs, _) = self.recognize_batch(&[crop], hint)?;
            return Ok(outs.pop().unwrap_or_default());
        }

        Err(OcrError::NotReady(
            "OCR models are not loaded (build with --features onnx and load models via load_from_dir)"
                .into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_keeps_thin_strokes_and_pads_with_zero() {
        // A 1 px line in a 480 px tall crop would vanish under nearest-neighbour sampling.
        let mut data = vec![255u8; 100 * 480];
        data[241 * 100..242 * 100].fill(0);
        let img = ImageBuffer::new(100, 480, PixelFormat::Gray8, data).unwrap();
        let mut t = vec![0.0f32; 3 * 48 * 32];
        fill_line_tensor(&img, 48, 16, 32, &mut t);
        assert!(t[24 * 32 + 4] < 0.95, "stroke lost: {}", t[24 * 32 + 4]);
        assert!((t[4] - 1.0).abs() < 1e-3);
        assert_eq!(t[20], 0.0);
    }

    struct EchoRec;
    impl OnnxSession for EchoRec {
        fn model_id(&self) -> &str {
            "echo"
        }
        /// Emits class 1 for a dark row and class 2 for a light one.
        fn run(&self, x: &[f32], s: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            let per = s[1] * s[2] * s[3];
            let mut out = Vec::new();
            for b in 0..s[0] {
                let dark = x[b * per + 5] < 0.0;
                out.extend(
                    [0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
                        .iter()
                        .skip(if dark { 0 } else { 3 })
                        .take(3),
                );
            }
            Ok((out, vec![s[0], 1, 3]))
        }
    }

    #[test]
    fn batching_preserves_input_order() {
        let mk = |w: u32, v: u8| {
            ImageBuffer::new(w, 48, PixelFormat::Gray8, vec![v; w as usize * 48]).unwrap()
        };
        let imgs = [mk(400, 0), mk(100, 255), mk(390, 255), mk(90, 0)];
        let b = PpOcrV6SmallBackend::new(vec![]).with_sessions(
            Arc::new(EchoRec),
            Arc::new(EchoRec),
            CtcCharset::from_tokens(vec!["d".into(), "l".into()]),
        );
        let refs: Vec<&ImageBuffer> = imgs.iter().collect();
        let (outs, calls) = b.recognize_batch(&refs, "en").unwrap();
        let text: String = outs.iter().map(|o| o.text.as_str()).collect();
        assert_eq!((text.as_str(), calls), ("dlld", 2));
    }

    #[test]
    fn long_lines_make_small_batches() {
        let sizes = |width: usize| -> Vec<usize> {
            let lines: Vec<_> = (0..8).map(|i| (i, width)).collect();
            group_crops_by_width_bucket(&lines, 8)
                .iter()
                .map(|b| b.1.len())
                .collect()
        };
        assert_eq!(sizes(128), [8]);
        assert_eq!(sizes(320), [3, 3, 2]);
        assert_eq!(sizes(2048), [1; 8]);
    }

    #[test]
    fn snaps_and_groups_width_buckets() {
        assert_eq!(snap_width_bucket(100), 128);
        assert_eq!(snap_width_bucket(300), 384);
        assert_eq!(snap_width_bucket(3000), 2048);
        let pairs = [(0, 128), (1, 128), (2, 128), (3, 384)];
        let groups = group_crops_by_width_bucket(&pairs, 2);
        assert_eq!(
            groups,
            vec![(128, vec![0, 1]), (128, vec![2]), (384, vec![3])]
        );
    }
}
