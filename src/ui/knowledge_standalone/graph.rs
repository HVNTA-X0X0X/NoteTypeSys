//! The graph of all links.

use super::*;
use crate::ui::spoken::Tip as _;

pub(super) fn show_knowledge_graph_view(
    ui: &mut Ui,
    ks: &mut KnowledgeSpace,
    dark: bool,
    width: f32,
) {
    struct GNode {
        key: u64,
        note_id: Option<Uuid>,
        label: String,
        tint: CategoryTint,
        is_tag: bool,
        degree: usize,
    }

    let sim_id = Id::unique("obsidian_graph_sim_v2");
    let mut sim = ui
        .ctx()
        .data(|d| d.get_temp::<GraphSimState>(sim_id))
        .unwrap_or_default();

    let mut nodes: Vec<GNode> = Vec::with_capacity(ks.notes.len() + 16);
    let mut title_to_idx: rustc_hash::FxHashMap<String, usize> =
        rustc_hash::FxHashMap::with_capacity_and_hasher(ks.notes.len(), Default::default());
    let mut id_to_idx: rustc_hash::FxHashMap<Uuid, usize> =
        rustc_hash::FxHashMap::with_capacity_and_hasher(ks.notes.len(), Default::default());
    let mut orig_note_indices: Vec<usize> = Vec::with_capacity(ks.notes.len());

    for (orig_i, note) in ks.notes.iter().enumerate() {
        if note.trashed {
            continue;
        }
        let idx = nodes.len();
        title_to_idx.insert(note.title.to_ascii_lowercase(), idx);
        id_to_idx.insert(note.id, idx);
        orig_note_indices.push(orig_i);
        nodes.push(GNode {
            key: note_node_key(note.id),
            note_id: Some(note.id),
            label: note.title.clone(),
            tint: note.tint,
            is_tag: false,
            degree: 0,
        });
    }

    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut seen_edges: rustc_hash::FxHashSet<(usize, usize)> = rustc_hash::FxHashSet::default();
    let mut push_edge = |a: usize, b: usize| {
        if a != b && seen_edges.insert((a, b)) {
            edges.push((a, b));
        }
    };
    let mut tag_to_idx: rustc_hash::FxHashMap<String, usize> = rustc_hash::FxHashMap::default();
    let note_count = nodes.len();

    for (pos_a, &orig_i) in orig_note_indices.iter().enumerate() {
        let note = &ks.notes[orig_i];
        // 1. [[wikilinks]] in body
        for wl in note.wikilinks() {
            if let Some(&pos_b) = title_to_idx.get(&wl.to_ascii_lowercase()) {
                push_edge(pos_a, pos_b);
            }
        }
        // 2. Notion PageLink blocks & parent hierarchy links
        for blk in &note.blocks {
            if blk.kind == NotionBlockKind::PageLink
                && let Some(tid) = blk.target_id
                && let Some(&pos_b) = id_to_idx.get(&tid)
            {
                push_edge(pos_a, pos_b);
            }
        }
        if let Some(pid) = note.parent_id
            && let Some(&pos_p) = id_to_idx.get(&pid)
        {
            push_edge(pos_p, pos_a);
        }
        // 3. Optional #tag cluster nodes
        if sim.show_tags {
            for tag in &note.tags {
                let clean = tag.trim().trim_start_matches('#');
                if clean.is_empty() {
                    continue;
                }
                let t_idx = *tag_to_idx
                    .entry(clean.to_ascii_lowercase())
                    .or_insert_with(|| {
                        let ti = nodes.len();
                        nodes.push(GNode {
                            key: tag_node_key(clean),
                            note_id: None,
                            label: format!("#{clean}"),
                            tint: CategoryTint::Lavender,
                            is_tag: true,
                            degree: 0,
                        });
                        ti
                    });
                push_edge(pos_a, t_idx);
            }
        }
    }

    for &(a, b) in &edges {
        nodes[a].degree += 1;
        nodes[b].degree += 1;
    }
    // Real PageRank centrality via pure-Rust CSR graph kernel so hub notes stand out organically
    let pr_scores = if nodes.len() > 1 && !edges.is_empty() {
        crate::engine::memory_graph::CsrKnowledgeGraph::from_edges(nodes.len(), &edges, true)
            .pagerank(14)
    } else {
        vec![0.0_f32; nodes.len()]
    };
    let pr_max = pr_scores.iter().copied().fold(0.0_f32, f32::max).max(1e-5);

    let mut visible = vec![true; nodes.len()];
    if !sim.show_orphans {
        for (i, n) in nodes.iter().enumerate() {
            if n.degree == 0 {
                visible[i] = false;
            }
        }
    }
    if sim.local_only
        && let Some(active_id) = ks.active_note_id
        && let Some(&center_i) = id_to_idx.get(&active_id)
    {
        let mut keep = vec![false; nodes.len()];
        keep[center_i] = true;
        for &(a, b) in &edges {
            if a == center_i {
                keep[b] = true;
            } else if b == center_i {
                keep[a] = true;
            }
        }
        let hop1 = keep.clone();
        for &(a, b) in &edges {
            if hop1[a] {
                keep[b] = true;
            }
            if hop1[b] {
                keep[a] = true;
            }
        }
        for i in 0..nodes.len() {
            visible[i] &= keep[i];
        }
    }

    let mut added_new = false;
    for (i, node) in nodes.iter().enumerate() {
        if let std::collections::hash_map::Entry::Vacant(e) = sim.pos.entry(node.key) {
            if let Some(nid) = node.note_id
                && let Some(&saved) = ks.graph_node_positions.get(&nid.to_string())
            {
                e.insert(vec2(saved[0], saved[1]));
            } else {
                let angle = i as f32 * 2.399_963_1;
                let dist = 36.0 + (i as f32).sqrt() * 44.0;
                e.insert(vec2(angle.cos() * dist, angle.sin() * dist));
                added_new = true;
            }
            sim.vel.insert(node.key, Vec2::ZERO);
        }
    }

    let vis_indices: Vec<usize> = (0..nodes.len()).filter(|&i| visible[i]).collect();
    if added_new {
        sim.settled = false;
    }
    if (!sim.settled || sim.dragging_node.is_some()) && vis_indices.len() > 1 {
        let mut slot = vec![usize::MAX; nodes.len()];
        for (at, &i) in vis_indices.iter().enumerate() {
            slot[i] = at;
        }
        let links: Vec<(usize, usize)> = edges
            .iter()
            .map(|&(a, b)| (slot[a], slot[b]))
            .filter(|&(a, b)| a != usize::MAX && b != usize::MAX)
            .collect();
        let read = |from: &rustc_hash::FxHashMap<u64, Vec2>| -> Vec<Vec2> {
            vis_indices
                .iter()
                .map(|&i| from.get(&nodes[i].key).copied().unwrap_or(Vec2::ZERO))
                .collect()
        };
        let mut pos = read(&sim.pos);
        let mut vel = read(&sim.vel);
        let held = sim
            .dragging_node
            .and_then(|k| vis_indices.iter().position(|&i| nodes[i].key == k));
        let forces = super::super::knowledge_graph::Forces {
            repel: sim.repel,
            link: sim.link_dist,
        };
        // A new graph is laid out before it is first shown, and so is any graph without motion.
        if added_new || super::super::motion::reduced(ui.ctx()) {
            super::super::knowledge_graph::settle(&mut pos, &mut vel, &links, forces);
            sim.settled = held.is_none();
            sim.fit_pending |= added_new;
        } else {
            let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.004, 0.025);
            let speed =
                super::super::knowledge_graph::step(&mut pos, &mut vel, &links, forces, held, dt);
            if held.is_none() && speed < 0.4 {
                sim.settled = true;
            } else {
                crate::perf::request_repaint_tier(crate::perf::RepaintTier::Continuous);
            }
        }
        for (at, &i) in vis_indices.iter().enumerate() {
            sim.pos.insert(nodes[i].key, pos[at]);
            sim.vel.insert(nodes[i].key, vel[at]);
        }
    }

    let mut jump: Option<Uuid> = None;
    let avail_h = ui.available_height().max(340.0);

    Frame::new().inner_margin(SCREEN_MARGIN).show(ui, |ui| {
        let inner_w = (width - 48.0).max(320.0);
        ui.set_width(inner_w);
        ui.horizontal(|ui| {
            ui.set_min_height(40.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new(crate::i18n::say("Graph"))
                    .size(SCREEN_TITLE)
                    .family(display_family())
                    .color(text_primary()),
            );
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    crate::ui::count_of(note_count, "note"),
                    crate::ui::count_of(edges.len(), "link")
                ))
                .size(11.5)
                .color(text_muted()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if nsm::button(
                    ui,
                    "og_ctrl_tog",
                    Some(IconKind::Filter),
                    if sim.controls_open {
                        crate::i18n::say("Hide Controls")
                    } else {
                        crate::i18n::say("Controls")
                    },
                    if sim.controls_open {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    },
                    28.0,
                )
                .clicked()
                {
                    sim.controls_open = !sim.controls_open;
                }
                if nsm::button(
                    ui,
                    "og_fit",
                    None,
                    crate::i18n::say("Fit"),
                    ButtonVariant::Ghost,
                    28.0,
                )
                .tip("Show every note")
                .clicked()
                {
                    sim.fit_pending = true;
                }
                if nsm::button(
                    ui,
                    "og_reheat",
                    None,
                    crate::i18n::say("Re-layout"),
                    ButtonVariant::Ghost,
                    28.0,
                )
                .tip("Arrange the notes again")
                .clicked()
                {
                    sim.settled = false;
                    for (i, node) in nodes.iter().enumerate() {
                        let angle = i as f32 * 2.399_963_1;
                        let dist = 42.0 + (i as f32).sqrt() * 48.0;
                        sim.pos
                            .insert(node.key, vec2(angle.cos() * dist, angle.sin() * dist));
                        sim.vel.insert(node.key, Vec2::ZERO);
                    }
                }
                ui.allocate_ui(vec2(132.0, 28.0), |ui| {
                    let _ = nsm::button_group(
                        ui,
                        "og_scope_grp",
                        &mut sim.local_only,
                        &[
                            (false, crate::i18n::say("Global")),
                            (true, crate::i18n::say("Local")),
                        ],
                    );
                });
            });
        });
        ui.add_space(8.0);

        let canvas_h = (avail_h - 96.0).max(280.0);
        let (rect, bg_resp) =
            ui.allocate_exact_size(vec2(inner_w, canvas_h), Sense::click_and_drag());
        if std::mem::take(&mut sim.fit_pending) {
            (sim.pan, sim.zoom) = super::super::knowledge_graph::fit(
                vis_indices
                    .iter()
                    .filter_map(|&i| sim.pos.get(&nodes[i].key).copied()),
                rect.size(),
            );
        }
        let p = ui.painter().with_clip_rect(rect);
        let canvas_bg = if dark { bg_panel() } else { card_fill() };
        p.rect(
            rect,
            CornerRadius::same(12),
            canvas_bg,
            Stroke::new(1.0_f32, cal_hairline(dark)),
            StrokeKind::Inside,
        );

        let grid_step = (28.0 * sim.zoom).clamp(16.0, 56.0);
        let dot_col = if dark {
            Color32::from_white_alpha(12)
        } else {
            Color32::from_black_alpha(14)
        };
        let ox = (rect.center().x + sim.pan.x).rem_euclid(grid_step);
        let oy = (rect.center().y + sim.pan.y).rem_euclid(grid_step);
        let mut gx = rect.left() + ox;
        while gx < rect.right() {
            let mut gy = rect.top() + oy;
            while gy < rect.bottom() {
                p.circle_filled(pos2(gx, gy), 1.0, dot_col);
                gy += grid_step;
            }
            gx += grid_step;
        }

        let ctrl_rect_id = Id::unique("obsidian_graph_ctrl_rect");
        let ctrl_rect = if sim.controls_open {
            ui.ctx()
                .data(|d| d.get_temp::<Rect>(ctrl_rect_id))
                .unwrap_or_else(|| {
                    Rect::from_min_size(
                        pos2(rect.right() - 236.0, rect.top() + 12.0),
                        vec2(224.0, 290.0),
                    )
                })
        } else {
            Rect::NOTHING
        };
        let hover_pos = ui.input(|i| i.pointer.hover_pos());
        let over_controls = hover_pos.is_some_and(|hp| ctrl_rect.contains(hp));

        if let Some(hp) = hover_pos
            && rect.contains(hp)
            && !over_controls
        {
            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 0.5 {
                let old_z = sim.zoom;
                let new_z = (old_z * (1.0 + scroll_y * 0.0018)).clamp(0.35, 3.0);
                let rel = hp - rect.center() - sim.pan;
                sim.pan -= rel * (new_z / old_z - 1.0);
                sim.zoom = new_z;
            }
        }

        let world_to_screen = |w: Vec2| -> Pos2 { rect.center() + sim.pan + w * sim.zoom };
        let screen_to_world = |s: Pos2| -> Vec2 { (s - rect.center() - sim.pan) / sim.zoom };

        let mut hovered_idx: Option<usize> = None;
        let mut screen_pos = vec![Pos2::ZERO; nodes.len()];
        let mut radii = vec![8.0_f32; nodes.len()];

        for &i in &vis_indices {
            let sp = world_to_screen(sim.pos.get(&nodes[i].key).copied().unwrap_or(Vec2::ZERO));
            screen_pos[i] = sp;
            let pr_boost = (pr_scores.get(i).copied().unwrap_or(0.0) / pr_max) * 5.5;
            let base_r = if nodes[i].is_tag {
                6.5
            } else {
                (6.0 + (nodes[i].degree as f32).sqrt() * 2.0 + pr_boost).clamp(6.5, 19.0)
            };
            radii[i] = (base_r * sim.zoom.sqrt()).clamp(5.0, 22.0);
            if let Some(hp) = hover_pos
                && !over_controls
                && rect.contains(hp)
                && hp.distance(sp) <= (radii[i] + 7.0)
            {
                hovered_idx = Some(i);
            }
        }

        let (ptr_down, ptr_pressed, ptr_released, drag_delta) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.delta(),
            )
        });
        if ptr_pressed
            && !over_controls
            && let Some(hi) = hovered_idx
        {
            sim.dragging_node = Some(nodes[hi].key);
            sim.drag_moved = false;
            sim.settled = false;
        }
        if ptr_down {
            if let Some(dk) = sim.dragging_node {
                if drag_delta.length_sq() > 2.0 {
                    sim.drag_moved = true;
                }
                if let Some(hp) = hover_pos {
                    sim.pos.insert(dk, screen_to_world(hp));
                    sim.vel.insert(dk, Vec2::ZERO);
                    sim.settled = false;
                }
            } else if bg_resp.dragged() && !over_controls {
                sim.pan += drag_delta;
            }
        }
        if ptr_released
            && let Some(dk) = sim.dragging_node.take()
            && !sim.drag_moved
            && let Some(hi) = hovered_idx
            && nodes[hi].key == dk
            && let Some(nid) = nodes[hi].note_id
        {
            jump = Some(nid);
        }

        let needle = sim.search.trim().to_ascii_lowercase();
        let mut in_focus = vec![false; nodes.len()];
        if let Some(hi) = hovered_idx {
            in_focus[hi] = true;
            for &(a, b) in &edges {
                if a == hi {
                    in_focus[b] = true;
                } else if b == hi {
                    in_focus[a] = true;
                }
            }
        }

        let ac = accent_color();
        for &(a, b) in &edges {
            if !visible[a] || !visible[b] {
                continue;
            }
            let (pa, pb) = (screen_pos[a], screen_pos[b]);
            let highlighted = hovered_idx.is_some_and(|hi| a == hi || b == hi);
            let dimmed = hovered_idx.is_some() && !highlighted;
            let edge_col = if highlighted {
                ac.gamma_multiply(0.85)
            } else if dimmed {
                text_muted().gamma_multiply(0.14)
            } else {
                text_muted().gamma_multiply(if dark { 0.34 } else { 0.40 })
            };
            p.line_segment(
                [pa, pb],
                Stroke::new(if highlighted { 1.8 } else { 1.1 }, edge_col),
            );
            if sim.show_arrows {
                let dir = pb - pa;
                let len = dir.length();
                if len > radii[b] + 12.0 {
                    let u = dir / len;
                    let tip = pb - u * (radii[b] + 3.0);
                    let nrm = vec2(-u.y, u.x);
                    p.add(Shape::convex_polygon(
                        vec![tip, tip - u * 7.0 + nrm * 3.5, tip - u * 7.0 - nrm * 3.5],
                        edge_col,
                        Stroke::NONE,
                    ));
                }
            }
        }

        // The best linked notes are named first; a name that would cover another one is left out.
        let mut by_degree = vis_indices.clone();
        by_degree.sort_by_key(|&i| {
            let chosen = hovered_idx == Some(i)
                || (nodes[i].note_id.is_some() && nodes[i].note_id == ks.active_note_id);
            (!chosen, std::cmp::Reverse(nodes[i].degree))
        });
        let mut named: Vec<Rect> = Vec::with_capacity(by_degree.len());
        for &i in &by_degree {
            let node = &nodes[i];
            let (sp, r) = (screen_pos[i], radii[i]);
            let is_hov = hovered_idx == Some(i);
            let is_active = node.note_id.is_some() && node.note_id == ks.active_note_id;
            let search_hit = !needle.is_empty() && nsm::contains_ascii_ci(&node.label, &needle);
            let dimmed =
                (hovered_idx.is_some() && !in_focus[i]) || (!needle.is_empty() && !search_hit);
            let alpha = if dimmed { 0.20 } else { 1.0 };
            let (_, bar, _) = tint_colors(node.tint, dark);
            let core_col = if is_hov || is_active || search_hit {
                ac
            } else {
                bar
            }
            .gamma_multiply(alpha);

            if is_hov || is_active || search_hit {
                p.circle_filled(sp, r + 6.0, ac.gamma_multiply(0.20 * alpha));
            }
            if node.is_tag {
                let d = r * 1.15;
                p.add(Shape::convex_polygon(
                    vec![
                        pos2(sp.x, sp.y - d),
                        pos2(sp.x + d, sp.y),
                        pos2(sp.x, sp.y + d),
                        pos2(sp.x - d, sp.y),
                    ],
                    core_col,
                    Stroke::new(1.0_f32, canvas_bg.gamma_multiply(alpha)),
                ));
            } else {
                p.circle_filled(sp, r, core_col);
                p.circle_stroke(sp, r, Stroke::new(1.2_f32, canvas_bg.gamma_multiply(alpha)));
            }

            if sim.show_labels
                && (sim.zoom >= 0.65 || is_hov || is_active || search_hit || node.degree >= 2)
            {
                let lbl_col = if is_hov || search_hit {
                    text_primary()
                } else {
                    text_secondary().gamma_multiply(alpha)
                };
                let font = FontId::new(
                    if is_hov { 12.0 } else { 11.0 },
                    if is_hov || is_active {
                        semibold_family()
                    } else {
                        FontFamily::Proportional
                    },
                );
                let words = p.layout_no_wrap(node.label.clone(), font, lbl_col);
                let place =
                    Align2::CENTER_TOP.anchor_size(pos2(sp.x, sp.y + r + 5.0), words.size());
                if is_hov || named.iter().all(|n| !n.intersects(place)) {
                    named.push(place);
                    p.galley(place.min, words, lbl_col);
                }
            }
        }

        if vis_indices.is_empty() {
            let text = crate::i18n::say(
                "Type [[ in a page to link another one. Every link becomes a line here.",
            );
            super::super::empty::show_in(
                ui,
                rect,
                IconKind::GraphNetwork,
                crate::i18n::say("Your graph grows with links"),
                text,
                None,
            );
        }

        if sim.controls_open {
            let ctrl_w = 224.0_f32;
            let ctrl_area = egui::Area::new(Id::unique("obsidian_graph_controls_panel"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos2(rect.right() - ctrl_w - 12.0, rect.top() + 12.0))
                .show(ui.ctx(), |ui| {
                    surfaces::frame(ui, 12, Elevation::Popover, Margin::same(12), |ui| {
                        ui.set_width(ctrl_w - 24.0);
                        ui.label(
                            RichText::new(crate::i18n::say("Graph filters & forces"))
                                .size(10.0)
                                .family(semibold_family())
                                .color(text_muted()),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            crate::ui::theme::line_edit(&mut sim.search)
                                .hint_text(crate::i18n::say("Filter notes…"))
                                .desired_width(ctrl_w - 24.0),
                        );
                        ui.add_space(6.0);
                        let _ = nsm::checkbox(
                            ui,
                            "og_orphans",
                            &mut sim.show_orphans,
                            crate::i18n::say("Show orphans"),
                        );
                        if nsm::checkbox(
                            ui,
                            "og_tags",
                            &mut sim.show_tags,
                            crate::i18n::say("Show #tag nodes"),
                        )
                        .changed()
                        {
                            sim.settled = false;
                        }
                        let _ = nsm::checkbox(
                            ui,
                            "og_arrows",
                            &mut sim.show_arrows,
                            crate::i18n::say("Directional arrows"),
                        );
                        let _ = nsm::checkbox(
                            ui,
                            "og_labels",
                            &mut sim.show_labels,
                            crate::i18n::say("Show labels"),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(crate::i18n::say("Repel force"))
                                .size(11.0)
                                .color(text_secondary()),
                        );
                        if ui
                            .add(
                                egui::Slider::new(&mut sim.repel, 2500.0..=22000.0)
                                    .show_value(false),
                            )
                            .changed()
                        {
                            sim.settled = false;
                        }
                        ui.label(
                            RichText::new(crate::i18n::say("Link distance"))
                                .size(11.0)
                                .color(text_secondary()),
                        );
                        if ui
                            .add(
                                egui::Slider::new(&mut sim.link_dist, 60.0..=220.0)
                                    .show_value(false),
                            )
                            .changed()
                        {
                            sim.settled = false;
                        }
                    });
                });
            ui.ctx()
                .data_mut(|d| d.insert_temp(ctrl_rect_id, ctrl_area.response.rect));
        }
    });

    if sim.settled && ui.input(|i| i.pointer.primary_released()) {
        let mut changed = false;
        for node in &nodes {
            if let Some(nid) = node.note_id
                && let Some(&pos) = sim.pos.get(&node.key)
            {
                let key = nid.to_string();
                let prev = ks.graph_node_positions.get(&key).copied();
                if prev.is_none_or(|p| (p[0] - pos.x).abs() > 1.5 || (p[1] - pos.y).abs() > 1.5) {
                    ks.graph_node_positions.insert(key, [pos.x, pos.y]);
                    changed = true;
                }
            }
        }
        if changed {
            ks.dirty = true;
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(sim_id, sim));
    if let Some(nid) = jump {
        ks.active_note_id = Some(nid);
        ks.active_section = KnowledgeSection::Notes;
    }
}

// =================================================================================================
// 10. TRASH, QUICK FIND (`Ctrl+K`), TEMPLATES GALLERY & EVENT EDITOR MODALS
// =================================================================================================
