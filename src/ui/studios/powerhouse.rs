//! Phase-2 Powerhouse Studios (FSRS v5/Anki, STEM Lab, Mermaid, BibTeX, Outline, Mind-Map, Audio Studio, Global Snip).

use egui::{
    Align2, CornerRadius, FontId, Id, Rect, RichText, Sense, Stroke as EguiStroke, pos2, vec2,
};
use uuid::Uuid;

use crate::ui::state::NoteSysApp;
use crate::ui::theme::*;

// ============================================================================
// PHASE 2 POWERHOUSE STUDIO PANELS
// (FSRS v5 + Anki, STEM Lab, Mermaid Vector Studio, Zotero/BibTeX,
//  PDF Outline & Chapter Splitter, MarginNote Excerpt Mind-Map,
//  Audio Studio DSP/Trim/Split/Merge, Global Screen Snip -> Math/OCR)
// ============================================================================

const ID_STEM_LAB: &str = "power_stem_lab_sheet";
const ID_MERMAID: &str = "power_mermaid_studio_sheet";
const ID_BIBTEX: &str = "power_bibtex_manager_sheet";
const ID_OUTLINE_ED: &str = "power_outline_editor_sheet";
const ID_MINDMAP: &str = "power_excerpt_mindmap_sheet";
const ID_GLOBAL_SNIP: &str = "power_global_snip_sheet";

#[derive(Clone)]
struct StemLabState {
    open: bool,
    chem_eq: String,
    chem_eq_out: String,
    chem_formula: String,
    chem_mass_out: String,
    unit_val: String,
    unit_from: String,
    unit_to: String,
    unit_out: String,
    solid_kind: crate::engine::stem_tools::GeometrySolidKind,
    solid_r: f64,
    solid_h: f64,
}

impl Default for StemLabState {
    fn default() -> Self {
        Self {
            open: false,
            chem_eq: "Fe + O2 -> Fe2O3".to_owned(),
            chem_eq_out: String::new(),
            chem_formula: "C6H12O6".to_owned(),
            chem_mass_out: String::new(),
            unit_val: "36".to_owned(),
            unit_from: "km/h".to_owned(),
            unit_to: "m/s".to_owned(),
            unit_out: String::new(),
            solid_kind: crate::engine::stem_tools::GeometrySolidKind::Cylinder,
            solid_r: 3.0,
            solid_h: 5.0,
        }
    }
}

#[derive(Clone)]
struct MermaidState {
    open: bool,
    code: String,
}

impl Default for MermaidState {
    fn default() -> Self {
        Self {
            open: false,
            code: "flowchart TD\nA[Lecture Notes] --> B{Understand?}\nB -->|Yes| C((FSRS Review))\nB -->|No| D[Re-read Excerpt]".to_owned(),
        }
    }
}

#[derive(Clone)]
struct BibtexState {
    open: bool,
    bib_raw: String,
    draft_text: String,
    style: crate::engine::bibtex::CitationStyle,
    resolved_text: String,
    bibliography: String,
}

impl Default for BibtexState {
    fn default() -> Self {
        Self {
            open: false,
            bib_raw: "@article{vaswani2017,\n  author = {Vaswani, Ashish and Shazeer, Noam},\n  title = {Attention Is All You Need},\n  journal = {NeurIPS},\n  year = {2017}\n}".to_owned(),
            draft_text: "Modern sequence models build on self-attention [@vaswani2017].".to_owned(),
            style: crate::engine::bibtex::CitationStyle::Apa,
            resolved_text: String::new(),
            bibliography: String::new(),
        }
    }
}

#[derive(Clone, Default)]
struct OutlineEdState {
    open: bool,
    new_title: String,
    status: String,
}

#[derive(Clone, Default)]
struct MindMapUiState {
    open: bool,
    map: crate::engine::excerpt_mindmap::ExcerptMindMap,
    new_title: String,
    new_excerpt: String,
}

#[derive(Clone, Default)]
struct GlobalSnipState {
    open: bool,
    math_mode: bool,
    result: String,
    status: String,
}

