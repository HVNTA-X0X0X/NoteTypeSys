//! Knowledge: the sidebar, the top bar, home, the page editor, databases, the graph and the trash.
//!
//! Everything lives in `knowledge_space.json` in the app's data folder and never touches documents.
//! The other screens have files of their own: `calendar`, `knowledge_journal`, `knowledge_canvas`,
//! `knowledge_tiles` and `knowledge_search`.

mod databases;
mod dialogs;
mod graph;
mod page;
mod panels;
mod sidebar;
mod topbar;

use crate::i18n::Said as _;
pub(super) use databases::*;
pub(crate) use dialogs::*;
use graph::*;
pub(super) use page::*;
use panels::*;
pub(super) use sidebar::*;
use topbar::*;

use std::collections::{BTreeMap, HashSet};

use chrono::{Local, NaiveDate, Timelike, Utc};
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key, Layout, Margin, Mesh,
    Pos2, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use uuid::Uuid;

use crate::engine::knowledge_blocks as tree;
use crate::engine::knowledge_db::{DbReader, DbView};
use crate::engine::knowledge_standalone::{
    BaseViewMode, CategoryTint, DbAutoAction, DbAutoTrigger, DbAutomation, KnowledgeBase,
    KnowledgeEvent, KnowledgeNote, KnowledgeSection, KnowledgeSpace, MermaidNodeShape, NotionBlock,
    NotionBlockKind, NotionCover, NotionPageFont, NotionTemplate, PageComment, PeekMode,
    expand_inline_shorthands, next_number, parse_mermaid_flowchart,
};

use crate::engine::knowledge_vault::Imported;
use notesys_design_system::nsm::{ButtonSize, TypeRole};

use super::block_keys;
use super::icons::IconKind;
use super::knowledge_blocks as blocks_ui;
use super::knowledge_db as db;
use super::knowledge_db_views as views;
use super::knowledge_panes as panes;
use super::library_view::{self, SidebarAction};
use super::nsm::{self, ButtonVariant};
use super::state::NoteSysApp;
use super::surfaces::{self, Elevation};
use super::theme::*;

/// Page margin that holds the hover handles of a block.
const GUTTER_W: f32 = 56.0;
const PROP_NAME_W: f32 = 120.0;
/// Heading size of a whole screen, as in the library.
pub(super) const SCREEN_TITLE: f32 = 32.0;
pub(super) const SCREEN_MARGIN: Margin = Margin::symmetric(24, 20);

const PAGE_ICONS: [&str; 16] = [
    "◆", "◈", "◇", "★", "✦", "◷", "✎", "▤", "⊞", "⚡", "◉", "⌘", "∑", "♪", "✿", "⚑",
];

#[inline]
fn rgb_a(rgb: [u8; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a)
}

#[inline]
pub(super) fn tint_colors(tint: CategoryTint, dark: bool) -> (Color32, Color32, Color32) {
    let (fill, bar, txt) = if dark {
        tint.dark_palette()
    } else {
        tint.light_palette()
    };
    (rgb_a(fill, 255), rgb_a(bar, 255), rgb_a(txt, 255))
}

fn page_font_family(font: NotionPageFont, bold: bool) -> FontFamily {
    match font {
        NotionPageFont::Mono => mono_family(),
        NotionPageFont::Sans | NotionPageFont::Serif => {
            if bold {
                semibold_family()
            } else {
                FontFamily::Proportional
            }
        }
    }
}

#[inline]
fn blend_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8,
    ]
}

