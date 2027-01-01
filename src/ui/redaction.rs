//! Takes what lies under redaction boxes out of the files of an open notebook, in the background.
//!
//! The boxes in the notebook say what has to go; this looks for new ones after every change, also
//! those of an older notebook or of someone who edits along. The files as they were are only kept in
//! memory, so that undo works until the notebook is closed.

use std::collections::HashMap;
use std::sync::{Arc, mpsc};

use uuid::Uuid;

use crate::engine::job_pool::JobPool;
use crate::engine::pdf_redact::{self, Cleaned, Mark};
use crate::engine::{asyncload::Loader, pdf_ops, snapshots};
use crate::i18n::{fill, say};
use crate::model::archive::{app_data_dir, notebook_archive_path};
use crate::model::document::{Notebook, OutlineItem};
use crate::model::recovery;
use crate::ui::state::{NoteSysApp, OpenDocument};

type Bytes = Arc<Vec<u8>>;
/// The places of the words to redact: a page, and boxes on it.
type Found = Vec<(Uuid, Vec<[f32; 4]>)>;

#[derive(Default)]
pub struct Redaction {
    /// Every box so far. A box stays here when its page is deleted or made flat, and only goes when
    /// it is undone.
    marks: Vec<Mark>,
    /// A file as it was, and as it is now.
    before: HashMap<String, (Bytes, Bytes)>,
    /// The outline as it was, if it had to change.
    outline: Option<Vec<OutlineItem>>,
    seen: Option<u64>,
    job: Option<mpsc::Receiver<Vec<Cleaned>>>,
    finder: Option<mpsc::Receiver<Found>>,
    /// The boxes and files of the last run that worked, to see that nothing is new.
    settled: Option<(Vec<Mark>, HashMap<String, Bytes>)>,
    /// Boxes drawn since the last message about them, and pages that became pictures.
    drawn: usize,
    pictures: Vec<usize>,
}

impl Redaction {
    pub fn drew(&mut self, boxes: usize) {
        self.drawn += boxes;
        self.seen = None;
    }

    /// Undo or redo has changed a page: boxes that are gone from it do not count any more.
    pub fn page_went_back(&mut self, nb: &Notebook, page: usize) {
        self.seen = None;
        let Some(id) = nb.pages.get(page).map(|p| p.id) else {
            return;
        };
        let there = |m: &Mark| {
            let mut all = nb.pages.iter().flat_map(|p| &p.redactions);
            all.any(|r| r.id == m.id)
        };
        self.marks.retain(|m| m.page != id || there(m));
    }
}

/// Looks for the places of `words` in the background; the boxes come when they are found.
pub fn redact_words(ctx: &egui::Context, doc: &mut OpenDocument, words: String) {
    let (tx, rx) = mpsc::channel();
    doc.redaction.finder = Some(rx);
    let (nb, files, ctx) = (doc.notebook.clone(), doc.assets.files.clone(), ctx.clone());
    JobPool::global().spawn_background(move || {
        let _ = tx.send(pdf_redact::find(&nb, &files, &words));
        ctx.request_repaint();
    });
}

/// Every frame. It costs nothing while nothing changes.
pub fn tick(ctx: &egui::Context, app: &mut NoteSysApp) {
    for i in 0..app.open_docs.len() {
        let doc = &mut app.open_docs[i];
        let mut said = Vec::new();
        if let Some(found) = doc
            .redaction
            .finder
            .as_ref()
            .and_then(|j| j.try_recv().ok())
        {
            doc.redaction.finder = None;
            let (fill_color, text) = (
                app.pdf_ops.redact_fill_color,
                app.pdf_ops.redact_overlay_text.clone(),
            );
            for (id, _) in &found {
                if let Some(p) = doc.notebook.pages.iter().position(|p| p.id == *id) {
                    doc.push_undo_snapshot(p);
                }
            }
            let hits = pdf_ops::apply_text_redaction(&mut doc.notebook, &found, fill_color, &text);
            if hits > 0 {
                doc.quadtrees.fill(None);
                doc.dirty = true;
                doc.redaction.drew(hits);
            }
            said.push(fill("Redacted {hits} text match(es)", &[&hits]));
        }
        if let Some(done) = doc.redaction.job.as_ref().and_then(|j| j.try_recv().ok()) {
            doc.redaction.job = None;
            finish(ctx, doc, done, &mut said);
        }
        look(ctx, doc);
        let work = &doc.redaction;
        if work.drawn > 0 && work.job.is_none() && work.seen == Some(doc.notebook.revision) {
            said.push(tell(doc));
        }
        for s in said {
            app.notify(s);
        }
    }
}

