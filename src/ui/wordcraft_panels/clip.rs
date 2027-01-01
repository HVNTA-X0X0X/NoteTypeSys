//! Copying parts of a document with their looks, tables and pictures, and pasting them again.
//! Other programs get them as HTML.

use crate::engine::richtext::{CharStyle, char_len, decode_runs};
use crate::engine::wordcraft::{DocBlock, ParaProps, piece_from_html, piece_to_html, plain_piece};
use crate::model::archive::NotebookAssets;
use std::sync::{Arc, Mutex};

/// What was copied here last. It is only used while the clipboard still holds the same words.
struct Kept {
    words: String,
    piece: Vec<DocBlock>,
    pictures: Vec<(String, Arc<Vec<u8>>)>,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn words_of(piece: &[DocBlock]) -> String {
    let mut out = String::new();
    for (i, b) in piece.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        match b {
            DocBlock::Paragraph { text, .. } => out.push_str(text),
            DocBlock::Table(t) => out.push_str(t.to_text().trim_end()),
            _ => {}
        }
    }
    out
}

pub fn copy(ctx: &egui::Context, piece: Vec<DocBlock>, assets: &mut NotebookAssets) {
    let words = words_of(&piece);
    if words.is_empty()
        && piece
            .iter()
            .all(|b| matches!(b, DocBlock::Paragraph { .. }))
    {
        return;
    }
    let html = piece_to_html(&piece);
    let pictures = piece.iter().filter_map(|b| match b {
        DocBlock::Image { asset_key, .. } => {
            Some((asset_key.clone(), assets.files.materialize_lazy(asset_key)?))
        }
        _ => None,
    });
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Kept {
        words: words.clone(),
        pictures: pictures.collect(),
        piece,
    });
    // Elsewhere the clipboard is empty again as soon as this handle is gone.
    let told = cfg!(all(windows, not(test)))
        && arboard::Clipboard::new()
            .and_then(|mut c| c.set_html(html, Some(words.clone())))
            .is_ok();
    if !told {
        ctx.copy_text(words);
    }
}

fn same(a: &str, b: &str) -> bool {
    a.lines().eq(b.lines())
}

/// What the clipboard with these words stands for. `look` is for words that have none.
pub fn pasted(words: &str, look: CharStyle, assets: &mut NotebookAssets) -> Vec<DocBlock> {
    if let Some(k) = &*KEPT.lock().unwrap_or_else(|e| e.into_inner())
        && same(&k.words, words)
    {
        for (name, bytes) in &k.pictures {
            if assets.files.materialize_lazy(name).is_none() {
                assets.files.insert(name.clone(), bytes.to_vec());
            }
        }
        return k.piece.clone();
    }
    if !cfg!(test)
        && let Ok(html) = arboard::Clipboard::new().and_then(|mut c| c.get().html())
    {
        let piece = piece_from_html(&html);
        if !words_of(&piece).trim().is_empty() {
            return piece;
        }
    }
    plain_piece(words, look)
}

/// Whether pasting this is the same as typing it.
pub fn is_typing(piece: &[DocBlock], look: CharStyle) -> bool {
    match piece {
        [
            DocBlock::Paragraph {
                text, runs, props, ..
            },
        ] => {
            *props == ParaProps::default()
                && decode_runs(runs, char_len(text)).iter().all(|l| *l == look)
        }
        _ => false,
    }
}
