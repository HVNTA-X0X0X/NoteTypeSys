use super::*;
use crate::model::ink::{PenTool, RgbaColor, Stroke, StrokeSample};

fn note() -> (Notebook, NotebookAssets) {
    let mut nb = Notebook::quick_scratchpad(None);
    nb.title = "Lecture 4".into();
    nb.tags = vec!["physics".into()];
    let samples: Vec<StrokeSample> = (0..50)
        .map(|i| StrokeSample {
            x: 10.0 + i as f32,
            y: 20.0 + (i as f32 * 0.3).sin() * 5.0,
            pressure: 0.5,
            tilt_x: 12.0,
            tilt_y: 3.0,
            timestamp_ms: i * 8,
            twist: 0.0,
        })
        .collect();
    nb.pages[0].strokes.push(Stroke::new(
        PenTool::FountainPen,
        RgbaColor::rgb(10, 20, 30),
        0.6,
        samples,
    ));
    let mut a = NotebookAssets::default();
    a.files
        .insert("img_x.png".into(), vec![137, 80, 78, 71, 1, 2, 3]);
    (nb, a)
}

/// A PDF used to lose its cover as soon as it had been written on: only the ink was drawn.
#[test]
fn the_cover_of_a_pdf_shows_the_page_and_the_ink() {
    use crate::engine::wordcraft::{WordDocumentData, export_text_document_pdf};
    let mut words = WordDocumentData::default();
    words.ensure_blocks("# Lecture\nSome words on the page");
    let pdf = std::sync::Arc::new(export_text_document_pdf(
        "Lecture",
        "",
        &Default::default(),
        &Default::default(),
        &words,
        &NotebookAssets::default(),
    ));
    let mut nb = Notebook::quick_scratchpad(None);
    let page = &mut nb.pages[0];
    let dark = |page: &Page| {
        let png = render_pdf_cover_png(page, std::sync::Arc::clone(&pdf), 0).expect("cover");
        let img = image::load_from_memory(&png).unwrap().to_luma8();
        img.pixels().filter(|p| p.0[0] < 160).count()
    };
    let printed = dark(page);
    assert!(printed > 20, "the printed words show: {printed}");
    page.strokes.clear();
    let along = |x: f32| StrokeSample {
        x,
        y: 200.0,
        pressure: 0.5,
        tilt_x: 0.0,
        tilt_y: 0.0,
        timestamp_ms: 0,
        twist: 0.0,
    };
    page.strokes.push(Stroke::new(
        PenTool::FountainPen,
        RgbaColor::rgb(0, 0, 0),
        0.6,
        vec![along(10.0), along(190.0)],
    ));
    assert!(dark(page) > printed + 100, "so does the ink");
}

#[test]
fn a_thumbnail_of_a_stroke_with_absurd_coordinates_is_made_at_once() {
    // Before: an unclipped line from -3e9 to +3e9 pixels looped for minutes (or forever).
    let mut nb = Notebook::quick_scratchpad(None);
    let pt = |x: f32, y: f32| StrokeSample {
        x,
        y,
        pressure: 0.5,
        tilt_x: 0.0,
        tilt_y: 0.0,
        timestamp_ms: 0,
        twist: 0.0,
    };
    let samples = vec![
        pt(-1.0e9, -1.0e9),
        pt(1.0e9, 1.0e9),
        pt(f32::NAN, 3.0),
        pt(f32::INFINITY, 4.0),
        pt(f32::MAX, -f32::MAX),
        pt(20.0, 30.0),
        pt(60.0, 90.0),
    ];
    nb.pages[0].strokes.push(Stroke::new(
        PenTool::FountainPen,
        RgbaColor::rgb(10, 20, 30),
        0.6,
        samples,
    ));
    let t0 = std::time::Instant::now();
    let png = render_page_thumbnail_png(&nb.pages[0], 240).expect("thumbnail");
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(2),
        "took {:?}",
        t0.elapsed()
    );
    assert!(png.starts_with(&[137, 80, 78, 71]));
    assert_eq!(
        clip_segment(-10.0, 5.0, 300.0, 5.0, 240.0, 100.0),
        Some((0, 5, 239, 5))
    );
    assert_eq!(clip_segment(-10.0, -10.0, -5.0, -5.0, 240.0, 100.0), None);
}