/// Studio-grade atmospheric mesh gradient cover banner (single GPU quad-mesh + luminous
/// radial orbs + subtle top-edge sheen + seamless bottom fade into workspace canvas).
pub(super) fn paint_cover_banner(
    painter: &egui::Painter,
    rect: Rect,
    cover: NotionCover,
    radius: CornerRadius,
) {
    let Some((top, bot)) = cover.gradient() else {
        return;
    };
    let clip = painter.with_clip_rect(rect);
    let mid = blend_rgb(top, bot, 0.45);
    let lift_tr = blend_rgb(top, [255, 255, 255], 0.16);
    let deep_bl = blend_rgb(bot, [8, 10, 16], 0.28);

    // Base rounded fill ensures clean corner silhouette when `radius` is non-zero
    clip.rect_filled(rect, radius, rgb_a(mid, 255));

    // Smooth hardware-interpolated 4-corner diagonal mesh (zero banding!)
    let inner = if radius == CornerRadius::ZERO {
        rect
    } else {
        rect.shrink(1.0)
    };
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(4);
    mesh.indices.reserve(6);
    mesh.vertices.push(egui::epaint::Vertex {
        pos: inner.left_top(),
        uv: egui::epaint::WHITE_UV,
        color: rgb_a(top, 255),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: inner.right_top(),
        uv: egui::epaint::WHITE_UV,
        color: rgb_a(lift_tr, 255),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: inner.right_bottom(),
        uv: egui::epaint::WHITE_UV,
        color: rgb_a(bot, 255),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: inner.left_bottom(),
        uv: egui::epaint::WHITE_UV,
        color: rgb_a(deep_bl, 255),
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    clip.add(Shape::mesh(mesh));

    // Soft atmospheric mesh orbs for Apple/Notion studio depth
    let orb1_c = pos2(
        rect.left() + rect.width() * 0.22,
        rect.top() + rect.height() * 0.28,
    );
    let orb2_c = pos2(
        rect.left() + rect.width() * 0.78,
        rect.top() + rect.height() * 0.65,
    );
    let r1 = rect.height().max(48.0) * 1.15;
    let r2 = rect.height().max(48.0) * 0.95;
    clip.circle_filled(orb1_c, r1, Color32::from_white_alpha(20));
    clip.circle_filled(orb1_c, r1 * 0.55, Color32::from_white_alpha(18));
    clip.circle_filled(orb2_c, r2, rgb_a(lift_tr, 32));
    clip.circle_filled(orb2_c, r2 * 0.48, Color32::from_white_alpha(16));

    // Subtle bottom fade vignette so full-bleed page covers melt cleanly into the dark/light canvas
    if radius == CornerRadius::ZERO {
        let bg = bg_library_main();
        let fade_h = (rect.height() * 0.42).min(64.0);
        let fade_rect = Rect::from_min_max(
            pos2(rect.left(), rect.bottom() - fade_h),
            rect.right_bottom(),
        );
        let mut fmesh = Mesh::default();
        fmesh.vertices.push(egui::epaint::Vertex {
            pos: fade_rect.left_top(),
            uv: egui::epaint::WHITE_UV,
            color: Color32::TRANSPARENT,
        });
        fmesh.vertices.push(egui::epaint::Vertex {
            pos: fade_rect.right_top(),
            uv: egui::epaint::WHITE_UV,
            color: Color32::TRANSPARENT,
        });
        fmesh.vertices.push(egui::epaint::Vertex {
            pos: fade_rect.right_bottom(),
            uv: egui::epaint::WHITE_UV,
            color: bg,
        });
        fmesh.vertices.push(egui::epaint::Vertex {
            pos: fade_rect.left_bottom(),
            uv: egui::epaint::WHITE_UV,
            color: bg,
        });
        fmesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        clip.add(Shape::mesh(fmesh));
    }
}

/// Paint a crisp soft horizontal left-cast drop shadow along a slide-over drawer edge.
fn paint_left_edge_shadow(painter: &egui::Painter, edge_x: f32, y_range: egui::Rangef) {
    let w = 22.0_f32;
    let r = Rect::from_min_max(pos2(edge_x - w, y_range.min), pos2(edge_x, y_range.max));
    let mut mesh = Mesh::default();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: r.left_top(),
        uv: egui::epaint::WHITE_UV,
        color: Color32::TRANSPARENT,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: r.right_top(),
        uv: egui::epaint::WHITE_UV,
        color: surfaces::SHADOW,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: r.right_bottom(),
        uv: egui::epaint::WHITE_UV,
        color: surfaces::SHADOW,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: r.left_bottom(),
        uv: egui::epaint::WHITE_UV,
        color: Color32::TRANSPARENT,
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

pub(super) fn status_pill_color(status: &str) -> Color32 {
    match status.to_ascii_lowercase().as_str() {
        "done" | "complete" | "completed" => status_success(),
        "in progress" | "active" | "doing" | "reading" => accent_color(),
        "high" | "urgent" | "blocked" => status_danger(),
        "medium" | "review" => status_warning(),
        _ => text_secondary(),
    }
}

fn friendly_edited_ago(dt: chrono::DateTime<Utc>) -> String {
    let secs = (Utc::now() - dt).num_seconds().max(0);
    if secs < 60 {
        crate::i18n::say("Edited just now").into()
    } else if secs < 3600 {
        crate::i18n::fill("Edited {}m ago", &[&(secs / 60)])
    } else if secs < 86_400 {
        crate::i18n::fill("Edited {}h ago", &[&(secs / 3600)])
    } else {
        crate::i18n::fill("Edited {}", &[&(dt.said("%b %d"))])
    }
}

// =================================================================================================
// 1. MAIN ENTRY POINT: 100% NOTION 2026 WORKSPACE SHELL
// =================================================================================================

/// Pure-Rust offline Mermaid flowchart painter (`egui::Painter`, zero JS / zero WebView).
fn paint_mermaid_preview(ui: &mut Ui, src: &str, max_w: f32) {
    let Some(graph) = parse_mermaid_flowchart(src) else {
        ui.label(
            RichText::new("Mermaid preview: write `graph TD; A[Start] --> B{Check}`")
                .size(11.5)
                .color(text_muted()),
        );
        return;
    };
    let max_layer = graph.nodes.iter().map(|n| n.layer).max().unwrap_or(0);
    let max_slot = graph.nodes.iter().map(|n| n.slot).max().unwrap_or(0);
    let node_w = 112.0_f32;
    let node_h = 34.0_f32;
    let gap_x = 34.0_f32;
    let gap_y = 32.0_f32;

    let (canvas_w, canvas_h) = if graph.horizontal {
        (
            ((max_layer + 1) as f32 * (node_w + gap_x) + 24.0).max(max_w.min(360.0)),
            ((max_slot + 1) as f32 * (node_h + gap_y) + 24.0).max(120.0),
        )
    } else {
        (
            ((max_slot + 1) as f32 * (node_w + gap_x) + 24.0).max(max_w.min(360.0)),
            ((max_layer + 1) as f32 * (node_h + gap_y) + 24.0).max(120.0),
        )
    };

    ScrollArea::horizontal()
        .id_salt(("mmd_prev_h", src.len()))
        .show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(
                vec2(canvas_w.max(240.0), canvas_h.min(360.0)),
                Sense::hover(),
            );
            let p = ui.painter().with_clip_rect(rect);
            p.rect(
                rect,
                CornerRadius::same(8),
                bg_library_main(),
                Stroke::new(1.0_f32, border_subtle()),
                StrokeKind::Inside,
            );

            let node_rects: Vec<Rect> = graph
                .nodes
                .iter()
                .map(|n| {
                    let (cx, cy) = if graph.horizontal {
                        (
                            rect.left() + 18.0 + n.layer as f32 * (node_w + gap_x) + node_w * 0.5,
                            rect.top() + 18.0 + n.slot as f32 * (node_h + gap_y) + node_h * 0.5,
                        )
                    } else {
                        (
                            rect.left() + 18.0 + n.slot as f32 * (node_w + gap_x) + node_w * 0.5,
                            rect.top() + 18.0 + n.layer as f32 * (node_h + gap_y) + node_h * 0.5,
                        )
                    };
                    Rect::from_center_size(pos2(cx, cy), vec2(node_w, node_h))
                })
                .collect();

            // Draw edges first
            for e in &graph.edges {
                let (Some(ra), Some(rb)) = (node_rects.get(e.from), node_rects.get(e.to)) else {
                    continue;
                };
                let (a, b) = if graph.horizontal {
                    (
                        pos2(ra.right(), ra.center().y),
                        pos2(rb.left(), rb.center().y),
                    )
                } else {
                    (
                        pos2(ra.center().x, ra.bottom()),
                        pos2(rb.center().x, rb.top()),
                    )
                };
                let col = text_secondary();
                p.line_segment([a, b], Stroke::new(1.5_f32, col));
                if e.directed {
                    let d = b - a;
                    let len = d.length().max(1.0);
                    let u = d / len;
                    let perp = vec2(-u.y, u.x);
                    let tip = b;
                    let left = b - u * 7.0 + perp * 4.0;
                    let right = b - u * 7.0 - perp * 4.0;
                    p.add(Shape::convex_polygon(
                        vec![tip, left, right],
                        col,
                        Stroke::NONE,
                    ));
                }
                if !e.label.is_empty() {
                    let mid = pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                    let lr = Rect::from_center_size(
                        mid,
                        vec2((e.label.len() as f32 * 6.5 + 10.0).min(88.0), 16.0),
                    );
                    p.rect_filled(lr, CornerRadius::same(4), card_fill());
                    p.text(
                        mid,
                        Align2::CENTER_CENTER,
                        &e.label,
                        FontId::proportional(10.0),
                        accent_ink(),
                    );
                }
            }

            // Draw nodes
            for (n, &r) in graph.nodes.iter().zip(&node_rects) {
                match n.shape {
                    MermaidNodeShape::Diamond => {
                        let pts = vec![
                            pos2(r.center().x, r.top() - 4.0),
                            pos2(r.right() + 4.0, r.center().y),
                            pos2(r.center().x, r.bottom() + 4.0),
                            pos2(r.left() - 4.0, r.center().y),
                        ];
                        p.add(Shape::convex_polygon(
                            pts,
                            accent_color().gamma_multiply(0.14),
                            Stroke::new(1.2_f32, accent_color()),
                        ));
                    }
                    MermaidNodeShape::Rounded => {
                        p.rect(
                            r,
                            CornerRadius::same(16),
                            card_fill(),
                            Stroke::new(1.2_f32, accent_color().gamma_multiply(0.65)),
                            StrokeKind::Inside,
                        );
                    }
                    MermaidNodeShape::Rect => {
                        p.rect(
                            r,
                            CornerRadius::same(8),
                            card_fill(),
                            Stroke::new(1.2_f32, border_subtle()),
                            StrokeKind::Inside,
                        );
                    }
                }
                p.with_clip_rect(r.shrink2(vec2(6.0, 2.0))).text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    &n.label,
                    FontId::new(11.5, semibold_family()),
                    text_primary(),
                );
            }
        });
}

