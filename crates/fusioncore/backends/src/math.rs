use std::sync::Arc;

use fusion_ocr_core::{ImageBuffer, Result};

use crate::decoder::{autoregressive_encoder_decoder_decode, AutoregressiveConfig};
use crate::manifest::{MODEL_PPFORMULANET_M, MODEL_TEXTELLER};
use crate::ppocr_v6::resize_rgb;
use crate::tokenizer::VocabTokenizer;
use crate::{LineRecognizer, OnnxSession, RecognitionOutput};

/// The `{ ... }` group at the start of `s` and what follows it.
fn leading_group(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if !s.starts_with('{') {
        return None;
    }
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        depth += match c {
            '{' => 1,
            '}' => -1,
            _ => 0,
        };
        if depth == 0 {
            return Some((s[1..i].trim(), &s[i + 1..]));
        }
    }
    None
}

/// Rewrite `\underset { a } { \overset { b } { \sum } }` as `\sum _ { a } ^ { b }`.
fn limits_as_scripts(s: &str) -> String {
    const OPERATORS: [&str; 6] = [r"\sum", r"\prod", r"\int", r"\lim", r"\max", r"\min"];
    // Splits `\underset`/`\overset` off an operator, returning (operator, below, above, rest).
    fn parse(s: &str) -> Option<(String, String, String, &str)> {
        let (below, body) = if let Some(r) = s.strip_prefix(r"\underset") {
            (true, r)
        } else {
            (false, s.strip_prefix(r"\overset")?)
        };
        let (limit, rest) = leading_group(body)?;
        let (inner, rest) = leading_group(rest)?;
        let (op, mut lo, mut hi) = if OPERATORS.contains(&inner) {
            (inner.to_string(), String::new(), String::new())
        } else {
            let (op, lo, hi, tail) = parse(inner)?;
            if !tail.trim().is_empty() {
                return None;
            }
            (op, lo, hi)
        };
        if below {
            lo = format!(" _ {{ {limit} }}");
        } else {
            hi = format!(" ^ {{ {limit} }}");
        }
        Some((op, lo, hi, rest))
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest
        .find(r"\underset")
        .into_iter()
        .chain(rest.find(r"\overset"))
        .min()
    {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match parse(rest) {
            Some((op, lo, hi, tail)) => {
                out.push_str(&format!("{op}{lo}{hi}"));
                rest = tail;
            }
            None => {
                let skip = r"\overset".len();
                out.push_str(&rest[..skip]);
                rest = &rest[skip..];
            }
        }
    }
    out + rest
}

/// Drop `\hskip-10.0pt` and `\hspace{1em}`, which only move symbols on the printed page.
fn drop_spacing(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = [r"\hskip", r"\hspace"]
        .iter()
        .filter_map(|k| rest.find(k))
        .min()
    {
        out.push_str(&rest[..at]);
        let skip = rest[at..].starts_with(r"\hskip");
        let tail = &rest[at
            + if skip {
                r"\hskip".len()
            } else {
                r"\hspace".len()
            }..];
        rest = if skip {
            let number = |c: char| c.is_ascii_digit() || " -+.".contains(c);
            let unit = tail.trim_start_matches(number);
            // Every unit of length has two letters.
            unit.get(2..)
                .filter(|_| unit[..2].chars().all(|c| c.is_ascii_lowercase()))
                .unwrap_or(unit)
        } else {
            let tail = tail.trim_start_matches('*');
            leading_group(tail).map_or(tail, |(_, after)| after)
        };
        // Keeps a command before the gap apart from a letter after it.
        out.push(' ');
    }
    out + rest
}

/// Rewrite the old form `{ a \over b }` as `{ \frac{a}{b} }`.
fn over_as_frac(s: &str) -> String {
    let mut s = s.to_string();
    let mut from = 0;
    while let Some(at) = s[from..].find(r"\over").map(|i| i + from) {
        let after = at + r"\over".len();
        from = after;
        // `\overline` and its like are other commands.
        if s[after..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let mut depth = 0;
        let open = s[..at].char_indices().rev().find(|&(_, c)| {
            depth += i32::from(c == '}') - i32::from(c == '{');
            depth < 0
        });
        let mut depth = 0;
        let close = s[after..].char_indices().find(|&(_, c)| {
            depth += i32::from(c == '{') - i32::from(c == '}');
            depth < 0
        });
        let (Some((open, _)), Some((close, _))) = (open, close) else {
            continue;
        };
        let (above, below) = (s[open + 1..at].trim(), s[after..after + close].trim());
        let frac = format!(r"\frac{{{above}}}{{{below}}}");
        s.replace_range(open + 1..after + close, &frac);
        from = open + 1;
    }
    s
}

/// Undo spellings the formula models learned from their training data that do not change the formula.
fn drop_noise(raw: &str) -> String {
    let mut s = raw.to_string();
    for (from, to) in [
        (r"{ \,", "{"),
        (r"\vert ", "| "),
        (r"\mathop ", ""),
        (r"\! ", ""),
        (r"\sf ", ""),
        (r"\tt ", ""),
        (r"\, }", "}"),
        // Size switches say how the source was printed, not what it means.
        (r"\scriptstyle ", ""),
        (r"\displaystyle ", ""),
        (r"\textstyle ", ""),
    ] {
        s = s.replace(from, to);
    }
    // `\operatorname { c o s }` is `\cos`.
    for f in [
        "sin", "cos", "tan", "cot", "sec", "log", "ln", "exp", "lim", "max", "min", "det", "sup",
        "inf",
    ] {
        let spelled: String = f.chars().flat_map(|c| [c, ' ']).collect();
        for star in ["", "*"] {
            for body in [spelled.as_str(), &format!("{f} ")] {
                let from = format!(r"\operatorname{star} {{ {body}}}");
                s = s.replace(&from, &format!(r"\{f}"));
            }
        }
    }
    s = over_as_frac(&drop_spacing(&limits_as_scripts(&s)));
    // A one-cell array or matrix around a whole formula is only a frame.
    let framed = |name: &str| {
        let body = s.trim().strip_prefix(&format!(r"\begin{{{name}}}"))?;
        body.strip_suffix(&format!(r"\end{{{name}}}"))
    };
    let cell = framed("array")
        .and_then(|r| Some(r.trim_start().strip_prefix('{')?.split_once('}')?.1))
        .or_else(|| framed("matrix"))
        .map(|cell| cell.trim().to_string())
        .filter(|c| !c.contains('&') && !c.contains(r"\\") && !c.contains(r"\begin"));
    cell.unwrap_or(s)
}

/// Normalize raw LaTeX output for clean notetaking rendering: drops training artefacts, collapses
/// redundant spaces, strips wrapping `$`, and balances `{`/`}` braces.
pub fn normalize_latex(raw: &str) -> String {
    let mut s = drop_noise(raw.trim().trim_matches('$')).trim().to_string();
    while s.contains("  ") {
        s = s.replace("  ", " ");
    }
    let mut depth = 0i32;
    let mut balanced = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '{' => {
                depth += 1;
                balanced.push(ch);
            }
            '}' => {
                if depth > 0 {
                    depth -= 1;
                    balanced.push(ch);
                }
            }
            _ => balanced.push(ch),
        }
    }
    while depth > 0 {
        balanced.push('}');
        depth -= 1;
    }
    // Balance unmatched \left / \right delimiters so LaTeX renderers never fail.
    let left_count = balanced.matches("\\left").count();
    let right_count = balanced.matches("\\right").count();
    for _ in right_count..left_count {
        balanced.push_str(r" \right.");
    }
    balanced
}

