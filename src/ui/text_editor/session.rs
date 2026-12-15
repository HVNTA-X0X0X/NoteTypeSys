//! Font loading, editing session state, undo/redo snapshots, and galley caching.

use super::counts;
use crate::engine::richtext::*;
use egui::epaint::text::FontData;
use egui::epaint::text::FontFamily;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub(super) type FontFiles = [&'static [&'static str]; 4];

pub(super) const CATALOG: &[(u8, &str, FontFiles)] = &[
    (8, "NoteTypeSys Sans", [&[], &[], &[], &[]]),
    (
        9,
        "SF Pro Text",
        [
            &["SF-Pro-Text-Regular.otf"],
            &["SF-Pro-Text-Bold.otf"],
            &["SF-Pro-Text-RegularItalic.otf"],
            &["SF-Pro-Text-BoldItalic.otf"],
        ],
    ),
    (
        10,
        "SF Pro Display",
        [
            &["SF-Pro-Display-Regular.otf"],
            &["SF-Pro-Display-Bold.otf"],
            &["SF-Pro-Display-RegularItalic.otf"],
            &["SF-Pro-Display-BoldItalic.otf"],
        ],
    ),
    (
        2,
        "Calibri",
        [
            &["calibri.ttf", "Carlito-Regular.ttf"],
            &["calibrib.ttf", "Carlito-Bold.ttf"],
            &["calibrii.ttf", "Carlito-Italic.ttf"],
            &["calibriz.ttf", "Carlito-BoldItalic.ttf"],
        ],
    ),
    (
        3,
        "Arial",
        [
            &["arial.ttf", "LiberationSans-Regular.ttf"],
            &["arialbd.ttf", "LiberationSans-Bold.ttf"],
            &["ariali.ttf", "LiberationSans-Italic.ttf"],
            &["arialbi.ttf", "LiberationSans-BoldItalic.ttf"],
        ],
    ),
    (
        4,
        "Times New Roman",
        [
            &["times.ttf", "LiberationSerif-Regular.ttf"],
            &["timesbd.ttf", "LiberationSerif-Bold.ttf"],
            &["timesi.ttf", "LiberationSerif-Italic.ttf"],
            &["timesbi.ttf", "LiberationSerif-BoldItalic.ttf"],
        ],
    ),
    (
        5,
        "Georgia",
        [
            &["georgia.ttf", "DejaVuSerif.ttf"],
            &["georgiab.ttf", "DejaVuSerif-Bold.ttf"],
            &["georgiai.ttf", "DejaVuSerif-Italic.ttf"],
            &["georgiaz.ttf", "DejaVuSerif-BoldItalic.ttf"],
        ],
    ),
    (
        6,
        "Segoe UI",
        [
            &["segoeui.ttf", "DejaVuSans.ttf"],
            &["segoeuib.ttf", "DejaVuSans-Bold.ttf"],
            &["segoeuii.ttf", "DejaVuSans-Oblique.ttf"],
            &["segoeuiz.ttf", "DejaVuSans-BoldOblique.ttf"],
        ],
    ),
    (
        1,
        "Consolas",
        [
            &["consola.ttf", "LiberationMono-Regular.ttf"],
            &["consolab.ttf", "LiberationMono-Bold.ttf"],
            &["consolai.ttf", "LiberationMono-Italic.ttf"],
            &["consolaz.ttf", "LiberationMono-BoldItalic.ttf"],
        ],
    ),
];

pub(super) fn font_dirs() -> Vec<PathBuf> {
    let mut v = crate::ui::theme::sf_dirs();
    if let Ok(w) = std::env::var("WINDIR") {
        v.push(PathBuf::from(w).join("Fonts"));
    }
    v.push(PathBuf::from("C:\\Windows\\Fonts"));
    for d in [
        "/usr/share/fonts/truetype/crosextra",
        "/usr/share/fonts/truetype/liberation",
        "/usr/share/fonts/truetype/dejavu",
        "/usr/share/fonts/TTF",
        "/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
    ] {
        v.push(PathBuf::from(d));
    }
    v
}

#[derive(Default)]
pub struct FontBook {
    pub(super) scanned: bool,
    pub(super) paths: BTreeMap<u8, [Option<PathBuf>; 4]>,
    pub(super) families: BTreeMap<u8, [FontFamily; 4]>,
    /// Fonts registered with egui and safe to lay out with.
    pub(super) loaded: BTreeSet<u8>,
    /// Fonts handed to `set_fonts` this frame; egui applies them from the next frame.
    pub(super) pending: BTreeSet<u8>,
    /// Monotonic generation bumped whenever egui's font definitions are updated or reset.
    pub rev: u64,
}

