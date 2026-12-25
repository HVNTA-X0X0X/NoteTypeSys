//! Native Pure-Rust Mermaid Diagram-as-Code Parser & Vector Layout Engine (Zero WebView/JS).
//!
//! Parses `flowchart TD/LR` (`A[Start] --> B{Check} -->|Yes| C((Done))`) and `sequenceDiagram`
//! (`Alice->>Bob: Request`) into clean layered node coordinates + edge paths, ready to render
//! natively on the canvas or bake into editable canvas [`VectorShape`]s & [`TextBox`]es.

use std::collections::BTreeMap;

use crate::model::ink::{RgbaColor, ShapeKind, TextBox, VectorShape};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MermaidNodeShape {
    Rect,
    Diamond,
    Circle,
    Stadium,
}

#[derive(Debug, Clone)]
pub struct MermaidNode {
    pub id: String,
    pub label: String,
    pub shape: MermaidNodeShape,
    pub x_mm: f32,
    pub y_mm: f32,
    pub w_mm: f32,
    pub h_mm: f32,
}

#[derive(Debug, Clone)]
pub struct MermaidEdge {
    pub from: usize,
    pub to: usize,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct MermaidDiagram {
    pub horizontal: bool,
    pub nodes: Vec<MermaidNode>,
    pub edges: Vec<MermaidEdge>,
}

/// Parse Mermaid `flowchart` / `graph` / `sequenceDiagram` syntax and compute deterministic layout.
pub fn parse_and_layout_mermaid(src: &str) -> MermaidDiagram {
    let mut horizontal = false;
    let mut node_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut nodes: Vec<MermaidNode> = Vec::new();
    let mut edges: Vec<MermaidEdge> = Vec::new();

    let mut intern = |raw: &str, nodes: &mut Vec<MermaidNode>| -> usize {
        let (id, label, shape) = parse_node_token(raw.trim());
        if let Some(&idx) = node_idx.get(&id) {
            if !label.is_empty() && nodes[idx].label == nodes[idx].id {
                nodes[idx].label = label;
                nodes[idx].shape = shape;
            }
            idx
        } else {
            let idx = nodes.len();
            node_idx.insert(id.clone(), idx);
            nodes.push(MermaidNode {
                id: id.clone(),
                label: if label.is_empty() { id } else { label },
                shape,
                x_mm: 0.0,
                y_mm: 0.0,
                w_mm: 36.0,
                h_mm: 14.0,
            });
            idx
        }
    };

    for raw_line in src.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let low = line.to_ascii_lowercase();
        if low.starts_with("flowchart ") || low.starts_with("graph ") {
            horizontal = low.contains(" lr") || low.contains(" rl");
            continue;
        }
        if low.starts_with("sequencediagram") || low.starts_with("statediagram") {
            continue;
        }
        // Sequence syntax: `Alice->>Bob: Message`
        if let Some((pair, msg)) = line.split_once(':')
            && (pair.contains("->>") || pair.contains("-->"))
        {
            let sep = if pair.contains("->>") { "->>" } else { "-->" };
            if let Some((a, b)) = pair.split_once(sep) {
                let fi = intern(a, &mut nodes);
                let ti = intern(b, &mut nodes);
                edges.push(MermaidEdge {
                    from: fi,
                    to: ti,
                    label: msg.trim().to_owned(),
                });
                continue;
            }
        }
        // Flowchart edge syntax: `A -->|label| B` or `A --> B`
        if let Some((lhs, rhs_all)) = line.split_once("-->").or_else(|| line.split_once("->")) {
            let (edge_lbl, rhs) = if let Some(rest) = rhs_all.trim_start().strip_prefix('|')
                && let Some((lbl, after)) = rest.split_once('|')
            {
                (lbl.trim().to_owned(), after.trim())
            } else {
                (String::new(), rhs_all.trim())
            };
            if !lhs.trim().is_empty() && !rhs.is_empty() {
                let fi = intern(lhs, &mut nodes);
                let ti = intern(rhs, &mut nodes);
                edges.push(MermaidEdge {
                    from: fi,
                    to: ti,
                    label: edge_lbl,
                });
            }
        }
    }

