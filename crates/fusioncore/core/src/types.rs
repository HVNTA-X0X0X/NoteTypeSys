use crate::geometry::{Quad, Rect};
use serde::{Deserialize, Serialize};

/// Line style classification extending `Microsoft.Windows.AI.Imaging.RecognizedLineStyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineStyle {
    Printed,
    Handwritten,
    MathInline,
    MathDisplay,
    Code,
    Table,
    Unknown,
}

/// Identifies which FusionCore engine produced a recognized line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceEngine {
    PpOcrV6Small,
    TrOcr,
    TexTeller,
    PpFormulaNetPlusM,
    PaddleOcrVlSidecar,
    /// A PP-OCR recognizer for one script, such as Korean or Cyrillic.
    PpOcrLanguagePack,
    Tesseract,
    WindowsMediaOcr,
    WindowsAiTextRecognizer,
    /// Words voted from two or more engines.
    Fusion,
}

/// Word-level recognition output unifying `OcrWord` and `RecognizedWord`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecognizedWord {
    pub text: String,
    pub quad: Quad,
    pub rect: Rect,
    /// Confidence score in `[0.0, 1.0]` (`RecognizedWord.MatchConfidence`).
    pub match_confidence: f32,
    /// `true` when this word is likely misread (low confidence or reader disagreement).
    #[serde(default)]
    pub doubtful: bool,
}

impl RecognizedWord {
    pub fn new(text: impl Into<String>, quad: Quad, match_confidence: f32) -> Self {
        let rect = quad.bounding_rect();
        Self {
            text: text.into(),
            quad,
            rect,
            match_confidence: match_confidence.clamp(0.0, 1.0),
            doubtful: false,
        }
    }
}

/// Line-level recognition output unifying `OcrLine` and `RecognizedLine`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecognizedLine {
    pub text: String,
    pub quad: Quad,
    pub rect: Rect,
    pub words: Vec<RecognizedWord>,
    pub style: LineStyle,
    /// Confidence of `style` classification in `[0.0, 1.0]`.
    pub line_style_confidence: f32,
    /// Normalized LaTeX representation when `style` is `MathInline` or `MathDisplay`.
    pub latex: Option<String>,
    pub source_engine: SourceEngine,
    /// `true` when this line is likely misread (low confidence, too sparse for ink, or reader disagreement).
    #[serde(default)]
    pub doubtful: bool,
}

impl RecognizedLine {
    pub fn new(
        text: impl Into<String>,
        quad: Quad,
        words: Vec<RecognizedWord>,
        style: LineStyle,
        line_style_confidence: f32,
        source_engine: SourceEngine,
    ) -> Self {
        let rect = quad.bounding_rect();
        Self {
            text: text.into(),
            quad,
            rect,
            words,
            style,
            line_style_confidence: line_style_confidence.clamp(0.0, 1.0),
            latex: None,
            source_engine,
            doubtful: false,
        }
    }

    /// Boxes covering every occurrence of `query`, ignoring case and whitespace. A match inside a
    /// word is narrowed proportionally, so hits in connected or space-free text stay tight.
    pub fn find(&self, query: &str) -> Vec<Quad> {
        let fold = |s: &str| -> Vec<char> {
            s.chars()
                .filter(|c| !c.is_whitespace())
                .flat_map(char::to_lowercase)
                .collect()
        };
        let needle = fold(query);
        if needle.is_empty() {
            return Vec::new();
        }
        // Each entry: (character, word index, position in word, word length).
        let mut hay: Vec<(char, usize, usize, usize)> = Vec::new();
        for (w, word) in self.words.iter().enumerate() {
            let cs = fold(&word.text);
            let n = cs.len();
            hay.extend(cs.into_iter().enumerate().map(|(i, c)| (c, w, i, n)));
        }
        let mut out = Vec::new();
        let mut i = 0;
        while i + needle.len() <= hay.len() {
            let hit = &hay[i..i + needle.len()];
            if !hit.iter().zip(&needle).all(|(h, n)| h.0 == *n) {
                i += 1;
                continue;
            }
            // Letters run right to left in Arabic and Hebrew, so mirror the position in the box.
            let rtl = hit
                .iter()
                .any(|h| matches!(h.0 as u32, 0x590..=0x8FF | 0xFB1D..=0xFEFF));
            let mut k = 0;
            while k < hit.len() {
                let (_, w, start, n) = hit[k];
                let mut end = start;
                while k < hit.len() && hit[k].1 == w {
                    end = hit[k].2 + 1;
                    k += 1;
                }
                let (a, b) = (start as f32 / n as f32, end as f32 / n as f32);
                let (a, b) = if rtl { (1.0 - b, 1.0 - a) } else { (a, b) };
                out.push(self.words[w].quad.sub_span(a, b));
            }
            i += needle.len();
        }
        out
    }

