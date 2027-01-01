//! Unified WordCraft right inspector drawer.

use crate::engine::richtext::CharStyle;
use crate::engine::wordcraft::A11ySeverity;
use crate::engine::wordcraft::CitationSource;
use crate::engine::wordcraft::CitationStyle;
use crate::engine::wordcraft::CommentReply;
use crate::engine::wordcraft::DocBlock;
use crate::engine::wordcraft::DocComment;
use crate::engine::wordcraft::MailMergeTable;
use crate::engine::wordcraft::MarkupMode;
use crate::engine::wordcraft::RevisionKind;
use crate::engine::wordcraft::TabLeader;
use crate::engine::wordcraft::TabStop;
use crate::engine::wordcraft::WordCraftState;
use crate::engine::wordcraft::WordDocumentData;
use crate::engine::wordcraft::WordDrawer;
use crate::engine::wordcraft::check_accessibility_with_runs;
use crate::engine::wordcraft::collect_cross_ref_targets;
use crate::engine::wordcraft::envelope_text;
use crate::engine::wordcraft::format_bibliography;
use crate::engine::wordcraft::lookup_synonyms;
use crate::ui::icons::IconKind;
use crate::ui::icons::dark_icon_button;
use crate::ui::spoken::Tip as _;
use crate::ui::theme::*;
use crate::ui::widgets::all_caps_label;
use crate::ui::widgets::status_pill;
use crate::ui::widgets::tool_chip;
use egui::Align;
use egui::CornerRadius;
use egui::FontId;
use egui::Frame;
use egui::Margin;
use egui::RichText;
use egui::ScrollArea;
use egui::Stroke;
use egui::Ui;

/// The paragraph that holds line `line` of the flat text, and the place in it where the line starts.
pub(crate) fn block_of_line(
    word_data: &WordDocumentData,
    text: &str,
    line: usize,
) -> Option<(usize, usize)> {
    let at = text
        .split('\n')
        .take(line)
        .map(|l| l.chars().count() + 1)
        .sum::<usize>();
    word_data.block_at_char(at.min(text.chars().count()))
}

/// Keeps the blocks of a file to compare with, under names no picture of this document has, and
/// returns its words.
fn second_version(
    wc: &mut WordCraftState,
    text: &str,
    attrs: &[CharStyle],
    mut data: WordDocumentData,
    mut assets: crate::model::archive::NotebookAssets,
) -> String {
    data.ensure_blocks_with_attrs(text, &crate::engine::richtext::encode_runs(attrs));
    let mark = uuid::Uuid::new_v4().simple().to_string();
    for block in &mut data.blocks {
        if let DocBlock::Image { asset_key, .. } = block
            && let Some(bytes) = assets.files.materialize_lazy(asset_key)
        {
            *asset_key = format!("{mark}_{asset_key}");
            assets.files.insert(asset_key.clone(), bytes.to_vec());
        }
    }
    let words = data.flatten_blocks_to_flow();
    wc.compare_file = Some(std::sync::Arc::new((data.blocks, assets)));
    words
}

fn now_said() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

/// What a new comment is about: the paragraph, the first character, and the marked words. With
/// nothing marked it is the word at the cursor.
fn about(wc: &WordCraftState, blocks: &[DocBlock]) -> Option<(usize, usize, String)> {
    let (at, (a, b)) = match wc.cross_sel.filter(|c| c.spans_multiple_blocks()) {
        Some(cs) => (cs.ordered().0.0, (cs.ordered().0.1, usize::MAX)),
        None => (wc.active_block_idx, wc.active_sel),
    };
    let DocBlock::Paragraph { text, .. } = blocks.get(at)? else {
        return Some((at, 0, String::new()));
    };
    let chars: Vec<char> = text.chars().collect();
    let (mut a, mut b) = (a.min(chars.len()), b.min(chars.len()));
    if a == b {
        let inside = |c: &char| c.is_alphanumeric();
        a = chars[..a]
            .iter()
            .rposition(|c| !inside(c))
            .map_or(0, |i| i + 1);
        b = chars[b..]
            .iter()
            .position(|c| !inside(c))
            .map_or(chars.len(), |i| b + i);
    }
    Some((at, a, chars[a..b].iter().collect()))
}