/// Entry point for the Knowledge workspace.
/// Never touches `app.library.notebooks` or `app.open_docs`.
pub fn show_standalone_knowledge(ui: &mut Ui, app: &mut NoteSysApp) {
    if let Some(msg) = ui.data_mut(|d| d.remove_temp::<String>(notice_id())) {
        app.notify(msg);
    }
    let footer = library_view::SidebarFooter::new(app);
    let mut nav = None;
    let ks = &mut app.knowledge_space;
    let dark = is_dark();
    let today = Local::now().date_naive();

    for n in &mut ks.notes {
        if n.blocks.is_empty() {
            n.ensure_blocks();
        }
    }
    if ks.active_note_id.is_none_or(|id| {
        ks.notes
            .iter()
            .find(|n| n.id == id)
            .is_none_or(|n| n.trashed)
    }) {
        ks.active_note_id = ks.notes.iter().find(|n| !n.trashed).map(|n| n.id);
    }

    if ui
        .ctx()
        .input(|i| (i.modifiers.ctrl || i.modifiers.mac_cmd) && i.key_pressed(Key::K))
    {
        ks.quick_find_open = !ks.quick_find_open;
    }
    if ui
        .ctx()
        .input(|i| (i.modifiers.ctrl || i.modifiers.mac_cmd) && i.key_pressed(Key::Backslash))
    {
        ks.sidebar_open = !ks.sidebar_open;
    }

    if let Some(msg) = finish_import(ks) {
        ui.data_mut(|d| d.insert_temp(notice_id(), msg));
    }
    if let Some(msg) = panes::finish_rename(ui.ctx(), ks) {
        ui.data_mut(|d| d.insert_temp(notice_id(), msg));
    }
    if let Some(title) = ks.create_titled.take() {
        let id = super::knowledge_journal::page_for_title(ks, &title).unwrap_or_else(|| {
            let id = create_notion_page(ks, None);
            if let Some(n) = ks.notes.iter_mut().find(|n| n.id == id) {
                n.title = title;
            }
            id
        });
        panes::open_page(ks, id);
    }
    panes::shortcuts(ui.ctx(), ks);
    panes::sync_tabs(ks);

    let avail = ui.available_rect_before_wrap();
    let sidebar_w = if ks.sidebar_open {
        library_view::SIDEBAR_W.min((avail.width() * 0.3).max(208.0))
    } else {
        0.0
    };
    let want_side_peek = ks.side_peek_note_id.is_some() && ks.peek_mode == PeekMode::Side;
    let want_center_peek =
        !ks.trash_open && ks.side_peek_note_id.is_some() && ks.peek_mode == PeekMode::Center;
    let want_right_drawer = !ks.trash_open
        && (want_side_peek
            || (ks.active_section == KnowledgeSection::Notes && ks.page_drawer_mode != 0))
        && avail.width() >= 900.0;
    let target_drawer_w = if want_right_drawer {
        if want_side_peek { 436.0_f32 } else { 304.0_f32 }
    } else {
        0.0_f32
    };
    let drawer_t = super::motion::tween(
        ui.ctx(),
        Id::unique("notion_right_drawer_slide"),
        if want_right_drawer { 1.0 } else { 0.0 },
        0.22,
        super::motion::EASE_OUT,
    );
    let show_right_drawer = want_right_drawer && drawer_t > 0.02;
    let drawer_w = if show_right_drawer {
        (target_drawer_w * drawer_t).max(48.0)
    } else {
        0.0
    };
    let main_w = (avail.width()
        - sidebar_w
        - drawer_w
        - if ks.sidebar_open { 1.0 } else { 0.0 }
        - if show_right_drawer { 1.0 } else { 0.0 })
    .max(320.0);

    super::dir::mirror(ui);
    let rtl = crate::i18n::is_rtl();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;

        // 1. LEFT COLLAPSIBLE NOTION SIDEBAR
        if ks.sidebar_open {
            ui.allocate_ui_with_layout(
                vec2(sidebar_w, avail.height()),
                Layout::top_down(Align::Min),
                |ui| {
                    let all = Rect::from_min_size(ui.cursor().min, vec2(sidebar_w, avail.height()));
                    let margin = library_view::SIDEBAR_MARGIN;
                    super::floating::sidebar(
                        ui,
                        "library_sidebar",
                        (all, !rtl),
                        bg_library_sidebar(),
                        margin,
                        |ui| {
                            let inside = ui.max_rect();
                            ui.set_width(inside.width());
                            ui.set_min_height(inside.height().max(200.0));
                            ui.set_clip_rect(inside.intersect(ui.clip_rect()));
                            nav = show_notion_sidebar(ui, ks, inside.width(), footer);
                        },
                    );
                },
            );
            let div_x = if rtl {
                ui.cursor().right()
            } else {
                ui.cursor().left()
            };
            let div_col = if dark {
                Color32::from_white_alpha(16)
            } else {
                border_subtle().gamma_multiply(0.85)
            };
            if !super::floating::on() {
                ui.painter()
                    .vline(div_x, avail.y_range(), Stroke::new(1.0_f32, div_col));
            }
        }

        // 2. CENTER NOTION MAIN STAGE
        ui.allocate_ui_with_layout(
            vec2(main_w, avail.height()),
            Layout::top_down(Align::Min),
            |ui| {
                let fill = if super::floating::on() {
                    Color32::TRANSPARENT
                } else {
                    bg_library_main()
                };
                Frame::new()
                    .fill(fill)
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(main_w, avail.height().max(240.0)));
                        ui.set_max_width(main_w);
                        ui.set_clip_rect(ui.max_rect());

                        let on_page = !ks.trash_open
                            && ks.active_section == KnowledgeSection::Notes
                            && ks.active_note_id.is_some();
                        if on_page || !ks.sidebar_open {
                            super::floating::header(ui, "knowledge", bg_library_main(), |ui| {
                                if on_page {
                                    super::dir::plain(ui, |ui| {
                                        panes::show_tab_strip(ui, ks, main_w)
                                    });
                                }
                                show_notion_topbar(ui, ks, main_w);
                            });
                        }

                        if !on_page
                            && ks.sidebar_open
                            && (ks.trash_open || ks.active_section != KnowledgeSection::Calendar)
                            && super::floating::on()
                        {
                            ui.add_space(super::floating::TOP);
                        }
                        let status_h = if on_page { panes::STATUS_H } else { 0.0 };
                        let body_h = (ui.available_height() - status_h).max(200.0);
                        let fade_key = ((ks.active_section as u64) << 32)
                            ^ ((ks.trash_open as u64) << 40)
                            ^ ks.active_note_id.map(|u| u.as_u128() as u64).unwrap_or(0);
                        let stage_fade = super::nsm::motion::section_fade_alpha(
                            ui.ctx(),
                            Id::unique("notion_stage_crossfade"),
                            fade_key,
                        );
                        ui.allocate_ui_with_layout(
                            vec2(main_w, body_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_clip_rect(ui.max_rect());
                                ui.multiply_opacity(stage_fade);
                                // Pages, calendars and boards keep their sides.
                                ui.mirror(false);
                                if ks.trash_open {
                                    show_notion_trash_view(ui, ks, main_w);
                                } else {
                                    match ks.active_section {
                                        KnowledgeSection::Today | KnowledgeSection::Tasks => {
                                            show_notion_home(ui, ks, today, main_w);
                                        }
                                        KnowledgeSection::Bases => {
                                            show_notion_database_fullpage(
                                                ui, ks, today, dark, main_w,
                                            );
                                        }
                                        KnowledgeSection::Calendar => {
                                            super::calendar::show(ui, ks, main_w);
                                        }
                                        KnowledgeSection::Notes => {
                                            show_notion_page_canvas(
                                                ui, ks, today, dark, main_w, None,
                                            );
                                        }
                                        KnowledgeSection::Journal => {
                                            super::knowledge_journal::show(
                                                ui, ks, today, dark, main_w,
                                            );
                                        }
                                        KnowledgeSection::Tiles => {
                                            super::knowledge_tiles::show(ui, ks, main_w);
                                        }
                                        KnowledgeSection::Canvas => {
                                            super::knowledge_canvas::show(ui, ks);
                                        }
                                        KnowledgeSection::Graph => {
                                            show_knowledge_graph_view(ui, ks, dark, main_w);
                                        }
                                    }
                                }
                            },
                        );
                        if on_page {
                            panes::show_status_bar(ui, ks, main_w);
                        }
                    });
            },
        );

        // 3. RIGHT NOTION DRAWER (Side Peek Row Page | Comments | Version History)
        if show_right_drawer {
            let div_x = if rtl {
                ui.cursor().right()
            } else {
                ui.cursor().left()
            };
            if !rtl {
                paint_left_edge_shadow(ui.painter(), div_x, avail.y_range());
            }
            let div_col = if dark {
                Color32::from_white_alpha(16)
            } else {
                border_subtle().gamma_multiply(0.85)
            };
            ui.painter()
                .vline(div_x, avail.y_range(), Stroke::new(1.0_f32, div_col));
            ui.allocate_ui_with_layout(
                vec2(drawer_w, avail.height()),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.multiply_opacity(drawer_t.clamp(0.0, 1.0));
                    Frame::new()
                        .fill(bg_library_sidebar())
                        .inner_margin(Margin::ZERO)
                        .show(ui, |ui| {
                            ui.set_min_size(vec2(drawer_w, avail.height().max(240.0)));
                            ui.set_max_width(drawer_w);
                            ui.set_clip_rect(ui.max_rect());
                            if want_side_peek && let Some(peek_id) = ks.side_peek_note_id {
                                super::dir::plain(ui, |ui| {
                                    show_notion_side_peek_drawer(
                                        ui, ks, peek_id, today, dark, drawer_w,
                                    );
                                });
                            } else if ks.page_drawer_mode == panes::PANEL_MODE {
                                panes::show_page_panel(ui, ks, drawer_w);
                            } else {
                                show_notion_page_meta_drawer(ui, ks, drawer_w);
                            }
                        });
                },
            );
        }
    });

    if want_center_peek && let Some(peek_id) = ks.side_peek_note_id {
        show_notion_center_peek_modal(ui.ctx(), ks, peek_id, today, dark);
    }
    super::knowledge_search::show(ui.ctx(), ks);
    let deeper = ks.trash_open || ks.active_section != KnowledgeSection::Today;
    if deeper && !want_center_peek && super::gestures::back(ui.ctx()) {
        if want_side_peek {
            ks.side_peek_note_id = None;
        } else {
            ks.trash_open = false;
            ks.active_section = KnowledgeSection::Today;
        }
    }
    match nav {
        Some(KnowledgeNav::Library) => {
            app.library_ui.section = super::state::LibrarySection::Documents;
        }
        Some(KnowledgeNav::Footer(SidebarAction::Settings)) => {
            app.overlays_ui.settings_open = true;
        }
        Some(KnowledgeNav::Footer(SidebarAction::OpenDocuments)) => {
            app.screen = super::state::AppScreen::Workspace;
        }
        None => {}
    }

    show_notion_templates_modal(ui.ctx(), ks);

    if ks.dirty {
        ks.maybe_save_debounced(std::time::Instant::now());
        if ks.dirty {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(120));
        }
    }
}

