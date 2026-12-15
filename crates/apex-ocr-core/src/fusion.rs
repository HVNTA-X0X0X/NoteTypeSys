//! **Apex Fusion OCR** — Unified Multi-Engine OCR Router, Consensus Gate & Ephemeral VLM Sidecar.
//!
//! Combines the highest-impact strengths of the leading 2026 local OCR systems into one
//! memory-lean Rust pipeline with 0 MB idle overhead:
//! - **CE-OCR Consensus-Entropy Gate (`fuse_text_lines`):** Cross-checks fast-pass predictions
//!   (e.g., Windows native OCR + PP-OCRv6/v5 ONNX) using normalized Levenshtein edit agreement
//!   and spatial IoU, boosting confidence when engines agree and routing only the ~5–15% hard
//!   regions to heavy specialists.
//! - **Exact Native Task Prompts (`VlmProfile`):** First-class prompt & sampling profiles for
//!   `PaddleOCR-VL-1.8 / 1.6`, `OvisOCR2`, `LightOnOCR`, and `GLM-OCR` (avoiding chatty prompts
//!   that degrade accuracy on compact <1B document VLMs).
//! - **Runaway Loop Detection + Half-Crop Retry (`detect_repetition_loop`, `crop_token_budget`):**
//!   Protects compact 0.9B VLMs against repeating-character and n-gram loops on dotted lines/grids,
//!   clamps `max_tokens` proportionally to crop area, and retries split sub-crops automatically.
//! - **Constrained Math & Table Post-Validation (`repair_latex_delimiters`, `normalize_markdown_table`):**
//!   Balances unclosed LaTeX braces/delimiters and aligns Markdown pipe tables for clean Knowledge import.
//! - **Notebook Vocabulary Reconciliation (`VocabReconciler`):** Repairs low-confidence OCR words
//!   (`confidence < 0.82`) within edit distance 1–2 against active PDF/notebook domain vocabulary.
//! - **Ephemeral Out-of-Process VLM Sidecar (`VlmSidecarEscalator`) & `CompositeEscalator`:**
//!   Chains `LocalOfflineEscalator` (PP-FormulaNet + Pix2Text + TrOCR) -> `VlmSidecarEscalator`
//!   (local `llama-server` / `notesys-vlm-worker` / `llama-mtmd-cli`) -> canonical LaTeX fallback.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use image::RgbImage;
use serde::{Deserialize, Serialize};

use crate::error::OcrError;
use crate::escalate::{LocalOfflineEscalator, Tier2Escalator};
use crate::types::{BBox, EscalationReason, TextLine};

/// Supported compact (<1B) open-weight document VLM specialist profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum VlmProfile {
    /// PaddleOCR-VL-1.6 / 1.8 (0.9B, Apache 2.0): strongest skewed-photo & 109-language robustness.
    #[default]
    PaddleOcrVl,
    /// OvisOCR2 (853M, Apache 2.0): top accuracy-per-parameter on clean tables & formulas.
    OvisOcr2,
    /// LightOnOCR (1B, Apache 2.0): strong end-to-end Markdown hierarchy & checkboxes.
    LightOnOcr,
    /// GLM-OCR (MIT): strong academic formulas & structured table extraction.
    GlmOcr,
}