/// Unified right-hand NSM Drawer operating directly on persisted `WordDocumentData`.
#[allow(clippy::too_many_arguments)]
pub fn show_word_drawer(
    ui: &mut Ui,
    doc_title: &str,
    author_name: &str,
    text: &str,
    attrs: &[CharStyle],
    paper_rgb: [u8; 3],
    _caret_char: usize,
    sel_excerpt: &str,
    avail_h: f32,
    word_data: &mut WordDocumentData,
    wc: &mut WordCraftState,
    insert_out: &mut Option<String>,
    replace_doc_out: &mut Option<Vec<DocBlock>>,
) -> bool {
    if wc.drawer == WordDrawer::None {
        return false;
    }
    let mut data_dirty = false;
    let header_title = match wc.drawer {
        WordDrawer::None => return false,
        WordDrawer::Comments => "COMMENTS",
        WordDrawer::Reviewing => "TRACK CHANGES",
        WordDrawer::Accessibility => "ACCESSIBILITY (WCAG)",
        WordDrawer::Sources => "CITATIONS & SOURCES",
        WordDrawer::MailMerge => "MAIL MERGE",
        WordDrawer::Compare => "COMPARE DOCUMENTS",
        WordDrawer::Thesaurus => "THESAURUS",
        WordDrawer::Paragraph => "PARAGRAPH & TABS",
        WordDrawer::CrossRef => "CROSS-REFERENCES",
        WordDrawer::Envelopes => "ENVELOPES & LABELS",
    };

    Frame::new()
        .fill(bg_panel())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0_f32, border_subtle()))
        .show(ui, |ui| {
            ui.set_width(276.0);
            ui.set_min_height((avail_h - 24.0).max(180.0));
            ui.horizontal(|ui| {
                all_caps_label(ui, header_title, 10.5, text_muted());
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if dark_icon_button(ui, IconKind::Close, false, crate::i18n::say("Close panel"), 24.0).clicked() { wc.drawer = WordDrawer::None; }
                });
            });
            ui.add_space(6.0);
            ScrollArea::vertical().id_salt(("wc_drawer_scroll", header_title)).max_height((avail_h - 76.0).max(140.0)).show(ui, |ui| {
                match wc.drawer {
                    WordDrawer::None => {}
                    WordDrawer::Comments => {
                        let about = about(wc, &word_data.blocks);
                        if let Some((.., words)) = about.as_ref().filter(|a| !a.2.is_empty()) {
                            ui.label(RichText::new(crate::i18n::fill("On: “{}”", &[&(crate::engine::memory_graph::safe_utf8_prefix(words.trim(), 48))])).size(11.0).italics().color(text_muted()));
                        }
                        ui.add(egui::TextEdit::multiline(&mut wc.draft_comment).desired_rows(2).desired_width(f32::INFINITY).hint_text(crate::i18n::say("Add a persistent review comment…")));
                        ui.add_space(4.0);
                        if crate::ui::nsm::button(ui, "wc_add_comment", Some(IconKind::Plus), crate::i18n::say("Post Comment"), crate::ui::nsm::ButtonVariant::Primary, 28.0).clicked()
                            && !wc.draft_comment.trim().is_empty()
                        {
                            let id = word_data.alloc_id();
                            let (at, from, words) = about.unwrap_or_default();
                            let new = DocComment {
                                id,
                                author: author_name.to_owned(),
                                anchor_excerpt: words,
                                body: wc.draft_comment.trim().to_owned(),
                                timestamp: now_said(),
                                char_offset: word_data.start_of(at) + from,
                                block_id: word_data.blocks.get(at).map_or(0, DocBlock::id),
                                ..Default::default()
                            };
                            word_data.comments.insert(0, new);
                            wc.draft_comment.clear();
                            data_dirty = true;
                        }
                        if !word_data.comments.is_empty() {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if tool_chip(ui, "Prev", false).clicked() {
                                    wc.active_comment_nav = wc.active_comment_nav.saturating_sub(1);
                                    if let Some(c) = word_data.comments.get(wc.active_comment_nav)
                                        && let Some(bi) = word_data.blocks.iter().position(|b| b.id() == c.block_id)
                                    {
                                        wc.focus_block_req = Some((bi, wc.comment_places.get(c.id).map_or(0, |r| r.end)));
                                    }
                                }
                                if tool_chip(ui, "Next", false).clicked() {
                                    wc.active_comment_nav = (wc.active_comment_nav + 1) % word_data.comments.len();
                                    if let Some(c) = word_data.comments.get(wc.active_comment_nav)
                                        && let Some(bi) = word_data.blocks.iter().position(|b| b.id() == c.block_id)
                                    {
                                        wc.focus_block_req = Some((bi, wc.comment_places.get(c.id).map_or(0, |r| r.end)));
                                    }
                                }
                                ui.label(RichText::new(format!("{}/{}", wc.active_comment_nav.min(word_data.comments.len() - 1) + 1, word_data.comments.len())).size(10.5).family(mono_family()).color(text_muted()));
                            });
                        }
                        ui.add_space(6.0);
                        let mut del_cid = None;
                        for c in &mut word_data.comments {
                            Frame::new().fill(fill_soft()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&c.author).size(11.5).strong().color(text_primary()));
                                    ui.label(RichText::new(crate::i18n::when::shown(&c.timestamp)).size(10.5).color(text_muted()));
                                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                        if dark_icon_button(ui, IconKind::Trash, false, crate::i18n::say("Delete comment"), 22.0).clicked() { del_cid = Some(c.id); }
                                        if tool_chip(ui, if c.resolved { crate::i18n::say("Reopen") } else { crate::i18n::say("Resolve") }, c.resolved).clicked() { c.resolved = !c.resolved; data_dirty = true; }
                                    });
                                });
                                if !c.anchor_excerpt.is_empty() {
                                    ui.label(RichText::new(format!("\u{201C}{}\u{201D}", c.anchor_excerpt)).size(10.5).italics().color(accent_ink()));
                                }
                                let body_rt = if c.resolved { RichText::new(&c.body).size(12.0).strikethrough().color(text_muted()) } else { RichText::new(&c.body).size(12.0).color(text_secondary()) };
                                ui.label(body_rt);
                                for r in &c.replies {
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(10.0);
                                        ui.vertical(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new(&r.author).size(11.0).strong().color(text_primary()));
                                                ui.label(RichText::new(crate::i18n::when::shown(&r.timestamp)).size(10.5).color(text_muted()));
                                            });
                                            ui.label(RichText::new(&r.body).size(12.0).color(text_secondary()));
                                        });
                                    });
                                }
                                match &mut wc.draft_reply {
                                    Some((id, words)) if *id == c.id => {
                                        ui.add(egui::TextEdit::multiline(words).desired_rows(1).desired_width(f32::INFINITY).hint_text(crate::i18n::say("Reply…")));
                                        let (mut send, mut stop) = (false, false);
                                        ui.horizontal(|ui| {
                                            send = tool_chip(ui, crate::i18n::say("Reply"), true).clicked() && !words.trim().is_empty();
                                            stop = tool_chip(ui, crate::i18n::say("Cancel"), false).clicked();
                                        });
                                        if send {
                                            c.replies.push(CommentReply {
                                                author: author_name.to_owned(),
                                                body: words.trim().to_owned(),
                                                timestamp: now_said(),
                                            });
                                            data_dirty = true;
                                        }
                                        if send || stop { wc.draft_reply = None; }
                                    }
                                    _ => {
                                        if tool_chip(ui, crate::i18n::say("Reply"), false).clicked() { wc.draft_reply = Some((c.id, String::new())); }
                                    }
                                }
                            });
                            ui.add_space(4.0);
                        }
                        if let Some(id) = del_cid { word_data.comments.retain(|c| c.id != id); data_dirty = true; }
                    }
                    WordDrawer::Reviewing => {
                        ui.horizontal_wrapped(|ui| {
                            if tool_chip(ui, if word_data.track_changes { crate::i18n::say("Tracking: On") } else { crate::i18n::say("Tracking: Off") }, word_data.track_changes).clicked() {
                                word_data.track_changes = !word_data.track_changes;
                                if word_data.track_changes && word_data.baseline_text.is_none() { word_data.start_tracking(); }
                                data_dirty = true;
                            }
                            for m in MarkupMode::ALL {
                                if tool_chip(ui, crate::i18n::say(m.label()), word_data.markup_mode == m).clicked() { word_data.markup_mode = m; data_dirty = true; }
                            }
                        });
                        ui.add_space(6.0);
                        let base = word_data.baseline_text.as_deref().unwrap_or(text);
                        let ctx = ui.ctx().clone();
                        let (revs, fresh) = wc.review_cache.get(base, text, author_name, "now", move || ctx.request_repaint());
                        let (mut accept_all, mut reject_all) = (false, false);
                        ui.horizontal_wrapped(|ui| {
                            accept_all = crate::ui::nsm::button(ui, "wc_accept_all", Some(IconKind::Check), crate::i18n::say("Accept All"), crate::ui::nsm::ButtonVariant::Primary, 26.0).clicked();
                            reject_all = crate::ui::nsm::button(ui, "wc_reject_all", Some(IconKind::Undo), crate::i18n::say("Reject All"), crate::ui::nsm::ButtonVariant::Secondary, 26.0).clicked();
                        });
                        ui.add_space(6.0);
                        if !fresh {
                            ui.label(RichText::new(crate::i18n::say("Comparing…")).size(12.0).color(text_muted()));
                        } else if revs.is_empty() {
                            ui.label(RichText::new(crate::i18n::say("No pending tracked changes.")).size(12.0).color(text_muted()));
                        } else {
                            ui.horizontal(|ui| {
                                if tool_chip(ui, "Prev Change", false).clicked() {
                                    wc.active_change_nav = wc.active_change_nav.saturating_sub(1);
                                    let line = revs[wc.active_change_nav.min(revs.len() - 1)].new_line;
                                    wc.focus_block_req = block_of_line(word_data, text, line);
                                }
                                if tool_chip(ui, "Next Change", false).clicked() {
                                    wc.active_change_nav = (wc.active_change_nav + 1) % revs.len();
                                    let line = revs[wc.active_change_nav].new_line;
                                    wc.focus_block_req = block_of_line(word_data, text, line);
                                }
                            });
                            ui.add_space(4.0);
                            let mut accept_one: Option<usize> = None;
                            let mut reject_one: Option<usize> = None;
                            for (ri, r) in revs.iter().enumerate() {
                                Frame::new().fill(fill_soft()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        status_pill(ui, &format!("{} · L{}", crate::i18n::say(r.kind.label()), r.new_line + 1), accent_color());
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if tool_chip(ui, "Reject", false).clicked() { reject_one = Some(ri); }
                                            if tool_chip(ui, "Accept", true).clicked() { accept_one = Some(ri); }
                                        });
                                    });
                                    if !r.before.is_empty() { ui.label(RichText::new(&r.before).size(11.5).strikethrough().color(ACCENT_DANGER)); }
                                    if !r.after.is_empty() { ui.label(RichText::new(&r.after).size(11.5).color(text_primary())); }
                                });
                                ui.add_space(4.0);
                            }
                            if let Some(idx) = accept_one {
                                word_data.accept_change(&revs[idx]);
                                data_dirty = true;
                            } else if let Some(idx) = reject_one {
                                *replace_doc_out = Some(word_data.without_change(&revs[idx]));
                                data_dirty = true;
                            }
                        }
                        if accept_all {
                            word_data.start_tracking();
                            data_dirty = true;
                        }
                        if reject_all && let Some(blocks) = word_data.without_changes() {
                            *replace_doc_out = Some(blocks);
                            data_dirty = true;
                        }
                    }
                    WordDrawer::Accessibility => {
                        let findings = check_accessibility_with_runs(text, attrs, paper_rgb, doc_title);
                        if findings.is_empty() {
                            status_pill(ui, crate::i18n::say("WCAG AA Passed · 0 issues"), status_success_text());
                        } else {
                            let noun = if findings.len() == 1 { crate::i18n::say("finding") } else { crate::i18n::say("findings") };
                            status_pill(ui, &format!("{} {noun}", findings.len()), status_warning());
                            ui.add_space(6.0);
                            for f in &findings {
                                let col = match f.severity { A11ySeverity::Error => ACCENT_DANGER, A11ySeverity::Warning => status_warning(), A11ySeverity::Tip => accent_color() };
                                Frame::new().fill(fill_soft()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        status_pill(ui, crate::i18n::say(f.severity.label()), col);
                                        ui.label(RichText::new(f.rule).size(12.0).strong().color(text_primary()));
                                    });
                                    ui.label(RichText::new(&f.detail).size(11.5).color(text_secondary()));
                                });
                                ui.add_space(4.0);
                            }
                        }
                    }
                    WordDrawer::Sources => {
                        ui.horizontal_wrapped(|ui| {
                            for st in CitationStyle::ALL {
                                if tool_chip(ui, crate::i18n::say(st.label()), word_data.citation_style == st).clicked() { word_data.citation_style = st; data_dirty = true; }
                            }
                        });
                        ui.add_space(6.0);
                        ui.add(crate::ui::theme::line_edit(&mut wc.draft_src_author).hint_text(crate::i18n::say("Author (Last, First)")).desired_width(f32::INFINITY));
                        ui.add(crate::ui::theme::line_edit(&mut wc.draft_src_title).hint_text(crate::i18n::say("Title")).desired_width(f32::INFINITY));
                        ui.horizontal(|ui| {
                            ui.add(crate::ui::theme::line_edit(&mut wc.draft_src_year).hint_text(crate::i18n::say("Year")).desired_width(64.0));
                            ui.add(crate::ui::theme::line_edit(&mut wc.draft_src_pub).hint_text(crate::i18n::say("Publisher")).desired_width(172.0));
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if crate::ui::nsm::button(ui, "wc_add_src", Some(IconKind::Plus), crate::i18n::say("Add Source"), crate::ui::nsm::ButtonVariant::Primary, 26.0).clicked()
                                && !wc.draft_src_title.trim().is_empty()
                            {
                                let id = word_data.alloc_id();
                                word_data.sources.push(CitationSource {
                                    id,
                                    author: wc.draft_src_author.trim().to_owned(),
                                    title: wc.draft_src_title.trim().to_owned(),
                                    year: wc.draft_src_year.trim().to_owned(),
                                    publisher: wc.draft_src_pub.trim().to_owned(),
                                    url: String::new(),
                                });
                                wc.draft_src_author.clear(); wc.draft_src_title.clear(); wc.draft_src_year.clear(); wc.draft_src_pub.clear();
                                data_dirty = true;
                            }
                            if tool_chip(ui, "Insert Bibliography", false).clicked() {
                                *insert_out = Some(format_bibliography(&word_data.sources, word_data.citation_style));
                            }
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            if tool_chip(ui, "Import .bib / .json…", false).tip("Import BibTeX or Zotero CSL-JSON").clicked()
                                && let Some(path) = rfd::FileDialog::new().add_filter(crate::i18n::say("Citations"), &["bib", "json"]).pick_file()
                                && let Ok(raw) = std::fs::read_to_string(&path)
                            {
                                let start_id = word_data.alloc_id();
                                let imported = if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("json")) {
                                    crate::engine::wordcraft_formats::import_csl_json(&raw, start_id).unwrap_or_default()
                                } else {
                                    crate::engine::wordcraft_formats::import_bibtex(&raw, start_id)
                                };
                                if !imported.is_empty() {
                                    word_data.next_id = word_data.next_id.max(start_id + imported.len() as u32);
                                    word_data.sources.extend(imported);
                                    data_dirty = true;
                                }
                            }
                            if tool_chip(ui, "Sync Zotero", false).tip("Fetch citations from Zotero Desktop local API (port 23119)").clicked() {
                                let start_id = word_data.alloc_id();
                                if let Ok(items) = crate::engine::wordcraft_formats::fetch_zotero_local_sources(start_id) && !items.is_empty() {
                                    word_data.next_id = word_data.next_id.max(start_id + items.len() as u32);
                                    word_data.sources.extend(items);
                                    data_dirty = true;
                                }
                            }
                        });
                        ui.add_space(6.0);
                        let mut del_sid = None;
                        for (idx, src) in word_data.sources.iter().enumerate() {
                            Frame::new().fill(fill_soft()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                                ui.label(RichText::new(&src.title).size(12.0).strong().color(text_primary()));
                                ui.label(RichText::new(format!("{} ({})", src.author, src.year)).size(11.0).color(text_muted()));
                                ui.horizontal(|ui| {
                                    if tool_chip(ui, &crate::i18n::fill("Cite {}", &[&(src.format_inline(word_data.citation_style, idx + 1))]), false).clicked() {
                                        *insert_out = Some(format!(" {}", src.format_inline(word_data.citation_style, idx + 1)));
                                    }
                                    if dark_icon_button(ui, IconKind::Trash, false, crate::i18n::say("Remove source"), 22.0).clicked() { del_sid = Some(src.id); }
                                });
                            });
                            ui.add_space(4.0);
                        }
                        if let Some(id) = del_sid { word_data.sources.retain(|s| s.id != id); data_dirty = true; }
                    }
                    WordDrawer::MailMerge => {
                        if word_data.mail_csv.is_empty() {
                            word_data.mail_csv = "FirstName,LastName,Email,Company\nAlex,Rivera,alex@example.com,Helvetia Lab\nLina,Keller,lina@example.com,Zurich Studio".to_owned();
                            wc.mail_table = MailMergeTable::from_csv(&word_data.mail_csv);
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(crate::i18n::say("CSV Recipients (saved with document)")).size(11.5).color(text_secondary()));
                            if tool_chip(ui, "Import .csv / .xlsx…", false).clicked()
                                && let Some(path) = rfd::FileDialog::new()
                                    .add_filter(crate::i18n::say("Recipient list"), &["csv", "xlsx", "xlsm", "xls"])
                                    .pick_file()
                                && let Ok(meta) = std::fs::metadata(&path)
                                && meta.len() <= 32 * 1024 * 1024
                                && let Ok(bytes) = std::fs::read(&path)
                            {
                                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                                let imported = if matches!(ext.as_str(), "xlsx" | "xlsm" | "xls") {
                                    crate::engine::workbook::sheets(&bytes)
                                        .ok()
                                        .and_then(|mut s| s.drain(..).next())
                                        .map(|(_, rows)| {
                                            rows.into_iter()
                                                .map(|row| {
                                                    row.into_iter()
                                                        .map(|cell| {
                                                            if cell.contains([',', '"', '\n', '\r']) {
                                                                format!("\"{}\"", cell.replace('"', "\"\""))
                                                            } else {
                                                                cell
                                                            }
                                                        })
                                                        .collect::<Vec<_>>()
                                                        .join(",")
                                                })
                                                .collect::<Vec<_>>()
                                                .join("\n")
                                        })
                                } else {
                                    Some(String::from_utf8_lossy(&bytes).into_owned())
                                };
                                if let Some(csv) = imported && !csv.trim().is_empty() {
                                    word_data.mail_csv = csv;
                                    wc.mail_table = MailMergeTable::from_csv(&word_data.mail_csv);
                                    wc.mail_record = 0;
                                    data_dirty = true;
                                }
                            }
                        });
                        if ui.add(egui::TextEdit::multiline(&mut word_data.mail_csv).desired_rows(5).desired_width(f32::INFINITY).font(FontId::monospace(11.0))).changed() {
                            wc.mail_table = MailMergeTable::from_csv(&word_data.mail_csv);
                            wc.mail_record = wc.mail_record.min(wc.mail_table.rows.len().saturating_sub(1));
                            data_dirty = true;
                        }
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            for hdr in &wc.mail_table.headers {
                                if tool_chip(ui, &format!("\u{00AB}{hdr}\u{00BB}"), false).clicked() { *insert_out = Some(format!("\u{00AB}{hdr}\u{00BB}")); }
                            }
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add(crate::ui::theme::line_edit(&mut wc.mail_filter_query).hint_text(crate::i18n::say("Filter recipients…")).desired_width(148.0));
                            if tool_chip(ui, if wc.mail_sort_asc { crate::i18n::say("Sort A→Z") } else { crate::i18n::say("Sort Z→A") }, wc.mail_sort_col.is_some()).clicked() {
                                if wc.mail_sort_col.is_none() { wc.mail_sort_col = Some(0); wc.mail_sort_asc = true; }
                                else { wc.mail_sort_asc = !wc.mail_sort_asc; }
                            }
                        });
                        if tool_chip(ui, "+ Insert IF Rule", false).tip("Insert conditional IF...THEN...ELSE merge rule").clicked() {
                            let f = wc.mail_table.headers.first().map(String::as_str).unwrap_or(crate::i18n::say("Company"));
                            *insert_out = Some(format!("{{{{IF {f} == \"\" THEN \"Valued Guest\" ELSE \"Partner\"}}}}"));
                        }
                        ui.add_space(4.0);
                        let filtered = wc.mail_table.filtered_indices(None, &wc.mail_filter_query, wc.mail_sort_col, wc.mail_sort_asc);
                        let row_cnt = filtered.len();
                        wc.mail_record = wc.mail_record.min(row_cnt.saturating_sub(1));
                        ui.horizontal(|ui| {
                            if tool_chip(ui, if wc.mail_preview { crate::i18n::say("Preview: On") } else { crate::i18n::say("Preview: Off") }, wc.mail_preview).clicked() { wc.mail_preview = !wc.mail_preview; }
                            if row_cnt > 0 {
                                if tool_chip(ui, "Prev", false).clicked() { wc.mail_record = wc.mail_record.saturating_sub(1); }
                                ui.label(RichText::new(format!("{}/{}", wc.mail_record + 1, row_cnt)).size(11.5).family(mono_family()));
                                if tool_chip(ui, "Next", false).clicked() { wc.mail_record = (wc.mail_record + 1) % row_cnt; }
                            }
                        });
                        if wc.mail_preview && let Some(&actual_idx) = filtered.get(wc.mail_record) {
                            ui.add_space(6.0);
                            let preview = wc.mail_table.render_record(text, actual_idx);
                            Frame::new().fill(fill_soft()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                                ui.label(RichText::new(crate::engine::memory_graph::safe_utf8_prefix(&preview, 360)).size(11.5).color(text_primary()));
                            });
                        }
                        ui.add_space(6.0);
                        if crate::ui::nsm::button(ui, "wc_finish_merge", Some(IconKind::Check), crate::i18n::say("Finish & Merge Filtered"), crate::ui::nsm::ButtonVariant::Primary, 28.0).clicked() && row_cnt > 0 {
                            *replace_doc_out = Some(word_data.merged_with(&wc.mail_table, &filtered));
                            wc.mail_preview = false;
                        }
                    }
                    WordDrawer::Compare => {
                        ui.horizontal_wrapped(|ui| {
                            if crate::ui::nsm::button(ui, "wc_cmp_file", Some(IconKind::Import), crate::i18n::say("Open .docx / .odt / .txt…"), crate::ui::nsm::ButtonVariant::Secondary, 26.0).clicked()
                                && let Some(path) = rfd::FileDialog::new().add_filter(crate::i18n::say("Documents"), &["docx", "odt", "txt", "md"]).pick_file()
                                && let Ok(meta) = std::fs::metadata(&path)
                                && meta.len() <= 32 * 1024 * 1024
                                && let Ok(bytes) = std::fs::read(&path)
                            {
                                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                                wc.compare_file = None;
                                wc.compare_text = match ext.as_str() {
                                    "docx" => match crate::engine::docx::from_docx_full(&bytes) {
                                        Ok((words, attrs, _, _, data, assets)) => second_version(wc, &words, &attrs, data, assets),
                                        Err(_) => String::new(),
                                    },
                                    "odt" => crate::engine::wordcraft::import_odt(&bytes).map(|(t, _)| t).unwrap_or_default(),
                                    _ => String::from_utf8_lossy(&bytes).into_owned(),
                                };
                            }
                            if !wc.compare_text.trim().is_empty() && tool_chip(ui, "Combine", true).tip("Load compared text as tracked revision").clicked() {
                                // Changes that are tracked already stay in the list with those of the other version.
                                if !word_data.track_changes || word_data.baseline_text.is_none() { word_data.start_tracking(); }
                                word_data.track_changes = true;
                                let file = wc.compare_file.as_ref().map(|f| f.0.as_slice());
                                *replace_doc_out = Some(word_data.combined_with(&wc.compare_text, file));
                                data_dirty = true;
                            }
                        });
                        ui.add_space(4.0);
                        ui.label(RichText::new(crate::i18n::say("Or paste revised text to compare:")).size(11.5).color(text_secondary()));
                        let edited = ui.add(egui::TextEdit::multiline(&mut wc.compare_text).desired_rows(5).desired_width(f32::INFINITY).hint_text(crate::i18n::say("Paste second version…")));
                        if edited.changed() { wc.compare_file = None; }
                        ui.add_space(6.0);
                        if !wc.compare_text.trim().is_empty() {
                            let ctx = ui.ctx().clone();
                            let (diffs, fresh) = wc.compare_cache.get(text, &wc.compare_text, author_name, "now", move || ctx.request_repaint());
                            if fresh {
                                status_pill(ui, &crate::i18n::fill("{} differences", &[&diffs.len()]), accent_color());
                            } else {
                                ui.label(RichText::new(crate::i18n::say("Comparing…")).size(12.0).color(text_muted()));
                            }
                            ui.add_space(4.0);
                            for d in diffs.iter() {
                                Frame::new().fill(fill_soft()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                                    status_pill(ui, &format!("{} · L{}", crate::i18n::say(d.kind.label()), if d.kind == RevisionKind::Delete { d.old_line } else { d.new_line } + 1), accent_color());
                                    if !d.before.is_empty() { ui.label(RichText::new(&d.before).size(11.0).strikethrough().color(ACCENT_DANGER)); }
                                    if !d.after.is_empty() { ui.label(RichText::new(&d.after).size(11.0).color(text_primary())); }
                                });
                                ui.add_space(4.0);
                            }
                        }
                    }
                    WordDrawer::Thesaurus => {
                        if wc.thesaurus_word.is_empty() && !sel_excerpt.trim().is_empty() {
                            wc.thesaurus_word = sel_excerpt.split_whitespace().next().unwrap_or("").to_owned();
                        }
                        ui.add(crate::ui::theme::line_edit(&mut wc.thesaurus_word).hint_text(crate::i18n::say("Look up synonyms…")).desired_width(f32::INFINITY));
                        ui.add_space(6.0);
                        let syns = lookup_synonyms(&wc.thesaurus_word);
                        if syns.is_empty() {
                            let word = wc.thesaurus_word.trim();
                            let msg = if word.is_empty() {
                                crate::i18n::say("Type a word to see synonyms.").to_owned()
                            } else {
                                crate::i18n::fill("No synonyms found for “{word}”.", &[&word])
                            };
                            ui.label(RichText::new(msg).size(11.5).color(text_muted()));
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                for &syn in syns {
                                    if tool_chip(ui, syn, false).clicked() { *insert_out = Some(syn.to_owned()); }
                                }
                            });
                        }
                    }
                    WordDrawer::Paragraph => {
                        let bi = wc.active_block_idx;
                        ui.label(RichText::new(crate::i18n::fill("Active Block #{}", &[&(bi + 1)])).size(12.0).strong().color(text_primary()));
                        ui.add_space(4.0);
                        if let Some(DocBlock::Paragraph { props, .. }) = word_data.blocks.get_mut(bi) {
                            let before = props.clone();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(crate::i18n::say("Align:")).size(11.5).color(text_secondary()));
                                for (lbl, val) in [("Auto", None), (crate::i18n::say("Left"), Some(0)), (crate::i18n::say("Center"), Some(1)), (crate::i18n::say("Right"), Some(2)), (crate::i18n::say("Justify"), Some(3))] {
                                    if tool_chip(ui, lbl, props.align == val).clicked() { props.align = val; }
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(crate::i18n::say("Style:")).size(11.5).color(text_secondary()));
                                for (lbl, hl) in [(crate::i18n::say("Body"), 0u8), ("H1", 1), ("H2", 2), ("H3", 3), ("Title", 4)] {
                                    if tool_chip(ui, lbl, props.heading_level == hl).clicked() { props.heading_level = hl; }
                                }
                            });
                            ui.add(crate::ui::widgets::LiquidSlider::new(&mut props.space_before_pt, 0.0..=36.0).suffix(" pt").text(crate::i18n::say("Before")));
                            let mut after_v = props.space_after_pt.unwrap_or(8.0);
                            if ui.add(crate::ui::widgets::LiquidSlider::new(&mut after_v, 0.0..=36.0).suffix(" pt").text(crate::i18n::say("After"))).changed() {
                                props.space_after_pt = Some(after_v);
                            }
                            ui.add(crate::ui::widgets::LiquidSlider::new(&mut props.indent_left_mm, 0.0..=40.0).suffix(" mm").text(crate::i18n::say("Left")));
                            ui.add(crate::ui::widgets::LiquidSlider::new(&mut props.indent_right_mm, 0.0..=40.0).suffix(" mm").text(crate::i18n::say("Right")));
                            ui.add(crate::ui::widgets::LiquidSlider::new(&mut props.first_line_mm, -30.0..=30.0).suffix(" mm").text(crate::i18n::say("First line")));
                            ui.horizontal_wrapped(|ui| {
                                if tool_chip(ui, crate::i18n::say("None"), props.first_line_mm.abs() < 0.05).clicked() { props.first_line_mm = 0.0; }
                                if tool_chip(ui, crate::i18n::say("First line"), (props.first_line_mm - 12.7).abs() < 0.1).clicked() { props.first_line_mm = 12.7; }
                                if tool_chip(ui, crate::i18n::say("Hanging"), (props.first_line_mm + 12.7).abs() < 0.1).clicked() { props.first_line_mm = -12.7; }
                            });
                            ui.checkbox(&mut props.keep_with_next, crate::i18n::say("Keep with next paragraph"));
                            ui.checkbox(&mut props.page_break_before, crate::i18n::say("Page break before"));
                            ui.checkbox(&mut props.quote_bar, crate::i18n::say("Left callout border"));
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(4.0);
                            all_caps_label(ui, "TAB STOP ALIGN & LEADER", 10.0, text_muted());
                            let cur_ts = props.tab_stops.first().copied().unwrap_or_default();
                            let has_ts = !props.tab_stops.is_empty();
                            ui.horizontal_wrapped(|ui| {
                                for al in 0u8..4 {
                                    if tool_chip(ui, TabStop::align_label(al), has_ts && cur_ts.align == al).clicked() {
                                        props.tab_stops = vec![TabStop { pos_mm: cur_ts.pos_mm, align: al, leader: cur_ts.leader }];
                                    }
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                for ldr in TabLeader::ALL {
                                    if tool_chip(ui, crate::i18n::say(ldr.label()), has_ts && cur_ts.leader == ldr).clicked() {
                                        if ldr == TabLeader::None {
                                            props.tab_stops.clear();
                                        } else {
                                            props.tab_stops = vec![TabStop { pos_mm: cur_ts.pos_mm, align: cur_ts.align, leader: ldr }];
                                        }
                                    }
                                }
                            });
                            if *props != before {
                                data_dirty = true;
                            }
                        } else {
                            ui.label(RichText::new(crate::i18n::say("Select a paragraph block to edit alignment, spacing, indents & tab leaders.")).size(11.5).color(text_muted()));
                        }
                    }
                    WordDrawer::CrossRef => {
                        let targets = collect_cross_ref_targets(&word_data.blocks);
                        if targets.is_empty() {
                            ui.label(RichText::new(crate::i18n::say("Add Headings, Bookmarks, Tables, Figures, or Equations to insert live cross-references.")).size(11.5).color(text_muted()));
                        } else {
                            for (label, insert_str) in targets {
                                Frame::new().fill(fill_soft()).corner_radius(CornerRadius::same(8)).inner_margin(Margin::same(8)).show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&label).size(11.5).color(text_primary()));
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            if tool_chip(ui, "Insert", true).clicked() {
                                                *insert_out = Some(format!(" {insert_str}"));
                                            }
                                        });
                                    });
                                });
                                ui.add_space(4.0);
                            }
                        }
                    }
                    WordDrawer::Envelopes => {
                        ui.label(RichText::new(crate::i18n::say("Return Address")).size(11.5).strong().color(text_primary()));
                        ui.add(egui::TextEdit::multiline(&mut wc.envelope_sender).desired_rows(3).desired_width(f32::INFINITY));
                        ui.add_space(6.0);
                        ui.label(RichText::new(crate::i18n::say("Delivery Address")).size(11.5).strong().color(text_primary()));
                        ui.add(egui::TextEdit::multiline(&mut wc.envelope_recipient).desired_rows(3).desired_width(f32::INFINITY));
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            if crate::ui::nsm::button(ui, "wc_ins_env", Some(IconKind::Plus), crate::i18n::say("Add Envelope"), crate::ui::nsm::ButtonVariant::Primary, 26.0).clicked() {
                                *insert_out = Some(envelope_text(&wc.envelope_sender, &wc.envelope_recipient));
                            }
                            if tool_chip(ui, "3×2 Label Sheet", false).clicked() {
                                let lbl = wc.envelope_recipient.trim();
                                let mut sheet = String::new();
                                for _ in 0..3 {
                                    sheet.push_str(&format!(
                                        "{lbl}  |  {lbl}\n────────────────────────────\n"
                                    ));
                                }
                                *insert_out = Some(sheet);
                            }
                        });
                    }
                }
            });
        });
    data_dirty
}