impl FontBook {
    /// Forget registered fonts (egui's font set was replaced); they are re-registered on demand.
    pub fn reset(&mut self) {
        self.loaded.clear();
        self.pending.clear();
        self.families.clear();
        self.rev = self.rev.wrapping_add(1);
    }

    pub(super) fn scan(&mut self) {
        if self.scanned {
            return;
        }
        self.scanned = true;
        let dirs = font_dirs();
        for (id, _, files) in CATALOG {
            let mut found: [Option<PathBuf>; 4] = Default::default();
            for (v, cands) in files.iter().enumerate() {
                'outer: for name in cands.iter() {
                    for d in &dirs {
                        let p = d.join(name);
                        if p.exists() {
                            found[v] = Some(p);
                            break 'outer;
                        }
                    }
                }
            }
            if found[0].is_some() {
                self.paths.insert(*id, found);
            }
        }
    }

    pub(super) fn available(&self, id: u8) -> bool {
        id == 8 || self.paths.contains_key(&id)
    }

    /// Load any of `wanted` that are not yet registered with egui.
    pub(super) fn ensure(&mut self, ctx: &egui::Context, wanted: &BTreeSet<u8>) {
        self.scan();
        // Fonts submitted on an earlier frame are live now — bump `rev` so GalleyCacheKey refreshes.
        if !self.pending.is_empty() {
            while let Some(id) = self.pending.pop_first() {
                self.loaded.insert(id);
            }
            self.rev = self.rev.wrapping_add(1);
        }
        let missing: Vec<u8> = wanted
            .iter()
            .copied()
            .filter(|i| self.available(*i) && !self.loaded.contains(i))
            .collect();
        if missing.is_empty() {
            return;
        }
        self.pending.extend(missing);
        ctx.request_repaint();
        let all: BTreeSet<u8> = self.loaded.union(&self.pending).copied().collect();
        let mut defs = crate::ui::theme::base_font_definitions();
        let base: Vec<String> = defs
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for id in all {
            if id == 8 {
                // Embedded NoteTypeSys Sans - all variants share the regular master.
                let fams: [FontFamily; 4] =
                    std::array::from_fn(|v| FontFamily::Name(format!("f8_{v}").into()));
                for fam in &fams {
                    defs.families
                        .insert(fam.clone(), vec!["NoteSysSans".to_string()]);
                }
                self.families.entry(id).or_insert(fams);
                continue;
            }
            let Some(files) = self.paths.get(&id) else {
                continue;
            };
            let mut names: [Option<String>; 4] = Default::default();
            for (v, p) in files.iter().enumerate() {
                if let Some(p) = p
                    && let Ok(bytes) = std::fs::read(p)
                {
                    let n = format!("notesys_f{id}_{v}");
                    defs.font_data
                        .insert(n.clone(), Arc::new(FontData::from_owned(bytes)));
                    names[v] = Some(n);
                }
            }
            let mut fams = [
                FontFamily::Proportional,
                FontFamily::Proportional,
                FontFamily::Proportional,
                FontFamily::Proportional,
            ];
            for v in 0..4usize {
                let pick = names[v]
                    .clone()
                    .or_else(|| {
                        if v == 3 {
                            names[1].clone().or(names[2].clone())
                        } else {
                            None
                        }
                    })
                    .or_else(|| names[0].clone());
                if let Some(n) = pick {
                    let mut fam = vec![n];
                    fam.extend(base.iter().cloned());
                    let handle = FontFamily::Name(format!("f{id}_{v}").into());
                    defs.families.insert(handle.clone(), fam);
                    fams[v] = handle;
                }
            }
            self.families.entry(id).or_insert(fams);
        }
        ctx.set_fonts(defs);
        self.rev = self.rev.wrapping_add(1);
    }

    pub(crate) fn is_loaded(&self, id: u8) -> bool {
        self.loaded.contains(&id)
    }

    pub(crate) fn family(&self, id: u8, flags: u8) -> FontFamily {
        if self.loaded.contains(&id)
            && let Some(fams) = self.families.get(&id)
        {
            let v = (flags & BOLD != 0) as usize | (((flags & ITALIC != 0) as usize) << 1);
            fams[v].clone()
        } else if id == 1 {
            FontFamily::Monospace
        } else {
            FontFamily::Proportional
        }
    }

    pub(super) fn name_of(id: u8) -> &'static str {
        CATALOG
            .iter()
            .find(|c| c.0 == id)
            .map(|c| c.1)
            .unwrap_or("Default")
    }
}

// ------------------------------------------------------------------------------------------
// Session state
// ------------------------------------------------------------------------------------------

