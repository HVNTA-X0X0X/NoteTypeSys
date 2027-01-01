//! Opens and watches the user's own style sheet for Knowledge.

use std::time::{Instant, SystemTime};

use super::organize::style_file;
use super::state::NoteSysApp;
use crate::engine::knowledge_style::{parse, set};

const START: &str = "/* Your style for Knowledge. Save this file and look at the app.\n\
   Pages in the app use color and font-size of body, h1, h2 and h3.\n\
   A website made from Knowledge uses everything that you write here. */\n\n\
/*\nh1 { color: #0a84ff; font-size: 30px; }\nh2 { color: gray; }\nbody { font-size: 110%; }\n*/\n";

pub fn edit(app: &mut NoteSysApp) {
    let file = style_file();
    if !file.exists()
        && let Err(e) = std::fs::write(&file, START)
    {
        app.notify(crate::i18n::fill(
            "The style sheet could not be made: {e}",
            &[&e],
        ));
        return;
    }
    // As text, because a browser may be set to open style sheets.
    let shown = std::process::Command::new(crate::guard::system("notepad.exe"))
        .arg(&file)
        .spawn();
    if let Err(e) = shown {
        app.notify(crate::i18n::fill(
            "The style sheet could not be opened: {e}",
            &[&e],
        ));
    }
}

#[derive(Default)]
pub struct Watch {
    looked: Option<Instant>,
    changed: Option<SystemTime>,
}

/// Reads the file again when it was saved.
pub fn tick(ctx: &egui::Context, watch: &mut Watch) {
    if watch.looked.is_some_and(|t| t.elapsed().as_secs() < 2) {
        return;
    }
    watch.looked = Some(Instant::now());
    let changed = std::fs::metadata(style_file())
        .and_then(|m| m.modified())
        .ok();
    if changed != watch.changed {
        watch.changed = changed;
        set(parse(
            &std::fs::read_to_string(style_file()).unwrap_or_default(),
        ));
        ctx.request_repaint();
    }
}
