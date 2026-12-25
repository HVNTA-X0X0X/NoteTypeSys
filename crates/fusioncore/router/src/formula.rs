//! Finds formulas on a page.
//!
//! A line detector cuts a fraction or a sum with limits into several boxes, none of which makes
//! sense alone. This groups such pieces, using fraction bars and mathematical symbols as evidence,
//! so that a formula engine sees each formula whole.
use fusion_ocr_core::{ImageBuffer, Rect};

use crate::arbitrate::{
    is_misread_integral, is_typed_formula, looks_like_code, looks_like_data, looks_like_math,
};

/// A detected text line as the formula finder sees it.
pub(crate) struct Piece<'a> {
    pub rect: Rect,
    pub text: &'a str,
    pub confidence: f32,
    /// Reads like text of a script the main recognizer does not know.
    pub foreign: bool,
    /// Known to be text: another engine read it in its own script.
    pub settled: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Formula {
    pub rect: Rect,
    /// Indices of the lines it replaces.
    pub lines: Vec<usize>,
    /// Found by mathematical evidence; otherwise only an unclear line without words.
    pub certain: bool,
}

/// Most boxes a line detector cuts a single formula into.
const MAX_PIECES: usize = 8;

const FUNCTIONS: [&str; 14] = [
    "sin", "cos", "tan", "cot", "sec", "log", "lim", "exp", "max", "min", "mod", "det", "sup",
    "inf",
];

/// Whether a line contains ordinary words, as opposed to symbols and variable names.
fn has_words(p: &Piece) -> bool {
    if p.settled || is_typed_formula(p.text, p.confidence) {
        return true;
    }
    // In `fudv=uv-fodu`, a misread integral, the letters belong to one expression.
    let glued = |run: &str| {
        let mut tokens = p.text.split_whitespace();
        tokens
            .find(|t| t.contains(run))
            .is_some_and(|t| t.contains(['=', '<', '>', '^', '≤', '≥']))
    };
    let equation = p.text.contains('=');
    let mut short = 0;
    for run in p
        .text
        .split(|c: char| !c.is_alphabetic())
        .filter(|r| !r.is_empty())
    {
        let lower = run.to_lowercase();
        if FUNCTIONS.iter().any(|f| lower.starts_with(f)) {
            continue;
        }
        let n = run.chars().count();
        // Scripts without Latin or Greek letters are not used for variables.
        let native = run
            .chars()
            .filter(|&c| c as u32 >= 0x400 && c as u32 != 0x3a0)
            .count();
        // `ShSh` and `ihxψ` are products of variables: no vowel, or alphabets mixed in one run.
        let greek = |c: char| (0x370..0x400).contains(&(c as u32));
        let product = run.chars().any(greek) != run.chars().all(greek)
            || run.is_ascii() && !lower.contains(['a', 'e', 'i', 'o', 'u', 'y']);
        if product && n < 7 || equation && is_misread_integral(run) {
            continue;
        }
        if n >= 4 && p.confidence >= 0.60 && !glued(run) || native >= 2 && p.confidence >= 0.90 {
            return true;
        }
        short += usize::from(n == 3);
    }
    short >= 2
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Line(usize),
    Bar,
    /// Ink that no text box covers, such as a large summation sign.
    Loose,
}

fn bottom(r: &Rect) -> f32 {
    r.y + r.height
}

fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    a1.min(b1) - a0.max(b0)
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        bottom(&a).max(bottom(&b)) - y,
    )
}

