/// Character-level Levenshtein edit distance.
pub fn levenshtein_distance(a: &str, b: &str) -> usize {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let m = av.len();
    let n = bv.len();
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
            let cost = usize::from(av[i - 1] != bv[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Character Error Rate (CER = edit_distance(ref, hyp) / len(ref)).
pub fn character_error_rate(reference: &str, hypothesis: &str) -> f32 {
    let ref_len = reference.chars().count();
    if ref_len == 0 {
        return if hypothesis.is_empty() { 0.0 } else { 1.0 };
    }
    levenshtein_distance(reference, hypothesis) as f32 / ref_len as f32
}

/// Word Error Rate (WER) over whitespace-delimited tokens.
pub fn word_error_rate(reference: &str, hypothesis: &str) -> f32 {
    let rw: Vec<&str> = reference.split_whitespace().collect();
    let hw: Vec<&str> = hypothesis.split_whitespace().collect();
    if rw.is_empty() {
        return if hw.is_empty() { 0.0 } else { 1.0 };
    }
    let m = rw.len();
    let n = hw.len();
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(rw[i - 1] != hw[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n] as f32 / m as f32
}

/// Exact normalized LaTeX expression match (ignores whitespace and `$` delimiters).
pub fn math_normalized_match(ref_latex: &str, hyp_latex: &str) -> bool {
    let norm = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != '$')
            .collect()
    };
    norm(ref_latex) == norm(hyp_latex)
}

/// Table cell assignment F1 over `(row, col, text)` triples.
pub fn table_cell_f1(
    ref_cells: &[(usize, usize, String)],
    hyp_cells: &[(usize, usize, String)],
) -> f32 {
    if ref_cells.is_empty() && hyp_cells.is_empty() {
        return 1.0;
    }
    if ref_cells.is_empty() || hyp_cells.is_empty() {
        return 0.0;
    }
    let norm = |s: &str| s.trim().to_lowercase();
    let mut matched = 0usize;
    for (r, c, rt) in ref_cells {
        let rt_n = norm(rt);
        if hyp_cells
            .iter()
            .any(|(hr, hc, ht)| hr == r && hc == c && norm(ht) == rt_n)
        {
            matched += 1;
        }
    }
    let precision = matched as f32 / hyp_cells.len() as f32;
    let recall = matched as f32 / ref_cells.len() as f32;
    if precision + recall <= 0.0 {
        0.0
    } else {
        2.0 * precision * recall / (precision + recall)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_cer_wer_math_and_table_f1() {
        assert!((character_error_rate("hello", "helo") - 0.2).abs() < 1e-4);
        assert!((word_error_rate("a b c d", "a b x d") - 0.25).abs() < 1e-4);
        assert!(math_normalized_match(r"$$ \frac{a}{b} $$", r"\frac{a}{b}"));
        let r = vec![(0, 0, "A".into()), (0, 1, "B".into())];
        let h = vec![(0, 0, "a".into()), (0, 1, "C".into())];
        assert!((table_cell_f1(&r, &h) - 0.5).abs() < 1e-4);
    }
}