#[test]
fn knowledge_attachment_survives_an_archive_round_trip() {
    use crate::model::document::{BlockKind, PageBlock};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("attachment.notesysnote");
    let mut note = Notebook::new_text_document("Example", None);
    let mut block = PageBlock::new(BlockKind::File);
    block.text = "test.txt".into();
    block.detail = "block-example".into();
    let mut assets = NotebookAssets::default();
    assets
        .files
        .insert(block.detail.clone(), b"local attachment".to_vec());
    note.pages[0].blocks.push(block.clone());
    save_notes_archive(&path, &note, &assets).unwrap();
    let (note, assets) = load_notes_archive(&path).unwrap();
    assert_eq!(note.pages[0].blocks[0], block);
    assert_eq!(
        assets.files.get(&block.detail).map(Vec::as_slice),
        Some(b"local attachment".as_slice())
    );
}

#[test]
fn page_blocks_survive_incremental_save() {
    use crate::model::document::{BlockKind, PageBlock};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blocks.notesysnote");
    let mut note = Notebook::quick_scratchpad(None);
    let assets = NotebookAssets::default();
    save_notes_archive(&path, &note, &assets).unwrap();
    let page = &mut note.pages[0];
    let known = HashMap::from([(page.id, page.clone())]);
    let mut block = PageBlock::new(BlockKind::Task);
    block.text = "Revise cell division".into();
    block.checked = true;
    page.blocks.push(block);
    page.bump_dirty();
    save_notes_archive_incremental_with_pages(
        &path,
        &note,
        &assets.files,
        Some(&assets.files),
        Some(&known),
    )
    .unwrap();
    let (loaded, _) = load_notes_archive(&path).unwrap();
    assert!(loaded.pages[0].blocks[0].checked);
    assert!(
        loaded.pages[0]
            .searchable_text()
            .contains("Revise cell division")
    );
}

#[test]
fn a_note_survives_encode_and_decode_with_ink_and_assets() {
    let (nb, a) = note();
    let bytes = encode_notesysnote(&nb, &a).unwrap();
    assert_eq!(&bytes[..8], b"NSYSNOTE");
    let (back, ba) = decode_notesysnote(&bytes).unwrap();
    assert_eq!(
        (back.id, back.title.as_str(), back.tags.clone()),
        (nb.id, "Lecture 4", vec!["physics".to_string()])
    );
    let s = &back.pages[0].strokes[0];
    assert_eq!(s.samples.len(), 50);
    assert_eq!(
        (
            s.samples[7].pressure,
            s.samples[7].tilt_x,
            s.samples[7].timestamp_ms
        ),
        (0.5, 12.0, 56)
    );
    assert_eq!(ba.files.get("img_x.png"), a.files.get("img_x.png"));
}

#[test]
fn foreign_damaged_and_cut_notes_fail_cleanly() {
    let (nb, a) = note();
    let bytes = encode_notesysnote(&nb, &a).unwrap();
    assert!(
        decode_notesysnote(b"PK\x03\x04zip")
            .unwrap_err()
            .contains("not a NoteTypeSys note")
    );
    let mut flipped = bytes.clone();
    let mid = flipped.len() / 2;
    flipped[mid] ^= 1;
    assert!(
        decode_notesysnote(&flipped)
            .unwrap_err()
            .contains("checksum")
    );
    assert!(decode_notesysnote(&bytes[..bytes.len() - 7]).is_err());
}

#[test]
fn saving_to_a_notesysnote_path_writes_the_container_and_resaves_incrementally() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("n.notesysnote");
    let (mut nb, a) = note();
    save_notes_archive(&path, &nb, &a).unwrap();
    assert!(super::super::nsn::has_magic(&fs::read(&path).unwrap()));
    assert_eq!(
        load_notes_archive(&path).unwrap().0.pages[0].strokes.len(),
        1
    );
    // an incremental save after an edit keeps everything and is still a valid file
    let known: HashMap<Uuid, Page> = nb.pages.iter().map(|p| (p.id, p.clone())).collect();
    nb.title = "Renamed".into();
    save_notes_archive_incremental_with_pages(&path, &nb, &a.files, Some(&a.files), Some(&known))
        .unwrap();
    let (back, _) = load_notes_archive(&path).unwrap();
    assert_eq!(
        (back.title.as_str(), back.pages[0].strokes.len()),
        ("Renamed", 1)
    );
    // the first page thumbnail is readable without loading the note
    let mut prev = super::super::nsn::NsnPrev::open(&path).unwrap();
    assert!(
        prev.read(&format!("thumbnails/{}.png", nb.pages[0].id))
            .is_some()
    );
    // no temporary files are left behind
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_failed_write_leaves_the_previous_file_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("n.notesysnote");
    let (nb, a) = note();
    save_notes_archive(&path, &nb, &a).unwrap();
    let before = fs::read(&path).unwrap();
    INJECT_FAILURE.lock().unwrap().insert(path.clone());
    let mut two = nb.clone();
    two.pages.push(two.pages[0].clone());
    two.pages[1].id = Uuid::new_v4();
    let r = save_notes_archive(&path, &two, &a);
    INJECT_FAILURE.lock().unwrap().remove(&path);
    assert!(r.is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(load_notes_archive(&path).is_ok());
}