#[derive(Clone)]
#[allow(dead_code)]
pub(super) struct Snapshot {
    pub(super) text: String,
    pub(super) attrs: Vec<CharStyle>,
    pub(super) cursor: (usize, usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(super) struct GalleyCacheKey {
    pub(super) text_sig: u64,
    pub(super) text_len: usize,
    pub(super) attrs_rev: u64,
    pub(super) wrap_bits: u32,
    pub(super) zoom_bits: u32,
    pub(super) ppp_bits: u32,
    pub(super) font_book_rev: u64,
    pub(super) font_atlas_size: [usize; 2],
    pub(super) meta_align: u8,
    pub(super) meta_paper: u8,
    pub(super) meta_font: u8,
    pub(super) meta_size: u8,
    pub(super) meta_spacing_bits: u32,
    pub(super) find_sig: u64,
    pub(super) cur_match: usize,
    pub(super) dark: bool,
}

#[allow(dead_code)]
pub struct EditorSession {
    pub(super) attrs: Vec<CharStyle>,
    pub(super) attrs_rev: u64,
    pub(super) attrs_dirty: bool,
    pub(super) prev_text: String,
    pub(super) typing: Option<CharStyle>,
    pub(super) sel: (usize, usize),
    pub(super) last_caret: usize,
    pub(super) undo: VecDeque<Snapshot>,
    pub(super) redo: Vec<Snapshot>,
    pub(super) last_snap: Instant,
    pub(super) panel_open: bool,
    pub(super) ribbon_tab: usize,
    pub(super) ribbon_collapsed: bool,
    pub(super) find_open: bool,
    pub(super) replace_open: bool,
    pub(super) find: String,
    pub(super) replace: String,
    pub(super) match_case: bool,
    pub(super) whole_word: bool,
    pub(super) use_regex: bool,
    pub(super) match_idx: usize,
    pub(super) jump: Option<(usize, usize)>,
    pub(super) zoom: f32,
    pub(super) initialised: bool,
    pub(super) cached_find_key: (u64, usize, u64, usize, bool, bool, bool),
    pub(super) cached_find_res: Result<Arc<[(usize, usize)]>, String>,
    pub(super) cached_counts_key: (u64, usize),
    pub(super) cached_counts: Option<(
        crate::engine::styles::Counts,
        usize,
        notesys_text::BaseDirection,
    )>,
    pub(super) cached_galley: RefCell<Option<(GalleyCacheKey, Arc<egui::Galley>)>>,
    pub(super) wc: crate::engine::wordcraft::WordCraftState,
}

pub(super) fn text_sig(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    s.hash(&mut h);
    h.finish()
}

impl EditorSession {
    pub(super) fn find_cached(&mut self, text: &str) -> Result<Arc<[(usize, usize)]>, &str> {
        let sig = text_sig(text);
        let find_hash = text_sig(&self.find);
        let key = (
            sig,
            text.len(),
            find_hash,
            self.find.len(),
            self.match_case,
            self.whole_word,
            self.use_regex,
        );
        if self.cached_find_key != key {
            let opts = FindOpts {
                match_case: self.match_case,
                whole_word: self.whole_word,
                regex: self.use_regex,
            };
            self.cached_find_res = find_matches(text, &self.find, opts).map(Arc::from);
            self.cached_find_key = key;
        }
        self.cached_find_res
            .as_ref()
            .map(Arc::clone)
            .map_err(|e| e.as_str())
    }

    pub(super) fn counts_cached(
        &mut self,
        text: &str,
    ) -> (
        crate::engine::styles::Counts,
        usize,
        notesys_text::BaseDirection,
    ) {
        let key = (text_sig(text), text.len());
        if self.cached_counts_key != key {
            self.cached_counts = None;
            self.cached_counts_key = key;
        }
        *self.cached_counts.get_or_insert_with(|| {
            (
                counts(text),
                notesys_text::grapheme_count(text),
                notesys_text::detect_base_direction(text),
            )
        })
    }

    pub(super) fn new() -> Self {
        Self {
            attrs: Vec::new(),
            attrs_rev: 1,
            attrs_dirty: false,
            prev_text: String::new(),
            typing: None,
            sel: (0, 0),
            last_caret: 0,
            undo: VecDeque::new(),
            redo: Vec::new(),
            last_snap: Instant::now(),
            panel_open: std::env::var("NOTESYS_PANEL").is_ok(),
            ribbon_tab: 1,
            ribbon_collapsed: false,
            find_open: false,
            replace_open: false,
            find: String::new(),
            replace: String::new(),
            match_case: false,
            whole_word: false,
            use_regex: false,
            match_idx: 0,
            jump: None,
            zoom: 1.0,
            initialised: false,
            cached_find_key: (0, 0, 0, 0, false, false, false),
            cached_find_res: Ok(Arc::from([])),
            cached_counts_key: (0, 0),
            cached_counts: None,
            cached_galley: RefCell::new(None),
            wc: crate::engine::wordcraft::WordCraftState::default(),
        }
    }

    /// Encode and flush deferred per-character formatting runs into `nb.flow_attrs` (called before save/export).
    pub fn flush_into_notebook(&mut self, nb: &mut crate::model::document::Notebook) {
        if self.attrs_dirty {
            nb.flow_attrs = encode_runs(&self.attrs);
            self.attrs_dirty = false;
        }
    }

    /// Insert finalized speech-to-text directly into the active Block-Flow paragraph with Undo snapshot!
    pub fn insert_dictated(&mut self, nb: &mut crate::model::document::Notebook, phrase: &str) {
        use crate::engine::wordcraft::DocBlock;
        nb.word_data
            .ensure_blocks_with_attrs(&nb.flow_text, &nb.flow_attrs);
        self.wc.push_block_undo(&nb.word_data.blocks);
        let bi = self
            .wc
            .active_block_idx
            .min(nb.word_data.blocks.len().saturating_sub(1));
        if !matches!(
            nb.word_data.blocks.get(bi),
            Some(DocBlock::Paragraph { .. })
        ) {
            let id = nb.word_data.alloc_id();
            self.wc.active_block_idx = nb.word_data.insert_block_after(
                bi,
                DocBlock::Paragraph {
                    id,
                    text: String::new(),
                    runs: Vec::new(),
                    props: Default::default(),
                },
            );
        }
        let target_bi = self.wc.active_block_idx;
        if let Some(DocBlock::Paragraph { text, runs, .. }) = nb.word_data.blocks.get_mut(target_bi)
        {
            let p_len = char_len(text);
            let mut pa = decode_runs(runs, p_len);
            let pos = self.wc.active_sel.1.min(p_len);
            let needs_space = pos > 0
                && text
                    .chars()
                    .nth(pos - 1)
                    .is_some_and(|c| !c.is_whitespace())
                && !phrase.starts_with([',', '.', '!', '?', ';', ':']);
            let insert = if needs_space {
                format!(" {phrase}")
            } else {
                phrase.to_owned()
            };
            let st = self
                .wc
                .typing_style
                .or_else(|| pa.get(pos.saturating_sub(1)).copied())
                .unwrap_or_default();
            replace_range(text, &mut pa, pos, pos, &insert, st);
            *runs = encode_runs(&pa);
            let new_c = pos + char_len(&insert);
            self.wc.active_sel = (new_c, new_c);
            self.wc.focus_block_req = Some((target_bi, new_c));
        }
        let (ft, fa) = nb.word_data.flatten_blocks_with_attrs();
        nb.flow_text = ft;
        self.attrs = fa;
        nb.flow_attrs = encode_runs(&self.attrs);
        self.prev_text.clone_from(&nb.flow_text);
        self.attrs_rev = self.attrs_rev.wrapping_add(1);
        self.attrs_dirty = false;
        self.cached_counts_key = (0, 0);
        nb.touch();
    }

    pub fn replace_document_range(
        &mut self,
        nb: &mut crate::model::document::Notebook,
        range: std::ops::Range<usize>,
        insert: &str,
    ) {
        let len = char_len(&nb.flow_text);
        if !self.initialised {
            self.attrs = decode_runs(&nb.flow_attrs, len);
            self.initialised = true;
        }
        self.attrs.resize(len, CharStyle::default());
        let style = self.style_at(len);
        self.undo.push_back(Snapshot {
            text: nb.flow_text.clone(),
            attrs: self.attrs.clone(),
            cursor: self.sel,
        });
        while self.undo.len() > 80 {
            let _ = self.undo.pop_front();
        }
        self.redo.clear();
        replace_range(
            &mut nb.flow_text,
            &mut self.attrs,
            range.start,
            range.end,
            insert,
            style,
        );
        let new_pos = range.start + char_len(insert);
        self.last_caret = new_pos;
        self.sel = (new_pos, new_pos);
        self.jump = Some((new_pos, new_pos));
        self.prev_text = nb.flow_text.clone();
        self.attrs_rev = self.attrs_rev.wrapping_add(1);
        self.attrs_dirty = true;
    }

    pub(super) fn style_at(&self, text_len: usize) -> CharStyle {
        if let Some(t) = self.typing {
            return t;
        }
        let (a, b) = self.sel;
        let idx = if a != b {
            a.min(b)
        } else if a > 0 {
            a - 1
        } else {
            0
        };
        self.attrs
            .get(idx.min(text_len.saturating_sub(1)))
            .copied()
            .unwrap_or_default()
    }
}