/// Starts the work if there are boxes it was not done for.
fn look(ctx: &egui::Context, doc: &mut OpenDocument) {
    let now = doc.notebook.revision;
    if doc.redaction.job.is_some()
        || doc.redaction.seen == Some(now)
        || !doc.unhydrated_pages.is_empty()
    {
        return;
    }
    doc.redaction.seen = Some(now);
    let new = pdf_redact::marks_of(&doc.notebook);
    let work = &mut doc.redaction;
    for mark in new {
        // Where a box was drawn counts. Turning the page later does not move it on the file.
        let known = |m: &Mark| m.id == mark.id && m.asset == mark.asset;
        if !work.marks.iter().any(known) {
            work.marks.push(mark);
        }
    }
    let mut changed = Vec::new();
    // All boxes of a file were undone.
    let marks = &work.marks;
    work.before.retain(|name, (old, new)| {
        let boxed = marks.iter().any(|m| m.asset == *name);
        let current = doc.assets.files.get_arc(name);
        // Something else was done to the file since, so the older one is no use any more.
        let ours = current.is_some_and(|c| Arc::ptr_eq(c, new));
        if ours && !boxed {
            changed.push((name.clone(), Arc::clone(old)));
        }
        ours && boxed
    });
    if !changed.is_empty() {
        for (name, old) in changed {
            replace(doc, name, old);
        }
        if let Some(old) = doc.redaction.outline.take() {
            doc.notebook.outline = old;
        }
        show_again(ctx, doc);
    }
    let same = |(marks, files): &(Vec<Mark>, HashMap<String, Bytes>)| {
        let now = |(name, old): (&String, &Bytes)| {
            let new = doc.assets.files.get_arc(name);
            new.is_some_and(|new| Arc::ptr_eq(new, old))
        };
        *marks == doc.redaction.marks && files.iter().all(now)
    };
    if doc.redaction.marks.is_empty() || doc.redaction.settled.as_ref().is_some_and(same) {
        return;
    }
    // From the files as they were, or a box that was undone would leave its gap.
    let mut files = doc.assets.files.clone();
    for (name, (old, _)) in &doc.redaction.before {
        files.insert_arc(name.clone(), Arc::clone(old));
    }
    let marks = doc.redaction.marks.clone();
    doc.redaction.settled = Some((marks.clone(), HashMap::new()));
    let (tx, rx) = mpsc::channel();
    doc.redaction.job = Some(rx);
    let ctx = ctx.clone();
    JobPool::global().spawn_background(move || {
        let _ = tx.send(pdf_redact::clean(&marks, &files));
        ctx.request_repaint();
    });
}

