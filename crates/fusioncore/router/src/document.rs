//! Turns recognized lines into the document model, adding tables and diagram frames.
use fusion_ocr_core::{ImageBuffer, LineStyle, Quad, RecognizedLine, Rect};
use fusion_ocr_document::{
    build_math_expression, DiagramPrimitive, DiagramStructure, DocumentElement, ElementContent,
    ElementId, ElementKind, Page, PageId, SourceReference, TableCell, TableStructure,
};
use fusion_ocr_preprocess::{
    compute_crop_hash, crop_line, detect_diagram_boxes, detect_open_tables, detect_tables, LineBox,
    TableGrid,
};

use crate::pipeline::{map_line, Analysis};

pub(crate) fn line_element(
    image: &ImageBuffer,
    line: RecognizedLine,
    heading: bool,
    id: ElementId,
    page_id: PageId,
    reading_order: usize,
    generation_id: u64,
) -> DocumentElement {
    let confidence = line.avg_confidence();
    let content_hash = crop_line(image, &LineBox::from_rect(line.rect, confidence), 0)
        .map(|c| compute_crop_hash(&c))
        .unwrap_or(0);
    let (kind, content) = match line.style {
        LineStyle::MathInline | LineStyle::MathDisplay => {
            let tex = line.latex.as_deref().unwrap_or(&line.text);
            (
                ElementKind::Math,
                ElementContent::Math(build_math_expression(tex)),
            )
        }
        LineStyle::Handwritten => (
            ElementKind::Handwriting,
            ElementContent::Handwriting(line.text),
        ),
        _ if heading => (ElementKind::Heading, ElementContent::Text(line.text)),
        _ => (ElementKind::Paragraph, ElementContent::Text(line.text)),
    };
    DocumentElement {
        id,
        kind,
        quad: line.quad,
        bounds: line.rect,
        content,
        confidence: Some(confidence),
        source: SourceReference::ImageCrop {
            page_id,
            rect: line.rect,
            content_hash,
        },
        reading_order,
        version: 1,
        generation_id,
        user_edited: false,
        doubtful: line.doubtful,
    }
}

fn contains(r: &Rect, x: f32, y: f32) -> bool {
    x >= r.x && x <= r.right() && y >= r.y && y <= r.bottom()
}

/// Move the text lying inside `grid` into its cells. Works per word, because the detector often
/// joins neighbouring cells into one line. Returns indices of lines consumed entirely.
fn fill_cells(grid: &TableGrid, lines: &[RecognizedLine]) -> (Vec<TableCell>, Vec<usize>) {
    let mut cells: Vec<TableCell> = grid
        .cells
        .iter()
        .map(|c| TableCell {
            row: c.row,
            col: c.col,
            row_span: c.row_span,
            col_span: c.col_span,
            bounds: c.bounds,
            text: String::new(),
            confidence: 1.0,
        })
        .collect();
    let mut consumed = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let c = line.rect.center();
        if !contains(&grid.bounds, c.x, c.y) {
            continue;
        }
        consumed.push(i);
        let mut last_cell = usize::MAX;
        let whole = cells.iter().position(|k| {
            let b = &k.bounds;
            contains(b, c.x, c.y)
                && line.rect.x > b.x - line.rect.height * 0.5
                && line.rect.right() < b.right() + line.rect.height * 0.5
        });
        let pieces: Vec<(&str, f32, usize)> = match whole {
            Some(k) => vec![(line.text.trim(), line.avg_confidence(), k)],
            None => line
                .words
                .iter()
                .filter_map(|w| {
                    let c = w.rect.center();
                    let k = cells.iter().position(|k| contains(&k.bounds, c.x, c.y))?;
                    // A border between cells is sometimes read as a bar.
                    let t = w.text.trim_matches('|');
                    (!t.is_empty()).then_some((t, w.match_confidence, k))
                })
                .collect(),
        };
        for (text, conf, k) in pieces {
            let cell = &mut cells[k];
            if !cell.text.is_empty() {
                cell.text.push(if k == last_cell { ' ' } else { '\n' });
            }
            cell.text.push_str(text);
            cell.confidence = cell.confidence.min(conf);
            last_cell = k;
        }
    }
    (cells, consumed)
}

