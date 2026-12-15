//! 100% Notion 2026 Parity Knowledge Workspace for NoteTypeSys — completely standalone & local-first.
//!
//! Zero coupling to NoteTypeSys Documents/PDFs; persisted solely in `app_data_dir()/knowledge_space.json`.
//!
//! Closes every gap to full Notion 2026 parity while preserving NoteTypeSys's extra visual power views:
//! - Collapsible Notion Sidebar (`Ctrl+\`): Quick Find (`Ctrl+K`), Home, Calendar, Favorites,
//!   unlimited nested Private page tree with hover `+` sub-page, Databases, More Views (Journal,
//!   Tile Boards, Spatial Canvas, Graph), Templates Gallery, and soft-delete Trash with Restore.
//! - Minimal 42 px Notion Top Bar: Breadcrumbs, Verified wiki badge, Comments drawer, Version History
//!   restore drawer, Star favorite, and `···` Page Settings (Default/Serif/Mono, Small text,
//!   Full width, Lock page, Snapshot, Export Markdown, Duplicate, Move to Trash).
//! - Full-Bleed Page Covers, Icon Picker, Frameless 32 px Title, Backlinks, Properties Table, and
//!   20-Block Typed Notion Editor (Paragraph, H1–H3, Bullet, Auto-Numbered, To-do, Toggle, Callout,
//!   Quote, Code + Copy, Divider, Live Table of Contents, Block Equation, Web Bookmark, 2-Column
//!   Layout, Live Cross-Page Synced Blocks, Simple Table, Sub-page Link, Inline 8-View Database)
//!   with `+` / `⋮⋮` hover gutter, `/` Slash Command Palette, and live Markdown auto-conversion.
//! - Full-Page & Inline Databases with ALL 8 Notion 2026 Views (`Table | Board | Timeline | Calendar |
//!   Gallery | List | Chart | Form`), column sorting, filtering, footer calculations (`Count / Sum /
//!   Avg / % Done`), and **Every Row = Real Notion Page** via the Notion Side Peek slide-over drawer.

use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Duration, Local, NaiveDate, Timelike, Utc};
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key, Layout, Margin, Mesh,
    Pos2, Rect, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use uuid::Uuid;

use crate::engine::knowledge_standalone::{
    BaseViewMode, CategoryTint, DbAutoAction, DbAutoTrigger, DbAutomation, DbCalcKind, DbPropKind,
    KnowledgeBase, KnowledgeCanvasCard, KnowledgeEvent, KnowledgeNote, KnowledgeSection,
    KnowledgeSpace, MermaidNodeShape, NotionBlock, NotionBlockKind, NotionCover, NotionPageFont,
    NotionTemplate, PageComment, PeekMode, TileBoard, TileBoardTemplate, TileCard, TileKind,
    expand_inline_shorthands, parse_mermaid_flowchart,
};

use notesys_design_system::nsm::{ButtonSize, ControlStatus, TypeRole};

use super::icons::IconKind;
use super::nsm::{self, ButtonVariant};
use super::state::NoteSysApp;
use super::surfaces::{self, Elevation};
use super::theme::*;

const PAGE_ICONS: [&str; 16] = [
    "◆", "◈", "◇", "★", "✦", "◷", "✎", "▤", "⊞", "⚡", "◉", "⌘", "λ", "♪", "✿", "⚑",
];

#[inline]
fn rgb_a(rgb: [u8; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a)
}

#[inline]
fn tint_colors(tint: CategoryTint, dark: bool) -> (Color32, Color32, Color32) {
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
fn paint_cover_banner(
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
fn paint_left_edge_shadow(painter: &egui::Painter, edge_x: f32, y_range: egui::Rangef, dark: bool) {
    let w = 22.0_f32;
    let max_a = if dark { 95 } else { 28 };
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
        color: Color32::from_black_alpha(max_a),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: r.right_bottom(),
        uv: egui::epaint::WHITE_UV,
        color: Color32::from_black_alpha(max_a),
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: r.left_bottom(),
        uv: egui::epaint::WHITE_UV,
        color: Color32::TRANSPARENT,
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

fn status_pill_color(status: &str) -> Color32 {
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
        "Edited just now".into()
    } else if secs < 3600 {
        format!("Edited {}m ago", secs / 60)
    } else if secs < 86_400 {
        format!("Edited {}h ago", secs / 3600)
    } else {
        format!("Edited {}", dt.format("%b %d"))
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
                        accent_color(),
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

/// Entry point for the 100% Notion-parity standalone Knowledge workspace.
/// Never touches `app.library.notebooks` or `app.open_docs`.
pub fn show_standalone_knowledge(ui: &mut Ui, app: &mut NoteSysApp) {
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

    let avail = ui.available_rect_before_wrap();
    let sidebar_w = if ks.sidebar_open {
        244.0_f32.min((avail.width() * 0.25).max(192.0))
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
        Id::new("notion_right_drawer_slide"),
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

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;

        // 1. LEFT COLLAPSIBLE NOTION SIDEBAR
        if ks.sidebar_open {
            ui.allocate_ui_with_layout(
                vec2(sidebar_w, avail.height()),
                Layout::top_down(Align::Min),
                |ui| {
                    Frame::new()
                        .fill(bg_library_sidebar())
                        .inner_margin(Margin::symmetric(8, 12))
                        .show(ui, |ui| {
                            let inner_w = (sidebar_w - 16.0).max(160.0);
                            ui.set_width(inner_w);
                            ui.set_min_height((avail.height() - 24.0).max(200.0));
                            ui.set_clip_rect(ui.max_rect());
                            show_notion_sidebar(ui, ks, inner_w);
                        });
                },
            );
            let div_x = ui.cursor().left();
            ui.painter().vline(
                div_x,
                avail.y_range(),
                Stroke::new(1.0_f32, border_subtle()),
            );
        }

        // 2. CENTER NOTION MAIN STAGE
        ui.allocate_ui_with_layout(
            vec2(main_w, avail.height()),
            Layout::top_down(Align::Min),
            |ui| {
                Frame::new()
                    .fill(bg_library_main())
                    .inner_margin(Margin::ZERO)
                    .show(ui, |ui| {
                        ui.set_min_size(vec2(main_w, avail.height().max(240.0)));
                        ui.set_max_width(main_w);
                        ui.set_clip_rect(ui.max_rect());

                        show_notion_topbar(ui, ks, main_w);

                        let body_h = ui.available_height().max(200.0);
                        let fade_key = ((ks.active_section as u64) << 32)
                            ^ ((ks.trash_open as u64) << 40)
                            ^ ks.active_note_id.map(|u| u.as_u128() as u64).unwrap_or(0);
                        let stage_fade = super::nsm::motion::section_fade_alpha(
                            ui.ctx(),
                            Id::new("notion_stage_crossfade"),
                            fade_key,
                        );
                        ui.allocate_ui_with_layout(
                            vec2(main_w, body_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_clip_rect(ui.max_rect());
                                ui.multiply_opacity(stage_fade);
                                if ks.trash_open {
                                    show_notion_trash_view(ui, ks, main_w);
                                } else {
                                    match ks.active_section {
                                        KnowledgeSection::Today | KnowledgeSection::Tasks => {
                                            show_notion_home(ui, ks, today, dark, main_w);
                                        }
                                        KnowledgeSection::Bases => {
                                            show_notion_database_fullpage(
                                                ui, ks, today, dark, main_w,
                                            );
                                        }
                                        KnowledgeSection::Calendar => {
                                            show_notion_calendar_view(ui, ks, today, dark, main_w);
                                        }
                                        KnowledgeSection::Notes => {
                                            show_notion_page_canvas(
                                                ui, ks, today, dark, main_w, None,
                                            );
                                        }
                                        KnowledgeSection::Journal => {
                                            show_daily_journal_view(ui, ks, today, main_w);
                                        }
                                        KnowledgeSection::Tiles => {
                                            show_tile_boards_view(ui, ks, dark, main_w);
                                        }
                                        KnowledgeSection::Canvas => {
                                            show_spatial_canvas_view(ui, ks, dark, main_w);
                                        }
                                        KnowledgeSection::Graph => {
                                            show_knowledge_graph_view(ui, ks, dark, main_w);
                                        }
                                    }
                                }
                            },
                        );
                    });
            },
        );

        // 3. RIGHT NOTION DRAWER (Side Peek Row Page | Comments | Version History)
        if show_right_drawer {
            let div_x = ui.cursor().left();
            paint_left_edge_shadow(ui.painter(), div_x, avail.y_range(), dark);
            ui.painter().vline(
                div_x,
                avail.y_range(),
                Stroke::new(1.0_f32, border_subtle()),
            );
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
                                show_notion_side_peek_drawer(
                                    ui, ks, peek_id, today, dark, drawer_w,
                                );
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
    show_notion_quick_find_modal(ui.ctx(), ks);
    show_notion_templates_modal(ui.ctx(), ks);
    show_event_editor_modal(ui.ctx(), ks);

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

/// Compact NSM-aligned sidebar row matching `nsm::nav_item` (`CornerRadius::same(12)`,
/// `sidebar_active()`, `press_scale`, `hover_fade`, `PointingHand`, 3x16 left accent rail).
#[allow(clippy::too_many_arguments)]
fn sidebar_row(
    ui: &mut Ui,
    width: f32,
    icon_glyph: Option<&str>,
    icon_kind: Option<IconKind>,
    label: &str,
    active: bool,
    indent: f32,
    badge: Option<&str>,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let hov =
            super::motion::hover_fade(ctx, resp.id.with("sbr_hov"), resp.hovered() && !active);
        let sc = super::motion::press_scale(
            ctx,
            resp.id.with("sbr_prs"),
            resp.is_pointer_button_down_on(),
            false,
        );
        let body = rect.scale_from_center(sc);
        let p = ui.painter();

        if active {
            p.rect(
                body,
                CornerRadius::same(12),
                sidebar_active(),
                Stroke::new(1.0_f32, accent_color().gamma_multiply(0.32)),
                StrokeKind::Inside,
            );
            let rail = Rect::from_min_size(
                pos2(body.left() + 4.0, body.center().y - 7.0),
                vec2(3.0, 14.0),
            );
            p.rect_filled(rail, CornerRadius::same(2), accent_color());
        } else if hov > 0.01 {
            let fill = if is_dark() {
                Color32::from_white_alpha((14.0 * hov) as u8)
            } else {
                Color32::from_black_alpha((10.0 * hov) as u8)
            };
            p.rect_filled(body, CornerRadius::same(12), fill);
        }

        let fg = if active {
            text_primary()
        } else {
            text_secondary().lerp_to_gamma(text_primary(), hov.max(0.35))
        };
        let mut x = body.left() + 12.0 + indent;
        if let Some(ik) = icon_kind {
            super::icons::paint_icon(
                p,
                Rect::from_center_size(pos2(x + 7.0, body.center().y), vec2(15.0, 15.0)),
                ik,
                if active { accent_color() } else { fg },
            );
            x += 22.0;
        } else if let Some(g) = icon_glyph {
            p.text(
                pos2(x + 7.0, body.center().y),
                Align2::CENTER_CENTER,
                g,
                FontId::proportional(13.0),
                if active { accent_color() } else { fg },
            );
            x += 20.0;
        }
        let right_reserve = if badge.is_some() { 38.0 } else { 10.0 };
        let text_rect = Rect::from_min_max(
            pos2(x, body.top()),
            pos2((body.right() - right_reserve).max(x + 12.0), body.bottom()),
        );
        let font = FontId::new(
            13.0,
            if active {
                semibold_family()
            } else {
                FontFamily::Proportional
            },
        );
        p.with_clip_rect(text_rect).text(
            pos2(x, body.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
        if let Some(b) = badge {
            p.text(
                pos2(body.right() - 10.0, body.center().y),
                Align2::RIGHT_CENTER,
                b,
                FontId::new(10.5, mono_family()),
                text_muted(),
            );
        }
    }
    resp
}

fn show_notion_sidebar(ui: &mut Ui, ks: &mut KnowledgeSpace, w: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        Frame::new()
            .fill(accent_color())
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(4, 2))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("N")
                        .size(11.5)
                        .family(semibold_family())
                        .color(Color32::WHITE),
                );
            });
        ui.add(
            egui::Label::new(
                RichText::new("NoteTypeSys Workspace")
                    .size(13.5)
                    .family(semibold_family())
                    .color(text_primary()),
            )
            .truncate(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if nsm::icon_button(
                ui,
                "ns_sb_new",
                IconKind::Plus,
                false,
                ButtonSize::Sm,
                "New page",
            )
            .clicked()
            {
                let id = create_notion_page(ks, None);
                ks.active_note_id = Some(id);
                ks.active_section = KnowledgeSection::Notes;
                ks.trash_open = false;
                ks.side_peek_note_id = None;
            }
            if nsm::icon_button(
                ui,
                "ns_sb_close",
                IconKind::Sidebar,
                false,
                ButtonSize::Sm,
                "Close sidebar (Ctrl+\\)",
            )
            .clicked()
            {
                ks.sidebar_open = false;
            }
        });
    });

    ui.add_space(8.0);

    // Canonical NSM UI Search Trigger (`Ctrl+K`)
    if nsm::search_trigger(ui, "notion_qf_trigger", "Quick Find…", "Ctrl+K").clicked() {
        ks.quick_find_open = true;
    }
    ui.add_space(6.0);

    let is_home = !ks.trash_open
        && matches!(
            ks.active_section,
            KnowledgeSection::Today | KnowledgeSection::Tasks
        );
    if nsm::nav_item(ui, "ns_nav_home", IconKind::Home, "Home", is_home, None).clicked() {
        ks.active_section = KnowledgeSection::Today;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }
    ui.add_space(2.0);
    let is_cal = !ks.trash_open && ks.active_section == KnowledgeSection::Calendar;
    if nsm::nav_item(
        ui,
        "ns_nav_cal",
        IconKind::Calendar,
        "Calendar",
        is_cal,
        Some(ks.events.len()),
    )
    .clicked()
    {
        ks.active_section = KnowledgeSection::Calendar;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }

    ui.add_space(10.0);

    let footer_h = 116.0_f32;
    let scroll_h = (ui.available_height() - footer_h).max(100.0);

    let mut open_page_id: Option<Uuid> = None;
    let mut create_child_of: Option<Uuid> = None;
    let mut create_root_page = false;
    let mut open_db_id: Option<Uuid> = None;
    let mut create_new_db = false;
    let mut jump_section: Option<KnowledgeSection> = None;

    ScrollArea::vertical()
        .id_salt("notion_sidebar_tree_scroll")
        .max_height(scroll_h)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            // FAVORITES
            let favs: Vec<(Uuid, String, String)> = ks
                .notes
                .iter()
                .filter(|n| !n.trashed && n.pinned)
                .map(|n| (n.id, n.icon.clone(), n.title.clone()))
                .collect();
            if !favs.is_empty() {
                ui.label(
                    RichText::new("FAVORITES")
                        .size(10.0)
                        .family(semibold_family())
                        .color(text_muted()),
                );
                ui.add_space(4.0);
                for (fid, ficon, ftitle) in favs {
                    let active = !ks.trash_open
                        && ks.active_section == KnowledgeSection::Notes
                        && ks.active_note_id == Some(fid);
                    let lbl = if ftitle.trim().is_empty() {
                        "Untitled"
                    } else {
                        ftitle.as_str()
                    };
                    let g = if ficon.is_empty() {
                        "◇"
                    } else {
                        ficon.as_str()
                    };
                    if sidebar_row(ui, w, Some(g), None, lbl, active, 0.0, None).clicked() {
                        open_page_id = Some(fid);
                    }
                }
                ui.add_space(12.0);
            }

            // PRIVATE PAGE TREE
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("PRIVATE")
                        .size(10.0)
                        .family(semibold_family())
                        .color(text_muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("+").on_hover_text("Add a page").clicked() {
                        create_root_page = true;
                    }
                });
            });
            ui.add_space(4.0);

            let mut node_map: rustc_hash::FxHashMap<Uuid, (&str, &str)> =
                rustc_hash::FxHashMap::with_capacity_and_hasher(ks.notes.len(), Default::default());
            let mut children_map: rustc_hash::FxHashMap<Option<Uuid>, Vec<Uuid>> =
                rustc_hash::FxHashMap::default();
            for n in ks.notes.iter().filter(|n| !n.trashed) {
                node_map.insert(n.id, (n.icon.as_str(), n.title.as_str()));
            }
            for n in ks.notes.iter().filter(|n| !n.trashed) {
                let key = n.parent_id.filter(|p| node_map.contains_key(p));
                children_map.entry(key).or_default().push(n.id);
            }
            let roots = children_map.get(&None).map(Vec::as_slice).unwrap_or(&[]);

            let mut visited = HashSet::new();
            for &rid in roots {
                render_sidebar_tree_node(
                    ui,
                    &node_map,
                    &children_map,
                    rid,
                    0,
                    w,
                    !ks.trash_open && ks.active_section == KnowledgeSection::Notes,
                    ks.active_note_id,
                    &mut visited,
                    &mut open_page_id,
                    &mut create_child_of,
                );
            }
            if sidebar_row(ui, w, Some("+"), None, "Add a page", false, 0.0, None).clicked() {
                create_root_page = true;
            }

            ui.add_space(14.0);

            // DATABASES
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("DATABASES")
                        .size(10.0)
                        .family(semibold_family())
                        .color(text_muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("+").on_hover_text("New database").clicked() {
                        create_new_db = true;
                    }
                });
            });
            ui.add_space(4.0);
            for db in &ks.bases {
                let active = !ks.trash_open
                    && ks.active_section == KnowledgeSection::Bases
                    && ks.active_base_id == Some(db.id);
                let count = format!("{}", db.rows.len());
                if sidebar_row(
                    ui,
                    w,
                    None,
                    Some(IconKind::DatabaseGrid),
                    &db.name,
                    active,
                    0.0,
                    Some(&count),
                )
                .clicked()
                {
                    open_db_id = Some(db.id);
                }
            }

            ui.add_space(14.0);

            // WORKSPACE VIEWS (Preserves Daily Journal, Tile Boards, Spatial Canvas & Graph cleanly!)
            egui::CollapsingHeader::new(
                RichText::new("WORKSPACE VIEWS")
                    .size(10.0)
                    .family(semibold_family())
                    .color(text_muted()),
            )
            .id_salt("notion_more_views_hdr")
            .default_open(false)
            .show(ui, |ui| {
                let sub_w = ui.available_width().max(120.0);
                for (sec, ik, lbl) in [
                    (
                        KnowledgeSection::Journal,
                        IconKind::StickyNote,
                        "Daily Journal",
                    ),
                    (KnowledgeSection::Tiles, IconKind::Grid, "Tile Boards"),
                    (
                        KnowledgeSection::Canvas,
                        IconKind::InfiniteCanvas,
                        "Spatial Canvas",
                    ),
                    (
                        KnowledgeSection::Graph,
                        IconKind::Connector,
                        "Knowledge Graph",
                    ),
                ] {
                    let active = !ks.trash_open && ks.active_section == sec;
                    if sidebar_row(ui, sub_w, None, Some(ik), lbl, active, 0.0, None).clicked() {
                        jump_section = Some(sec);
                    }
                }
            });
        });

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(4.0);
    ui.menu_button(
        RichText::new("Import (Notion / Obsidian / CSV)")
            .size(12.0)
            .color(text_secondary()),
        |ui| {
            if ui.button("Import Notion Export (.zip)…").clicked() {
                ui.close_menu();
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Notion Export ZIP", &["zip"])
                    .pick_file()
                {
                    match ks.import_notion_zip_path(&p) {
                        Ok((n, d)) => {
                            ks.import_status =
                                Some(format!("Imported {n} page(s), {d} database(s)"))
                        }
                        Err(e) => ks.import_status = Some(format!("Import error: {e}")),
                    }
                }
            }
            if ui.button("Import Obsidian Vault (Folder)…").clicked() {
                ui.close_menu();
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    match ks.import_obsidian_folder(&dir) {
                        Ok((n, d)) => {
                            ks.import_status =
                                Some(format!("Imported {n} note(s), {d} database(s)"))
                        }
                        Err(e) => ks.import_status = Some(format!("Import error: {e}")),
                    }
                }
            }
            if ui.button("Import Markdown (.md)…").clicked() {
                ui.close_menu();
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Markdown", &["md", "markdown"])
                    .pick_file()
                    && let Ok(md) = std::fs::read_to_string(&p)
                {
                    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported");
                    let nid = ks.import_markdown_note(stem, &md, None);
                    open_page_id = Some(nid);
                    ks.import_status = Some(format!("Imported '{stem}'"));
                }
            }
            if ui.button("Import CSV as Database (.csv)…").clicked() {
                ui.close_menu();
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("CSV Table", &["csv"])
                    .pick_file()
                    && let Ok(bytes) = std::fs::read(&p)
                {
                    let stem = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("CSV Database");
                    match ks.import_csv_bytes(stem, &bytes) {
                        Ok(did) => {
                            open_db_id = Some(did);
                            ks.import_status = Some(format!("Imported CSV '{stem}'"));
                        }
                        Err(e) => ks.import_status = Some(format!("CSV error: {e}")),
                    }
                }
            }
        },
    );
    if let Some(ref msg) = ks.import_status.clone() {
        ui.horizontal(|ui| {
            ui.add(
                egui::Label::new(RichText::new(msg).size(10.5).color(accent_color())).truncate(),
            );
            if ui.small_button("×").clicked() {
                ks.import_status = None;
            }
        });
    }
    if sidebar_row(
        ui,
        w,
        None,
        Some(IconKind::Sparkles),
        "Templates",
        ks.templates_open,
        0.0,
        None,
    )
    .clicked()
    {
        ks.templates_open = true;
    }
    let trashed_cnt = ks.notes.iter().filter(|n| n.trashed).count();
    let trash_badge = if trashed_cnt > 0 {
        Some(format!("{trashed_cnt}"))
    } else {
        None
    };
    if sidebar_row(
        ui,
        w,
        None,
        Some(IconKind::Trash),
        "Trash",
        ks.trash_open,
        0.0,
        trash_badge.as_deref(),
    )
    .clicked()
    {
        ks.trash_open = !ks.trash_open;
    }

    if let Some(pid) = open_page_id {
        ks.active_note_id = Some(pid);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
        ks.record_recent_note(pid);
    }
    if let Some(parent_id) = create_child_of {
        let id = create_notion_page(ks, Some(parent_id));
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }
    if create_root_page {
        let id = create_notion_page(ks, None);
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }
    if let Some(did) = open_db_id {
        ks.active_base_id = Some(did);
        ks.active_section = KnowledgeSection::Bases;
        ks.trash_open = false;
    }
    if create_new_db {
        let mut db = KnowledgeBase::default();
        db.name = format!("Database {}", ks.bases.len() + 1);
        let id = db.id;
        ks.bases.push(db);
        ks.active_base_id = Some(id);
        ks.active_section = KnowledgeSection::Bases;
        ks.trash_open = false;
        ks.dirty = true;
    }
    if let Some(sec) = jump_section {
        ks.active_section = sec;
        ks.trash_open = false;
        ks.side_peek_note_id = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_sidebar_tree_node(
    ui: &mut Ui,
    node_map: &rustc_hash::FxHashMap<Uuid, (&str, &str)>,
    children_map: &rustc_hash::FxHashMap<Option<Uuid>, Vec<Uuid>>,
    id: Uuid,
    depth: usize,
    width: f32,
    in_notes_view: bool,
    active_note_id: Option<Uuid>,
    visited: &mut HashSet<Uuid>,
    open_page_id: &mut Option<Uuid>,
    create_child_of: &mut Option<Uuid>,
) {
    if depth >= 5 || !visited.insert(id) {
        return;
    }
    let Some(&(icon, title)) = node_map.get(&id) else {
        return;
    };
    let children = children_map
        .get(&Some(id))
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let has_children = !children.is_empty();
    let exp_id = Id::new(("notion_tree_exp", id));
    let mut expanded = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(exp_id))
        .unwrap_or(true);

    let indent = (depth as f32) * 14.0;
    let active = in_notes_view && active_note_id == Some(id);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let row_hovered = resp.hovered()
        || ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| rect.contains(p));

    if ui.is_rect_visible(rect) {
        let ctx = ui.ctx();
        if row_hovered {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let hov = super::motion::hover_fade(ctx, resp.id.with("tr_hov"), row_hovered && !active);
        let sc = super::motion::press_scale(
            ctx,
            resp.id.with("tr_prs"),
            resp.is_pointer_button_down_on(),
            false,
        );
        let body = rect.scale_from_center(sc);
        if active {
            ui.painter().rect(
                body,
                CornerRadius::same(12),
                sidebar_active(),
                Stroke::new(1.0_f32, accent_color().gamma_multiply(0.32)),
                StrokeKind::Inside,
            );
            let rail = Rect::from_min_size(
                pos2(body.left() + 4.0, body.center().y - 7.0),
                vec2(3.0, 14.0),
            );
            ui.painter()
                .rect_filled(rail, CornerRadius::same(2), accent_color());
        } else if hov > 0.01 {
            let fill = if is_dark() {
                Color32::from_white_alpha((14.0 * hov) as u8)
            } else {
                Color32::from_black_alpha((10.0 * hov) as u8)
            };
            ui.painter().rect_filled(body, CornerRadius::same(12), fill);
        }

        let x0 = rect.left() + 6.0 + indent;
        let tri_rect = Rect::from_center_size(pos2(x0 + 7.0, rect.center().y), vec2(16.0, 18.0));
        if has_children {
            let tri_resp = ui.interact(tri_rect, Id::new(("nt_tri", id)), Sense::click());
            ui.painter().text(
                tri_rect.center(),
                Align2::CENTER_CENTER,
                if expanded { "▾" } else { "▸" },
                FontId::proportional(10.5),
                text_muted(),
            );
            if tri_resp.clicked() {
                expanded = !expanded;
                ui.ctx().data_mut(|d| d.insert_temp(exp_id, expanded));
            }
        }

        let fg = if active {
            text_primary()
        } else {
            text_secondary()
        };
        let g = if icon.is_empty() { "◇" } else { icon };
        ui.painter().text(
            pos2(x0 + 22.0, rect.center().y),
            Align2::CENTER_CENTER,
            g,
            FontId::proportional(12.5),
            if active { accent_color() } else { fg },
        );

        let plus_reserve = if row_hovered { 26.0 } else { 6.0 };
        let tx = x0 + 34.0;
        let text_rect = Rect::from_min_max(
            pos2(tx, rect.top()),
            pos2((rect.right() - plus_reserve).max(tx + 12.0), rect.bottom()),
        );
        let lbl = if title.trim().is_empty() {
            "Untitled"
        } else {
            title
        };
        ui.painter().with_clip_rect(text_rect).text(
            pos2(tx, rect.center().y),
            Align2::LEFT_CENTER,
            lbl,
            FontId::new(
                13.0,
                if active {
                    semibold_family()
                } else {
                    FontFamily::Proportional
                },
            ),
            fg,
        );

        if row_hovered {
            let plus_r = Rect::from_center_size(
                pos2(rect.right() - 14.0, rect.center().y),
                vec2(20.0, 20.0),
            );
            let plus_resp = ui.interact(plus_r, Id::new(("nt_add_sub", id)), Sense::click());
            if plus_resp.hovered() {
                ui.painter()
                    .rect_filled(plus_r, CornerRadius::same(4), fill_control());
            }
            ui.painter().text(
                plus_r.center(),
                Align2::CENTER_CENTER,
                "+",
                FontId::proportional(13.0),
                text_secondary(),
            );
            if plus_resp.on_hover_text("Add a page inside").clicked() {
                *create_child_of = Some(id);
                ui.ctx().data_mut(|d| d.insert_temp(exp_id, true));
                return;
            }
        }
    }

    if resp.clicked() {
        *open_page_id = Some(id);
    }

    if has_children && expanded {
        for &cid in children {
            render_sidebar_tree_node(
                ui,
                node_map,
                children_map,
                cid,
                depth + 1,
                width,
                in_notes_view,
                active_note_id,
                visited,
                open_page_id,
                create_child_of,
            );
        }
    }
}

