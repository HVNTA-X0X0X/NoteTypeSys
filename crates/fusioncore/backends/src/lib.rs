pub mod ctc;
pub mod dbnet;
pub mod decoder;
pub mod language_pack;
pub mod manifest;
pub mod math;
#[cfg(feature = "onnx")]
pub mod onnx_ort;
pub mod ppocr_v6;
pub mod script_engine;
pub mod tesseract;
pub mod tokenizer;
pub mod trocr;
pub mod uvdoc;
#[cfg(all(windows, feature = "winai"))]
pub mod winai;
#[cfg(all(windows, feature = "winai"))]
mod winai_bindings;
#[cfg(all(windows, feature = "winocr"))]
pub mod winocr;

use fusion_ocr_core::{ImageBuffer, Point2D, Quad, Result};

/// Trait decoupling ONNX Runtime execution (`ort` crate) from pure-Rust pre/post-processing.
pub trait OnnxSession: Send + Sync {
    fn model_id(&self) -> &str;

    /// Free the memory of the model; the next run loads it again.
    fn release(&self) {}

    /// `(channels, side)` of a fixed-size image input, when the graph declares them.
    fn image_input_size(&self) -> Result<(Option<usize>, Option<usize>)> {
        Ok((None, None))
    }

    /// Run single-input tensor inference on a flat NCHW `f32` tensor.
    fn run(&self, input: &[f32], shape: &[usize]) -> Result<(Vec<f32>, Vec<usize>)>;

    /// Like [`run`](Self::run) but lends the output to `f` instead of copying it. Recognition
    /// logits are `batch x time x 18k classes`, so real sessions override this.
    fn run_with(
        &self,
        input: &[f32],
        shape: &[usize],
        f: &mut dyn FnMut(&[f32], &[usize]),
    ) -> Result<()> {
        let (out, out_shape) = self.run(input, shape)?;
        f(&out, &out_shape);
        Ok(())
    }

    /// Run a self-contained image-to-token graph (PP-FormulaNet) returning `[batch, len]` ids.
    fn run_token_ids(&self, input: &[f32], shape: &[usize]) -> Result<(Vec<i64>, Vec<usize>)> {
        let (out, out_shape) = self.run(input, shape)?;
        Ok((out.iter().map(|&v| v as i64).collect(), out_shape))
    }

    /// Start a KV-cached decode. `None` means the graph has no `past_key_values` inputs and the
    /// caller must re-feed the whole prefix each step.
    fn start_cached_decode<'a>(
        &'a self,
        _encoder_hidden: &'a [f32],
        _hidden_shape: &'a [usize],
    ) -> Result<Option<Box<dyn CachedDecode + 'a>>> {
        Ok(None)
    }

    /// Run two-input encoder-decoder inference (`input_ids: i64`, `encoder_hidden_states: f32`).
    /// Defaults to forwarding `input_ids` cast to `f32` through `run()` for simple mock sessions.
    fn run_encoder_decoder(
        &self,
        input_ids: &[i64],
        id_shape: &[usize],
        _encoder_hidden: &[f32],
        _hidden_shape: &[usize],
    ) -> Result<(Vec<f32>, Vec<usize>)> {
        let f32_ids: Vec<f32> = input_ids.iter().map(|&id| id as f32).collect();
        self.run(&f32_ids, id_shape)
    }
}

/// One in-flight KV-cached sequence. Each call feeds a single token.
pub trait CachedDecode {
    /// Feed `token` and return the vocabulary logits for the next position.
    fn step(&mut self, token: i64) -> Result<Vec<f32>>;
}

/// Detection output from a text detector (DBNet++ / PP-OCRv6 det).
#[derive(Debug, Clone)]
pub struct DetectedRegion {
    pub quad: Quad,
    pub score: f32,
    /// Points along the middle of the line from left to right; empty when not traced.
    pub centre: Vec<Point2D>,
    /// Height of the text measured across the line, unlike the box also right for curved lines.
    pub thickness: f32,
}

/// Recognition output from any line/formula/handwriting backend.
#[derive(Debug, Clone, Default)]
pub struct RecognitionOutput {
    pub text: String,
    pub confidence: f32,
    pub latex: Option<String>,
    /// Per-character horizontal positions; empty when the engine has no alignment.
    pub chars: Vec<CharSpan>,
}

/// One recognized token positioned along the crop, as fractions of crop width.
#[derive(Debug, Clone, PartialEq)]
pub struct CharSpan {
    pub text: String,
    pub confidence: f32,
    pub u0: f32,
    pub u1: f32,
}

/// Text detector interface.
pub trait TextDetector: Send + Sync {
    fn detect(&self, image: &ImageBuffer) -> Result<Vec<DetectedRegion>>;
}

/// Line/crop recognizer interface.
pub trait LineRecognizer: Send + Sync {
    fn model_id(&self) -> &str;
    fn recognize_crop(&self, crop: &ImageBuffer, hint: &str) -> Result<RecognitionOutput>;
}

pub use ctc::{
    ctc_greedy_decode, ctc_prefix_beam_decode, softmax, CtcCharset, CtcDecoded, CtcToken,
};
pub use dbnet::{extract_quads_from_prob_map, fit_oriented_quad, unclip_quad};
pub use decoder::{
    autoregressive_encoder_decoder_decode, autoregressive_greedy_decode, AutoregressiveConfig,
    AutoregressiveOutput,
};
pub use language_pack::PpOcrLanguagePack;
pub use manifest::{
    default_model_catalog, MODEL_PPFORMULANET_M, MODEL_PPOCR_V6_SMALL, MODEL_TEXTELLER,
    MODEL_TROCR_HANDWRITING, MODEL_UVDOC, MODEL_VLM_SIDECAR,
};
pub use math::{normalize_latex, PpFormulaNetPlusMBackend, TexTellerBackend};
#[cfg(feature = "onnx")]
pub use onnx_ort::{shared_env, OrtOnnxSession};
pub use ppocr_v6::PpOcrV6SmallBackend;
pub use script_engine::{Script, ScriptEngine};
pub use tesseract::TesseractEngine;
pub use tokenizer::VocabTokenizer;
pub use trocr::{normalize_vit_patch, TrOcrHandwritingBackend};
pub use uvdoc::UvDocBackend;
#[cfg(all(windows, feature = "winai"))]
pub use winai::WindowsAiTextRecognizer;
#[cfg(all(windows, feature = "winocr"))]
pub use winocr::WindowsMediaOcrEngine;