// =================================================================================================
// 2. NOTION SIDEBAR (Search, Home, Calendar, Favorites, Nested Private Pages, Databases, Views)
// =================================================================================================

/// A sidebar row: the smaller sibling of `nsm::nav_item`.
#[allow(clippy::too_many_arguments)]
/// Text in the middle of `rect`, which ends in "\u{2026}" when there is no room for all of it.
pub(super) fn one_line(p: &egui::Painter, rect: Rect, text: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = p.layout_job(job);
    let at = pos2(rect.left(), rect.center().y - galley.size().y * 0.5);
    crate::ui::dir::row(rect).galley(p, at, galley, color);
}

fn show_notion_home(ui: &mut Ui, ks: &mut KnowledgeSpace, today: NaiveDate, width: f32) {
    let hour = Local::now().hour();
    let greeting = if hour < 12 {
        crate::i18n::say("Good morning")
    } else if hour < 18 {
        crate::i18n::say("Good afternoon")
    } else {
        crate::i18n::say("Good evening")
    };
    let col_w = (width - 48.0).clamp(300.0, 1100.0);
    let mut asked = super::home::Asked::default();
    let area = ScrollArea::vertical()
        .id_salt("notion_home_scroll")
        .auto_shrink([false, false]);
    super::floating::scroll(ui, area, |ui| {
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            ui.add_space(((width - col_w) * 0.5).max(16.0));
            ui.vertical(|ui| {
                ui.set_width(col_w);
                let mut made = None;
                let mut fresh = false;
                let mut back = None;
                ui.scope(|ui| {
                    super::dir::mirror(ui);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(
                                RichText::new(greeting)
                                    .size(SCREEN_TITLE)
                                    .family(display_family())
                                    .color(text_primary()),
                            );
                            ui.label(
                                RichText::new(today.said("%A, %-d %B"))
                                    .size(13.0)
                                    .color(text_muted()),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let plus = Some(IconKind::Plus);
                            fresh = nsm::button(
                                ui,
                                "nh_new",
                                plus,
                                crate::i18n::say("New page"),
                                ButtonVariant::Primary,
                                30.0,
                            )
                            .clicked();
                            if col_w > 520.0 {
                                let grid = Some(IconKind::DatabaseGrid);
                                let b = nsm::button(
                                    ui,
                                    "nh_db",
                                    grid,
                                    crate::i18n::say("Database"),
                                    ButtonVariant::Secondary,
                                    30.0,
                                );
                                made = new_database_menu(ks, &b);
                                let icon = Some(IconKind::Sparkles);
                                ks.templates_open |= nsm::button(
                                    ui,
                                    "nh_tpl",
                                    icon,
                                    crate::i18n::say("Templates"),
                                    ButtonVariant::Secondary,
                                    30.0,
                                )
                                .clicked();
                            }
                        });
                    });
                });
                ui.add_space(18.0);
                if let Some(left) = ks.home_feed.left.clone() {
                    use super::resume::{What, card};
                    let clicked = ui.scope(|ui| {
                        super::dir::mirror(ui);
                        card(ui, &left, false)
                    });
                    if clicked.inner.is_some() {
                        match left.1.what {
                            What::Notebook(id) => {
                                ks.wants =
                                    Some(crate::engine::knowledge_standalone::Wants::Notebook(id));
                            }
                            What::Page(id) => back = Some(id),
                        }
                    }
                    ui.add_space(14.0);
                }
                asked = super::home::tiles(ui, ks, today);
                asked.page = asked.page.or(back);
                if fresh {
                    asked.page = Some(create_notion_page(ks, None));
                }
                if made.is_some() {
                    asked.new_database = made;
                }
                ui.add_space(96.0);
            });
        });
    });

    if let Some(tpl) = asked.template {
        let page = KnowledgeNote::from_notion_template(tpl);
        asked.page = Some(page.id);
        ks.notes.push(page.into());
        asked.dirty = true;
    }
    if let Some(id) = asked.page {
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.record_recent_note(id);
    }
    if let Some(kind) = asked.new_database {
        asked.database = Some(new_database(ks, kind));
    }
    if let Some(id) = asked.database {
        ks.active_base_id = Some(id);
        ks.active_section = KnowledgeSection::Bases;
    }
    ks.dirty |= asked.dirty;
}