fn create_notion_page(ks: &mut KnowledgeSpace, parent_id: Option<Uuid>) -> Uuid {
    let mut n = KnowledgeNote::default();
    n.title = "Untitled".to_owned();
    n.folder = "Workspace".to_owned();
    n.icon = "◇".to_owned();
    n.parent_id = parent_id;
    n.blocks = vec![NotionBlock::new(NotionBlockKind::Paragraph, "")];
    n.sync_body_from_blocks();
    let id = n.id;
    ks.notes.push(n);
    if let Some(pid) = parent_id
        && let Some(parent) = ks.notes.iter_mut().find(|x| x.id == pid)
    {
        parent.ensure_blocks();
        let mut link = NotionBlock::new(NotionBlockKind::PageLink, "Untitled");
        link.target_id = Some(id);
        parent.blocks.push(link);
        parent.sync_body_from_blocks();
        parent.updated_at = Utc::now();
    }
    ks.record_recent_note(id);
    ks.dirty = true;
    id
}

// =================================================================================================
// 3. NOTION TOP HEADER BAR (42 px Breadcrumbs + Verified + Comments + History + Star + `···`)
// =================================================================================================

fn show_notion_topbar(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let mut jump_page: Option<Uuid> = None;
    let mut duplicate_active = false;
    let mut trash_active = false;
    let mut dirty = false;
    let mut toggle_drawer: Option<u8> = None;

    let active_crumbs = if !ks.trash_open && ks.active_section == KnowledgeSection::Notes {
        ks.active_note_id
            .map(|id| ks.note_breadcrumbs(id))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let active_icon = ks
        .active_note_id
        .and_then(|id| ks.notes.iter().find(|n| n.id == id))
        .map(|n| n.icon.clone())
        .unwrap_or_else(|| "◇".into());
    let cur_drawer_mode = ks.page_drawer_mode;

    let show_page_actions = !ks.trash_open
        && ks.active_section == KnowledgeSection::Notes
        && ks.active_note_id.is_some();
    let show_edited_ts = width >= 820.0;
    let show_text_drawers = width >= 600.0;
    let right_reserve = if !show_page_actions {
        0.0
    } else if show_edited_ts {
        440.0
    } else if show_text_drawers {
        320.0
    } else {
        112.0
    };
    let inner_tb_w = (width - 32.0).max(200.0);
    let left_budget = (inner_tb_w - right_reserve - 8.0).max(116.0);

    Frame::new()
        .fill(bg_library_main())
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.set_width(inner_tb_w);
            ui.set_height(28.0);
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.allocate_ui_with_layout(
                    vec2(left_budget, 28.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if !ks.sidebar_open
                            && nsm::icon_button(
                                ui,
                                "ntb_open_sb",
                                IconKind::Sidebar,
                                false,
                                ButtonSize::Sm,
                                "Open sidebar (Ctrl+\\)",
                            )
                            .clicked()
                        {
                            ks.sidebar_open = true;
                        }

                        if ks.trash_open {
                            ui.label(
                                RichText::new("Trash")
                                    .size(13.0)
                                    .family(semibold_family())
                                    .color(text_primary()),
                            );
                        } else {
                            match ks.active_section {
                                KnowledgeSection::Today | KnowledgeSection::Tasks => {
                                    ui.label(
                                        RichText::new("Home")
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Calendar => {
                                    ui.label(
                                        RichText::new("Calendar")
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Journal => {
                                    ui.label(
                                        RichText::new("Daily Journal")
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Tiles => {
                                    ui.label(
                                        RichText::new("Tile Boards")
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Canvas => {
                                    ui.label(
                                        RichText::new("Spatial Canvas")
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Graph => {
                                    ui.label(
                                        RichText::new("Knowledge Graph")
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Bases => {
                                    let db_name = ks
                                        .active_base_id
                                        .and_then(|id| ks.bases.iter().find(|b| b.id == id))
                                        .or_else(|| ks.bases.first())
                                        .map(|b| b.name.clone())
                                        .unwrap_or_else(|| "Database".into());
                                    ui.label(
                                        RichText::new("Databases").size(12.5).color(text_muted()),
                                    );
                                    ui.label(RichText::new("/").size(12.0).color(text_muted()));
                                    ui.label(
                                        RichText::new(db_name)
                                            .size(13.0)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    );
                                }
                                KnowledgeSection::Notes => {
                                    let owned_segs: Vec<String> = active_crumbs
                                        .iter()
                                        .enumerate()
                                        .map(|(idx, (_, ctitle))| {
                                            let lbl = if ctitle.trim().is_empty() {
                                                "Untitled"
                                            } else {
                                                ctitle.as_str()
                                            };
                                            if idx + 1 == active_crumbs.len() {
                                                format!("{active_icon} {lbl}")
                                            } else {
                                                lbl.to_owned()
                                            }
                                        })
                                        .collect();
                                    let refs: Vec<&str> =
                                        owned_segs.iter().map(|s| s.as_str()).collect();
                                    if let Some(clicked_idx) = nsm::breadcrumb(ui, &refs)
                                        && let Some((cid, _)) = active_crumbs.get(clicked_idx)
                                    {
                                        jump_page = Some(*cid);
                                    }
                                }
                            }
                        }
                    },
                );

                // Right-aligned Notion Page Actions
                if !ks.trash_open
                    && ks.active_section == KnowledgeSection::Notes
                    && let Some(aid) = ks.active_note_id
                    && let Some(note) = ks.notes.iter_mut().find(|n| n.id == aid)
                {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        // Notion `···` Page Settings Menu
                        ui.menu_button(
                            RichText::new("···")
                                .size(14.0)
                                .family(semibold_family())
                                .color(text_secondary()),
                            |ui| {
                                ui.set_min_width(220.0);
                                nsm::divider(ui, Some("STYLE"));
                                ui.add_space(4.0);
                                if nsm::button_group(
                                    ui,
                                    ("npg_font_grp", note.id),
                                    &mut note.font,
                                    &[
                                        (NotionPageFont::Sans, "Default"),
                                        (NotionPageFont::Serif, "Serif"),
                                        (NotionPageFont::Mono, "Mono"),
                                    ],
                                ) {
                                    dirty = true;
                                }
                                ui.add_space(6.0);
                                nsm::divider(ui, Some("PAGE OPTIONS"));
                                ui.add_space(4.0);
                                if nsm::checkbox(
                                    ui,
                                    ("npg_sm", note.id),
                                    &mut note.small_text,
                                    "Small text",
                                )
                                .changed()
                                {
                                    dirty = true;
                                }
                                if nsm::checkbox(
                                    ui,
                                    ("npg_fw", note.id),
                                    &mut note.full_width,
                                    "Full width",
                                )
                                .changed()
                                {
                                    dirty = true;
                                }
                                if nsm::checkbox(
                                    ui,
                                    ("npg_lk", note.id),
                                    &mut note.locked,
                                    "Lock page",
                                )
                                .changed()
                                {
                                    dirty = true;
                                }
                                let mut is_ver = note.verified_at.is_some();
                                if nsm::checkbox(
                                    ui,
                                    ("npg_vf", note.id),
                                    &mut is_ver,
                                    "Verify wiki page",
                                )
                                .changed()
                                {
                                    note.verified_at = if is_ver { Some(Utc::now()) } else { None };
                                    dirty = true;
                                }
                                ui.add_space(4.0);
                                nsm::divider(ui, Some("ACTIONS"));
                                ui.add_space(4.0);
                                if ui.button("Save version snapshot").clicked() {
                                    note.sync_body_from_blocks();
                                    note.push_snapshot();
                                    dirty = true;
                                    ui.close_menu();
                                }
                                if ui.button("Export Markdown (.md)").clicked() {
                                    note.sync_body_from_blocks();
                                    let md = note.to_plain_markdown();
                                    let fname =
                                        format!("{}.md", note.title.replace(['/', '\\', ':'], "_"));
                                    if let Some(dest) = rfd::FileDialog::new()
                                        .set_file_name(fname)
                                        .add_filter("Markdown", &["md"])
                                        .save_file()
                                    {
                                        crate::engine::job_pool::JobPool::global()
                                            .spawn_background(move || {
                                                let _ = std::fs::write(&dest, md);
                                            });
                                    }
                                    ui.close_menu();
                                }
                                if ui.button("Duplicate page").clicked() {
                                    duplicate_active = true;
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui
                                    .button(RichText::new("Move to Trash").color(status_danger()))
                                    .clicked()
                                {
                                    trash_active = true;
                                    ui.close_menu();
                                }
                            },
                        );

                        if nsm::icon_button(
                            ui,
                            ("ntb_star", note.id),
                            if note.pinned {
                                IconKind::StarFilled
                            } else {
                                IconKind::Star
                            },
                            note.pinned,
                            ButtonSize::Sm,
                            if note.pinned {
                                "Remove from Favorites"
                            } else {
                                "Add to Favorites"
                            },
                        )
                        .clicked()
                        {
                            note.pinned = !note.pinned;
                            dirty = true;
                        }

                        if show_text_drawers {
                            if nsm::button(
                                ui,
                                "ntb_hist",
                                None,
                                &format!("History ({})", note.history.len()),
                                if cur_drawer_mode == 2 {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Ghost
                                },
                                26.0,
                            )
                            .clicked()
                            {
                                toggle_drawer = Some(if cur_drawer_mode == 2 { 0 } else { 2 });
                            }
                            let open_comments =
                                note.comments.iter().filter(|c| !c.resolved).count();
                            if nsm::button(
                                ui,
                                "ntb_cmts",
                                None,
                                &format!("Comments ({open_comments})"),
                                if cur_drawer_mode == 1 {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Ghost
                                },
                                26.0,
                            )
                            .clicked()
                            {
                                toggle_drawer = Some(if cur_drawer_mode == 1 { 0 } else { 1 });
                            }
                            if note.verified_at.is_some() {
                                nsm::status_badge(ui, ControlStatus::Success, "Verified");
                            }
                            if note.locked {
                                nsm::status_badge(ui, ControlStatus::Idle, "Locked");
                            }
                        }
                        if show_edited_ts {
                            ui.label(
                                RichText::new(friendly_edited_ago(note.updated_at))
                                    .size(11.5)
                                    .color(text_muted()),
                            );
                        }
                    });
                }
            });
        });

    let div_y = ui.cursor().top();
    ui.painter().hline(
        ui.max_rect().x_range(),
        div_y,
        Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.6)),
    );

    if let Some(dm) = toggle_drawer {
        ks.page_drawer_mode = dm;
        ks.side_peek_note_id = None;
    }
    if let Some(pid) = jump_page {
        ks.active_note_id = Some(pid);
        ks.record_recent_note(pid);
    }
    if duplicate_active
        && let Some(aid) = ks.active_note_id
        && let Some(orig) = ks.notes.iter().find(|n| n.id == aid).cloned()
    {
        let mut copy = orig;
        copy.id = Uuid::new_v4();
        copy.title = format!("{} (Copy)", copy.title);
        for b in &mut copy.blocks {
            b.id = Uuid::new_v4();
        }
        copy.updated_at = Utc::now();
        let cid = copy.id;
        ks.notes.push(copy);
        ks.active_note_id = Some(cid);
        dirty = true;
    }
    if trash_active && let Some(aid) = ks.active_note_id {
        if let Some(n) = ks.notes.iter_mut().find(|n| n.id == aid) {
            n.trashed = true;
            n.pinned = false;
        }
        ks.active_note_id = ks.notes.iter().find(|n| !n.trashed).map(|n| n.id);
        dirty = true;
    }
    if dirty {
        ks.dirty = true;
    }
}

// =================================================================================================
// 4. NOTION HOME (Greeting + Recently Visited Cards + My Tasks + Databases + Optional Bento)
// =================================================================================================

fn show_notion_home(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    today: NaiveDate,
    dark: bool,
    width: f32,
) {
    let hour = Local::now().hour();
    let greeting = if hour < 12 {
        "Good morning"
    } else if hour < 18 {
        "Good afternoon"
    } else {
        "Good evening"
    };
    let today_str = today.format("%Y-%m-%d").to_string();

    let col_w = (width - 64.0).clamp(320.0, 860.0);
    let side_pad = ((width - col_w) * 0.5).max(20.0);

    let mut open_page: Option<Uuid> = None;
    let mut open_db: Option<Uuid> = None;
    let mut open_template: Option<NotionTemplate> = None;
    let mut dirty = false;

    ScrollArea::vertical()
        .id_salt("notion_home_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(28.0);
            ui.horizontal(|ui| {
                ui.add_space(side_pad);
                ui.allocate_ui_with_layout(
                    vec2(col_w, ui.available_height().max(420.0)),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_max_width(col_w);

                        let mut create_blank = false;
                        let mut open_qf = false;
                        let mut open_tpls = false;
                        let mut create_db_home = false;

                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(greeting)
                                    .font(nsm::role_font(TypeRole::Display))
                                    .color(text_primary()),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(today.format("%A, %B %d").to_string())
                                    .font(nsm::role_font(TypeRole::MonoCaption))
                                    .color(text_muted()),
                            );
                            ui.add_space(12.0);
                            ui.horizontal_wrapped(|ui| {
                                let strip_w = 440.0_f32.min(col_w);
                                if col_w > strip_w {
                                    ui.add_space((col_w - strip_w) * 0.5);
                                }
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                if nsm::button(
                                    ui,
                                    "nh_act_new",
                                    Some(IconKind::Plus),
                                    "New Page",
                                    ButtonVariant::Primary,
                                    28.0,
                                )
                                .clicked()
                                {
                                    create_blank = true;
                                }
                                if nsm::button(
                                    ui,
                                    "nh_act_search",
                                    Some(IconKind::Search),
                                    "Quick Find",
                                    ButtonVariant::Secondary,
                                    28.0,
                                )
                                .clicked()
                                {
                                    open_qf = true;
                                }
                                if nsm::button(
                                    ui,
                                    "nh_act_tpl",
                                    Some(IconKind::Sparkles),
                                    "Templates",
                                    ButtonVariant::Secondary,
                                    28.0,
                                )
                                .clicked()
                                {
                                    open_tpls = true;
                                }
                                if nsm::button(
                                    ui,
                                    "nh_act_db",
                                    Some(IconKind::DatabaseGrid),
                                    "Database",
                                    ButtonVariant::Ghost,
                                    28.0,
                                )
                                .clicked()
                                {
                                    create_db_home = true;
                                }
                            });
                        });

                        if create_blank {
                            let nid = create_notion_page(ks, None);
                            open_page = Some(nid);
                        }
                        if open_qf {
                            ks.quick_find_open = true;
                        }
                        if open_tpls {
                            ks.templates_open = true;
                        }
                        if create_db_home {
                            let mut db = KnowledgeBase::default();
                            db.name = format!("Database {}", ks.bases.len() + 1);
                            let id = db.id;
                            ks.bases.push(db);
                            open_db = Some(id);
                            dirty = true;
                        }

                        ui.add_space(24.0);

                        nsm::divider(ui, Some("RECENTLY VISITED"));
                        ui.add_space(8.0);
                        ScrollArea::horizontal()
                            .id_salt("notion_home_recent_cards")
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    let mut ordered: Vec<&KnowledgeNote> =
                                        ks.notes.iter().filter(|n| !n.trashed).collect();
                                    ordered.sort_by_key(|n| std::cmp::Reverse(n.updated_at));
                                    for note in ordered.into_iter().take(6) {
                                        let (slot_rect, resp) = ui.allocate_exact_size(
                                            vec2(168.0, 148.0),
                                            Sense::click(),
                                        );
                                        let lift = super::motion::hover_fade(
                                            ui.ctx(),
                                            resp.id.with("nh_lift"),
                                            resp.hovered(),
                                        );
                                        let rect = slot_rect
                                            .shrink2(vec2(0.0, 4.0))
                                            .translate(vec2(0.0, -3.0 * lift));

                                        // Soft grounded drop shadow on hover
                                        if lift > 0.02 {
                                            let sh_r =
                                                rect.translate(vec2(0.0, 5.0 * lift)).expand(1.0);
                                            ui.painter().rect_filled(
                                                sh_r,
                                                CornerRadius::same(12),
                                                Color32::from_black_alpha(
                                                    (if dark { 90.0 } else { 32.0 } * lift) as u8,
                                                ),
                                            );
                                        }
                                        let border_col = if lift > 0.1 {
                                            accent_color().gamma_multiply(0.35 + 0.45 * lift)
                                        } else {
                                            border_subtle()
                                        };
                                        ui.painter().rect(
                                            rect,
                                            CornerRadius::same(12),
                                            card_fill(),
                                            Stroke::new(1.0_f32, border_col),
                                            StrokeKind::Inside,
                                        );

                                        let cov_rect =
                                            Rect::from_min_size(rect.min, vec2(rect.width(), 48.0));
                                        if note.cover != NotionCover::None {
                                            paint_cover_banner(
                                                ui.painter(),
                                                cov_rect,
                                                note.cover,
                                                CornerRadius {
                                                    nw: 12,
                                                    ne: 12,
                                                    sw: 0,
                                                    se: 0,
                                                },
                                            );
                                        } else {
                                            ui.painter().rect_filled(
                                                cov_rect,
                                                CornerRadius {
                                                    nw: 12,
                                                    ne: 12,
                                                    sw: 0,
                                                    se: 0,
                                                },
                                                fill_soft(),
                                            );
                                        }

                                        let badge_r = Rect::from_center_size(
                                            pos2(rect.left() + 24.0, cov_rect.bottom()),
                                            vec2(28.0, 28.0),
                                        );
                                        ui.painter().rect(
                                            badge_r,
                                            CornerRadius::same(8),
                                            card_fill(),
                                            Stroke::new(1.0_f32, border_subtle()),
                                            StrokeKind::Inside,
                                        );
                                        let g = if note.icon.is_empty() {
                                            "◇"
                                        } else {
                                            note.icon.as_str()
                                        };
                                        ui.painter().text(
                                            badge_r.center(),
                                            Align2::CENTER_CENTER,
                                            g,
                                            FontId::proportional(14.0),
                                            accent_color(),
                                        );

                                        let lbl = if note.title.trim().is_empty() {
                                            "Untitled"
                                        } else {
                                            note.title.as_str()
                                        };
                                        let t_rect = Rect::from_min_max(
                                            pos2(rect.left() + 12.0, cov_rect.bottom() + 18.0),
                                            pos2(rect.right() - 12.0, rect.bottom() - 24.0),
                                        );
                                        let galley = ui.painter().fonts(|f| {
                                            f.layout(
                                                lbl.to_owned(),
                                                FontId::new(13.0, semibold_family()),
                                                text_primary(),
                                                t_rect.width().max(40.0),
                                            )
                                        });
                                        ui.painter().with_clip_rect(t_rect).galley(
                                            t_rect.left_top(),
                                            galley,
                                            text_primary(),
                                        );
                                        ui.painter().text(
                                            pos2(rect.left() + 12.0, rect.bottom() - 14.0),
                                            Align2::LEFT_CENTER,
                                            friendly_edited_ago(note.updated_at),
                                            FontId::proportional(10.5),
                                            text_muted(),
                                        );

                                        if resp.clicked() {
                                            open_page = Some(note.id);
                                        }
                                    }
                                });
                            });

                        ui.add_space(20.0);

                        // Collapsible Notion Dashboard Overview (powered by Bento Dashboard)
                        egui::CollapsingHeader::new(
                            RichText::new("Workspace Dashboard & Analytics")
                                .size(12.5)
                                .family(semibold_family())
                                .color(text_secondary()),
                        )
                        .id_salt("notion_home_bento_hdr")
                        .default_open(false)
                        .show(ui, |ui| {
                            super::bento_dashboard::show_knowledge_bento_grid(
                                ui, ks, &today_str, dark,
                            );
                        });

                        ui.add_space(20.0);

                        let left_w = (col_w * 0.56 - 8.0).max(200.0);
                        let right_w = (col_w - left_w - 16.0).max(160.0);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 16.0;

                            let total_home_tasks = ks.tasks.len();
                            let done_home_tasks = ks.tasks.iter().filter(|t| t.done).count();
                            ui.vertical(|ui| {
                                ui.set_width(left_w);
                                nsm::card(ui, None, None, |ui| {
                                    let card_in_w = (left_w - 26.0).max(140.0);
                                    ui.set_width(card_in_w);
                                    nsm::checklist_ring(
                                        ui,
                                        Id::new("nh_tasks_ring"),
                                        "My Tasks",
                                        done_home_tasks,
                                        total_home_tasks,
                                    );
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        let te = nsm::input_group(
                                            ui,
                                            "nh_quick_add_grp",
                                            IconKind::Plus,
                                            &mut ks.quick_add_input,
                                            "Add a to-do…",
                                            (card_in_w - 64.0).max(100.0),
                                        );
                                        if (te.lost_focus()
                                            && ui.input(|i| i.key_pressed(Key::Enter)))
                                            || nsm::button(
                                                ui,
                                                "nh_add_btn",
                                                None,
                                                "Add",
                                                ButtonVariant::Primary,
                                                28.0,
                                            )
                                            .clicked()
                                        {
                                            let raw = std::mem::take(&mut ks.quick_add_input);
                                            ks.quick_add_task(&raw, today);
                                        }
                                    });
                                    ui.add_space(8.0);
                                    let mut shown = 0usize;
                                    for task in &mut ks.tasks {
                                        if shown >= 5 {
                                            break;
                                        }
                                        ui.horizontal(|ui| {
                                            if super::nsm::motion::animated_check_button(
                                                ui,
                                                Id::new(("nh_t", task.id)),
                                                &mut task.done,
                                                accent_color(),
                                            ) {
                                                dirty = true;
                                            }
                                            let rt = if task.done {
                                                RichText::new(&task.title)
                                                    .size(12.5)
                                                    .strikethrough()
                                                    .color(text_muted())
                                            } else {
                                                RichText::new(&task.title)
                                                    .size(12.5)
                                                    .color(text_primary())
                                            };
                                            ui.label(rt);
                                        });
                                        shown += 1;
                                    }
                                    for note in &mut ks.notes {
                                        if note.trashed || shown >= 10 {
                                            continue;
                                        }
                                        let nid = note.id;
                                        let ntitle = note.title.clone();
                                        let mut changed_note = false;
                                        for b in &mut note.blocks {
                                            if b.kind == NotionBlockKind::Todo
                                                && !b.checked
                                                && !b.text.trim().is_empty()
                                                && shown < 10
                                            {
                                                ui.horizontal(|ui| {
                                                    if super::nsm::motion::animated_check_button(
                                                        ui,
                                                        Id::new(("nh_bt", b.id)),
                                                        &mut b.checked,
                                                        accent_color(),
                                                    ) {
                                                        changed_note = true;
                                                    }
                                                    ui.label(
                                                        RichText::new(&b.text)
                                                            .size(12.5)
                                                            .color(text_primary()),
                                                    );
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if ui
                                                                .link(
                                                                    RichText::new(&ntitle)
                                                                        .size(10.5)
                                                                        .color(text_muted()),
                                                                )
                                                                .clicked()
                                                            {
                                                                open_page = Some(nid);
                                                            }
                                                        },
                                                    );
                                                });
                                                shown += 1;
                                            }
                                        }
                                        if changed_note {
                                            note.sync_body_from_blocks();
                                            note.updated_at = Utc::now();
                                            dirty = true;
                                        }
                                    }
                                });
                            });

                            ui.vertical(|ui| {
                                ui.set_width(right_w);
                                nsm::card(ui, None, None, |ui| {
                                    ui.set_width((right_w - 26.0).max(120.0));
                                    nsm::divider(ui, Some("DATABASES"));
                                    ui.add_space(4.0);
                                    for db in &ks.bases {
                                        if sidebar_row(
                                            ui,
                                            (right_w - 28.0).max(110.0),
                                            None,
                                            Some(IconKind::DatabaseGrid),
                                            &db.name,
                                            false,
                                            0.0,
                                            Some(&format!("{}", db.rows.len())),
                                        )
                                        .clicked()
                                        {
                                            open_db = Some(db.id);
                                        }
                                    }
                                    ui.add_space(10.0);
                                    nsm::divider(ui, Some("TEMPLATES"));
                                    ui.add_space(4.0);
                                    for tpl in [
                                        NotionTemplate::ClassNotes,
                                        NotionTemplate::ProjectHub,
                                        NotionTemplate::WeeklyAgenda,
                                        NotionTemplate::MeetingNotes,
                                    ] {
                                        if sidebar_row(
                                            ui,
                                            (right_w - 28.0).max(110.0),
                                            Some(tpl.icon()),
                                            None,
                                            tpl.label(),
                                            false,
                                            0.0,
                                            None,
                                        )
                                        .clicked()
                                        {
                                            open_template = Some(tpl);
                                        }
                                    }
                                });
                            });
                        });

                        ui.add_space(40.0);
                    },
                );
            });
        });

    if let Some(pid) = open_page {
        ks.active_note_id = Some(pid);
        ks.active_section = KnowledgeSection::Notes;
        ks.record_recent_note(pid);
    }
    if let Some(did) = open_db {
        ks.active_base_id = Some(did);
        ks.active_section = KnowledgeSection::Bases;
    }
    if let Some(tpl) = open_template {
        let p = KnowledgeNote::from_notion_template(tpl);
        let id = p.id;
        ks.notes.push(p);
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.record_recent_note(id);
        dirty = true;
    }
    if dirty {
        ks.dirty = true;
    }
}