impl VlmProfile {
    pub const fn label(self) -> &'static str {
        match self {
            Self::PaddleOcrVl => "PaddleOCR-VL-1.8/1.6 (0.9B)",
            Self::OvisOcr2 => "OvisOCR2 (853M)",
            Self::LightOnOcr => "LightOnOCR (1B)",
            Self::GlmOcr => "GLM-OCR",
        }
    }

    /// Infer the best matching profile from a GGUF/model filename or model ID.
    pub fn detect_from_name(name: &str) -> Self {
        let low = name.to_ascii_lowercase();
        if low.contains("ovis") {
            Self::OvisOcr2
        } else if low.contains("lighton") {
            Self::LightOnOcr
        } else if low.contains("glm") {
            Self::GlmOcr
        } else {
            Self::PaddleOcrVl
        }
    }

    /// Exact concise native task prompt (avoids chatty instructions that hurt <1B document VLMs).
    pub fn task_prompt(self, reason: EscalationReason) -> &'static str {
        match self {
            Self::PaddleOcrVl => match reason {
                EscalationReason::MathFormula => "Formula Recognition:",
                EscalationReason::ComplexTable => "Table Recognition:",
                EscalationReason::HandwritingOrNoise | EscalationReason::LowConfidence => "OCR:",
            },
            Self::OvisOcr2 => match reason {
                EscalationReason::MathFormula => "Convert the formula to LaTeX:",
                EscalationReason::ComplexTable => "Convert the table to Markdown:",
                EscalationReason::HandwritingOrNoise | EscalationReason::LowConfidence => {
                    "Extract all text accurately:"
                }
            },
            Self::LightOnOcr => match reason {
                EscalationReason::MathFormula => "Transcribe this mathematical equation in LaTeX.",
                EscalationReason::ComplexTable => "Transcribe this table in clean Markdown.",
                EscalationReason::HandwritingOrNoise | EscalationReason::LowConfidence => {
                    "Transcribe this document region in clean Markdown."
                }
            },
            Self::GlmOcr => match reason {
                EscalationReason::MathFormula => "Formula Recognition:",
                EscalationReason::ComplexTable => "Table Recognition:",
                EscalationReason::HandwritingOrNoise | EscalationReason::LowConfidence => {
                    "Text Recognition:"
                }
            },
        }
    }

    /// Recommended anti-repetition sampler parameters `(repeat_penalty, dry_multiplier)`.
    pub const fn sampler_guards(self) -> (f32, f32) {
        match self {
            Self::PaddleOcrVl => (1.28, 0.8),
            Self::OvisOcr2 => (1.22, 0.75),
            Self::LightOnOcr => (1.20, 0.75),
            Self::GlmOcr => (1.24, 0.8),
        }
    }
}

/// Discovered local quantized <1B VLM GGUF model + vision projector paths.
#[derive(Debug, Clone)]
pub struct VlmModelPaths {
    pub profile: VlmProfile,
    pub model_gguf: PathBuf,
    pub mmproj_gguf: PathBuf,
}

impl VlmModelPaths {
    pub fn is_present(&self) -> bool {
        self.model_gguf.is_file() && self.mmproj_gguf.is_file()
    }
}

/// Auto-discover an installed quantized <1B VLM pack inside `<model_dir>/vlm/`.
pub fn resolve_vlm_model_paths(model_dir: &Path) -> Option<VlmModelPaths> {
    let dir = model_dir.join("vlm");
    let entries = std::fs::read_dir(&dir).ok()?;
    let mut models: Vec<PathBuf> = Vec::new();
    let mut mmprojs: Vec<PathBuf> = Vec::new();
    for ent in entries.flatten() {
        let p = ent.path();
        if !p.is_file() {
            continue;
        }
        let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let low = fname.to_ascii_lowercase();
        if !low.ends_with(".gguf") {
            continue;
        }
        if low.contains("mmproj") || low.contains("vision") || low.contains("projector") {
            mmprojs.push(p);
        } else {
            models.push(p);
        }
    }
    if models.is_empty() || mmprojs.is_empty() {
        return None;
    }
    // Prefer newest PaddleOCR-VL-1.8 > 1.6 > OvisOCR2 > GLM-OCR > LightOnOCR > first available
    let priority = |p: &Path| -> u8 {
        let s = p
            .file_name()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if s.contains("vl-1.8") || s.contains("vl_1.8") {
            0
        } else if s.contains("vl-1.6") || s.contains("vl_1.6") {
            1
        } else if s.contains("ovis") {
            2
        } else if s.contains("glm") {
            3
        } else if s.contains("lighton") {
            4
        } else {
            5
        }
    };
    models.sort_by_key(|p| priority(p));
    mmprojs.sort_by_key(|p| priority(p));
    let model_gguf = models.remove(0);
    let profile = VlmProfile::detect_from_name(
        model_gguf
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(""),
    );
    let mmproj_gguf = mmprojs
        .iter()
        .find(|m| {
            VlmProfile::detect_from_name(m.file_name().and_then(|s| s.to_str()).unwrap_or(""))
                == profile
        })
        .cloned()
        .unwrap_or_else(|| mmprojs.remove(0));
    Some(VlmModelPaths {
        profile,
        model_gguf,
        mmproj_gguf,
    })
}

/// Compute an area-proportional `max_tokens` cap so small crops can never enter long runaway loops.
pub fn crop_token_budget(width: u32, height: u32, reason: EscalationReason) -> u32 {
    let area = (width as u64).saturating_mul(height as u64);
    let base = match reason {
        EscalationReason::MathFormula => 160,
        EscalationReason::ComplexTable => 640,
        EscalationReason::HandwritingOrNoise | EscalationReason::LowConfidence => 192,
    };
    let scaled = if area < 40_000 {
        base
    } else if area < 180_000 {
        (base * 3) / 2
    } else {
        base * 2
    };
    scaled.clamp(96, 1024)
}

