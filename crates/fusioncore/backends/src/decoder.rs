use fusion_ocr_core::Result;

use crate::ctc::softmax;
use crate::OnnxSession;

/// Parameters for autoregressive token decoding (TrOCR / TexTeller / PP-FormulaNet+M).
#[derive(Debug, Clone, Copy)]
pub struct AutoregressiveConfig {
    pub bos_id: u32,
    pub eos_id: u32,
    pub max_tokens: usize,
    pub beam_width: usize,
}

impl Default for AutoregressiveConfig {
    fn default() -> Self {
        Self {
            bos_id: 2,
            eos_id: 2,
            max_tokens: 128,
            beam_width: 1,
        }
    }
}

impl AutoregressiveConfig {
    /// Parse `decoder_start_token_id` and `eos_token_id` from a HuggingFace `config.json`.
    pub fn from_hf_config_file(path: &std::path::Path, default_bos: u32, default_eos: u32) -> Self {
        let mut cfg = Self {
            bos_id: default_bos,
            eos_id: default_eos,
            max_tokens: 128,
            beam_width: 1,
        };
        let Ok(raw) = std::fs::read_to_string(path) else {
            return cfg;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return cfg;
        };
        if let Some(b) = v
            .get("decoder_start_token_id")
            .or_else(|| v.pointer("/decoder/decoder_start_token_id"))
            .and_then(|x| x.as_u64())
        {
            cfg.bos_id = b as u32;
        }
        if let Some(e) = v
            .get("eos_token_id")
            .or_else(|| v.pointer("/decoder/eos_token_id"))
            .and_then(|x| {
                x.as_u64().or_else(|| {
                    x.as_array()
                        .and_then(|a| a.first())
                        .and_then(|y| y.as_u64())
                })
            })
        {
            cfg.eos_id = e as u32;
        }
        cfg
    }
}

/// Output of autoregressive decoding: generated token IDs (excluding BOS/EOS)
/// and mean per-token probability confidence in `[0.0, 1.0]`.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoregressiveOutput {
    pub token_ids: Vec<u32>,
    pub confidence: f32,
}

/// Guard against degenerate autoregressive token repetition loops
/// (8 identical consecutive tokens or 4× repeated phrases of up to 40 tokens).
pub fn truncate_repetition_loop(generated_ids: &mut Vec<u32>) -> bool {
    let gl = generated_ids.len();
    if gl >= 8
        && generated_ids[gl - 8..]
            .iter()
            .all(|&t| t == generated_ids[gl - 1])
    {
        generated_ids.truncate(gl - 7);
        return true;
    }
    for p in 2..=40 {
        if gl >= 4 * p
            && generated_ids[gl - p..] == generated_ids[gl - 2 * p..gl - p]
            && generated_ids[gl - p..] == generated_ids[gl - 3 * p..gl - 2 * p]
            && generated_ids[gl - p..] == generated_ids[gl - 4 * p..gl - 3 * p]
        {
            generated_ids.truncate(gl - 3 * p);
            return true;
        }
    }
    false
}

/// A reading this doubtful after so many tokens never became usable; finishing it costs seconds.
const HOPELESS: (usize, f32) = (16, 0.55);

/// Greedy loop shared by all decoders. `next` maps the token history to next-position logits.
fn greedy_loop(
    cfg: AutoregressiveConfig,
    mut next: impl FnMut(&[i64]) -> Result<Vec<f32>>,
) -> Result<AutoregressiveOutput> {
    let mut history: Vec<i64> = vec![cfg.bos_id as i64];
    let mut generated: Vec<u32> = Vec::new();
    let mut conf_sum = 0.0f32;
    let mut steps = 0usize;
    // Without an end the output is a failed read; do not let it outrank other engines.
    let mut finished = false;
    for _ in 0..cfg.max_tokens {
        let logits = next(&history)?;
        if logits.is_empty() {
            break;
        }
        let probs = softmax(&logits);
        let (best_id, &best_prob) = probs
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap_or((cfg.eos_id as usize, &0.0));
        let next_id = best_id as u32;
        if next_id == cfg.eos_id && !generated.is_empty() {
            finished = true;
            break;
        }
        history.push(next_id as i64);
        generated.push(next_id);
        conf_sum += best_prob;
        steps += 1;
        let hopeless = steps >= HOPELESS.0 && conf_sum < HOPELESS.1 * steps as f32;
        if hopeless || truncate_repetition_loop(&mut generated) {
            break;
        }
    }
    if !finished {
        conf_sum *= 0.5;
    }
    Ok(AutoregressiveOutput {
        confidence: if steps == 0 {
            0.0
        } else {
            conf_sum / steps as f32
        },
        token_ids: generated,
    })
}

