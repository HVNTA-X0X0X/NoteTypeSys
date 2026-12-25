use std::collections::HashMap;

use fusion_ocr_core::levenshtein_distance;

/// Confidence-gated spell corrector over a frequency lexicon plus the user's own vocabulary.
///
/// Never touches high-confidence words, numbers, identifiers or short tokens. Uses a compact
/// FNV-1a 1-delete SymSpell index (`u64 -> Vec<u32>`), so 55k+ words take only ~6 MB of RAM.
#[derive(Debug, Clone)]
pub struct ConfidenceSpellCorrector {
    entries: Vec<Entry>,
    /// Lowercase word -> index into `entries`.
    vocab: HashMap<String, u32>,
    /// FNV-1a hash of each 1-character prefix deletion -> candidate entry indices.
    deletes: HashMap<u64, Vec<u32>>,
}

#[derive(Debug, Clone)]
struct Entry {
    word: String,
    frequency: u64,
    /// Set for vocabulary with its own casing, such as `PyTorch`.
    canonical: Option<String>,
}

/// Longest word prefix that is indexed; differences further in are still verified exactly.
const PREFIX: usize = 7;

#[inline]
fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in s.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn deletions(word: &str, max: usize) -> Vec<String> {
    let mut out = vec![word.chars().take(PREFIX).collect::<String>()];
    let mut from = 0;
    for _ in 0..max {
        let to = out.len();
        for k in from..to {
            let cs: Vec<char> = out[k].chars().collect();
            for skip in 0..cs.len() {
                let d: String = cs
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != skip)
                    .map(|(_, c)| c)
                    .collect();
                if !out.contains(&d) {
                    out.push(d);
                }
            }
        }
        from = to;
    }
    out
}

impl Default for ConfidenceSpellCorrector {
    fn default() -> Self {
        Self::with_builtin_vocab()
    }
}

impl ConfidenceSpellCorrector {
    pub fn with_builtin_vocab() -> Self {
        let words = [
            "the",
            "and",
            "for",
            "with",
            "that",
            "this",
            "from",
            "note",
            "notes",
            "summary",
            "theorem",
            "proof",
            "lemma",
            "definition",
            "example",
            "equation",
            "matrix",
            "vector",
            "integral",
            "derivative",
            "function",
            "algorithm",
            "complexity",
            "memory",
            "latency",
            "performance",
            "architecture",
            "system",
            "model",
            "table",
            "diagram",
            "section",
            "chapter",
            "meeting",
            "action",
            "review",
            "project",
            "document",
            "handwriting",
            "recognition",
            "pipeline",
            "scheduler",
            "cache",
            "storage",
            "engine",
            "science",
            "physics",
            "chemistry",
            "calculus",
            "algebra",
            "geometry",
            "statistics",
            "probability",
        ];
        let mut out = Self {
            entries: Vec::new(),
            vocab: HashMap::new(),
            deletes: HashMap::new(),
        };
        out.add_words(words);
        out
    }

    pub fn len(&self) -> usize {
        self.vocab.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vocab.is_empty()
    }

    pub fn contains(&self, word: &str) -> bool {
        let core = word.trim_matches(|c: char| !c.is_alphanumeric());
        self.vocab.contains_key(&core.to_lowercase())
    }

    fn insert(&mut self, word: &str, frequency: u64, canonical: Option<String>) {
        let lower = word.to_lowercase();
        if let Some(&idx) = self.vocab.get(&lower) {
            let e = &mut self.entries[idx as usize];
            e.frequency = e.frequency.saturating_add(frequency);
            e.canonical = canonical.or(e.canonical.take());
            return;
        }
        let Ok(idx) = u32::try_from(self.entries.len()) else {
            return;
        };
        self.entries.push(Entry {
            word: lower.clone(),
            frequency,
            canonical,
        });
        for d in deletions(&lower, 1) {
            self.deletes.entry(fnv1a(&d)).or_default().push(idx);
        }
        self.vocab.insert(lower, idx);
    }