/// Bounding boxes and ink counts of the connected components of a binary image.
fn components(bin: &ImageBuffer) -> Vec<(Rect, usize)> {
    let (w, h) = (bin.width as usize, bin.height as usize);
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    let ink = |x: usize, y: usize| bin.row(y as u32)[x] < 128;
    for y in 0..h {
        for x in 0..w {
            if seen[y * w + x] || !ink(x, y) {
                continue;
            }
            seen[y * w + x] = true;
            stack.push((x, y));
            let (mut x0, mut x1, mut y0, mut y1, mut n) = (x, x, y, y, 0usize);
            while let Some((cx, cy)) = stack.pop() {
                n += 1;
                (x0, x1, y0, y1) = (x0.min(cx), x1.max(cx), y0.min(cy), y1.max(cy));
                for ny in cy.saturating_sub(1)..=(cy + 1).min(h - 1) {
                    for nx in cx.saturating_sub(1)..=(cx + 1).min(w - 1) {
                        if !seen[ny * w + nx] && ink(nx, ny) {
                            seen[ny * w + nx] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }
            let r = Rect::new(
                x0 as f32,
                y0 as f32,
                (x1 - x0 + 1) as f32,
                (y1 - y0 + 1) as f32,
            );
            out.push((r, n));
        }
    }
    out
}

/// The whole page as one formula, if it holds nothing else: no words, and no ink away from the
/// lines. Not certain, since a few numbers or initials look the same.
pub(crate) fn formula_filling_page(bin: &ImageBuffer, lines: &[Piece]) -> Option<Formula> {
    let near = lines.iter().map(|l| l.rect).reduce(union)?;
    let symbols = |p: &Piece| {
        p.text
            .chars()
            .any(|c| "=+-<>^_()[]/∫√∑π±≤≥≠≈×÷".contains(c))
    };
    let plain = lines.iter().all(|p| p.confidence >= 0.99 && !symbols(p));
    // A wide single line with no math symbols is ordinary text, not a standalone formula.
    let single_text_line =
        lines.len() == 1 && near.width > 4.0 * near.height.max(1.0) && !symbols(&lines[0]);
    if plain || single_text_line || lines.len() > MAX_PIECES || lines.iter().any(holds_text) {
        return None;
    }
    let tallest = lines.iter().map(|l| l.rect.height).fold(0.0, f32::max);
    let ink = components(bin)
        .into_iter()
        .map(|c| c.0)
        .filter(|c| c.height.max(c.width) >= 0.08 * tallest);
    let rect = ink.reduce(union)?;
    let reach = 1.5 * tallest;
    let inside = rect.x >= near.x - reach
        && rect.right() <= near.right() + reach
        && rect.y >= near.y - reach
        && bottom(&rect) <= bottom(&near) + reach;
    // Lines of an equation system or a list of numbers are better read one by one.
    (inside && rect.height <= 4.0 * tallest).then(|| Formula {
        rect,
        lines: (0..lines.len()).collect(),
        certain: false,
    })
}

/// Whether a line is text or code rather than part of a formula. A formula read with doubt yields
/// odd letters, such as `sim(Rn)` for `sin(kr)`, so only longer words count there.
fn holds_text(p: &Piece) -> bool {
    if p.settled || p.confidence >= 0.97 {
        return has_words(p) || looks_like_code(p.text);
    }
    let runs = p.text.split(|c: char| !c.is_alphabetic());
    let words = runs.filter(|r| !FUNCTIONS.iter().any(|f| r.to_lowercase().starts_with(f)));
    let lengths: Vec<usize> = words.map(|r| r.chars().count()).collect();
    lengths.iter().any(|&n| n >= 5) || lengths.iter().filter(|&&n| n >= 4).count() >= 2
}

/// `bin` is the binary page (0 = ink) in the same coordinates as the lines.
pub(crate) fn find_formulas(bin: &ImageBuffer, lines: &[Piece]) -> Vec<Formula> {
    let mut heights: Vec<f32> = lines.iter().map(|l| l.rect.height).collect();
    if heights.is_empty() {
        return Vec::new();
    }
    heights.sort_by(f32::total_cmp);
    let comps = components(bin);
    // One box can cover a whole fraction, so letters limit the estimate of the line height.
    let mut letters: Vec<f32> = comps
        .iter()
        .map(|c| c.0.height)
        .filter(|&h| h >= 4.0 && h <= heights[heights.len() - 1])
        .collect();
    letters.sort_by(f32::total_cmp);
    let letter = letters.get(letters.len() / 2).copied().unwrap_or(f32::MAX);
    let unit = heights[heights.len() / 2].min(2.5 * letter).max(8.0);
    let inside = |c: &Rect, r: &Rect| {
        let (x, y) = (c.x + c.width / 2.0, c.y + c.height / 2.0);
        x >= r.x && x <= r.right() && y >= r.y && y <= bottom(r)
    };

    let mut nodes: Vec<(Rect, Kind)> = Vec::new();
    let mut ink: Vec<Option<Rect>> = vec![None; lines.len()];
    let mut bars: Vec<Rect> = Vec::new();
    for &(c, n) in &comps {
        let thickness = n as f32 / c.width;
        let bar = c.width >= 0.45 * unit
            && c.width <= 14.0 * unit
            && c.width >= 4.0 * thickness
            && c.height <= (0.22 * unit).max(3.0)
            && n as f32 >= 0.3 * c.width * c.height;
        if bar {
            bars.push(c);
            continue;
        }
        match lines.iter().position(|l| inside(&c, &l.rect)) {
            // Tight extent of the ink, because detected boxes are padded.
            Some(i) => ink[i] = Some(ink[i].map_or(c, |r| union(r, c))),
            None if c.height >= 0.2 * unit && c.height <= 5.0 * unit && c.width <= 5.0 * unit => {
                nodes.push((c, Kind::Loose));
            }
            None => {}
        }
    }
    let words: Vec<bool> = lines.iter().map(has_words).collect();
    // A fraction bar has ink close above and below it that does not reach past its ends. Ink is
    // tested rather than boxes because one box can cover the whole fraction.
    for b in bars {
        let (cx0, cx1) = (b.x - 0.25 * unit, b.right() + 0.25 * unit);
        let side = |above: bool| -> Option<(f32, f32)> {
            comps
                .iter()
                .filter(|(c, _)| {
                    let gap = if above {
                        b.y - bottom(c)
                    } else {
                        c.y - bottom(&b)
                    };
                    gap > -0.1 * unit
                        && gap < 0.6 * unit
                        && c.height >= 0.22 * unit
                        && c.x >= cx0
                        && c.right() <= cx1
                })
                .fold(None, |acc: Option<(f32, f32)>, (c, _)| {
                    Some(match acc {
                        None => (c.x, c.right()),
                        Some((x0, x1)) => (x0.min(c.x), x1.max(c.right())),
                    })
                })
        };
        // Underlines and table rules have words next to them.
        let near_words = lines.iter().zip(&words).any(|(l, &w)| {
            let gap = (b.y - bottom(&l.rect)).max(l.rect.y - bottom(&b));
            w && overlap(b.x, b.right(), l.rect.x, l.rect.right()) > 0.0 && gap < 0.3 * unit
        });
        let (above, below) = (side(true), side(false));
        let span_ok = match (above, below) {
            (Some((a0, a1)), Some((b0, b1))) => {
                b.width <= 3.5 * unit
                    || ((a1 - a0).max(b1 - b0) >= 0.35 * b.width
                        && (a1 - a0).min(b1 - b0) >= 0.20 * b.width)
            }
            _ => false,
        };
        if span_ok && !near_words {
            nodes.push((b, Kind::Bar));
        } else if let Some(i) = lines.iter().position(|l| inside(&b, &l.rect)) {
            // A minus or half of an equals sign.
            ink[i] = Some(ink[i].map_or(b, |r| union(r, b)));
        } else if b.width < 1.5 * unit {
            nodes.push((b, Kind::Loose));
        }
    }

    for (i, l) in lines.iter().enumerate() {
        if !words[i] {
            nodes.push((ink[i].unwrap_or(l.rect), Kind::Line(i)));
        }
    }

    // Group pieces that touch: side by side, or stacked closer than separate lines would be.
    let mut group: Vec<usize> = (0..nodes.len()).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for i in 0..nodes.len() {
        for j in 0..i {
            let ((a, ka), (b, kb)) = (nodes[i], nodes[j]);
            let has_bar = ka == Kind::Bar || kb == Kind::Bar;
            let ox = overlap(a.x, a.right(), b.x, b.right());
            let oy = overlap(a.y, bottom(&a), b.y, bottom(&b));
            let row = oy >= 0.3 * a.height.min(b.height) && -ox < 1.1 * unit;
            // The rest of an equation is level with the bar rather than with either half.
            let level = has_bar && oy > 0.0 && -ox < 1.1 * unit;
            // Limits of sums and products keep more distance than their size suggests.
            let small = a.width.min(b.width) < 1.2 * unit;
            let stacked = ox >= 0.5 * a.width.min(b.width)
                && -oy
                    < if has_bar {
                        0.6
                    } else if small {
                        0.5
                    } else {
                        0.35
                    } * unit;
            // Exponents and indices meet their base only at a corner.
            let corner = !has_bar && -ox < 0.3 * unit && -oy < 0.2 * unit;
            if row || level || stacked || corner {
                let (ra, rb) = (root(&mut group, i), root(&mut group, j));
                group[ra] = rb;
            }
        }
    }

    let mut out = Vec::new();
    for g in 0..nodes.len() {
        if root(&mut group, g) != g {
            continue;
        }
        let members: Vec<usize> = (0..nodes.len())
            .filter(|&i| root(&mut group, i) == g)
            .collect();
        let mut ids: Vec<usize> = members
            .iter()
            .filter_map(|&i| {
                if let Kind::Line(l) = nodes[i].1 {
                    Some(l)
                } else {
                    None
                }
            })
            .collect();
        if ids.is_empty() {
            continue;
        }
        ids.sort_unstable();
        let bar = members.iter().any(|&i| nodes[i].1 == Kind::Bar);
        let text: Vec<&str> = ids.iter().map(|&i| lines[i].text).collect();
        let text = text.join(" ");
        let confidence = ids.iter().map(|&i| lines[i].confidence).fold(1.0, f32::min);
        let foreign = ids.iter().any(|&i| lines[i].foreign);
        if (!bar && looks_like_code(&text)) || looks_like_data(&text) {
            continue;
        }
        let symbols = text.chars().any(|c| "=+-<>^_()[]/∫√∑π±≤≥≠≈×÷".contains(c));
        let has_digits = text.chars().any(|c| c.is_ascii_digit());
        const FORM_LABELS: [&str; 11] = [
            "to", "from", "date", "fax", "tel", "no", "yes", "page", "attn", "id", "name",
        ];
        if bar
            && !has_digits
            && !symbols
            && text.split_whitespace().all(|tok| {
                let t = tok.to_lowercase();
                t.ends_with(':')
                    || FORM_LABELS.contains(&t.trim_matches(|c: char| !c.is_alphabetic()))
            })
        {
            continue;
        }
        let certain = bar || (!foreign && looks_like_math(&text, confidence));
        let unclear = confidence < if symbols { 0.99 } else { 0.95 }
            && text.chars().filter(|c| c.is_alphanumeric()).count() >= 2
            && (symbols || ids.len() >= 2);
        if certain || unclear {
            let rect = members
                .iter()
                .map(|&i| nodes[i].0)
                .reduce(union)
                .expect("not empty");
            out.push(Formula {
                rect,
                lines: ids,
                certain,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fusion_ocr_core::PixelFormat;

    fn page(ink: &[(u32, u32, u32, u32)]) -> ImageBuffer {
        let mut d = vec![255u8; 400 * 200];
        for &(x, y, w, h) in ink {
            for row in y..y + h {
                d[(row * 400 + x) as usize..(row * 400 + x + w) as usize].fill(0);
            }
        }
        ImageBuffer::new(400, 200, PixelFormat::Gray8, d).unwrap()
    }

    fn piece(x: f32, y: f32, w: f32, h: f32, text: &str) -> Piece<'_> {
        Piece {
            rect: Rect::new(x, y, w, h),
            text,
            confidence: 0.97,
            foreign: false,
            settled: false,
        }
    }

    #[test]
    fn joins_the_halves_of_a_fraction_and_what_stands_beside_it() {
        // x = (a+b)/(c-d), with prose below.
        let img = page(&[
            (20, 52, 30, 16),
            (70, 30, 50, 16),
            (66, 58, 60, 2),
            (70, 70, 50, 16),
            (20, 130, 200, 16),
        ]);
        let lines = [
            piece(17.0, 48.0, 36.0, 24.0, "x ="),
            piece(67.0, 26.0, 56.0, 24.0, "a+b"),
            piece(67.0, 66.0, 56.0, 24.0, "c-d"),
            piece(17.0, 126.0, 206.0, 24.0, "where both are positive"),
        ];
        let f = find_formulas(&img, &lines);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].lines, [0, 1, 2]);
        assert!(f[0].certain && f[0].rect.y == 30.0 && f[0].rect.right() == 126.0);
    }

    #[test]
    fn an_integral_misread_as_letters_is_still_a_formula() {
        let img = page(&[(20, 40, 160, 20)]);
        let f = find_formulas(&img, &[piece(17.0, 36.0, 166.0, 28.0, "fudv=uv−fodu")]);
        assert!(f.len() == 1 && f[0].certain);
        let f = find_formulas(
            &img,
            &[Piece {
                confidence: 0.85,
                ..piece(17.0, 36.0, 166.0, 28.0, "fudv=uv− fvdu")
            }],
        );
        assert!(f.len() == 1 && f[0].certain);
    }

    #[test]
    fn a_page_without_words_may_be_one_formula() {
        let img = page(&[(20, 40, 60, 20), (100, 40, 60, 20)]);
        let pieces = [
            piece(17.0, 36.0, 66.0, 28.0, "Xanβ"),
            piece(97.0, 36.0, 66.0, 28.0, "= 80"),
        ];
        let f = formula_filling_page(&img, &pieces).unwrap();
        assert!(f.lines == [0, 1] && !f.certain && f.rect.right() == 160.0);
        let unsure = Piece {
            confidence: 0.80,
            ..piece(17.0, 36.0, 66.0, 28.0, "sim(Rn)")
        };
        assert!(
            formula_filling_page(&img, &[unsure, piece(97.0, 36.0, 66.0, 28.0, "= 80")]).is_some()
        );
        let words = [
            piece(17.0, 36.0, 66.0, 28.0, "total"),
            piece(97.0, 36.0, 66.0, 28.0, "= 80"),
        ];
        assert_eq!(formula_filling_page(&img, &words), None);
        assert_eq!(
            formula_filling_page(
                &img,
                &[Piece {
                    confidence: 0.999,
                    ..piece(17.0, 36.0, 66.0, 28.0, "42")
                }]
            ),
            None
        );
        // A drawing beside the text belongs to something else.
        let img = page(&[(20, 40, 60, 20), (300, 150, 60, 40)]);
        assert_eq!(formula_filling_page(&img, &pieces[..1]), None);
    }

    #[test]
    fn strokes_of_hangul_are_not_fraction_bars() {
        let img = page(&[(20, 40, 12, 8), (18, 52, 20, 2), (22, 58, 12, 8)]);
        let mut line = piece(15.0, 36.0, 200.0, 34.0, "오늘은 수업");
        assert_eq!(find_formulas(&img, std::slice::from_ref(&line)).len(), 0);
        line.text = "2 = .";
        line.settled = true;
        assert_eq!(find_formulas(&img, &[line]).len(), 0);
    }

    #[test]
    fn underlined_headings_number_columns_and_code_are_not_formulas() {
        let img = page(&[
            (20, 20, 120, 16),
            (20, 42, 120, 2),
            (20, 50, 100, 16),
            (20, 90, 30, 16),
            (20, 116, 30, 16),
            (100, 90, 120, 16),
        ]);
        let lines = [
            piece(17.0, 16.0, 126.0, 24.0, "Results"),
            piece(17.0, 46.0, 106.0, 24.0, "The first run"),
            piece(17.0, 86.0, 36.0, 24.0, "12"),
            piece(17.0, 112.0, 36.0, 24.0, "15"),
            piece(97.0, 86.0, 126.0, 24.0, "a[i] = (x + 1);"),
        ];
        assert_eq!(find_formulas(&img, &lines), []);
    }

    #[test]
    fn form_codes_and_underlined_dates_are_not_formulas() {
        let img = page(&[
            (20, 40, 80, 16),
            (18, 60, 84, 2),
            (20, 68, 80, 16),
            (200, 40, 50, 16),
        ]);
        let lines = [
            Piece {
                confidence: 0.75,
                ..piece(17.0, 36.0, 86.0, 24.0, "12/10/96")
            },
            Piece {
                confidence: 0.80,
                ..piece(17.0, 64.0, 86.0, 24.0, "212-450-4000")
            },
            Piece {
                confidence: 0.72,
                ..piece(197.0, 36.0, 56.0, 24.0, "FAX")
            },
        ];
        assert_eq!(find_formulas(&img, &lines), []);
    }

    #[test]
    fn wide_single_text_line_and_long_form_rules_are_not_formulas() {
        let img = page(&[(20, 40, 260, 20)]);
        let line = Piece {
            confidence: 0.78,
            ..piece(20.0, 40.0, 260.0, 24.0, "Hello world note")
        };
        assert_eq!(formula_filling_page(&img, &[line]), None);

        // Long horizontal form rule between two short labels is not a fraction bar.
        let rule_img = page(&[(40, 30, 30, 16), (20, 52, 320, 2), (40, 60, 30, 16)]);
        let rule_lines = [
            Piece {
                confidence: 0.85,
                ..piece(38.0, 28.0, 34.0, 20.0, "A1")
            },
            Piece {
                confidence: 0.85,
                ..piece(38.0, 58.0, 34.0, 20.0, "B2")
            },
        ];
        assert_eq!(find_formulas(&rule_img, &rule_lines), []);

        // Form label divider with label text and no digits/math symbols is not a fraction.
        let lbl_img = page(&[(40, 30, 80, 16), (38, 52, 84, 2), (40, 60, 80, 16)]);
        let lbl_lines = [
            Piece {
                confidence: 0.85,
                ..piece(38.0, 28.0, 84.0, 20.0, "DATE:")
            },
            Piece {
                confidence: 0.85,
                ..piece(38.0, 58.0, 84.0, 20.0, "NAME")
            },
        ];
        assert_eq!(find_formulas(&lbl_img, &lbl_lines), []);
    }
}
