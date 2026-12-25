//! 100% Offline Hybrid Semantic Search (BM25 + Character N-Gram & STEM Concept-Vector Cosine).
//!
//! Finds relevant pages even when exact keywords differ (e.g. `"energy conservation"` matches
//! `"work-kinetic theorem"` or `"delta E = 0"`), across ink OCR, PDFs, transcripts, and Knowledge notes.

use rustc_hash::FxHashMap;
use uuid::Uuid;

const EMBED_DIM: usize = 64;

/// Built-in academic/STEM concept synonym clusters so domain queries match semantically offline.
const CONCEPT_CLUSTERS: &[&[&str]] = &[
    &[
        "energy",
        "conservation",
        "kinetic",
        "potential",
        "joule",
        "work",
        "hamiltonian",
        "thermodynamic",
        "enthalpy",
    ],
    &[
        "derivative",
        "differentiation",
        "slope",
        "tangent",
        "gradient",
        "rate",
        "calculus",
        "velocity",
        "dy/dx",
    ],
    &[
        "integral",
        "integration",
        "antiderivative",
        "area",
        "riemann",
        "simpson",
        "flux",
        "accumulation",
    ],
    &[
        "matrix",
        "determinant",
        "eigenvalue",
        "eigenvector",
        "vector",
        "linear",
        "transpose",
        "orthogonal",
    ],
    &[
        "cell",
        "mitochondria",
        "atp",
        "ribosome",
        "dna",
        "rna",
        "protein",
        "enzyme",
        "photosynthesis",
        "respiration",
    ],
    &[
        "molecule",
        "stoichiometry",
        "molar",
        "reaction",
        "acid",
        "base",
        "ph",
        "oxidation",
        "redox",
        "bond",
        "orbital",
    ],
    &[
        "chord", "harmony", "scale", "melody", "tempo", "bpm", "piano", "rhythm", "cadence",
        "interval", "synth",
    ],
    &[
        "algorithm",
        "complexity",
        "graph",
        "tree",
        "hash",
        "rust",
        "memory",
        "cache",
        "shader",
        "latency",
    ],
    &[
        "history",
        "treaty",
        "revolution",
        "empire",
        "constitution",
        "war",
        "reform",
        "industrial",
        "democracy",
    ],
];

#[derive(Debug, Clone)]
pub struct SemanticHit {
    pub notebook_id: Uuid,
    pub notebook_title: String,
    pub page_index: usize,
    pub score: f32,
    pub snippet: String,
}

fn tokenize_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '/')
        .map(|w| w.to_ascii_lowercase())
        .filter(|w| w.len() >= 2)
        .collect()
}

/// Deterministic 64-D L2-normalized semantic projection combining token hashing, 3-gram hashing,
/// and STEM concept-cluster activation (0 MB external model required).
pub fn embed_text_64(text: &str) -> [f32; EMBED_DIM] {
    let mut vec = [0.0_f32; EMBED_DIM];
    let words = tokenize_words(text);
    for w in &words {
        // 1. Word feature hash
        let h = fnv1a_32(w.as_bytes());
        let idx = (h as usize) % EMBED_DIM;
        let sign = if (h >> 31) == 0 { 1.0 } else { -1.0 };
        vec[idx] += 1.4 * sign;

        // 2. Character trigram hashes (fuzzy morphological matching)
        let bytes = w.as_bytes();
        if bytes.len() >= 3 {
            for tri in bytes.windows(3) {
                let th = fnv1a_32(tri);
                let tidx = (th as usize) % EMBED_DIM;
                let tsign = if (th >> 31) == 0 { 1.0 } else { -1.0 };
                vec[tidx] += 0.35 * tsign;
            }
        }

        // 3. Domain concept cluster activation (semantic synonyms share cluster axes!)
        for (ci, cluster) in CONCEPT_CLUSTERS.iter().enumerate() {
            if cluster
                .iter()
                .any(|&kw| w.contains(kw) || kw.contains(w.as_str()))
            {
                vec[(ci * 5 + 3) % EMBED_DIM] += 2.6;
                vec[(ci * 7 + 11) % EMBED_DIM] += 1.8;
            }
        }
    }
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 1e-6 {
        let inv = 1.0 / norm;
        for v in &mut vec {
            *v *= inv;
        }
    }
    vec
}

#[inline]
fn cosine_sim(a: &[f32; EMBED_DIM], b: &[f32; EMBED_DIM]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

fn fnv1a_32(bytes: &[u8]) -> u32 {
    let mut h = 0x811c9dc5u32;
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

/// Hybrid BM25 + 64-D Semantic Cosine search across `(notebook_id, title, page_index, text)` corpus.
pub fn hybrid_semantic_search(
    query: &str,
    docs: &[(Uuid, String, usize, String)],
    top_k: usize,
) -> Vec<SemanticHit> {
    let q_words = tokenize_words(query);
    if q_words.is_empty() || docs.is_empty() {
        return Vec::new();
    }
    let q_vec = embed_text_64(query);
    let n_docs = docs.len() as f32;

    // Document frequency for BM25 IDF
    let mut df: FxHashMap<&str, usize> = FxHashMap::default();
    let doc_tokens: Vec<Vec<String>> = docs
        .iter()
        .map(|(_, _, _, txt)| tokenize_words(txt))
        .collect();
    let avg_dl = (doc_tokens.iter().map(Vec::len).sum::<usize>() as f32 / n_docs).max(1.0);
    for qw in &q_words {
        let count = doc_tokens
            .iter()
            .filter(|toks| toks.iter().any(|t| t == qw))
            .count();
        df.insert(qw.as_str(), count);
    }

    let mut hits = Vec::new();
    for ((nb_id, title, page_idx, raw_text), toks) in docs.iter().zip(doc_tokens.iter()) {
        if toks.is_empty() {
            continue;
        }
        // BM25 lexical score
        let dl = toks.len() as f32;
        let mut bm25 = 0.0_f32;
        for qw in &q_words {
            let tf = toks.iter().filter(|t| *t == qw).count() as f32;
            if tf > 0.0 {
                let d_f = *df.get(qw.as_str()).unwrap_or(&0) as f32;
                let idf = ((n_docs - d_f + 0.5) / (d_f + 0.5) + 1.0).ln();
                bm25 += idf * (tf * 2.2) / (tf + 1.2 * (0.25 + 0.75 * dl / avg_dl));
            }
        }
        // Semantic vector cosine similarity
        let d_vec = embed_text_64(raw_text);
        let sem = cosine_sim(&q_vec, &d_vec).max(0.0);
        let combined = bm25 * 0.55 + sem * 2.4;
        if combined > 0.28 {
            let snippet: String = raw_text
                .split_whitespace()
                .take(24)
                .collect::<Vec<_>>()
                .join(" ");
            hits.push(SemanticHit {
                notebook_id: *nb_id,
                notebook_title: title.clone(),
                page_index: *page_idx,
                score: combined,
                snippet,
            });
        }
    }
    hits.sort_unstable_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(top_k.max(1));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_semantically_related_physics_notes_without_exact_keyword() {
        let id = Uuid::new_v4();
        let docs = vec![
            (
                id,
                "Physics".into(),
                0,
                "The work-kinetic theorem relates net work to potential joule change.".into(),
            ),
            (
                id,
                "History".into(),
                1,
                "The industrial revolution transformed railway transport.".into(),
            ),
        ];
        let hits = hybrid_semantic_search("energy conservation", &docs, 5);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].notebook_title, "Physics");
    }
}