// =================================================================================================
// 5. NOTION 20-BLOCK PAGE CANVAS (Used for Both Full-Page AND Database Side Peek!)
// =================================================================================================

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

fn slash_state_id() -> Id {
    Id::new("notion_slash_menu_state")
}

fn focus_block_id() -> Id {
    Id::new("notion_focus_block_id")
}

fn show_notion_page_canvas(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    today: NaiveDate,
    dark: bool,
    width: f32,
    override_note_id: Option<Uuid>,
) {
    let is_side_peek = override_note_id.is_some();
    let Some(aid) = override_note_id.or(ks.active_note_id) else {
        ui.add_space(48.0);
        if nsm::empty_state(
            ui,
            IconKind::Page,
            "No page selected",
            "Choose a page from the sidebar or start a fresh Notion page.",
            Some("Create a page"),
        ) {
            let id = create_notion_page(ks, None);
            ks.active_note_id = Some(id);
        }
        return;
    };

    let meta_arc = {
        use std::hash::{Hash, Hasher};
        let mut h = rustc_hash::FxHasher::default();
        aid.hash(&mut h);
        ks.notes.len().hash(&mut h);
        for n in &ks.notes {
            n.id.hash(&mut h);
            n.trashed.hash(&mut h);
            n.title.hash(&mut h);
            n.icon.hash(&mut h);
            n.blocks.len().hash(&mut h);
            n.body.len().hash(&mut h);
            n.updated_at.hash(&mut h);
        }
        let sig = h.finish();
        NOTE_META_CACHE.with(|c| {
            let mut slots = c.borrow_mut();
            if let Some((_, arc)) = slots.iter().find(|(cs, _)| *cs == sig) {
                return std::sync::Arc::clone(arc);
            }
            let bl: Vec<(Uuid, String, String)> = ks
                .notes
                .iter()
                .find(|n| n.id == aid)
                .map(|n| n.title.to_ascii_lowercase())
                .map(|target_low| {
                    ks.notes
                        .iter()
                        .filter(|other| {
                            !other.trashed
                                && other.id != aid
                                && (other
                                    .wikilinks()
                                    .iter()
                                    .any(|w| w.to_ascii_lowercase() == target_low)
                                    || other.blocks.iter().any(|b| {
                                        b.kind == NotionBlockKind::PageLink
                                            && b.target_id == Some(aid)
                                    }))
                        })
                        .map(|o| (o.id, o.icon.clone(), o.title.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let pl: BTreeMap<Uuid, (String, String)> = ks
                .notes
                .iter()
                .filter(|n| !n.trashed)
                .map(|n| (n.id, (n.icon.clone(), n.title.clone())))
                .collect();
            let mut sc: BTreeMap<Uuid, usize> = BTreeMap::new();
            for n in ks.notes.iter().filter(|n| !n.trashed) {
                for b in &n.blocks {
                    if b.kind == NotionBlockKind::SyncedBlock
                        && let Some(gid) = b.target_id
                    {
                        *sc.entry(gid).or_insert(0) += 1;
                    }
                }
            }
            let arc = std::sync::Arc::new((bl, pl, sc));
            if slots.len() >= 4 {
                slots.remove(0);
            }
            slots.push((sig, std::sync::Arc::clone(&arc)));
            arc
        })
    };
    let (backlinks, page_lookup, synced_counts) = (meta_arc.0.as_slice(), &meta_arc.1, &meta_arc.2);
    let default_db_id = ks.bases.first().map(|b| b.id);
    let has_synced_clip = ks.synced_clipboard.is_some();

    let mut jump_to_page: Option<Uuid> = None;
    let mut create_subpage_here = false;
    let mut open_full_db: Option<Uuid> = None;
    let mut open_row_peek: Option<(Uuid, usize)> = None;
    let mut synced_edit: Option<(Uuid, String, String)> = None;
    let mut copy_sync_block: Option<(Uuid, String, String)> = None;
    let mut paste_sync_after: Option<usize> = None;
    let mut dirty = false;

    let Some(note_idx) = ks.notes.iter().position(|n| n.id == aid) else {
        return;
    };
    ks.notes[note_idx].ensure_blocks();

    let toc_headings: Vec<(u8, String)> = ks.notes[note_idx]
        .blocks
        .iter()
        .filter_map(|b| match b.kind {
            NotionBlockKind::Heading1 if !b.text.trim().is_empty() => Some((1, b.text.clone())),
            NotionBlockKind::Heading2 if !b.text.trim().is_empty() => Some((2, b.text.clone())),
            NotionBlockKind::Heading3 if !b.text.trim().is_empty() => Some((3, b.text.clone())),
            _ => None,
        })
        .collect();

    let full_width = ks.notes[note_idx].full_width || is_side_peek;
    let col_w = if full_width {
        (width - if is_side_peek { 28.0 } else { 64.0 }).max(260.0)
    } else {
        (width - 64.0).clamp(320.0, 740.0)
    };
    let side_pad = ((width - col_w) * 0.5).max(if is_side_peek { 12.0 } else { 24.0 });

    ScrollArea::vertical()
        .id_salt(("notion_page_scroll", aid, is_side_peek))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // 1. FULL-BLEED MESH COVER BANNER + FLOATING OVERLAPPING GLASS ICON BADGE
            let has_cover = ks.notes[note_idx].cover != NotionCover::None;
            let mut cover_bottom_y = None;
            if has_cover {
                let cov_h = if is_side_peek { 108.0 } else { 164.0 };
                let (cov_rect, cov_resp) = ui.allocate_exact_size(vec2(width, cov_h), Sense::hover());
                cover_bottom_y = Some(cov_rect.bottom());
                paint_cover_banner(ui.painter(), cov_rect, ks.notes[note_idx].cover, CornerRadius::ZERO);

                // Floating glass Icon Badge overlapping the lower-left edge of the cover (signature Notion!)
                let badge_sz = if is_side_peek { 44.0_f32 } else { 56.0_f32 };
                let badge_rect = Rect::from_min_size(
                    pos2(cov_rect.left() + side_pad, cov_rect.bottom() - badge_sz * 0.56),
                    vec2(badge_sz, badge_sz),
                );
                ui.painter().rect_filled(badge_rect.translate(vec2(0.0, 4.0)), CornerRadius::same(16), Color32::from_black_alpha(if dark { 115 } else { 36 }));
                ui.painter().rect(badge_rect, CornerRadius::same(16), card_fill(), Stroke::new(1.5_f32, border_subtle()), StrokeKind::Inside);
                let g = if ks.notes[note_idx].icon.is_empty() { "◇" } else { ks.notes[note_idx].icon.as_str() };
                ui.painter().text(badge_rect.center(), Align2::CENTER_CENTER, g, FontId::proportional(badge_sz * 0.48), accent_color());

                let hovered = cov_resp.hovered() || ui.ctx().pointer_hover_pos().is_some_and(|p| cov_rect.contains(p));
                if hovered && !ks.notes[note_idx].locked {
                    let pill_r = Rect::from_min_max(
                        pos2(cov_rect.right() - 196.0, cov_rect.bottom() - 36.0),
                        pos2(cov_rect.right() - 16.0, cov_rect.bottom() - 8.0),
                    );
                    ui.painter().rect(pill_r, CornerRadius::same(8), card_fill().gamma_multiply(0.88), Stroke::new(1.0_f32, border_subtle()), StrokeKind::Inside);
                    let mut bar_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(pill_r.shrink2(vec2(6.0, 0.0)))
                            .layout(Layout::right_to_left(Align::Center)),
                    );
                    if bar_ui.small_button("Remove").clicked() {
                        ks.notes[note_idx].cover = NotionCover::None;
                        dirty = true;
                    }
                    bar_ui.menu_button("Change cover", |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.set_max_width(220.0);
                            for c in NotionCover::ALL {
                                if ui.selectable_label(ks.notes[note_idx].cover == c, c.label()).clicked() {
                                    ks.notes[note_idx].cover = c;
                                    dirty = true;
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                }
            }

            let _ = cover_bottom_y;
            ui.add_space(if has_cover { if is_side_peek { 26.0 } else { 34.0 } } else if is_side_peek { 16.0 } else { 32.0 });

            // 2. CENTERED NOTION COLUMN
            ui.horizontal(|ui| {
                ui.add_space(side_pad);
                ui.allocate_ui_with_layout(vec2(col_w, ui.available_height().max(380.0)), Layout::top_down(Align::Min), |ui| {
                    ui.set_max_width(col_w);
                    let locked = ks.notes[note_idx].locked;
                    let page_font = ks.notes[note_idx].font;
                    let scale = if ks.notes[note_idx].small_text { 0.88_f32 } else { 1.0_f32 };

                    // Subtle Notion hover action strip (`Icon`, `+ Cover`, `+ Sub-page`, `Paste Synced`)
                    if !locked {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.menu_button(
                                RichText::new(format!("{}  Change icon", if ks.notes[note_idx].icon.is_empty() { "◇" } else { ks.notes[note_idx].icon.as_str() }))
                                    .size(11.5)
                                    .color(text_muted()),
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.set_max_width(184.0);
                                        for g in PAGE_ICONS {
                                            if ui.selectable_label(ks.notes[note_idx].icon == g, RichText::new(g).size(15.0)).clicked() {
                                                ks.notes[note_idx].icon = g.to_owned();
                                                dirty = true;
                                                ui.close_menu();
                                            }
                                        }
                                    });
                                },
                            );
                            if ks.notes[note_idx].cover == NotionCover::None {
                                ui.menu_button(RichText::new("+ Add cover").size(11.5).color(text_muted()), |ui| {
                                    for c in NotionCover::ALL {
                                        if c != NotionCover::None && ui.selectable_label(false, c.label()).clicked() {
                                            ks.notes[note_idx].cover = c;
                                            dirty = true;
                                            ui.close_menu();
                                        }
                                    }
                                });
                            }
                            if !is_side_peek
                                && ui.add(egui::Button::new(RichText::new("+ Sub-page").size(11.5).color(text_muted())).frame(false)).clicked()
                            {
                                create_subpage_here = true;
                            }
                            if has_synced_clip
                                && ui.add(egui::Button::new(RichText::new("↻ Paste Synced Block").size(11.5).color(status_danger())).frame(false)).clicked()
                            {
                                paste_sync_after = Some(ks.notes[note_idx].blocks.len().saturating_sub(1));
                            }
                        });
                        ui.add_space(4.0);
                    }

                    // Huge Frameless 36 px Notion Title (shows inline icon only when no cover badge is drawn)
                    ui.horizontal(|ui| {
                        let t_sz = if is_side_peek { 26.0 } else { 36.0 } * scale;
                        if !has_cover {
                            let g = if ks.notes[note_idx].icon.is_empty() { "◇" } else { ks.notes[note_idx].icon.as_str() };
                            ui.label(RichText::new(g).size(t_sz * 0.85).color(accent_color()));
                            ui.add_space(6.0);
                        }
                        ui.add_enabled_ui(!locked, |ui| {
                            let title_id = Id::new(("notion_pg_title", aid, is_side_peek));
                            let title_focused = ui.ctx().memory(|m| m.has_focus(title_id));
                            let title_enter = title_focused
                                && ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                            if title_enter && let Some(first_b) = ks.notes[note_idx].blocks.first() {
                                ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), first_b.id));
                            }
                            if ui
                                .add(
                                    egui::TextEdit::multiline(&mut ks.notes[note_idx].title)
                                        .id(title_id)
                                        .font(FontId::new(t_sz, page_font_family(page_font, true)))
                                        .frame(false)
                                        .desired_rows(1)
                                        .hint_text("Untitled")
                                        .desired_width((col_w - if has_cover { 8.0 } else { 44.0 }).max(160.0)),
                                )
                                .changed()
                            {
                                ks.notes[note_idx].title = ks.notes[note_idx].title.replace('\n', " ");
                                ks.notes[note_idx].updated_at = Utc::now();
                                dirty = true;
                            }
                        });
                    });

                    ui.add_space(6.0);

                    if !backlinks.is_empty() {
                        egui::CollapsingHeader::new(RichText::new(format!("{} backlink(s)", backlinks.len())).size(11.5).color(text_muted()))
                            .id_salt(("notion_bl", aid, is_side_peek))
                            .show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    for (bid, bicon, btitle) in backlinks {
                                        let g = if bicon.is_empty() { "◇" } else { bicon.as_str() };
                                        if super::widgets::tool_chip(ui, &format!("{g} {btitle}"), false).clicked() {
                                            jump_to_page = Some(*bid);
                                        }
                                    }
                                });
                            });
                        ui.add_space(4.0);
                    }

                    show_notion_page_properties(
                        ui,
                        &mut ks.notes[note_idx],
                        &mut ks.note_tag_draft,
                        &mut ks.note_prop_key_draft,
                        &mut ks.note_prop_val_draft,
                        locked,
                        &mut dirty,
                    );

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(12.0);

                    // =========================================================================
                    // 20-TYPE NOTION BLOCK STREAM
                    // =========================================================================
                    let mut insert_after: Option<(usize, NotionBlock)> = None;
                    let mut remove_idx: Option<usize> = None;
                    let mut move_swap: Option<(usize, usize)> = None;
                    let mut duplicate_idx: Option<usize> = None;
                    let mut spawn_subpage_for_block: Option<usize> = None;
                    let mut open_slash_for: Option<Uuid> = None;

                    let block_count = ks.notes[note_idx].blocks.len();
                    let mut numbered_counter = 0usize;
                    let pending_focus = ui.ctx().data(|d| d.get_temp::<Uuid>(focus_block_id()));
                    let mut consumed_focus = false;

                    for bi in 0..block_count {
                        let bkind = ks.notes[note_idx].blocks[bi].kind;
                        if bkind == NotionBlockKind::NumberedList {
                            numbered_counter += 1;
                        } else {
                            numbered_counter = 0;
                        }
                        let bid = ks.notes[note_idx].blocks[bi].id;

                        ui.push_id((bid, is_side_peek), |ui| {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;

                                // Left 42 px Hover Gutter (`+` & `⋮⋮`)
                                let gutter_w = 42.0_f32;
                                let (g_rect, _) = ui.allocate_exact_size(vec2(gutter_w, 26.0), Sense::hover());
                                let row_band = Rect::from_min_size(g_rect.min, vec2(col_w, 38.0));
                                let show_gutter = !locked && ui.ctx().pointer_hover_pos().is_some_and(|p| row_band.contains(p));
                                if show_gutter {
                                    let mut g_ui = ui.new_child(
                                        egui::UiBuilder::new().max_rect(g_rect).layout(Layout::left_to_right(Align::Center)),
                                    );
                                    g_ui.spacing_mut().item_spacing.x = 2.0;
                                    if g_ui
                                        .add(egui::Button::new(RichText::new("+").size(13.0).color(text_muted())).frame(false))
                                        .on_hover_text("Add block below (/)")
                                        .clicked()
                                    {
                                        let new_b = NotionBlock::new(NotionBlockKind::Paragraph, "");
                                        open_slash_for = Some(new_b.id);
                                        insert_after = Some((bi, new_b));
                                    }
                                    g_ui.menu_button(RichText::new("⋮⋮").size(12.0).color(text_muted()), |ui| {
                                        ui.set_min_width(184.0);
                                        ui.menu_button("Turn into", |ui| {
                                            ScrollArea::vertical().id_salt(("turn_into", bid)).max_height(260.0).show(ui, |ui| {
                                                for k in NotionBlockKind::SLASH_ITEMS {
                                                    if ui.selectable_label(bkind == k, format!("{}  {}", k.badge(), k.label())).clicked() {
                                                        let blk = &mut ks.notes[note_idx].blocks[bi];
                                                        blk.kind = k;
                                                        if k == NotionBlockKind::SimpleTable && blk.table_rows.is_empty() {
                                                            blk.table_rows = NotionBlock::new(NotionBlockKind::SimpleTable, "").table_rows;
                                                        } else if k == NotionBlockKind::Callout && blk.tint.is_none() {
                                                            blk.tint = Some(CategoryTint::Sky);
                                                            blk.details = "✦".into();
                                                        } else if k == NotionBlockKind::Bookmark && blk.details.is_empty() {
                                                            blk.details = "https://".into();
                                                        } else if k == NotionBlockKind::SyncedBlock && blk.target_id.is_none() {
                                                            blk.target_id = Some(Uuid::new_v4());
                                                        } else if k == NotionBlockKind::InlineDatabase && blk.target_id.is_none() {
                                                            blk.target_id = default_db_id;
                                                        } else if k == NotionBlockKind::PageLink && blk.target_id.is_none() {
                                                            spawn_subpage_for_block = Some(bi);
                                                        }
                                                        dirty = true;
                                                        ui.close_menu();
                                                    }
                                                }
                                            });
                                        });
                                        ui.menu_button("Color", |ui| {
                                            if ui.selectable_label(ks.notes[note_idx].blocks[bi].tint.is_none(), "Default").clicked() {
                                                ks.notes[note_idx].blocks[bi].tint = None;
                                                dirty = true;
                                                ui.close_menu();
                                            }
                                            for t in CategoryTint::ALL {
                                                if ui.selectable_label(ks.notes[note_idx].blocks[bi].tint == Some(t), t.label()).clicked() {
                                                    ks.notes[note_idx].blocks[bi].tint = Some(t);
                                                    dirty = true;
                                                    ui.close_menu();
                                                }
                                            }
                                        });
                                        if ui.button("↻ Copy & Sync block").clicked() {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            blk.kind = NotionBlockKind::SyncedBlock;
                                            let gid = *blk.target_id.get_or_insert_with(Uuid::new_v4);
                                            copy_sync_block = Some((gid, blk.text.clone(), blk.details.clone()));
                                            dirty = true;
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if bi > 0 && ui.button("Move up").clicked() {
                                            move_swap = Some((bi, bi - 1));
                                            ui.close_menu();
                                        }
                                        if bi + 1 < block_count && ui.button("Move down").clicked() {
                                            move_swap = Some((bi, bi + 1));
                                            ui.close_menu();
                                        }
                                        if ui.button("Duplicate").clicked() {
                                            duplicate_idx = Some(bi);
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button(RichText::new("Delete").color(status_danger())).clicked() {
                                            remove_idx = Some(bi);
                                            ui.close_menu();
                                        }
                                    });
                                }

                                let content_w = (col_w - gutter_w - 8.0).max(180.0);
                                ui.allocate_ui_with_layout(vec2(content_w, 24.0), Layout::top_down(Align::Min), |ui| {
                                    ui.set_max_width(content_w);
                                    let want_focus = pending_focus == Some(bid);
                                    if want_focus {
                                        consumed_focus = true;
                                    }

                                    let mut block_enter = false;
                                    let mut block_backspace_empty = false;

                                    match bkind {
                                        NotionBlockKind::Divider => {
                                            ui.add_space(10.0);
                                            ui.separator();
                                            ui.add_space(10.0);
                                        }
                                        NotionBlockKind::TableOfContents => {
                                            Frame::new()
                                                .fill(fill_soft())
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(12, 8))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(140.0));
                                                    ui.label(RichText::new("TABLE OF CONTENTS").size(10.0).family(semibold_family()).color(text_muted()));
                                                    ui.add_space(4.0);
                                                    if toc_headings.is_empty() {
                                                        ui.label(RichText::new("Add Heading 1–3 blocks to populate Table of Contents.").size(11.5).color(text_muted()));
                                                    } else {
                                                        for (lvl, htxt) in &toc_headings {
                                                            ui.horizontal(|ui| {
                                                                ui.add_space(((lvl.saturating_sub(1)) as f32) * 14.0);
                                                                ui.label(RichText::new(htxt).size(12.0 * scale).color(text_secondary()));
                                                            });
                                                        }
                                                    }
                                                });
                                        }
                                        NotionBlockKind::Equation => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            Frame::new()
                                                .fill(fill_soft())
                                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(16, 12))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 32.0).max(140.0));
                                                    ui.vertical_centered(|ui| {
                                                        ui.label(RichText::new("∑  BLOCK EQUATION").size(9.5).family(semibold_family()).color(text_muted()));
                                                        ui.add_space(4.0);
                                                        ui.add_enabled_ui(!locked, |ui| {
                                                            let resp = ui.add(
                                                                egui::TextEdit::singleline(&mut blk.text)
                                                                    .font(FontId::new(16.0 * scale, mono_family()))
                                                                    .horizontal_align(Align::Center)
                                                                    .frame(false)
                                                                    .hint_text("E = mc^2")
                                                                    .desired_width((content_w - 48.0).max(120.0)),
                                                            );
                                                            if want_focus {
                                                                resp.request_focus();
                                                            }
                                                            if resp.changed() {
                                                                dirty = true;
                                                            }
                                                        });
                                                    });
                                                });
                                        }
                                        NotionBlockKind::Bookmark => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(12, 12))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(140.0));
                                                    let inner_bm_w = (content_w - 24.0).max(140.0);
                                                    let has_open = blk.details.starts_with("http");
                                                    let text_bm_w = (inner_bm_w - if has_open { 96.0 } else { 28.0 }).max(96.0);
                                                    ui.horizontal(|ui| {
                                                        ui.label(RichText::new("⌘").size(15.0).color(accent_color()));
                                                        ui.vertical(|ui| {
                                                            ui.set_width(text_bm_w);
                                                            ui.add_enabled_ui(!locked, |ui| {
                                                                if ui.add(egui::TextEdit::singleline(&mut blk.text).font(FontId::new(13.5 * scale, semibold_family())).frame(false).hint_text("Bookmark title…").desired_width(text_bm_w)).changed() {
                                                                    dirty = true;
                                                                }
                                                                if ui.add(egui::TextEdit::singleline(&mut blk.details).font(FontId::new(11.5, mono_family())).text_color(accent_color()).frame(false).hint_text("https://…").desired_width(text_bm_w)).changed() {
                                                                    dirty = true;
                                                                }
                                                            });
                                                        });
                                                        if has_open {
                                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                                if nsm::button(ui, ("nbm_open", bid), None, "Open ↗", ButtonVariant::Secondary, 24.0).clicked() {
                                                                    ui.ctx().open_url(egui::OpenUrl::new_tab(blk.details.clone()));
                                                                }
                                                            });
                                                        }
                                                    });
                                                });
                                        }
                                        NotionBlockKind::Columns2 => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let col_half = ((content_w - 12.0) * 0.5).max(100.0);
                                            ui.horizontal_top(|ui| {
                                                ui.spacing_mut().item_spacing.x = 12.0;
                                                for side in 0..2 {
                                                    ui.allocate_ui_with_layout(vec2(col_half, 52.0), Layout::top_down(Align::Min), |ui| {
                                                        Frame::new()
                                                            .fill(fill_soft())
                                                            .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                            .corner_radius(CornerRadius::same(8))
                                                            .inner_margin(Margin::same(8))
                                                            .show(ui, |ui| {
                                                                ui.set_width((col_half - 16.0).max(80.0));
                                                                let buf = if side == 0 { &mut blk.text } else { &mut blk.details };
                                                                ui.add_enabled_ui(!locked, |ui| {
                                                                    if ui.add(egui::TextEdit::multiline(buf).font(FontId::new(13.0 * scale, page_font_family(page_font, false))).frame(false).desired_rows(2).desired_width(f32::INFINITY).hint_text(if side == 0 { "Column 1…" } else { "Column 2…" })).changed() {
                                                                        dirty = true;
                                                                    }
                                                                });
                                                            });
                                                    });
                                                }
                                            });
                                        }
                                        NotionBlockKind::SyncedBlock => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let gid = *blk.target_id.get_or_insert_with(Uuid::new_v4);
                                            let copies = synced_counts.get(&gid).copied().unwrap_or(1);
                                            Frame::new()
                                                .fill(status_danger().gamma_multiply(0.06))
                                                .stroke(Stroke::new(1.5_f32, status_danger().gamma_multiply(0.65)))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::symmetric(12, 8))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(140.0));
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(format!("↻ Synced across {copies} instance(s)"))
                                                                .size(10.5)
                                                                .family(semibold_family())
                                                                .color(status_danger()),
                                                        );
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            if ui.small_button("Copy & sync").clicked() {
                                                                copy_sync_block = Some((gid, blk.text.clone(), blk.details.clone()));
                                                            }
                                                        });
                                                    });
                                                    ui.add_space(4.0);
                                                    ui.add_enabled_ui(!locked, |ui| {
                                                        let resp = ui.add(
                                                            egui::TextEdit::multiline(&mut blk.text)
                                                                .font(FontId::new(13.5 * scale, page_font_family(page_font, false)))
                                                                .frame(false)
                                                                .desired_rows(1)
                                                                .desired_width(f32::INFINITY)
                                                                .hint_text("Edit synced content — updates live on every page…"),
                                                        );
                                                        if want_focus {
                                                            resp.request_focus();
                                                        }
                                                        if resp.changed() {
                                                            synced_edit = Some((gid, blk.text.clone(), blk.details.clone()));
                                                            dirty = true;
                                                        }
                                                    });
                                                });
                                        }
                                        NotionBlockKind::PageLink => {
                                            let tid = ks.notes[note_idx].blocks[bi].target_id;
                                            let (picon, ptitle) = tid
                                                .and_then(|t| page_lookup.get(&t).cloned())
                                                .unwrap_or_else(|| ("◇".into(), ks.notes[note_idx].blocks[bi].text.clone()));
                                            let lbl = if ptitle.trim().is_empty() { "Untitled" } else { ptitle.as_str() };
                                            let (r, resp) = ui.allocate_exact_size(vec2(content_w, 32.0), Sense::click());
                                            if resp.hovered() {
                                                ui.painter().rect_filled(r, CornerRadius::same(8), fill_soft());
                                            }
                                            ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::CENTER_CENTER, &picon, FontId::proportional(14.0), accent_color());
                                            let link_clip = Rect::from_min_max(pos2(r.left() + 26.0, r.top()), pos2((r.right() - 26.0).max(r.left() + 40.0), r.bottom()));
                                            ui.painter().with_clip_rect(link_clip).text(pos2(r.left() + 28.0, r.center().y), Align2::LEFT_CENTER, lbl, FontId::new(14.0 * scale, page_font_family(page_font, true)), text_primary());
                                            ui.painter().text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, "↗", FontId::proportional(12.0), text_muted());
                                            if resp.clicked() {
                                                if let Some(t) = tid {
                                                    jump_to_page = Some(t);
                                                } else {
                                                    spawn_subpage_for_block = Some(bi);
                                                }
                                            }
                                        }
                                        NotionBlockKind::InlineDatabase => {
                                            let all_db_choices: Vec<(Uuid, String)> = ks.bases.iter().map(|b| (b.id, b.name.clone())).collect();
                                            let target_db = ks.notes[note_idx].blocks[bi].target_id.or(default_db_id);
                                            let mut linked_view = ks.notes[note_idx].blocks[bi].view_override;
                                            let mut linked_filter = ks.notes[note_idx].blocks[bi].filter_override.clone();
                                            let mut switch_target_db: Option<Uuid> = None;

                                            if let Some(db_id) = target_db
                                                && let Some(db) = ks.bases.iter_mut().find(|b| b.id == db_id)
                                            {
                                                let saved_view = db.view;
                                                if let Some(ov) = linked_view {
                                                    db.view = ov;
                                                }
                                                Frame::new()
                                                    .fill(card_fill())
                                                    .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                    .corner_radius(CornerRadius::same(12))
                                                    .inner_margin(Margin::same(12))
                                                    .show(ui, |ui| {
                                                        ui.set_width((content_w - 24.0).max(180.0));
                                                        ui.horizontal_wrapped(|ui| {
                                                            ui.label(RichText::new("↗").size(13.0).color(accent_color()));
                                                            egui::ComboBox::from_id_salt(("linked_db_pick", bid))
                                                                .selected_text(RichText::new(&db.name).size(13.5).family(semibold_family()).color(text_primary()))
                                                                .width(160.0)
                                                                .show_ui(ui, |ui| {
                                                                    for (cid, cname) in &all_db_choices {
                                                                        if ui.selectable_label(*cid == db_id, cname).clicked() {
                                                                            switch_target_db = Some(*cid);
                                                                        }
                                                                    }
                                                                });
                                                            let _ = nsm::input_group(ui, ("linked_db_flt", bid), IconKind::Search, &mut linked_filter, "View filter…", 132.0);
                                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                                if ui.small_button("Open full page ↗").clicked() {
                                                                    open_full_db = Some(db_id);
                                                                }
                                                            });
                                                        });
                                                        ui.add_space(6.0);
                                                        let (d_dirty, row_open) = show_notion_database_widget(
                                                            ui,
                                                            db,
                                                            &mut linked_filter,
                                                            &mut ks.db_new_col,
                                                            &mut ks.db_sort_col,
                                                            &mut ks.db_chart_by,
                                                            &mut ks.db_form_draft,
                                                            &mut ks.db_auto_open,
                                                            &ks.events,
                                                            today,
                                                            dark,
                                                            true,
                                                        );
                                                        if db.view != linked_view.unwrap_or(saved_view) {
                                                            linked_view = Some(db.view);
                                                            dirty = true;
                                                        }
                                                        db.view = saved_view;
                                                        if d_dirty {
                                                            dirty = true;
                                                        }
                                                        if let Some(ridx) = row_open {
                                                            open_row_peek = Some((db_id, ridx));
                                                        }
                                                    });
                                            }
                                            if let Some(new_tid) = switch_target_db {
                                                ks.notes[note_idx].blocks[bi].target_id = Some(new_tid);
                                                dirty = true;
                                            }
                                            if ks.notes[note_idx].blocks[bi].view_override != linked_view {
                                                ks.notes[note_idx].blocks[bi].view_override = linked_view;
                                            }
                                            if ks.notes[note_idx].blocks[bi].filter_override != linked_filter {
                                                ks.notes[note_idx].blocks[bi].filter_override = linked_filter;
                                                dirty = true;
                                            }
                                        }
                                        NotionBlockKind::Button => {
                                            let mut run_action: Option<(String, Option<Uuid>)> = None;
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let action_kind = if blk.details.is_empty() { "add_row" } else { blk.details.as_str() }.to_string();
                                            let btn_lbl = if blk.text.trim().is_empty() {
                                                match action_kind.as_str() {
                                                    "new_subpage" => "New Sub-page",
                                                    "checkin" => "Insert Daily Check-in",
                                                    "stamp_date" => "Stamp Today's Date",
                                                    _ => "Add Row to Database",
                                                }
                                            } else {
                                                blk.text.as_str()
                                            }
                                            .to_string();
                                            Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(Margin::symmetric(12, 8))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(160.0));
                                                    ui.horizontal_wrapped(|ui| {
                                                        if nsm::button(ui, ("nblk_btn_run", bid), Some(IconKind::Sparkles), &btn_lbl, ButtonVariant::Primary, 28.0).clicked() {
                                                            run_action = Some((action_kind.clone(), blk.target_id.or(default_db_id)));
                                                        }
                                                        if !locked {
                                                            ui.add_space(6.0);
                                                            if ui.add(egui::TextEdit::singleline(&mut blk.text).frame(false).hint_text("Button label…").desired_width(120.0)).changed() {
                                                                dirty = true;
                                                            }
                                                            egui::ComboBox::from_id_salt(("nblk_btn_act", bid))
                                                                .width(128.0)
                                                                .selected_text(match blk.details.as_str() {
                                                                    "new_subpage" => "Create Sub-page",
                                                                    "checkin" => "Insert Check-in",
                                                                    "stamp_date" => "Stamp Today",
                                                                    _ => "Add DB Row",
                                                                })
                                                                .show_ui(ui, |ui| {
                                                                    for (k, lbl) in [
                                                                        ("add_row", "Add DB Row"),
                                                                        ("new_subpage", "Create Sub-page"),
                                                                        ("checkin", "Insert Check-in"),
                                                                        ("stamp_date", "Stamp Today"),
                                                                    ] {
                                                                        if ui.selectable_label(blk.details == k, lbl).clicked() {
                                                                            blk.details = k.to_owned();
                                                                            dirty = true;
                                                                        }
                                                                    }
                                                                });
                                                        }
                                                    });
                                                });
                                            if let Some((act, target_db)) = run_action {
                                                match act.as_str() {
                                                    "new_subpage" => create_subpage_here = true,
                                                    "checkin" => {
                                                        let mut todo = NotionBlock::new(
                                                            NotionBlockKind::Todo,
                                                            format!("◷ {} — Focus priority", today.format("%Y-%m-%d")),
                                                        );
                                                        todo.checked = false;
                                                        ks.notes[note_idx].blocks.insert(bi + 1, todo);
                                                        dirty = true;
                                                    }
                                                    "stamp_date" => {
                                                        let nb = NotionBlock::new(
                                                            NotionBlockKind::Paragraph,
                                                            format!("◷ {}", today.format("%A, %B %d, %Y")),
                                                        );
                                                        ks.notes[note_idx].blocks.insert(bi + 1, nb);
                                                        dirty = true;
                                                    }
                                                    _ => {
                                                        if let Some(did) = target_db
                                                            && let Some(db) = ks.bases.iter_mut().find(|b| b.id == did)
                                                        {
                                                            let mut row = BTreeMap::new();
                                                            row.insert("Name".into(), format!("Quick item {}", db.rows.len() + 1));
                                                            row.insert("Status".into(), db.status_options.first().cloned().unwrap_or_else(|| "Planned".into()));
                                                            row.insert("Priority".into(), "Normal".into());
                                                            row.insert("Due".into(), today.format("%Y-%m-%d").to_string());
                                                            db.rows.push(row);
                                                            let ridx = db.rows.len() - 1;
                                                            db.run_automations_on_add(ridx, today);
                                                            dirty = true;
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        NotionBlockKind::SimpleTable => {
                                            let tbl_rows = &mut ks.notes[note_idx].blocks[bi].table_rows;
                                            if tbl_rows.is_empty() {
                                                *tbl_rows = NotionBlock::new(NotionBlockKind::SimpleTable, "").table_rows;
                                            }
                                            let cols = tbl_rows[0].len().max(1);
                                            let cell_w = ((content_w - 24.0) / cols as f32).clamp(84.0, 220.0);
                                            Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::same(8))
                                                .show(ui, |ui| {
                                                    ui.set_max_width((content_w - 16.0).max(160.0));
                                                    ScrollArea::horizontal().id_salt(("notion_stbl_h", bid)).show(ui, |ui| {
                                                        egui::Grid::new(("notion_stbl", bid)).striped(true).spacing([6.0, 4.0]).show(ui, |ui| {
                                                            for (ri, row) in tbl_rows.iter_mut().enumerate() {
                                                                if row.len() < cols {
                                                                    row.resize(cols, String::new());
                                                                }
                                                                for cell in row.iter_mut() {
                                                                    let font = FontId::new(12.5 * scale, if ri == 0 { semibold_family() } else { page_font_family(page_font, false) });
                                                                    ui.add_enabled_ui(!locked, |ui| {
                                                                        if ui.add_sized([cell_w, 24.0], egui::TextEdit::singleline(cell).font(font).frame(false)).changed() {
                                                                            dirty = true;
                                                                        }
                                                                    });
                                                                }
                                                                ui.end_row();
                                                            }
                                                        });
                                                    });
                                                    if !locked {
                                                        ui.add_space(4.0);
                                                        ui.horizontal(|ui| {
                                                            if ui.small_button("+ Row").clicked() {
                                                                tbl_rows.push(vec![String::new(); cols]);
                                                                dirty = true;
                                                            }
                                                            if cols < 6 && ui.small_button("+ Column").clicked() {
                                                                for (ri, row) in tbl_rows.iter_mut().enumerate() {
                                                                    row.push(if ri == 0 { format!("Col {}", cols + 1) } else { String::new() });
                                                                }
                                                                dirty = true;
                                                            }
                                                        });
                                                    }
                                                });
                                        }
                                        NotionBlockKind::Code => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(Margin::same(12))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 24.0).max(160.0));
                                                    let is_mermaid = blk.details.trim().eq_ignore_ascii_case("mermaid");
                                                    let mmd_mode_id = Id::new(("mmd_mode", bid));
                                                    let mut mmd_mode: u8 = if is_mermaid {
                                                        ui.ctx().data(|d| d.get_temp::<u8>(mmd_mode_id)).unwrap_or(1)
                                                    } else {
                                                        0
                                                    };
                                                    ui.horizontal(|ui| {
                                                        super::icons::paint_icon(
                                                            ui.painter(),
                                                            Rect::from_center_size(ui.cursor().min + vec2(8.0, 12.0), vec2(14.0, 14.0)),
                                                            IconKind::Terminal,
                                                            text_muted(),
                                                        );
                                                        ui.add_space(18.0);
                                                        ui.add_enabled_ui(!locked, |ui| {
                                                            if ui.add(egui::TextEdit::singleline(&mut blk.details).font(FontId::new(11.5, mono_family())).text_color(text_secondary()).frame(false).hint_text("language (or mermaid)").desired_width(116.0)).changed() {
                                                                dirty = true;
                                                            }
                                                        });
                                                        if is_mermaid {
                                                            let _ = nsm::button_group(ui, ("mmd_grp", bid), &mut mmd_mode, &[(0u8, "Code"), (1, "Split"), (2, "Preview")]);
                                                            ui.ctx().data_mut(|d| d.insert_temp(mmd_mode_id, mmd_mode));
                                                        }
                                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                            let _ = nsm::copy_button(ui, Id::new(("ncode_cp", bid)), &blk.text, "Copy");
                                                        });
                                                    });
                                                    ui.add_space(6.0);
                                                    ui.separator();
                                                    ui.add_space(6.0);
                                                    if !is_mermaid || mmd_mode != 2 {
                                                        ui.add_enabled_ui(!locked, |ui| {
                                                            if ui.add(egui::TextEdit::multiline(&mut blk.text).font(FontId::new(12.5 * scale, mono_family())).frame(false).desired_rows(3).desired_width(f32::INFINITY).hint_text(if is_mermaid { "graph TD\nA[Start] --> B{Check}\nB -->|Yes| C(Done)" } else { "// Write code…" })).changed() {
                                                                dirty = true;
                                                            }
                                                        });
                                                    }
                                                    if is_mermaid && mmd_mode != 0 {
                                                        if mmd_mode == 1 {
                                                            ui.add_space(8.0);
                                                        }
                                                        paint_mermaid_preview(ui, &blk.text, (content_w - 32.0).max(200.0));
                                                    }
                                                });
                                        }
                                        NotionBlockKind::Callout => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let (fill, bar, txt) = tint_colors(blk.tint.unwrap_or(CategoryTint::Sky), dark);
                                            let fr = Frame::new()
                                                .fill(fill)
                                                .stroke(Stroke::new(1.0_f32, bar.gamma_multiply(0.45)))
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(Margin::symmetric(16, 12))
                                                .show(ui, |ui| {
                                                    ui.set_width((content_w - 32.0).max(140.0));
                                                    ui.horizontal_top(|ui| {
                                                        let (ib_r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                                                        ui.painter().rect_filled(ib_r, CornerRadius::same(8), bar.gamma_multiply(0.18));
                                                        let g = if blk.details.is_empty() { "✦" } else { blk.details.as_str() };
                                                        ui.painter().text(ib_r.center(), Align2::CENTER_CENTER, g, FontId::proportional(14.0), bar);
                                                        ui.add_space(6.0);
                                                        ui.add_enabled_ui(!locked, |ui| {
                                                            let resp = ui.add(egui::TextEdit::multiline(&mut blk.text).font(FontId::new(13.5 * scale, page_font_family(page_font, false))).text_color(txt).frame(false).desired_rows(1).desired_width(f32::INFINITY).hint_text("Type a callout…"));
                                                            if want_focus {
                                                                resp.request_focus();
                                                            }
                                                            if resp.changed() {
                                                                dirty = true;
                                                            }
                                                        });
                                                    });
                                                });
                                            let accent_bar = Rect::from_min_size(pos2(fr.response.rect.left() + 1.0, fr.response.rect.top() + 8.0), vec2(3.0, (fr.response.rect.height() - 16.0).max(8.0)));
                                            ui.painter().rect_filled(accent_bar, CornerRadius::same(2), bar);
                                        }
                                        NotionBlockKind::Toggle | NotionBlockKind::ToggleHeading => {
                                            let is_hdr = bkind == NotionBlockKind::ToggleHeading;
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            if is_hdr && bi > 0 {
                                                ui.add_space(6.0);
                                            }
                                            ui.horizontal(|ui| {
                                                if ui.add(egui::Button::new(RichText::new(if blk.checked { "▾" } else { "▸" }).size(if is_hdr { 16.0 } else { 13.0 }).color(text_secondary())).frame(false)).clicked() {
                                                    blk.checked = !blk.checked;
                                                    dirty = true;
                                                }
                                                ui.add_enabled_ui(!locked, |ui| {
                                                    let t_sz = if is_hdr { 20.5 * scale } else { 14.0 * scale };
                                                    let resp = ui.add(egui::TextEdit::singleline(&mut blk.text).font(FontId::new(t_sz, page_font_family(page_font, true))).frame(false).hint_text(if is_hdr { "Toggle Heading 2…" } else { "Toggle…" }).desired_width((content_w - 28.0).max(120.0)));
                                                    if want_focus {
                                                        resp.request_focus();
                                                    }
                                                    if resp.changed() {
                                                        dirty = true;
                                                    }
                                                });
                                            });
                                            if blk.checked {
                                                ui.horizontal(|ui| {
                                                    ui.add_space(22.0);
                                                    ui.add_enabled_ui(!locked, |ui| {
                                                        if ui.add(egui::TextEdit::multiline(&mut blk.details).font(FontId::new(13.5 * scale, page_font_family(page_font, false))).frame(false).desired_rows(2).desired_width((content_w - 26.0).max(120.0)).hint_text("Inside toggle…")).changed() {
                                                            dirty = true;
                                                        }
                                                    });
                                                });
                                            }
                                        }
                                        NotionBlockKind::Quote => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let bar_col = blk.tint.map(|t| tint_colors(t, dark).1).unwrap_or_else(text_primary);
                                            ui.horizontal(|ui| {
                                                let (bar_r, _) = ui.allocate_exact_size(vec2(3.0, 24.0), Sense::hover());
                                                ui.painter().rect_filled(bar_r, CornerRadius::same(2), bar_col);
                                                ui.add_space(8.0);
                                                ui.add_enabled_ui(!locked, |ui| {
                                                    let resp = ui.add(egui::TextEdit::multiline(&mut blk.text).font(FontId::new(14.0 * scale, page_font_family(page_font, false))).text_color(text_secondary()).frame(false).desired_rows(1).desired_width((content_w - 18.0).max(120.0)).hint_text("Empty quote…"));
                                                    if want_focus {
                                                        resp.request_focus();
                                                    }
                                                    if resp.changed() {
                                                        dirty = true;
                                                    }
                                                });
                                            });
                                        }
                                        NotionBlockKind::Todo => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let te_id = Id::new(("nb_te", bid, is_side_peek));
                                            let is_focused = !locked && ui.ctx().memory(|m| m.has_focus(te_id));
                                            if is_focused {
                                                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                                                    block_enter = true;
                                                } else if blk.text.is_empty() && ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace)) {
                                                    block_backspace_empty = true;
                                                }
                                            }
                                            ui.horizontal_top(|ui| {
                                                ui.add_enabled_ui(!locked, |ui| {
                                                    if super::nsm::motion::animated_check_button(ui, Id::new(("nt_todo_chk", bid)), &mut blk.checked, accent_color()) {
                                                        dirty = true;
                                                    }
                                                    let resp = ui.add(
                                                        egui::TextEdit::multiline(&mut blk.text)
                                                            .id(te_id)
                                                            .font(FontId::new(14.0 * scale, page_font_family(page_font, false)))
                                                            .text_color(if blk.checked { text_muted() } else { text_primary() })
                                                            .frame(false)
                                                            .desired_rows(1)
                                                            .hint_text("To-do")
                                                            .desired_width((content_w - 28.0).max(120.0)),
                                                    );
                                                    if want_focus {
                                                        resp.request_focus();
                                                    }
                                                    if resp.changed() {
                                                        dirty = true;
                                                    }
                                                });
                                            });
                                        }
                                        NotionBlockKind::BulletList | NotionBlockKind::NumberedList => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let te_id = Id::new(("nb_te", bid, is_side_peek));
                                            let is_focused = !locked && ui.ctx().memory(|m| m.has_focus(te_id));
                                            if is_focused {
                                                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                                                    block_enter = true;
                                                } else if blk.text.is_empty() && ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace)) {
                                                    block_backspace_empty = true;
                                                }
                                            }
                                            ui.horizontal_top(|ui| {
                                                let marker = if bkind == NotionBlockKind::BulletList { "•".to_owned() } else { format!("{numbered_counter}.") };
                                                ui.label(RichText::new(marker).size(14.0 * scale).color(text_secondary()));
                                                ui.add_enabled_ui(!locked, |ui| {
                                                    let resp = ui.add(
                                                        egui::TextEdit::multiline(&mut blk.text)
                                                            .id(te_id)
                                                            .font(FontId::new(14.0 * scale, page_font_family(page_font, false)))
                                                            .frame(false)
                                                            .desired_rows(1)
                                                            .hint_text("List")
                                                            .desired_width((content_w - 24.0).max(120.0)),
                                                    );
                                                    if want_focus {
                                                        resp.request_focus();
                                                    }
                                                    if resp.changed() {
                                                        dirty = true;
                                                    }
                                                });
                                            });
                                        }
                                        NotionBlockKind::Heading1
                                        | NotionBlockKind::Heading2
                                        | NotionBlockKind::Heading3
                                        | NotionBlockKind::Paragraph => {
                                            let blk = &mut ks.notes[note_idx].blocks[bi];
                                            let te_id = Id::new(("nb_te", bid, is_side_peek));
                                            let slash_active = ui.ctx().data(|d| d.get_temp::<SlashState>(slash_state_id())).is_some_and(|st| st.block_id == bid);
                                            let is_focused = !locked && ui.ctx().memory(|m| m.has_focus(te_id));
                                            if is_focused && !slash_active {
                                                if ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                                                    block_enter = true;
                                                } else if blk.text.is_empty() && ui.ctx().input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Backspace)) {
                                                    block_backspace_empty = true;
                                                }
                                            }
                                            let (sz, bold, hint) = match bkind {
                                                NotionBlockKind::Heading1 => (26.0 * scale, true, "Heading 1"),
                                                NotionBlockKind::Heading2 => (21.0 * scale, true, "Heading 2"),
                                                NotionBlockKind::Heading3 => (17.0 * scale, true, "Heading 3"),
                                                _ => (14.5 * scale, false, "Type '/' for commands…"),
                                            };
                                            if matches!(bkind, NotionBlockKind::Heading1 | NotionBlockKind::Heading2) && bi > 0 {
                                                ui.add_space(6.0);
                                            }
                                            let txt_col = blk.tint.map(|t| tint_colors(t, dark).2).unwrap_or_else(text_primary);
                                            ui.add_enabled_ui(!locked, |ui| {
                                                let resp = ui.add(
                                                    egui::TextEdit::multiline(&mut blk.text)
                                                        .id(te_id)
                                                        .font(FontId::new(sz, page_font_family(page_font, bold)))
                                                        .text_color(txt_col)
                                                        .frame(false)
                                                        .desired_rows(1)
                                                        .hint_text(hint)
                                                        .desired_width(content_w),
                                                );
                                                if want_focus {
                                                    resp.request_focus();
                                                }
                                                if resp.changed() {
                                                    let _ = expand_inline_shorthands(&mut blk.text, today);
                                                    dirty = true;
                                                    if bkind == NotionBlockKind::Paragraph {
                                                        if let Some(rest) = blk.text.strip_prefix(">> ") {
                                                            blk.kind = NotionBlockKind::ToggleHeading;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("# ") {
                                                            blk.kind = NotionBlockKind::Heading1;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("## ") {
                                                            blk.kind = NotionBlockKind::Heading2;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("### ") {
                                                            blk.kind = NotionBlockKind::Heading3;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("- ").or_else(|| blk.text.strip_prefix("* ")) {
                                                            blk.kind = NotionBlockKind::BulletList;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("1. ") {
                                                            blk.kind = NotionBlockKind::NumberedList;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("[] ").or_else(|| blk.text.strip_prefix("[ ] ")) {
                                                            blk.kind = NotionBlockKind::Todo;
                                                            blk.text = rest.to_owned();
                                                        } else if let Some(rest) = blk.text.strip_prefix("> ") {
                                                            blk.kind = NotionBlockKind::Quote;
                                                            blk.text = rest.to_owned();
                                                        } else if blk.text == "---" {
                                                            blk.kind = NotionBlockKind::Divider;
                                                            blk.text.clear();
                                                        } else if blk.text == "$$" {
                                                            blk.kind = NotionBlockKind::Equation;
                                                            blk.text.clear();
                                                        } else if blk.text.starts_with('/') {
                                                            open_slash_for = Some(bid);
                                                        }
                                                    }
                                                }
                                            });
                                        }
                                    }

                                    if block_enter {
                                        let is_list = matches!(bkind, NotionBlockKind::BulletList | NotionBlockKind::NumberedList | NotionBlockKind::Todo);
                                        if is_list && ks.notes[note_idx].blocks[bi].text.trim().is_empty() {
                                            ks.notes[note_idx].blocks[bi].kind = NotionBlockKind::Paragraph;
                                            dirty = true;
                                        } else {
                                            let next_kind = if is_list { bkind } else { NotionBlockKind::Paragraph };
                                            let nb = NotionBlock::new(next_kind, "");
                                            ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), nb.id));
                                            insert_after = Some((bi, nb));
                                        }
                                    } else if block_backspace_empty && block_count > 1 {
                                        remove_idx = Some(bi);
                                        if bi > 0 {
                                            let prev_id = ks.notes[note_idx].blocks[bi - 1].id;
                                            ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), prev_id));
                                        }
                                    }

                                    // Anchored `/` Slash Command Palette (all 20 block types)
                                    if !locked {
                                        let mut slash_opt = ui.ctx().data(|d| d.get_temp::<SlashState>(slash_state_id()));
                                        if open_slash_for == Some(bid) {
                                            let q_init = ks.notes[note_idx].blocks[bi].text.strip_prefix('/').unwrap_or("").to_owned();
                                            slash_opt = Some(SlashState { block_id: bid, query: q_init, selected: 0 });
                                        }
                                        if let Some(mut sl) = slash_opt
                                            && sl.block_id == bid
                                        {
                                            if let Some(after_slash) = ks.notes[note_idx].blocks[bi].text.strip_prefix('/') {
                                                sl.query = after_slash.to_owned();
                                            }
                                            let q_low = sl.query.trim().to_ascii_lowercase();
                                            let filtered: Vec<NotionBlockKind> = NotionBlockKind::SLASH_ITEMS
                                                .into_iter()
                                                .filter(|k| {
                                                    q_low.is_empty()
                                                        || k.label().to_ascii_lowercase().contains(&q_low)
                                                        || k.description().to_ascii_lowercase().contains(&q_low)
                                                        || k.badge().to_ascii_lowercase().contains(&q_low)
                                                })
                                                .collect();
                                            let mut close_slash = false;
                                            let mut chosen: Option<NotionBlockKind> = None;

                                            if ui.input(|i| i.key_pressed(Key::Escape)) {
                                                close_slash = true;
                                            } else if !filtered.is_empty() {
                                                if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                                                    sl.selected = (sl.selected + 1) % filtered.len();
                                                } else if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                                                    sl.selected = (sl.selected + filtered.len() - 1) % filtered.len();
                                                } else if ui.input(|i| i.key_pressed(Key::Enter)) {
                                                    chosen = Some(filtered[sl.selected.min(filtered.len() - 1)]);
                                                }
                                            }

                                            ui.add_space(4.0);
                                            surfaces::frame(ui, 12, Elevation::Popover, Margin::same(8), |ui| {
                                                ui.set_max_width(320.0);
                                                ScrollArea::vertical().id_salt(("slash_pop", bid)).max_height(264.0).show(ui, |ui| {
                                                    let mut last_cat = "";
                                                    for (idx, k) in filtered.iter().enumerate() {
                                                        if k.category() != last_cat {
                                                            if !last_cat.is_empty() {
                                                                ui.add_space(6.0);
                                                            }
                                                            nsm::divider(ui, Some(k.category()));
                                                            ui.add_space(2.0);
                                                            last_cat = k.category();
                                                        }
                                                        let is_sel = idx == sl.selected.min(filtered.len().saturating_sub(1));
                                                        let (r, resp) = ui.allocate_exact_size(vec2(296.0, 38.0), Sense::click());
                                                        if resp.hovered() {
                                                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                                        }
                                                        if is_sel || resp.hovered() {
                                                            ui.painter().rect(
                                                                r,
                                                                CornerRadius::same(8),
                                                                sidebar_active(),
                                                                Stroke::new(1.0_f32, accent_color().gamma_multiply(0.32)),
                                                                StrokeKind::Inside,
                                                            );
                                                        }
                                                        let badge_r = Rect::from_center_size(pos2(r.left() + 20.0, r.center().y), vec2(26.0, 26.0));
                                                        ui.painter().rect(badge_r, CornerRadius::same(8), bg_library_main(), Stroke::new(1.0_f32, border_subtle()), StrokeKind::Inside);
                                                        ui.painter().text(badge_r.center(), Align2::CENTER_CENTER, k.badge(), FontId::new(11.0, semibold_family()), accent_color());
                                                        ui.painter().text(pos2(r.left() + 42.0, r.top() + 12.0), Align2::LEFT_CENTER, k.label(), FontId::new(12.5, semibold_family()), text_primary());
                                                        ui.painter().text(pos2(r.left() + 42.0, r.bottom() - 10.0), Align2::LEFT_CENTER, k.description(), FontId::proportional(10.5), text_muted());
                                                        if resp.clicked() {
                                                            chosen = Some(*k);
                                                        }
                                                    }
                                                });
                                                nsm::command_palette_footer(ui, filtered.len());
                                            });

                                            if let Some(k) = chosen {
                                                let blk = &mut ks.notes[note_idx].blocks[bi];
                                                blk.kind = k;
                                                blk.text.clear();
                                                if k == NotionBlockKind::Callout {
                                                    blk.tint = Some(CategoryTint::Sky);
                                                    blk.details = "✦".into();
                                                } else if k == NotionBlockKind::Code {
                                                    blk.details = "rust".into();
                                                } else if k == NotionBlockKind::Bookmark {
                                                    blk.details = "https://".into();
                                                } else if k == NotionBlockKind::Columns2 {
                                                    blk.details = "Right column…".into();
                                                } else if k == NotionBlockKind::SyncedBlock {
                                                    blk.target_id = Some(Uuid::new_v4());
                                                } else if k == NotionBlockKind::SimpleTable {
                                                    blk.table_rows = NotionBlock::new(NotionBlockKind::SimpleTable, "").table_rows;
                                                } else if k == NotionBlockKind::InlineDatabase {
                                                    blk.target_id = default_db_id;
                                                } else if k == NotionBlockKind::Button {
                                                    blk.details = "add_row".into();
                                                    blk.target_id = default_db_id;
                                                } else if k == NotionBlockKind::PageLink {
                                                    spawn_subpage_for_block = Some(bi);
                                                }
                                                dirty = true;
                                                close_slash = true;
                                                ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), bid));
                                            }
                                            if close_slash {
                                                ui.ctx().data_mut(|d| d.remove::<SlashState>(slash_state_id()));
                                            } else {
                                                ui.ctx().data_mut(|d| d.insert_temp(slash_state_id(), sl));
                                            }
                                        }
                                    }
                                });
                            });
                        });
                        ui.add_space(3.0);
                    }

                    if consumed_focus {
                        ui.ctx().data_mut(|d| d.remove::<Uuid>(focus_block_id()));
                    }

                    if let Some((bi, new_b)) = insert_after {
                        if let Some(sl_id) = open_slash_for {
                            ui.ctx().data_mut(|d| d.insert_temp(slash_state_id(), SlashState { block_id: sl_id, query: String::new(), selected: 0 }));
                        }
                        let insert_at = (bi + 1).min(ks.notes[note_idx].blocks.len());
                        ks.notes[note_idx].blocks.insert(insert_at, new_b);
                        dirty = true;
                    }
                    if let Some(bi) = paste_sync_after
                        && let Some((gid, txt, det)) = ks.synced_clipboard.clone()
                    {
                        let mut sb = NotionBlock::new(NotionBlockKind::SyncedBlock, txt);
                        sb.details = det;
                        sb.target_id = Some(gid);
                        let insert_at = (bi + 1).min(ks.notes[note_idx].blocks.len());
                        ks.notes[note_idx].blocks.insert(insert_at, sb);
                        dirty = true;
                    }
                    if let Some((a, b)) = move_swap {
                        ks.notes[note_idx].blocks.swap(a, b);
                        dirty = true;
                    }
                    if let Some(di) = duplicate_idx {
                        let mut c = ks.notes[note_idx].blocks[di].clone();
                        c.id = Uuid::new_v4();
                        ks.notes[note_idx].blocks.insert(di + 1, c);
                        dirty = true;
                    }
                    if let Some(ri) = remove_idx && ks.notes[note_idx].blocks.len() > 1 {
                        ks.notes[note_idx].blocks.remove(ri);
                        dirty = true;
                    }
                    if let Some(bi) = spawn_subpage_for_block {
                        let sub_id = create_notion_page(ks, Some(aid));
                        if let Some(parent) = ks.notes.iter_mut().find(|n| n.id == aid)
                            && let Some(blk) = parent.blocks.get_mut(bi)
                        {
                            blk.kind = NotionBlockKind::PageLink;
                            blk.target_id = Some(sub_id);
                            blk.text = "Untitled".into();
                        }
                        jump_to_page = Some(sub_id);
                        dirty = true;
                    }

                    if !locked {
                        let (_, tail_resp) = ui.allocate_exact_size(vec2(col_w, 140.0), Sense::click());
                        if tail_resp.clicked() {
                            let need_new = ks.notes[note_idx]
                                .blocks
                                .last()
                                .is_none_or(|b| b.kind != NotionBlockKind::Paragraph || !b.text.is_empty());
                            if need_new {
                                let nb = NotionBlock::new(NotionBlockKind::Paragraph, "");
                                let nbid = nb.id;
                                ks.notes[note_idx].blocks.push(nb);
                                ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), nbid));
                                dirty = true;
                            } else if let Some(last) = ks.notes[note_idx].blocks.last() {
                                ui.ctx().data_mut(|d| d.insert_temp(focus_block_id(), last.id));
                            }
                        }
                    }
                });
            });
        });

    if let Some((gid, txt, det)) = copy_sync_block {
        ks.synced_clipboard = Some((gid, txt, det));
    }
    if let Some((gid, txt, det)) = synced_edit {
        ks.propagate_synced_block(gid, &txt, &det);
    }
    if dirty {
        if let Some(n) = ks.notes.iter_mut().find(|n| n.id == aid) {
            n.sync_body_from_blocks();
            n.updated_at = Utc::now();
        }
        ks.dirty = true;
    }
    if create_subpage_here {
        let sub_id = create_notion_page(ks, Some(aid));
        ks.active_note_id = Some(sub_id);
    }
    if let Some(pid) = jump_to_page {
        ks.active_note_id = Some(pid);
        ks.active_section = KnowledgeSection::Notes;
        ks.side_peek_note_id = None;
        ks.record_recent_note(pid);
    }
    if let Some(db_id) = open_full_db {
        ks.active_base_id = Some(db_id);
        ks.active_section = KnowledgeSection::Bases;
    }
    if let Some((db_id, ridx)) = open_row_peek
        && let Some(row_pid) = ks.open_or_create_row_page(db_id, ridx)
    {
        ks.side_peek_note_id = Some(row_pid);
    }
}