fn last_row(logits: Vec<f32>, shape: &[usize]) -> Vec<f32> {
    let vocab = shape.last().copied().unwrap_or(0);
    if vocab == 0 || logits.len() < vocab {
        return Vec::new();
    }
    logits[logits.len() - vocab..].to_vec()
}

/// Greedy autoregressive decoding driving a single-input `decoder` step-by-step.
pub fn autoregressive_greedy_decode(
    decoder: &dyn OnnxSession,
    cfg: AutoregressiveConfig,
) -> Result<AutoregressiveOutput> {
    greedy_loop(cfg, |history| {
        let input: Vec<f32> = history.iter().map(|&id| id as f32).collect();
        let (logits, shape) = decoder.run(&input, &[1, history.len()])?;
        Ok(last_row(logits, &shape))
    })
}

/// Greedy decoding for encoder-decoder ONNX models. Uses the key/value cache when the graph
/// exposes one, so each step costs one token instead of the whole prefix.
pub fn autoregressive_encoder_decoder_decode(
    decoder: &dyn OnnxSession,
    encoder_hidden: &[f32],
    hidden_shape: &[usize],
    cfg: AutoregressiveConfig,
) -> Result<AutoregressiveOutput> {
    if let Some(mut state) = decoder.start_cached_decode(encoder_hidden, hidden_shape)? {
        return greedy_loop(cfg, |history| state.step(history[history.len() - 1]));
    }
    greedy_loop(cfg, |history| {
        let (logits, shape) = decoder.run_encoder_decoder(
            history,
            &[1, history.len()],
            encoder_hidden,
            hidden_shape,
        )?;
        Ok(last_row(logits, &shape))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn output_without_an_end_is_not_trusted() {
        let cfg = AutoregressiveConfig {
            bos_id: 0,
            eos_id: 1,
            max_tokens: 200,
            beam_width: 1,
        };
        let sure = |id: usize| {
            (0..60)
                .map(|i| if i == id { 20.0 } else { 0.0 })
                .collect::<Vec<f32>>()
        };
        // Twenty different tokens over and over.
        let looping = greedy_loop(cfg, |h| Ok(sure(2 + h.len() % 20))).unwrap();
        assert!(looping.confidence < 0.51 && looping.token_ids.len() < 40);
        let cut = greedy_loop(
            AutoregressiveConfig {
                max_tokens: 10,
                ..cfg
            },
            |h| Ok(sure(2 + h.len())),
        )
        .unwrap();
        assert!(cut.confidence < 0.51);
        let unsure = greedy_loop(cfg, |h| {
            Ok((0..60)
                .map(|i| if i == 2 + h.len() % 50 { 3.0 } else { 0.0 })
                .collect())
        })
        .unwrap();
        assert!(unsure.confidence < 0.30 && unsure.token_ids.len() == HOPELESS.0);
        let ended = greedy_loop(cfg, |h| {
            Ok(sure(if h.len() > 10 { 1 } else { 2 + h.len() }))
        })
        .unwrap();
        assert!(ended.confidence > 0.99);
    }

    struct MockDecoder {
        script: Vec<usize>,
        step: Mutex<usize>,
    }

    impl OnnxSession for MockDecoder {
        fn model_id(&self) -> &str {
            "mock-dec"
        }

        fn run(&self, _input: &[f32], _shape: &[usize]) -> Result<(Vec<f32>, Vec<usize>)> {
            let mut st = self.step.lock().unwrap();
            let target = self.script.get(*st).copied().unwrap_or(1);
            *st += 1;
            let vocab = 6usize;
            let mut logits = vec![-10.0f32; vocab];
            logits[target] = 10.0;
            Ok((logits, vec![1, vocab]))
        }
    }

    #[test]
    fn greedy_decoder_emits_until_eos() {
        let dec = MockDecoder {
            script: vec![3, 4, 5, 1],
            step: Mutex::new(0),
        };
        let cfg = AutoregressiveConfig {
            bos_id: 0,
            eos_id: 1,
            max_tokens: 16,
            beam_width: 1,
        };
        let out = autoregressive_greedy_decode(&dec, cfg).unwrap();
        assert_eq!(out.token_ids, vec![3, 4, 5]);
        assert!(out.confidence > 0.99);
    }

    #[test]
    fn encoder_decoder_passes_hidden_states() {
        let dec = MockDecoder {
            script: vec![2, 4, 1],
            step: Mutex::new(0),
        };
        let cfg = AutoregressiveConfig {
            bos_id: 0,
            eos_id: 1,
            max_tokens: 16,
            beam_width: 1,
        };
        let hidden = vec![0.1f32; 8];
        let out = autoregressive_encoder_decoder_decode(&dec, &hidden, &[1, 2, 4], cfg).unwrap();
        assert_eq!(out.token_ids, vec![2, 4]);
        assert!(out.confidence > 0.99);
    }
}
