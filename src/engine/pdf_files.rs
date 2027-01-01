//! Whole PDF files: putting pages of several files together, taking a file apart, removing what a
//! file says about its author, and telling what is in it. The files themselves are only read; every
//! result is a new file.

use std::sync::Arc;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use rustc_hash::{FxHashMap, FxHashSet};

#[path = "pdf_files/extras.rs"]
mod extras;
pub use extras::*;

/// An opened PDF.
pub struct Source {
    pub name: String,
    pub bytes: Vec<u8>,
    pub(super) doc: Document,
    pub(super) pages: Vec<ObjectId>,
}

/// One page of the result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub file: usize,
    pub page: usize,
    /// Quarter turns to the right.
    pub turns: u8,
}

/// Most that one stream of a file may unpack to.
const MAX_STREAM: usize = 256 << 20;
const FAR_LARGER: &str = crate::model::import_safety::FAR_LARGER;

/// What is in a stream, if that is not unreasonably much.
pub(super) fn unpack(stream: &Stream) -> Result<Vec<u8>, String> {
    unpack_within(stream, MAX_STREAM)
}

pub(super) fn unpack_within(stream: &Stream, most: usize) -> Result<Vec<u8>, String> {
    use lopdf::DecompressError::MemoryLimitExceeded;
    let raw = stream.get_plain_content_with_limit(most);
    raw.map_err(|e| match e {
        lopdf::Error::Decompress(MemoryLimitExceeded { .. }) => FAR_LARGER.to_owned(),
        e => e.to_string(),
    })
}

type Names = FxHashMap<Vec<u8>, Object>;

pub(super) fn follow<'a>(doc: &'a Document, mut o: &'a Object) -> &'a Object {
    for _ in 0..32 {
        match o {
            Object::Reference(id) => match doc.objects.get(id) {
                Some(next) => o = next,
                None => return &Object::Null,
            },
            _ => break,
        }
    }
    o
}

pub(super) fn entry<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    match d.get(key).map(|o| follow(doc, o)) {
        Ok(Object::Null) | Err(_) => None,
        Ok(o) => Some(o),
    }
}

pub(super) fn sub<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> Option<&'a Dictionary> {
    entry(doc, d, key)?.as_dict().ok()
}

pub(super) fn list<'a>(doc: &'a Document, d: &'a Dictionary, key: &[u8]) -> &'a [Object] {
    let array = entry(doc, d, key).and_then(|o| o.as_array().ok());
    array.map_or(&[], Vec::as_slice)
}

pub(super) fn text(o: &Object) -> String {
    let Ok(raw) = o.as_str() else {
        return String::new();
    };
    match raw {
        [0xfe, 0xff, rest @ ..] => {
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes(*c))
                .collect();
            String::from_utf16_lossy(&units)
        }
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => raw.iter().map(|&b| b as char).collect(),
    }
}

pub(super) fn pdf_text(s: &str) -> Object {
    if s.is_ascii() {
        return Object::string_literal(s);
    }
    let mut raw = vec![0xfe, 0xff];
    raw.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
    Object::String(raw, lopdf::StringFormat::Hexadecimal)
}

fn note_missing(o: &Object, doc: &Document, out: &mut FxHashSet<ObjectId>) {
    match o {
        Object::Reference(id) if !doc.objects.contains_key(id) => {
            out.insert(*id);
        }
        Object::Array(a) => a.iter().for_each(|o| note_missing(o, doc, out)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| note_missing(o, doc, out)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| note_missing(o, doc, out)),
        _ => {}
    }
}

/// Reads the parts that could not be read because they state a wrong length, which many programs
/// write. False if something that the file uses stays unreadable: it would vanish from a copy.
pub(crate) fn mend_doc(doc: &mut Document, bytes: &[u8]) -> bool {
    mend(doc, bytes)
}

fn mend(doc: &mut Document, bytes: &[u8]) -> bool {
    let mut missing = FxHashSet::default();
    doc.objects
        .values()
        .for_each(|o| note_missing(o, doc, &mut missing));
    // A stream whose length is wrong was read as nothing but its dictionary.
    let cut = |o: &Object| matches!(o, Object::Dictionary(d) if d.has(b"Length"));
    let cut: Vec<ObjectId> = doc
        .objects
        .iter()
        .filter(|o| cut(o.1))
        .map(|o| *o.0)
        .collect();
    for id in missing.iter().chain(&cut) {
        // A reference to a part that the file does not list is allowed, and means nothing.
        let at = match doc.reference_table.entries.get(&id.0) {
            Some(lopdf::xref::XrefEntry::Normal { offset, generation }) if *generation == id.1 => {
                *offset as usize
            }
            Some(lopdf::xref::XrefEntry::Compressed { .. }) if missing.contains(id) => {
                return false;
            }
            _ => continue,
        };
        let part = bytes.get(at..).unwrap_or_default();
        if !missing.contains(id) && !is_stream(part) {
            continue;
        }
        let Some(part) = read_part(part, *id).filter(|_| !doc.is_encrypted()) else {
            return false;
        };
        doc.objects.insert(*id, part);
    }
    true
}

