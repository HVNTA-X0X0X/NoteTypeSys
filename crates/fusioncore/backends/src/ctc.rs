use std::collections::HashMap;
use std::fs;
use std::path::Path;

use fusion_ocr_core::Result;

/// Output of CTC decoding with mean sequence probability confidence.
#[derive(Debug, Clone, PartialEq)]
pub struct CtcDecoded {
    pub text: String,
    pub confidence: f32,
    /// Emitted tokens with the timestep of their probability peak.
    pub tokens: Vec<CtcToken>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CtcToken {
    pub text: String,
    pub confidence: f32,
    pub timestep: usize,
}

impl CtcDecoded {
    fn empty() -> Self {
        Self {
            text: String::new(),
            confidence: 0.0,
            tokens: Vec::new(),
        }
    }
}

/// Charset dictionary mapping CTC class indices to Unicode tokens.
/// Index `0` is always reserved for the CTC blank token.
#[derive(Debug, Clone)]
pub struct CtcCharset {
    tokens: Vec<String>,
}

impl CtcCharset {
    pub fn from_tokens(mut tokens: Vec<String>) -> Self {
        if tokens.first().map(|s| s.as_str()) != Some("<blank>") {
            tokens.insert(0, "<blank>".into());
        }
        Self { tokens }
    }

    /// Load a PaddleOCR/PP-OCRv6 dictionary file (one token per line).
    /// Drops trailing empty EOF lines while preserving intentional single-space entries.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let content = fs::read_to_string(path)?;
        let mut dict_lines: Vec<String> = content
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
        while dict_lines.last().is_some_and(|s| s.is_empty()) {
            dict_lines.pop();
        }
        let mut tokens = vec!["<blank>".to_string()];
        tokens.extend(dict_lines);
        Ok(Self { tokens })
    }

    /// Compact built-in ASCII fallback charset for self-tests without disk dicts.
    pub fn ascii_default() -> Self {
        let mut tokens = vec!["<blank>".to_string()];
        for ch in ' '..='~' {
            tokens.push(ch.to_string());
        }
        Self { tokens }
    }

    pub fn tokens(&self) -> &[String] {
        &self.tokens
    }

    #[inline]
    pub fn get(&self, idx: usize) -> &str {
        self.tokens.get(idx).map(|s| s.as_str()).unwrap_or("")
    }

    /// Map a CTC class index respecting PaddleOCR's trailing space slot (`num_classes == dict_len + 2`).
    #[inline]
    pub fn token_for_index(&self, idx: usize, num_classes: usize) -> Option<&str> {
        if idx == 0 {
            return None;
        }
        if idx < self.tokens.len() {
            Some(self.tokens[idx].as_str())
        } else if num_classes == self.tokens.len() + 1 && idx == num_classes - 1 {
            Some(" ")
        } else {
            None
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.tokens.len() <= 1
    }
}

/// Numerically stable softmax over logits.
pub fn softmax(logits: &[f32]) -> Vec<f32> {
    if logits.is_empty() {
        return Vec::new();
    }
    let max_v = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let exps: Vec<f32> = logits.iter().map(|&v| (v - max_v).exp()).collect();
    let sum: f32 = exps.iter().sum();
    if sum <= 0.0 {
        vec![0.0; logits.len()]
    } else {
        exps.into_iter().map(|e| e / sum).collect()
    }
}

/// Auto-detect whether a row is already a softmax probability distribution
/// (common in exported PaddleOCR ONNX models) to avoid double-softmaxing.
#[inline]
fn row_probs<'a>(row: &'a [f32]) -> std::borrow::Cow<'a, [f32]> {
    let mut sum = 0.0f32;
    let mut all_unit = true;
    for &v in row {
        if !(-0.01..=1.01).contains(&v) {
            all_unit = false;
            break;
        }
        sum += v;
    }
    if all_unit && (0.95..=1.05).contains(&sum) {
        std::borrow::Cow::Borrowed(row)
    } else {
        std::borrow::Cow::Owned(softmax(row))
    }
}

/// CTC greedy decoder operating on logits or probabilities shaped `[time_steps, num_classes]`.
pub fn ctc_greedy_decode(
    logits: &[f32],
    time_steps: usize,
    num_classes: usize,
    charset: &CtcCharset,
) -> CtcDecoded {
    if time_steps == 0 || num_classes == 0 || logits.len() < time_steps * num_classes {
        return CtcDecoded::empty();
    }

    let mut tokens: Vec<CtcToken> = Vec::new();
    let mut prev_idx = 0usize;
    for (t, row) in logits
        .chunks_exact(num_classes)
        .take(time_steps)
        .enumerate()
    {
        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &v) in row.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best_idx = i;
            }
        }
        if best_idx != 0 {
            let prob = row_probs(row)[best_idx];
            if best_idx != prev_idx {
                if let Some(tok) = charset.token_for_index(best_idx, num_classes) {
                    tokens.push(CtcToken {
                        text: tok.to_string(),
                        confidence: prob,
                        timestep: t,
                    });
                }
            } else if let Some(last) = tokens
                .last_mut()
                .filter(|_| charset.token_for_index(best_idx, num_classes).is_some())
            {
                // Same emission continuing: keep its strongest frame as the position.
                if prob > last.confidence {
                    last.confidence = prob;
                    last.timestep = t;
                }
            }
        }
        prev_idx = best_idx;
    }
    if tokens.is_empty() {
        return CtcDecoded::empty();
    }
    CtcDecoded {
        text: tokens.iter().map(|t| t.text.as_str()).collect(),
        confidence: tokens.iter().map(|t| t.confidence).sum::<f32>() / tokens.len() as f32,
        tokens,
    }
}

