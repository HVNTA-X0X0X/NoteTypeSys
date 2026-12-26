//! Nesting and order of a Knowledge page's blocks, and the files its blocks hold.
//!
//! A page is a flat list. A block's children are the blocks after it with a larger `indent`.

use std::path::{Path, PathBuf};

use uuid::Uuid;

use super::knowledge_standalone::{NotionBlock, NotionBlockKind};

pub const MAX_INDENT: u8 = 6;
/// Folder of the files in Markdown links and in an exported vault.
pub const LINK_DIR: &str = "Attachments/";
/// Image formats this build can decode.
pub const IMAGE_TYPES: [&str; 7] = ["png", "jpg", "jpeg", "tif", "tiff", "webp", "gif"];

/// The index after the last child of block `i`.
pub fn subtree_end(blocks: &[NotionBlock], i: usize) -> usize {
    let own = blocks[i].indent;
    blocks[i + 1..]
        .iter()
        .position(|b| b.indent <= own)
        .map_or(blocks.len(), |n| i + 1 + n)
}

/// Makes every indent reachable: at most one step deeper than the block above.
pub fn settle(blocks: &mut [NotionBlock]) {
    let mut allowed = 0;
    for b in blocks {
        b.indent = b.indent.min(allowed);
        allowed = (b.indent + 1).min(MAX_INDENT);
    }
}

fn is_toggle(b: &NotionBlock) -> bool {
    matches!(
        b.kind,
        NotionBlockKind::Toggle | NotionBlockKind::ToggleHeading
    )
}

/// Which blocks sit inside a closed toggle.
pub fn hidden(blocks: &[NotionBlock]) -> Vec<bool> {
    let mut closed: Option<u8> = None;
    blocks
        .iter()
        .map(|b| {
            if closed.is_some_and(|c| b.indent > c) {
                return true;
            }
            closed = (is_toggle(b) && !b.checked).then_some(b.indent);
            false
        })
        .collect()
}

/// Opens the toggles around block `i`, so a block just moved stays in sight.
fn reveal(blocks: &mut [NotionBlock], i: usize) {
    let mut level = blocks[i].indent;
    for b in blocks[..i].iter_mut().rev() {
        if b.indent < level {
            level = b.indent;
            if is_toggle(b) {
                b.checked = true;
            }
        }
    }
}

/// Moves block `i` and its children one level in or out.
pub fn shift(blocks: &mut [NotionBlock], i: usize, deeper: bool) -> bool {
    let own = blocks[i].indent;
    let end = subtree_end(blocks, i);
    if deeper {
        let deepest = blocks[i..end].iter().map(|b| b.indent).max().unwrap_or(own);
        if i == 0 || own > blocks[i - 1].indent || deepest >= MAX_INDENT {
            return false;
        }
        blocks[i..end].iter_mut().for_each(|b| b.indent += 1);
        reveal(blocks, i);
    } else {
        if own == 0 {
            return false;
        }
        blocks[i..end].iter_mut().for_each(|b| b.indent -= 1);
    }
    true
}

/// The indents a block may take when dropped before index `to`.
pub fn drop_range(blocks: &[NotionBlock], i: usize, to: usize) -> (u8, u8) {
    let end = subtree_end(blocks, i);
    let (above, below) = if (i..=end).contains(&to) {
        (i, end)
    } else {
        (to, to)
    };
    let max = if above == 0 {
        0
    } else {
        (blocks[above - 1].indent + 1).min(MAX_INDENT)
    };
    let min = blocks.get(below).map_or(0, |b| b.indent).min(max);
    (min, max)
}

/// Moves block `i` with its children to before index `to`, at the nearest indent allowed there.
pub fn move_to(blocks: &mut Vec<NotionBlock>, i: usize, to: usize, indent: u8) -> bool {
    let (min, max) = drop_range(blocks, i, to);
    let indent = indent.clamp(min, max);
    let end = subtree_end(blocks, i);
    let own = blocks[i].indent;
    let in_place = (i..=end).contains(&to);
    if in_place && indent == own {
        return false;
    }
    let mut moved: Vec<NotionBlock> = blocks.drain(i..end).collect();
    for b in &mut moved {
        b.indent = (b.indent - own + indent).min(MAX_INDENT);
    }
    let at = if in_place {
        i
    } else if to > i {
        to - moved.len()
    } else {
        to
    };
    blocks.splice(at..at, moved);
    settle(blocks);
    reveal(blocks, at);
    true
}