/// Detect runaway repetition loops emitted by compact 0.9B OCR VLMs (e.g. dotted lines or table cells).
pub fn detect_repetition_loop(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.len() < 24 {
        return false;
    }
    // 1. Single-character runaway (12+ identical non-space chars in a row, e.g., `............`)
    let mut prev = '\0';
    let mut run = 0usize;
    for ch in trimmed.chars() {
        if ch == prev && !ch.is_whitespace() {
            run += 1;
            if run >= 12 {
                return true;
            }
        } else {
            prev = ch;
            run = 1;
        }
    }
    // 2. Repeating trailing n-gram cycle (3..=24 chars repeated >= 4 consecutive times)
    let chars: Vec<char> = trimmed.chars().collect();
    let n = chars.len();
    for pat_len in 3..=24.min(n / 4) {
        let pat = &chars[n - pat_len..n];
        if pat.iter().all(|c| c.is_whitespace()) {
            continue;
        }
        let mut reps = 1usize;
        let mut idx = n.saturating_sub(pat_len * 2);
        while idx + pat_len <= n {
            if &chars[idx..idx + pat_len] == pat {
                reps += 1;
                if reps >= 4 {
                    return true;
                }
                if idx < pat_len {
                    break;
                }
                idx -= pat_len;
            } else {
                break;
            }
        }
    }
    false
}

/// Repair unbalanced LaTeX braces/delimiters and canonicalize math output from VLM/FormulaNet.
pub fn repair_latex_delimiters(raw: &str) -> String {
    let mut s = raw
        .trim()
        .trim_start_matches("```latex")
        .trim_start_matches("```tex")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim()
        .to_string();
    if let Some(inner) = s.strip_prefix("$$").and_then(|x| x.strip_suffix("$$")) {
        s = inner.trim().to_string();
    } else if let Some(inner) = s.strip_prefix('$').and_then(|x| x.strip_suffix('$')) {
        s = inner.trim().to_string();
    }
    if s.is_empty() {
        return s;
    }
    // Balance unescaped `{` and `}`
    let mut depth = 0i32;
    let mut out = String::with_capacity(s.len() + 4);
    let mut escaped = false;
    for ch in s.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            out.push(ch);
            escaped = true;
            continue;
        }
        match ch {
            '{' => {
                depth += 1;
                out.push(ch);
            }
            '}' => {
                if depth > 0 {
                    depth -= 1;
                    out.push(ch);
                }
            }
            _ => out.push(ch),
        }
    }
    while depth > 0 {
        out.push('}');
        depth -= 1;
    }
    // Balance `\left` without matching `\right` (avoid matching `\leftarrow` / `\rightarrow`).
    let count_delim_cmd = |haystack: &str, cmd: &str| -> usize {
        let mut count = 0usize;
        let mut pos = 0usize;
        while let Some(rel) = haystack[pos..].find(cmd) {
            let end = pos + rel + cmd.len();
            let next_is_alpha = haystack[end..]
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic());
            if !next_is_alpha {
                count += 1;
            }
            pos = end;
        }
        count
    };
    let lefts = count_delim_cmd(&out, "\\left");
    let rights = count_delim_cmd(&out, "\\right");
    if lefts > rights {
        for _ in 0..(lefts - rights) {
            out.push_str("\\right.");
        }
    }
    crate::seq2seq::normalize_math_latex(&out)
}

/// Normalize Markdown pipe tables so every row has identical column counts and a valid separator row.
pub fn normalize_markdown_table(raw: &str) -> String {
    let cleaned = raw
        .trim()
        .trim_start_matches("```markdown")
        .trim_start_matches("```md")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let mut parsed_rows: Vec<Vec<String>> = Vec::new();
    let mut max_cols = 0usize;
    for line in cleaned.lines() {
        let t = line.trim();
        if !t.contains('|') {
            continue;
        }
        let inner = t.trim_start_matches('|').trim_end_matches('|');
        let cells: Vec<String> = inner.split('|').map(|c| c.trim().to_string()).collect();
        if cells.is_empty() {
            continue;
        }
        // Skip duplicate separator lines
        let is_sep = cells
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')));
        if is_sep {
            continue;
        }
        max_cols = max_cols.max(cells.len());
        parsed_rows.push(cells);
    }
    if parsed_rows.is_empty() || max_cols == 0 {
        return cleaned.to_string();
    }
    let mut out = String::new();
    for (ri, mut row) in parsed_rows.into_iter().enumerate() {
        row.resize(max_cols, String::new());
        out.push_str("| ");
        out.push_str(&row.join(" | "));
        out.push_str(" |\n");
        if ri == 0 {
            let sep: Vec<&str> = (0..max_cols).map(|_| "---").collect();
            out.push_str("| ");
            out.push_str(&sep.join(" | "));
            out.push_str(" |\n");
        }
    }
    out.trim_end().to_string()
}

