//! Writing a `.notes` file.

use super::*;

/// One entry of a page, encoded.
pub(super) struct Ready {
    pub(super) data: Vec<u8>,
    /// Also compressed, for the format in which that can be done ahead.
    pub(super) packed: Option<super::super::nsn::RawEntry>,
}

impl Ready {
    fn new(data: Vec<u8>, pack: bool) -> Result<Self, String> {
        let packed = pack.then(|| super::super::nsn::pack(&data)).transpose()?;
        Ok(Self { data, packed })
    }

    fn crc(&self) -> u32 {
        let packed = self.packed.as_ref().map(|p| p.crc);
        packed.unwrap_or_else(|| crc32fast::hash(&self.data))
    }
}

/// Pages that are encoded side by side before they are written one after the other.
const AT_ONCE: usize = 32;

struct ReadyPage {
    json: Ready,
    ink: Option<Ready>,
    twist: Option<Ready>,
}

fn encode_page(page: &Page, separate_ink: bool, pack: bool) -> Result<ReadyPage, String> {
    let json = |p: &Page| serde_json::to_vec(p).map_err(|e| e.to_string());
    if !separate_ink {
        return Ok(ReadyPage {
            json: Ready::new(json(page)?, pack)?,
            ink: None,
            twist: None,
        });
    }
    let nothing = std::sync::Arc::new(Vec::new());
    let mut light = page.clone();
    for s in &mut light.strokes {
        s.samples = std::sync::Arc::clone(&nothing);
    }
    let ink = super::super::nsn::encode_page_ink(&page.strokes);
    Ok(ReadyPage {
        json: Ready::new(json(&light)?, pack)?,
        ink: Some(Ready::new(ink, pack)?),
        twist: super::super::nsn::encode_page_twist(&page.strokes)
            .map(|t| Ready::new(t, pack))
            .transpose()?,
    })
}

pub(super) struct SaveAttempt<'a> {
    // Only used by the deterministic fault injector in regression tests.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) path: &'a Path,
    pub(super) allow_local_draft: bool,
}