#[test]
fn a_locked_note_is_sealed_and_opens_with_the_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("n.notesysnote");
    let (nb, a) = note();
    save_notes_archive(&path, &nb, &a).unwrap();
    lock_notes_archive_with(&path, "pw", super::super::lock::KdfParams::TEST).unwrap();
    assert!(super::super::lock::is_locked_file(&path));
    let (back, _) = unlock_notes_archive(&path, "pw").unwrap();
    assert_eq!(back.title, "Lecture 4");
    // saving keeps it sealed
    save_notes_archive(&path, &back, &a).unwrap();
    assert!(super::super::lock::is_locked_file(&path));
}

#[test]
fn old_zip_notebooks_are_converted_once_and_kept_in_legacy() {
    let dir = tempfile::tempdir().unwrap();
    let (nb, a) = note();
    let old = dir.path().join(format!("{}.notes", nb.id));
    save_notes_archive(&old, &nb, &a).unwrap();
    assert!(!super::super::nsn::has_magic(&fs::read(&old).unwrap()));
    assert_eq!(migrate_legacy_notebooks_in(dir.path()), 1);
    let new = dir.path().join(format!("{}.notesysnote", nb.id));
    assert_eq!(load_notes_archive(&new).unwrap().0.title, "Lecture 4");
    assert!(
        !old.exists()
            && dir
                .path()
                .join("legacy")
                .join(old.file_name().unwrap())
                .exists()
    );
    assert_eq!(
        migrate_legacy_notebooks_in(dir.path()),
        0,
        "nothing left to convert"
    );
}

#[test]
fn incremental_save_persists_text_markups_and_ocr_spans() {
    use crate::model::ink::{OcrSpan, TextMarkup, TextMarkupKind};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inc_markups.notesysnote");
    let (mut nb, a) = note();
    save_notes_archive(&path, &nb, &a).unwrap();

    let known: HashMap<Uuid, Page> = nb.pages.iter().map(|p| (p.id, p.clone())).collect();
    nb.pages[0].text_markups.push(TextMarkup {
        id: Uuid::new_v4(),
        kind: TextMarkupKind::Highlight,
        quads_mm: vec![[10.0, 20.0, 60.0, 26.0]],
        color: RgbaColor::rgb(255, 224, 0),
        opacity: 1.0,
        text_excerpt: "highlighted note".into(),
        note: String::new(),
        author: String::new(),
        created_at: Utc::now(),
        replies: Vec::new(),
        layer_id: None,
        custom_fields: HashMap::new(),
    });
    nb.pages[0].ocr_spans.push(OcrSpan {
        text: "OCR line".into(),
        bounds: crate::model::ink::Aabb::from_rect(5.0, 5.0, 30.0, 8.0),
        confidence: 0.9,
    });
    nb.touch();

    save_notes_archive_incremental_with_pages(&path, &nb, &a.files, Some(&a.files), Some(&known))
        .unwrap();
    let (loaded, _) = load_notes_archive(&path).unwrap();
    assert_eq!(loaded.pages[0].text_markups.len(), 1);
    assert_eq!(loaded.pages[0].ocr_spans.len(), 1);
    assert_eq!(
        loaded.pages[0].text_markups[0].text_excerpt,
        "highlighted note"
    );
}