fn show_notion_page_properties(
    ui: &mut Ui,
    note: &mut KnowledgeNote,
    tag_draft: &mut String,
    prop_k: &mut String,
    prop_v: &mut String,
    locked: bool,
    dirty: &mut bool,
) {
    let prop_val_w = (ui.available_width() - 124.0).max(120.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui(vec2(104.0, 28.0), |ui| {
            ui.label(RichText::new("Tags").size(12.0).color(text_muted()));
        });
        ui.allocate_ui_with_layout(vec2(prop_val_w, 28.0), Layout::top_down(Align::Min), |ui| {
            ui.set_max_width(prop_val_w);
            ui.add_enabled_ui(!locked, |ui| {
                if nsm::token_input(
                    ui,
                    ("notion_pg_tags", note.id),
                    &mut note.tags,
                    tag_draft,
                    "+ Add tag…",
                ) {
                    *dirty = true;
                }
            });
        });
    });

    let mut rm_prop: Option<String> = None;
    for (k, v) in &mut note.properties {
        ui.horizontal(|ui| {
            ui.allocate_ui(vec2(104.0, 22.0), |ui| {
                ui.add(
                    egui::Label::new(RichText::new(k.as_str()).size(12.0).color(text_muted()))
                        .truncate(),
                );
            });
            ui.add_enabled_ui(!locked, |ui| {
                if ui
                    .add(
                        egui::TextEdit::singleline(v)
                            .frame(false)
                            .desired_width((prop_val_w - 28.0).max(96.0)),
                    )
                    .changed()
                {
                    *dirty = true;
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("×").size(11.0).color(text_muted()))
                            .frame(false),
                    )
                    .clicked()
                {
                    rm_prop = Some(k.clone());
                }
            });
        });
    }
    if let Some(rk) = rm_prop {
        note.properties.remove(&rk);
        *dirty = true;
    }

    if !locked {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(prop_k)
                    .frame(false)
                    .hint_text("+ Add property")
                    .desired_width(104.0),
            );
            if !prop_k.trim().is_empty() {
                let te_v = ui.add(
                    egui::TextEdit::singleline(prop_v)
                        .frame(false)
                        .hint_text("Value…")
                        .desired_width(150.0),
                );
                if (te_v.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    || ui.small_button("Add").clicked()
                {
                    let k = std::mem::take(prop_k).trim().to_owned();
                    let v = std::mem::take(prop_v).trim().to_owned();
                    if !k.is_empty() {
                        note.properties.insert(k, v);
                        *dirty = true;
                    }
                }
            }
        });
    }
}