/// Moves a block past the one before or after it, children included.
pub fn step(blocks: &mut Vec<NotionBlock>, i: usize, down: bool) -> bool {
    let own = blocks[i].indent;
    let to = if down {
        let end = subtree_end(blocks, i);
        if end == blocks.len() {
            return false;
        }
        subtree_end(blocks, end)
    } else {
        let Some(above) = blocks[..i].iter().rposition(|b| b.indent <= own) else {
            return false;
        };
        above
    };
    move_to(blocks, i, to, own)
}

/// Adds a block under `i`: as its first child if it shows any, else as the next sibling.
pub fn insert_below(blocks: &mut Vec<NotionBlock>, i: usize, mut new: NotionBlock) {
    let end = subtree_end(blocks, i);
    let closed = is_toggle(&blocks[i]) && !blocks[i].checked;
    let first_child = end > i + 1 && !closed;
    new.indent = blocks[i].indent + u8::from(first_child);
    blocks.insert(if closed { end } else { i + 1 }, new);
}

/// Copies a block with its children below the original.
pub fn duplicate(blocks: &mut Vec<NotionBlock>, i: usize) {
    let end = subtree_end(blocks, i);
    let mut copy = blocks[i..end].to_vec();
    copy.iter_mut().for_each(|b| b.id = Uuid::new_v4());
    blocks.splice(end..end, copy);
}

// --------------------------------------------------------------------------------------- files

fn files_dir() -> PathBuf {
    crate::model::archive::app_data_dir().join("knowledge_files")
}

fn is_stored_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
}

/// Path of a block's file. Names come from saved data, so anything but a plain name is refused.
pub fn stored_file(name: &str) -> Option<PathBuf> {
    is_stored_name(name).then(|| files_dir().join(name))
}

fn new_name(from: &Path) -> String {
    named(Uuid::new_v4(), from)
}

fn named(id: Uuid, from: &Path) -> String {
    let ext: String = from
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(12)
        .collect::<String>()
        .to_ascii_lowercase();
    format!("{id}.{ext}")
}

fn copy_into(dir: &Path, from: &Path) -> std::io::Result<String> {
    std::fs::create_dir_all(dir)?;
    let name = new_name(from);
    std::fs::copy(from, dir.join(&name))?;
    Ok(name)
}

/// Copies a file into the workspace and returns the name a block keeps.
pub fn store_file(from: &Path) -> std::io::Result<String> {
    copy_into(&files_dir(), from)
}

/// The same for a file that is read again and again: equal content is kept once, under one name.
pub fn store_once(from: &Path) -> std::io::Result<String> {
    use sha2::{Digest as _, Sha256};
    let mut sum = Sha256::new();
    std::io::copy(&mut std::fs::File::open(from)?, &mut sum)?;
    let mut id = [0; 16];
    id.copy_from_slice(&sum.finalize()[..16]);
    let name = named(uuid::Builder::from_random_bytes(id).into_uuid(), from);
    let to = files_dir().join(&name);
    if !to.exists() {
        std::fs::create_dir_all(files_dir())?;
        let part = to.with_extension("part");
        std::fs::copy(from, &part)?;
        std::fs::rename(&part, &to)?;
    }
    Ok(name)
}

/// Keeps a file whose content is already in memory. `name` gives its type.
pub fn store_bytes(name: &str, bytes: &[u8]) -> std::io::Result<String> {
    let dir = files_dir();
    std::fs::create_dir_all(&dir)?;
    let name = new_name(Path::new(name));
    std::fs::write(dir.join(&name), bytes)?;
    Ok(name)
}

/// Names of the stored files a page's Markdown links to.
pub fn linked_files(markdown: &str) -> impl Iterator<Item = &str> {
    markdown
        .split("](")
        .skip(1)
        .filter_map(|s| s.strip_prefix(LINK_DIR)?.split(')').next())
        .filter(|n| is_stored_name(n))
}