    // Layered topological rank layout (BFS longest path from roots)
    let n = nodes.len();
    let mut rank = vec![0usize; n];
    for _ in 0..n {
        let mut changed = false;
        for e in &edges {
            if rank[e.to] <= rank[e.from] && e.from != e.to {
                rank[e.to] = rank[e.from] + 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut per_rank: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, &r) in rank.iter().enumerate() {
        per_rank.entry(r).or_default().push(i);
    }
    for (r, group) in &per_rank {
        for (slot, &ni) in group.iter().enumerate() {
            let w = (nodes[ni].label.chars().count() as f32 * 2.4 + 12.0).clamp(28.0, 62.0);
            let h = if nodes[ni].shape == MermaidNodeShape::Diamond {
                18.0
            } else {
                13.0
            };
            nodes[ni].w_mm = w;
            nodes[ni].h_mm = h;
            if horizontal {
                nodes[ni].x_mm = *r as f32 * 58.0;
                nodes[ni].y_mm = slot as f32 * 26.0;
            } else {
                nodes[ni].x_mm = slot as f32 * 56.0;
                nodes[ni].y_mm = *r as f32 * 28.0;
            }
        }
    }

    MermaidDiagram {
        horizontal,
        nodes,
        edges,
    }
}

fn parse_node_token(tok: &str) -> (String, String, MermaidNodeShape) {
    let patterns: [(&str, &str, MermaidNodeShape); 4] = [
        ("((", "))", MermaidNodeShape::Circle),
        ("([", "])", MermaidNodeShape::Stadium),
        ("{", "}", MermaidNodeShape::Diamond),
        ("[", "]", MermaidNodeShape::Rect),
    ];
    for (open, close, shape) in patterns {
        if let Some(i) = tok.find(open)
            && let Some(j) = tok[i + open.len()..].rfind(close)
        {
            let id = tok[..i].trim().to_owned();
            let lbl = tok[i + open.len()..i + open.len() + j].trim().to_owned();
            return (if id.is_empty() { lbl.clone() } else { id }, lbl, shape);
        }
    }
    (tok.to_owned(), tok.to_owned(), MermaidNodeShape::Rect)
}

/// Bake a [`MermaidDiagram`] directly into editable canvas [`VectorShape`]s & [`TextBox`]es.
pub fn bake_mermaid_to_canvas(
    diagram: &MermaidDiagram,
    origin_mm: (f32, f32),
) -> (Vec<VectorShape>, Vec<TextBox>) {
    let mut shapes = Vec::new();
    let mut boxes = Vec::new();
    let (ox, oy) = origin_mm;
    let stroke_c = RgbaColor::rgb(26, 95, 198);
    let fill_c = Some(RgbaColor::new(235, 244, 255, 240));

    for n in &diagram.nodes {
        let x0 = ox + n.x_mm;
        let y0 = oy + n.y_mm;
        let x1 = x0 + n.w_mm;
        let y1 = y0 + n.h_mm;
        let kind = match n.shape {
            MermaidNodeShape::Diamond => ShapeKind::Diamond,
            MermaidNodeShape::Circle => ShapeKind::Ellipse,
            MermaidNodeShape::Rect | MermaidNodeShape::Stadium => ShapeKind::Rectangle,
        };
        shapes.push(VectorShape::simple(
            kind,
            vec![(x0, y0), (x1, y1)],
            stroke_c,
            fill_c,
            0.55,
        ));
        boxes.push(TextBox {
            x: x0 + 2.0,
            y: y0 + 2.0,
            width: (n.w_mm - 4.0).max(12.0),
            height: (n.h_mm - 3.0).max(8.0),
            text: n.label.clone(),
            font_size_pt: 9.5,
            color: RgbaColor::rgb(20, 24, 34),
            ..Default::default()
        });
    }

    for e in &diagram.edges {
        if let (Some(a), Some(b)) = (diagram.nodes.get(e.from), diagram.nodes.get(e.to)) {
            let (ax, ay, bx, by) = if diagram.horizontal {
                (
                    ox + a.x_mm + a.w_mm,
                    oy + a.y_mm + a.h_mm * 0.5,
                    ox + b.x_mm,
                    oy + b.y_mm + b.h_mm * 0.5,
                )
            } else {
                (
                    ox + a.x_mm + a.w_mm * 0.5,
                    oy + a.y_mm + a.h_mm,
                    ox + b.x_mm + b.w_mm * 0.5,
                    oy + b.y_mm,
                )
            };
            shapes.push(VectorShape::simple(
                ShapeKind::Arrow,
                vec![(ax, ay), (bx, by)],
                RgbaColor::rgb(65, 72, 86),
                None,
                0.5,
            ));
            if !e.label.is_empty() {
                let width = (e.label.chars().count() as f32 * 2.2 + 5.0).clamp(10.0, 40.0);
                let (mx, my) = ((ax + bx) * 0.5, (ay + by) * 0.5);
                // Beside a downward arrow, above a sideways one, so the line stays readable.
                let (x, y) = if diagram.horizontal {
                    (mx - width * 0.5, my - 6.0)
                } else {
                    (mx + 1.5, my - 2.5)
                };
                boxes.push(TextBox {
                    x,
                    y,
                    width,
                    height: 5.0,
                    text: e.label.clone(),
                    font_size_pt: 8.0,
                    color: RgbaColor::rgb(65, 72, 86),
                    ..Default::default()
                });
            }
        }
    }
    (shapes, boxes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mermaid_flowchart_and_bakes_shapes() {
        let d =
            parse_and_layout_mermaid("flowchart TD\nA[Start] --> B{Valid?}\nB -->|Yes| C((Ship))");
        assert_eq!(d.nodes.len(), 3);
        assert_eq!(d.edges.len(), 2);
        let (shapes, boxes) = bake_mermaid_to_canvas(&d, (15.0, 20.0));
        assert_eq!(shapes.len(), 5);
        assert_eq!(boxes.len(), 4, "three nodes and the arrow's label");
        assert_eq!(boxes[3].text, "Yes");
    }
}
