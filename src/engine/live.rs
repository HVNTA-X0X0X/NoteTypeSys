//! Two or more people in one notebook: what changed, and how changes from others are taken in.
//!
//! A [`Book`] is a notebook as everyone sees it. [`Book::diff`] turns two states of it into a
//! [`Patch`], and [`Book::apply`] carries a patch out. Strokes, pictures and everything else that
//! has an id merge one by one. A document is a list of paragraphs, of which the changed run is
//! replaced. The host puts all patches into one order, and whoever joined keeps their own newest
//! changes on top until the host has them, so in the end all have the same.

use std::collections::VecDeque;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::model::document::{Notebook, Page};
use crate::model::ink::Stroke;

/// What belongs to each person's own library and view.
const OWN: [&str; 15] = [
    "id",
    "pages",
    "workspace",
    "folder_id",
    "favorite",
    "trashed",
    "created_at",
    "modified_at",
    "revision",
    "deleted_pages",
    "active_layer_id",
    "focus_layer_id",
    "scroll_direction",
    "layout_mode",
    "word_data",
];

#[derive(Debug, Clone, Default)]
pub struct Book {
    /// Everything but the pages and the paragraphs. Those of the text document start with `word/`.
    head: Map<String, Value>,
    blocks: Vec<Value>,
    pub pages: Vec<Arc<Page>>,
}

