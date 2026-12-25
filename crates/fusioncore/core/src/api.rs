use crate::image::{ImageBuffer, DEFAULT_MAX_IMAGE_DIMENSION};
use crate::lifecycle::{CancellationToken, FeatureReadyResult, FeatureReadyState, Result};
use crate::types::RecognizedText;
use serde::{Deserialize, Serialize};

/// Compute device preference mirroring `Microsoft.Windows.AI.Imaging.dll`'s
/// `AIComputeDeviceKind` (`0x1800559e0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComputeDevice {
    #[default]
    Auto,
    Cpu,
    DirectMl,
    Cuda,
    CoreMl,
    Npu,
}

/// Operating profile tuned for different notetaking scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrProfile {
    /// Tier 0 only (PP-OCRv6 Small). Sub-50ms target for instant note search.
    FastNote,
    /// Tier 0 + selective Tier 1a/1b/2 (TrOCR / TexTeller / PP-FormulaNet+M).
    #[default]
    BalancedNote,
    /// Aggressively routes formulas through TexTeller + PP-FormulaNet+M.
    MathHeavy,
    /// Prefers TrOCR for ambiguous lines in handwritten notebooks.
    HandwritingHeavy,
    /// Escalates the full page to the PaddleOCR-VL-1.8 sidecar when available.
    FullDocumentVlm,
}

/// Configuration mirroring `OcrEngine` language selection & resource constraints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrConfig {
    pub profile: OcrProfile,
    /// Compute device selection for ONNX Runtime backends.
    pub compute_device: ComputeDevice,
    /// Ordered BCP-47 language hints (mirrors `Bcp47Langs` fallback).
    pub language_hints: Vec<String>,
    /// Maximum pixel side length before aspect-preserving downscale.
    pub max_image_dimension: u32,
    /// Optional OpenAI-compatible HTTP endpoint for `PaddleOCR-VL-1.8` sidecar.
    pub vlm_endpoint: Option<String>,
    /// Soft RAM budget in MiB for the LRU `ModelRegistry`.
    pub memory_budget_mb: usize,
    /// Confidence below which TexTeller escalates to PP-FormulaNet+M.
    pub math_escalation_threshold: f32,
    /// PP-OCRv6 confidence below which a Latin line is taken for handwriting and read by TrOCR.
    /// Print, even when noisy or blurred, scores above 0.95; handwriting mostly does not.
    pub handwriting_escalation_threshold: f32,
    /// IoU threshold for non-maximum suppression during fusion.
    pub nms_iou_threshold: f32,
    /// Whether to apply Tesseract-style Sauvola/Otsu preprocessing & deskew.
    pub enable_preprocess: bool,
    /// Enable incremental line-crop caching for responsive notetaking edits.
    pub enable_line_cache: bool,
    /// Max worker threads for parallel line cropping & classification.
    pub max_workers: usize,
    /// Use an installed `tesseract` binary for scripts PP-OCRv6 cannot read
    /// (Korean, Cyrillic, Arabic, Hebrew, Devanagari, Thai, ...).
    #[serde(default = "default_true")]
    pub enable_tesseract: bool,
}

fn default_true() -> bool {
    true
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            profile: OcrProfile::BalancedNote,
            compute_device: ComputeDevice::Auto,
            language_hints: vec!["en-US".into()],
            max_image_dimension: DEFAULT_MAX_IMAGE_DIMENSION,
            vlm_endpoint: Some("http://127.0.0.1:8088".into()),
            memory_budget_mb: 560,
            math_escalation_threshold: 0.90,
            handwriting_escalation_threshold: 0.95,
            nms_iou_threshold: 0.50,
            enable_preprocess: true,
            enable_line_cache: true,
            max_workers: 4,
            enable_tesseract: true,
        }
    }
}

/// Unique identifier for a scheduled recognition job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct JobId(pub u64);

/// Three-level progressive recognition priority matching the notetaking plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecognitionLevel {
    /// Level 1 (50-150 ms): stroke capture, shape geometry, lightweight detection.
    Immediate,
    /// Level 2 (200-800 ms): printed OCR, handwriting, tables, inline math.
    Standard,
    /// Level 3 (1-5 s): complex display equations, layout refinement, VLM sidecar.
    Refined,
}

/// Event stream emitted progressively by the scheduler so the editor UI stays non-blocking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum OcrEvent {
    DocumentStarted {
        job_id: JobId,
        page_id: u32,
        generation_id: u64,
    },
    RegionDetected {
        job_id: JobId,
        count: usize,
        level: RecognitionLevel,
    },
    RecognitionStarted {
        job_id: JobId,
        level: RecognitionLevel,
    },
    RecognitionUpdated {
        job_id: JobId,
        level: RecognitionLevel,
        elements_updated: usize,
    },
    RecognitionCompleted {
        job_id: JobId,
        total_ms: f32,
        cache_hits: usize,
    },
    RecognitionFailed {
        job_id: JobId,
        reason: String,
    },
    MemoryPressure {
        used_mb: f32,
        budget_mb: f32,
        evicted: Vec<String>,
    },
    DocumentUpdated {
        page_id: u32,
        revision: u64,
    },
}

/// Unified Rust API reconstructed from `Windows.Media.Ocr.OcrEngine` and
/// `Microsoft.Windows.AI.Imaging.TextRecognizer`.
pub trait TextRecognizer {
    fn get_ready_state(&self) -> FeatureReadyState;
    fn ensure_ready(&mut self, on_progress: &mut dyn FnMut(f64)) -> Result<FeatureReadyResult>;
    fn recognize_sync(&mut self, image: &ImageBuffer) -> Result<RecognizedText> {
        let token = CancellationToken::new();
        self.recognize_with_cancel(image, &token)
    }
    fn recognize_with_cancel(
        &mut self,
        image: &ImageBuffer,
        cancel: &CancellationToken,
    ) -> Result<RecognizedText>;
    fn close(&mut self);
}