pub(super) fn write_entries(
    sink: &mut dyn EntrySink,
    attempt: SaveAttempt<'_>,
    nb: &Notebook,
    assets: &AssetMap,
    mut prev: Option<&mut Prev>,
    known: Option<&AssetMap>,
    known_pages: Option<&HashMap<Uuid, Page>>,
) -> Result<(), String> {
    // New copies and in-memory exports must never claim a failed redaction was applied.
    // For local incremental saves, preserve the user's work, but persist the boxes as pending.
    let clean = if attempt.allow_local_draft {
        crate::engine::pdf_redact::safe_draft(nb, assets)
    } else {
        crate::engine::pdf_redact::safe(nb, assets)
    };
    let mut draft = None;
    let clean = match clean {
        Ok(clean) => clean,
        Err(_) if attempt.allow_local_draft => {
            log_warn!(
                "redact",
                "Redaction failed; saving local notebook with pending marks"
            );
            let mut copy = nb.clone();
            for page in copy
                .pages
                .iter_mut()
                .chain(copy.deleted_pages.iter_mut().map(|d| &mut d.page))
            {
                if page.redactions.iter().any(|mark| mark.applied) {
                    for mark in &mut page.redactions {
                        mark.applied = false;
                    }
                    page.bump_dirty();
                }
            }
            draft = Some(copy);
            None
        }
        Err(error) => return Err(error),
    };
    let (nb, assets) = match clean.as_ref() {
        Some(c) => (&c.0, &c.1.files),
        None => (draft.as_ref().unwrap_or(nb), assets),
    };
    let compact_nsn = sink.is_nsn();
    let binary_ink = compact_nsn && nb.pages.iter().any(|page| !page.strokes.is_empty());
    let manifest = ArchiveManifest {
        // Readers before binary ink support must reject this archive instead of opening empty strokes.
        format_version: if binary_ink { 2 } else { 1 },
        id: nb.id,
        title: nb.title.clone(),
        kind: nb.kind,
        workspace: nb.workspace.clone(),
        folder_id: nb.folder_id,
        cover: nb.cover,
        default_size: nb.default_size,
        default_template: nb.default_template,
        default_theme: nb.default_theme,
        scroll_direction: nb.scroll_direction,
        layout_mode: nb.layout_mode,
        favorite: nb.favorite,
        trashed: nb.trashed,
        created_at: nb.created_at,
        modified_at: nb.modified_at,
        tags: nb.tags.clone(),
        is_pdf_document: nb.is_pdf_document,
        revision: nb.revision,
        flow_text: nb.flow_text.clone(),
        flow_attrs: nb.flow_attrs.clone(),
        flow_meta: nb.flow_meta,
        page_setup: nb.page_setup.clone(),
        outline: nb.outline.clone(),
        audio_clips: nb.audio_clips.clone(),
        deleted_pages: nb.deleted_pages.clone(),
        layers: nb.layers.clone(),
        active_layer_id: nb.active_layer_id,
        focus_layer_id: nb.focus_layer_id,
        language: nb.language.clone(),
        frontmatter: nb.frontmatter.clone(),
        yaml_raw: nb.yaml_raw.clone(),
        databases: nb.databases.clone(),
        page_icon: nb.page_icon.clone(),
        page_cover: nb.page_cover.clone(),
        page_subtitle: nb.page_subtitle.clone(),
        word_data: nb.word_data.clone(),
        cover_inscription: nb.cover_inscription.clone(),
        pdf_form_values: nb.pdf_form_values.clone(),
        page_ids: nb.pages.iter().map(|p| p.id).collect(),
    };

    let manifest_bytes = if compact_nsn {
        serde_json::to_vec(&manifest).map_err(|e| e.to_string())?
    } else {
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?
    };
    sink.put("manifest.json", &manifest_bytes, true)?;

    let needs_ink = |page: &Page| compact_nsn && !page.strokes.is_empty();
    let is_same = |page: &Page, prev: Option<&Prev>| {
        prev.is_some_and(|p| {
            known_pages
                .and_then(|m| m.get(&page.id))
                .is_some_and(|old| page_structurally_equal(old, page))
                && (!needs_ink(page) || p.len_of(&format!("pages/{}.ink", page.id)).is_some())
        })
    };
    let mut ready: HashMap<Uuid, ReadyPage> = HashMap::new();
    for (page_idx, page) in nb.pages.iter().enumerate() {
        if page_idx % AT_ONCE == 0 {
            use rayon::prelude::*;
            let next = &nb.pages[page_idx..(page_idx + AT_ONCE).min(nb.pages.len())];
            let new: Vec<&Page> = next
                .iter()
                .filter(|p| !is_same(p, prev.as_deref()))
                .collect();
            ready = new
                .into_par_iter()
                .map(|p| Ok((p.id, encode_page(p, needs_ink(p), compact_nsn)?)))
                .collect::<Result<_, String>>()?;
        }
        #[cfg(test)]
        if page_idx == 1
            && INJECT_FAILURE
                .lock()
                .is_ok_and(|g| g.contains(attempt.path))
        {
            return Err("injected disk error".into());
        }
        let entry_name = format!("pages/{}.json", page.id);
        let ink_name = format!("pages/{}.ink", page.id);
        let twist_name = format!("pages/{}.twist", page.id);
        let thumb_name = format!("thumbnails/{}.png", page.id);
        let need_ink = needs_ink(page);
        // Compact .notesysnote embeds only page 0's cover thumbnail; .notes keeps every page thumbnail
        // for <=40-page notebooks and page 0 only for large notebooks so saves stay instant.
        let need_thumb = page_idx == 0 || (!compact_nsn && nb.pages.len() <= 40);

        let structurally_same = is_same(page, prev.as_deref());

        let mut have_thumb = !need_thumb;
        if structurally_same
            && let Some(p) = prev.as_deref_mut()
            && sink.copy_prev(p, &entry_name)?
        {
            if need_ink {
                let _ = sink.copy_prev(p, &ink_name)?;
                let _ = sink.copy_prev(p, &twist_name)?;
            }
            if need_thumb && page.redactions.is_empty() {
                have_thumb = sink.copy_prev(p, &thumb_name)?;
            }
        } else {
            let encoded = match ready.remove(&page.id) {
                Some(r) => r,
                None => encode_page(page, need_ink, compact_nsn)?,
            };
            let same = |name: &str, e: &Ready, prev: Option<&Prev>| {
                prev.is_some_and(|p| p.same(name, e.crc(), e.data.len() as u64))
            };
            let unchanged = same(&entry_name, &encoded.json, prev.as_deref());
            if unchanged && let Some(p) = prev.as_deref_mut() {
                sink.copy_prev(p, &entry_name)?;
                if need_thumb && !need_ink && page.redactions.is_empty() {
                    have_thumb = sink.copy_prev(p, &thumb_name)?;
                }
            } else {
                sink.put_ready(&entry_name, &encoded.json)?;
            }
            if let Some(ink) = &encoded.ink {
                if same(&ink_name, ink, prev.as_deref())
                    && let Some(p) = prev.as_deref_mut()
                {
                    sink.copy_prev(p, &ink_name)?;
                    if unchanged && need_thumb && page.redactions.is_empty() {
                        have_thumb = sink.copy_prev(p, &thumb_name)?;
                    }
                } else {
                    sink.put_ready(&ink_name, ink)?;
                }
            }
            if let Some(twist) = &encoded.twist {
                if same(&twist_name, twist, prev.as_deref())
                    && let Some(p) = prev.as_deref_mut()
                {
                    sink.copy_prev(p, &twist_name)?;
                } else {
                    sink.put_ready(&twist_name, twist)?;
                }
            }
        }
        if have_thumb {
            continue;
        }
        // Middle-ground cover strategy: use full high-fidelity PDF preview when page 0 has a PDF,
        // embedded images, or text boxes (borrowing ONLY page-0 assets — zero AssetMap clone!),
        // and use the fast native thumbnail renderer for pure-ink/blank pages.
        let thumb = if page_idx == 0
            && (page.pdf_page_index.is_some()
                || !page.images.is_empty()
                || !page.text_boxes.is_empty())
        {
            let pdf = page.pdf_page_index.and_then(|index| {
                let key = page.pdf_asset.as_deref().unwrap_or("source.pdf");
                Some((std::sync::Arc::clone(assets.get_arc(key)?), index))
            });
            let ink_only = page.images.is_empty() && page.text_boxes.is_empty();
            let over_pdf = || {
                let (pdf, index) = pdf.as_ref().ok_or("no PDF")?;
                render_pdf_cover_png(page, std::sync::Arc::clone(pdf), *index)
            };
            let fast_pdf_thumb = pdf
                .as_ref()
                .filter(|(pdf, _)| ink_only || pdf.len() > 4 * 1024 * 1024)
                .map(|_| over_pdf());
            if let Some(res) = fast_pdf_thumb {
                res.or_else(|_| render_page_thumbnail_png(page, 220))
            } else {
                let mut page0_assets = NotebookAssets::default();
                if page.pdf_page_index.is_some() {
                    let pdf_key = page.pdf_asset.as_deref().unwrap_or("source.pdf");
                    if let Some(arc) = assets.get_arc(pdf_key) {
                        page0_assets
                            .files
                            .insert_arc(pdf_key.to_owned(), std::sync::Arc::clone(arc));
                    }
                }
                if let Some(bg_key) = page.background_asset.as_deref()
                    && let Some(arc) = assets.get_arc(bg_key)
                {
                    page0_assets
                        .files
                        .insert_arc(bg_key.to_owned(), std::sync::Arc::clone(arc));
                }
                for im in &page.images {
                    if let Some(arc) = assets.get_arc(&im.asset_name) {
                        page0_assets
                            .files
                            .insert_arc(im.asset_name.clone(), std::sync::Arc::clone(arc));
                    }
                }
                crate::engine::pdf_io::render_page_preview_png(nb, &page0_assets, 0, 280)
                    .or_else(|_| over_pdf())
                    .or_else(|_| render_page_thumbnail_png(page, 220))
            }
        } else {
            render_page_thumbnail_png(page, 220)
        };
        if let Ok(png_bytes) = thumb {
            sink.put(&thumb_name, &png_bytes, false)?;
        }
    }

    // Brushes used by this notebook's strokes travel inside the file.
    let mut used: Vec<Uuid> = nb
        .pages
        .iter()
        .flat_map(|p| p.strokes.iter().filter_map(|s| s.brush))
        .collect();
    used.sort();
    used.dedup();
    for id in used {
        if let Some(brush) = super::super::brushes::get(id)
            && let Ok(files) = super::super::brushes::to_files(&brush)
        {
            for (fname, bytes) in files {
                sink.put(
                    &format!("brushes/{id}/{fname}"),
                    &bytes,
                    !is_already_compressed(fname),
                )?;
            }
        }
    }

    for (name, arc) in assets.inner.iter() {
        let entry_name = format!("assets/{name}");
        let bytes: &Vec<u8> = arc;
        let reuse = match prev.as_deref() {
            Some(p) => {
                let same_object = known
                    .and_then(|k| k.get_arc(name))
                    .is_some_and(|k| std::sync::Arc::ptr_eq(k, arc))
                    && p.len_of(&entry_name) == Some(bytes.len() as u64);
                same_object || p.same(&entry_name, crc32fast::hash(bytes), bytes.len() as u64)
            }
            None => false,
        };
        if reuse
            && let Some(p) = prev.as_deref_mut()
            && sink.copy_prev(p, &entry_name)?
        {
            continue;
        }
        let try_compress = !is_already_compressed(name)
            || (compact_nsn
                && name.to_ascii_lowercase().ends_with(".pdf")
                && bytes.len() <= 8 * 1024 * 1024);
        sink.put(&entry_name, bytes, try_compress)?;
    }
    Ok(())
}

