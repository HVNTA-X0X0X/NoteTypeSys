use fusion_ocr_core::{ImageBuffer, LineStyle};

/// Output of the fast pixel-level line style classifier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StylePrediction {
    pub style: LineStyle,
    pub confidence: f32,
    pub stroke_variance: f32,
    pub baseline_jitter: f32,
    pub aspect_ratio: f32,
}

/// Fast heuristic classifier analyzing binarized line crops to route each line
/// to the cheapest accurate engine before running heavier models (TrOCR / MFR / FormulaNet).
#[derive(Debug, Default)]
pub struct LineStyleClassifier;

impl LineStyleClassifier {
    pub fn new() -> Self {
        Self
    }

    /// Classify a binarized `Gray8` line crop (`0` = ink, `255` = paper).
    pub fn classify(&self, line_bin: &ImageBuffer) -> StylePrediction {
        let w = line_bin.width as usize;
        let h = line_bin.height as usize;
        if w < 4 || h < 4 {
            return StylePrediction {
                style: LineStyle::Unknown,
                confidence: 0.5,
                stroke_variance: 0.0,
                baseline_jitter: 0.0,
                aspect_ratio: 1.0,
            };
        }

        // Measure per-column vertical ink run count, bottom baseline positions, and total ink.
        let mut run_lengths: Vec<f32> = Vec::new();
        let mut bottoms: Vec<f32> = Vec::new();
        let mut ink_cols = 0usize;
        let mut total_ink = 0usize;
        let mut top_half_ink = 0usize;
        let mut bot_half_ink = 0usize;
        let mut transitions = 0usize;

        for x in 0..w {
            let mut in_run = false;
            let mut run_len = 0usize;
            let mut last_y = None;
            let mut col_has_ink = false;

            for y in 0..h {
                let is_ink = line_bin.row(y as u32)[x] < 128;
                if is_ink {
                    col_has_ink = true;
                    total_ink += 1;
                    last_y = Some(y);
                    if y < h / 2 {
                        top_half_ink += 1;
                    } else {
                        bot_half_ink += 1;
                    }
                    if !in_run {
                        in_run = true;
                        run_len = 1;
                        transitions += 1;
                    } else {
                        run_len += 1;
                    }
                } else if in_run {
                    in_run = false;
                    run_lengths.push(run_len as f32);
                }
            }
            if in_run {
                run_lengths.push(run_len as f32);
            }
            if col_has_ink {
                ink_cols += 1;
            }
            if let Some(ly) = last_y {
                bottoms.push(ly as f32 / h as f32);
            }
        }

        let stroke_variance = normalized_stddev(&run_lengths);
        let baseline_jitter = normalized_stddev(&bottoms);
        let aspect_ratio = w as f32 / h as f32;
        let vertical_balance = if total_ink > 0 {
            (top_half_ink as f32 - bot_half_ink as f32).abs() / total_ink as f32
        } else {
            0.0
        };
        let avg_transitions = transitions as f32 / ink_cols.max(1) as f32;
        let ink_density = total_ink as f32 / (w * h).max(1) as f32;

        // Heuristic routing thresholds:
        // 1. Display math: tall crop (small aspect ratio or tall height) with multi-level vertical structure.
        if h >= 44 && avg_transitions >= 1.8 && ink_density < 0.35 {
            return StylePrediction {
                style: LineStyle::MathDisplay,
                confidence: 0.88,
                stroke_variance,
                baseline_jitter,
                aspect_ratio,
            };
        }

        // 2. Inline math: sparse ink density, vertical imbalance (superscripts/subscripts) or multiple vertical runs.
        if avg_transitions >= 1.65 && vertical_balance > 0.28 && ink_density < 0.26 {
            return StylePrediction {
                style: LineStyle::MathInline,
                confidence: 0.81,
                stroke_variance,
                baseline_jitter,
                aspect_ratio,
            };
        }

        // 3. Handwritten: high baseline jitter and irregular stroke thickness variance.
        if baseline_jitter > 0.22 && stroke_variance > 0.42 {
            return StylePrediction {
                style: LineStyle::Handwritten,
                confidence: (0.70 + (baseline_jitter * 0.5).min(0.25)).clamp(0.0, 0.95),
                stroke_variance,
                baseline_jitter,
                aspect_ratio,
            };
        }

        // 4. Default: clean printed text -> PP-OCRv6 Small fast path.
        StylePrediction {
            style: LineStyle::Printed,
            confidence: (0.85 + (1.0 - baseline_jitter).clamp(0.0, 0.12)).clamp(0.0, 0.98),
            stroke_variance,
            baseline_jitter,
            aspect_ratio,
        }
    }
}

fn normalized_stddev(values: &[f32]) -> f32 {
    if values.len() < 2 {
        return 0.0;
    }
    let n = values.len() as f32;
    let mean = values.iter().sum::<f32>() / n;
    let var = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n;
    let sd = var.sqrt();
    if mean.abs() > 1e-4 {
        (sd / mean).min(2.0)
    } else {
        sd
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;

    #[test]
    fn classifies_uniform_bar_as_printed() {
        let w = 120u32;
        let h = 24u32;
        let mut data = vec![255u8; (w * h) as usize];
        for y in 6..18 {
            for x in 10..110 {
                if (x / 6) % 2 == 0 {
                    data[(y * w + x) as usize] = 0;
                }
            }
        }
        let img = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let pred = LineStyleClassifier::new().classify(&img);
        assert_eq!(pred.style, LineStyle::Printed);
    }

    #[test]
    fn classifies_tall_multilevel_crop_as_display_math() {
        let w = 120u32;
        let h = 56u32;
        let mut data = vec![255u8; (w * h) as usize];
        // Numerator
        for x in 20..100 {
            for y in 10..15 {
                data[(y * w + x) as usize] = 0;
            }
        }
        // Fraction bar
        for x in 10..110 {
            for y in 27..30 {
                data[(y * w + x) as usize] = 0;
            }
        }
        // Denominator
        for x in 25..95 {
            for y in 42..47 {
                data[(y * w + x) as usize] = 0;
            }
        }
        let img = ImageBuffer::new(w, h, PixelFormat::Gray8, data).unwrap();
        let pred = LineStyleClassifier::new().classify(&img);
        assert_eq!(pred.style, LineStyle::MathDisplay);
    }
}
