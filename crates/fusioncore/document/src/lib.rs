pub mod export;
pub mod ir;
pub mod math_ir;
pub mod spatial;
pub mod strokes;

pub use export::{export_hocr, export_html_mathml, export_json, export_markdown};
pub use ir::{
    DiagramPrimitive, DiagramStructure, Document, DocumentElement, DocumentId, ElementContent,
    ElementId, ElementKind, MathExpression, Page, PageId, Relationship, RelationshipKind,
    SourceReference, TableCell, TableStructure,
};
pub use math_ir::{ast_to_mathml, build_math_expression, parse_latex_to_ast, MathNode};
pub use spatial::SpatialIndex;
pub use strokes::{
    classify_stroke_geometry, strokes_bounding_rect, Stroke, StrokePoint, StrokeUpdate,
};