pub fn open_stem_lab_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<StemLabState>(Id::unique(ID_STEM_LAB))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_STEM_LAB), st);
    });
}
pub fn open_mermaid_studio_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<MermaidState>(Id::unique(ID_MERMAID))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_MERMAID), st);
    });
}
pub fn open_bibtex_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<BibtexState>(Id::unique(ID_BIBTEX))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_BIBTEX), st);
    });
}
pub fn open_outline_editor_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<OutlineEdState>(Id::unique(ID_OUTLINE_ED))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_OUTLINE_ED), st);
    });
}
pub fn open_excerpt_mindmap_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<MindMapUiState>(Id::unique(ID_MINDMAP))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_MINDMAP), st);
    });
}
pub fn open_global_snip_sheet(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        let mut st = d
            .get_temp::<GlobalSnipState>(Id::unique(ID_GLOBAL_SNIP))
            .unwrap_or_default();
        st.open = true;
        d.insert_temp(Id::unique(ID_GLOBAL_SNIP), st);
    });
}

pub(super) fn show_phase2_powerhouse_sheets(ctx: &egui::Context, app: &mut NoteSysApp) {
    show_stem_lab_sheet(ctx, app);
    show_mermaid_studio_sheet(ctx, app);
    show_bibtex_sheet(ctx, app);
    show_outline_editor_sheet(ctx, app);
    show_excerpt_mindmap_sheet(ctx, app);
    show_global_snip_sheet(ctx, app);
}