/// Attempt bounded recovery of a damaged PDF (trailing garbage after `%%EOF`,
/// broken/missing xref table, or truncated tail) by rebuilding a minimal xref.
pub(crate) fn salvage_damaged_pdf(bytes: &[u8]) -> Result<Document, String> {
    const MAX_SALVAGE_BYTES: usize = 256 << 20;
    const MAX_SALVAGE_OBJECTS: usize = 100_000;
    if bytes.is_empty() || bytes.len() > MAX_SALVAGE_BYTES {
        return Err("PDF is empty or exceeds recovery limit".into());
    }
    // 1. Trim trailing garbage after the last `%%EOF` marker.
    if let Some(eof_pos) = bytes.windows(5).rposition(|w| w == b"%%EOF") {
        let trimmed = &bytes[..eof_pos + 5];
        if trimmed.len() < bytes.len()
            && let Ok(doc) = Document::load_mem(trimmed)
        {
            return Ok(doc);
        }
    }
    // 2. Scan top-level `N G obj` definitions and synthesize a clean xref + trailer.
    let mut found: Vec<(u32, u16, usize)> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() && found.len() < MAX_SALVAGE_OBJECTS {
        if bytes[i].is_ascii_digit() {
            let at_line_start = i == 0 || matches!(bytes[i - 1], b'\n' | b'\r' | b' ' | b'\t');
            if at_line_start {
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    j += 1;
                }
                let num_bytes = &bytes[i..j];
                if j > i
                    && j < bytes.len()
                    && (bytes[j] == b' ' || bytes[j] == b'\t')
                    && let Ok(obj_num) = std::str::from_utf8(num_bytes)
                        .ok()
                        .unwrap_or("")
                        .parse::<u32>()
                    && obj_num > 0
                {
                    let mut k = j;
                    while k < bytes.len() && matches!(bytes[k], b' ' | b'\t') {
                        k += 1;
                    }
                    let gen_start = k;
                    while k < bytes.len() && bytes[k].is_ascii_digit() {
                        k += 1;
                    }
                    if k > gen_start
                        && k < bytes.len()
                        && matches!(bytes[k], b' ' | b'\t')
                        && let Ok(gen_num) = std::str::from_utf8(&bytes[gen_start..k])
                            .ok()
                            .unwrap_or("")
                            .parse::<u16>()
                    {
                        while k < bytes.len() && matches!(bytes[k], b' ' | b'\t') {
                            k += 1;
                        }
                        if bytes[k..].starts_with(b"obj") {
                            let after_obj = k + 3;
                            let delim_ok = after_obj == bytes.len()
                                || matches!(
                                    bytes[after_obj],
                                    b'\n' | b'\r' | b' ' | b'\t' | b'<' | b'[' | b'(' | b'/'
                                );
                            if delim_ok {
                                found.push((obj_num, gen_num, i));
                                if let Some(rel_end) = find(&bytes[after_obj..], b"endobj") {
                                    i = after_obj + rel_end + 6;
                                    continue;
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    if found.is_empty() {
        return Err("No recoverable PDF objects found".into());
    }
    // Keep the last occurrence of each object number (incremental updates override earlier ones).
    let mut latest: std::collections::BTreeMap<u32, (u16, usize)> =
        std::collections::BTreeMap::new();
    let mut max_num = 0u32;
    for (num, generation, offset) in found {
        latest.insert(num, (generation, offset));
        max_num = max_num.max(num);
    }
    if max_num == 0 || max_num > MAX_SALVAGE_OBJECTS as u32 * 4 {
        return Err("Recovered PDF object table is invalid".into());
    }
    // Locate `/Type /Catalog` (and optional `/Type /Info`) by inspecting object headers.
    let mut root_ref: Option<(u32, u16)> = None;
    let mut info_ref: Option<(u32, u16)> = None;
    let offsets: Vec<(u32, u16, usize)> = latest.iter().map(|(&n, &(g, o))| (n, g, o)).collect();
    for &(num, generation, offset) in &offsets {
        let slice = &bytes[offset..];
        let end = find(slice, b"endobj").map_or(slice.len().min(4096), |p| p.min(4096));
        let head = &slice[..end];
        if root_ref.is_none()
            && head.windows(8).any(|w| w == b"/Catalog")
            && head.windows(5).any(|w| w == b"/Type")
        {
            root_ref = Some((num, generation));
        }
        if info_ref.is_none()
            && head.windows(6).any(|w| w == b"/Title")
            && !head.windows(8).any(|w| w == b"/Catalog")
            && !head.windows(5).any(|w| w == b"/Page")
        {
            info_ref = Some((num, generation));
        }
    }
    let Some((root_num, root_gen)) = root_ref else {
        return Err("Recovered PDF has no Catalog".into());
    };
    let cut_at = find(bytes, b"\nxref")
        .or_else(|| find(bytes, b"\rxref"))
        .or_else(|| find(bytes, b"trailer"))
        .unwrap_or(bytes.len());
    let mut rebuilt = bytes[..cut_at].to_vec();
    if !rebuilt.ends_with(b"\n") {
        rebuilt.push(b'\n');
    }
    let xref_offset = rebuilt.len();
    rebuilt.extend_from_slice(format!("xref\n0 {}\n", max_num + 1).as_bytes());
    rebuilt.extend_from_slice(b"0000000000 65535 f \n");
    for num in 1..=max_num {
        if let Some(&(generation, off)) = latest.get(&num) {
            rebuilt.extend_from_slice(format!("{off:010} {generation:05} n \n").as_bytes());
        } else {
            rebuilt.extend_from_slice(b"0000000000 65535 f \n");
        }
    }
    rebuilt.extend_from_slice(
        format!(
            "trailer\n<</Size {} /Root {root_num} {root_gen} R",
            max_num + 1
        )
        .as_bytes(),
    );
    if let Some((inum, igen)) = info_ref {
        rebuilt.extend_from_slice(format!(" /Info {inum} {igen} R").as_bytes());
    }
    rebuilt.extend_from_slice(format!(">>\nstartxref\n{xref_offset}\n%%EOF\n").as_bytes());

    let doc =
        Document::load_mem(&rebuilt).map_err(|_| "Could not recover damaged PDF".to_owned())?;
    if doc.page_iter().next().is_none() {
        return Err("Recovered PDF has no readable pages".into());
    }
    Ok(doc)
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|w| w == what)
}

fn is_stream(part: &[u8]) -> bool {
    let end = find(part, b"endobj").unwrap_or(part.len());
    find(&part[..end], b"stream").is_some_and(|at| part[..at].trim_ascii_end().ends_with(b">>"))
}

/// A stream whose length is measured instead of believed.
fn read_part(bytes: &[u8], id: ObjectId) -> Option<Object> {
    let bytes = bytes.trim_ascii_start();
    let head = format!("{} {} obj", id.0, id.1);
    let body = bytes.strip_prefix(head.as_bytes())?;
    let start = find(body, b"stream")?;
    let dict = body[..start].trim_ascii().strip_suffix(b">>")?;
    let content = &body[start + 6..];
    let content = content.strip_prefix(b"\r").unwrap_or(content);
    let content = content.strip_prefix(b"\n").unwrap_or(content);
    let content = &content[..find(content, b"endstream")?];

    // The right length goes last, and the last one counts.
    let mut file = b"%PDF-1.4\n1 0 obj".to_vec();
    file.extend_from_slice(dict);
    file.extend_from_slice(format!("/Length {}>>stream\n", content.len()).as_bytes());
    file.extend_from_slice(content);
    let end = b"\nendstream\nendobj\n2 0 obj<</Type/Catalog>>endobj\n";
    let second = file.len() + end.len() - b"2 0 obj<</Type/Catalog>>endobj\n".len();
    file.extend_from_slice(end);
    let table = file.len();
    let rows = format!(
        "xref\n0 3\n0000000000 65535 f \n{:010} 00000 n \n{second:010} 00000 n \n\
         trailer<</Size 3/Root 2 0 R>>\nstartxref\n{table}\n%%EOF",
        9
    );
    file.extend_from_slice(rows.as_bytes());
    Document::load_mem(&file).ok()?.objects.remove(&(1, 0))
}

/// How [`Source::open`] ends what it says of a file that needs its password.
pub const LOCKED: &str = "is protected with a password";

impl Source {
    pub fn open(name: &str, bytes: Vec<u8>) -> Result<Self, String> {
        let mut doc = Document::load_mem(&bytes)
            .or_else(|_| salvage_damaged_pdf(&bytes))
            .map_err(|_| format!("“{name}” is not a readable PDF"))?;
        if doc.is_encrypted() && doc.decrypt("").is_err() {
            return Err(format!("“{name}” {LOCKED}"));
        }
        Self::of(name, doc, bytes)
    }

    /// A file with a password. A wrong one gives the same answer as none.
    pub fn open_locked(name: &str, bytes: Vec<u8>, password: &str) -> Result<Self, String> {
        let options = lopdf::LoadOptions::with_password(password);
        let doc = Document::load_mem_with_options(&bytes, options)
            .map_err(|_| format!("“{name}” {LOCKED}"))?;
        Self::of(name, doc, bytes)
    }

    fn of(name: &str, mut doc: Document, bytes: Vec<u8>) -> Result<Self, String> {
        if !mend(&mut doc, &bytes) {
            return Err(format!(
                "A part of “{name}” is damaged, and it would be missing in a copy"
            ));
        }
        let pages: Vec<ObjectId> = doc.page_iter().collect();
        if pages.is_empty() {
            return Err(format!("“{name}” has no pages"));
        }
        Ok(Self {
            name: name.to_owned(),
            bytes,
            doc,
            pages,
        })
    }

    /// The file to be changed, without its old protection.
    pub(super) fn copy(&self) -> Document {
        let mut doc = self.doc.clone();
        doc.trailer.remove(b"Encrypt");
        doc
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// A page with everything written on it that it otherwise takes from the nodes above it.
    fn page(&self, id: ObjectId) -> Dictionary {
        let mut page = self.doc.get_dictionary(id).cloned().unwrap_or_default();
        let mut above = page.get(b"Parent").and_then(Object::as_reference).ok();
        for _ in 0..64 {
            let Some(node) = above.and_then(|id| self.doc.get_dictionary(id).ok()) else {
                break;
            };
            for key in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
                if let (false, Ok(o)) = (page.has(key), node.get(key)) {
                    page.set(key, o.clone());
                }
            }
            above = node.get(b"Parent").and_then(Object::as_reference).ok();
        }
        page
    }

    fn catalog(&self) -> Dictionary {
        self.doc.catalog().cloned().unwrap_or_default()
    }

    /// Where the named places of the file are.
    fn places(&self) -> Names {
        fn walk(
            doc: &Document,
            node: &Dictionary,
            out: &mut Names,
            seen: &mut FxHashSet<ObjectId>,
            depth: u8,
        ) {
            if let (pairs, []) = list(doc, node, b"Names").as_chunks::<2>() {
                for [name, place] in pairs {
                    if let Ok(name) = follow(doc, name).as_str() {
                        out.insert(name.to_vec(), place.clone());
                    }
                }
            }
            for kid in list(doc, node, b"Kids") {
                // A damaged tree can lead back to itself.
                if kid.as_reference().is_ok_and(|id| !seen.insert(id)) {
                    continue;
                }
                if let (true, Ok(kid)) = (depth < 32, follow(doc, kid).as_dict()) {
                    walk(doc, kid, out, seen, depth + 1);
                }
            }
        }
        let mut out = Names::default();
        let catalog = self.catalog();
        if let Some(old) = sub(&self.doc, &catalog, b"Dests") {
            out.extend(old.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        let tree = sub(&self.doc, &catalog, b"Names").and_then(|n| sub(&self.doc, n, b"Dests"));
        if let Some(tree) = tree {
            walk(&self.doc, tree, &mut out, &mut FxHashSet::default(), 0);
        }
        // A place is an array, or a dictionary with one under D.
        for place in out.values_mut() {
            let there = follow(&self.doc, place);
            let inner = there.as_dict().ok().and_then(|d| entry(&self.doc, d, b"D"));
            *place = inner.unwrap_or(there).clone();
        }
        out.retain(|_, place| place.as_array().is_ok());
        out
    }
}

/// Copies what the chosen pages need from one file into the result.
struct Copier<'a> {
    from: &'a Source,
    places: Names,
    /// Every page and page node of the source; those that were not chosen are not followed.
    tree: FxHashSet<ObjectId>,
    /// The fields and field parts that show on a chosen page.
    shown: FxHashSet<ObjectId>,
    new_ids: FxHashMap<ObjectId, ObjectId>,
    queue: Vec<ObjectId>,
}

impl<'a> Copier<'a> {
    fn new(from: &'a Source, chosen: &[ObjectId]) -> Self {
        let mut tree: FxHashSet<ObjectId> = from.pages.iter().copied().collect();
        for (id, o) in &from.doc.objects {
            let kind = o.as_dict().ok().and_then(|d| d.get(b"Type").ok());
            if kind.is_some_and(|k| matches!(k.as_name(), Ok(b"Pages" | b"Catalog"))) {
                tree.insert(*id);
            }
        }
        let mut shown = FxHashSet::default();
        for id in chosen {
            let Ok(page) = from.doc.get_dictionary(*id) else {
                continue;
            };
            for note in list(&from.doc, page, b"Annots") {
                let mut at = note.as_reference().ok();
                // The field a part belongs to is needed too.
                while let Some(id) = at.filter(|id| shown.insert(*id)) {
                    let d = from.doc.get_dictionary(id).ok();
                    at = d.and_then(|d| d.get(b"Parent").and_then(Object::as_reference).ok());
                }
            }
        }
        Self {
            places: from.places(),
            from,
            tree,
            shown,
            new_ids: FxHashMap::default(),
            queue: Vec::new(),
        }
    }

    fn id(&mut self, out: &mut Document, old: ObjectId) -> Option<ObjectId> {
        if let Some(new) = self.new_ids.get(&old) {
            return Some(*new);
        }
        if self.tree.contains(&old) || !self.from.doc.objects.contains_key(&old) {
            return None;
        }
        let new = out.new_object_id();
        self.new_ids.insert(old, new);
        self.queue.push(old);
        Some(new)
    }

    fn adapt(&mut self, out: &mut Document, o: &mut Object) {
        match o {
            Object::Reference(id) => match self.id(out, *id) {
                Some(new) => *id = new,
                None => *o = Object::Null,
            },
            Object::Array(a) => a.iter_mut().for_each(|o| self.adapt(out, o)),
            Object::Dictionary(d) => self.adapt_all(out, d),
            Object::Stream(s) => self.adapt_all(out, &mut s.dict),
            _ => {}
        }
    }

    fn adapt_all(&mut self, out: &mut Document, d: &mut Dictionary) {
        let jump = matches!(d.get(b"S").and_then(Object::as_name), Ok(b"GoTo"));
        for key in [&b"Dest"[..], b"D"] {
            let name = match d.get(key).map(|o| follow(&self.from.doc, o)) {
                Ok(Object::Name(n) | Object::String(n, _)) if key == b"Dest" || jump => n,
                _ => continue,
            };
            if let Some(place) = self.places.get(name) {
                let place = place.clone();
                d.set(key, place);
            }
        }
        if d.has(b"Kids") && (d.has(b"T") || d.has(b"FT")) {
            let kids = list(&self.from.doc, d, b"Kids").iter();
            let kids = kids.filter(|k| k.as_reference().is_ok_and(|k| self.shown.contains(&k)));
            let kids: Vec<Object> = kids.cloned().collect();
            d.set("Kids", kids);
        }
        for (_, o) in d.iter_mut() {
            self.adapt(out, o);
        }
    }

    fn finish(&mut self, out: &mut Document) {
        while let Some(old) = self.queue.pop() {
            let mut o = self.from.doc.objects[&old].clone();
            self.adapt(out, &mut o);
            out.objects.insert(self.new_ids[&old], o);
        }
    }
}

/// Puts the chosen pages together. With `marks`, every file gets a bookmark above its own.
pub fn assemble(files: &[Arc<Source>], picks: &[Pick], marks: bool) -> Result<Vec<u8>, String> {
    if picks.is_empty() {
        return Err("There are no pages to save".into());
    }
    let version = files.iter().map(|f| f.doc.version.as_str()).max();
    let mut out = Document::with_version(version.unwrap_or("1.7").max("1.5"));
    let root = out.new_object_id();
    let mut kids: Vec<Object> = vec![Object::Null; picks.len()];
    let mut catalog = dictionary! { "Type" => "Catalog" };
    let mut form = Dictionary::new();
    let mut fields: Vec<Object> = Vec::new();
    let mut field_names: FxHashSet<String> = FxHashSet::default();
    let (mut layers, mut hidden) = (Vec::new(), Vec::new());
    let mut outline: Vec<ObjectId> = Vec::new();

    for (f, file) in files.iter().enumerate() {
        let mine = || picks.iter().enumerate().filter(move |(_, p)| p.file == f);
        let page_id = |p: &Pick| file.pages.get(p.page).copied();
        let chosen: Vec<ObjectId> = mine().filter_map(|(_, p)| page_id(p)).collect();
        if chosen.len() != mine().count() {
            return Err(format!("“{}” does not have that many pages", file.name));
        }
        let Some(&first) = chosen.first() else {
            continue;
        };
        let mut copy = Copier::new(file, &chosen);
        let mut new_pages = Vec::with_capacity(chosen.len());
        for id in &chosen {
            let new = out.new_object_id();
            // Links go to the first copy of a page.
            copy.new_ids.entry(*id).or_insert(new);
            new_pages.push(new);
        }
        for ((slot, pick), (old, new)) in mine().zip(chosen.iter().zip(&new_pages)) {
            let mut page = file.page(*old);
            for key in [&b"Parent"[..], b"StructParents", b"B"] {
                page.remove(key);
            }
            copy.adapt_all(&mut out, &mut page);
            page.set("Parent", root);
            let turned = page.get(b"Rotate").and_then(Object::as_i64).unwrap_or(0);
            let turned = (turned + 90 * i64::from(pick.turns)).rem_euclid(360);
            page.set("Rotate", turned);
            out.objects.insert(*new, page.into());
            kids[slot] = (*new).into();
        }
        copy.finish(&mut out);

        let source = file.catalog();
        if let Some(old) = sub(&file.doc, &source, b"AcroForm") {
            for (key, value) in old {
                if !matches!(&key[..], b"Fields" | b"XFA" | b"CO" | b"SigFlags") && !form.has(key) {
                    let mut value = value.clone();
                    copy.adapt(&mut out, &mut value);
                    form.set(key.clone(), value);
                }
            }
            for field in list(&file.doc, old, b"Fields") {
                let id = field.as_reference().ok();
                let new = id.filter(|id| copy.shown.contains(id));
                let Some(new) = new.and_then(|id| copy.id(&mut out, id)) else {
                    continue;
                };
                copy.finish(&mut out);
                if let Ok(d) = out.get_dictionary_mut(new) {
                    let name = d.get(b"T").map(text).unwrap_or_default();
                    // Fields with the same name in two files would be one field in the result.
                    let mut free = name.clone();
                    let mut n = 1;
                    while !field_names.insert(free.clone()) {
                        n += 1;
                        free = format!("{name} {n}");
                    }
                    if free != name {
                        d.set("T", pdf_text(&free));
                    }
                }
                fields.push(new.into());
            }
        }
        if let Some(old) = sub(&file.doc, &source, b"OCProperties") {
            let mut known = |o: &Object| {
                let id = o.as_reference().ok()?;
                copy.new_ids.get(&id).map(|new| Object::from(*new))
            };
            layers.extend(list(&file.doc, old, b"OCGs").iter().filter_map(&mut known));
            if let Some(d) = sub(&file.doc, old, b"D") {
                if matches!(d.get(b"BaseState").and_then(Object::as_name), Ok(b"OFF")) {
                    let on: Vec<_> = list(&file.doc, d, b"ON").iter().collect();
                    let all = list(&file.doc, old, b"OCGs").iter();
                    hidden.extend(all.filter(|o| !on.contains(o)).filter_map(&mut known));
                } else {
                    hidden.extend(list(&file.doc, d, b"OFF").iter().filter_map(&mut known));
                }
            }
        }
        if !catalog.has(b"Lang")
            && let Some(lang) = entry(&file.doc, &source, b"Lang")
        {
            catalog.set("Lang", lang.clone());
        }

        // Bookmarks that lead to pages in the result.
        let own = sub(&file.doc, &source, b"Outlines")
            .and_then(|o| o.get(b"First").and_then(Object::as_reference).ok());
        let mut items = own.map_or_else(Vec::new, |id| {
            bookmarks(&mut out, &mut copy, id, &mut FxHashSet::default(), 0)
        });
        copy.finish(&mut out);
        if marks {
            let place = vec![copy.new_ids[&first].into(), "Fit".into()];
            let mark = out.add_object(dictionary! {
                "Title" => pdf_text(file.name.trim_end_matches(".pdf")), "Dest" => place,
            });
            link(&mut out, mark, &items);
            items = vec![mark];
        }
        outline.extend(items);
    }

    let count = kids.len() as i64;
    let node = dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count };
    out.objects.insert(root, node.into());
    catalog.set("Pages", root);
    if !fields.is_empty() {
        form.set("Fields", fields);
        catalog.set("AcroForm", form);
    }
    if !layers.is_empty() {
        let view = dictionary! { "Order" => layers.clone(), "OFF" => hidden };
        catalog.set(
            "OCProperties",
            dictionary! { "OCGs" => layers, "D" => view },
        );
    }
    if !outline.is_empty() {
        let id = out.add_object(dictionary! { "Type" => "Outlines" });
        link(&mut out, id, &outline);
        catalog.set("Outlines", id);
    }
    let catalog = out.add_object(catalog);
    out.trailer.set("Root", catalog);
    save(&mut out)
}

/// Copies a row of bookmarks and those under them. One that leads nowhere is kept for its kids only.
/// `seen` has those of the whole file, because a damaged list can lead back into itself.
fn bookmarks(
    out: &mut Document,
    copy: &mut Copier<'_>,
    first: ObjectId,
    seen: &mut FxHashSet<ObjectId>,
    depth: u8,
) -> Vec<ObjectId> {
    let mut kept = Vec::new();
    let mut at = Some(first);
    while let Some(id) = at.filter(|id| depth < 24 && seen.insert(*id)) {
        let Ok(old) = copy.from.doc.get_dictionary(id) else {
            break;
        };
        at = old.get(b"Next").and_then(Object::as_reference).ok();
        let below = old.get(b"First").and_then(Object::as_reference).ok();
        let kids = below.map_or_else(Vec::new, |id| bookmarks(out, copy, id, seen, depth + 1));
        let mut new = Dictionary::new();
        for key in [&b"Title"[..], b"Dest", b"A", b"C", b"F"] {
            if let Some(o) = entry(&copy.from.doc, old, key) {
                new.set(key, o.clone());
            }
        }
        copy.adapt_all(out, &mut new);
        let place = |d: &Dictionary, key: &[u8]| {
            let to = d.get(key).and_then(Object::as_array).ok()?;
            Some(to.first().is_some_and(|p| *p != Object::Null))
        };
        let action = new.get(b"A").and_then(Object::as_dict).ok();
        let leads = place(&new, b"Dest")
            .or_else(|| action.and_then(|a| place(a, b"D")))
            .unwrap_or_else(|| action.is_some_and(|a| a.has(b"URI")));
        if leads || !kids.is_empty() {
            if !leads {
                new.remove(b"Dest");
                new.remove(b"A");
            }
            let id = out.add_object(new);
            link(out, id, &kids);
            kept.push(id);
        }
    }
    kept
}

/// Hangs `kids` under `parent`, closed, so that a long file starts with a short list.
fn link(out: &mut Document, parent: ObjectId, kids: &[ObjectId]) {
    let (Some(first), Some(last)) = (kids.first(), kids.last()) else {
        return;
    };
    let top = out.get_dictionary(parent).is_ok_and(|d| d.has(b"Type"));
    if let Ok(d) = out.get_dictionary_mut(parent) {
        d.set("First", *first);
        d.set("Last", *last);
        let n = kids.len() as i64;
        d.set("Count", if top { n } else { -n });
    }
    for (i, id) in kids.iter().enumerate() {
        if let Ok(d) = out.get_dictionary_mut(*id) {
            d.set("Parent", parent);
            if i > 0 {
                d.set("Prev", kids[i - 1]);
            }
            if let Some(next) = kids.get(i + 1) {
                d.set("Next", *next);
            }
        }
    }
}

pub(super) fn save(doc: &mut Document) -> Result<Vec<u8>, String> {
    // Some programs write plain text where others mark a file as binary, and `lopdf` reads that but
    // refuses to write it.
    doc.binary_mark = vec![0xBB, 0xAD, 0xC0, 0xDE];
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// The pages of each part when `count` pages are cut as `plan` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cut {
    /// Parts of this many pages.
    Every(usize),
    /// Like `1-3, 4-9`: one part for each.
    Ranges(String),
}

pub fn cut(count: usize, plan: &Cut) -> Vec<Vec<usize>> {
    match plan {
        Cut::Every(n) => {
            let all: Vec<usize> = (0..count).collect();
            all.chunks((*n).max(1)).map(<[usize]>::to_vec).collect()
        }
        Cut::Ranges(text) => {
            let parts = text.split([',', ';']);
            let parts = parts.map(|p| super::pdf_crop::parse_page_range(p, count));
            parts.filter(|p| !p.is_empty()).collect()
        }
    }
}

/// The parts of `file` with a name for each.
pub fn split(file: &Arc<Source>, plan: &Cut) -> Result<Vec<(String, Vec<u8>)>, String> {
    let stem = file.name.trim_end_matches(".pdf");
    let one = std::slice::from_ref(file);
    let make = |pages: Vec<usize>| {
        let (a, b) = (pages[0] + 1, pages[pages.len() - 1] + 1);
        let name = if a == b {
            format!("{stem} - page {a}.pdf")
        } else {
            format!("{stem} - pages {a}-{b}.pdf")
        };
        let pick = |page| Pick {
            file: 0,
            page,
            turns: 0,
        };
        let picks: Vec<Pick> = pages.into_iter().map(pick).collect();
        assemble(one, &picks, false).map(|bytes| (name, bytes))
    };
    cut(file.page_count(), plan).into_iter().map(make).collect()
}

/// Removes camera data, comments and previews from a JPEG. The picture itself is not touched.
fn clean_jpeg(jpeg: &[u8]) -> Option<Vec<u8>> {
    let mut out = jpeg.get(..2).filter(|s| *s == [0xff, 0xd8])?.to_vec();
    let mut at = 2;
    loop {
        let head = jpeg.get(at..at + 4)?;
        if head[0] != 0xff {
            return None;
        }
        if head[1] == 0xda {
            out.extend(&jpeg[at..]);
            return (out.len() < jpeg.len()).then_some(out);
        }
        let end = at + 2 + usize::from(u16::from_be_bytes([head[2], head[3]]));
        let part = jpeg.get(at..end)?;
        // APP1 holds Exif and XMP, APP13 is Photoshop's, FE a comment. Colour profiles stay.
        if !matches!(head[1], 0xe1 | 0xed | 0xfe) {
            out.extend(part);
        }
        at = end;
    }
}

/// The file without what it says about its author, programs and history, and what was taken out.
pub fn clean(file: &Source) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut doc = file.doc.clone();
    let mut gone = Vec::new();
    if doc.trailer.remove(b"Info").is_some() {
        gone.push("Title, author, program and dates".to_owned());
    }
    doc.trailer.remove(b"ID");
    let notes: FxHashSet<ObjectId> = (file.pages.iter())
        .filter_map(|id| file.doc.get_dictionary(*id).ok())
        .flat_map(|page| list(&file.doc, page, b"Annots"))
        .filter_map(|o| o.as_reference().ok())
        .collect();
    let (mut xmp, mut history, mut photos, mut authors) = (0, 0, 0, 0);
    for (id, o) in &mut doc.objects {
        let is_photo =
            |d: &Dictionary| matches!(d.get(b"Filter").and_then(Object::as_name), Ok(b"DCTDecode"));
        let d = match o {
            Object::Stream(s) => {
                if is_photo(&s.dict)
                    && let Some(cleaned) = clean_jpeg(&s.content)
                {
                    s.set_content(cleaned);
                    photos += 1;
                }
                &mut s.dict
            }
            Object::Dictionary(d) => d,
            _ => continue,
        };
        xmp += usize::from(d.remove(b"Metadata").is_some());
        for key in [&b"PieceInfo"[..], b"LastModified", b"Thumb"] {
            history += usize::from(d.remove(key).is_some());
        }
        // T is the author of a note, but the name of a form field.
        let form_part = d.has(b"FT") || d.has(b"Parent");
        if notes.contains(id) && !form_part {
            authors += usize::from(d.remove(b"T").is_some());
            for key in [&b"M"[..], b"CreationDate", b"NM"] {
                d.remove(key);
            }
        }
    }
    doc.prune_objects();
    if xmp > 0 {
        gone.push("A second copy of the document's details".to_owned());
    }
    if authors > 0 {
        gone.push(format!("The author of {}", count(authors, "note")));
    }
    if photos > 0 {
        gone.push(format!(
            "Camera data or comments in {}",
            count(photos, "photo")
        ));
    }
    if history > 0 {
        gone.push("Data left behind by other programs".to_owned());
    }
    Ok((save(&mut doc)?, gone))
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// Like `640 KB` or `2.4 MB`.
pub fn size_label(bytes: usize) -> String {
    let size = bytes as f64;
    if size < 1e6 {
        format!("{:.0} KB", (size / 1e3).ceil())
    } else {
        format!("{:.1} MB", size / 1e6)
    }
}

/// What is in the file: a name and an answer for each line.
pub fn describe(file: &Source) -> Vec<(&'static str, String)> {
    let doc = &file.doc;
    let catalog = file.catalog();
    let mut out = Vec::new();
    out.push(("Pages", file.page_count().to_string()));
    out.push(("Size", size_label(file.bytes.len())));
    out.push(("PDF version", doc.version.clone()));
    let page = file.page(file.pages[0]);
    let side = |o: &Object| match follow(doc, o) {
        Object::Integer(i) => *i as f32,
        Object::Real(r) => *r as f32,
        _ => 0.0,
    };
    let frame = [&b"CropBox"[..], b"MediaBox"];
    let frame = frame
        .iter()
        .map(|k| list(doc, &page, k))
        .find(|b| b.len() == 4);
    if let Some([a, b, c, d]) = frame {
        let mm = |a, b| ((side(a) - side(b)).abs() * 25.4 / 72.0).round();
        out.push(("First page", format!("{} × {} mm", mm(c, a), mm(d, b))));
    }
    let info = sub(doc, &doc.trailer, b"Info");
    for (key, label) in [
        (&b"Title"[..], "Title"),
        (b"Author", "Author"),
        (b"Creator", "Made with"),
        (b"Producer", "Saved by"),
    ] {
        let value = info.and_then(|i| entry(doc, i, key)).map(text);
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            out.push((label, value));
        }
    }
    let yes = |b: bool| if b { "Yes" } else { "No" }.to_owned();
    out.push((
        "Password or limits",
        yes(doc.is_encrypted() || file.doc.trailer.has(b"Encrypt")),
    ));
    let tagged = catalog.has(b"StructTreeRoot");
    out.push(("Marked up for screen readers", yes(tagged)));

    let (mut fonts, mut missing) = (FxHashSet::default(), FxHashSet::default());
    let (mut scripts, mut attached, mut pictures) = (0, 0, 0);
    for o in doc.objects.values() {
        let d = match o {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => continue,
        };
        scripts += usize::from(d.has(b"JS"));
        let name = |key| d.get(key).and_then(Object::as_name).unwrap_or_default();
        attached += usize::from(name(b"Type") == b"Filespec" && d.has(b"EF"));
        pictures += usize::from(name(b"Subtype") == b"Image" && !d.has(b"ImageMask"));
        if name(b"Type") == b"FontDescriptor" {
            let font = String::from_utf8_lossy(name(b"FontName")).into_owned();
            let there = [&b"FontFile"[..], b"FontFile2", b"FontFile3"];
            if !there.iter().any(|k| d.has(k)) {
                missing.insert(font.clone());
            }
            fonts.insert(font);
        }
    }
    out.push(("Pictures", pictures.to_string()));
    if !missing.is_empty() {
        let mut names: Vec<String> = missing.into_iter().collect();
        names.sort();
        out.push(("Fonts not in the file", names.join(", ")));
    } else if !fonts.is_empty() {
        out.push(("Fonts", format!("{}, all in the file", fonts.len())));
    }
    let form = sub(doc, &catalog, b"AcroForm");
    let fields = form.map_or(0, |f| list(doc, f, b"Fields").len());
    if fields > 0 {
        out.push(("Form fields", fields.to_string()));
    }
    if attached > 0 {
        out.push(("Attached files", attached.to_string()));
    }
    if scripts > 0 {
        out.push(("Scripts", format!("{scripts}. NoteTypeSys never runs them")));
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Pages that say their number, with size and turn on the node above, a link by name, bookmarks,
    /// a form field on every page, and details about the author.
    pub fn sample(name: &str, pages: usize) -> Arc<Source> {
        let mut doc = Document::with_version("1.4");
        let root = doc.new_object_id();
        let ids: Vec<ObjectId> = (0..pages).map(|_| doc.new_object_id()).collect();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let mut fields = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            let draw = format!("BT /F1 12 Tf 72 700 Td ({name} {i}) Tj ET");
            let content = doc.add_object(lopdf::Stream::new(Dictionary::new(), draw.into_bytes()));
            let field = doc.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "P" => *id,
                "T" => Object::string_literal(format!("field{i}")),
            });
            let note = doc.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Link", "T" => Object::string_literal("Ada"),
                "A" => dictionary! { "S" => "GoTo", "D" => Object::string_literal("end") },
            });
            fields.push(field.into());
            doc.objects.insert(
                *id,
                dictionary! {
                    "Type" => "Page", "Parent" => root, "Contents" => content,
                    "Annots" => vec![field.into(), note.into()],
                }
                .into(),
            );
        }
        let kids: Vec<Object> = ids.iter().map(|i| (*i).into()).collect();
        let last = ids[pages - 1];
        doc.objects.insert(
            root,
            dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => pages as i64, "Rotate" => 90,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            }
            .into(),
        );
        let top = doc.new_object_id();
        let marks: Vec<ObjectId> = (ids.iter().enumerate())
            .map(|(i, id)| {
                doc.add_object(dictionary! {
                    "Title" => Object::string_literal(format!("Part {i}")),
                    "Dest" => vec![(*id).into(), "Fit".into()],
                })
            })
            .collect();
        doc.objects
            .insert(top, dictionary! { "Type" => "Outlines" }.into());
        link(&mut doc, top, &marks);
        let ends = dictionary! { "Names" => vec![
            Object::string_literal("end"), vec![last.into(), "Fit".into()].into(),
        ] };
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => root, "Outlines" => top,
            "Names" => dictionary! { "Dests" => ends },
            "AcroForm" => dictionary! { "Fields" => fields },
        });
        let info = doc.add_object(dictionary! { "Author" => Object::string_literal("Ada") });
        doc.trailer.set("Root", catalog);
        doc.trailer.set("Info", info);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        Arc::new(Source::open(name, bytes).unwrap())
    }

    fn words(doc: &Document) -> Vec<String> {
        let pages = doc.page_iter().map(|id| {
            let raw = String::from_utf8_lossy(&doc.get_page_content(id)).into_owned();
            raw[raw.find('(').unwrap() + 1..raw.find(')').unwrap()].to_owned()
        });
        pages.collect()
    }

    const fn pick(file: usize, page: usize, turns: u8) -> Pick {
        Pick { file, page, turns }
    }

    #[test]
    fn pages_of_two_files_come_together_in_the_chosen_order() {
        let files = [sample("a.pdf", 3), sample("b.pdf", 2)];
        let picks = [pick(1, 1, 0), pick(0, 2, 1), pick(0, 0, 0), pick(0, 0, 3)];
        let bytes = assemble(&files, &picks, true).unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        assert_eq!(words(&doc), ["b.pdf 1", "a.pdf 2", "a.pdf 0", "a.pdf 0"]);
        let pages: Vec<&Dictionary> = doc
            .page_iter()
            .map(|id| doc.get_dictionary(id).unwrap())
            .collect();
        let turns: Vec<i64> = pages
            .iter()
            .map(|p| p.get(b"Rotate").unwrap().as_i64().unwrap())
            .collect();
        assert_eq!(turns, [90, 180, 90, 0]);
        assert!(pages.iter().all(|p| list(&doc, p, b"MediaBox").len() == 4));
        // The page that was left out is not in the file any more.
        assert!(!bytes.windows(7).any(|w| w == b"a.pdf 1"));
        // Links by name lead to the page itself, or nowhere if it was left out.
        let note = follow(&doc, &list(&doc, pages[2], b"Annots")[1])
            .as_dict()
            .unwrap();
        let to = list(&doc, sub(&doc, note, b"A").unwrap(), b"D")[0]
            .as_reference()
            .unwrap();
        assert_eq!(doc.page_iter().nth(1), Some(to));
        // Fields: one of b, two of a; the same name twice gets a number.
        let catalog = doc.catalog().unwrap();
        let form = sub(&doc, catalog, b"AcroForm").unwrap();
        let mut names: Vec<String> = (list(&doc, form, b"Fields").iter())
            .map(|f| text(follow(&doc, f).as_dict().unwrap().get(b"T").unwrap()))
            .collect();
        names.sort();
        assert_eq!(names, ["field0", "field1", "field2"]);
        // Bookmarks: one per file, with those of its pages that are left.
        let outline = sub(&doc, catalog, b"Outlines").unwrap();
        let first = sub(&doc, outline, b"First").unwrap();
        assert_eq!(text(first.get(b"Title").unwrap()), "a");
        assert_eq!(first.get(b"Count").unwrap().as_i64().unwrap(), -2);
        assert_eq!(
            text(sub(&doc, first, b"Next").unwrap().get(b"Title").unwrap()),
            "b"
        );
    }

    #[test]
    fn the_same_field_name_in_two_files_stays_two_fields() {
        let files = [sample("a.pdf", 1), sample("b.pdf", 1)];
        let bytes = assemble(&files, &[pick(0, 0, 0), pick(1, 0, 0)], false).unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        let form = sub(&doc, doc.catalog().unwrap(), b"AcroForm").unwrap();
        let names: Vec<String> = (list(&doc, form, b"Fields").iter())
            .map(|f| text(follow(&doc, f).as_dict().unwrap().get(b"T").unwrap()))
            .collect();
        assert_eq!(names, ["field0", "field0 2"]);
    }

    #[test]
    fn a_file_is_cut_into_parts() {
        assert_eq!(cut(5, &Cut::Every(2)), [vec![0, 1], vec![2, 3], vec![4]]);
        let ranges = Cut::Ranges("1-2, 5; 9".into());
        assert_eq!(cut(5, &ranges), [vec![0, 1], vec![4]]);
        let parts = split(&sample("a.pdf", 5), &ranges).unwrap();
        let names: Vec<&str> = parts.iter().map(|p| p.0.as_str()).collect();
        assert_eq!(names, ["a - pages 1-2.pdf", "a - page 5.pdf"]);
        let doc = Document::load_mem(&parts[1].1).unwrap();
        assert_eq!(words(&doc), ["a.pdf 4"]);
    }

    #[test]
    fn a_clean_file_does_not_name_its_author() {
        let file = sample("a.pdf", 1);
        assert!(describe(&file).contains(&("Author", "Ada".to_owned())));
        let (bytes, gone) = clean(&file).unwrap();
        assert_eq!(gone.len(), 2, "{gone:?}");
        assert!(!bytes.windows(3).any(|w| w == b"Ada"));
        let again = Source::open("a.pdf", bytes).unwrap();
        assert_eq!(words(&again.doc), ["a.pdf 0"]);
        assert!(describe(&again).contains(&("Form fields", "1".to_owned())));
        assert!(clean(&again).unwrap().1.is_empty());
    }

    #[test]
    fn camera_data_goes_and_the_picture_stays() {
        let part = |kind: u8, body: &[u8]| {
            let mut p = vec![0xff, kind];
            p.extend((body.len() as u16 + 2).to_be_bytes());
            p.extend(body);
            p
        };
        let (table, scan) = (part(0xdb, b"table"), part(0xda, b"scan and the rest"));
        let start = vec![0xff, 0xd8];
        let photo = [
            start.clone(),
            part(0xe1, b"Exif GPS"),
            table.clone(),
            scan.clone(),
        ]
        .concat();
        let cleaned = clean_jpeg(&photo).unwrap();
        assert_eq!(cleaned, [start, table, scan].concat());
        assert_eq!(clean_jpeg(&cleaned), None);
        assert_eq!(clean_jpeg(b"no picture"), None);
    }

    #[test]
    fn a_file_with_words_in_its_second_line_can_be_saved() {
        let mut bytes = sample("a.pdf", 1).bytes.clone();
        // As ReportLab writes it. Same length, so that every offset stays right.
        assert_eq!(bytes[9..14], *b"%\xBB\xAD\xC0\xDE");
        bytes[10..14].copy_from_slice(b" Rep");
        let file = Source::open("a.pdf", bytes).unwrap();
        assert_eq!(
            words(&Document::load_mem(&clean(&file).unwrap().0).unwrap()),
            ["a.pdf 0"]
        );
        let all = super::super::pdf_encrypt::Allowed {
            print: true,
            copy: true,
            change: true,
        };
        super::super::pdf_encrypt::protect(&file.bytes, "a", None, all).unwrap();
    }

    #[test]
    fn bookmarks_and_names_that_lead_back_are_read_once() {
        let mut doc = sample("a.pdf", 2).doc.clone();
        let page = doc.page_iter().next().unwrap();
        let ids: Vec<ObjectId> = (0..30).map(|_| doc.new_object_id()).collect();
        let to = |i: usize| ids[i % ids.len()];
        for (i, id) in ids.iter().enumerate() {
            let mark = dictionary! {
                "Title" => Object::string_literal("x"), "First" => to(i + 1), "Next" => to(i + 2),
                "Dest" => vec![page.into(), "Fit".into()],
                "Kids" => vec![Object::from(to(i + 1)); 4],
            };
            doc.objects.insert(*id, mark.into());
        }
        let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let catalog = doc.get_dictionary_mut(root).unwrap();
        catalog.set("Outlines", dictionary! { "First" => ids[0] });
        catalog.set("Names", dictionary! { "Dests" => ids[0] });
        let file = Source::open("b.pdf", save(&mut doc).unwrap()).unwrap();
        let made = assemble(&[Arc::new(file)], &[pick(0, 0, 0)], false).unwrap();
        let made = Document::load_mem(&made).unwrap();
        let titled = |o: &&Object| o.as_dict().is_ok_and(|d| d.has(b"Title"));
        assert_eq!(made.objects.values().filter(titled).count(), 30);
    }

    #[test]
    fn unreadable_files_are_named() {
        let e = Source::open("x.pdf", b"nothing".to_vec()).err().unwrap();
        assert!(e.contains("x.pdf"));
        assert!(assemble(&[], &[], false).is_err());
    }

    #[test]
    fn a_wrong_length_loses_nothing() {
        let file = |length: usize, end: &str| {
            let parts = [
                "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
                "<</Type/Pages/Kids[3 0 R]/Count 1>>".to_owned(),
                "<</Type/Page/Parent 2 0 R/MediaBox[0 0 99 99]/Contents 4 0 R/Thumb 9 0 R>>"
                    .to_owned(),
                format!("<</Length {length}>>stream\n0 0 50 50 re f\n{end}"),
            ];
            let mut out = String::from("%PDF-1.4\n");
            let mut rows = String::from("xref\n0 5\n0000000000 65535 f \n");
            for (i, part) in parts.iter().enumerate() {
                rows += &format!("{:010} 00000 n \n", out.len());
                out += &format!("{} 0 obj{part}\nendobj\n", i + 1);
            }
            let at = out.len();
            out += &format!("{rows}trailer<</Size 5/Root 1 0 R>>\nstartxref\n{at}\n%%EOF");
            out.into_bytes()
        };
        for length in [14, 3, 900] {
            let open = Source::open("a.pdf", file(length, "endstream")).unwrap();
            let content = open.doc.get_page_content(open.pages[0]);
            assert_eq!(content.trim_ascii(), b"0 0 50 50 re f", "length {length}");
        }
        assert!(Source::open("a.pdf", file(3, "")).is_err());
    }

    #[test]
    fn attachments_add_list_extract_and_remove_round_trip() {
        let base = sample("Main.pdf", 2);
        let note_bytes = b"Hello from attachment \xf0\x9f\x93\x84".to_vec();
        let bin_bytes: Vec<u8> = (0u8..=255).collect();
        let added = attach_files(
            &base,
            &[
                ("notes/hello.txt".into(), note_bytes.clone(), "Notes".into()),
                ("raw.bin".into(), bin_bytes.clone(), String::new()),
            ],
        )
        .unwrap();
        let src = Source::open("Main.pdf", added).unwrap();
        let list = attachments(&src);
        assert_eq!(list.len(), 2);
        assert!(
            describe(&src)
                .iter()
                .any(|(k, v)| *k == "Attached files" && v == "2")
        );
        assert_eq!(extract_attachment(&src, "hello.txt").unwrap(), note_bytes);
        assert_eq!(extract_attachment(&src, "raw.bin").unwrap(), bin_bytes);
        assert!(extract_attachment(&src, "missing.txt").is_err());

        let removed = remove_attachment(&src, "hello.txt").unwrap();
        let src2 = Source::open("Main.pdf", removed).unwrap();
        let list2 = attachments(&src2);
        assert_eq!(list2.len(), 1);
        assert_eq!(list2[0].name, "raw.bin");
    }

    #[test]
    fn page_labels_round_trip_and_format() {
        let base = sample("Book.pdf", 6);
        let ranges = vec![
            PageLabelRange {
                start_page: 0,
                style: LabelStyle::RomanLower,
                prefix: String::new(),
                start_number: 1,
            },
            PageLabelRange {
                start_page: 2,
                style: LabelStyle::Decimal,
                prefix: String::new(),
                start_number: 1,
            },
            PageLabelRange {
                start_page: 4,
                style: LabelStyle::AlphaUpper,
                prefix: "A-".into(),
                start_number: 1,
            },
        ];
        let bytes = set_page_labels(&base, &ranges).unwrap();
        let src = Source::open("Book.pdf", bytes).unwrap();
        let got = page_labels(&src);
        assert_eq!(got, ranges);
        let formatted: Vec<String> = (0..6).map(|i| format_page_label(&got, i)).collect();
        assert_eq!(formatted, vec!["i", "ii", "1", "2", "A-A", "A-B"]);

        let cleared = set_page_labels(&src, &[]).unwrap();
        assert!(page_labels(&Source::open("Book.pdf", cleared).unwrap()).is_empty());
        assert!(
            set_page_labels(
                &src,
                &[PageLabelRange {
                    start_page: 99,
                    style: LabelStyle::Decimal,
                    prefix: String::new(),
                    start_number: 1,
                }]
            )
            .is_err()
        );
    }

    #[test]
    fn combine_picture_text_and_docx_into_one_pdf() {
        // 1. Picture (RGBA PNG composited cleanly over white)
        let img = image::RgbaImage::from_fn(24, 16, |x, _| {
            image::Rgba([20, 120, 220, if x < 12 { 255 } else { 128 }])
        });
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let img_src = Arc::new(Source::open_any("photo.png", png).unwrap());
        assert_eq!(img_src.page_count(), 1);

        // 2. Plain text
        let txt_src =
            Arc::new(Source::open_any("notes.txt", b"Plain text combine check".to_vec()).unwrap());
        assert_eq!(txt_src.page_count(), 1);

        // 3. Word (.docx)
        let docx_bytes = crate::engine::docx::to_docx(
            "Memo",
            "Heading check\nWord body line.",
            &[],
            &crate::engine::richtext::FlowMeta::default(),
        )
        .unwrap();
        let docx_src = Arc::new(Source::open_any("memo.docx", docx_bytes).unwrap());
        assert_eq!(docx_src.page_count(), 1);

        let picks = vec![
            Pick {
                file: 0,
                page: 0,
                turns: 0,
            },
            Pick {
                file: 1,
                page: 0,
                turns: 0,
            },
            Pick {
                file: 2,
                page: 0,
                turns: 0,
            },
        ];
        let combined = assemble(&[img_src, txt_src, docx_src], &picks, true).unwrap();
        let opened = Source::open("Combined.pdf", combined.clone()).unwrap();
        assert_eq!(opened.page_count(), 3);
        let text_all = super::super::pdf_text::text_of_file(combined.clone()).unwrap();
        assert!(text_all.contains("Plain text"), "{text_all:?}");
        assert!(text_all.contains("Word body"), "{text_all:?}");
        for page_idx in 0..3 {
            let thumb = super::super::pdf_io::render_pdf_asset_thumb_png(
                combined.clone().into(),
                page_idx,
                160,
            )
            .unwrap();
            assert!(thumb.len() > 80);
        }
    }

    #[test]
    fn open_any_rejects_corrupt_and_unsupported_files_safely() {
        assert!(Source::open_any("bad.png", b"not a png".to_vec()).is_err());
        assert!(Source::open_any("bad.docx", b"not a zip".to_vec()).is_err());
        assert!(Source::open_any("bad.txt", vec![0u8; 64]).is_err());
        assert!(Source::open_any("archive.zip", b"PK\x03\x04".to_vec()).is_err());
    }

    #[test]
    fn damaged_pdf_with_corrupt_xref_and_trailing_garbage_opens_safely() {
        let mut valid = sample("Salvage.pdf", 2).bytes.clone();
        // Trailing garbage after %%EOF
        let mut with_garbage = valid.clone();
        with_garbage.extend_from_slice(b"\nGARBAGE_BYTES_AFTER_EOF_12345");
        let recovered = Source::open("garbage.pdf", with_garbage).unwrap();
        assert_eq!(recovered.page_count(), 2);

        // Corrupt the xref table bytes so Document::load_mem fails and salvage rebuilds it.
        if let Some(pos) = valid.windows(5).rposition(|w| w == b"\nxref") {
            valid.truncate(pos);
            valid.extend_from_slice(b"\nxref\nCORRUPT\ntrailer\n<<>>\nstartxref\n0\n%%EOF\n");
        }
        let rebuilt = Source::open("damaged.pdf", valid).unwrap();
        assert_eq!(rebuilt.page_count(), 2);
    }

    #[test]
    fn open_any_locked_opens_aes256_pdf_with_correct_password() {
        let plain = sample("Secret.pdf", 1).bytes.clone();
        let enc = super::super::pdf_encrypt::protect(
            &plain,
            "open-sesame",
            Some("owner-key"),
            super::super::pdf_encrypt::Allowed {
                print: true,
                copy: true,
                change: true,
            },
        )
        .unwrap();
        let err = Source::open_any("secret.pdf", enc.clone())
            .err()
            .expect("locked pdf must fail without password");
        assert!(err.ends_with(LOCKED), "{err}");
        assert!(Source::open_any_locked("secret.pdf", enc.clone(), "wrong").is_err());
        let ok = Source::open_any_locked("secret.pdf", enc, "open-sesame").unwrap();
        assert_eq!(ok.page_count(), 1);
    }
}