/// Reads a Markdown line that is a link to a stored file.
pub fn block_from_link(line: &str) -> Option<NotionBlock> {
    let (kind, rest) = match line.strip_prefix("![") {
        Some(rest) => (NotionBlockKind::Image, rest),
        None => (NotionBlockKind::File, line.strip_prefix('[')?),
    };
    let (label, target) = rest.strip_suffix(')')?.split_once("](")?;
    let name = target
        .strip_prefix(LINK_DIR)
        .filter(|n| is_stored_name(n))?;
    let mut block = NotionBlock::new(kind, label);
    block.details = name.to_owned();
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(levels: &[u8]) -> Vec<NotionBlock> {
        levels
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let mut b = NotionBlock::new(NotionBlockKind::Paragraph, i.to_string());
                b.indent = *l;
                b
            })
            .collect()
    }

    fn shape(blocks: &[NotionBlock]) -> String {
        blocks
            .iter()
            .map(|b| format!("{}{}", b.text, char::from(b'a' + b.indent)))
            .collect()
    }

    #[test]
    fn indenting_carries_children_and_never_skips_a_level() {
        let mut p = page(&[0, 0, 1, 0]);
        assert!(!shift(&mut p, 0, true));
        assert!(shift(&mut p, 1, true));
        assert_eq!(shape(&p), "0a1b2c3a");
        assert!(!shift(&mut p, 1, true));
        assert!(shift(&mut p, 1, false));
        assert_eq!(shape(&p), "0a1a2b3a");
    }

    #[test]
    fn moving_takes_the_children_and_keeps_every_block() {
        let mut p = page(&[0, 1, 0, 0]);
        assert!(move_to(&mut p, 0, 4, 0));
        assert_eq!(shape(&p), "2a3a0a1b");
        assert!(move_to(&mut p, 2, 1, 5));
        assert_eq!(shape(&p), "2a0b1c3a");
        // Dropping a block onto itself changes nothing.
        assert!(!move_to(&mut p, 1, 2, 1));
        assert!(step(&mut p, 0, true));
        assert_eq!(shape(&p), "3a2a0b1c");
        assert!(step(&mut p, 1, false));
        assert_eq!(shape(&p), "2a0b1c3a");
        assert!(!step(&mut p, 0, false));
    }

    #[test]
    fn any_sequence_of_moves_keeps_the_page_whole() {
        let mut p = page(&[0, 1, 2, 0, 1, 0, 0, 1]);
        p[0].kind = NotionBlockKind::Toggle;
        let mut seed = 7usize;
        for _ in 0..2000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) >> 3;
            let (i, to) = (seed % p.len(), (seed / 11) % (p.len() + 1));
            let _ = match seed % 5 {
                0 => shift(&mut p, i, seed.is_multiple_of(2)),
                1 => step(&mut p, i, seed.is_multiple_of(2)),
                _ => move_to(&mut p, i, to, (seed % 9) as u8),
            };
            let mut names: Vec<&str> = p.iter().map(|b| b.text.as_str()).collect();
            names.sort_unstable();
            assert_eq!(names.concat(), "01234567");
            let mut settled = p.clone();
            settle(&mut settled);
            assert_eq!(shape(&settled), shape(&p));
        }
    }

    #[test]
    fn a_closed_toggle_hides_its_children_until_something_moves_in() {
        let mut p = page(&[0, 1, 0]);
        p[0].kind = NotionBlockKind::Toggle;
        assert_eq!(hidden(&p), [false, true, false]);
        insert_below(&mut p, 0, NotionBlock::new(NotionBlockKind::Paragraph, "x"));
        assert_eq!(shape(&p), "0a1bxa2a");
        assert!(shift(&mut p, 2, true));
        assert_eq!(hidden(&p), [false; 4]);
    }

    #[test]
    fn files_are_copied_and_unsafe_names_are_refused() {
        let dir = std::env::temp_dir().join(format!("nts-files-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let from = dir.join("My photo.PNG");
        std::fs::write(&from, b"data").unwrap();
        let name = copy_into(&dir.join("kept"), &from).unwrap();
        assert!(name.ends_with(".png"));
        assert_eq!(
            std::fs::read(dir.join("kept").join(&name)).unwrap(),
            b"data"
        );
        for bad in ["", "../secret", "/etc/passwd", "a/b.png", "c:x", ".."] {
            assert!(stored_file(bad).is_none(), "{bad}");
        }
        let line = format!("![A caption]({LINK_DIR}{name})");
        assert_eq!(linked_files(&line).collect::<Vec<_>>(), [name.as_str()]);
        let block = block_from_link(&line).unwrap();
        assert_eq!((block.kind, block.details), (NotionBlockKind::Image, name));
        assert!(block_from_link("[site](https://example.com)").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
