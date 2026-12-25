use std::sync::Arc;

use fusion_ocr_core::{ImageBuffer, OcrError, PixelFormat, Result};

use crate::decoder::{autoregressive_encoder_decoder_decode, AutoregressiveConfig};
use crate::manifest::MODEL_TROCR_HANDWRITING;
use crate::ppocr_v6::resize_rgb;
use crate::tokenizer::VocabTokenizer;
use crate::{LineRecognizer, OnnxSession, RecognitionOutput};

/// Normalize a crop to a `[1, 3, size, size]` tensor with mean and standard deviation 0.5.
///
/// The crop is stretched to the square, which is what TrOCR was trained on, using
/// an antialiased filter so that thin strokes survive large reductions.
pub fn normalize_vit_patch(crop: &ImageBuffer, size: usize) -> Vec<f32> {
    let s = size.max(16);
    if crop.width == 0 || crop.height == 0 {
        return vec![1.0; 3 * s * s];
    }
    let mut out = resize_rgb(crop, s, s);
    out.iter_mut().for_each(|v| *v = *v / 127.5 - 1.0);
    out
}

/// TrOCR's training transcripts put spaces around punctuation (`to him , too .`); undo that.
fn join_punctuation(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut open_quote = false;
    let mut glue = false;
    for w in text.split_whitespace() {
        let closing = w.chars().all(|c| ".,;:!?)".contains(c)) || (w == "\"" && open_quote);
        if !out.is_empty() && !closing && !glue {
            out.push(' ');
        }
        glue = w == "(" || (w == "\"" && !open_quote);
        if w == "\"" {
            open_quote = !open_quote;
        }
        out.push_str(w);
    }
    out
}

/// Tier 1a backend: TrOCR (selective cursive/handwritten line recognizer).
///
/// Runs a real two-stage ViT encoder → autoregressive decoder → HuggingFace tokenizer
/// pipeline whenever `encoder`, `decoder`, and `tokenizer` are attached.
pub struct TrOcrHandwritingBackend {
    encoder: Option<Arc<dyn OnnxSession>>,
    decoder: Option<Arc<dyn OnnxSession>>,
    tokenizer: Option<VocabTokenizer>,
    decode_cfg: AutoregressiveConfig,
    input_size: usize,
}