/// Ink bounds `(x0, y0, x1, y1)` after contrast normalization, as in the reference `crop_margin`.
fn ink_bounds(luma: &[f32], w: usize, h: usize) -> (usize, usize, usize, usize) {
    let (lo, hi) = luma
        .iter()
        .fold((255.0f32, 0.0f32), |(a, b), &v| (a.min(v), b.max(v)));
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for (i, &v) in luma.iter().enumerate() {
        if hi > lo && (v - lo) / (hi - lo) * 255.0 < 200.0 {
            x0 = x0.min(i % w);
            x1 = x1.max(i % w + 1);
            y0 = y0.min(i / w);
            y1 = y1.max(i / w + 1);
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return (0, 0, w, h);
    }
    (x0, y0, x1, y1)
}

/// TexTeller input: grayscale, cropped to ink, fitted into the square without distortion on white.
fn texteller_tensor(crop: &ImageBuffer, size: usize) -> Vec<f32> {
    let norm = |v: f32| (v / 255.0 - 0.954_546_7) / 0.153_944_45;
    let mut plane = vec![norm(255.0); size * size];
    let (w, h) = (crop.width as usize, crop.height as usize);
    if w == 0 || h == 0 {
        return plane;
    }
    let luma: Vec<f32> = (0..h * w)
        .map(|i| crop.luma_at((i % w) as u32, (i / w) as u32) as f32)
        .collect();
    let (x0, y0, x1, y1) = ink_bounds(&luma, w, h);
    let Ok(ink) = crop.crop(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32) else {
        return plane;
    };
    let scale = (size - 1) as f32 / (x1 - x0).max(y1 - y0) as f32;
    let fit = |n: usize| ((n as f32 * scale).round() as usize).clamp(1, size - 1);
    let (rw, rh) = (fit(x1 - x0), fit(y1 - y0));
    let rgb = resize_rgb(&ink, rw, rh);
    let (ox, oy) = ((size - rw) / 2, (size - rh) / 2);
    let area = rw * rh;
    for i in 0..area {
        let v = 0.299 * rgb[i] + 0.587 * rgb[area + i] + 0.114 * rgb[2 * area + i];
        plane[(oy + i / rw) * size + ox + i % rw] = norm(v);
    }
    plane
}

/// TexTeller frames its answer in `\[ ... \]`, often with a full stop that is not in the image.
fn unframe(raw: &str) -> &str {
    let t = raw.trim();
    match t
        .strip_prefix(r"\[")
        .and_then(|r| r.trim_end().strip_suffix(r"\]"))
    {
        Some(body) => body.trim().trim_end_matches('.').trim_end(),
        None => t,
    }
}

/// Tier 1b backend: TexTeller 3, which reads printed and handwritten formulas alike.
pub struct TexTellerBackend {
    encoder: Option<Arc<dyn OnnxSession>>,
    decoder: Option<Arc<dyn OnnxSession>>,
    tokenizer: Option<VocabTokenizer>,
    decode_cfg: AutoregressiveConfig,
    input_size: usize,
}

impl Default for TexTellerBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl TexTellerBackend {
    pub fn new() -> Self {
        Self {
            encoder: None,
            decoder: None,
            tokenizer: None,
            decode_cfg: AutoregressiveConfig::default(),
            input_size: 448,
        }
    }

    pub fn with_encoder_decoder(
        mut self,
        encoder: Arc<dyn OnnxSession>,
        decoder: Arc<dyn OnnxSession>,
        tokenizer: VocabTokenizer,
        decode_cfg: AutoregressiveConfig,
    ) -> Self {
        self.encoder = Some(encoder);
        self.decoder = Some(decoder);
        self.tokenizer = Some(tokenizer);
        self.decode_cfg = decode_cfg;
        self
    }

    pub fn has_weights(&self) -> bool {
        self.encoder.is_some() && self.decoder.is_some() && self.tokenizer.is_some()
    }

    /// Free the memory of the model until it is needed again.
    pub fn release(&self) {
        [&self.encoder, &self.decoder]
            .into_iter()
            .flatten()
            .for_each(|s| s.release());
    }
}

impl LineRecognizer for TexTellerBackend {
    fn model_id(&self) -> &str {
        MODEL_TEXTELLER
    }

    fn recognize_crop(&self, crop: &ImageBuffer, hint: &str) -> Result<RecognitionOutput> {
        if let (Some(enc), Some(dec), Some(tok)) = (&self.encoder, &self.decoder, &self.tokenizer) {
            let size = self.input_size;
            let (hidden, shape) = enc.run(&texteller_tensor(crop, size), &[1, 1, size, size])?;
            let decoded = autoregressive_encoder_decoder_decode(
                dec.as_ref(),
                &hidden,
                &shape,
                self.decode_cfg,
            )?;
            let tex = normalize_latex(unframe(&tok.decode(&decoded.token_ids)));
            return Ok(RecognitionOutput {
                text: tex.clone(),
                confidence: decoded.confidence,
                latex: Some(tex),
                ..Default::default()
            });
        }
        let raw = format!(
            r"\text{{math\_inline}}({}x{}, {hint})",
            crop.width, crop.height
        );
        let tex = normalize_latex(&raw);
        Ok(RecognitionOutput {
            text: tex.clone(),
            confidence: 0.84,
            latex: Some(tex),
            ..Default::default()
        })
    }
}

/// PP-FormulaNet input: grayscale, cropped to ink, fitted into `size x size` without distortion,
/// centred, and normalized with the UniMERNet statistics.
fn formulanet_tensor(crop: &ImageBuffer, channels: usize, size: usize) -> Vec<f32> {
    let (w, h) = (crop.width as usize, crop.height as usize);
    let luma: Vec<f32> = (0..h * w)
        .map(|i| crop.luma_at((i % w) as u32, (i / w) as u32) as f32)
        .collect();
    let (x0, y0, x1, y1) = ink_bounds(&luma, w, h);
    let (cw, ch) = ((x1 - x0) as f32, (y1 - y0) as f32);
    let scale = size as f32 / cw.max(ch);
    let rw = ((cw * scale).round() as usize).clamp(1, size);
    let rh = ((ch * scale).round() as usize).clamp(1, size);
    let (ox, oy) = ((size - rw) / 2, (size - rh) / 2);
    let norm = |v: f32| (v / 255.0 - 0.7931) / 0.1738;
    // The reference preprocessing pads with black, and the model misreads white padding as rows.
    let mut plane = vec![norm(0.0); size * size];
    for y in 0..rh {
        for x in 0..rw {
            // Box average over the source footprint of this pixel.
            let sx0 = x0 + (x as f32 / scale) as usize;
            let sy0 = y0 + (y as f32 / scale) as usize;
            let sx1 = (x0 + ((x + 1) as f32 / scale).ceil() as usize)
                .clamp(sx0 + 1, x1.max(sx0 + 1))
                .min(w);
            let sy1 = (y0 + ((y + 1) as f32 / scale).ceil() as usize)
                .clamp(sy0 + 1, y1.max(sy0 + 1))
                .min(h);
            let (mut sum, mut n) = (0.0f32, 0.0f32);
            for sy in sy0.min(h - 1)..sy1 {
                for sx in sx0.min(w - 1)..sx1 {
                    sum += luma[sy * w + sx];
                    n += 1.0;
                }
            }
            plane[(oy + y) * size + ox + x] = norm(if n > 0.0 { sum / n } else { 255.0 });
        }
    }
    plane.repeat(channels.max(1))
}

/// Run a graph that contains encoder, decoder and generation loop (the official PP-FormulaNet
/// export). It returns token ids without probabilities, so confidence is derived from whether the
/// LaTeX is well-formed.
fn run_formula_graph(
    session: &Arc<dyn OnnxSession>,
    tok: &VocabTokenizer,
    channels: usize,
    size: usize,
    crop: &ImageBuffer,
) -> Result<RecognitionOutput> {
    let (ids, _) = session.run_token_ids(
        &formulanet_tensor(crop, channels, size),
        &[1, channels, size, size],
    )?;
    let tokens: Vec<u32> = ids
        .iter()
        .skip_while(|&&id| id <= 2)
        .take_while(|&&id| id != 2)
        .filter(|&&id| id > 2)
        .map(|&id| id as u32)
        .collect();
    let raw = tok.decode(&tokens);
    let tex = normalize_latex(&raw);
    let balanced = raw.matches('{').count() == raw.matches('}').count();
    let confidence = match (tex.is_empty(), balanced) {
        (true, _) => 0.0,
        (_, true) => 0.90,
        _ => 0.60,
    };
    Ok(RecognitionOutput {
        text: tex.clone(),
        confidence,
        latex: Some(tex),
        ..Default::default()
    })
}

/// Tier 2 backend: PP-FormulaNet+M in its official one-file export, which maps an image to token ids.
#[derive(Default)]
pub struct PpFormulaNetPlusMBackend {
    graph: Option<(Arc<dyn OnnxSession>, VocabTokenizer)>,
}

impl PpFormulaNetPlusMBackend {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_single_graph(
        mut self,
        session: Arc<dyn OnnxSession>,
        tokenizer: VocabTokenizer,
    ) -> Self {
        self.graph = Some((session, tokenizer));
        self
    }

    pub fn has_weights(&self) -> bool {
        self.graph.is_some()
    }

    /// Free the memory of the model until it is needed again.
    pub fn release(&self) {
        if let Some((session, _)) = &self.graph {
            session.release();
        }
    }
}

impl LineRecognizer for PpFormulaNetPlusMBackend {
    fn model_id(&self) -> &str {
        MODEL_PPFORMULANET_M
    }

    fn recognize_crop(&self, crop: &ImageBuffer, _hint: &str) -> Result<RecognitionOutput> {
        if let Some((session, tok)) = &self.graph {
            let (channels, side) = session.image_input_size()?;
            return run_formula_graph(
                session,
                tok,
                channels.unwrap_or(1),
                side.unwrap_or(384),
                crop,
            );
        }
        let raw = format!(
            r"\frac{{\partial f}}{{\partial x}} = {} \cdot {}",
            crop.width, crop.height
        );
        let tex = normalize_latex(&raw);
        Ok(RecognitionOutput {
            text: tex.clone(),
            confidence: 0.94,
            latex: Some(tex),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;
    use std::sync::Mutex;

    struct MockEnc;
    impl OnnxSession for MockEnc {
        fn model_id(&self) -> &str {
            "mock-math-enc"
        }
        fn run(&self, _input: &[f32], _shape: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            Ok((vec![0.25; 4], vec![1, 2, 2]))
        }
    }

    struct MockDec {
        seq: Vec<usize>,
        idx: Mutex<usize>,
    }
    impl OnnxSession for MockDec {
        fn model_id(&self) -> &str {
            "mock-math-dec"
        }
        fn run(&self, _input: &[f32], _shape: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            let mut i = self.idx.lock().unwrap();
            let t = self.seq.get(*i).copied().unwrap_or(1);
            *i += 1;
            let mut logits = vec![-10.0f32; 6];
            logits[t] = 10.0;
            Ok((logits, vec![1, 6]))
        }
    }

    #[test]
    fn normalizes_and_balances_latex() {
        assert_eq!(normalize_latex("$$  \\frac{a}{b  $$"), r"\frac{a}{b}");
        assert_eq!(normalize_latex("x^2}} + 1"), "x^2 + 1");
        assert_eq!(
            normalize_latex(r"\begin{array} { r } { x = 1 } \end{array}"),
            "{ x = 1 }"
        );
        assert_eq!(
            normalize_latex(r"\begin{array} { r } a \\ b \end{array}"),
            r"\begin{array} { r } a \\ b \end{array}"
        );
        assert_eq!(
            normalize_latex(r"\begin{matrix} x = 1 \end{matrix}"),
            "x = 1"
        );
        assert_eq!(
            normalize_latex(r"\begin{matrix} a & b \end{matrix}"),
            r"\begin{matrix} a & b \end{matrix}"
        );
        assert_eq!(normalize_latex(r"\int\hskip-10.0ptudv=uv"), r"\int udv=uv");
        assert_eq!(normalize_latex(r"a\hspace{1em}b"), "a b");
        assert_eq!(normalize_latex(r"\sqrt{k\over m}"), r"\sqrt{\frac{k}{m}}");
        assert_eq!(
            normalize_latex(r"{{a\over b}\over\overline{c}}"),
            r"{\frac{{\frac{a}{b}}}{\overline{c}}}"
        );
        assert_eq!(normalize_latex(r"\scriptstyle x ^ { \, 2 }"), "x ^ { 2 }");
        assert_eq!(
            normalize_latex(r"\operatorname { c o s } ^ { 2 } x"),
            r"\cos ^ { 2 } x"
        );
        assert_eq!(normalize_latex(r"\operatorname* { l i m } x"), r"\lim x");
        assert_eq!(
            normalize_latex(r"\underset { n = 1 } { \overset { \infty } { \sum } } n"),
            r"\sum _ { n = 1 } ^ { \infty } n"
        );
        assert_eq!(
            normalize_latex(r"\overset { a } { b }"),
            r"\overset { a } { b }"
        );
        assert_eq!(
            normalize_latex(r"\left( x^2 + 1"),
            r"\left( x^2 + 1 \right."
        );
    }

    #[test]
    fn math_backend_runs_end_to_end_encoder_decoder() {
        let tok = VocabTokenizer::from_pairs(
            [
                (0, "<s>".into()),
                (1, "</s>".into()),
                (2, r"\frac{a}".into()),
                (3, "{b".into()), // intentionally unclosed brace to test normalizer
            ],
            vec![0, 1],
        );
        let cfg = AutoregressiveConfig {
            bos_id: 0,
            eos_id: 1,
            max_tokens: 8,
            beam_width: 1,
        };
        let backend = TexTellerBackend::new().with_encoder_decoder(
            Arc::new(MockEnc),
            Arc::new(MockDec {
                seq: vec![2, 3, 1],
                idx: Mutex::new(0),
            }),
            tok,
            cfg,
        );
        let crop = ImageBuffer::new(40, 20, PixelFormat::Gray8, vec![240; 800]).unwrap();
        let out = backend.recognize_crop(&crop, "en").unwrap();
        assert_eq!(out.latex.as_deref(), Some(r"\frac{a}{b}"));
        assert!(out.confidence > 0.99);
    }

    struct IdGraph;
    impl OnnxSession for IdGraph {
        fn model_id(&self) -> &str {
            "ids"
        }
        fn run(&self, input: &[f32], shape: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            assert_eq!(input.len(), shape.iter().product::<usize>());
            Ok((vec![0.0, 3.0, 4.0, 2.0, 4.0], vec![1, 5]))
        }
    }

    #[test]
    fn formulanet_input_is_padded_with_black_around_the_ink() {
        // Dark bar on white: cropped to the ink it fills the width; the rest must be black.
        let mut d = vec![255u8; 80 * 40];
        d[18 * 80 + 10..18 * 80 + 70].fill(0);
        d[21 * 80 + 10..21 * 80 + 70].fill(0);
        let img = ImageBuffer::new(80, 40, PixelFormat::Gray8, d).unwrap();
        let t = formulanet_tensor(&img, 1, 64);
        let (black, white) = (-0.7931 / 0.1738, (1.0 - 0.7931) / 0.1738);
        assert!((t[0] - black).abs() < 1e-3 && (t[63 * 64 + 63] - black).abs() < 1e-3);
        assert!(t[32 * 64 + 32] > white - 0.5);
    }

    #[test]
    fn single_graph_formulanet_stops_at_eos() {
        let tok = VocabTokenizer::from_pairs([(3, "x".into()), (4, "^{2}".into())], vec![0, 1, 2]);
        let b = PpFormulaNetPlusMBackend::new().with_single_graph(Arc::new(IdGraph), tok);
        assert!(b.has_weights());
        let crop =
            ImageBuffer::new(50, 20, fusion_ocr_core::PixelFormat::Gray8, vec![255; 1000]).unwrap();
        let o = b.recognize_crop(&crop, "en").unwrap();
        assert_eq!(o.latex.as_deref(), Some("x^{2}"));
    }
}