    pub fn add_words<'a>(&mut self, words: impl IntoIterator<Item = &'a str>) {
        for w in words {
            let clean = w.trim();
            if clean.chars().count() >= 3 {
                self.insert(clean, 1, None);
            }
        }
    }

    /// Load a lexicon with one `word` or `word<space or tab>frequency` per line.
    pub fn add_frequency_list(&mut self, text: &str) {
        let extra = text.lines().count();
        self.entries.reserve(extra);
        self.vocab.reserve(extra);
        for line in text.lines() {
            let mut it = line.split_whitespace();
            if let Some(w) = it.next().filter(|w| w.chars().count() >= 3) {
                let f = it.next().and_then(|f| f.parse().ok()).unwrap_or(1);
                self.insert(w, f, None);
            }
        }
    }

    /// Learn names, tags and terms from the user's existing notes. Unusual casing is remembered.
    pub fn learn_from_notes(&mut self, text: &str) {
        // Outweighs ordinary dictionary words at equal edit distance.
        const USER_WEIGHT: u64 = 1_000_000_000;
        for raw in text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\'')) {
            let w = raw.trim_matches(|c| c == '\'' || c == '_');
            if w.chars().count() < 3 || !w.chars().any(char::is_alphabetic) {
                continue;
            }
            let special = w.chars().skip(1).any(char::is_uppercase);
            self.insert(w, USER_WEIGHT, special.then(|| w.to_string()));
        }
    }

    /// Correct `word` only when `confidence <= max_confidence_to_correct` and a clear best match
    /// exists at edit distance 1 (or 2 for words of 7+ letters via symmetric 1-delete overlap).
    pub fn correct_word(
        &self,
        word: &str,
        confidence: f32,
        max_confidence_to_correct: f32,
    ) -> (String, bool) {
        let keep = (word.to_string(), false);
        let start = word.find(char::is_alphanumeric).unwrap_or(0);
        let end = word.rfind(char::is_alphanumeric).map_or(0, |i| {
            i + word[i..].chars().next().map_or(0, char::len_utf8)
        });
        if start >= end || confidence > max_confidence_to_correct {
            return keep;
        }
        let core = &word[start..end];
        let n = core.chars().count();
        if n < 4 || !core.chars().all(char::is_alphabetic) {
            return keep;
        }
        let lower = core.to_lowercase();
        if self.vocab.contains_key(&lower) {
            return keep;
        }
        let max_dist = if n >= 7 { 2 } else { 1 };
        let mut found: Vec<(usize, u64, u32)> = Vec::new();
        for d in deletions(&lower, 1) {
            for &idx in self.deletes.get(&fnv1a(&d)).into_iter().flatten() {
                if found.iter().any(|f| f.2 == idx) {
                    continue;
                }
                let entry = &self.entries[idx as usize];
                let dist = levenshtein_distance(&lower, &entry.word);
                if dist <= max_dist {
                    found.push((dist, entry.frequency, idx));
                }
            }
        }
        found.sort_by(|a, b| {
            a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(
                self.entries[a.2 as usize]
                    .word
                    .cmp(&self.entries[b.2 as usize].word),
            )
        });
        let Some(&(dist, freq, best_idx)) = found.first() else {
            return keep;
        };
        // Two comparably common candidates: guessing is worse than showing what was read.
        if found
            .get(1)
            .is_some_and(|s| s.0 == dist && s.1.saturating_mul(4) > freq)
        {
            return keep;
        }
        let best = &self.entries[best_idx as usize];
        let fixed = match &best.canonical {
            Some(c) => c.clone(),
            None => match_case(core, &best.word),
        };
        (format!("{}{fixed}{}", &word[..start], &word[end..]), true)
    }

    /// Strict edit-distance-1 correction for lowercase words of length >= 5 that are not in the
    /// lexicon and have a single dominant match. Safe at higher confidence on handwriting.
    pub fn correct_word_strict_edit1(
        &self,
        word: &str,
        confidence: f32,
        max_confidence: f32,
    ) -> (String, bool) {
        let keep = (word.to_string(), false);
        let start = word.find(char::is_alphanumeric).unwrap_or(0);
        let end = word.rfind(char::is_alphanumeric).map_or(0, |i| {
            i + word[i..].chars().next().map_or(0, char::len_utf8)
        });
        if start >= end || confidence > max_confidence {
            return keep;
        }
        let core = &word[start..end];
        if core.chars().count() < 5 || !core.chars().all(|c| c.is_lowercase() && c.is_alphabetic())
        {
            return keep;
        }
        if self.vocab.contains_key(core) {
            return keep;
        }
        let mut found: Vec<(u64, u32)> = Vec::new();
        for d in deletions(core, 1) {
            for &idx in self.deletes.get(&fnv1a(&d)).into_iter().flatten() {
                if found.iter().any(|f| f.1 == idx) {
                    continue;
                }
                let entry = &self.entries[idx as usize];
                if levenshtein_distance(core, &entry.word) == 1 {
                    found.push((entry.frequency, idx));
                }
            }
        }
        found.sort_by(|a, b| {
            b.0.cmp(&a.0).then(
                self.entries[a.1 as usize]
                    .word
                    .cmp(&self.entries[b.1 as usize].word),
            )
        });
        let Some(&(freq, best_idx)) = found.first() else {
            return keep;
        };
        if found.get(1).is_some_and(|s| s.0.saturating_mul(4) > freq) {
            return keep;
        }
        let best = &self.entries[best_idx as usize].word;
        (format!("{}{best}{}", &word[..start], &word[end..]), true)
    }
}

