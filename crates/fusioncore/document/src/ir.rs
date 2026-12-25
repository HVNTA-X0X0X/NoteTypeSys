use fusion_ocr_core::{Quad, Rect};
use serde::{Deserialize, Serialize};

use crate::math_ir::MathNode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocumentId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PageId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ElementId(pub u64);

/// Strongly typed semantic kind for every element in the Unified Document IR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementKind {
    Heading,
    Paragraph,
    Text,
    Handwriting,
    Math,
    Table,
    Diagram,
    Shape,
    Image,
}

/// Preserves original visual source independently of recognized content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SourceReference {
    ImageCrop {
        page_id: PageId,
        rect: Rect,
        content_hash: u64,
    },
    StylusStrokes {
        page_id: PageId,
        stroke_ids: Vec<u64>,
    },
}

/// Structural mathematical expression holding LaTeX, MathML, and an internal AST.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MathExpression {
    pub latex: String,
    pub mathml: String,
    pub ast: MathNode,
    pub valid: bool,
}

/// Editable cell inside a reconstructed table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableCell {
    pub row: usize,
    pub col: usize,
    pub row_span: usize,
    pub col_span: usize,
    pub bounds: Rect,
    pub text: String,
    pub confidence: f32,
}

/// Reconstructed editable table (bordered or borderless).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableStructure {
    pub rows: usize,
    pub cols: usize,
    pub bordered: bool,
    pub cells: Vec<TableCell>,
}

impl TableStructure {
    pub fn to_markdown(&self) -> String {
        if self.rows == 0 || self.cols == 0 {
            return String::new();
        }
        let mut grid = vec![vec![String::new(); self.cols]; self.rows];
        for c in &self.cells {
            if c.row < self.rows && c.col < self.cols {
                grid[c.row][c.col] = c.text.replace('\n', " ").trim().to_string();
            }
        }
        let mut out = String::new();
        for (r, row) in grid.iter().enumerate() {
            out.push('|');
            for cell in row {
                out.push(' ');
                out.push_str(cell);
                out.push_str(" |");
            }
            out.push('\n');
            if r == 0 {
                out.push('|');
                for _ in 0..self.cols {
                    out.push_str(" --- |");
                }
                out.push('\n');
            }
        }
        out.trim_end().to_string()
    }
}

/// Basic geometric diagram/annotation primitive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum DiagramPrimitive {
    Line { start: (f32, f32), end: (f32, f32) },
    Arrow { start: (f32, f32), end: (f32, f32) },
    Rectangle { bounds: Rect },
    Circle { center: (f32, f32), radius: f32 },
    Connector { from: ElementId, to: ElementId },
    Label { bounds: Rect, text: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagramStructure {
    pub primitives: Vec<DiagramPrimitive>,
}

/// Typed content payload for a `DocumentElement`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ElementContent {
    Text(String),
    Handwriting(String),
    Math(MathExpression),
    Table(TableStructure),
    Diagram(DiagramStructure),
    ImageRef(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipKind {
    ReadingOrder,
    ParentChild,
    LabelFor,
    SpatialNear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relationship {
    pub from: ElementId,
    pub to: ElementId,
    pub kind: RelationshipKind,
}

/// Core element in the Unified Document IR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentElement {
    pub id: ElementId,
    pub kind: ElementKind,
    pub quad: Quad,
    pub bounds: Rect,
    pub content: ElementContent,
    pub confidence: Option<f32>,
    pub source: SourceReference,
    pub reading_order: usize,
    pub version: u64,
    pub generation_id: u64,
    /// When `true`, automated OCR updates must never overwrite this element.
    pub user_edited: bool,
    /// When `true`, this element is likely misread and should be highlighted for review.
    #[serde(default)]
    pub doubtful: bool,
}

/// Single page inside a `Document`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: PageId,
    pub width: u32,
    pub height: u32,
    pub text_angle: Option<f32>,
    pub revision: u64,
    pub elements: Vec<DocumentElement>,
    pub relationships: Vec<Relationship>,
}

impl Page {
    pub fn new(id: PageId, width: u32, height: u32) -> Self {
        Self {
            id,
            width,
            height,
            text_angle: None,
            revision: 0,
            elements: Vec::new(),
            relationships: Vec::new(),
        }
    }

    pub fn next_element_id(&self) -> ElementId {
        let max_id = self.elements.iter().map(|e| e.id.0).max().unwrap_or(0);
        ElementId(max_id + 1)
    }

    /// Rebuild `ReadingOrder` relationship chain according to `reading_order`.
    pub fn rebuild_reading_order_links(&mut self) {
        self.elements.sort_by_key(|e| e.reading_order);
        self.relationships
            .retain(|r| r.kind != RelationshipKind::ReadingOrder);
        for pair in self.elements.windows(2) {
            self.relationships.push(Relationship {
                from: pair[0].id,
                to: pair[1].id,
                kind: RelationshipKind::ReadingOrder,
            });
        }
    }

    pub fn to_markdown(&self) -> String {
        let mut sorted: Vec<_> = self.elements.iter().collect();
        sorted.sort_by_key(|e| e.reading_order);
        let mut out = Vec::new();
        for el in sorted {
            match &el.content {
                ElementContent::Text(t) => {
                    if el.kind == ElementKind::Heading {
                        out.push(format!("## {t}"));
                    } else {
                        out.push(t.clone());
                    }
                }
                ElementContent::Handwriting(t) => out.push(t.clone()),
                // Every formula element stands on its own line.
                ElementContent::Math(m) => out.push(format!("$$\n{}\n$$", m.latex.trim())),
                ElementContent::Table(tbl) => out.push(tbl.to_markdown()),
                ElementContent::Diagram(d) => {
                    out.push(format!("[diagram: {} primitive(s)]", d.primitives.len()));
                }
                ElementContent::ImageRef(r) => out.push(format!("![image]({r})")),
            }
        }
        out.join("\n\n")
    }
}

/// Top-level Unified Document IR container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: DocumentId,
    pub pages: Vec<Page>,
}

impl Document {
    pub fn new(id: DocumentId) -> Self {
        Self {
            id,
            pages: Vec::new(),
        }
    }

    pub fn to_markdown(&self) -> String {
        self.pages
            .iter()
            .map(|p| p.to_markdown())
            .collect::<Vec<_>>()
            .join("\n\n---\n\n")
    }
}