// =================================================================================================
// 6. NOTION SIDE PEEK DRAWER + PAGE COMMENTS & VERSION HISTORY DRAWER
// =================================================================================================

fn show_notion_side_peek_drawer(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    peek_id: Uuid,
    today: NaiveDate,
    dark: bool,
    width: f32,
) {
    let mut close_peek = false;
    let mut expand_full = false;

    Frame::new()
        .fill(bg_library_sidebar())
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(200.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Side Peek")
                        .size(12.0)
                        .family(semibold_family())
                        .color(text_muted()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if super::nsm::close_button(ui, "sp_close", "Close Side Peek").clicked() {
                        close_peek = true;
                    }
                    if nsm::button(
                        ui,
                        "sp_expand",
                        None,
                        "Expand ⤢",
                        ButtonVariant::Ghost,
                        24.0,
                    )
                    .on_hover_text("Open as full Notion page")
                    .clicked()
                    {
                        expand_full = true;
                    }
                    if nsm::button(
                        ui,
                        "sp_center",
                        None,
                        "Center ▢",
                        ButtonVariant::Ghost,
                        24.0,
                    )
                    .on_hover_text("Switch to Center Peek modal")
                    .clicked()
                    {
                        ks.peek_mode = PeekMode::Center;
                    }
                });
            });
        });
    ui.separator();

    let peek_body_h = ui.available_height().max(200.0);
    ui.allocate_ui_with_layout(
        vec2(width, peek_body_h),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_clip_rect(ui.max_rect());
            show_notion_page_canvas(ui, ks, today, dark, width, Some(peek_id));
        },
    );

    if expand_full {
        ks.active_note_id = Some(peek_id);
        ks.active_section = KnowledgeSection::Notes;
        ks.side_peek_note_id = None;
        ks.record_recent_note(peek_id);
    } else if close_peek {
        ks.side_peek_note_id = None;
    }
}

fn show_notion_center_peek_modal(
    ctx: &egui::Context,
    ks: &mut KnowledgeSpace,
    peek_id: Uuid,
    today: NaiveDate,
    dark: bool,
) {
    let mut close_peek = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut expand_full = false;
    let mut switch_side = false;
    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.72).clamp(480.0, 860.0);
    let modal_h = (screen.height() * 0.78).clamp(380.0, 760.0);

    let modal = super::surfaces::nsm_modal_raw(
        ctx,
        Id::new(("notion_center_peek_modal", peek_id)),
        100,
        36,
        |ui| {
            super::surfaces::frame(ui, 16, Elevation::Sheet, Margin::ZERO, |ui| {
                ui.set_width(modal_w);
                ui.set_height(modal_h);
                Frame::new()
                    .fill(bg_library_sidebar())
                    .inner_margin(Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.set_width((modal_w - 32.0).max(240.0));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Center Peek")
                                    .size(12.0)
                                    .family(semibold_family())
                                    .color(text_muted()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if nsm::close_button(ui, "cp_close", "Close (Esc)").clicked() {
                                    close_peek = true;
                                }
                                if nsm::button(
                                    ui,
                                    "cp_expand",
                                    None,
                                    "Expand ⤢",
                                    ButtonVariant::Ghost,
                                    24.0,
                                )
                                .on_hover_text("Open as full Notion page")
                                .clicked()
                                {
                                    expand_full = true;
                                }
                                if nsm::button(
                                    ui,
                                    "cp_side",
                                    None,
                                    "Side ◫",
                                    ButtonVariant::Ghost,
                                    24.0,
                                )
                                .on_hover_text("Switch to Side Peek drawer")
                                .clicked()
                                {
                                    switch_side = true;
                                }
                            });
                        });
                    });
                ui.separator();
                let body_h = (modal_h - 44.0).max(240.0);
                ui.allocate_ui_with_layout(
                    vec2(modal_w, body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_clip_rect(ui.max_rect());
                        show_notion_page_canvas(ui, ks, today, dark, modal_w, Some(peek_id));
                    },
                );
            });
        },
    );

    if switch_side {
        ks.peek_mode = PeekMode::Side;
    } else if expand_full {
        ks.active_note_id = Some(peek_id);
        ks.active_section = KnowledgeSection::Notes;
        ks.side_peek_note_id = None;
        ks.record_recent_note(peek_id);
    } else if modal.should_close() || close_peek {
        ks.side_peek_note_id = None;
    }
}

fn show_notion_page_meta_drawer(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let Some(aid) = ks.active_note_id else {
        return;
    };
    let mut dirty = false;
    let mut close_drawer = false;
    let drawer_mode = ks.page_drawer_mode;

    Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width((width - 24.0).max(180.0));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if drawer_mode == 1 { "Comments" } else { "Version History" })
                    .size(14.0)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if super::nsm::close_button(ui, "pmd_close", "Close").clicked() {
                    close_drawer = true;
                }
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);

        let comment_draft = &mut ks.comment_draft;
        if let Some(note) = ks.notes.iter_mut().find(|n| n.id == aid) {
            let drawer_in_w = (width - 24.0).max(180.0);
            if drawer_mode == 1 {
                ui.horizontal(|ui| {
                    let te = nsm::input_group(
                        ui,
                        ("ncmt_in", aid),
                        IconKind::StickyNote,
                        comment_draft,
                        "Add a comment…",
                        (drawer_in_w - 64.0).max(110.0),
                    );
                    if (te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                        || nsm::button(ui, "ncmt_post", None, "Post", ButtonVariant::Primary, 28.0).clicked()
                    {
                        let txt = std::mem::take(comment_draft).trim().to_owned();
                        if !txt.is_empty() {
                            note.comments.insert(
                                0,
                                PageComment {
                                    id: Uuid::new_v4(),
                                    author: "You".into(),
                                    text: txt,
                                    resolved: false,
                                    created_at: Utc::now(),
                                },
                            );
                            dirty = true;
                        }
                    }
                });
                ui.add_space(10.0);
                ScrollArea::vertical().id_salt(("notion_cmt_scroll", aid)).auto_shrink([false, false]).show(ui, |ui| {
                    if note.comments.is_empty() {
                        nsm::empty_state(ui, IconKind::StickyNote, "No comments yet", "Leave inline discussion notes or reminders for this page.", None);
                    } else {
                        for c in &mut note.comments {
                            Frame::new()
                                .fill(card_fill())
                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.set_width((drawer_in_w - 26.0).max(140.0));
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&c.author).size(11.5).family(semibold_family()).color(text_primary()));
                                        ui.label(RichText::new(c.created_at.format("%b %d %H:%M").to_string()).size(10.0).family(mono_family()).color(text_muted()));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui.small_button(if c.resolved { "Reopen" } else { "Resolve ✓" }).clicked() {
                                                c.resolved = !c.resolved;
                                                dirty = true;
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                    let rt = if c.resolved {
                                        RichText::new(&c.text).size(12.0).strikethrough().color(text_muted())
                                    } else {
                                        RichText::new(&c.text).size(12.5).color(text_secondary())
                                    };
                                    ui.add(egui::Label::new(rt).wrap());
                                });
                            ui.add_space(6.0);
                        }
                    }
                });
            } else {
                // VERSION HISTORY RESTORE
                if super::nsm::button(ui, "nvh_snap", Some(IconKind::Plus), "Save Snapshot Now", super::nsm::ButtonVariant::Secondary, 28.0).clicked() {
                    note.sync_body_from_blocks();
                    note.push_snapshot();
                    dirty = true;
                }
                ui.add_space(10.0);
                let mut restore_idx = None;
                ScrollArea::vertical().id_salt(("notion_hist_scroll", aid)).show(ui, |ui| {
                    if note.history.is_empty() {
                        ui.label(RichText::new("No saved versions yet. Click Save Snapshot Now to checkpoint this page.").size(12.0).color(text_muted()));
                    } else {
                        for (idx, snap) in note.history.iter().enumerate().rev() {
                            Frame::new()
                                .fill(card_fill())
                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.set_width((width - 44.0).max(140.0));
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(snap.saved_at.format("%Y-%m-%d %H:%M").to_string()).size(11.0).family(mono_family()).color(text_muted()));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if ui.small_button("Restore").clicked() {
                                                restore_idx = Some(idx);
                                            }
                                        });
                                    });
                                    ui.label(RichText::new(&snap.title).size(12.5).family(semibold_family()).color(text_primary()));
                                });
                            ui.add_space(6.0);
                        }
                    }
                });
                if let Some(ri) = restore_idx {
                    let snap = note.history[ri].clone();
                    note.title = snap.title;
                    note.body = snap.body;
                    note.blocks.clear();
                    note.ensure_blocks();
                    note.updated_at = Utc::now();
                    dirty = true;
                }
            }
        }
    });

    if close_drawer {
        ks.page_drawer_mode = 0;
    }
    if dirty {
        ks.dirty = true;
    }
}

// =================================================================================================
// 7. FULL-PAGE & INLINE 8-VIEW NOTION DATABASES (Table | Board | Timeline | Calendar | Gallery | List | Chart | Form)
// =================================================================================================