#[test]
fn multipage_handwritten_notesysnote_is_compact_and_preserves_ink() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dense.notesysnote");
    let mut nb = Notebook::quick_scratchpad(None);
    for p_idx in 0..8 {
        if p_idx > 0 {
            nb.pages.push(Page::new(
                nb.default_size,
                PaperTemplate::RuledNarrow,
                PaperTheme::White,
            ));
        }
        for k in 0..30 {
            let samples: Vec<StrokeSample> = (0..35)
                .map(|i| StrokeSample {
                    x: 15.0 + k as f32 * 4.0 + i as f32 * 0.4,
                    y: 25.0 + (i as f32 * 0.2).sin() * 6.0,
                    pressure: 0.5,
                    tilt_x: 0.0,
                    tilt_y: 0.0,
                    timestamp_ms: (p_idx as u64) * 50_000 + (k as u64) * 400 + (i as u64) * 4,
                    twist: 0.0,
                })
                .collect();
            nb.pages[p_idx].strokes.push(Stroke::new(
                PenTool::FountainPen,
                RgbaColor::rgb(20, 24, 30),
                0.55,
                samples,
            ));
        }
    }
    let size = save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();
    // 8 pages x 30 strokes x 35 samples = 8,400 samples (was ~500+ KB in JSON + 8 PNGs; now well under 65 KB!)
    assert!(
        size < 65_000,
        "dense 8-page .notesysnote should be ultra-compact, got {size} bytes"
    );
    let (loaded, _) = load_notes_archive(&path).unwrap();
    assert_eq!(loaded.pages.len(), 8);
    assert_eq!(loaded.pages[7].strokes.len(), 30);
    assert_eq!(loaded.pages[7].strokes[0].samples.len(), 35);
    assert_eq!(loaded.pages[7].strokes[0].samples[5].pressure, 0.5);
    // Only page 0 stores a cover thumbnail; pages 1..7 omit redundant thumbnails
    let prev = super::super::nsn::NsnPrev::open(&path).unwrap();
    assert!(
        prev.fingerprint(&format!("thumbnails/{}.png", nb.pages[0].id))
            .is_some()
    );
    assert!(
        prev.fingerprint(&format!("thumbnails/{}.png", nb.pages[1].id))
            .is_none()
    );
}

#[test]
fn minimal_legacy_json_deserializes_with_serde_defaults() {
    let m: ArchiveManifest =
        serde_json::from_str(r#"{"format_version":1}"#).expect("minimal manifest");
    assert_eq!(m.format_version, 1);
    assert_eq!(m.workspace, "Personal");

    let p: Page = serde_json::from_str("{}").expect("minimal page");
    assert!(p.width_mm > 0.0 && p.height_mm > 0.0);

    let nb: Notebook = serde_json::from_str(r#"{"title":"Legacy"}"#).expect("minimal notebook");
    assert_eq!(nb.title, "Legacy");
}

#[test]
fn progressive_batched_load_decodes_each_page_once_and_prioritizes_neighbors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("batched.notesysnote");
    let mut nb = Notebook::quick_scratchpad(None);
    for _ in 1..25 {
        nb.pages.push(Page::new(
            nb.default_size,
            PaperTemplate::Blank,
            PaperTheme::White,
        ));
    }
    let target_id = nb.pages[10].id;
    let expected_ids: Vec<Uuid> = nb.pages.iter().map(|p| p.id).collect();
    save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();

    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut first_ids = Vec::new();
    let mut batch_ids = Vec::new();
    load_notebook_progressive_batched_cancellable(
        &path,
        Some(10),
        &cancel,
        |first_nb, _, unhydrated| {
            first_ids.push(first_nb.pages[10].id);
            assert_eq!(unhydrated.len(), 24);
            true
        },
        |batch| {
            for p in batch.pages {
                batch_ids.push(p.id);
            }
            true
        },
    )
    .unwrap();

    assert_eq!(first_ids, vec![target_id]);
    // Target page 10 must NEVER be decoded twice in hydration batches.
    assert!(!batch_ids.contains(&target_id));
    assert_eq!(batch_ids.len(), 24);
    // Immediate neighbors (9 and 11) must be decoded before distant pages (e.g. 0 or 24).
    assert!(batch_ids[..2].contains(&expected_ids[9]));
    assert!(batch_ids[..2].contains(&expected_ids[11]));
}

#[test]
fn archive_validates_paths() {
    assert!(validate_archive_entry_path("../secret.txt").is_err());
    assert!(validate_archive_entry_path("/abs/path").is_err());
    assert!(validate_archive_entry_path("C:\\win\\path").is_err());
    assert!(validate_archive_entry_path("pages/ok.json").is_ok());
}

#[test]
fn endurance_50_rapid_progressive_open_and_cancel_cycles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("endurance.notesysnote");
    let mut nb = Notebook::quick_scratchpad(None);
    for _ in 1..20 {
        nb.pages.push(Page::new(
            nb.default_size,
            PaperTemplate::Blank,
            PaperTheme::White,
        ));
    }
    save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();

    for round in 0..50 {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let res = load_notebook_progressive_batched_cancellable(
            &path,
            Some(round % 20),
            &cancel,
            |_, _, _| {
                // Cancel mid-open on every even cycle.
                if round % 2 == 0 {
                    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    return false;
                }
                true
            },
            |_| true,
        );
        assert!(res.is_ok(), "round {round} failed: {res:?}");
    }
}