    pub fn avg_confidence(&self) -> f32 {
        if self.words.is_empty() {
            return self.line_style_confidence;
        }
        let sum: f32 = self.words.iter().map(|w| w.match_confidence).sum();
        sum / self.words.len() as f32
    }
}

/// Latency and routing telemetry for profiling notetaking responsiveness.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Telemetry {
    pub preprocess_ms: f32,
    pub detect_ms: f32,
    pub classify_ms: f32,
    pub recognize_ms: f32,
    pub fusion_ms: f32,
    pub total_ms: f32,
    pub lines_ppocr: usize,
    pub lines_trocr: usize,
    pub lines_texteller: usize,
    pub lines_formulanet: usize,
    pub cache_hits: usize,
    pub vlm_invoked: bool,
    /// Tier 0 `session.run` calls (lines are mini-batched, so usually far below `lines_ppocr`).
    #[serde(default)]
    pub rec_batches: usize,
    /// Lines re-read by a script fallback engine (Tesseract / Windows OCR).
    #[serde(default)]
    pub lines_script_fallback: usize,
    /// Lines whose text changed through cross-engine voting.
    #[serde(default)]
    pub lines_voted: usize,
    /// The page was found in a photo and flattened.
    #[serde(default)]
    pub page_flattened: bool,
}

/// Top-level recognition result unifying `OcrResult` and `RecognizedText`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecognizedText {
    pub lines: Vec<RecognizedLine>,
    /// Detected page skew angle in degrees (matches `TextAngle`).
    pub text_angle: Option<f32>,
    pub telemetry: Telemetry,
}

impl RecognizedText {
    pub fn new(lines: Vec<RecognizedLine>, text_angle: Option<f32>) -> Self {
        Self {
            lines,
            text_angle,
            telemetry: Telemetry::default(),
        }
    }

    /// Plain text join mirroring `OcrResult.Text`.
    pub fn full_text(&self) -> String {
        self.lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Notetaking-friendly Markdown output with `$...$` and `$$...$$` LaTeX formatting.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        for (idx, line) in self.lines.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            match (line.style, &line.latex) {
                (LineStyle::MathDisplay, Some(tex)) => {
                    out.push_str("$$\n");
                    out.push_str(tex.trim());
                    out.push_str("\n$$");
                }
                (LineStyle::MathInline, Some(tex)) => {
                    out.push('$');
                    out.push_str(tex.trim());
                    out.push('$');
                }
                (LineStyle::Code, _) => {
                    out.push('`');
                    out.push_str(&line.text);
                    out.push('`');
                }
                _ => out.push_str(&line.text),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_returns_tight_boxes_across_and_inside_words() {
        let at = |x: f32, w: f32| Quad::from_rect(Rect::new(x, 0.0, w, 10.0));
        let line = RecognizedLine::new(
            "deep learning",
            at(0.0, 130.0),
            vec![
                RecognizedWord::new("deep", at(0.0, 40.0), 0.9),
                RecognizedWord::new("learning", at(50.0, 80.0), 0.9),
            ],
            LineStyle::Printed,
            0.9,
            SourceEngine::PpOcrV6Small,
        );
        let inside: Vec<Rect> = line
            .find("Learn")
            .iter()
            .map(|q| q.bounding_rect())
            .collect();
        assert_eq!(inside, [Rect::new(50.0, 0.0, 50.0, 10.0)]);
        assert_eq!(line.find("deep learning").len(), 2);
        assert!(line.find("shallow").is_empty());
    }

    #[test]
    fn markdown_formats_math_and_text() {
        let q = Quad::from_rect(Rect::new(0.0, 0.0, 100.0, 20.0));
        let l1 = RecognizedLine::new(
            "Theorem 1",
            q,
            vec![RecognizedWord::new("Theorem", q, 0.99)],
            LineStyle::Printed,
            0.98,
            SourceEngine::PpOcrV6Small,
        );
        let mut l2 = RecognizedLine::new(
            "E = mc^2",
            q,
            vec![],
            LineStyle::MathDisplay,
            0.95,
            SourceEngine::PpFormulaNetPlusM,
        );
        l2.latex = Some("E = mc^2".into());
        let doc = RecognizedText::new(vec![l1, l2], Some(0.5));
        assert_eq!(doc.to_markdown(), "Theorem 1\n$$\nE = mc^2\n$$");
    }
}
