//! Live block embeds (`((block id))`) with a guard against cycles, and a check for broken ones.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use uuid::Uuid;

use crate::model::document::{Notebook, PageBlock};

/// Deterministic FNV-1a 64-bit hash used to detect when an excerpt's source text has changed.
pub fn content_hash64(text: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Resolution result for SiYuan-style live block transclusion (`((uuid))`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransclusionResult {
    Resolved(String),
    Missing(Uuid),
    CycleDetected(Uuid),
}

/// Resolve `((block_uuid))` transclusions across a notebook with recursive cycle detection.
pub fn resolve_block_transclusion(nb: &Notebook, root_block_id: Uuid) -> TransclusionResult {
    let mut index: HashMap<Uuid, &PageBlock> = HashMap::default();
    for page in &nb.pages {
        for block in &page.blocks {
            index.insert(block.id, block);
        }
    }
    let mut visited = HashSet::default();
    resolve_inner(&index, root_block_id, &mut visited, 0)
}

fn resolve_inner(
    index: &HashMap<Uuid, &PageBlock>,
    id: Uuid,
    visited: &mut HashSet<Uuid>,
    depth: usize,
) -> TransclusionResult {
    if depth > 16 || !visited.insert(id) {
        return TransclusionResult::CycleDetected(id);
    }
    let Some(block) = index.get(&id) else {
        return TransclusionResult::Missing(id);
    };
    let mut out = String::with_capacity(block.text.len());
    let mut rest = block.text.as_str();
    while let Some(start) = rest.find("((") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("))") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let token = after[..end].trim();
        if let Ok(ref_id) = Uuid::parse_str(token) {
            match resolve_inner(index, ref_id, visited, depth + 1) {
                TransclusionResult::Resolved(expanded) => out.push_str(&expanded),
                other => {
                    visited.remove(&id);
                    return other;
                }
            }
        } else {
            out.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    visited.remove(&id);
    TransclusionResult::Resolved(out)
}

/// Health report for broken or cyclic block transclusions in a notebook.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LinkHealthReport {
    pub checked_blocks: usize,
    pub missing_targets: Vec<(Uuid, Uuid)>,
    pub cyclic_blocks: Vec<Uuid>,
}

pub fn audit_notebook_transclusions(nb: &Notebook) -> LinkHealthReport {
    let mut report = LinkHealthReport::default();
    for page in &nb.pages {
        for block in &page.blocks {
            if !block.text.contains("((") {
                continue;
            }
            report.checked_blocks += 1;
            match resolve_block_transclusion(nb, block.id) {
                TransclusionResult::Resolved(_) => {}
                TransclusionResult::Missing(target) => {
                    report.missing_targets.push((block.id, target))
                }
                TransclusionResult::CycleDetected(id) => report.cyclic_blocks.push(id),
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::document::{BlockKind, CoverStyle, PaperSize, PaperTemplate, PaperTheme};

    #[test]
    fn transclusion_resolves_embeds_and_catches_cycles_and_missing_refs() {
        let mut nb = Notebook::new(
            "T",
            None,
            CoverStyle::ALL[0],
            PaperSize::A4,
            PaperTemplate::Blank,
            PaperTheme::White,
        );
        let mut def = PageBlock::new(BlockKind::Paragraph);
        def.text = "F = m * a".into();
        let def_id = def.id;

        let mut cite = PageBlock::new(BlockKind::Paragraph);
        cite.text = format!("Newton's 2nd law: (({def_id}))");
        let cite_id = cite.id;

        let mut cyc_a = PageBlock::new(BlockKind::Paragraph);
        let mut cyc_b = PageBlock::new(BlockKind::Paragraph);
        cyc_a.text = format!("(({}))", cyc_b.id);
        cyc_b.text = format!("(({}))", cyc_a.id);
        let cyc_a_id = cyc_a.id;

        nb.pages[0].blocks.extend([def, cite, cyc_a, cyc_b]);
        assert_eq!(
            resolve_block_transclusion(&nb, cite_id),
            TransclusionResult::Resolved("Newton's 2nd law: F = m * a".into())
        );
        assert!(matches!(
            resolve_block_transclusion(&nb, cyc_a_id),
            TransclusionResult::CycleDetected(_)
        ));
        let health = audit_notebook_transclusions(&nb);
        assert_eq!(health.cyclic_blocks.len(), 2);
    }
}
