//! Writing-script identification and the interface for engines that cover scripts outside
//! PP-OCRv6's character set.
use fusion_ocr_core::{ImageBuffer, Result, SourceEngine};

use crate::RecognitionOutput;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Script {
    Latin,
    /// Han, Hiragana and Katakana.
    Cjk,
    Hangul,
    Cyrillic,
    Greek,
    Arabic,
    Hebrew,
    Devanagari,
    Bengali,
    Tamil,
    Telugu,
    Thai,
}

impl Script {
    /// Scripts PP-OCRv6 Small has no (or, for Greek, only unaccented) characters for.
    pub const NEEDS_FALLBACK: [Script; 10] = [
        Script::Cyrillic,
        Script::Hangul,
        Script::Arabic,
        Script::Devanagari,
        Script::Greek,
        Script::Hebrew,
        Script::Thai,
        Script::Bengali,
        Script::Tamil,
        Script::Telugu,
    ];

    pub fn of_char(c: char) -> Option<Script> {
        Some(match c as u32 {
            0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F | 0x1E00..=0x1EFF => Script::Latin,
            0x370..=0x3FF | 0x1F00..=0x1FFF => Script::Greek,
            0x400..=0x52F => Script::Cyrillic,
            0x590..=0x5FF | 0xFB1D..=0xFB4F => Script::Hebrew,
            0x600..=0x6FF | 0x750..=0x77F | 0x8A0..=0x8FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => {
                Script::Arabic
            }
            0x900..=0x97F => Script::Devanagari,
            0x980..=0x9FF => Script::Bengali,
            0xB80..=0xBFF => Script::Tamil,
            0xC00..=0xC7F => Script::Telugu,
            0xE00..=0xE7F => Script::Thai,
            0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF => Script::Hangul,
            0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF => Script::Cjk,
            _ => return None,
        })
    }

    /// Most frequent script among the letters of `text`.
    pub fn dominant(text: &str) -> Option<Script> {
        let mut counts: Vec<(Script, usize)> = Vec::new();
        for s in text.chars().filter_map(Script::of_char) {
            match counts.iter_mut().find(|(k, _)| *k == s) {
                Some((_, n)) => *n += 1,
                None => counts.push((s, 1)),
            }
        }
        counts.into_iter().max_by_key(|&(_, n)| n).map(|(s, _)| s)
    }

    /// Fraction of the letters in `text` that belong to `self`.
    pub fn purity(self, text: &str) -> f32 {
        let (mut hit, mut all) = (0usize, 0usize);
        for s in text.chars().filter_map(Script::of_char) {
            all += 1;
            hit += usize::from(s == self);
        }
        if all == 0 {
            0.0
        } else {
            hit as f32 / all as f32
        }
    }

    pub fn is_rtl(self) -> bool {
        matches!(self, Script::Arabic | Script::Hebrew)
    }

    /// Script implied by a BCP-47 language hint such as `ru-RU`.
    pub fn from_language_hint(hint: &str) -> Option<Script> {
        let primary = hint
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        Some(match primary.as_str() {
            "ru" | "uk" | "bg" | "be" | "mk" | "sr" | "kk" | "ky" | "mn" | "tg" => Script::Cyrillic,
            "el" => Script::Greek,
            "ar" | "fa" | "ur" | "ps" | "ug" | "sd" => Script::Arabic,
            "he" | "iw" | "yi" => Script::Hebrew,
            "hi" | "mr" | "ne" | "sa" => Script::Devanagari,
            "bn" | "as" => Script::Bengali,
            "ta" => Script::Tamil,
            "te" => Script::Telugu,
            "th" => Script::Thai,
            "ko" => Script::Hangul,
            "zh" | "ja" | "yue" => Script::Cjk,
            "" => return None,
            _ => Script::Latin,
        })
    }
}

/// A recognizer selected per script rather than per page.
pub trait ScriptEngine: Send + Sync {
    fn source(&self) -> SourceEngine;
    fn supports(&self, script: Script) -> bool;

    /// Free the memory of any loaded model until it is needed again.
    fn release(&self) {}
    /// Recognize single-line crops, returning one output per crop in order.
    fn recognize_lines(
        &self,
        crops: &[&ImageBuffer],
        script: Script,
    ) -> Result<Vec<RecognitionOutput>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_scripts_and_hints() {
        assert_eq!(Script::dominant("Глава 3: law"), Some(Script::Cyrillic));
        assert_eq!(Script::dominant("今日の会議"), Some(Script::Cjk));
        assert_eq!(Script::dominant("123 !?"), None);
        assert_eq!(Script::from_language_hint("uk-UA"), Some(Script::Cyrillic));
        assert_eq!(Script::from_language_hint("en-US"), Some(Script::Latin));
        assert!(Script::Cyrillic.purity("a к") < 0.6);
    }
}