// =================================================================================================
// 5. NOTION 20-BLOCK PAGE CANVAS (Used for Both Full-Page AND Database Side Peek!)
// =================================================================================================

/// What the `/` menu offers: the kinds of block, and texts to write into the line.
#[derive(Clone, Copy, PartialEq)]
enum Slash {
    Kind(NotionBlockKind),
    Drawing,
    Card,
    Hidden,
    Today,
    Now,
}

impl Slash {
    fn all() -> impl Iterator<Item = Self> {
        let texts = [Self::Card, Self::Hidden, Self::Today, Self::Now];
        // The categories stay together.
        let mut all: Vec<Self> = NotionBlockKind::SLASH_ITEMS.map(Self::Kind).to_vec();
        let image = Self::Kind(NotionBlockKind::Image);
        let at = all.iter().position(|k| *k == image).map_or(0, |i| i + 1);
        all.insert(at, Self::Drawing);
        all.into_iter().chain(texts)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Kind(k) => crate::i18n::say(k.label()),
            Self::Drawing => crate::i18n::say("Handwriting"),
            Self::Card => crate::i18n::say("Card"),
            Self::Hidden => crate::i18n::say("Hidden word"),
            Self::Today => crate::i18n::say("Date"),
            Self::Now => crate::i18n::say("Time"),
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Kind(k) => crate::i18n::say(k.description()),
            Self::Drawing => crate::i18n::say("Write or draw with the pen"),
            Self::Card => crate::i18n::say("Question :: Answer, for your reviews"),
            Self::Hidden => crate::i18n::say("A sentence with a gap to fill in"),
            Self::Today => crate::i18n::say("Today's date"),
            Self::Now => crate::i18n::say("The time, as a stamp"),
        }
    }

    fn badge(self) -> &'static str {
        match self {
            Self::Kind(k) => k.badge(),
            Self::Drawing => "✎",
            Self::Card => "::",
            Self::Hidden => "{ }",
            Self::Today => "31",
            Self::Now => "12",
        }
    }

    fn category(self) -> &'static str {
        match self {
            Self::Kind(k) => k.category(),
            Self::Drawing => NotionBlockKind::Image.category(),
            Self::Card | Self::Hidden => crate::i18n::say("Study"),
            Self::Today | Self::Now => crate::i18n::say("Date and time"),
        }
    }

    fn text(self) -> String {
        let now = Local::now();
        match self {
            Self::Kind(_) | Self::Drawing => String::new(),
            Self::Card => "Question :: Answer".into(),
            Self::Hidden => "The word is {{hidden}}.".into(),
            Self::Today => now.said("%-d %B %Y "),
            Self::Now => now.said("%H:%M "),
        }
    }
}

#[derive(Clone)]
struct SlashState {
    block_id: Uuid,
    query: String,
    selected: usize,
}

type NoteMetaTuple = (
    Vec<(Uuid, String, String)>,
    BTreeMap<Uuid, (String, String)>,
    BTreeMap<Uuid, usize>,
);

thread_local! {
    static NOTE_META_CACHE: std::cell::RefCell<Vec<(u64, std::sync::Arc<NoteMetaTuple>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Clear cached Knowledge backlink & synced-block metadata on memory trim.
pub(crate) fn clear_caches() {
    NOTE_META_CACHE.with(|c| c.borrow_mut().clear());
}

/// Where a finished background job leaves its message for the UI thread.
fn notice_id() -> Id {
    Id::unique("knowledge_notice")
}

fn slash_state_id() -> Id {
    Id::unique("notion_slash_menu_state")
}

fn focus_block_id() -> Id {
    Id::unique("notion_focus_block_id")
}