fn show_notion_database_fullpage(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    today: NaiveDate,
    dark: bool,
    width: f32,
) {
    if ks.active_base_id.is_none() {
        ks.active_base_id = ks.bases.first().map(|b| b.id);
    }
    let Some(bid) = ks.active_base_id else {
        return;
    };
    let Some(bi) = ks.bases.iter().position(|b| b.id == bid) else {
        return;
    };

    let mut dirty = false;
    let mut open_row_peek: Option<usize> = None;

    ScrollArea::vertical()
        .id_salt(("notion_db_full_scroll", bid))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .fill(Color32::TRANSPARENT)
                .inner_margin(Margin::symmetric(28, 20))
                .show(ui, |ui| {
                    ui.set_width((width - 56.0).max(320.0));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("⊞").size(26.0).color(accent_color()));
                        ui.add_space(6.0);
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut ks.bases[bi].name)
                                    .font(FontId::new(28.0, semibold_family()))
                                    .frame(false)
                                    .desired_width(360.0),
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                    });
                    ui.add_space(12.0);
                    let (d_dirty, row_open) = show_notion_database_widget(
                        ui,
                        &mut ks.bases[bi],
                        &mut ks.db_filter,
                        &mut ks.db_new_col,
                        &mut ks.db_sort_col,
                        &mut ks.db_chart_by,
                        &mut ks.db_form_draft,
                        &mut ks.db_auto_open,
                        &ks.events,
                        today,
                        dark,
                        false,
                    );
                    if d_dirty {
                        dirty = true;
                    }
                    if row_open.is_some() {
                        open_row_peek = row_open;
                    }
                });
        });

    if let Some(ridx) = open_row_peek
        && let Some(row_pid) = ks.open_or_create_row_page(bid, ridx)
    {
        ks.side_peek_note_id = Some(row_pid);
    }
    if dirty {
        ks.dirty = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn show_notion_database_widget(
    ui: &mut Ui,
    base: &mut KnowledgeBase,
    filter: &mut String,
    new_col: &mut String,
    sort_col: &mut Option<(String, bool)>,
    chart_by: &mut u8,
    form_draft: &mut BTreeMap<String, String>,
    auto_open: &mut bool,
    events: &[KnowledgeEvent],
    today: NaiveDate,
    _dark: bool,
    compact: bool,
) -> (bool, Option<usize>) {
    let mut dirty = false;
    let mut open_row_idx: Option<usize> = None;
    base.assign_unique_ids();

    const DB_VIEWS: [BaseViewMode; 9] = [
        BaseViewMode::Table,
        BaseViewMode::Board,
        BaseViewMode::Timeline,
        BaseViewMode::Calendar,
        BaseViewMode::Gallery,
        BaseViewMode::List,
        BaseViewMode::Chart,
        BaseViewMode::Form,
        BaseViewMode::Feed,
    ];
    let mut view_idx = DB_VIEWS.iter().position(|&v| v == base.view).unwrap_or(0);
    let bar_avail = ui.available_width().max(220.0);
    let actions_w = if compact { 82.0 } else { 340.0 };
    let tabs_lane_w = (bar_avail - actions_w - 8.0).max(180.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.allocate_ui(vec2(tabs_lane_w, 34.0), |ui| {
            ScrollArea::horizontal()
                .id_salt(("ndb_tabs_scroll", base.id, compact))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    if nsm::tabs_compact(
                        ui,
                        Id::new(("ndb_view_tabs", base.id, compact)),
                        &mut view_idx,
                        &[
                            "Table", "Board", "Timeline", "Calendar", "Gallery", "List", "Chart",
                            "Form", "Feed",
                        ],
                        600.0,
                    ) {
                        base.view = DB_VIEWS[view_idx.min(DB_VIEWS.len() - 1)];
                        dirty = true;
                    }
                });
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if nsm::button(
                ui,
                ("ndb_new", base.id, compact),
                Some(IconKind::Plus),
                "New",
                ButtonVariant::Primary,
                28.0,
            )
            .clicked()
            {
                let mut row = BTreeMap::new();
                row.insert("Name".into(), format!("New item {}", base.rows.len() + 1));
                row.insert(
                    "Status".into(),
                    base.status_options
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Planned".into()),
                );
                row.insert("Priority".into(), "Normal".into());
                row.insert("Hours".into(), "2".into());
                row.insert("Start".into(), today.format("%Y-%m-%d").to_string());
                row.insert(
                    "Due".into(),
                    (today + Duration::days(2)).format("%Y-%m-%d").to_string(),
                );
                base.rows.push(row);
                let ridx = base.rows.len() - 1;
                base.run_automations_on_add(ridx, today);
                dirty = true;
            }
            if !compact {
                let auto_lbl = format!("⚡ ({})", base.automations.len());
                if nsm::button(
                    ui,
                    ("ndb_auto_btn", base.id),
                    None,
                    &auto_lbl,
                    if *auto_open {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    },
                    28.0,
                )
                .on_hover_text("Database Automations (When trigger → Run action)")
                .clicked()
                {
                    *auto_open = !*auto_open;
                }
                let _ = nsm::input_group(
                    ui,
                    ("ndb_flt_grp", base.id),
                    IconKind::Search,
                    filter,
                    "Filter…",
                    148.0,
                );
            }
        });
    });

    // Collapsible Offidia-style Database Automations Panel
    if !compact && *auto_open {
        ui.add_space(6.0);
        nsm::card(ui, None, None, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("⚡ Database Automations")
                        .size(13.0)
                        .family(semibold_family())
                        .color(text_primary()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if nsm::button(
                        ui,
                        ("ndb_add_auto", base.id),
                        Some(IconKind::Plus),
                        "+ Stamp Due on Done",
                        ButtonVariant::Secondary,
                        24.0,
                    )
                    .clicked()
                    {
                        base.automations.push(DbAutomation {
                            id: Uuid::new_v4(),
                            name: "When Status → Done, stamp Today on Due".into(),
                            enabled: true,
                            trigger: DbAutoTrigger::StatusChangedTo("Done".into()),
                            action: DbAutoAction::SetToday { col: "Due".into() },
                        });
                        dirty = true;
                    }
                    if nsm::button(
                        ui,
                        ("ndb_add_auto2", base.id),
                        Some(IconKind::Plus),
                        "+ High Priority on Add",
                        ButtonVariant::Ghost,
                        24.0,
                    )
                    .clicked()
                    {
                        base.automations.push(DbAutomation {
                            id: Uuid::new_v4(),
                            name: "When Row Added, set Priority = High".into(),
                            enabled: true,
                            trigger: DbAutoTrigger::RowAdded,
                            action: DbAutoAction::SetValue {
                                col: "Priority".into(),
                                value: "High".into(),
                            },
                        });
                        dirty = true;
                    }
                });
            });
            ui.add_space(6.0);
            let mut rm_auto = None;
            for (ai, rule) in base.automations.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    if nsm::checkbox(ui, ("ndb_auto_en", rule.id), &mut rule.enabled, &rule.name)
                        .changed()
                    {
                        dirty = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            rm_auto = Some(ai);
                        }
                    });
                });
            }
            if let Some(ai) = rm_auto {
                base.automations.remove(ai);
                dirty = true;
            }
        });
    }
    ui.add_space(10.0);

    let q = filter.trim().to_ascii_lowercase();
    let statuses = base.status_options.clone();

    // Compute visible (filtered & sorted) row indices so Table, List, Gallery & Timeline all respect Filter + Sort!
    let mut visible_indices: Vec<usize> = (0..base.rows.len())
        .filter(|&ri| {
            q.is_empty()
                || base.rows[ri]
                    .iter()
                    .any(|(k, v)| !k.starts_with('_') && v.to_ascii_lowercase().contains(&q))
        })
        .collect();
    if let Some((ref scol, asc)) = *sort_col {
        visible_indices.sort_by(|&a, &b| {
            let va = base.rows[a].get(scol).map(|s| s.as_str()).unwrap_or("");
            let vb = base.rows[b].get(scol).map(|s| s.as_str()).unwrap_or("");
            let ord = match (va.parse::<f64>(), vb.parse::<f64>()) {
                (Ok(na), Ok(nb)) => na.partial_cmp(&nb).unwrap_or(std::cmp::Ordering::Equal),
                _ => va.to_ascii_lowercase().cmp(&vb.to_ascii_lowercase()),
            };
            if asc { ord } else { ord.reverse() }
        });
    }

    match base.view {
        BaseViewMode::Table => {
            let mut rm_row = None;
            ScrollArea::horizontal()
                .id_salt(("ndb_tbl_h", base.id, compact))
                .show(ui, |ui| {
                    egui::Grid::new(("ndb_tbl", base.id, compact))
                        .striped(true)
                        .min_col_width(96.0)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            for col in &base.columns {
                                let arrow = match sort_col {
                                    Some((c, true)) if c == col => " ↑",
                                    Some((c, false)) if c == col => " ↓",
                                    _ => "",
                                };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(format!("{col}{arrow}"))
                                                .size(11.5)
                                                .family(semibold_family())
                                                .color(text_muted()),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Click to sort")
                                    .clicked()
                                {
                                    *sort_col = match sort_col {
                                        Some((c, true)) if c == col => Some((col.clone(), false)),
                                        Some((c, false)) if c == col => None,
                                        _ => Some((col.clone(), true)),
                                    };
                                }
                            }
                            ui.label(RichText::new("Page").size(11.0).color(text_muted()));
                            ui.end_row();

                            let col_kinds: Vec<(String, DbPropKind, Option<String>)> = base
                                .columns
                                .iter()
                                .map(|c| {
                                    (
                                        c.clone(),
                                        base.effective_prop_kind(c),
                                        base.col_formulas.get(c).cloned(),
                                    )
                                })
                                .collect();
                            let mut status_triggers: Vec<(usize, String)> = Vec::new();
                            let mut calc_updates: Vec<(String, DbCalcKind)> = Vec::new();

                            for &ri in &visible_indices {
                                let row_snap = if col_kinds
                                    .iter()
                                    .any(|(_, k, _)| *k == DbPropKind::Formula)
                                {
                                    Some(base.rows[ri].clone())
                                } else {
                                    None
                                };
                                for (col, kind, formula_opt) in &col_kinds {
                                    match kind {
                                        DbPropKind::Formula => {
                                            let computed = row_snap
                                                .as_ref()
                                                .zip(formula_opt.as_deref())
                                                .map(|(rs, expr)| base.eval_row_formula(rs, expr))
                                                .unwrap_or_default();
                                            ui.label(
                                                RichText::new(computed)
                                                    .size(12.0)
                                                    .family(mono_family())
                                                    .color(accent_color()),
                                            );
                                        }
                                        DbPropKind::UniqueId => {
                                            let val = base.rows[ri]
                                                .get(col)
                                                .map(|s| s.as_str())
                                                .unwrap_or("");
                                            ui.label(
                                                RichText::new(val)
                                                    .size(11.5)
                                                    .family(mono_family())
                                                    .color(text_muted()),
                                            );
                                        }
                                        DbPropKind::Checkbox => {
                                            let entry =
                                                base.rows[ri].entry(col.clone()).or_default();
                                            let mut checked = matches!(
                                                entry.trim().to_ascii_lowercase().as_str(),
                                                "true" | "1" | "yes" | "done"
                                            );
                                            if super::nsm::motion::animated_check_button(
                                                ui,
                                                Id::new(("ndb_chk", base.id, ri, col, compact)),
                                                &mut checked,
                                                accent_color(),
                                            ) {
                                                *entry = if checked {
                                                    "true".into()
                                                } else {
                                                    "false".into()
                                                };
                                                dirty = true;
                                            }
                                        }
                                        DbPropKind::Status if !statuses.is_empty() => {
                                            let entry =
                                                base.rows[ri].entry(col.clone()).or_default();
                                            let col_s = status_pill_color(entry);
                                            egui::ComboBox::from_id_salt((
                                                "ndb_st", base.id, ri, col, compact,
                                            ))
                                            .width(114.0)
                                            .selected_text(
                                                RichText::new(entry.as_str()).color(col_s),
                                            )
                                            .show_ui(
                                                ui,
                                                |ui| {
                                                    for opt in &statuses {
                                                        if ui
                                                            .selectable_label(entry == opt, opt)
                                                            .clicked()
                                                        {
                                                            *entry = opt.clone();
                                                            status_triggers.push((ri, opt.clone()));
                                                            dirty = true;
                                                        }
                                                    }
                                                },
                                            );
                                        }
                                        DbPropKind::Url => {
                                            let entry =
                                                base.rows[ri].entry(col.clone()).or_default();
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .add_sized(
                                                        [120.0, 24.0],
                                                        egui::TextEdit::singleline(entry)
                                                            .frame(false)
                                                            .hint_text("https://…"),
                                                    )
                                                    .changed()
                                                {
                                                    dirty = true;
                                                }
                                                if entry.starts_with("http")
                                                    && ui.small_button("↗").clicked()
                                                {
                                                    ui.ctx().open_url(egui::OpenUrl::new_tab(
                                                        entry.clone(),
                                                    ));
                                                }
                                            });
                                        }
                                        _ => {
                                            let entry =
                                                base.rows[ri].entry(col.clone()).or_default();
                                            let w = if col == "Name" {
                                                200.0
                                            } else if *kind == DbPropKind::Number {
                                                68.0
                                            } else if *kind == DbPropKind::Date {
                                                108.0
                                            } else {
                                                112.0
                                            };
                                            if ui
                                                .add_sized(
                                                    [w, 24.0],
                                                    egui::TextEdit::singleline(entry).frame(false),
                                                )
                                                .changed()
                                            {
                                                dirty = true;
                                            }
                                        }
                                    }
                                }
                                ui.horizontal(|ui| {
                                    if ui
                                        .small_button("Open ↗")
                                        .on_hover_text("Open row in Peek")
                                        .clicked()
                                    {
                                        open_row_idx = Some(ri);
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("×").size(12.0).color(text_muted()),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        rm_row = Some(ri);
                                    }
                                });
                                ui.end_row();
                            }

                            // Interactive Offidia / Notion Table Footer Calculations (click any cell to change aggregation!)
                            for (col, _, _) in &col_kinds {
                                let calc_text = base.compute_column_calc(col, &visible_indices);
                                let lbl = if calc_text.is_empty() {
                                    "Calc…".to_string()
                                } else {
                                    calc_text
                                };
                                let cur_k =
                                    base.col_calcs.get(col).copied().unwrap_or(DbCalcKind::Auto);
                                ui.menu_button(
                                    RichText::new(lbl)
                                        .size(10.5)
                                        .family(mono_family())
                                        .color(text_muted()),
                                    |ui| {
                                        for ck in DbCalcKind::ALL {
                                            if ui
                                                .selectable_label(cur_k == ck, ck.label())
                                                .clicked()
                                            {
                                                calc_updates.push((col.clone(), ck));
                                                ui.close_menu();
                                            }
                                        }
                                    },
                                );
                            }
                            ui.label("");
                            ui.end_row();

                            for (ri, new_st) in status_triggers {
                                base.run_automations_on_status(ri, &new_st, today);
                            }
                            for (c, ck) in calc_updates {
                                base.col_calcs.insert(c, ck);
                                dirty = true;
                            }
                        });
                });
            if let Some(ri) = rm_row {
                base.rows.remove(ri);
                dirty = true;
            }
            if !compact {
                let kind_id = Id::new(("ndb_new_col_kind", base.id));
                let expr_id = Id::new(("ndb_new_col_expr", base.id));
                let mut new_kind = ui
                    .ctx()
                    .data(|d| d.get_temp::<DbPropKind>(kind_id))
                    .unwrap_or(DbPropKind::Text);
                let mut new_expr = ui
                    .ctx()
                    .data(|d| d.get_temp::<String>(expr_id))
                    .unwrap_or_else(|| "{Hours} * 10".into());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(new_col)
                            .hint_text("+ Add property column…")
                            .desired_width(164.0),
                    );
                    egui::ComboBox::from_id_salt(("ndb_nc_kind_cb", base.id))
                        .width(104.0)
                        .selected_text(format!("{} {}", new_kind.badge(), new_kind.label()))
                        .show_ui(ui, |ui| {
                            for k in DbPropKind::ALL {
                                if ui
                                    .selectable_label(
                                        new_kind == k,
                                        format!("{}  {}", k.badge(), k.label()),
                                    )
                                    .clicked()
                                {
                                    new_kind = k;
                                }
                            }
                        });
                    if new_kind == DbPropKind::Formula {
                        ui.add(
                            egui::TextEdit::singleline(&mut new_expr)
                                .hint_text("{Hours} * 10")
                                .desired_width(140.0),
                        );
                    }
                    if !new_col.trim().is_empty()
                        && nsm::button(
                            ui,
                            ("ndb_add_col", base.id),
                            Some(IconKind::Plus),
                            "Add",
                            ButtonVariant::Secondary,
                            24.0,
                        )
                        .clicked()
                    {
                        let c = std::mem::take(new_col).trim().to_owned();
                        if !base.columns.contains(&c) {
                            base.columns.push(c.clone());
                            base.prop_types.insert(c.clone(), new_kind);
                            if new_kind == DbPropKind::Formula {
                                base.col_formulas.insert(c, new_expr.clone());
                            } else if new_kind == DbPropKind::UniqueId {
                                base.assign_unique_ids();
                            }
                            dirty = true;
                        }
                    }
                });
                ui.ctx().data_mut(|d| {
                    d.insert_temp(kind_id, new_kind);
                    d.insert_temp(expr_id, new_expr);
                });
            }
        }
        BaseViewMode::Board => {
            ScrollArea::horizontal()
                .id_salt(("ndb_board_h", base.id, compact))
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for status in &statuses {
                            let sc = status_pill_color(status);
                            let matching: Vec<usize> = visible_indices
                                .iter()
                                .copied()
                                .filter(|&ri| {
                                    base.rows[ri]
                                        .get("Status")
                                        .map(|s| s.as_str())
                                        .unwrap_or("")
                                        == status.as_str()
                                })
                                .collect();
                            ui.vertical(|ui| {
                                ui.set_width(236.0);
                                Frame::new()
                                    .fill(fill_soft())
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.set_width(212.0);
                                        ui.set_min_height(220.0);
                                        ui.horizontal(|ui| {
                                            super::widgets::status_pill(ui, status, sc);
                                            ui.label(
                                                RichText::new(format!("{}", matching.len()))
                                                    .size(11.5)
                                                    .family(mono_family())
                                                    .color(text_muted()),
                                            );
                                        });
                                        ui.add_space(8.0);
                                        for ri in matching {
                                            let row = &mut base.rows[ri];
                                            Frame::new()
                                                .fill(card_fill())
                                                .stroke(Stroke::new(1.0_f32, border_subtle()))
                                                .corner_radius(CornerRadius::same(8))
                                                .inner_margin(Margin::same(12))
                                                .show(ui, |ui| {
                                                    ui.set_width(188.0);
                                                    let name = row
                                                        .get("Name")
                                                        .map(|s| s.as_str())
                                                        .unwrap_or("Untitled");
                                                    ui.label(
                                                        RichText::new(name)
                                                            .size(13.0)
                                                            .family(semibold_family())
                                                            .color(text_primary()),
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.horizontal(|ui| {
                                                        if let Some(pr) = row.get("Priority")
                                                            && !pr.is_empty()
                                                        {
                                                            super::widgets::status_pill(
                                                                ui,
                                                                pr,
                                                                status_pill_color(pr),
                                                            );
                                                        }
                                                        if let Some(due) = row.get("Due")
                                                            && !due.is_empty()
                                                        {
                                                            ui.label(
                                                                RichText::new(due)
                                                                    .size(10.5)
                                                                    .family(mono_family())
                                                                    .color(text_muted()),
                                                            );
                                                        }
                                                    });
                                                    ui.add_space(6.0);
                                                    ui.horizontal(|ui| {
                                                        if ui.small_button("Open ↗").clicked() {
                                                            open_row_idx = Some(ri);
                                                        }
                                                        if ui.small_button("Next →").clicked()
                                                            && let Some(pos) = statuses
                                                                .iter()
                                                                .position(|s| s == status)
                                                        {
                                                            let next = statuses
                                                                [(pos + 1) % statuses.len()]
                                                            .clone();
                                                            row.insert("Status".into(), next);
                                                            dirty = true;
                                                        }
                                                    });
                                                });
                                            ui.add_space(6.0);
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("+ New")
                                                        .size(12.0)
                                                        .color(text_muted()),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            let mut row = BTreeMap::new();
                                            row.insert(
                                                "Name".into(),
                                                format!("New item {}", base.rows.len() + 1),
                                            );
                                            row.insert("Status".into(), status.clone());
                                            row.insert("Priority".into(), "Normal".into());
                                            row.insert(
                                                "Due".into(),
                                                today.format("%Y-%m-%d").to_string(),
                                            );
                                            base.rows.push(row);
                                            dirty = true;
                                        }
                                    });
                            });
                        }
                    });
                });
        }
        BaseViewMode::Timeline => {
            // Notion Timeline (Gantt) across a 14-day rolling window
            let start_day = today - Duration::days(3);
            let days_count = 14usize;
            let label_w = 160.0_f32;
            let day_w = 54.0_f32;
            let total_tl_w = label_w + day_w * days_count as f32;
            ScrollArea::horizontal()
                .id_salt(("ndb_tl_h", base.id, compact))
                .show(ui, |ui| {
                    Frame::new()
                        .fill(card_fill())
                        .stroke(Stroke::new(1.0_f32, border_subtle()))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            let header_h = 24.0_f32;
                            let row_h = 34.0_f32;
                            let total_h =
                                header_h + (visible_indices.len().max(1) as f32) * row_h + 8.0;
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(total_tl_w, total_h), Sense::hover());
                            let p = ui.painter().with_clip_rect(rect);

                            // Day headers + vertical gridlines
                            for di in 0..days_count {
                                let d = start_day + Duration::days(di as i64);
                                let x = rect.left() + label_w + di as f32 * day_w;
                                let is_today = d == today;
                                if is_today {
                                    p.rect_filled(
                                        Rect::from_min_size(
                                            pos2(x, rect.top()),
                                            vec2(day_w, total_h),
                                        ),
                                        CornerRadius::ZERO,
                                        accent_color().gamma_multiply(0.08),
                                    );
                                    p.vline(
                                        x + day_w * 0.5,
                                        (rect.top() + header_h)..=rect.bottom(),
                                        Stroke::new(1.5_f32, accent_color()),
                                    );
                                } else {
                                    p.vline(
                                        x,
                                        rect.y_range(),
                                        Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.45)),
                                    );
                                }
                                p.text(
                                    pos2(x + day_w * 0.5, rect.top() + 12.0),
                                    Align2::CENTER_CENTER,
                                    d.format("%b %d").to_string(),
                                    FontId::new(
                                        10.5,
                                        if is_today {
                                            semibold_family()
                                        } else {
                                            FontFamily::Proportional
                                        },
                                    ),
                                    if is_today {
                                        accent_color()
                                    } else {
                                        text_muted()
                                    },
                                );
                            }
                            p.hline(
                                rect.x_range(),
                                rect.top() + header_h,
                                Stroke::new(1.0_f32, border_subtle()),
                            );

                            for (vis_pos, &ri) in visible_indices.iter().enumerate() {
                                let row = &base.rows[ri];
                                let y = rect.top() + header_h + vis_pos as f32 * row_h;
                                p.hline(
                                    rect.x_range(),
                                    y + row_h,
                                    Stroke::new(1.0_f32, border_subtle().gamma_multiply(0.3)),
                                );
                                let name =
                                    row.get("Name").map(|s| s.as_str()).unwrap_or("Untitled");
                                let st = row.get("Status").map(|s| s.as_str()).unwrap_or("Planned");
                                let bar_col = status_pill_color(st);
                                p.with_clip_rect(Rect::from_min_size(
                                    pos2(rect.left(), y),
                                    vec2(label_w - 8.0, row_h),
                                ))
                                .text(
                                    pos2(rect.left() + 6.0, y + row_h * 0.5),
                                    Align2::LEFT_CENTER,
                                    name,
                                    FontId::new(12.0, semibold_family()),
                                    text_primary(),
                                );

                                let due_d = row
                                    .get("Due")
                                    .and_then(|s| {
                                        NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
                                    })
                                    .unwrap_or(today + Duration::days(2));
                                let start_d = row
                                    .get("Start")
                                    .and_then(|s| {
                                        NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
                                    })
                                    .unwrap_or(due_d - Duration::days(2));
                                let s_off = (start_d - start_day)
                                    .num_days()
                                    .clamp(0, days_count as i64 - 1)
                                    as f32;
                                let e_off = ((due_d - start_day).num_days() + 1)
                                    .clamp(s_off as i64 + 1, days_count as i64)
                                    as f32;
                                let bar_r = Rect::from_min_size(
                                    pos2(rect.left() + label_w + s_off * day_w + 3.0, y + 6.0),
                                    vec2(((e_off - s_off) * day_w - 6.0).max(36.0), row_h - 12.0),
                                );
                                let resp = ui.interact(
                                    bar_r,
                                    Id::new(("ndb_tl_bar", base.id, ri)),
                                    Sense::click(),
                                );
                                p.rect_filled(
                                    bar_r,
                                    CornerRadius::same(8),
                                    bar_col.gamma_multiply(if resp.hovered() {
                                        0.35
                                    } else {
                                        0.22
                                    }),
                                );
                                p.rect_stroke(
                                    bar_r,
                                    CornerRadius::same(8),
                                    Stroke::new(1.0_f32, bar_col),
                                    StrokeKind::Inside,
                                );
                                p.with_clip_rect(bar_r.shrink2(vec2(6.0, 0.0))).text(
                                    pos2(bar_r.left() + 8.0, bar_r.center().y),
                                    Align2::LEFT_CENTER,
                                    format!("{name} ({st})"),
                                    FontId::new(11.0, semibold_family()),
                                    text_primary(),
                                );
                                if resp.on_hover_text("Click to open in Side Peek").clicked() {
                                    open_row_idx = Some(ri);
                                }
                            }
                        });
                });
        }
        BaseViewMode::Gallery => {
            let g_avail = ui.available_width().max(220.0);
            let cols = ((g_avail + 12.0) / 224.0).floor().clamp(1.0, 4.0) as usize;
            let card_w = ((g_avail - 12.0 * (cols.saturating_sub(1) as f32)) / cols as f32)
                .floor()
                .max(180.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                for &ri in &visible_indices {
                    let row = &base.rows[ri];
                    let cov = NotionCover::ALL[(ri % (NotionCover::ALL.len() - 1)) + 1];
                    Frame::new()
                        .fill(card_fill())
                        .stroke(Stroke::new(1.0_f32, border_subtle()))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::ZERO)
                        .show(ui, |ui| {
                            ui.set_width(card_w);
                            let (cov_r, _) =
                                ui.allocate_exact_size(vec2(card_w, 56.0), Sense::hover());
                            paint_cover_banner(
                                ui.painter(),
                                cov_r,
                                cov,
                                CornerRadius {
                                    nw: 12,
                                    ne: 12,
                                    sw: 0,
                                    se: 0,
                                },
                            );
                            Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
                                ui.set_width((card_w - 24.0).max(140.0));
                                let name =
                                    row.get("Name").map(|s| s.as_str()).unwrap_or("Untitled");
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(name)
                                            .size(13.5)
                                            .family(semibold_family())
                                            .color(text_primary()),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if let Some(st) = row.get("Status")
                                        && !st.is_empty()
                                    {
                                        super::widgets::status_pill(ui, st, status_pill_color(st));
                                    }
                                    if let Some(pr) = row.get("Priority")
                                        && !pr.is_empty()
                                    {
                                        super::widgets::status_pill(ui, pr, status_pill_color(pr));
                                    }
                                });
                                ui.add_space(6.0);
                                if ui.small_button("Open Page ↗").clicked() {
                                    open_row_idx = Some(ri);
                                }
                            });
                        });
                }
            });
        }
        BaseViewMode::List => {
            for &ri in &visible_indices {
                let row = &base.rows[ri];
                ui.horizontal(|ui| {
                    ui.label(RichText::new("◇").size(12.5).color(text_muted()));
                    let name = row.get("Name").map(|s| s.as_str()).unwrap_or("Untitled");
                    if ui
                        .link(
                            RichText::new(name)
                                .size(13.0)
                                .family(semibold_family())
                                .color(text_primary()),
                        )
                        .clicked()
                    {
                        open_row_idx = Some(ri);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(due) = row.get("Due")
                            && !due.is_empty()
                        {
                            ui.label(
                                RichText::new(due)
                                    .size(11.0)
                                    .family(mono_family())
                                    .color(text_muted()),
                            );
                        }
                        if let Some(st) = row.get("Status")
                            && !st.is_empty()
                        {
                            super::widgets::status_pill(ui, st, status_pill_color(st));
                        }
                    });
                });
                ui.separator();
            }
        }
        BaseViewMode::Chart => {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Group by:").size(12.0).color(text_muted()));
                let _ = nsm::button_group(
                    ui,
                    ("ndb_chart_by", base.id),
                    chart_by,
                    &[(0u8, "Status"), (1, "Priority")],
                );
            });
            ui.add_space(10.0);
            let field = if *chart_by == 0 { "Status" } else { "Priority" };
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            for &ri in &visible_indices {
                let k = base.rows[ri]
                    .get(field)
                    .filter(|s| !s.trim().is_empty())
                    .cloned()
                    .unwrap_or_else(|| "Unset".into());
                *counts.entry(k).or_insert(0) += 1;
            }
            let owned_pairs: Vec<(String, f32)> =
                counts.into_iter().map(|(k, v)| (k, v as f32)).collect();
            let chart_items: Vec<(&str, f32)> =
                owned_pairs.iter().map(|(k, v)| (k.as_str(), *v)).collect();
            let sub = format!("{} item(s) grouped by {field}", visible_indices.len());
            let avail_w = ui.available_width().max(320.0);
            if avail_w >= 620.0 && !compact {
                let half = (avail_w - 12.0) * 0.5;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.vertical(|ui| {
                        ui.set_width(half);
                        nsm::bar_list_card(ui, &base.name, Some(&sub), &chart_items);
                    });
                    ui.vertical(|ui| {
                        ui.set_width(half);
                        nsm::donut_chart_card(ui, "Distribution", Some(field), &chart_items);
                    });
                });
            } else {
                nsm::bar_list_card(ui, &base.name, Some(&sub), &chart_items);
            }
        }
        BaseViewMode::Form => {
            // Notion 2026 Forms View (Submit new rows directly into this database!)
            Frame::new()
                .fill(card_fill())
                .stroke(Stroke::new(1.0_f32, border_subtle()))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    ui.set_max_width(480.0);
                    ui.label(RichText::new(format!("{} — Intake Form", base.name)).size(16.0).family(semibold_family()).color(text_primary()));
                    ui.label(RichText::new("Submit responses directly as a new row & Notion page inside this database.").size(12.0).color(text_muted()));
                    ui.add_space(12.0);
                    for col in &base.columns {
                        ui.label(RichText::new(col).size(12.0).family(semibold_family()).color(text_secondary()));
                        let val = form_draft.entry(col.clone()).or_default();
                        if col == "Status" && !statuses.is_empty() {
                            if val.is_empty() {
                                *val = statuses[0].clone();
                            }
                            egui::ComboBox::from_id_salt(("ndb_form_st", base.id))
                                .width(200.0)
                                .selected_text(val.as_str())
                                .show_ui(ui, |ui| {
                                    for opt in &statuses {
                                        if ui.selectable_label(val == opt, opt).clicked() {
                                            *val = opt.clone();
                                        }
                                    }
                                });
                        } else {
                            ui.add(egui::TextEdit::singleline(val).hint_text(format!("Enter {col}…")).desired_width(f32::INFINITY));
                        }
                        ui.add_space(8.0);
                    }
                    if super::nsm::button(ui, ("ndb_form_submit", base.id), Some(IconKind::Check), "Submit to Database", super::nsm::ButtonVariant::Primary, 32.0).clicked() {
                        let mut row = std::mem::take(form_draft);
                        if row.get("Name").is_none_or(|s| s.trim().is_empty()) {
                            row.insert("Name".into(), format!("Submission {}", base.rows.len() + 1));
                        }
                        if row.get("Due").is_none_or(|s| s.trim().is_empty()) {
                            row.insert("Due".into(), today.format("%Y-%m-%d").to_string());
                        }
                        base.rows.push(row);
                        dirty = true;
                    }
                });
        }
        BaseViewMode::Calendar => {
            let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
            let lead = first.weekday().num_days_from_monday() as i64;
            let start = first - Duration::days(lead);
            ui.label(
                RichText::new(today.format("%B %Y").to_string())
                    .size(14.0)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            ui.add_space(6.0);
            let avail_w = ui.available_width().max(360.0);
            let cell_w = ((avail_w - 12.0) / 7.0).floor().max(48.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for dn in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
                    ui.allocate_ui(vec2(cell_w, 18.0), |ui| {
                        ui.label(
                            RichText::new(dn)
                                .size(11.0)
                                .family(semibold_family())
                                .color(text_muted()),
                        );
                    });
                }
            });
            for wk in 0..5 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for d_i in 0..7 {
                        let d = start + Duration::days(wk * 7 + d_i);
                        let ds = d.format("%Y-%m-%d").to_string();
                        let in_month = d.month() == today.month();
                        let (r, _) = ui.allocate_exact_size(vec2(cell_w, 72.0), Sense::hover());
                        ui.painter().rect(
                            r,
                            CornerRadius::same(4),
                            if d == today {
                                accent_color().gamma_multiply(0.10)
                            } else {
                                card_fill()
                            },
                            Stroke::new(
                                1.0_f32,
                                if d == today {
                                    accent_color()
                                } else {
                                    border_subtle()
                                },
                            ),
                            StrokeKind::Inside,
                        );
                        ui.painter().text(
                            pos2(r.left() + 6.0, r.top() + 10.0),
                            Align2::LEFT_CENTER,
                            format!("{}", d.day()),
                            FontId::new(
                                11.0,
                                if d == today {
                                    semibold_family()
                                } else {
                                    FontFamily::Proportional
                                },
                            ),
                            if d == today {
                                accent_color()
                            } else if in_month {
                                text_primary()
                            } else {
                                text_muted()
                            },
                        );
                        let mut y_off = 22.0_f32;
                        for &ri in &visible_indices {
                            if base.rows[ri].get("Due").map(|s| s.as_str()) == Some(ds.as_str())
                                && y_off < 62.0
                            {
                                let name = base.rows[ri]
                                    .get("Name")
                                    .map(|s| s.as_str())
                                    .unwrap_or("Item");
                                let pr = Rect::from_min_size(
                                    pos2(r.left() + 4.0, r.top() + y_off),
                                    vec2(cell_w - 8.0, 16.0),
                                );
                                let presp = ui.interact(
                                    pr,
                                    Id::new(("ndb_cal_row", base.id, ri)),
                                    Sense::click(),
                                );
                                ui.painter()
                                    .rect_filled(pr, CornerRadius::same(4), fill_control());
                                ui.painter()
                                    .with_clip_rect(pr.shrink2(vec2(4.0, 0.0)))
                                    .text(
                                        pos2(pr.left() + 4.0, pr.center().y),
                                        Align2::LEFT_CENTER,
                                        name,
                                        FontId::proportional(10.0),
                                        text_primary(),
                                    );
                                if presp.clicked() {
                                    open_row_idx = Some(ri);
                                }
                                y_off += 18.0;
                            }
                        }
                        for ev in events {
                            if ev.date == ds && y_off < 62.0 {
                                let pr = Rect::from_min_size(
                                    pos2(r.left() + 4.0, r.top() + y_off),
                                    vec2(cell_w - 8.0, 16.0),
                                );
                                ui.painter().rect_filled(
                                    pr,
                                    CornerRadius::same(4),
                                    accent_color().gamma_multiply(0.22),
                                );
                                ui.painter()
                                    .with_clip_rect(pr.shrink2(vec2(4.0, 0.0)))
                                    .text(
                                        pos2(pr.left() + 4.0, pr.center().y),
                                        Align2::LEFT_CENTER,
                                        &ev.title,
                                        FontId::proportional(10.0),
                                        text_primary(),
                                    );
                                y_off += 18.0;
                            }
                        }
                    }
                });
                ui.add_space(2.0);
            }
        }
        BaseViewMode::Feed => {
            // Offidia / Notion Feed View: rich vertical stream of row cards with properties & instant Peek
            let feed_w = ui.available_width().clamp(240.0, 680.0);
            for &ri in visible_indices.iter().rev() {
                let row = &base.rows[ri];
                let name = row.get("Name").map(|s| s.as_str()).unwrap_or("Untitled");
                let st = row.get("Status").map(|s| s.as_str()).unwrap_or("");
                let pr = row.get("Priority").map(|s| s.as_str()).unwrap_or("");
                let due = row.get("Due").map(|s| s.as_str()).unwrap_or("");
                nsm::card(ui, None, None, |ui| {
                    ui.set_width((feed_w - 26.0).max(180.0));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(name)
                                .size(15.0)
                                .family(semibold_family())
                                .color(text_primary()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if nsm::button(
                                ui,
                                ("ndb_feed_open", base.id, ri),
                                None,
                                "Open Peek ↗",
                                ButtonVariant::Ghost,
                                24.0,
                            )
                            .clicked()
                            {
                                open_row_idx = Some(ri);
                            }
                            if !due.is_empty() {
                                ui.label(
                                    RichText::new(format!("◷ {due}"))
                                        .size(11.0)
                                        .family(mono_family())
                                        .color(text_muted()),
                                );
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        if !st.is_empty() {
                            super::widgets::status_pill(ui, st, status_pill_color(st));
                        }
                        if !pr.is_empty() {
                            super::widgets::status_pill(ui, pr, status_pill_color(pr));
                        }
                        for col in &base.columns {
                            if matches!(col.as_str(), "Name" | "Status" | "Priority" | "Due") {
                                continue;
                            }
                            let val = if base.effective_prop_kind(col) == DbPropKind::Formula
                                && let Some(expr) = base.col_formulas.get(col)
                            {
                                base.eval_row_formula(row, expr)
                            } else {
                                row.get(col).cloned().unwrap_or_default()
                            };
                            if !val.trim().is_empty() {
                                ui.label(
                                    RichText::new(format!("{col}: {val}"))
                                        .size(11.5)
                                        .color(text_secondary()),
                                );
                            }
                        }
                    });
                });
                ui.add_space(8.0);
            }
        }
    }

    (dirty, open_row_idx)
}