impl Default for TrOcrHandwritingBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl TrOcrHandwritingBackend {
    pub fn new() -> Self {
        Self {
            encoder: None,
            decoder: None,
            tokenizer: None,
            decode_cfg: AutoregressiveConfig::default(),
            input_size: 384,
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

/// Split an ultra-wide text line into 2 or 3 chunks at the lightest vertical gap so that
/// TrOCR's square 384x384 input does not crush thin handwriting strokes.
fn split_wide_crop(crop: &ImageBuffer) -> Option<Vec<ImageBuffer>> {
    let (w, h) = (crop.width as usize, crop.height.max(1) as usize);
    if w <= 16 * h {
        return None;
    }
    let k = if w > 30 * h { 3 } else { 2 };
    let search = (w * 12 / 100).max(4);
    let col_luma = |x: usize| -> u32 {
        (0..h)
            .map(|y| crop.luma_at(x as u32, y as u32) as u32)
            .sum()
    };
    let mut cuts = vec![0usize];
    for c in 1..k {
        let target = w * c / k;
        let lo = target
            .saturating_sub(search)
            .max(*cuts.last().unwrap_or(&0) + h);
        let hi = (target + search).min(w.saturating_sub(h));
        if lo >= hi {
            return None;
        }
        let best = (lo..=hi).max_by_key(|&x| col_luma(x)).unwrap_or(target);
        cuts.push(best);
    }
    cuts.push(w);
    let mut out = Vec::with_capacity(k);
    for pair in cuts.windows(2) {
        let (x0, x1) = (pair[0], pair[1]);
        let cw = x1 - x0;
        if cw == 0 {
            return None;
        }
        let mut pixels = Vec::with_capacity(cw * h);
        for y in 0..h {
            for x in x0..x1 {
                pixels.push(crop.luma_at(x as u32, y as u32));
            }
        }
        out.push(ImageBuffer::new(cw as u32, h as u32, PixelFormat::Gray8, pixels).ok()?);
    }
    Some(out)
}

impl LineRecognizer for TrOcrHandwritingBackend {
    fn model_id(&self) -> &str {
        MODEL_TROCR_HANDWRITING
    }

    fn recognize_crop(&self, crop: &ImageBuffer, _hint: &str) -> Result<RecognitionOutput> {
        if let (Some(enc), Some(dec), Some(tok)) = (&self.encoder, &self.decoder, &self.tokenizer) {
            if let Some(chunks) = split_wide_crop(crop) {
                let mut texts = Vec::with_capacity(chunks.len());
                let mut weighted_conf = 0.0f32;
                let mut total_chars = 0usize;
                for ch in &chunks {
                    let tensor = normalize_vit_patch(ch, self.input_size);
                    let (hidden, hidden_shape) =
                        enc.run(&tensor, &[1, 3, self.input_size, self.input_size])?;
                    let decoded = autoregressive_encoder_decoder_decode(
                        dec.as_ref(),
                        &hidden,
                        &hidden_shape,
                        self.decode_cfg,
                    )?;
                    let t = join_punctuation(&tok.decode(&decoded.token_ids));
                    if !t.is_empty() {
                        let n = t.chars().count();
                        weighted_conf += decoded.confidence * n as f32;
                        total_chars += n;
                        texts.push(t);
                    }
                }
                return Ok(RecognitionOutput {
                    text: texts.join(" "),
                    confidence: if total_chars > 0 {
                        weighted_conf / total_chars as f32
                    } else {
                        0.0
                    },
                    latex: None,
                    ..Default::default()
                });
            }
            let tensor = normalize_vit_patch(crop, self.input_size);
            let (hidden, hidden_shape) =
                enc.run(&tensor, &[1, 3, self.input_size, self.input_size])?;
            let decoded = autoregressive_encoder_decoder_decode(
                dec.as_ref(),
                &hidden,
                &hidden_shape,
                self.decode_cfg,
            )?;
            let text = join_punctuation(&tok.decode(&decoded.token_ids));
            return Ok(RecognitionOutput {
                text,
                confidence: decoded.confidence,
                latex: None,
                ..Default::default()
            });
        }

        Err(OcrError::NotReady("TrOCR weights are not loaded".into()))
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
            "mock-trocr-enc"
        }
        fn run(&self, _input: &[f32], _shape: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            Ok((vec![0.5; 4], vec![1, 2, 2]))
        }
    }

    struct MockDec {
        seq: Vec<usize>,
        idx: Mutex<usize>,
    }
    impl OnnxSession for MockDec {
        fn model_id(&self) -> &str {
            "mock-trocr-dec"
        }
        fn run(&self, _input: &[f32], _shape: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            let mut i = self.idx.lock().unwrap();
            let t = self.seq.get(*i).copied().unwrap_or(1);
            *i += 1;
            let mut logits = vec![-10.0f32; 5];
            logits[t] = 10.0;
            Ok((logits, vec![1, 5]))
        }
    }

    #[test]
    fn punctuation_is_joined_to_its_word() {
        assert_eq!(
            join_punctuation("\" Hello , Dad ! \" Bill said ( again ) ."),
            "\"Hello, Dad!\" Bill said (again)."
        );
        assert_eq!(join_punctuation("3.5 kg , not 4"), "3.5 kg, not 4");
    }

    #[test]
    fn trocr_runs_end_to_end_encoder_decoder_tokenizer() {
        let tok = VocabTokenizer::from_pairs(
            [
                (0, "<s>".into()),
                (1, "</s>".into()),
                (2, "Quick".into()),
                (3, "Ġnote".into()),
            ],
            vec![0, 1],
        );
        let cfg = AutoregressiveConfig {
            bos_id: 0,
            eos_id: 1,
            max_tokens: 8,
            beam_width: 1,
        };
        let backend = TrOcrHandwritingBackend::new().with_encoder_decoder(
            Arc::new(MockEnc),
            Arc::new(MockDec {
                seq: vec![2, 3, 1],
                idx: Mutex::new(0),
            }),
            tok,
            cfg,
        );
        let crop = ImageBuffer::new(32, 16, PixelFormat::Gray8, vec![240; 512]).unwrap();
        let out = backend.recognize_crop(&crop, "en").unwrap();
        assert_eq!(out.text, "Quick note");
        assert!(out.confidence > 0.99);
    }

    #[test]
    fn split_wide_crop_splits_only_ultra_wide_lines_at_white_gap() {
        let normal = ImageBuffer::new(200, 20, PixelFormat::Gray8, vec![255; 4000]).unwrap();
        assert!(split_wide_crop(&normal).is_none());

        let (w, h) = (400u32, 20u32);
        let mut d = vec![255u8; (w * h) as usize];
        for y in 4..16 {
            for x in 10..190 {
                d[(y * w + x) as usize] = 10;
            }
            for x in 210..390 {
                d[(y * w + x) as usize] = 10;
            }
        }
        let wide = ImageBuffer::new(w, h, PixelFormat::Gray8, d).unwrap();
        let parts = split_wide_crop(&wide).expect("expected split");
        assert_eq!(parts.len(), 2);
        assert!(
            (190..=210).contains(&parts[0].width),
            "cut missed gap: {}",
            parts[0].width
        );
    }
}