/// Sanitize and validate VLM output according to its escalation task; returns `None` on empty or loop.
pub fn sanitize_vlm_output(raw: &str, reason: EscalationReason) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || detect_repetition_loop(trimmed) {
        return None;
    }
    let cleaned = match reason {
        EscalationReason::MathFormula => repair_latex_delimiters(trimmed),
        EscalationReason::ComplexTable => normalize_markdown_table(trimmed),
        EscalationReason::HandwritingOrNoise | EscalationReason::LowConfidence => trimmed
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim()
            .to_string(),
    };
    if cleaned.is_empty() || detect_repetition_loop(&cleaned) {
        None
    } else {
        Some(cleaned)
    }
}

/// Fast bounded Levenshtein distance between two slices of `char`.
pub fn char_edit_distance(a: &str, b: &str) -> usize {
    let va: Vec<char> = a.chars().collect();
    let vb: Vec<char> = b.chars().collect();
    let (m, n) = (va.len(), vb.len());
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(va[i - 1] != vb[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Normalized case-insensitive edit similarity in `[0.0, 1.0]` for CE-OCR consensus routing.
pub fn consensus_similarity(a: &str, b: &str) -> f32 {
    let na: String = a
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let nb: String = b
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if na.is_empty() && nb.is_empty() {
        return 1.0;
    }
    let max_len = na.chars().count().max(nb.chars().count()).max(1);
    let dist = char_edit_distance(&na, &nb);
    (1.0 - (dist as f32 / max_len as f32)).clamp(0.0, 1.0)
}

fn vertical_overlap_ratio(a: BBox, b: BBox) -> f32 {
    let inter_y = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
    let min_h = a.height.min(b.height).max(1.0);
    let inter_x = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
    let min_w = a.width.min(b.width).max(1.0);
    if inter_x / min_w < 0.25 {
        return 0.0;
    }
    inter_y / min_h
}

/// CE-OCR Consensus-Entropy Fusion across two fast OCR passes (e.g., PP-OCRv6/v5 + Windows OCR).
///
/// - When both engines detect the same line and agree (`similarity >= 0.86`), locks in the text
///   and boosts confidence to `>= 0.96` so expensive VLM escalation skips it completely.
/// - When they disagree on a low-confidence line, picks the cleaner text and lowers confidence
///   so the escalation router targets that exact crop.
/// - Appends any genuine lines missed by `primary` but cleanly detected by `secondary`.
pub fn fuse_text_lines(mut primary: Vec<TextLine>, secondary: &[TextLine]) -> Vec<TextLine> {
    if secondary.is_empty() {
        return primary;
    }
    let mut matched_sec = vec![false; secondary.len()];

    for p in &mut primary {
        let mut best: Option<(usize, f32)> = None;
        for (si, s) in secondary.iter().enumerate() {
            let ov = vertical_overlap_ratio(p.bbox, s.bbox);
            if ov >= 0.45 && best.is_none_or(|(_, bo)| ov > bo) {
                best = Some((si, ov));
            }
        }
        if let Some((si, _)) = best {
            matched_sec[si] = true;
            let s = &secondary[si];
            let sim = consensus_similarity(&p.text, &s.text);
            if sim >= 0.86 {
                // Strong multi-engine consensus -> boost confidence above escalation threshold.
                if s.text.chars().count() > p.text.chars().count() && p.confidence < 0.90 {
                    p.text = s.text.clone();
                }
                p.confidence = p.confidence.max(s.confidence).max(0.96);
            } else if p.confidence < 0.78 && s.confidence > p.confidence + 0.06 {
                p.text = s.text.clone();
                p.confidence = (s.confidence * 0.85).min(0.84);
            } else if sim < 0.55 {
                // Real disagreement -> lower confidence to trigger selective Tier-2 escalation.
                p.confidence = p.confidence.min(0.74);
            }
        }
    }

    for (si, s) in secondary.iter().enumerate() {
        if !matched_sec[si] && !s.text.trim().is_empty() && s.confidence >= 0.72 {
            primary.push(s.clone());
        }
    }
    primary
}

/// Fast length-bucketed domain vocabulary reconciler built from active PDF / notebook context.
/// Repairs low-confidence OCR words (`conf < 0.82`) within edit distance 1–2 without altering
/// numbers, math expressions, or already high-confidence text.
#[derive(Debug, Default, Clone)]
pub struct VocabReconciler {
    /// `word_char_len -> Vec<(lowercase, canonical_casing)>`
    buckets: HashMap<usize, Vec<(String, String)>>,
}

impl VocabReconciler {
    pub fn from_context_texts<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let mut seen: HashMap<String, String> = HashMap::new();
        'outer: for txt in texts {
            for raw_tok in txt.split(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'') {
                let tok = raw_tok.trim_matches(|c: char| c == '-' || c == '\'');
                let len = tok.chars().count();
                if !(4..=32).contains(&len) || tok.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                let low = tok.to_lowercase();
                seen.entry(low).or_insert_with(|| tok.to_string());
                if seen.len() >= 4096 {
                    break 'outer;
                }
            }
        }
        let mut buckets: HashMap<usize, Vec<(String, String)>> = HashMap::new();
        for (low, orig) in seen {
            let len = low.chars().count();
            buckets.entry(len).or_default().push((low, orig));
        }
        Self { buckets }
    }

    pub fn is_empty(&self) -> bool {
        self.buckets.is_empty()
    }

    /// Reconcile a single OCR line when its confidence is below `0.82`.
    pub fn reconcile_line(&self, line: &str, confidence: f32) -> String {
        if self.buckets.is_empty()
            || confidence >= 0.82
            || line.contains('\\')
            || line.contains('$')
        {
            return line.to_string();
        }
        let mut out = String::with_capacity(line.len());
        let mut tok = String::new();
        let flush = |tok: &mut String, out: &mut String| {
            if tok.is_empty() {
                return;
            }
            if let Some(fixed) = self.best_match(tok) {
                out.push_str(&fixed);
            } else {
                out.push_str(tok);
            }
            tok.clear();
        };
        for ch in line.chars() {
            if ch.is_alphanumeric() || ch == '-' || ch == '\'' {
                tok.push(ch);
            } else {
                flush(&mut tok, &mut out);
                out.push(ch);
            }
        }
        flush(&mut tok, &mut out);
        out
    }

    fn best_match(&self, raw: &str) -> Option<String> {
        let len = raw.chars().count();
        if !(4..=32).contains(&len) || raw.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let low = raw.to_lowercase();
        let max_dist = if len >= 7 { 2 } else { 1 };
        // Exact match -> already valid
        if let Some(b) = self.buckets.get(&len)
            && b.iter().any(|(l, _)| l == &low)
        {
            return None;
        }
        let mut best: Option<(usize, &str)> = None;
        let mut ties = 0usize;
        for cand_len in len.saturating_sub(max_dist)..=(len + max_dist) {
            let Some(bucket) = self.buckets.get(&cand_len) else {
                continue;
            };
            for (cand_low, cand_orig) in bucket {
                let d = char_edit_distance(&low, cand_low);
                if d == 0 || d > max_dist {
                    continue;
                }
                match best {
                    None => {
                        best = Some((d, cand_orig.as_str()));
                        ties = 1;
                    }
                    Some((bd, _)) if d < bd => {
                        best = Some((d, cand_orig.as_str()));
                        ties = 1;
                    }
                    Some((bd, _)) if d == bd => {
                        ties += 1;
                    }
                    _ => {}
                }
            }
        }
        // Only apply unambiguous repairs (ties == 1) to avoid corrupting genuine words.
        if ties == 1 {
            best.map(|(_, s)| s.to_string())
        } else {
            None
        }
    }
}

/// Ephemeral out-of-process <1B VLM sidecar escalator (`PaddleOCR-VL-1.8/1.6`, `OvisOCR2`,
/// `LightOnOCR`, or `GLM-OCR`) with DRY repetition guards, area-capped `max_tokens`,
/// automatic half-crop retry on runaway loops, and 0 MB idle memory in the host process.
pub struct VlmSidecarEscalator {
    model_dir: PathBuf,
    endpoint_url: Option<String>,
    profile: VlmProfile,
    last_used: Mutex<Option<Instant>>,
    #[cfg(feature = "http")]
    agent: ureq::Agent,
}

impl VlmSidecarEscalator {
    pub fn discover(model_dir: PathBuf) -> Self {
        let env_url = std::env::var("NOTESYS_VLM_ENDPOINT")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let gguf = resolve_vlm_model_paths(&model_dir);
        let profile = std::env::var("NOTESYS_VLM_PROFILE")
            .ok()
            .map(|s| VlmProfile::detect_from_name(&s))
            .or_else(|| gguf.as_ref().map(|p| p.profile))
            .unwrap_or(VlmProfile::PaddleOcrVl);
        #[cfg(feature = "http")]
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(45)))
            .build()
            .into();
        Self {
            model_dir,
            endpoint_url: env_url,
            profile,
            last_used: Mutex::new(None),
            #[cfg(feature = "http")]
            agent,
        }
    }

    pub fn is_available(&self) -> bool {
        self.endpoint_url.is_some()
            || (resolve_vlm_model_paths(&self.model_dir).is_some()
                && self.find_cli_binary().is_some())
    }

    fn find_cli_binary(&self) -> Option<PathBuf> {
        if let Ok(p) = std::env::var("NOTESYS_VLM_WORKER_BIN") {
            let pb = PathBuf::from(p);
            if pb.is_file() {
                return Some(pb);
            }
        }
        let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
        for name in [
            "notesys-vlm-worker.exe",
            "notesys-vlm-worker",
            "llama-mtmd-cli.exe",
            "llama-mtmd-cli",
        ] {
            let cand = exe_dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
            let cand2 = self.model_dir.join("vlm").join(name);
            if cand2.is_file() {
                return Some(cand2);
            }
        }
        None
    }

    fn invoke_single(
        &self,
        rgb: &RgbImage,
        reason: EscalationReason,
        max_tokens: u32,
    ) -> Result<String, OcrError> {
        if let Ok(mut g) = self.last_used.lock() {
            *g = Some(Instant::now());
        }
        #[cfg(feature = "http")]
        if let Some(ref base) = self.endpoint_url {
            return self.invoke_http(base, rgb, reason, max_tokens);
        }
        if let (Some(paths), Some(cli)) = (
            resolve_vlm_model_paths(&self.model_dir),
            self.find_cli_binary(),
        ) {
            return self.invoke_cli(&cli, &paths, rgb, reason, max_tokens);
        }
        Err(OcrError::Http(
            "No VLM sidecar endpoint or local GGUF worker configured".into(),
        ))
    }

    #[cfg(feature = "http")]
    fn invoke_http(
        &self,
        base: &str,
        rgb: &RgbImage,
        reason: EscalationReason,
        max_tokens: u32,
    ) -> Result<String, OcrError> {
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(rgb.clone())
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
        let b64 = encode_b64(&png);
        let data_uri = format!("data:image/png;base64,{b64}");
        let base_trim = base.trim_end_matches('/');
        let url = if base_trim.ends_with("/chat/completions") {
            base_trim.to_string()
        } else if base_trim.ends_with("/v1") {
            format!("{base_trim}/chat/completions")
        } else {
            format!("{base_trim}/v1/chat/completions")
        };
        let (repeat_penalty, dry_multiplier) = self.profile.sampler_guards();
        let prompt = self.profile.task_prompt(reason);
        let body = serde_json::json!({
            "model": self.profile.label(),
            "temperature": 0.0,
            "max_tokens": max_tokens,
            "repeat_penalty": repeat_penalty,
            "dry_multiplier": dry_multiplier,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "image_url", "image_url": { "url": data_uri } },
                    { "type": "text", "text": prompt }
                ]
            }]
        });
        let mut resp = self
            .agent
            .post(&url)
            .send_json(&body)
            .map_err(|e| OcrError::Http(format!("VLM sidecar HTTP error: {e}")))?;
        let parsed: serde_json::Value = resp
            .body_mut()
            .read_json()
            .map_err(|e| OcrError::Http(format!("VLM sidecar JSON error: {e}")))?;
        parsed["choices"][0]["message"]["content"]
            .as_str()
            .map(|s| s.to_string())
            .ok_or_else(|| OcrError::Http("VLM sidecar returned empty content".into()))
    }

    fn invoke_cli(
        &self,
        cli: &Path,
        paths: &VlmModelPaths,
        rgb: &RgbImage,
        reason: EscalationReason,
        max_tokens: u32,
    ) -> Result<String, OcrError> {
        static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = std::env::temp_dir().join(format!(
            "notesys_vlm_crop_{}_{}.png",
            std::process::id(),
            seq
        ));
        rgb.save(&tmp)?;
        let (repeat_penalty, _) = paths.profile.sampler_guards();
        let prompt = paths.profile.task_prompt(reason);
        let mut cmd = Command::new(cli);
        cmd.arg("-m")
            .arg(&paths.model_gguf)
            .arg("--mmproj")
            .arg(&paths.mmproj_gguf)
            .arg("--image")
            .arg(&tmp)
            .arg("-p")
            .arg(prompt)
            .arg("-n")
            .arg(max_tokens.to_string())
            .arg("-c")
            .arg("2048")
            .arg("--temp")
            .arg("0.0")
            .arg("--repeat-penalty")
            .arg(format!("{repeat_penalty:.2}"))
            .arg("--no-display-prompt");
        let output = cmd
            .output()
            .map_err(|e| OcrError::Http(format!("failed to spawn VLM sidecar: {e}")));
        let _ = std::fs::remove_file(&tmp);
        let output = output?;
        if !output.status.success() {
            return Err(OcrError::Http(format!(
                "VLM sidecar exited with status {}",
                output.status
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

impl Tier2Escalator for VlmSidecarEscalator {
    fn name(&self) -> &str {
        "vlm-sidecar"
    }

    fn escalate_region(
        &self,
        crop_png: &[u8],
        reason: EscalationReason,
        hint_text: &str,
    ) -> Result<String, OcrError> {
        let rgb = image::load_from_memory(crop_png)?.to_rgb8();
        self.escalate_rgb(&rgb, reason, hint_text)
    }

    fn escalate_rgb(
        &self,
        rgb: &RgbImage,
        reason: EscalationReason,
        hint_text: &str,
    ) -> Result<String, OcrError> {
        if !self.is_available() {
            return Ok(hint_text.to_string());
        }
        let budget = crop_token_budget(rgb.width(), rgb.height(), reason);
        let raw = self.invoke_single(rgb, reason, budget)?;
        if let Some(clean) = sanitize_vlm_output(&raw, reason) {
            return Ok(clean);
        }
        // Automatic half-crop retry when a compact 0.9B VLM hits a repetition loop on dense grids
        if rgb.height() >= 80 {
            let mid = rgb.height() / 2;
            let top = image::imageops::crop_imm(rgb, 0, 0, rgb.width(), mid).to_image();
            let bot =
                image::imageops::crop_imm(rgb, 0, mid, rgb.width(), rgb.height() - mid).to_image();
            let half_budget = (budget / 2).max(96);
            let t_res = self
                .invoke_single(&top, reason, half_budget)
                .ok()
                .and_then(|s| sanitize_vlm_output(&s, reason));
            let b_res = self
                .invoke_single(&bot, reason, half_budget)
                .ok()
                .and_then(|s| sanitize_vlm_output(&s, reason));
            match (t_res, b_res) {
                (Some(a), Some(b)) => return Ok(format!("{a}\n{b}")),
                (Some(a), None) => return Ok(a),
                (None, Some(b)) => return Ok(b),
                (None, None) => {}
            }
        }
        Ok(hint_text.to_string())
    }
}

/// Unified multi-tier specialist escalator combining:
/// 1. `LocalOfflineEscalator` (PP-FormulaNet_plus-M / Pix2Text MFR for Math, TrOCR for Handwriting)
/// 2. `VlmSidecarEscalator` (ephemeral <1B PaddleOCR-VL / OvisOCR2 / LightOnOCR / GLM-OCR for Tables, Math fallback & Hard Regions)
/// 3. Deterministic canonical STEM LaTeX normalization fallback
pub struct CompositeEscalator {
    local: Arc<LocalOfflineEscalator>,
    vlm: Arc<VlmSidecarEscalator>,
}

impl CompositeEscalator {
    pub fn new(
        model_dir: PathBuf,
        intra_threads: usize,
        enable_math: bool,
        enable_handwriting: bool,
    ) -> Self {
        let local = Arc::new(LocalOfflineEscalator::new(
            model_dir.clone(),
            intra_threads,
            enable_math,
            enable_handwriting,
        ));
        let vlm = Arc::new(VlmSidecarEscalator::discover(model_dir));
        Self { local, vlm }
    }

    pub fn has_any_specialist(&self) -> bool {
        self.local.has_math_models()
            || self.local.has_handwriting_models()
            || self.vlm.is_available()
    }
}

impl Tier2Escalator for CompositeEscalator {
    fn name(&self) -> &str {
        "apex-fusion-composite"
    }

    fn escalate_region(
        &self,
        crop_png: &[u8],
        reason: EscalationReason,
        hint_text: &str,
    ) -> Result<String, OcrError> {
        let rgb = image::load_from_memory(crop_png)?.to_rgb8();
        self.escalate_rgb(&rgb, reason, hint_text)
    }

    fn escalate_rgb(
        &self,
        rgb: &RgbImage,
        reason: EscalationReason,
        hint_text: &str,
    ) -> Result<String, OcrError> {
        match reason {
            EscalationReason::MathFormula => {
                if self.local.has_math_models()
                    && let Ok(res) = self.local.escalate_rgb(rgb, reason, hint_text)
                    && !res.trim().is_empty()
                {
                    return Ok(repair_latex_delimiters(&res));
                }
                if self.vlm.is_available()
                    && let Ok(res) = self.vlm.escalate_rgb(rgb, reason, hint_text)
                    && !res.trim().is_empty()
                {
                    return Ok(res);
                }
                let canonical = crate::math::text_to_canonical_latex(hint_text);
                Ok(if canonical.trim().is_empty() {
                    hint_text.to_string()
                } else {
                    repair_latex_delimiters(&canonical)
                })
            }
            EscalationReason::ComplexTable => {
                if self.vlm.is_available()
                    && let Ok(res) = self.vlm.escalate_rgb(rgb, reason, hint_text)
                    && !res.trim().is_empty()
                {
                    return Ok(res);
                }
                Ok(normalize_markdown_table(hint_text))
            }
            EscalationReason::HandwritingOrNoise | EscalationReason::LowConfidence => {
                if self.local.has_handwriting_models()
                    && let Ok(res) = self.local.escalate_rgb(rgb, reason, hint_text)
                    && !res.trim().is_empty()
                    && res.trim() != hint_text.trim()
                {
                    return Ok(res);
                }
                if self.vlm.is_available()
                    && let Ok(res) = self.vlm.escalate_rgb(rgb, reason, hint_text)
                    && !res.trim().is_empty()
                {
                    return Ok(res);
                }
                Ok(hint_text.to_string())
            }
        }
    }

    fn unload(&self) {
        self.local.unload();
        self.vlm.unload();
    }
}

#[cfg(feature = "http")]
fn encode_b64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(n >> 18) & 0x3F] as char);
        out.push(TABLE[(n >> 12) & 0x3F] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) & 0x3F] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Quad;

    fn mk_line(text: &str, y: f32, conf: f32) -> TextLine {
        let b = BBox::new(10.0, y, 240.0, 24.0);
        TextLine {
            text: text.to_string(),
            confidence: conf,
            bbox: b,
            quad: Quad([[10.0, y], [250.0, y], [250.0, y + 24.0], [10.0, y + 24.0]]),
            angle_deg: 0.0,
            escalated: false,
            is_formula_candidate: false,
        }
    }

    #[test]
    fn consensus_fusion_boosts_agreement_and_flags_disagreement() {
        let primary = vec![
            mk_line("Thermodynamics Lecture 4", 20.0, 0.84),
            mk_line("x8k!9q?", 60.0, 0.80),
        ];
        let secondary = vec![
            mk_line("Thermodynamics Lecture 4", 21.0, 0.90),
            mk_line("Enthalpy Balance", 60.0, 0.91),
            mk_line("Missed Footer Note", 140.0, 0.88),
        ];
        let fused = fuse_text_lines(primary, &secondary);
        assert_eq!(fused.len(), 3);
        assert!(
            fused[0].confidence >= 0.96,
            "agreed lines must boost confidence"
        );
        assert!(
            fused[1].confidence <= 0.74,
            "disagreement must lower confidence for escalation"
        );
        assert_eq!(fused[2].text, "Missed Footer Note");
    }

    #[test]
    fn repetition_loop_detector_and_validators_work() {
        assert!(detect_repetition_loop(
            "Table cell | cell | cell | cell | cell | cell "
        ));
        assert!(detect_repetition_loop("Header ......................"));
        assert!(!detect_repetition_loop(
            "E = mc^2 is Einstein's mass-energy equivalence."
        ));

        let repaired = repair_latex_delimiters("$$\\frac{a+b}{c+d$$");
        assert!(repaired.contains("\\frac{a+b}{c+d}"));
        let unclosed = repair_latex_delimiters("\\left( \\frac{x}{2");
        assert!(unclosed.ends_with("\\right.") && unclosed.contains("}"));

        let tbl = normalize_markdown_table("| A | B |\n|---|---|\n| 1 | 2 | 3 |");
        assert!(tbl.contains("| A | B |  |"));
        assert!(tbl.contains("| --- | --- | --- |"));
    }

    #[test]
    fn vocab_reconciler_fixes_low_confidence_domain_terms_safely() {
        let vocab =
            VocabReconciler::from_context_texts(["Thermodynamics Stoichiometry Bortirki Kaliayev"]);
        let fixed = vocab.reconcile_line("The Therrnodynamics of Bortirkl", 0.72);
        assert!(fixed.contains("Thermodynamics"), "got: {fixed}");
        assert!(fixed.contains("Bortirki"), "got: {fixed}");
        // High-confidence text must remain untouched
        let untouched = vocab.reconcile_line("Bortirkl", 0.95);
        assert_eq!(untouched, "Bortirkl");
    }
}