pub(super) fn write_archive(
    path: &Path,
    nb: &Notebook,
    assets: &AssetMap,
    incremental: bool,
    known: Option<&AssetMap>,
    known_pages: Option<&HashMap<Uuid, Page>>,
) -> Result<u64, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let locked =
        super::super::lock::is_locked_file(path) || super::super::lock::key_for(path).is_some();
    // Without its key a locked notebook cannot be written, and never without its lock.
    if locked && super::super::lock::key_for(path).is_none() {
        return Err(super::super::lock::ERR_LOCKED.into());
    }
    let nsn = is_nsn_path(path);
    let mut prev = if incremental && !locked {
        Prev::open(path, nsn)
    } else {
        None
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;

    if locked && let Some(key) = super::super::lock::key_for(path) {
        // Locked notebook: build the file in memory and write the sealed bytes once to disk.
        let plain = if nsn {
            let mut w = super::super::nsn::NsnWriter::new_default(Vec::with_capacity(64 * 1024))?;
            write_entries(
                &mut NsnSink(&mut w),
                SaveAttempt {
                    path,
                    allow_local_draft: incremental,
                },
                nb,
                assets,
                prev.as_mut(),
                known,
                known_pages,
            )?;
            w.finish()?
        } else {
            let mut cursor = Cursor::new(Vec::with_capacity(64 * 1024));
            {
                let mut zip = ZipWriter::new(&mut cursor);
                write_entries(
                    &mut ZipSink(&mut zip),
                    SaveAttempt {
                        path,
                        allow_local_draft: incremental,
                    },
                    nb,
                    assets,
                    prev.as_mut(),
                    known,
                    known_pages,
                )?;
                zip.finish().map_err(|e| e.to_string())?;
            }
            cursor.into_inner()
        };
        drop(prev);
        let sealed = super::super::lock::seal(&plain, &key)?;
        tmp.write_all(&sealed).map_err(|e| e.to_string())?;
    } else {
        let bw = BufWriter::with_capacity(
            256 * 1024,
            tmp.as_file_mut().try_clone().map_err(|e| e.to_string())?,
        );
        if nsn {
            let mut w = super::super::nsn::NsnWriter::new_default(bw)?;
            write_entries(
                &mut NsnSink(&mut w),
                SaveAttempt {
                    path,
                    allow_local_draft: incremental,
                },
                nb,
                assets,
                prev.as_mut(),
                known,
                known_pages,
            )?;
            let mut bw = w.finish()?;
            bw.flush().map_err(|e| e.to_string())?;
        } else {
            let mut zip = ZipWriter::new(bw);
            write_entries(
                &mut ZipSink(&mut zip),
                SaveAttempt {
                    path,
                    allow_local_draft: incremental,
                },
                nb,
                assets,
                prev.as_mut(),
                known,
                known_pages,
            )?;
            let mut bw = zip.finish().map_err(|e| e.to_string())?;
            bw.flush().map_err(|e| e.to_string())?;
        }
        drop(prev);
    }

    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    if incremental
        && !locked
        && let Err(error) = super::super::recovery::capture(path, chrono::Utc::now())
    {
        eprintln!("Could not keep a recovery snapshot: {error}");
    }
    tmp.persist(path).map_err(|e| e.to_string())?;
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    Ok(size)
}