/// The changes to a list in which every entry has an id.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entries<T> {
    #[serde(default = "Vec::new")]
    gone: Vec<String>,
    /// Where each new or changed one belongs.
    #[serde(default = "Vec::new")]
    put: Vec<(usize, T)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Change {
    /// The new value, or `Null` where there is none any more.
    Set(Value),
    Entries(Entries<Value>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PagePatch {
    id: Uuid,
    strokes: Option<Entries<Stroke>>,
    fields: Vec<(String, Change)>,
}

/// The paragraphs `gone`, which began at `at`, are replaced by `new`.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Run {
    at: usize,
    gone: Vec<Value>,
    new: Vec<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Patch {
    pages: Vec<PagePatch>,
    added: Vec<(usize, Page)>,
    removed: Vec<Uuid>,
    order: Option<Vec<Uuid>>,
    head: Vec<(String, Change)>,
    run: Option<Run>,
}

impl Patch {
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
            && self.added.is_empty()
            && self.removed.is_empty()
            && self.order.is_none()
            && self.head.is_empty()
            && self.run.is_none()
    }

    /// Carries out on `page` what this says about it. For copies of a page, such as those that undo keeps.
    pub fn apply_to_page(&self, page: &mut Page) {
        let id = page.id;
        for p in self.pages.iter().filter(|p| p.id == id) {
            p.apply(page);
        }
    }

    /// The patch as it may be used after it came over the network. Impossible sizes and ink that is
    /// far away are refused, and where a stroke lies is measured here.
    pub fn checked(mut self) -> Option<Self> {
        if !self.is_sound() {
            return None;
        }
        let put = self.pages.iter_mut().filter_map(|p| p.strokes.as_mut());
        put.flat_map(|e| &mut e.put)
            .for_each(|(_, s)| s.recompute_aabb());
        let added = self.added.iter_mut().flat_map(|(_, p)| &mut p.strokes);
        added.for_each(Stroke::recompute_aabb);
        Some(self)
    }

    fn is_sound(&self) -> bool {
        let put = self.pages.iter().filter_map(|p| p.strokes.as_ref());
        put.flat_map(|e| &e.put).all(|(_, s)| sound_stroke(s))
            && self.added.iter().all(|(_, p)| sound_page(p))
    }

    pub fn pages(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.pages.iter().map(|p| p.id)
    }
}

fn sound_stroke(s: &Stroke) -> bool {
    let near = |v: f32| v.is_finite() && v.abs() < 1e6;
    (0.0..1000.0).contains(&s.base_width_mm) && s.samples.iter().all(|p| near(p.x) && near(p.y))
}

fn sound_page(p: &Page) -> bool {
    let side = |v: f32| (1.0..1e6).contains(&v);
    side(p.width_mm) && side(p.height_mm) && p.strokes.iter().all(sound_stroke)
}

fn object(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// The fields of a page without its strokes, which are compared as they are.
fn fields(page: &Page) -> Map<String, Value> {
    let bare = Page {
        strokes: Vec::new(),
        ..page.clone()
    };
    let mut all = object(serde_json::to_value(bare).unwrap_or_default());
    all.remove("strokes");
    all
}

fn same_stroke(a: &Stroke, b: &Stroke) -> bool {
    let same_line = Arc::ptr_eq(&a.samples, &b.samples)
        || (a.samples.len() == b.samples.len()
            && serde_json::to_string(&*a.samples).ok() == serde_json::to_string(&*b.samples).ok());
    same_line
        && a.tool == b.tool
        && a.color == b.color
        && a.base_width_mm == b.base_width_mm
        && a.z_layer == b.z_layer
        && a.pencil_grade == b.pencil_grade
        && a.brush == b.brush
        && a.audio_clip_id == b.audio_clip_id
        && a.audio_offset_ms == b.audio_offset_ms
        && a.group_id == b.group_id
        && a.layer_id == b.layer_id
        && a.dash == b.dash
        && a.fill == b.fill
}

fn value_id(v: &Value) -> Option<String> {
    match v.get("id")? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

impl<T: Clone> Entries<T> {
    /// `None` when nothing changed.
    fn between(
        old: &[T],
        new: &[T],
        id: impl Fn(&T) -> String,
        same: impl Fn(&T, &T) -> bool,
    ) -> Option<Self> {
        // Most often something was added at the end.
        let head = old
            .iter()
            .zip(new)
            .take_while(|(a, b)| id(a) == id(b) && same(a, b))
            .count();
        if head == old.len() && head == new.len() {
            return None;
        }
        let (old, rest) = (&old[head..], &new[head..]);
        let before: rustc_hash::FxHashMap<String, &T> = old.iter().map(|t| (id(t), t)).collect();
        let after: rustc_hash::FxHashSet<String> = rest.iter().map(&id).collect();
        let kept = |list: &[T]| -> Vec<String> {
            let ids = list.iter().map(&id);
            ids.filter(|i| before.contains_key(i) && after.contains(i))
                .collect()
        };
        // Another order: all of them leave and come back.
        let moved = kept(old) != kept(rest);
        Some(Self {
            gone: old
                .iter()
                .map(&id)
                .filter(|i| moved || !after.contains(i))
                .collect(),
            put: rest
                .iter()
                .enumerate()
                .filter(|(_, t)| moved || before.get(&id(t)).is_none_or(|b| !same(b, t)))
                .map(|(i, t)| (head + i, t.clone()))
                .collect(),
        })
    }

    fn apply(&self, list: &mut Vec<T>, id: impl Fn(&T) -> String) {
        if !self.gone.is_empty() {
            let gone: rustc_hash::FxHashSet<&String> = self.gone.iter().collect();
            list.retain(|t| !gone.contains(&id(t)));
        }
        if self.put.is_empty() {
            return;
        }
        let mut known: rustc_hash::FxHashSet<String> = list.iter().map(&id).collect();
        for (at, t) in &self.put {
            let i = id(t);
            if known.contains(&i) {
                if let Some(old) = list.iter_mut().find(|t| id(t) == i) {
                    *old = t.clone();
                }
            } else {
                list.insert((*at).min(list.len()), t.clone());
                known.insert(i);
            }
        }
    }
}

fn with_ids(v: &Value) -> Option<&Vec<Value>> {
    let list = v.as_array()?;
    let mut ids: Vec<String> = list.iter().map(value_id).collect::<Option<_>>()?;
    ids.sort_unstable();
    ids.windows(2).all(|w| w[0] != w[1]).then_some(list)
}

fn changes(old: &Map<String, Value>, new: &Map<String, Value>) -> Vec<(String, Change)> {
    let empty = Value::Array(Vec::new());
    let mut out = Vec::new();
    for (k, v) in new {
        let before = old.get(k);
        if before == Some(v) {
            continue;
        }
        let lists = with_ids(before.unwrap_or(&empty)).zip(with_ids(v));
        let by_id = lists.and_then(|(a, b)| {
            Entries::between(
                a,
                b,
                |v| value_id(v).unwrap_or_default(),
                |x: &Value, y| x == y,
            )
        });
        out.push((
            k.clone(),
            by_id.map_or_else(|| Change::Set(v.clone()), Change::Entries),
        ));
    }
    let gone = old.keys().filter(|k| !new.contains_key(*k));
    out.extend(gone.map(|k| (k.clone(), Change::Set(Value::Null))));
    out
}

fn carry_out(changes: &[(String, Change)], on: &mut Map<String, Value>) {
    for (k, change) in changes {
        match change {
            Change::Set(Value::Null) => {
                on.remove(k);
            }
            Change::Set(v) => {
                on.insert(k.clone(), v.clone());
            }
            Change::Entries(e) => {
                let list = on.entry(k.clone()).or_insert(Value::Array(Vec::new()));
                if let Value::Array(list) = list {
                    e.apply(list, |v| value_id(v).unwrap_or_default());
                }
            }
        }
    }
}

impl PagePatch {
    fn between(old: &Page, new: &Page) -> Option<Self> {
        let strokes = Entries::between(
            &old.strokes,
            &new.strokes,
            |s| s.id.to_string(),
            same_stroke,
        );
        let fields = changes(&fields(old), &fields(new));
        (strokes.is_some() || !fields.is_empty()).then_some(Self {
            id: new.id,
            strokes,
            fields,
        })
    }

    fn apply(&self, page: &mut Page) {
        if let Some(s) = &self.strokes {
            s.apply(&mut page.strokes, |s| s.id.to_string());
        }
        if self.fields.is_empty() {
            return;
        }
        let mut all = fields(page);
        carry_out(&self.fields, &mut all);
        // A page that a newer version wrote and this one cannot read stays as it is.
        if let Ok(new) = serde_json::from_value::<Page>(Value::Object(all))
            && sound_page(&new)
        {
            *page = Page {
                id: page.id,
                strokes: std::mem::take(&mut page.strokes),
                ..new
            };
        }
    }
}

impl Run {
    fn between(old: &[Value], new: &[Value]) -> Option<Self> {
        let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        if head == old.len() && head == new.len() {
            return None;
        }
        let (a, b) = (&old[head..], &new[head..]);
        let tail = a
            .iter()
            .rev()
            .zip(b.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        Some(Self {
            at: head,
            gone: a[..a.len() - tail].to_vec(),
            new: b[..b.len() - tail].to_vec(),
        })
    }

    /// Someone else may have added paragraphs above: the run is looked for close by. If someone
    /// changed the same paragraph, both versions stay, one below the other. No text is lost.
    fn apply(&self, blocks: &mut Vec<Value>) {
        let at = self.at.min(blocks.len());
        let n = self.gone.len();
        let here = |i: usize| blocks.get(i..i + n) == Some(&self.gone[..]);
        let found = (0..=blocks.len())
            .flat_map(|d| [at.checked_sub(d), Some(at + d)])
            .flatten()
            .find(|&i| here(i));
        match found {
            Some(i) => blocks.splice(i..i + n, self.new.iter().cloned()),
            None => blocks.splice(at..at, self.new.iter().cloned()),
        };
    }
}

impl Book {
    /// The state of `nb`. Pages that look as they do in `last` are shared with it. The page at
    /// `active` is always read anew.
    pub fn of(nb: &mut Notebook, last: Option<&Book>, active: usize) -> Self {
        let pages = std::mem::take(&mut nb.pages);
        let mut head = object(serde_json::to_value(&*nb).unwrap_or_default());
        nb.pages = pages;
        let mut word = object(head.remove("word_data").unwrap_or_default());
        let blocks = match word.remove("blocks") {
            Some(Value::Array(b)) => b,
            _ => Vec::new(),
        };
        head.retain(|k, _| !OWN.contains(&k.as_str()));
        head.extend(word.into_iter().map(|(k, v)| (format!("word/{k}"), v)));
        let pages = nb.pages.iter().enumerate().map(|(i, page)| {
            let known = last
                .and_then(|b| {
                    let near = b.pages.get(i).filter(|p| p.id == page.id);
                    near.or_else(|| b.pages.iter().find(|p| p.id == page.id))
                })
                .filter(|p| i != active && p.quick_sig() == page.quick_sig());
            known.cloned().unwrap_or_else(|| Arc::new(page.clone()))
        });
        Self {
            head,
            blocks,
            pages: pages.collect(),
        }
    }

    pub fn diff(&self, new: &Book) -> Patch {
        let ids = |b: &Book| b.pages.iter().map(|p| p.id).collect::<Vec<_>>();
        let (before, after) = (ids(self), ids(new));
        let mut patch = Patch {
            removed: before
                .iter()
                .filter(|i| !after.contains(i))
                .copied()
                .collect(),
            head: changes(&self.head, &new.head),
            run: Run::between(&self.blocks, &new.blocks),
            ..Default::default()
        };
        for (i, page) in new.pages.iter().enumerate() {
            let near = self.pages.get(i).filter(|p| p.id == page.id);
            match near.or_else(|| self.pages.iter().find(|p| p.id == page.id)) {
                Some(old) if Arc::ptr_eq(old, page) => {}
                Some(old) => patch.pages.extend(PagePatch::between(old, page)),
                None => patch.added.push((i, (**page).clone())),
            }
        }
        let kept = |list: &[Uuid], other: &[Uuid]| -> Vec<Uuid> {
            list.iter().filter(|i| other.contains(i)).copied().collect()
        };
        if kept(&before, &after) != kept(&after, &before) {
            patch.order = Some(after);
        }
        patch
    }

    pub fn apply(&mut self, patch: &Patch) {
        carry_out(&patch.head, &mut self.head);
        if let Some(run) = &patch.run {
            run.apply(&mut self.blocks);
        }
        let last = self.pages.last().cloned();
        self.pages.retain(|p| !patch.removed.contains(&p.id));
        for (at, page) in &patch.added {
            if self.pages.iter().all(|p| p.id != page.id) {
                let at = (*at).min(self.pages.len());
                self.pages.insert(at, Arc::new(page.clone()));
            }
        }
        // Two people may each delete a page, and those were all there were. A notebook has one.
        if self.pages.is_empty() {
            self.pages.extend(last);
        }
        if let Some(order) = &patch.order {
            let place = |p: &Arc<Page>| order.iter().position(|i| *i == p.id);
            self.pages.sort_by_key(|p| place(p).unwrap_or(usize::MAX));
        }
        for change in &patch.pages {
            if let Some(page) = self.pages.iter_mut().find(|p| p.id == change.id) {
                change.apply(Arc::make_mut(page));
            }
        }
    }

    /// Writes this state into `nb`, which was `shown`. Returns the pages that are other than before.
    pub fn show(&mut self, shown: &Book, nb: &mut Notebook) -> Vec<usize> {
        if self.head != shown.head || self.blocks != shown.blocks {
            let pages = std::mem::take(&mut nb.pages);
            let mut all = object(serde_json::to_value(&*nb).unwrap_or_default());
            all.retain(|k, _| OWN.contains(&k.as_str()));
            let mut word = Map::new();
            for (k, v) in &self.head {
                match k.strip_prefix("word/") {
                    Some(k) => word.insert(k.to_owned(), v.clone()),
                    None => all.insert(k.clone(), v.clone()),
                };
            }
            word.insert("blocks".into(), Value::Array(self.blocks.clone()));
            all.insert("word_data".into(), Value::Object(word));
            if let Ok(new) = serde_json::from_value::<Notebook>(Value::Object(all)) {
                *nb = new;
            }
            nb.pages = pages;
        }
        let mut changed = Vec::new();
        let mut old: rustc_hash::FxHashMap<Uuid, Page> = std::mem::take(&mut nb.pages)
            .into_iter()
            .map(|p| (p.id, p))
            .collect();
        for (i, page) in self.pages.iter_mut().enumerate() {
            let same = shown
                .pages
                .get(i)
                .is_some_and(|s| Arc::ptr_eq(s, page) && old.contains_key(&s.id));
            let before = old.remove(&page.id);
            if same && let Some(p) = before {
                nb.pages.push(p);
                continue;
            }
            let mut new = (**page).clone();
            // Everything drawn from the old state is out of date.
            let marks = before.map_or((0, 0, 0), |p| (p.dirty_gen, p.ink_rev, p.shape_rev));
            (new.dirty_gen, new.ink_rev, new.shape_rev) = marks;
            new.bump_ink();
            new.bump_shape();
            *page = Arc::new(new.clone());
            nb.pages.push(new);
            changed.push(i);
        }
        if !changed.is_empty() || self.pages.len() != shown.pages.len() {
            nb.touch();
        }
        changed
    }
}

/// One person's side of a shared notebook.
pub struct Shared {
    /// What the host has, as far as it is known here.
    agreed: Book,
    /// What this person sees.
    shown: Book,
    /// Own changes that the host has not confirmed.
    waiting: VecDeque<Patch>,
    host: bool,
}

impl Shared {
    pub fn new(nb: &mut Notebook, host: bool) -> Self {
        let book = Book::of(nb, None, 0);
        Self {
            agreed: book.clone(),
            shown: book,
            waiting: VecDeque::new(),
            host,
        }
    }

    /// What this person changed since the last call.
    pub fn local(&mut self, nb: &mut Notebook, active: usize) -> Option<Patch> {
        let now = Book::of(nb, Some(&self.shown), active);
        let patch = self.shown.diff(&now);
        if patch.is_empty() {
            return None;
        }
        self.shown = now;
        if self.host {
            self.agreed = self.shown.clone();
        } else {
            self.waiting.push_back(patch.clone());
        }
        Some(patch)
    }

    /// The host has the oldest change that was waiting.
    pub fn confirmed(&mut self) {
        if let Some(p) = self.waiting.pop_front() {
            self.agreed.apply(&p);
        }
        if self.waiting.is_empty() {
            self.agreed = self.shown.clone();
        }
    }

    /// Takes in the change of someone else. Call [`Self::local`] first. Returns the pages to redraw.
    pub fn remote(&mut self, patch: &Patch, nb: &mut Notebook) -> Vec<usize> {
        self.agreed.apply(patch);
        let mut now = self.agreed.clone();
        for p in &self.waiting {
            now.apply(p);
        }
        let changed = now.show(&self.shown, nb);
        if self.waiting.is_empty() {
            self.agreed = now.clone();
        }
        self.shown = now;
        changed
    }
}

#[cfg(test)]
#[path = "live/tests.rs"]
mod tests;