#[test]
fn p0_4_authoritative_open_5_100_500_pages_single_pass() {
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    for &count in &[5usize, 100, 500] {
        let path = dir.path().join(format!("nb_{count}.notesysnote"));
        let mut nb = Notebook::quick_scratchpad(None);
        nb.title = format!("Sync {count}");
        for _ in 1..count {
            nb.pages.push(Page::new(
                nb.default_size,
                PaperTemplate::Blank,
                PaperTheme::White,
            ));
        }
        save_notes_archive(&path, &nb, &NotebookAssets::default()).unwrap();

        let before = ARCHIVE_AUTHORITATIVE_OPEN_COUNT.with(|c| c.get());
        let cancel = AtomicBool::new(false);
        let mut stages = Vec::new();
        let (loaded, _assets) =
            open_notebook_authoritative(&path, Some(nb.id), &cancel, |s| stages.push(s)).unwrap();
        let after = ARCHIVE_AUTHORITATIVE_OPEN_COUNT.with(|c| c.get());
        assert_eq!(after - before, 1, "expected single authoritative open pass");
        assert_eq!(loaded.id, nb.id);
        assert_eq!(loaded.title, format!("Sync {count}"));
        assert_eq!(loaded.pages.len(), count);
        assert_eq!(
            stages,
            vec![
                OpenStage::Reading,
                OpenStage::Validating,
                OpenStage::Initializing,
                OpenStage::Ready
            ]
        );
    }
}

#[test]
fn p0_4_authoritative_open_malformed_truncated_unsupported_and_id_mismatch() {
    use std::sync::atomic::AtomicBool;
    let dir = tempfile::tempdir().unwrap();
    let cancel = AtomicBool::new(false);

    // 1. Corrupt bytes
    let corrupt = dir.path().join("corrupt.notesysnote");
    std::fs::write(&corrupt, b"not a valid archive").unwrap();
    let err = open_notebook_authoritative(&corrupt, None, &cancel, |_| {}).unwrap_err();
    assert_eq!(err.code, ArchiveOpenErrorCode::MalformedArchive);

    // 2. Truncated valid archive
    let trunc = dir.path().join("trunc.notesysnote");
    let nb = Notebook::quick_scratchpad(None);
    save_notes_archive(&trunc, &nb, &NotebookAssets::default()).unwrap();
    let raw = std::fs::read(&trunc).unwrap();
    std::fs::write(&trunc, &raw[..raw.len() / 2]).unwrap();
    let err = open_notebook_authoritative(&trunc, None, &cancel, |_| {}).unwrap_err();
    assert_eq!(err.code, ArchiveOpenErrorCode::MalformedArchive);

    // 3. Expected ID mismatch
    let valid = dir.path().join("valid.notesysnote");
    save_notes_archive(&valid, &nb, &NotebookAssets::default()).unwrap();
    let err =
        open_notebook_authoritative(&valid, Some(Uuid::new_v4()), &cancel, |_| {}).unwrap_err();
    assert_eq!(err.code, ArchiveOpenErrorCode::IdMismatch);

    // 4. Unsupported manifest version
    let unsup = dir.path().join("unsup.notesysnote");
    {
        let file = File::create(&unsup).unwrap();
        let mut z = ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file("manifest.json", opts).unwrap();
        let m = format!(
            r#"{{"format_version":99,"id":"{}","page_ids":["{}"]}}"#,
            nb.id, nb.pages[0].id
        );
        std::io::Write::write_all(&mut z, m.as_bytes()).unwrap();
        z.finish().unwrap();
    }
    let err = open_notebook_authoritative(&unsup, None, &cancel, |_| {}).unwrap_err();
    assert_eq!(err.code, ArchiveOpenErrorCode::UnsupportedVersion);

    // 5. Pre-cancelled open
    let cancelled = AtomicBool::new(true);
    let err = open_notebook_authoritative(&valid, Some(nb.id), &cancelled, |_| {}).unwrap_err();
    assert_eq!(err.code, ArchiveOpenErrorCode::Cancelled);
}