fn match_case(src: &str, dst: &str) -> String {
    if src.chars().all(|c| c.is_uppercase()) {
        return dst.to_uppercase();
    }
    if src.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars = dst.chars();
        if let Some(first) = chars.next() {
            return first.to_uppercase().collect::<String>() + chars.as_str();
        }
    }
    dst.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrects_only_low_confidence_alpha_typos() {
        let sp = ConfidenceSpellCorrector::default();
        assert_eq!(
            sp.correct_word("algoritm", 0.60, 0.80),
            ("algorithm".into(), true)
        );
        assert_eq!(
            sp.correct_word("Algoritm", 0.60, 0.80),
            ("Algorithm".into(), true)
        );
        // High confidence untouched.
        assert_eq!(
            sp.correct_word("algoritm", 0.95, 0.80),
            ("algoritm".into(), false)
        );
        // Numbers / symbols untouched.
        assert_eq!(
            sp.correct_word("x^2+1", 0.40, 0.80),
            ("x^2+1".into(), false)
        );
    }

    #[test]
    fn learns_user_terms_and_refuses_ties() {
        let mut sp = ConfidenceSpellCorrector::default();
        sp.learn_from_notes("# PyTorch notes for Kovalenko #thermo");
        assert_eq!(
            sp.correct_word("PyTorcn,", 0.5, 0.8),
            ("PyTorch,".into(), true)
        );
        assert_eq!(sp.correct_word("Kovalenk0", 0.5, 0.8).1, false);
        assert_eq!(sp.correct_word("Kovalenko", 0.5, 0.8).1, false);
        sp.add_frequency_list("cart 100\ncars 90\n");
        assert_eq!(sp.correct_word("carx", 0.5, 0.8), ("carx".into(), false));
    }

    #[test]
    fn finds_corrections_past_the_indexed_prefix() {
        let sp = ConfidenceSpellCorrector::default();
        assert_eq!(
            sp.correct_word("handwritlng", 0.5, 0.8),
            ("handwriting".into(), true)
        );
        assert_eq!(
            sp.correct_word("recogniton", 0.5, 0.8),
            ("recognition".into(), true)
        );
    }

    #[test]
    fn strict_edit1_fixes_lowercase_typos_and_skips_names_and_code() {
        let mut sp = ConfidenceSpellCorrector::default();
        sp.add_frequency_list("between 50000\n");
        assert_eq!(
            sp.correct_word_strict_edit1("betwreen", 0.94, 0.95),
            ("between".into(), true)
        );
        assert_eq!(
            sp.correct_word_strict_edit1("betwreen", 0.97, 0.95),
            ("betwreen".into(), false)
        );
        assert_eq!(
            sp.correct_word_strict_edit1("Betwreen", 0.90, 0.95),
            ("Betwreen".into(), false)
        );
        assert_eq!(
            sp.correct_word_strict_edit1("12345", 0.50, 0.95),
            ("12345".into(), false)
        );
        assert_eq!(
            sp.correct_word_strict_edit1("a_b", 0.50, 0.95),
            ("a_b".into(), false)
        );
    }
}
