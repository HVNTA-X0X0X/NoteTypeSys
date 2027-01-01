//! Apply PDF text replacements to a private export copy of the source, not to the notebook.
//! Independent copies of a sheet can have different edits; only the edited view gets the
//! rewritten source. Unedited pages and the bytes needed by Undo remain untouched.
use super::*;
use crate::engine::pdf_redact::{Cover, on_sheet, remove_text, strip_text};

pub(super) fn visible(nb: &Notebook, layer: Option<uuid::Uuid>) -> bool {
    crate::model::layers::is_layer_visible(&nb.layers, nb.focus_layer_id, layer)
}

type Batch = Vec<(usize, Vec<Cover>, Vec<String>)>;

pub(super) fn prepare(
    nb: &Notebook,
    assets: &NotebookAssets,
    indices: &[usize],
) -> Result<Option<(Notebook, NotebookAssets)>, String> {
    let mut by_asset: BTreeMap<String, Vec<Batch>> = BTreeMap::new();
    let mut seen = HashSet::default();
    for &index in indices {
        if !seen.insert(index) {
            continue;
        }
        let Some(page) = nb.pages.get(index) else {
            continue;
        };
        let Some(source_page) = page.pdf_page_index else {
            continue;
        };
        let mut covers = Vec::new();
        let mut expected = Vec::new();
        for edit in page
            .pdf_text_overrides
            .iter()
            .filter(|e| visible(nb, e.layer_id))
        {
            let [x0, y0, x1, y1] = edit.rect_mm;
            if !edit.rect_mm.iter().all(|v| v.is_finite()) || x0 == x1 || y0 == y1 {
                return Err("Invalid PDF text replacement selection".into());
            }
            expected.push(edit.original_text.clone());
            covers.push(Cover {
                page: source_page,
                place: on_sheet(page, edit.rect_mm),
                fill: [255; 3],
            });
        }
        if covers.is_empty() {
            continue;
        }
        let batches = by_asset
            .entry(
                page.pdf_asset
                    .clone()
                    .unwrap_or_else(|| "source.pdf".into()),
            )
            .or_default();
        // Batch different source pages together to read and write each PDF just once.
        let batch = match batches
            .iter()
            .position(|b| !b.iter().any(|(_, c, _)| c[0].page == source_page))
        {
            Some(i) => &mut batches[i],
            None => {
                batches.push(Vec::new());
                batches.last_mut().unwrap()
            }
        };
        batch.push((index, covers, expected));
    }
    if by_asset.is_empty() {
        return Ok(None);
    }
    let mut copy = nb.clone();
    let mut files = assets.clone();
    let mut serial = 0;
    for (asset, batches) in by_asset {
        let bytes = assets
            .files
            .get_arc(&asset)
            .ok_or("Missing PDF source for text replacement")?;
        for batch in batches {
            let covers: Vec<_> = batch
                .iter()
                .flat_map(|(_, covers, _)| covers.iter().copied())
                .collect();
            let expected: Vec<_> = batch
                .iter()
                .flat_map(|(_, _, words)| words.iter().cloned())
                .collect();
            let edited = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                remove_text(bytes, &covers, &expected)
            }))
            .unwrap_or_else(|_| Err("The PDF is damaged".into()))
            .map_err(|e| format!("PDF text replacement failed: {e}"))?;
            let key = loop {
                serial += 1;
                let key = format!("notesys-export-edits-{serial}.pdf");
                if files.files.get(&key).is_none() {
                    break key;
                }
            };
            files.files.insert_arc(key.clone(), edited);
            for (index, _, _) in batch {
                let page = &mut copy.pages[index];
                page.pdf_asset = Some(key.clone());
                // Old OCR/search-layer text must not get emitted over the replacement.
                // Preserve the actual links: this is editing, not redaction.
                let links = page.pdf_links.clone();
                let rects: Vec<_> = page
                    .pdf_text_overrides
                    .iter()
                    .filter(|e| visible(nb, e.layer_id))
                    .map(|e| e.rect_mm)
                    .collect();
                for r in rects {
                    strip_text(page, r);
                }
                page.pdf_links = links;
            }
        }
    }
    Ok(Some((copy, files)))
}