fn show_stem_lab_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_STEM_LAB);
    let Some(mut st) = ctx.data(|d| d.get_temp::<StemLabState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut bake_solid = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "stem_utility_studio_sheet",
        "Chemistry, units and solids",
        "Close",
        580.0,
        520.0,
        |ui| {
            crate::ui::widgets::section_label(ui, "Chemical Equation Balancer & Molar Mass");
            ui.horizontal(|ui| {
                ui.add(crate::ui::theme::line_edit(&mut st.chem_eq).desired_width(280.0));
                if crate::ui::widgets::tool_chip(ui, "Balance", true).clicked() {
                    st.chem_eq_out =
                        match crate::engine::stem_tools::balance_chemical_equation(&st.chem_eq) {
                            Ok(s) => s,
                            Err(e) => crate::i18n::fill("Error: {e}", &[&e]),
                        };
                }
            });
            if !st.chem_eq_out.is_empty() {
                ui.label(
                    RichText::new(&st.chem_eq_out)
                        .size(13.0)
                        .family(semibold_family())
                        .color(accent_ink()),
                );
            }
            ui.horizontal(|ui| {
                ui.add(crate::ui::theme::line_edit(&mut st.chem_formula).desired_width(180.0));
                if crate::ui::widgets::tool_chip(ui, "Molar Mass", false).clicked() {
                    st.chem_mass_out = match crate::engine::stem_tools::molar_mass(&st.chem_formula)
                    {
                        Ok((m, _)) => crate::i18n::fill(
                            "{} = {m} g/mol",
                            &[&st.chem_formula, &format_args!("{:.3}", m)],
                        ),
                        Err(e) => crate::i18n::fill("Error: {e}", &[&e]),
                    };
                }
                if !st.chem_mass_out.is_empty() {
                    ui.label(
                        RichText::new(&st.chem_mass_out)
                            .size(12.0)
                            .color(text_secondary()),
                    );
                }
            });
            ui.add_space(8.0);
            crate::ui::widgets::section_label(ui, "Physics & Engineering Unit Converter");
            ui.horizontal(|ui| {
                ui.add(crate::ui::theme::line_edit(&mut st.unit_val).desired_width(70.0));
                ui.add(crate::ui::theme::line_edit(&mut st.unit_from).desired_width(64.0));
                ui.label("→");
                ui.add(crate::ui::theme::line_edit(&mut st.unit_to).desired_width(64.0));
                if crate::ui::widgets::tool_chip(ui, "Convert", true).clicked() {
                    let v = st.unit_val.trim().parse::<f64>().unwrap_or(0.0);
                    st.unit_out = match crate::engine::stem_tools::convert_unit(
                        v,
                        &st.unit_from,
                        &st.unit_to,
                    ) {
                        Ok(r) => format!("{r:.4} {}", st.unit_to),
                        Err(e) => crate::i18n::fill("Error: {e}", &[&e]),
                    };
                }
                if !st.unit_out.is_empty() {
                    ui.label(RichText::new(&st.unit_out).strong().color(accent_ink()));
                }
            });
            ui.add_space(8.0);
            crate::ui::widgets::section_label(ui, "Interactive 3D Geometry Solids");
            ui.horizontal_wrapped(|ui| {
                for k in crate::engine::stem_tools::GeometrySolidKind::ALL {
                    if crate::ui::widgets::tool_chip(
                        ui,
                        crate::i18n::say(k.label()),
                        st.solid_kind == k,
                    )
                    .clicked()
                    {
                        st.solid_kind = k;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::i18n::say("Radius / Side:"));
                ui.add(
                    egui::DragValue::new(&mut st.solid_r)
                        .speed(0.1)
                        .range(0.1..=100.0),
                );
                ui.label(crate::i18n::say("Height:"));
                ui.add(
                    egui::DragValue::new(&mut st.solid_h)
                        .speed(0.1)
                        .range(0.1..=100.0),
                );
            });
            let (vol, sa) =
                crate::engine::stem_tools::solid_metrics(st.solid_kind, st.solid_r, st.solid_h);
            ui.label(
                RichText::new(crate::i18n::fill(
                    "Volume = {vol} u³ · Surface Area = {sa} u²",
                    &[&format_args!("{:.3}", vol), &format_args!("{:.3}", sa)],
                ))
                .size(12.5)
                .family(semibold_family())
                .color(accent_ink()),
            );
            if crate::ui::widgets::tool_chip(ui, "Insert 3D Solid onto Page", true).clicked() {
                bake_solid = true;
            }
        },
    );
    let pen_col = app.tools.active_pen_color();
    if bake_solid && let Some(doc) = app.active_doc_mut() {
        let p = doc.active_page;
        let shapes = crate::engine::stem_tools::bake_solid_to_shapes(
            st.solid_kind,
            (32.0, 36.0),
            48.0,
            pen_col,
        );
        if let Some(pg) = doc.notebook.pages.get_mut(p) {
            pg.shapes.extend(shapes);
            pg.bump_shape();
            doc.notebook.touch();
            doc.dirty = true;
            app.notify(crate::i18n::fill(
                "Inserted 3D {} diagram onto page",
                &[&crate::i18n::say(st.solid_kind.label())],
            ));
        }
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_mermaid_studio_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_MERMAID);
    let Some(mut st) = ctx.data(|d| d.get_temp::<MermaidState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let diagram = crate::engine::mermaid_render::parse_and_layout_mermaid(&st.code);
    let mut bake = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "mermaid_vector_studio_sheet",
        "Diagram from text",
        "Close",
        620.0,
        520.0,
        |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut st.code)
                    .code_editor()
                    .desired_rows(5)
                    .desired_width(ui.available_width()),
            );
            ui.add_space(6.0);
            let (pr, _) = ui
                .allocate_exact_size(vec2(ui.available_width().max(300.0), 210.0), Sense::hover());
            let p = ui.painter_at(pr);
            p.rect_filled(pr, CornerRadius::same(8), card_fill());
            p.rect_stroke(
                pr,
                CornerRadius::same(8),
                EguiStroke::new(1.0_f32, border_subtle()),
                egui::StrokeKind::Inside,
            );
            let scale = 2.4_f32;
            let o = pr.min + vec2(18.0, 18.0);
            for e in &diagram.edges {
                if let (Some(a), Some(b)) = (diagram.nodes.get(e.from), diagram.nodes.get(e.to)) {
                    let pa = o + vec2((a.x_mm + a.w_mm * 0.5) * scale, (a.y_mm + a.h_mm) * scale);
                    let pb = o + vec2((b.x_mm + b.w_mm * 0.5) * scale, b.y_mm * scale);
                    p.line_segment([pa, pb], EguiStroke::new(1.6_f32, text_secondary()));
                }
            }
            for n in &diagram.nodes {
                let nr = Rect::from_min_size(
                    o + vec2(n.x_mm * scale, n.y_mm * scale),
                    vec2(n.w_mm * scale, n.h_mm * scale),
                );
                p.rect_filled(
                    nr,
                    CornerRadius::same(4),
                    accent_color().gamma_multiply(0.16),
                );
                p.rect_stroke(
                    nr,
                    CornerRadius::same(4),
                    EguiStroke::new(1.4_f32, accent_color()),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    nr.center(),
                    Align2::CENTER_CENTER,
                    &n.label,
                    FontId::proportional(11.0),
                    text_primary(),
                );
            }
            ui.add_space(6.0);
            if crate::ui::widgets::tool_chip(ui, "Bake Diagram onto Active Page", true).clicked() {
                bake = true;
            }
        },
    );
    if bake && let Some(doc) = app.active_doc_mut() {
        let p = doc.active_page;
        let (shapes, boxes) =
            crate::engine::mermaid_render::bake_mermaid_to_canvas(&diagram, (20.0, 26.0));
        if let Some(pg) = doc.notebook.pages.get_mut(p) {
            pg.shapes.extend(shapes);
            pg.text_boxes.extend(boxes);
            pg.bump_shape();
            doc.notebook.touch();
            doc.dirty = true;
            app.notify("Baked native Mermaid flowchart onto page");
        }
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_bibtex_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_BIBTEX);
    let Some(mut st) = ctx.data(|d| d.get_temp::<BibtexState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "bibtex_citation_manager_sheet",
        "Citations",
        "Close",
        600.0,
        520.0,
        |ui| {
            ui.horizontal(|ui| {
                for s in crate::engine::bibtex::CitationStyle::ALL {
                    if crate::ui::widgets::tool_chip(ui, crate::i18n::say(s.label()), st.style == s)
                        .clicked()
                    {
                        st.style = s;
                    }
                }
                if crate::ui::widgets::tool_chip(ui, "Resolve & Format", true).clicked() {
                    let entries = crate::engine::bibtex::parse_bibtex(&st.bib_raw);
                    let (t, b) = crate::engine::bibtex::resolve_citations_in_text(
                        &st.draft_text,
                        &entries,
                        st.style,
                    );
                    st.resolved_text = t;
                    st.bibliography = b;
                }
            });
            ui.label(
                RichText::new(crate::i18n::say("BibTeX (.bib) library:"))
                    .size(11.5)
                    .color(text_secondary()),
            );
            ui.add(
                egui::TextEdit::multiline(&mut st.bib_raw)
                    .code_editor()
                    .desired_rows(5)
                    .desired_width(ui.available_width()),
            );
            ui.label(
                RichText::new(crate::i18n::say("Text with [@key] citations:"))
                    .size(11.5)
                    .color(text_secondary()),
            );
            ui.add(
                egui::TextEdit::multiline(&mut st.draft_text)
                    .desired_rows(2)
                    .desired_width(ui.available_width()),
            );
            if !st.resolved_text.is_empty() {
                ui.separator();
                ui.label(
                    RichText::new(&st.resolved_text)
                        .size(12.5)
                        .color(text_primary()),
                );
                ui.label(
                    RichText::new(&st.bibliography)
                        .size(11.5)
                        .color(text_secondary()),
                );
                if crate::ui::widgets::tool_chip(ui, "Copy References", false).clicked() {
                    ui.ctx().copy_text(format!(
                        "{}\n\nReferences\n{}",
                        st.resolved_text, st.bibliography
                    ));
                    app.notify("Copied formatted citations & bibliography");
                }
            }
        },
    );
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_outline_editor_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_OUTLINE_ED);
    let Some(mut st) = ctx.data(|d| d.get_temp::<OutlineEdState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut add_req = false;
    let mut del_idx: Option<usize> = None;
    let mut split_req = false;
    let cur_items = app
        .active_doc()
        .map(|d| d.notebook.outline.clone())
        .unwrap_or_default();
    let active_p = app.active_doc().map_or(0, |d| d.active_page);

    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "pdf_outline_editor_sheet",
        "PDF outline",
        "Close",
        520.0,
        440.0,
        |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut st.new_title)
                        .desired_width(220.0)
                        .hint_text(crate::i18n::fill(
                            "Bookmark title for Page {}…",
                            &[&(active_p + 1)],
                        )),
                );
                if crate::ui::widgets::tool_chip(ui, "+ Add Bookmark", true).clicked()
                    && !st.new_title.trim().is_empty()
                {
                    add_req = true;
                }
                if crate::ui::widgets::tool_chip(ui, "Split by Chapters", false).clicked() {
                    split_req = true;
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    if cur_items.is_empty() {
                        ui.label(
                            RichText::new(crate::i18n::say("No outline chapters yet."))
                                .color(text_muted()),
                        );
                    }
                    for (i, item) in cur_items.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("p.{} — {}", item.page_index + 1, item.title));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button(crate::i18n::say("Remove")).clicked() {
                                        del_idx = Some(i);
                                    }
                                },
                            );
                        });
                    }
                });
            if !st.status.is_empty() {
                ui.label(RichText::new(&st.status).size(11.5).color(accent_ink()));
            }
        },
    );

    if add_req && let Some(doc) = app.active_doc_mut() {
        let t = st.new_title.trim().to_owned();
        let p = doc.active_page;
        crate::engine::pdf_outline_ops::add_outline_entry(&mut doc.notebook, t, p);
        doc.dirty = true;
        st.new_title.clear();
    }
    if let Some(i) = del_idx
        && let Some(doc) = app.active_doc_mut()
        && i < doc.notebook.outline.len()
    {
        doc.notebook.outline.remove(i);
        doc.notebook.touch();
        doc.dirty = true;
    }
    if split_req {
        let chapters = app.active_doc().map(|d| {
            (
                crate::engine::pdf_outline_ops::split_notebook_by_outline(&d.notebook),
                d.assets.clone(),
            )
        });
        if let Some((nbs, assets)) = chapters {
            let cnt = nbs.len();
            for nb in nbs {
                app.create_and_open_notebook(nb, assets.clone());
            }
            st.status = crate::i18n::fill("Split document into {cnt} chapter notebook(s)", &[&cnt]);
            app.notify(st.status.clone());
        }
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_excerpt_mindmap_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_MINDMAP);
    let Some(mut st) = ctx.data(|d| d.get_temp::<MindMapUiState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut jump_to: Option<(Uuid, usize)> = None;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "excerpt_mindmap_sheet",
        "Mind map of excerpts",
        "Close",
        640.0,
        520.0,
        |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    crate::ui::theme::line_edit(&mut st.new_title)
                        .desired_width(140.0)
                        .hint_text(crate::i18n::say("Concept title…")),
                );
                ui.add(
                    crate::ui::theme::line_edit(&mut st.new_excerpt)
                        .desired_width(220.0)
                        .hint_text(crate::i18n::say("Key excerpt from current page…")),
                );
                if crate::ui::widgets::tool_chip(ui, "+ Link Current Page", true).clicked()
                    && let Some(doc) = app.active_doc()
                {
                    let parent = st.map.nodes.last().map(|n| n.id);
                    let t = if st.new_title.trim().is_empty() {
                        crate::i18n::fill("Page {} Concept", &[&(doc.active_page + 1)])
                    } else {
                        st.new_title.trim().to_owned()
                    };
                    st.map.add_excerpt(
                        t,
                        st.new_excerpt.trim(),
                        doc.notebook.id,
                        doc.active_page,
                        parent,
                    );
                    st.new_title.clear();
                    st.new_excerpt.clear();
                }
            });
            ui.add_space(6.0);
            let (mr, _) = ui
                .allocate_exact_size(vec2(ui.available_width().max(320.0), 360.0), Sense::hover());
            let p = ui.painter_at(mr);
            p.rect_filled(mr, CornerRadius::same(8), card_fill());
            p.rect_stroke(
                mr,
                CornerRadius::same(8),
                EguiStroke::new(1.0_f32, border_subtle()),
                egui::StrokeKind::Inside,
            );
            // Edges
            for node in &st.map.nodes {
                if let Some(pid) = node.parent_id
                    && let Some(parent) = st.map.nodes.iter().find(|n| n.id == pid)
                {
                    let a = mr.min + vec2(parent.x + 85.0, parent.y + 30.0);
                    let b = mr.min + vec2(node.x + 85.0, node.y + 30.0);
                    p.line_segment([a, b], EguiStroke::new(1.5_f32, text_muted()));
                }
            }
            // Interactive draggable & jumpable cards
            for i in 0..st.map.nodes.len() {
                let n = &st.map.nodes[i];
                let cr = Rect::from_min_size(mr.min + vec2(n.x, n.y), vec2(170.0, 62.0));
                let resp = ui.interact(cr, Id::unique(("mm_node", n.id)), Sense::click_and_drag());
                let c = n.color.to_egui();
                p.rect_filled(cr, CornerRadius::same(8), c.gamma_multiply(0.16));
                p.rect_stroke(
                    cr,
                    CornerRadius::same(8),
                    EguiStroke::new(1.4_f32, c),
                    egui::StrokeKind::Inside,
                );
                p.text(
                    pos2(cr.left() + 8.0, cr.top() + 14.0),
                    Align2::LEFT_CENTER,
                    &n.title,
                    FontId::new(11.5, semibold_family()),
                    text_primary(),
                );
                p.text(
                    pos2(cr.left() + 8.0, cr.top() + 34.0),
                    Align2::LEFT_CENTER,
                    format!("p.{} · {}", n.source_page_index + 1, n.excerpt),
                    FontId::proportional(10.0),
                    text_secondary(),
                );
                if resp.dragged() {
                    let d = resp.drag_delta();
                    st.map.nodes[i].x = (st.map.nodes[i].x + d.x).clamp(8.0, mr.width() - 178.0);
                    st.map.nodes[i].y = (st.map.nodes[i].y + d.y).clamp(8.0, mr.height() - 70.0);
                } else if resp.clicked() {
                    jump_to = Some((
                        st.map.nodes[i].source_notebook_id,
                        st.map.nodes[i].source_page_index,
                    ));
                }
            }
        },
    );
    if let Some((nb_id, p_idx)) = jump_to
        && let Some(ti) = app.open_docs.iter().position(|d| d.notebook.id == nb_id)
    {
        app.active_tab = ti;
        app.open_docs[ti].jump_to_page_with_history(p_idx);
        app.notify(crate::i18n::fill(
            "Jumped to source excerpt on Page {}",
            &[&(p_idx + 1)],
        ));
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}