// =================================================================================================
// 8. NOTION CALENDAR (Events + Database Due Dates + `.ics` Import/Export)
// =================================================================================================

fn show_notion_calendar_view(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    today: NaiveDate,
    dark: bool,
    width: f32,
) {
    let anchor = NaiveDate::parse_from_str(&ks.calendar_anchor_date, "%Y-%m-%d").unwrap_or(today);
    let first = NaiveDate::from_ymd_opt(anchor.year(), anchor.month(), 1).unwrap_or(today);
    let lead = first.weekday().num_days_from_monday() as i64;
    let start = first - Duration::days(lead);

    let mut clicked_ev: Option<KnowledgeEvent> = None;
    let mut open_row_peek: Option<(Uuid, usize)> = None;

    ScrollArea::vertical()
        .id_salt("notion_cal_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new()
                .inner_margin(Margin::symmetric(28, 20))
                .show(ui, |ui| {
                    let inner_w = (width - 56.0).max(360.0);
                    ui.set_width(inner_w);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        ui.label(
                            RichText::new(anchor.format("%B %Y").to_string())
                                .font(nsm::role_font(TypeRole::Title))
                                .color(text_primary()),
                        );
                        ui.add_space(8.0);
                        if nsm::button(ui, "ncal_prev", None, "<", ButtonVariant::Ghost, 28.0)
                            .clicked()
                        {
                            ks.calendar_anchor_date =
                                (first - Duration::days(15)).format("%Y-%m-%d").to_string();
                        }
                        if nsm::button(
                            ui,
                            "ncal_today",
                            None,
                            "Today",
                            ButtonVariant::Secondary,
                            28.0,
                        )
                        .clicked()
                        {
                            ks.calendar_anchor_date = today.format("%Y-%m-%d").to_string();
                        }
                        if nsm::button(ui, "ncal_next", None, ">", ButtonVariant::Ghost, 28.0)
                            .clicked()
                        {
                            ks.calendar_anchor_date =
                                (first + Duration::days(35)).format("%Y-%m-%d").to_string();
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if nsm::button(
                                ui,
                                "ncal_new_ev",
                                Some(IconKind::Plus),
                                "New Event",
                                ButtonVariant::Primary,
                                28.0,
                            )
                            .clicked()
                            {
                                open_event_editor(ui.ctx(), ks, None, today, 10);
                            }
                            if nsm::button(
                                ui,
                                "ncal_exp",
                                Some(IconKind::Export),
                                "Export .ics",
                                ButtonVariant::Ghost,
                                28.0,
                            )
                            .clicked()
                            {
                                export_ics_via_dialog(ks);
                            }
                            if nsm::button(
                                ui,
                                "ncal_imp_url",
                                Some(IconKind::Cloud),
                                "Import Link",
                                ButtonVariant::Ghost,
                                28.0,
                            )
                            .clicked()
                            {
                                ICS_LINK_MODAL.with(|m| {
                                    let mut st = m.borrow_mut();
                                    st.open = true;
                                    st.error = None;
                                });
                            }
                            if nsm::button(
                                ui,
                                "ncal_imp",
                                Some(IconKind::Import),
                                "Import .ics",
                                ButtonVariant::Ghost,
                                28.0,
                            )
                            .clicked()
                            {
                                let n = import_ics_via_dialog(ks);
                                if n > 0 {
                                    ks.import_status =
                                        Some(format!("Imported {n} calendar event(s)."));
                                }
                            }
                        });
                    });
                    ui.add_space(12.0);

                    show_ics_link_modal(ui.ctx(), ks);
                    let cell_w = ((inner_w - 12.0) / 7.0).floor().max(52.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for dn in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
                            ui.allocate_ui(vec2(cell_w, 20.0), |ui| {
                                ui.label(
                                    RichText::new(dn)
                                        .size(11.5)
                                        .family(semibold_family())
                                        .color(text_muted()),
                                );
                            });
                        }
                    });
                    ui.add_space(4.0);

                    for wk in 0..6 {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for d_i in 0..7 {
                                let d = start + Duration::days(wk * 7 + d_i);
                                let ds = d.format("%Y-%m-%d").to_string();
                                let in_month = d.month() == anchor.month();
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(cell_w, 92.0), Sense::click());
                                ui.painter().rect(
                                    r,
                                    CornerRadius::same(8),
                                    if d == today {
                                        accent_color().gamma_multiply(0.10)
                                    } else {
                                        card_fill()
                                    },
                                    Stroke::new(
                                        1.0_f32,
                                        if d == today {
                                            accent_color()
                                        } else {
                                            border_subtle()
                                        },
                                    ),
                                    StrokeKind::Inside,
                                );
                                if d == today {
                                    let c = pos2(r.left() + 14.0, r.top() + 13.0);
                                    ui.painter().circle_filled(c, 9.5, accent_color());
                                    ui.painter().text(
                                        c,
                                        Align2::CENTER_CENTER,
                                        format!("{}", d.day()),
                                        FontId::new(10.5, semibold_family()),
                                        Color32::WHITE,
                                    );
                                } else {
                                    ui.painter().text(
                                        pos2(r.left() + 8.0, r.top() + 12.0),
                                        Align2::LEFT_CENTER,
                                        format!("{}", d.day()),
                                        FontId::proportional(11.5),
                                        if in_month {
                                            text_primary()
                                        } else {
                                            text_muted()
                                        },
                                    );
                                }
                                let mut y_off = 24.0_f32;
                                for ev in &ks.events {
                                    if ev.date == ds && y_off < 82.0 {
                                        let tint = ks
                                            .categories
                                            .iter()
                                            .find(|c| c.id == ev.category_id)
                                            .map(|c| c.tint)
                                            .unwrap_or_default();
                                        let (fill, bar, txt) = tint_colors(tint, dark);
                                        let er = Rect::from_min_size(
                                            pos2(r.left() + 4.0, r.top() + y_off),
                                            vec2(cell_w - 8.0, 18.0),
                                        );
                                        let eresp = ui.interact(
                                            er,
                                            Id::new(("ncal_ev", ev.id)),
                                            Sense::click(),
                                        );
                                        ui.painter().rect_filled(er, CornerRadius::same(4), fill);
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(
                                                er.left_top(),
                                                vec2(3.0, er.height()),
                                            ),
                                            CornerRadius::same(2),
                                            bar,
                                        );
                                        ui.painter()
                                            .with_clip_rect(er.shrink2(vec2(6.0, 0.0)))
                                            .text(
                                                pos2(er.left() + 7.0, er.center().y),
                                                Align2::LEFT_CENTER,
                                                &ev.title,
                                                FontId::new(10.5, semibold_family()),
                                                txt,
                                            );
                                        if eresp.clicked() {
                                            clicked_ev = Some(ev.clone());
                                        }
                                        y_off += 20.0;
                                    }
                                }
                                // Also plot integrated Notion Database due-date items right on Notion Calendar!
                                for db in &ks.bases {
                                    for (ri, row) in db.rows.iter().enumerate() {
                                        if row.get("Due").map(|s| s.as_str()) == Some(ds.as_str())
                                            && y_off < 82.0
                                        {
                                            let name = row
                                                .get("Name")
                                                .map(|s| s.as_str())
                                                .unwrap_or("DB Item");
                                            let er = Rect::from_min_size(
                                                pos2(r.left() + 4.0, r.top() + y_off),
                                                vec2(cell_w - 8.0, 18.0),
                                            );
                                            let eresp = ui.interact(
                                                er,
                                                Id::new(("ncal_db", db.id, ri)),
                                                Sense::click(),
                                            );
                                            ui.painter().rect_filled(
                                                er,
                                                CornerRadius::same(4),
                                                fill_control(),
                                            );
                                            ui.painter()
                                                .with_clip_rect(er.shrink2(vec2(4.0, 0.0)))
                                                .text(
                                                    pos2(er.left() + 5.0, er.center().y),
                                                    Align2::LEFT_CENTER,
                                                    format!("⊞ {name}"),
                                                    FontId::proportional(10.0),
                                                    text_primary(),
                                                );
                                            if eresp.clicked() {
                                                open_row_peek = Some((db.id, ri));
                                            }
                                            y_off += 20.0;
                                        }
                                    }
                                }
                                if resp.double_clicked() {
                                    open_event_editor(ui.ctx(), ks, None, d, 10);
                                }
                            }
                        });
                        ui.add_space(2.0);
                    }
                });
        });

    if let Some(ev) = clicked_ev {
        open_event_editor(ui.ctx(), ks, Some(&ev), today, 10);
    }
    if let Some((db_id, ridx)) = open_row_peek
        && let Some(pid) = ks.open_or_create_row_page(db_id, ridx)
    {
        ks.side_peek_note_id = Some(pid);
    }
}

// =================================================================================================
// 9. EXTRA WORKSPACE VIEWS (Daily Journal, Visual Tile Boards, Spatial Canvas, Knowledge Graph)
// =================================================================================================

fn show_daily_journal_view(ui: &mut Ui, ks: &mut KnowledgeSpace, today: NaiveDate, width: f32) {
    let mut dirty = false;
    let today_key = today.format("%Y-%m-%d").to_string();
    ks.journal_entries.entry(today_key.clone()).or_default();
    let col_w = (width - 64.0).clamp(320.0, 740.0);
    let pad = ((width - col_w) * 0.5).max(20.0);

    ScrollArea::vertical()
        .id_salt("notion_journal_scroll")
        .show(ui, |ui| {
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.allocate_ui_with_layout(
                    vec2(col_w, 400.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_max_width(col_w);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    today.format("Daily Journal · %A, %B %d").to_string(),
                                )
                                .size(22.0)
                                .family(semibold_family())
                                .color(text_primary()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("+ Yesterday").clicked() {
                                    ks.journal_entries
                                        .entry(
                                            (today - Duration::days(1))
                                                .format("%Y-%m-%d")
                                                .to_string(),
                                        )
                                        .or_default();
                                    dirty = true;
                                }
                            });
                        });
                        ui.add_space(12.0);
                        if let Some(entry) = ks.journal_entries.get_mut(&today_key) {
                            Frame::new()
                                .fill(card_fill())
                                .stroke(Stroke::new(1.0_f32, accent_color().gamma_multiply(0.5)))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(16))
                                .show(ui, |ui| {
                                    if ui
                                        .add(
                                            egui::TextEdit::multiline(entry)
                                                .desired_rows(12)
                                                .desired_width(f32::INFINITY)
                                                .frame(false)
                                                .hint_text("Write today's daily log…"),
                                        )
                                        .changed()
                                    {
                                        dirty = true;
                                    }
                                });
                        }
                    },
                );
            });
        });
    if dirty {
        ks.dirty = true;
    }
}

fn show_tile_boards_view(ui: &mut Ui, ks: &mut KnowledgeSpace, dark: bool, width: f32) {
    if ks.tile_boards.is_empty() {
        let b = TileBoard::from_template(TileBoardTemplate::FlexiblePlanner);
        ks.active_tile_board_id = Some(b.id);
        ks.tile_boards.push(b);
    }
    let bid = ks.active_tile_board_id.unwrap_or(ks.tile_boards[0].id);
    let mut dirty = false;

    Frame::new()
        .inner_margin(Margin::symmetric(24, 16))
        .show(ui, |ui| {
            let inner_w = (width - 48.0).max(360.0);
            ui.set_width(inner_w);
            if let Some(board) = ks.tile_boards.iter_mut().find(|b| b.id == bid) {
                let col_count = board.columns.clamp(2, 3);
                let col_w =
                    ((inner_w - 12.0 * (col_count - 1) as f32) / col_count as f32).max(180.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&board.name)
                            .size(20.0)
                            .family(semibold_family())
                            .color(text_primary()),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if super::nsm::button(
                            ui,
                            "tb_add_tile",
                            Some(IconKind::Plus),
                            "Add Tile",
                            super::nsm::ButtonVariant::Primary,
                            26.0,
                        )
                        .clicked()
                        {
                            let n = board.tiles.len();
                            board.tiles.push(TileCard {
                                id: Uuid::new_v4(),
                                title: format!("Tile {}", n + 1),
                                column: n % col_count,
                                tint: CategoryTint::ALL[n % CategoryTint::ALL.len()],
                                kind: TileKind::Note,
                                body: String::new(),
                                checklist: Vec::new(),
                                links: Vec::new(),
                                collapsed: false,
                            });
                            dirty = true;
                        }
                    });
                });
                ui.add_space(12.0);
                let mut rm_tile = None;
                ScrollArea::vertical()
                    .id_salt(("notion_tiles_v", bid))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            for ci in 0..col_count {
                                ui.allocate_ui_with_layout(
                                    vec2(col_w, 400.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_max_width(col_w);
                                        ui.set_clip_rect(ui.max_rect());
                                        for tile in &mut board.tiles {
                                            if tile.column % col_count != ci {
                                                continue;
                                            }
                                            let (fill, bar, txt) = tint_colors(tile.tint, dark);
                                            Frame::new()
                                                .fill(fill)
                                                .stroke(Stroke::new(
                                                    1.0_f32,
                                                    bar.gamma_multiply(0.45),
                                                ))
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(Margin::same(12))
                                                .show(ui, |ui| {
                                                    let iw = (col_w - 26.0).max(140.0);
                                                    ui.set_width(iw);
                                                    ui.horizontal(|ui| {
                                                        if ui
                                                            .add(
                                                                egui::TextEdit::singleline(
                                                                    &mut tile.title,
                                                                )
                                                                .font(FontId::new(
                                                                    13.5,
                                                                    semibold_family(),
                                                                ))
                                                                .frame(false)
                                                                .text_color(txt)
                                                                .desired_width(
                                                                    (iw - 52.0).max(80.0),
                                                                ),
                                                            )
                                                            .changed()
                                                        {
                                                            dirty = true;
                                                        }
                                                        ui.with_layout(
                                                            Layout::right_to_left(Align::Center),
                                                            |ui| {
                                                                if ui.small_button("×").clicked() {
                                                                    rm_tile = Some(tile.id);
                                                                }
                                                            },
                                                        );
                                                    });
                                                    ui.add_space(4.0);
                                                    if ui
                                                        .add(
                                                            egui::TextEdit::multiline(
                                                                &mut tile.body,
                                                            )
                                                            .frame(false)
                                                            .text_color(txt)
                                                            .desired_rows(3)
                                                            .desired_width(f32::INFINITY)
                                                            .hint_text("Write notes…"),
                                                        )
                                                        .changed()
                                                    {
                                                        dirty = true;
                                                    }
                                                });
                                            ui.add_space(8.0);
                                        }
                                    },
                                );
                            }
                        });
                    });
                if let Some(tid) = rm_tile {
                    board.tiles.retain(|t| t.id != tid);
                    dirty = true;
                }
            }
        });
    if dirty {
        ks.dirty = true;
    }
}

fn show_spatial_canvas_view(ui: &mut Ui, ks: &mut KnowledgeSpace, dark: bool, width: f32) {
    let mut dirty = false;
    Frame::new()
        .inner_margin(Margin::symmetric(24, 16))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Spatial Canvas")
                        .size(20.0)
                        .family(semibold_family())
                        .color(text_primary()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if super::nsm::button(
                        ui,
                        "ncv_add",
                        Some(IconKind::Plus),
                        "Add Card",
                        super::nsm::ButtonVariant::Primary,
                        26.0,
                    )
                    .clicked()
                    {
                        let n = ks.canvas_cards.len();
                        ks.canvas_cards.push(KnowledgeCanvasCard {
                            id: Uuid::new_v4(),
                            title: format!("Card {}", n + 1),
                            body: "Drag freely on the board.".into(),
                            x: 80.0 + (n as f32 * 40.0) % 360.0,
                            y: 80.0 + (n as f32 * 36.0) % 240.0,
                            w: 220.0,
                            h: 112.0,
                            tint: CategoryTint::ALL[n % CategoryTint::ALL.len()],
                            linked_note_id: None,
                        });
                        dirty = true;
                    }
                });
            });
            ui.add_space(10.0);
            let (rect, _) = ui.allocate_exact_size(
                vec2(
                    (width - 48.0).max(320.0),
                    (ui.available_height() - 16.0).max(320.0),
                ),
                Sense::hover(),
            );
            let p = ui.painter().with_clip_rect(rect);
            p.rect_filled(rect, CornerRadius::same(12), card_fill());
            p.rect_stroke(
                rect,
                CornerRadius::same(12),
                Stroke::new(1.0_f32, border_subtle()),
                StrokeKind::Inside,
            );

            for (a_id, b_id) in &ks.canvas_edges {
                if let (Some(a), Some(b)) = (
                    ks.canvas_cards.iter().find(|c| c.id == *a_id),
                    ks.canvas_cards.iter().find(|c| c.id == *b_id),
                ) {
                    let pa = rect.min + vec2(a.x + a.w * 0.5, a.y + a.h * 0.5);
                    let pb = rect.min + vec2(b.x + b.w * 0.5, b.y + b.h * 0.5);
                    p.line_segment(
                        [pa, pb],
                        Stroke::new(1.5_f32, accent_color().gamma_multiply(0.65)),
                    );
                }
            }
            for card in &mut ks.canvas_cards {
                let cr = Rect::from_min_size(rect.min + vec2(card.x, card.y), vec2(card.w, card.h));
                let resp = ui.interact(cr, Id::new(("ncv_card", card.id)), Sense::drag());
                if resp.dragged() {
                    card.x = (card.x + resp.drag_delta().x)
                        .clamp(8.0, (rect.width() - card.w - 8.0).max(8.0));
                    card.y = (card.y + resp.drag_delta().y)
                        .clamp(8.0, (rect.height() - card.h - 8.0).max(8.0));
                    dirty = true;
                }
                let (fill, bar, txt) = tint_colors(card.tint, dark);
                p.rect_filled(cr, CornerRadius::same(8), fill);
                p.rect_filled(
                    Rect::from_min_size(cr.left_top(), vec2(4.0, cr.height())),
                    CornerRadius::same(2),
                    bar,
                );
                p.rect_stroke(
                    cr,
                    CornerRadius::same(8),
                    Stroke::new(1.0_f32, bar.gamma_multiply(0.55)),
                    StrokeKind::Inside,
                );
                p.text(
                    pos2(cr.left() + 14.0, cr.top() + 18.0),
                    Align2::LEFT_CENTER,
                    &card.title,
                    FontId::new(13.0, semibold_family()),
                    txt,
                );
                p.text(
                    pos2(cr.left() + 14.0, cr.top() + 40.0),
                    Align2::LEFT_TOP,
                    &card.body,
                    FontId::proportional(11.5),
                    txt.gamma_multiply(0.85),
                );
            }
        });
    if dirty {
        ks.dirty = true;
    }
}