#[test]
fn patch_manifest_updates_metadata_without_touching_pages_or_assets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fast_meta.notesysnote");
    let nb = Notebook::quick_scratchpad(None);
    let mut assets = NotebookAssets::default();
    assets.files.insert(
        "source.pdf".to_owned(),
        vec![0x25, 0x50, 0x44, 0x46, 1, 2, 3, 4],
    );
    save_notes_archive(&path, &nb, &assets).unwrap();

    let target_folder = Uuid::new_v4();
    let bytes_written = patch_notes_archive_manifest(&path, |m| {
        m.title = "Patched Title".to_owned();
        m.folder_id = Some(target_folder);
        m.cover = CoverStyle::Burgundy;
        m.kind = DocumentKind::Whiteboard;
    })
    .expect("manifest patch succeeds");
    assert!(bytes_written > 0);

    let (loaded, loaded_assets) = load_notes_archive(&path).expect("reload patched archive");
    assert_eq!(loaded.title, "Patched Title");
    assert_eq!(loaded.folder_id, Some(target_folder));
    assert_eq!(loaded.cover, CoverStyle::Burgundy);
    assert_eq!(loaded.kind, DocumentKind::Whiteboard);
    assert_eq!(loaded.pages.len(), nb.pages.len());
    assert_eq!(
        loaded_assets.files.get("source.pdf").map(|b| b.as_slice()),
        Some(&[0x25, 0x50, 0x44, 0x46, 1, 2, 3, 4][..])
    );
}

#[test]
fn fuzz_corrupt_archives_never_panic() {
    let dir = tempfile::tempdir().unwrap();
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let payloads: [&[u8]; 5] = [
        b"",
        b"PK  ",
        b"not a zip archive at all",
        &[0xFF; 512],
        b"PK                  ",
    ];
    for (idx, bytes) in payloads.iter().enumerate() {
        let p = dir.path().join(format!("fuzz_{idx}.notesysnote"));
        std::fs::write(&p, bytes).unwrap();
        assert!(open_notebook_authoritative(&p, None, &cancel, |_| {}).is_err());
    }
}

#[test]
fn barrel_rotation_is_saved_beside_the_ink_and_survives_resaving() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["t.notesysnote", "t.notes"] {
        let path = dir.path().join(name);
        let (mut nb, a) = note();
        for (i, s) in std::sync::Arc::make_mut(&mut nb.pages[0].strokes[0].samples)
            .iter_mut()
            .enumerate()
        {
            s.twist = 300.0 + i as f32;
        }
        let twists = |nb: &Notebook| -> Vec<f32> {
            nb.pages[0].strokes[0]
                .samples
                .iter()
                .map(|s| s.twist)
                .collect()
        };
        save_notes_archive(&path, &nb, &a).unwrap();
        let (back, _) = load_notes_archive(&path).unwrap();
        assert_eq!(twists(&back), twists(&nb), "{name}");

        // The page is unchanged, so its entries are copied across.
        let known: HashMap<Uuid, Page> = nb.pages.iter().map(|p| (p.id, p.clone())).collect();
        nb.title = "Renamed".into();
        save_notes_archive_incremental_with_pages(
            &path,
            &nb,
            &a.files,
            Some(&a.files),
            Some(&known),
        )
        .unwrap();
        let (back, _) = load_notes_archive(&path).unwrap();
        assert_eq!(twists(&back), twists(&nb), "{name}");
    }
    // A damaged entry costs the rotation and nothing else.
    let path = dir.path().join("t.notesysnote");
    let mut w = super::super::nsn::NsnWriter::new_default(Vec::new()).unwrap();
    let old = super::super::nsn::NsnArchive::parse({
        let (mut nb, a) = note();
        std::sync::Arc::make_mut(&mut nb.pages[0].strokes[0].samples)[0].twist = 90.0;
        save_notes_archive(&path, &nb, &a).unwrap();
        fs::read(&path).unwrap()
    })
    .unwrap();
    let names = old.names().to_vec();
    let twisted = names
        .iter()
        .find(|n| n.ends_with(".twist"))
        .unwrap()
        .clone();
    for n in &names {
        let data = if *n == twisted {
            b"NSTWIST1 nonsense".to_vec()
        } else {
            old.read(n).unwrap()
        };
        w.put(n, &data, true).unwrap();
    }
    fs::write(&path, w.finish().unwrap()).unwrap();
    let (back, _) = load_notes_archive(&path).unwrap();
    assert!(
        back.pages[0].strokes[0]
            .samples
            .iter()
            .all(|s| s.twist == 0.0)
    );
}