/// Lightweight CTC prefix beam decoder for higher accuracy on noisy/ambiguous crops.
pub fn ctc_prefix_beam_decode(
    logits: &[f32],
    time_steps: usize,
    num_classes: usize,
    charset: &CtcCharset,
    beam_width: usize,
) -> CtcDecoded {
    if time_steps == 0 || num_classes == 0 || beam_width == 0 {
        return CtcDecoded::empty();
    }
    let mut beams: HashMap<Vec<usize>, (f32, f32)> = HashMap::new();
    beams.insert(Vec::new(), (1.0, 0.0));

    for t in 0..time_steps {
        let row = &logits[t * num_classes..(t + 1) * num_classes];
        let probs = row_probs(row);
        let mut top: Vec<(usize, f32)> = probs.iter().copied().enumerate().collect();
        top.sort_by(|a, b| b.1.total_cmp(&a.1));
        top.truncate(beam_width.max(4).min(num_classes));

        let mut next: HashMap<Vec<usize>, (f32, f32)> = HashMap::new();
        for (prefix, &(pb, pnb)) in &beams {
            let p_total = pb + pnb;
            for &(cls, p) in &top {
                if p < 1e-4 {
                    continue;
                }
                if cls == 0 {
                    let e = next.entry(prefix.clone()).or_insert((0.0, 0.0));
                    e.0 += p_total * p;
                } else {
                    let last = prefix.last().copied();
                    if last == Some(cls) {
                        let e_same = next.entry(prefix.clone()).or_insert((0.0, 0.0));
                        e_same.1 += pnb * p;
                        let mut ext = prefix.clone();
                        ext.push(cls);
                        let e_ext = next.entry(ext).or_insert((0.0, 0.0));
                        e_ext.1 += pb * p;
                    } else {
                        let mut ext = prefix.clone();
                        ext.push(cls);
                        let e_ext = next.entry(ext).or_insert((0.0, 0.0));
                        e_ext.1 += p_total * p;
                    }
                }
            }
        }

        let mut ranked: Vec<(Vec<usize>, (f32, f32))> = next.into_iter().collect();
        ranked.sort_by(|a, b| (b.1 .0 + b.1 .1).total_cmp(&(a.1 .0 + a.1 .1)));
        ranked.truncate(beam_width);
        beams = ranked.into_iter().collect();
    }

    let Some((best_prefix, (pb, pnb))) = beams
        .into_iter()
        .max_by(|a, b| (a.1 .0 + a.1 .1).total_cmp(&(b.1 .0 + b.1 .1)))
    else {
        return CtcDecoded::empty();
    };

    let text: String = best_prefix
        .iter()
        .filter_map(|&i| charset.token_for_index(i, num_classes))
        .collect();
    let seq_prob = (pb + pnb).clamp(0.0, 1.0);
    let confidence = if best_prefix.is_empty() {
        0.0
    } else {
        seq_prob.powf(1.0 / best_prefix.len() as f32)
    };
    CtcDecoded {
        text,
        confidence,
        tokens: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctc_greedy_and_beam_collapse_repeats() {
        let charset = CtcCharset::from_tokens(vec!["a".into(), "b".into(), "c".into()]);
        let classes = 4; // 0=blank, 1=a, 2=b, 3=c
        let seq = [1, 1, 0, 1, 2, 3];
        let mut logits = vec![-10.0f32; seq.len() * classes];
        for (t, &cls) in seq.iter().enumerate() {
            logits[t * classes + cls] = 10.0;
        }
        let g = ctc_greedy_decode(&logits, seq.len(), classes, &charset);
        assert_eq!(g.text, "aabc");
        assert!(g.confidence > 0.99);

        let b = ctc_prefix_beam_decode(&logits, seq.len(), classes, &charset, 4);
        assert_eq!(b.text, "aabc");
        assert!(b.confidence > 0.95);
    }

    #[test]
    fn ctc_does_not_double_softmax_probabilities() {
        let charset = CtcCharset::from_tokens(vec!["h".into(), "i".into()]);
        // Already softmaxed probabilities with trailing space slot (num_classes = dict + 2 = 4).
        let probs = vec![
            0.01, 0.97, 0.01, 0.01, // h
            0.01, 0.01, 0.01, 0.97, // space
            0.01, 0.01, 0.97, 0.01, // i
        ];
        let g = ctc_greedy_decode(&probs, 3, 4, &charset);
        assert_eq!(g.text, "h i");
        assert!((g.confidence - 0.97).abs() < 1e-3);
        assert_eq!(
            g.tokens.iter().map(|t| t.timestep).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }

    #[test]
    fn unmapped_class_does_not_overwrite_previous_token() {
        let charset = CtcCharset::from_tokens(vec!["a".into()]);
        // Class 3 has no dictionary entry; repeating it must not touch the "a" emitted at t=0.
        let probs = [
            0.1, 0.8, 0.05, 0.05, 0.0, 0.01, 0.0, 0.99, 0.0, 0.01, 0.0, 0.99,
        ];
        let g = ctc_greedy_decode(&probs, 3, 4, &charset);
        assert_eq!((g.text.as_str(), g.tokens[0].timestep), ("a", 0));
        assert!((g.confidence - 0.8).abs() < 1e-3);
    }
}