pub(crate) fn build_page(
    image: &ImageBuffer,
    analysis: Analysis,
    page_id: PageId,
    generation_id: u64,
) -> Page {
    let Analysis {
        mut lines,
        back,
        bin,
        angle,
        ..
    } = analysis;
    let mut page = Page::new(page_id, image.width, image.height);
    page.text_angle = Some(angle);
    page.revision = generation_id;

    // (position in the line sequence, bounds, content) of structures found on the working image.
    let mut structures: Vec<(usize, Rect, ElementContent)> = Vec::new();
    let mut in_table = vec![false; lines.len()];
    let full = Rect::new(0.0, 0.0, bin.width as f32, bin.height as f32);
    let mut grids = detect_tables(&bin, full);
    let mut outside: Vec<(Rect, usize)> = Vec::new();
    for l in &lines {
        let c = l.rect.center();
        if grids.iter().any(|g| contains(&g.bounds, c.x, c.y)) {
            continue;
        }
        if l.words.is_empty() {
            outside.push((l.rect, l.text.split_whitespace().count()));
        }
        // The word boxes of a line are as high as the line, or a little less.
        outside.extend(l.words.iter().map(|w| (w.rect, 1)));
    }
    grids.extend(detect_open_tables(&outside));

    for grid in &grids {
        let (cells, consumed) = fill_cells(grid, &lines);
        let at = consumed.first().copied().unwrap_or_else(|| {
            lines
                .iter()
                .position(|l| l.rect.y > grid.bounds.y)
                .unwrap_or(lines.len())
        });
        consumed.iter().for_each(|&i| in_table[i] = true);
        let cells = cells
            .into_iter()
            .map(|mut c| {
                c.bounds = Quad::from_rect(c.bounds)
                    .map(|p| back.apply(p))
                    .bounding_rect();
                c
            })
            .collect();
        let table = TableStructure {
            rows: grid.rows(),
            cols: grid.cols(),
            bordered: grid.bordered,
            cells,
        };
        structures.push((at, grid.bounds, ElementContent::Table(table)));
    }
    let tables: Vec<Rect> = grids.iter().map(|g| g.bounds).collect();
    for b in detect_diagram_boxes(&bin, full) {
        let c = b.center();
        // Table cells are boxes too, and a box barely taller than its text is a highlight.
        let is_cell = tables.iter().any(|t| contains(t, c.x, c.y));
        if is_cell || b.height < 24.0 {
            continue;
        }
        let at = lines
            .iter()
            .position(|l| l.rect.y > b.y)
            .unwrap_or(lines.len());
        let bounds = Quad::from_rect(b).map(|p| back.apply(p)).bounding_rect();
        let primitives = vec![DiagramPrimitive::Rectangle { bounds }];
        structures.push((
            at,
            b,
            ElementContent::Diagram(DiagramStructure { primitives }),
        ));
    }
    structures.sort_by_key(|s| s.0);

    // Headings stand out by size relative to the page's body text.
    let mut heights: Vec<f32> = lines.iter().map(|l| l.quad.side_lengths().1).collect();
    heights.sort_by(f32::total_cmp);
    let body = heights.get(heights.len() / 2).copied().unwrap_or(0.0);

    let mut next = 0usize;
    let mut pending = structures.into_iter().peekable();
    let total = lines.len();
    for i in 0..=total {
        while let Some((_, bounds, content)) = pending.next_if(|s| s.0 <= i) {
            let quad = Quad::from_rect(bounds).map(|p| back.apply(p));
            let rect = quad.bounding_rect();
            let (kind, confidence) = match &content {
                ElementContent::Table(t) if t.bordered => (ElementKind::Table, 0.90),
                ElementContent::Table(_) => (ElementKind::Table, 0.70),
                _ => (ElementKind::Diagram, 0.85),
            };
            page.elements.push(DocumentElement {
                id: ElementId(next as u64 + 1),
                kind,
                quad,
                bounds: rect,
                content,
                confidence: Some(confidence),
                source: SourceReference::ImageCrop {
                    page_id,
                    rect,
                    content_hash: 0,
                },
                reading_order: next,
                version: 1,
                generation_id,
                user_edited: false,
                doubtful: false,
            });
            next += 1;
        }
        if i == total || in_table[i] {
            continue;
        }
        let h = lines[i].quad.side_lengths().1;
        let words = lines[i].text.split_whitespace().count();
        let heading = total >= 3 && h > 1.35 * body && words <= 12;
        map_line(&mut lines[i], &back);
        let line = lines[i].clone();
        let id = ElementId(next as u64 + 1);
        page.elements.push(line_element(
            image,
            line,
            heading,
            id,
            page_id,
            next,
            generation_id,
        ));
        next += 1;
    }
    page.rebuild_reading_order_links();
    page
}
