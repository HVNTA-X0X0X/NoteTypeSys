use fusion_ocr_core::{ModelDescriptor, ModelRegistry};

pub const MODEL_PPOCR_V6_SMALL: &str = "pp-ocrv6-small";
pub const MODEL_TROCR_HANDWRITING: &str = "trocr-small-handwritten";
pub const MODEL_TEXTELLER: &str = "texteller-3";
pub const MODEL_PPFORMULANET_M: &str = "pp-formulanet-plus-m";
pub const MODEL_LANGUAGE_PACKS: &str = "pp-ocrv5-language-packs";
pub const MODEL_UVDOC: &str = "uvdoc";
pub const MODEL_VLM_SIDECAR: &str = "paddleocr-vl-1.8";

/// The models, with paths below the models folder and the memory each was measured to need on CPU.
pub fn default_model_catalog() -> Vec<ModelDescriptor> {
    vec![
        ModelDescriptor {
            id: MODEL_PPOCR_V6_SMALL.into(),
            display_name: "PP-OCRv6 Small (50 Languages)".into(),
            filename: "ppocrv6_det.onnx, ppocrv6_rec.onnx".into(),
            size_mb: 31.0,
            ram_budget_mb: 150.0,
            quantization: "FP32".into(),
            expected_sha256: None,
            languages: 50,
            role: "Tier 0 default printed detector + multilingual CTC recognizer".into(),
        },
        ModelDescriptor {
            id: MODEL_LANGUAGE_PACKS.into(),
            display_name: "PP-OCRv5 Language Packs".into(),
            filename: "languages/".into(),
            size_mb: 76.0,
            ram_budget_mb: 150.0,
            quantization: "FP32".into(),
            expected_sha256: None,
            languages: 40,
            role: "Scripts the default recognizer does not know".into(),
        },
        ModelDescriptor {
            id: MODEL_TROCR_HANDWRITING.into(),
            display_name: "TrOCR Handwritten".into(),
            filename: "handwriting/".into(),
            size_mb: 133.0,
            ram_budget_mb: 150.0,
            quantization: "FP32 encoder, INT8 decoder".into(),
            expected_sha256: None,
            languages: 1,
            role: "Tier 1a selective cursive/handwritten line recognizer".into(),
        },
        ModelDescriptor {
            id: MODEL_TEXTELLER.into(),
            display_name: "TexTeller 3 (Printed and Handwritten Math)".into(),
            filename: "texteller/".into(),
            size_mb: 304.0,
            ram_budget_mb: 400.0,
            quantization: "INT8".into(),
            expected_sha256: None,
            languages: 1,
            role: "Tier 1b printed and handwritten formula-to-LaTeX recognizer".into(),
        },
        ModelDescriptor {
            id: MODEL_PPFORMULANET_M.into(),
            display_name: "PP-FormulaNet+M (Heavy Math)".into(),
            filename: "formulanet.onnx".into(),
            size_mb: 596.0,
            ram_budget_mb: 1500.0,
            quantization: "FP32".into(),
            expected_sha256: None,
            languages: 1,
            role: "Tier 2 escalated display/multi-line equation recognizer ($$...$$)".into(),
        },
        ModelDescriptor {
            id: MODEL_UVDOC.into(),
            display_name: "UVDoc (Page Flattening)".into(),
            filename: "uvdoc/".into(),
            size_mb: 30.0,
            ram_budget_mb: 65.0,
            quantization: "FP32".into(),
            expected_sha256: None,
            languages: 0,
            role: "Finds and flattens creased, curled or tilted pages in photos".into(),
        },
        ModelDescriptor {
            id: MODEL_VLM_SIDECAR.into(),
            display_name: "PaddleOCR-VL-1.8 (0.9B Sidecar)".into(),
            filename: "vlm/".into(),
            size_mb: 1800.0,
            ram_budget_mb: 0.0, // Out-of-process HTTP sidecar
            quantization: "GGUF (external process)".into(),
            expected_sha256: None,
            languages: 100,
            role: "Tier 3 full-document VLM fallback (tables, complex layouts)".into(),
        },
    ]
}

/// Registers the full catalog into a `ModelRegistry`.
pub fn register_default_models(registry: &mut ModelRegistry) {
    for desc in default_model_catalog() {
        registry.register(desc);
    }
}
