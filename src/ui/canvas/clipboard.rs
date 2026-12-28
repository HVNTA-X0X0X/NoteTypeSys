//! Copying and pasting on pages. What is copied here goes to Windows as a picture too, so that it
//! can be pasted into other programs. Pasted here again, it is the ink itself.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use egui::{Context, Event};

use super::{copy_selection, delete_selection, paste_clipboard};
use crate::ui::state::{ActiveTool, NoteSysApp};

/// The state of the clipboard of Windows after our own picture went there.
static OURS: AtomicU32 = AtomicU32::new(0);
/// The picture goes there at the end of the frame.
static ON_ITS_WAY: AtomicBool = AtomicBool::new(false);

fn state() -> u32 {
    // SAFETY: It takes no arguments and only reads a counter.
    unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

/// Call this once a frame, before anything is copied.
pub fn settle() {
    if ON_ITS_WAY.swap(false, Relaxed) {
        OURS.store(state(), Relaxed);
    }
}

/// Whether nothing else has been copied since, here or in another program.
fn is_ours() -> bool {
    ON_ITS_WAY.load(Relaxed) || OURS.load(Relaxed) == state()
}

/// Copies what the lasso holds on page `page`. `cut` takes it away as well.
pub fn copy(ctx: &Context, app: &mut NoteSysApp, tab: usize, page: usize, cut: bool) -> bool {
    let Some(doc) = app.open_docs.get_mut(tab) else {
        return false;
    };
    if doc.lasso.is_empty() || page >= doc.notebook.pages.len() {
        return false;
    }
    let picture =
        crate::engine::lasso::capture_png(&doc.lasso, &doc.notebook.pages[page], &doc.assets);
    app.clipboard = copy_selection(&doc.lasso, &doc.notebook.pages[page], &doc.assets);
    if let Some(p) = picture.ok().and_then(|p| image::load_from_memory(&p).ok()) {
        let p = p.to_rgba8();
        let size = [p.width() as usize, p.height() as usize];
        ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(size, p.as_raw()));
        ON_ITS_WAY.store(true, Relaxed);
    }
    if cut {
        doc.push_undo_snapshot(page);
        let mut sel = doc.lasso.clone();
        delete_selection(&mut sel, &mut doc.notebook.pages[page]);
        doc.lasso = sel;
        doc.invalidate_quadtree(page);
        doc.dirty = true;
        app.notify("Cut");
    } else {
        app.notify("Copied");
    }
    true
}

fn paste_ink(app: &mut NoteSysApp) {
    app.tips.count(crate::ui::tips::Tip::Elements);
    let clip = app.clipboard.clone();
    if let Some(doc) = app.active_doc_mut()
        && doc.active_page < doc.notebook.pages.len()
    {
        let p = doc.active_page;
        doc.push_undo_snapshot(p);
        doc.lasso = paste_clipboard(&clip, p, &mut doc.notebook.pages[p], 6.0, &mut doc.assets);
        doc.invalidate_quadtree(p);
        doc.dirty = true;
    }
    app.tools.active_tool = ActiveTool::Lasso;
}

/// Pastes onto the active page. Our own ink comes first, unless something was copied later.
/// `outside` always takes what Windows has.
pub fn paste(app: &mut NoteSysApp, outside: bool) {
    let c = &app.clipboard;
    let ink = !(c.tape.is_empty()
        && c.strokes.is_empty()
        && c.shapes.is_empty()
        && c.text_boxes.is_empty()
        && c.sticky_notes.is_empty()
        && c.images.is_empty());
    let own = ink && !outside && is_ours();
    if own || (!app.paste_system_clipboard_into_active_page() && ink) {
        paste_ink(app);
    }
}

/// Does what Ctrl+C, Ctrl+X and Ctrl+V ask for. The window hands them on as events, not as keys.
pub fn keys(ctx: &Context, app: &mut NoteSysApp) -> bool {
    let (copied, cut, pasted, outside) = ctx.input(|i| {
        let any = |f: fn(&Event) -> bool| i.events.iter().any(f);
        let key = i.modifiers.command && i.key_pressed(egui::Key::V);
        (
            any(|e| matches!(e, Event::Copy)),
            any(|e| matches!(e, Event::Cut)),
            key || any(|e| matches!(e, Event::Paste(_) | Event::PasteImage(_))),
            i.modifiers.shift,
        )
    });
    if pasted {
        paste(app, outside);
        return true;
    }
    if !(copied || cut) {
        return false;
    }
    let tab = app.active_tab;
    let page = app.open_docs.get(tab).map(|d| d.lasso.page_index);
    if page.is_some_and(|p| copy(ctx, app, tab, p, cut)) {
        return true;
    }
    if copied && !app.text_select.selected_text.trim().is_empty() {
        ctx.copy_text(app.text_select.selected_text.clone());
        app.notify("Copied text");
        return true;
    }
    false
}