fn show_global_snip_sheet(ctx: &egui::Context, app: &mut NoteSysApp) {
    let id = Id::unique(ID_GLOBAL_SNIP);
    let Some(mut st) = ctx.data(|d| d.get_temp::<GlobalSnipState>(id)) else {
        return;
    };
    if !st.open {
        return;
    }
    let mut capture_now = false;
    let mut insert_box = false;
    let out = crate::ui::widgets::settings_sheet(
        ctx,
        "global_screen_snip_sheet",
        "Read from the screen",
        "Close",
        520.0,
        360.0,
        |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.math_mode, crate::i18n::say("It is a formula"));
                if crate::ui::widgets::tool_chip(ui, "Read the screen", true).clicked() {
                    capture_now = true;
                }
            });
            ui.add_space(6.0);
            ui.add(
                egui::TextEdit::multiline(&mut st.result)
                    .desired_rows(5)
                    .desired_width(ui.available_width())
                    .hint_text(crate::i18n::say(
                        "Captured LaTeX or OCR text will appear here…",
                    )),
            );
            ui.horizontal(|ui| {
                if crate::ui::widgets::tool_chip(
                    ui,
                    "Insert onto Active Page",
                    !st.result.trim().is_empty(),
                )
                .clicked()
                    && !st.result.trim().is_empty()
                {
                    insert_box = true;
                }
                if !st.status.is_empty() {
                    ui.label(RichText::new(&st.status).size(11.5).color(accent_ink()));
                }
            });
        },
    );

    if capture_now {
        match crate::engine::excerpt_mindmap::capture_primary_screen_png().and_then(|png| {
            crate::ocr::recognize_selection_crop(
                &png,
                &app.tools.recognition_language,
                st.math_mode,
            )
        }) {
            Ok(txt) => {
                st.result = txt;
                st.status = crate::i18n::say("Captured & recognized locally").to_owned();
            }
            Err(e) => st.status = crate::i18n::heard(&e).into_owned(),
        }
    }
    let pen_col = app.tools.active_pen_color();
    if insert_box && let Some(doc) = app.active_doc_mut() {
        let p = doc.active_page;
        if let Some(pg) = doc.notebook.pages.get_mut(p) {
            pg.text_boxes.push(crate::model::ink::TextBox {
                x: 22.0,
                y: 26.0,
                width: 150.0,
                height: 28.0,
                text: st.result.clone(),
                font_size_pt: 12.0,
                color: pen_col,
                ..Default::default()
            });
            pg.bump_dirty();
            doc.notebook.touch();
            doc.dirty = true;
            app.notify("Inserted captured snippet onto active page");
        }
    }
    if out.done || out.cancel {
        st.open = false;
    }
    ctx.data_mut(|d| d.insert_temp(id, st));
}
