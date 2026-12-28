//! Pieces of text kept for every document, like the building blocks in Word.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::engine::wordcraft::DocBlock;

#[derive(Clone, Serialize, Deserialize)]
pub struct Piece {
    pub name: String,
    pub blocks: Vec<DocBlock>,
}

fn file() -> PathBuf {
    crate::model::archive::app_data_dir().join("text_parts.json")
}

pub fn all() -> Vec<Piece> {
    let kept = std::fs::read(file()).unwrap_or_default();
    serde_json::from_slice(&kept).unwrap_or_default()
}

fn write(all: &[Piece]) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(all).map_err(|e| e.to_string())?;
    std::fs::write(file(), json).map_err(|e| e.to_string())
}

/// Keeps blocks under a name; what had this name before is replaced. Pictures belong to their
/// document and are left out.
pub fn keep(name: &str, blocks: &[DocBlock]) -> Result<(), String> {
    let blocks: Vec<DocBlock> = blocks
        .iter()
        .filter(|b| !matches!(b, DocBlock::Image { .. }))
        .cloned()
        .collect();
    if blocks.is_empty() {
        return Err(crate::i18n::say("There is no text to keep.").to_owned());
    }
    let mut kept = all();
    kept.retain(|p| p.name != name);
    kept.push(Piece {
        name: name.to_owned(),
        blocks,
    });
    kept.sort_by_key(|p| p.name.to_lowercase());
    write(&kept)
}

pub fn drop(name: &str) -> Result<(), String> {
    let mut kept = all();
    kept.retain(|p| p.name != name);
    write(&kept)
}
