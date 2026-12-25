//! Runs real ONNX graphs through ONNX Runtime (needs `--features onnx`).
#![cfg(feature = "onnx")]
use std::path::PathBuf;
use std::sync::Arc;

use fusion_ocr_backends::{
    autoregressive_encoder_decoder_decode, AutoregressiveConfig, LineRecognizer, OnnxSession,
    OrtOnnxSession, PpFormulaNetPlusMBackend, VocabTokenizer,
};
use fusion_ocr_core::{ComputeDevice, ImageBuffer, PixelFormat};

fn load(name: &str) -> OrtOnnxSession {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    OrtOnnxSession::load_file(name, &p, ComputeDevice::Cpu).unwrap()
}

#[test]
fn cached_decoding_carries_self_and_cross_attention_state() {
    let dec = load("tiny_decoder_merged.onnx");
    assert!(dec.has_kv_cache());
    let hidden = [1.0f32, 0.0, 2.0, 0.0];
    let cfg = AutoregressiveConfig {
        bos_id: 1,
        eos_id: 99,
        max_tokens: 6,
        beam_width: 1,
    };
    let out = autoregressive_encoder_decoder_decode(&dec, &hidden, &[1, 2, 2], cfg).unwrap();

    // Next token = (all tokens so far + encoder sum) mod 7, computed without any cache.
    let mut seq = vec![1u32];
    for _ in 0..out.token_ids.len() {
        seq.push((seq.iter().sum::<u32>() + 3) % 7);
    }
    assert!(out.token_ids.len() >= 4, "{:?}", out.token_ids);
    assert_eq!(out.token_ids, seq[1..]);

    // A second decode must start from a clean cache.
    let again = autoregressive_encoder_decoder_decode(&dec, &hidden, &[1, 2, 2], cfg).unwrap();
    assert_eq!(again.token_ids, out.token_ids);
}

#[test]
fn integer_token_graph_becomes_latex() {
    let session = load("tiny_formula.onnx");
    assert_eq!(session.image_input_size().unwrap(), (Some(1), Some(32)));
    assert!(!session.has_kv_cache());
    let tok = VocabTokenizer::from_pairs([(3, "x".into()), (4, "^{2}".into())], vec![0, 1, 2]);
    let session: Arc<dyn OnnxSession> = Arc::new(session);
    let b = PpFormulaNetPlusMBackend::new().with_single_graph(session, tok);
    let img = ImageBuffer::new(40, 20, PixelFormat::Gray8, vec![200; 800]).unwrap();
    assert_eq!(
        b.recognize_crop(&img, "").unwrap().latex.as_deref(),
        Some("x^{2}")
    );
}