fn finish(ctx: &egui::Context, doc: &mut OpenDocument, done: Vec<Cleaned>, said: &mut Vec<String>) {
    let mut failed = doc
        .redaction
        .marks
        .iter()
        .any(|mark| doc.assets.files.get_arc(&mark.asset).is_none())
        .then(|| "A file under a redaction box is missing".to_owned());
    let mut changed = false;
    for Cleaned {
        asset,
        from,
        result,
    } in done
    {
        let current = doc.assets.files.get_arc(&asset).cloned();
        let kept = doc.redaction.before.get(&asset).cloned();
        let ours = |c: &Bytes| {
            Arc::ptr_eq(c, &from) || kept.as_ref().is_some_and(|k| Arc::ptr_eq(c, &k.1))
        };
        let Some(current) = current.filter(ours) else {
            doc.redaction.settled = None;
            // The file was replaced while this ran, so it has to be done again.
            doc.redaction.seen = None;
            continue;
        };
        let (new, report) = match result {
            Ok(r) => r,
            Err(e) => {
                failed = Some(e);
                continue;
            }
        };
        if let Some((_, files)) = &mut doc.redaction.settled {
            files.insert(asset.clone(), Arc::clone(&new));
        }
        if Arc::ptr_eq(&new, &current) {
            continue;
        }
        if !report.words.is_empty() || !report.fields.is_empty() {
            let old = doc.notebook.outline.clone();
            let changed = pdf_redact::forget(&mut doc.notebook, &report);
            if changed && doc.redaction.outline.is_none() {
                doc.redaction.outline = Some(old);
            }
        }
        if kept.is_none() {
            // Pages are named as the notebook counts them.
            let named = doc.notebook.pages.iter().enumerate().filter(|(_, p)| {
                let of = p.pdf_asset.as_deref().unwrap_or("source.pdf") == asset;
                of && p
                    .pdf_page_index
                    .is_some_and(|i| report.pictures.contains(&i))
            });
            doc.redaction.pictures.extend(named.map(|(i, _)| i + 1));
        }
        replace(doc, asset.clone(), Arc::clone(&new));
        if Arc::ptr_eq(&new, &from) {
            doc.redaction.before.remove(&asset);
        } else {
            doc.redaction.before.insert(asset, (from, new));
        }
        changed = true;
    }
    if changed {
        show_again(ctx, doc);
    }
    if let Some(e) = failed {
        doc.redaction.drawn = 0;
        said.push(fill(
            "What is under the redaction boxes could not be removed. It is still in this notebook, which cannot be exported as a PDF: {e}",
            &[&crate::i18n::heard(&e)],
        ));
    }
}

fn tell(doc: &mut OpenDocument) -> String {
    let mut text = match std::mem::take(&mut doc.redaction.drawn) {
        1 => say("Checked: nothing is left under the box").to_owned(),
        n => fill("Checked: nothing is left under {n} boxes", &[&n]),
    };
    let mut add = |s: String| {
        text += ". ";
        text += &s;
    };
    for page in std::mem::take(&mut doc.redaction.pictures) {
        add(fill(
            "Page {n} is a picture now, because it could not be taken apart",
            &[&page],
        ));
    }
    let id = doc.notebook.id;
    let file = notebook_archive_path(id);
    // The file as it was goes into the history with the next save.
    if file.exists()
        || !snapshots::list_snapshots(&app_data_dir(), id).is_empty()
        || !recovery::snapshots(&file).is_empty()
    {
        add(
            say("Earlier versions in the history of this notebook and in backups still have it")
                .into(),
        );
    }
    text
}

fn replace(doc: &mut OpenDocument, name: String, bytes: Bytes) {
    // The next drawing comes from the new file.
    doc.textures.remove(&name);
    doc.texture_used.remove(&name);
    doc.pending_images.remove(&name);
    doc.failed_images.remove(&name);
    doc.thumb_images.remove(&name);
    doc.pending_thumb_images.remove(&name);
    doc.assets.files.insert_arc(name, bytes);
}

fn show_again(ctx: &egui::Context, doc: &mut OpenDocument) {
    Loader::global().cancel_doc(doc.notebook.id);
    doc.pdf_view = Default::default();
    let seen = doc.redaction.seen == Some(doc.notebook.revision);
    doc.notebook.touch();
    // There are no new boxes because of this change.
    if seen {
        doc.redaction.seen = Some(doc.notebook.revision);
    }
    doc.dirty = true;
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_box_has_no_label_until_somebody_types_one() {
        let ui = crate::ui::state::PdfOpsState::default();
        assert_eq!(ui.redact_overlay_text, "");
    }
}