fn show_knowledge_graph_view(ui: &mut Ui, ks: &mut KnowledgeSpace, dark: bool, width: f32) {
    let live: Vec<(usize, Uuid, String, CategoryTint)> = ks
        .notes
        .iter()
        .enumerate()
        .filter(|(_, n)| !n.trashed)
        .map(|(i, n)| (i, n.id, n.title.clone(), n.tint))
        .collect();
    let mut jump = None;

    Frame::new()
        .inner_margin(Margin::symmetric(24, 16))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Knowledge Graph")
                    .size(20.0)
                    .family(semibold_family())
                    .color(text_primary()),
            );
            ui.label(
                RichText::new("Drag nodes to arrange · Click any node to open its Notion page.")
                    .size(12.0)
                    .color(text_muted()),
            );
            ui.add_space(10.0);

            let (rect, _) = ui.allocate_exact_size(
                vec2(
                    (width - 48.0).max(320.0),
                    (ui.available_height() - 16.0).max(320.0),
                ),
                Sense::hover(),
            );
            let p = ui.painter().with_clip_rect(rect);
            p.rect_filled(rect, CornerRadius::same(12), card_fill());
            p.rect_stroke(
                rect,
                CornerRadius::same(12),
                Stroke::new(1.0_f32, border_subtle()),
                StrokeKind::Inside,
            );

            let n = live.len();
            if n == 0 {
                return;
            }
            let radius = (rect.width().min(rect.height()) * 0.30).max(60.0);
            let mut positions: Vec<Pos2> = Vec::with_capacity(n);
            for (idx, (_, nid, ..)) in live.iter().enumerate() {
                let a = std::f32::consts::TAU * idx as f32 / n as f32 - std::f32::consts::FRAC_PI_2;
                let off = ui
                    .ctx()
                    .data(|d| d.get_temp::<Vec2>(Id::new(("ng_off", *nid))))
                    .unwrap_or(vec2(a.cos() * radius, a.sin() * radius));
                positions.push(pos2(
                    (rect.center().x + off.x).clamp(rect.left() + 36.0, rect.right() - 36.0),
                    (rect.center().y + off.y).clamp(rect.top() + 36.0, rect.bottom() - 36.0),
                ));
            }

            let title_pos: rustc_hash::FxHashMap<String, usize> = live
                .iter()
                .enumerate()
                .map(|(pos_b, (_, _, t, _))| (t.to_ascii_lowercase(), pos_b))
                .collect();
            for (pos_a, &(orig_i, ..)) in live.iter().enumerate() {
                let note = &ks.notes[orig_i];
                for wl in note.wikilinks() {
                    if let Some(&pos_b) = title_pos.get(&wl.to_ascii_lowercase())
                        && pos_a != pos_b
                    {
                        p.line_segment(
                            [positions[pos_a], positions[pos_b]],
                            Stroke::new(1.8_f32, accent_color().gamma_multiply(0.6)),
                        );
                    }
                }
            }
            for (idx, (_, nid, title, tint)) in live.iter().enumerate() {
                let pos = positions[idx];
                let (_, bar, _) = tint_colors(*tint, dark);
                let hit = Rect::from_center_size(pos, vec2(36.0, 36.0));
                let resp = ui.interact(hit, Id::new(("ng_node", *nid)), Sense::click_and_drag());
                if resp.dragged() {
                    let new_off = (pos + resp.drag_delta()) - rect.center();
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(Id::new(("ng_off", *nid)), new_off));
                }
                let r = if resp.hovered() { 14.0 } else { 11.0 };
                p.circle_filled(pos, r + 5.0, bar.gamma_multiply(0.18));
                p.circle_filled(pos, r, bar);
                p.circle_stroke(pos, r, Stroke::new(1.5_f32, Color32::WHITE));
                p.text(
                    pos + vec2(0.0, r + 8.0),
                    Align2::CENTER_TOP,
                    title,
                    FontId::new(12.0, semibold_family()),
                    text_primary(),
                );
                if resp.clicked() {
                    jump = Some(*nid);
                }
            }
        });

    if let Some(nid) = jump {
        ks.active_note_id = Some(nid);
        ks.active_section = KnowledgeSection::Notes;
    }
}

// =================================================================================================
// 10. TRASH, QUICK FIND (`Ctrl+K`), TEMPLATES GALLERY & EVENT EDITOR MODALS
// =================================================================================================

fn show_notion_trash_view(ui: &mut Ui, ks: &mut KnowledgeSpace, width: f32) {
    let mut restore_id: Option<Uuid> = None;
    let mut purge_id: Option<Uuid> = None;
    let mut empty_all = false;

    Frame::new()
        .inner_margin(Margin::symmetric(32, 24))
        .show(ui, |ui| {
            ui.set_width((width - 64.0).max(320.0));
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Trash")
                        .size(22.0)
                        .family(semibold_family())
                        .color(text_primary()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button(RichText::new("Empty Trash").color(status_danger()))
                        .clicked()
                    {
                        empty_all = true;
                    }
                });
            });
            ui.add_space(12.0);
            let trashed: Vec<(Uuid, String, String)> = ks
                .notes
                .iter()
                .filter(|n| n.trashed)
                .map(|n| (n.id, n.icon.clone(), n.title.clone()))
                .collect();
            if trashed.is_empty() {
                nsm::empty_state(
                    ui,
                    IconKind::Trash,
                    "Trash is empty",
                    "Pages moved to Trash stay here until you restore or permanently delete them.",
                    None,
                );
            } else {
                for (tid, ticon, ttitle) in trashed {
                    nsm::card(ui, None, None, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{ticon}  {ttitle}"))
                                    .size(13.5)
                                    .family(semibold_family())
                                    .color(text_primary()),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if nsm::button(
                                    ui,
                                    ("ntr_del", tid),
                                    Some(IconKind::Trash),
                                    "Delete",
                                    ButtonVariant::Danger,
                                    28.0,
                                )
                                .clicked()
                                {
                                    purge_id = Some(tid);
                                }
                                if nsm::button(
                                    ui,
                                    ("ntr_rst", tid),
                                    None,
                                    "Restore",
                                    ButtonVariant::Secondary,
                                    28.0,
                                )
                                .clicked()
                                {
                                    restore_id = Some(tid);
                                }
                            });
                        });
                    });
                    ui.add_space(6.0);
                }
            }
        });

    if let Some(rid) = restore_id {
        if let Some(n) = ks.notes.iter_mut().find(|n| n.id == rid) {
            n.trashed = false;
        }
        ks.active_note_id = Some(rid);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.dirty = true;
    }
    if let Some(pid) = purge_id {
        ks.notes.retain(|n| n.id != pid);
        ks.dirty = true;
    }
    if empty_all {
        ks.notes.retain(|n| !n.trashed);
        ks.dirty = true;
    }
}

fn show_notion_quick_find_modal(ctx: &egui::Context, ks: &mut KnowledgeSpace) {
    if !ks.quick_find_open {
        return;
    }
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut pick_page: Option<Uuid> = None;
    let mut pick_db: Option<Uuid> = None;

    let modal =
        super::surfaces::nsm_modal_raw(ctx, Id::new("notion_quick_find_modal"), 100, 36, |ui| {
            super::surfaces::frame(
                ui,
                16,
                super::surfaces::Elevation::Sheet,
                Margin::same(16),
                |ui| {
                    ui.set_width(500.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Search NoteTypeSys Workspace")
                                .size(14.0)
                                .family(semibold_family())
                                .color(text_primary()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if super::nsm::close_button(ui, "nqf_close", "Close (Esc)").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    let qf_w = ui.available_width();
                    let te = nsm::input_group(
                        ui,
                        "nqf_input",
                        IconKind::Search,
                        &mut ks.search_query,
                        "Search pages, blocks, and databases…",
                        qf_w,
                    );
                    te.request_focus();
                    ui.add_space(8.0);
                    let q = ks.search_query.trim().to_ascii_lowercase();
                    let mut hit_count = 0usize;
                    ScrollArea::vertical()
                        .id_salt("nqf_scroll")
                        .max_height(300.0)
                        .show(ui, |ui| {
                            let row_w = ui.available_width();
                            nsm::divider(ui, Some("PAGES"));
                            ui.add_space(4.0);
                            for note in ks.notes.iter().filter(|n| !n.trashed) {
                                if !q.is_empty()
                                    && !note.title.to_ascii_lowercase().contains(&q)
                                    && !note.body.to_ascii_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                hit_count += 1;
                                let g = if note.icon.is_empty() {
                                    "◇"
                                } else {
                                    note.icon.as_str()
                                };
                                if sidebar_row(
                                    ui,
                                    row_w,
                                    Some(g),
                                    None,
                                    &note.title,
                                    false,
                                    0.0,
                                    None,
                                )
                                .clicked()
                                {
                                    pick_page = Some(note.id);
                                }
                            }
                            ui.add_space(8.0);
                            nsm::divider(ui, Some("DATABASES"));
                            ui.add_space(4.0);
                            for db in &ks.bases {
                                if !q.is_empty() && !db.name.to_ascii_lowercase().contains(&q) {
                                    continue;
                                }
                                hit_count += 1;
                                if sidebar_row(
                                    ui,
                                    row_w,
                                    None,
                                    Some(IconKind::DatabaseGrid),
                                    &db.name,
                                    false,
                                    0.0,
                                    Some(&format!("{}", db.rows.len())),
                                )
                                .clicked()
                                {
                                    pick_db = Some(db.id);
                                }
                            }
                            if hit_count == 0 {
                                nsm::empty_state(
                                    ui,
                                    IconKind::Search,
                                    "No matches",
                                    "Try a different keyword or create a new page.",
                                    None,
                                );
                            }
                        });
                    nsm::command_palette_footer(ui, hit_count);
                },
            );
        });

    if modal.should_close() || close {
        ks.quick_find_open = false;
    }
    if let Some(pid) = pick_page {
        ks.active_note_id = Some(pid);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.quick_find_open = false;
        ks.side_peek_note_id = None;
        ks.record_recent_note(pid);
    }
    if let Some(did) = pick_db {
        ks.active_base_id = Some(did);
        ks.active_section = KnowledgeSection::Bases;
        ks.trash_open = false;
        ks.quick_find_open = false;
    }
}

fn show_notion_templates_modal(ctx: &egui::Context, ks: &mut KnowledgeSpace) {
    if !ks.templates_open {
        return;
    }
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
    let mut chosen: Option<NotionTemplate> = None;

    let modal =
        super::surfaces::nsm_modal_raw(ctx, Id::new("notion_templates_modal"), 100, 36, |ui| {
            super::surfaces::frame(
                ui,
                16,
                super::surfaces::Elevation::Sheet,
                Margin::same(16),
                |ui| {
                    ui.set_width(584.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Templates")
                                .font(nsm::role_font(TypeRole::Headline))
                                .color(text_primary()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if nsm::close_button(ui, "ntpl_close", "Close").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
                        for tpl in NotionTemplate::ALL {
                            let (r, resp) =
                                ui.allocate_exact_size(vec2(186.0, 136.0), Sense::click());
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let hov = super::motion::hover_fade(
                                ui.ctx(),
                                resp.id.with("tpl_h"),
                                resp.hovered(),
                            );
                            let bcol = if hov > 0.1 {
                                accent_color().gamma_multiply(0.4 + 0.5 * hov)
                            } else {
                                border_subtle()
                            };
                            ui.painter().rect(
                                r,
                                CornerRadius::same(12),
                                card_fill(),
                                Stroke::new(1.0_f32, bcol),
                                StrokeKind::Inside,
                            );
                            let cr = Rect::from_min_size(r.min, vec2(r.width(), 44.0));
                            if tpl.cover() != NotionCover::None {
                                paint_cover_banner(
                                    ui.painter(),
                                    cr,
                                    tpl.cover(),
                                    CornerRadius {
                                        nw: 12,
                                        ne: 12,
                                        sw: 0,
                                        se: 0,
                                    },
                                );
                            } else {
                                ui.painter().rect_filled(
                                    cr,
                                    CornerRadius {
                                        nw: 12,
                                        ne: 12,
                                        sw: 0,
                                        se: 0,
                                    },
                                    fill_soft(),
                                );
                            }
                            let title_clip = Rect::from_min_max(
                                pos2(r.left() + 12.0, cr.bottom() + 6.0),
                                pos2(r.right() - 12.0, cr.bottom() + 28.0),
                            );
                            ui.painter().with_clip_rect(title_clip).text(
                                pos2(r.left() + 12.0, cr.bottom() + 17.0),
                                Align2::LEFT_CENTER,
                                format!("{}  {}", tpl.icon(), tpl.label()),
                                FontId::new(12.5, semibold_family()),
                                text_primary(),
                            );
                            let sub_r = Rect::from_min_max(
                                pos2(r.left() + 12.0, cr.bottom() + 30.0),
                                pos2(r.right() - 12.0, r.bottom() - 8.0),
                            );
                            let galley = ui.painter().fonts(|f| {
                                f.layout(
                                    tpl.subtitle().to_owned(),
                                    FontId::proportional(11.0),
                                    text_muted(),
                                    sub_r.width().max(40.0),
                                )
                            });
                            ui.painter().with_clip_rect(sub_r).galley(
                                sub_r.left_top(),
                                galley,
                                text_muted(),
                            );
                            if resp.clicked() {
                                chosen = Some(tpl);
                            }
                        }
                    });
                },
            );
        });

    if modal.should_close() || close {
        ks.templates_open = false;
    }
    if let Some(tpl) = chosen {
        let p = KnowledgeNote::from_notion_template(tpl);
        let id = p.id;
        ks.notes.push(p);
        ks.active_note_id = Some(id);
        ks.active_section = KnowledgeSection::Notes;
        ks.trash_open = false;
        ks.templates_open = false;
        ks.side_peek_note_id = None;
        ks.record_recent_note(id);
        ks.dirty = true;
    }
}

#[derive(Clone)]
struct EventDraft {
    editing_id: Option<Uuid>,
    title: String,
    date: String,
    all_day: bool,
    start_hour: u16,
    end_hour: u16,
    category_id: Uuid,
}

fn event_modal_id() -> Id {
    Id::new("notion_event_editor_draft")
}

fn open_event_editor(
    ctx: &egui::Context,
    ks: &KnowledgeSpace,
    existing: Option<&KnowledgeEvent>,
    default_date: NaiveDate,
    default_hour: u16,
) {
    let default_cat = ks
        .categories
        .first()
        .map(|c| c.id)
        .unwrap_or_else(Uuid::new_v4);
    let draft = if let Some(ev) = existing {
        EventDraft {
            editing_id: Some(ev.id),
            title: ev.title.clone(),
            date: ev.date.clone(),
            all_day: ev.all_day,
            start_hour: (ev.start_min / 60).min(23),
            end_hour: (ev.end_min / 60).clamp(1, 24),
            category_id: ev.category_id,
        }
    } else {
        EventDraft {
            editing_id: None,
            title: String::new(),
            date: default_date.format("%Y-%m-%d").to_string(),
            all_day: false,
            start_hour: default_hour.min(22),
            end_hour: (default_hour + 1).clamp(1, 23),
            category_id: default_cat,
        }
    };
    ctx.data_mut(|d| d.insert_temp(event_modal_id(), draft));
}

fn show_event_editor_modal(ctx: &egui::Context, ks: &mut KnowledgeSpace) {
    let Some(mut draft) = ctx.data(|d| d.get_temp::<EventDraft>(event_modal_id())) else {
        return;
    };
    let mut close = false;
    let mut save = false;
    let mut delete = false;

    let modal =
        super::surfaces::nsm_modal_raw(ctx, event_modal_id().with("sheet"), 100, 36, |ui| {
            super::surfaces::frame(
                ui,
                16,
                super::surfaces::Elevation::Sheet,
                Margin::same(16),
                |ui| {
                    ui.set_width(400.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(if draft.editing_id.is_some() {
                                "Edit Event"
                            } else {
                                "New Calendar Event"
                            })
                            .font(nsm::role_font(TypeRole::Headline))
                            .color(text_primary()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if nsm::close_button(ui, "nev_x", "Close").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    let _ = nsm::input_group(
                        ui,
                        "nev_title_g",
                        IconKind::Calendar,
                        &mut draft.title,
                        "Event title…",
                        400.0,
                    );
                    ui.add_space(8.0);
                    let _ = nsm::date_field(ui, Id::new("nev_date_f"), "Date", &mut draft.date);
                    ui.add_space(6.0);
                    let _ = nsm::checkbox(ui, "nev_allday", &mut draft.all_day, "All day event");
                    if !draft.all_day {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Start:").size(12.0).color(text_secondary()));
                            ui.add(
                                egui::DragValue::new(&mut draft.start_hour)
                                    .range(0..=23)
                                    .suffix(":00"),
                            );
                            ui.add_space(10.0);
                            ui.label(RichText::new("End:").size(12.0).color(text_secondary()));
                            ui.add(
                                egui::DragValue::new(&mut draft.end_hour)
                                    .range(1..=24)
                                    .suffix(":00"),
                            );
                        });
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if draft.editing_id.is_some()
                            && nsm::button(
                                ui,
                                "nev_del",
                                Some(IconKind::Trash),
                                "Delete",
                                ButtonVariant::Danger,
                                28.0,
                            )
                            .clicked()
                        {
                            delete = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if nsm::button(
                                ui,
                                "nev_save",
                                Some(IconKind::Check),
                                "Save",
                                ButtonVariant::Primary,
                                28.0,
                            )
                            .clicked()
                            {
                                save = true;
                            }
                            if nsm::button(
                                ui,
                                "nev_cancel",
                                None,
                                "Cancel",
                                ButtonVariant::Ghost,
                                28.0,
                            )
                            .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                },
            );
        });

    if delete {
        if let Some(id) = draft.editing_id {
            ks.events.retain(|e| e.id != id);
            ks.dirty = true;
        }
        ctx.data_mut(|d| d.remove::<EventDraft>(event_modal_id()));
    } else if save {
        let title = if draft.title.trim().is_empty() {
            "Untitled Event".into()
        } else {
            draft.title.trim().to_owned()
        };
        let start_min = draft.start_hour.min(23) * 60;
        let end_min = draft.end_hour.max(draft.start_hour + 1).min(24) * 60;
        if let Some(id) = draft.editing_id
            && let Some(ev) = ks.events.iter_mut().find(|e| e.id == id)
        {
            ev.title = title;
            ev.date = draft.date;
            ev.all_day = draft.all_day;
            ev.start_min = start_min;
            ev.end_min = end_min;
        } else {
            ks.events.push(KnowledgeEvent {
                id: Uuid::new_v4(),
                title,
                date: draft.date,
                all_day: draft.all_day,
                start_min,
                end_min,
                category_id: draft.category_id,
                notes: String::new(),
                linked_note_id: None,
            });
        }
        ks.dirty = true;
        ctx.data_mut(|d| d.remove::<EventDraft>(event_modal_id()));
    } else if close || modal.should_close() {
        ctx.data_mut(|d| d.remove::<EventDraft>(event_modal_id()));
    } else {
        ctx.data_mut(|d| d.insert_temp(event_modal_id(), draft));
    }
}

// =================================================================================================
// 11. PUBLIC EXTERNAL HOOKS (Typing tracker, Command Palette Calendar `.ics` & Right Drawer)
// =================================================================================================

/// Track recent text input events so background layout/connector work yields while typing.
pub(crate) fn track_typing(ctx: &egui::Context) -> bool {
    const TYPING_HOT_WINDOW: std::time::Duration = std::time::Duration::from_millis(150);
    let id = Id::new("notesys_last_typing");
    let (now, typed) = ctx.input(|input| {
        let typed = input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Text(_)
                    | egui::Event::Paste(_)
                    | egui::Event::Ime(_)
                    | egui::Event::Key {
                        key: Key::Backspace | Key::Delete | Key::Enter,
                        pressed: true,
                        ..
                    }
            )
        });
        (input.time, typed)
    });
    if typed {
        ctx.data_mut(|data| data.insert_temp(id, now));
        ctx.request_repaint_after(TYPING_HOT_WINDOW);
    }
    ctx.data(|data| data.get_temp::<f64>(id))
        .is_some_and(|last| now - last < TYPING_HOT_WINDOW.as_secs_f64())
}

pub(crate) fn open_new_event_dialog(ctx: &egui::Context, ks: &KnowledgeSpace) {
    open_event_editor(ctx, ks, None, Local::now().date_naive(), 10);
}

pub(crate) fn export_ics_via_dialog(ks: &KnowledgeSpace) {
    if let Some(dest) = rfd::FileDialog::new()
        .set_file_name("knowledge-calendar.ics")
        .add_filter("iCalendar", &["ics"])
        .save_file()
    {
        let ics = ks.export_calendar_ics();
        crate::engine::job_pool::JobPool::global().spawn_background(move || {
            if let Err(e) = std::fs::write(&dest, ics) {
                crate::logging::emit(
                    crate::logging::LogLevel::Warn,
                    "knowledge",
                    format_args!("export_ics write failed: {e}"),
                );
            }
        });
    }
}

pub(crate) fn import_ics_via_dialog(ks: &mut KnowledgeSpace) -> usize {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("iCalendar", &["ics"])
        .pick_file()
    else {
        return 0;
    };
    match std::fs::read_to_string(&path) {
        Ok(raw) => ks.import_calendar_ics(&raw),
        Err(e) => {
            crate::logging::emit(
                crate::logging::LogLevel::Warn,
                "knowledge",
                format_args!("import_ics read failed: {e}"),
            );
            ks.import_status = Some(format!("Could not read .ics file: {e}"));
            0
        }
    }
}

#[derive(Default)]
struct IcsLinkModalState {
    open: bool,
    url: String,
    fetching: bool,
    error: Option<String>,
    rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
}

thread_local! {
    static ICS_LINK_MODAL: std::cell::RefCell<IcsLinkModalState> = std::cell::RefCell::new(IcsLinkModalState::default());
}

fn show_ics_link_modal(ctx: &egui::Context, ks: &mut KnowledgeSpace) {
    let mut is_open = false;
    let mut finished: Option<Result<String, String>> = None;
    ICS_LINK_MODAL.with(|m| {
        let mut st = m.borrow_mut();
        if !st.open {
            return;
        }
        is_open = true;
        if let Some(rx) = &st.rx {
            match rx.try_recv() {
                Ok(res) => {
                    finished = Some(res);
                    st.rx = None;
                    st.fetching = false;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    finished = Some(Err("Calendar link fetch was cancelled.".to_owned()));
                    st.rx = None;
                    st.fetching = false;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(res) = finished.take() {
            match res {
                Ok(raw) => {
                    let n = ks.import_calendar_ics(&raw);
                    ks.dirty = true;
                    ks.import_status = Some(if n > 0 {
                        format!("Imported {n} event(s) from calendar link.")
                    } else {
                        "No new events found in calendar link.".to_owned()
                    });
                    st.open = false;
                    is_open = false;
                }
                Err(err) => {
                    st.error = Some(err);
                }
            }
        }
    });
    if !is_open {
        return;
    }

    let mut close_now = false;
    let mut start_fetch = false;
    egui::Window::new("Import Calendar (.ics) Link")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .fixed_size(Vec2::new(420.0, 150.0))
        .show(ctx, |ui| {
            ICS_LINK_MODAL.with(|m| {
                let mut st = m.borrow_mut();
                ui.label(
                    RichText::new("Paste an https:// or webcal:// iCalendar (.ics) URL:")
                        .size(12.5)
                        .color(text_secondary()),
                );
                ui.add_space(6.0);
                let fetching = st.fetching;
                let te = egui::TextEdit::singleline(&mut st.url)
                    .hint_text("https://example.com/calendar.ics")
                    .desired_width(f32::INFINITY);
                let resp = ui.add_enabled(!fetching, te);
                if resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                    && !st.fetching
                {
                    start_fetch = true;
                }
                if let Some(err) = &st.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).size(11.5).color(ACCENT_DANGER));
                }
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if st.fetching {
                        ui.spinner();
                        ui.label(RichText::new("Fetching...").size(12.0).color(text_muted()));
                    } else if nsm::button(
                        ui,
                        "ics_link_go",
                        None,
                        "Import",
                        ButtonVariant::Primary,
                        28.0,
                    )
                    .clicked()
                    {
                        start_fetch = true;
                    }
                    if nsm::button(
                        ui,
                        "ics_link_cancel",
                        None,
                        "Cancel",
                        ButtonVariant::Ghost,
                        28.0,
                    )
                    .clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        close_now = true;
                    }
                });
                if st.fetching {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                }
            });
        });

    if close_now {
        ICS_LINK_MODAL.with(|m| {
            let mut st = m.borrow_mut();
            st.open = false;
            st.fetching = false;
            st.rx = None;
            st.error = None;
        });
    } else if start_fetch {
        ICS_LINK_MODAL.with(|m| {
            let mut st = m.borrow_mut();
            let raw = st.url.trim();
            let norm = if let Some(rest) = raw.strip_prefix("webcal://") {
                format!("https://{rest}")
            } else if let Some(rest) = raw.strip_prefix("webcals://") {
                format!("https://{rest}")
            } else {
                raw.to_owned()
            };
            if !(norm.starts_with("https://") || norm.starts_with("http://")) {
                st.error = Some("URL must start with https://, http://, or webcal://".to_owned());
                return;
            }
            st.fetching = true;
            st.error = None;
            let (tx, rx) = std::sync::mpsc::channel();
            st.rx = Some(rx);
            crate::engine::job_pool::JobPool::global().spawn_background(move || {
                let client = crate::cloud::http::default_client();
                let res = client
                    .send(&crate::cloud::http::HttpRequest::get(norm))
                    .and_then(|r| r.checked())
                    .map(|r| r.text())
                    .map_err(|e| {
                        let s = e.to_string();
                        let truncated: String = s.chars().take(140).collect();
                        format!("Fetch failed: {truncated}")
                    });
                let _ = tx.send(res);
            });
        });
    }
}

pub(crate) fn show_launcher_drawer(ui: &mut Ui, app: &mut NoteSysApp) {
    ui.label(
        RichText::new("Knowledge (Notion)")
            .size(15.0)
            .family(semibold_family())
            .color(text_primary()),
    );
    ui.label(
        RichText::new("100% Notion-parity workspace: 20 block types, cross-page Synced Blocks, 8-view Databases with Side Peek, Calendar, Comments & History.")
            .size(12.0)
            .color(text_muted()),
    );
    ui.add_space(10.0);
    for (sec, icon, label) in [
        (KnowledgeSection::Notes, IconKind::Page, "Open Notion Pages"),
        (
            KnowledgeSection::Today,
            IconKind::Home,
            "Open Workspace Home",
        ),
        (
            KnowledgeSection::Bases,
            IconKind::DatabaseGrid,
            "Open 8-View Databases",
        ),
        (
            KnowledgeSection::Calendar,
            IconKind::Calendar,
            "Open Notion Calendar",
        ),
        (
            KnowledgeSection::Tiles,
            IconKind::Grid,
            "Open Visual Tile Boards",
        ),
        (
            KnowledgeSection::Canvas,
            IconKind::InfiniteCanvas,
            "Open Spatial Canvas",
        ),
        (
            KnowledgeSection::Graph,
            IconKind::Connector,
            "Open Knowledge Graph",
        ),
    ] {
        if super::nsm::button(
            ui,
            ("ks_drawer", label),
            Some(icon),
            label,
            super::nsm::ButtonVariant::Secondary,
            32.0,
        )
        .clicked()
        {
            app.knowledge_space.active_section = sec;
            app.knowledge_space.trash_open = false;
            app.screen = super::state::AppScreen::Library;
            app.library_ui.section = super::state::LibrarySection::Knowledge;
            app.split_ui.right_drawer = super::state::RightDrawer::None;
        }
        ui.add_space(4.0);
    }
}
