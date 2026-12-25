//! Finds model files on disk and attaches them to the engine.
use std::path::Path;

use fusion_ocr_core::{OcrConfig, Result, TextRecognizer};

use crate::engine::FusionOcrEngine;

#[cfg(feature = "onnx")]
mod onnx {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use fusion_ocr_backends::{
        AutoregressiveConfig, CtcCharset, OrtOnnxSession, PpFormulaNetPlusMBackend,
        PpOcrLanguagePack, PpOcrV6SmallBackend, TexTellerBackend, TrOcrHandwritingBackend,
        UvDocBackend, VocabTokenizer,
    };
    use fusion_ocr_core::{ComputeDevice, Result};

    use crate::engine::FusionOcrEngine;

    fn first(dir: &Path, names: &[&str]) -> Option<PathBuf> {
        names.iter().map(|n| dir.join(n)).find(|p| p.is_file())
    }

    type Seq2Seq = (
        Arc<OrtOnnxSession>,
        Arc<OrtOnnxSession>,
        VocabTokenizer,
        AutoregressiveConfig,
    );

    /// Load an encoder/decoder pair from `dir/<prefix>_*.onnx` or a Hugging Face Optimum export
    /// folder. Merged decoders are preferred because they carry the key/value cache, and full
    /// precision over 8-bit, which doubles TrOCR's character error on handwriting.
    fn seq2seq(
        dir: &Path,
        prefix: &str,
        folders: &[&str],
        device: ComputeDevice,
        default_ids: (u32, u32),
    ) -> Result<Option<Seq2Seq>> {
        let flat = |s: &str| dir.join(format!("{prefix}_{s}"));
        let mut found = {
            let (e, d, t) = (
                flat("encoder.onnx"),
                flat("decoder.onnx"),
                flat("tokenizer.json"),
            );
            (e.is_file() && d.is_file() && t.is_file()).then_some((e, d, t))
        };
        for f in folders {
            if found.is_some() {
                break;
            }
            let sub = dir.join(f);
            let enc = first(
                &sub,
                &["encoder_model.onnx", "encoder_model_quantized.onnx"],
            );
            let dec = first(
                &sub,
                &[
                    "decoder_model_merged.onnx",
                    "decoder_model_merged_quantized.onnx",
                    "decoder_model.onnx",
                    "decoder_model_quantized.onnx",
                ],
            );
            if let (Some(e), Some(d), Some(t)) = (enc, dec, first(&sub, &["tokenizer.json"])) {
                found = Some((e, d, t));
            }
        }
        let Some((enc, dec, tok)) = found else {
            return Ok(None);
        };
        let config = tok.with_file_name("config.json");
        Ok(Some((
            Arc::new(OrtOnnxSession::lazy(format!("{prefix}-enc"), &enc, device)),
            Arc::new(OrtOnnxSession::lazy(format!("{prefix}-dec"), &dec, device)),
            VocabTokenizer::from_hf_json_file(&tok)?,
            AutoregressiveConfig::from_hf_config_file(&config, default_ids.0, default_ids.1),
        )))
    }

    pub fn attach(engine: &mut FusionOcrEngine, dir: &Path) -> Result<()> {
        let device = engine.config.compute_device;
        // Every page needs PP-OCRv6. The other models wait until a line calls for them.
        let load = |id: &str, p: &Path| OrtOnnxSession::load_file(id, p, device).map(Arc::new);

        let det = first(
            dir,
            &[
                "ppocrv6_det.onnx",
                "det.onnx",
                "cache/det_mobile.cpu.opt.onnx",
            ],
        );
        let rec = [
            ("ppocrv6_rec.onnx", "ppocrv6_dict.txt"),
            ("languages/english/rec.onnx", "languages/english/dict.txt"),
            ("languages/latin/rec.onnx", "languages/latin/dict.txt"),
        ]
        .iter()
        .map(|(r, d)| (dir.join(r), dir.join(d)))
        .find(|(r, d)| r.is_file() && d.is_file());
        if let (Some(det), Some((rec, dict))) = (det, &rec) {
            let mut b = PpOcrV6SmallBackend::new(engine.config.language_hints.clone())
                .with_sessions(
                    load("ppocrv6-det", &det)?,
                    load("ppocrv6-rec", rec)?,
                    CtcCharset::from_file(dict)?,
                )
                .with_fixed_width_buckets(device == ComputeDevice::DirectMl);
            if let Some(cls) = first(dir, &["ppocrv6_cls.onnx", "cls.onnx"]) {
                b = b.with_cls_session(load("ppocrv6-cls", &cls)?);
            }
            engine.ppocr = b;
        }

        // Single-script packs, in name order so that results do not depend on the file system.
        if let Ok(entries) = std::fs::read_dir(dir.join("languages")) {
            let mut packs: Vec<PathBuf> =
                entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
            packs.sort();
            for pack in packs {
                let (r, d) = (pack.join("rec.onnx"), pack.join("dict.txt"));
                if !r.is_file() || !d.is_file() || rec.as_ref().is_some_and(|m| m.0 == r) {
                    continue;
                }
                let p = PpOcrLanguagePack::new(
                    Arc::new(OrtOnnxSession::lazy("language-pack", &r, device)),
                    CtcCharset::from_file(&d)?,
                );
                if !p.scripts().is_empty() {
                    engine.script_engines.push(Arc::new(p));
                }
            }
        }

        if let Some((e, d, t, c)) = seq2seq(
            dir,
            "trocr",
            &["handwriting", "handwriting_base"],
            device,
            (2, 2),
        )? {
            engine.trocr = TrOcrHandwritingBackend::new().with_encoder_decoder(e, d, t, c);
        }
        if let Some((e, d, t, mut c)) = seq2seq(dir, "texteller", &["texteller"], device, (0, 2))? {
            // Long derivations and matrices need more tokens than a line of text.
            c.max_tokens = 512;
            engine.texteller = TexTellerBackend::new().with_encoder_decoder(e, d, t, c);
        }

        if let Some(m) = first(dir, &["uvdoc.onnx", "uvdoc/UVDoc_grid.onnx"]) {
            engine.uvdoc = UvDocBackend::new(Arc::new(OrtOnnxSession::lazy("uvdoc", &m, device)));
        }

        // The official PP-FormulaNet export is one graph holding its own decoding loop.
        let model = first(
            dir,
            &[
                "formulanet.onnx",
                "pp_formulanet_plus_m.onnx",
                "formulanet/inference.onnx",
            ],
        );
        let tok = first(
            dir,
            &["formulanet_tokenizer.json", "formulanet/tokenizer.json"],
        );
        if let (Some(m), Some(t)) = (model, tok) {
            engine.formulanet = PpFormulaNetPlusMBackend::new().with_single_graph(
                Arc::new(OrtOnnxSession::lazy("formulanet", &m, device)),
                VocabTokenizer::from_hf_json_file(&t)?,
            );
        }
        Ok(())
    }
}

impl FusionOcrEngine {
    /// Create an engine and attach every model found in `dir` (needs the `onnx` feature).
    pub fn load_from_dir(dir: &Path, config: OcrConfig) -> Result<Self> {
        let mut engine = Self::new(config);
        #[cfg(feature = "onnx")]
        onnx::attach(&mut engine, dir)?;
        // Optional word list, one `word` or `word frequency` per line.
        if let Ok(text) = std::fs::read_to_string(dir.join("lexicon.txt")) {
            engine.corrector.add_frequency_list(&text);
        }
        engine.ensure_ready(&mut |_| {})?;
        Ok(engine)
    }
}
