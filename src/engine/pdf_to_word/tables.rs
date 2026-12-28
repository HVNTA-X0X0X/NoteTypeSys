//! Tables without lines, and tables that go on over the page.

use fusion_ocr_core::Rect;
use fusion_ocr_preprocess::open_grid;

use super::page::{Area, Letter, Piece, Table};
use super::{Column, Item};

fn words(p: &Piece) -> usize {
    p.text().split_whitespace().count()
}

/// Puts the text of a table without lines into its rows and columns.
pub(super) fn open_table(rows: Vec<Vec<Piece>>) -> Table {
    let boxes: Vec<(Rect, usize)> = rows
        .iter()
        .flatten()
        .map(|p| {
            let [x, y, right, low] = p.area;
            (Rect::new(x, y, right - x, low - y), words(p))
        })
        .collect();
    let ends = rows.iter().flatten().map(|p| p.area);
    let area = ends.fold([f32::MAX, f32::MAX, 0.0, 0.0], |a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    });
    let Some(grid) = open_grid(&boxes) else {
        // Nothing lines up. One column keeps the text.
        let texts = rows.iter().map(|r| {
            let row: Vec<String> = r.iter().map(|p| p.text().trim().to_owned()).collect();
            vec![row.join(" ")]
        });
        return Table {
            area,
            widths: vec![area[2] - area[0]],
            rows: texts.collect(),
            across: vec![vec![1]; rows.len()],
            down: vec![vec![1]; rows.len()],
            loose: rows,
        };
    };
    let (down, across) = (grid.rows(), grid.cols());
    let mut texts = vec![vec![String::new(); across]; down];
    let mut wide = vec![vec![0u8; across]; down];
    let mut high = wide.clone();
    // The cell that each place belongs to.
    let mut owner = vec![(0, 0); across * down];
    for c in &grid.cells {
        wide[c.row][c.col] = c.col_span as u8;
        high[c.row][c.col] = c.row_span as u8;
        for r in c.row..c.row + c.row_span {
            owner[r * across + c.col..][..c.col_span].fill((c.row, c.col));
        }
    }
    let at = |splits: &[f32], v: f32| {
        splits
            .partition_point(|s| *s <= v)
            .clamp(1, splits.len() - 1)
            - 1
    };
    for p in rows.iter().flatten() {
        let r = at(&grid.row_splits, (p.area[1] + p.area[3]) * 0.5);
        let c = at(&grid.col_splits, (p.area[0] + p.area[2]) * 0.5);
        let (r, c) = owner[r * across + c];
        add(&mut texts[r][c], p.text().trim());
    }
    Table {
        area,
        widths: grid.col_splits.windows(2).map(|w| w[1] - w[0]).collect(),
        rows: texts,
        across: wide,
        down: high,
        loose: rows,
    }
}

fn add(cell: &mut String, text: &str) {
    if text.is_empty() {
        return;
    }
    let lower = text.starts_with(char::is_lowercase);
    let broken =
        lower && cell.ends_with('-') && cell.chars().rev().nth(1).is_some_and(char::is_lowercase);
    if broken {
        cell.pop();
    } else if !cell.is_empty() {
        cell.push(' ');
    }
    cell.push_str(text);
}

// ---------------------------------------------------------------------------------------------
// Over the page
// ---------------------------------------------------------------------------------------------

/// "Table 4 (continued)" and what other languages say.
fn says_continued(text: &str) -> bool {
    const WORDS: &[&str] = &[
        "continued",
        "cont.",
        "cont'd",
        "cont\u{2019}d",
        "fortsetzung",
        "fortgesetzt",
        "forts.",
        "suite",
        "continuación",
        "continuação",
        "continua",
        "segue",
        "vervolg",
        "ciąg dalszy",
        "cd.",
        "продолжение",
        "devamı",
        "续",
        "續",
        "続き",
        "계속",
    ];
    let text = text.trim().to_lowercase();
    text.chars().count() < 160
        && WORDS.iter().any(|w| {
            text.match_indices(w).any(|(at, _)| {
                // Not inside a word such as "discontinued".
                let before = text[..at].chars().next_back();
                let after = text[at + w.len()..].chars().next();
                let own = |c: Option<char>| !c.is_some_and(char::is_alphabetic);
                !w.is_ascii() || own(before) && own(after)
            })
        })
}

/// "Table 4: ..." above a table begins a new one.
fn names_table(text: &str) -> bool {
    const WORDS: &[&str] = &[
        "table",
        "tab.",
        "tabelle",
        "tableau",
        "tabla",
        "tabella",
        "tabela",
        "tabel",
        "таблица",
        "表",
    ];
    let text = text.trim().to_lowercase();
    WORDS.iter().any(|w| {
        text.strip_prefix(w).is_some_and(|rest| {
            let rest = rest.trim_start();
            rest.starts_with(|c: char| c.is_ascii_digit() || c.is_uppercase())
                || rest
                    .split([' ', ':', '.'])
                    .next()
                    .is_some_and(|n| !n.is_empty() && n.chars().all(|c| "ivxlc".contains(c)))
        })
    })
}

/// "7", "- 7 -", "Page 7 of 9".
fn is_page_number(text: &str) -> bool {
    let text = text.trim();
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    digits > 0 && digits <= 8 && letters <= 12 && text.split_whitespace().count() <= 5 && {
        let mut words = text
            .split(|c: char| !c.is_alphabetic())
            .filter(|w| !w.is_empty());
        words.all(|w| {
            let w = w.to_lowercase();
            [
                "page", "seite", "of", "von", "p", "s", "página", "pagina", "de", "sur", "di",
            ]
            .contains(&w.as_str())
        })
    }
}

/// The items of a page with its height.
pub(super) struct Sheet {
    pub items: Vec<Item>,
    pub high: f32,
}

const TOP: f32 = 0.12;
const FOOT: f32 = 0.88;

/// Cuts rows with gaps out of a text: those at its end, or at its start.
fn rows_with_gaps(column: &mut Column, at_end: bool) -> Vec<Vec<Piece>> {
    let gapped = |p: &&Piece| p.letters.iter().any(|l| l.c == '\t');
    let count = if at_end {
        column.lines.iter().rev().take_while(gapped).count()
    } else {
        column.lines.iter().take_while(gapped).count()
    };
    let rows: Vec<Piece> = if at_end {
        column.lines.split_off(column.lines.len() - count)
    } else {
        column.lines.drain(..count).collect()
    };
    rows.into_iter().map(apart).collect()
}

/// A line with tabs, as the pieces it was made of.
fn apart(line: Piece) -> Vec<Piece> {
    let parts = line.letters.split(|l: &Letter| l.c == '\t');
    let parts = parts.filter(|p| !p.is_empty()).map(|letters| {
        let half = line.size * 0.353 * 0.25;
        let (from, to) = (letters[0].x - half, letters[letters.len() - 1].x + half);
        Piece {
            letters: letters.to_vec(),
            area: [from, line.area[1], to, line.area[3]],
            base: line.base,
            size: line.size,
        }
    });
    parts.collect()
}

/// The table at the end of a page, with nothing but a footer under it.
fn last_table(sheet: &mut Sheet) -> Option<usize> {
    let foot = sheet.high * FOOT;
    for i in (0..sheet.items.len()).rev() {
        match &mut sheet.items[i] {
            Item::Table(t) => return (t.area[3] > sheet.high * 0.55).then_some(i),
            Item::Picture(_) => return None,
            Item::Text(c) => {
                let under = c.lines.iter().position(|l| l.base > foot);
                let footer = c.lines.split_off(under.unwrap_or(c.lines.len()));
                let rows = rows_with_gaps(c, true);
                let (from, to) = (c.from, c.to);
                let bare = c.lines.is_empty();
                let mut at = i + 1;
                let found = !rows.is_empty();
                if found {
                    sheet.items.insert(at, Item::Table(open_table(rows)));
                    at += 1;
                }
                if !footer.is_empty() {
                    let lines = footer;
                    sheet
                        .items
                        .insert(at, Item::Text(Column { lines, from, to }));
                }
                if found {
                    return Some(i + 1);
                }
                if !bare {
                    return None;
                }
            }
        }
    }
    None
}

/// The table at the start of a page, with nothing but a header or "continued" above it.
fn first_table(sheet: &mut Sheet) -> Option<usize> {
    let top = sheet.high * TOP;
    for i in 0..sheet.items.len() {
        match &mut sheet.items[i] {
            Item::Table(t) => return (t.area[1] < sheet.high * 0.45).then_some(i),
            Item::Picture(_) => return None,
            Item::Text(c) => {
                let mut above = 0;
                for l in &c.lines {
                    let text = l.text();
                    let continued = says_continued(&text);
                    if names_table(&text) && !continued {
                        return None;
                    }
                    let gapped = text.contains('\t');
                    if gapped && l.base > sheet.high * 0.05 || l.base > top && !continued {
                        break;
                    }
                    above += 1;
                }
                if above == c.lines.len() {
                    continue;
                }
                let mut rest = c.lines.split_off(above);
                let (from, to) = (c.from, c.to);
                let mut under = Column {
                    lines: std::mem::take(&mut rest),
                    from,
                    to,
                };
                let rows = rows_with_gaps(&mut under, false);
                if rows.is_empty() {
                    c.lines.append(&mut under.lines);
                    return None;
                }
                sheet.items.insert(i + 1, Item::Table(open_table(rows)));
                if !under.lines.is_empty() {
                    sheet.items.insert(i + 2, Item::Text(under));
                }
                return Some(i + 1);
            }
        }
    }
    None
}

fn same_text(a: &str, b: &str) -> bool {
    let plain = |s: &str| -> String {
        let letters = s.chars().filter(|c| !c.is_whitespace());
        letters.flat_map(char::to_lowercase).collect()
    };
    a == b || plain(a) == plain(b)
}

/// How many rows at the start of `next` repeat the head of `table`.
fn repeated(table: &[Vec<String>], next: &[Vec<String>], down: &[Vec<u8>]) -> usize {
    let same = |(a, b): &(&Vec<String>, &Vec<String>)| {
        a.len() == b.len()
            && a.iter().any(|t| !t.is_empty())
            && a.iter().zip(b.iter()).all(|(a, b)| same_text(a, b))
    };
    let mut head = table.iter().zip(next).take(5).take_while(same).count();
    // A cell of the head may reach further down.
    let mut r = 0;
    while r < head {
        let most = down[r].iter().max().copied().unwrap_or(1);
        head = head.max(r + usize::from(most)).min(next.len());
        r += 1;
    }
    // A table that only repeats another is one of its own.
    if head == next.len() { 0 } else { head }
}

fn edges(t: &Table) -> Vec<f32> {
    let mut x = 0.0;
    let inner = t.widths.iter().map(|w| {
        x += w;
        x
    });
    std::iter::once(0.0).chain(inner).collect()
}

/// Gives a table the columns of `all`, which has more than its own.
fn spread(t: &mut Table, own: &[f32], all: &[f32]) {
    let nearest = |x: f32| {
        let off = |i: &usize| (all[*i] - x).abs();
        (0..all.len())
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .unwrap_or(0)
    };
    let to: Vec<usize> = own.iter().map(|x| nearest(*x)).collect();
    let columns = all.len() - 1;
    for ((row, across), down) in t.rows.iter_mut().zip(&mut t.across).zip(&mut t.down) {
        let (texts, wide, high) = (
            std::mem::take(row),
            std::mem::take(across),
            std::mem::take(down),
        );
        (*row, *across, *down) = (
            vec![String::new(); columns],
            vec![0; columns],
            vec![0; columns],
        );
        for (c, text) in texts.into_iter().enumerate() {
            if wide[c] > 0 && high[c] > 0 {
                let from = to[c];
                row[from] = text;
                across[from] = (to[c + usize::from(wide[c])] - from) as u8;
                down[from] = high[c];
            }
        }
    }
    t.widths = all.windows(2).map(|w| w[1] - w[0]).collect();
}

/// Whether the first row of `next` is the rest of the last one of `table`.
fn is_rest(last: &[String], first: &[String]) -> bool {
    let filled = || last.iter().zip(first).filter(|c| !c.1.is_empty());
    let goes_on = |(a, b): (&String, &String)| {
        let open = a.ends_with(['-', ',']) || !a.ends_with(['.', '!', '?', ':', ';']);
        !a.is_empty() && open && b.starts_with(char::is_lowercase)
    };
    first[0].is_empty() && filled().count() > 0 && filled().all(goes_on)
}

/// Joins `next`, which has lines, to `table`. False if they do not fit.
fn join_ruled(table: &mut Table, next: &mut Table) -> bool {
    let (a, b) = (edges(table), edges(next));
    let (wide, other) = (a[a.len() - 1], b[b.len() - 1]);
    if (wide - other).abs() > wide.min(other) * 0.1 {
        return false;
    }
    let near = (wide * 0.015).max(2.0);
    // Every edge of the table with fewer columns is one of the other.
    let within = |few: &[f32], many: &[f32]| {
        few.iter()
            .all(|x| many.iter().any(|y| (x - y).abs() < near))
    };
    if a.len() == b.len() {
        let head = repeated(&table.rows, &next.rows, &next.down);
        if !within(&a, &b) && head == 0 {
            return false;
        }
    } else if b.len() < a.len() && within(&b, &a) {
        spread(next, &b, &a);
    } else if a.len() < b.len() && within(&a, &b) {
        spread(table, &a, &b);
    } else {
        return false;
    }
    let head = repeated(&table.rows, &next.rows, &next.down);
    let mut rows = std::mem::take(&mut next.rows)
        .into_iter()
        .skip(head)
        .peekable();
    let mut skip = head;
    if let (Some(last), Some(first)) = (table.rows.last_mut(), rows.peek())
        && is_rest(last, first)
    {
        for (a, b) in last.iter_mut().zip(first) {
            add(a, b);
        }
        rows.next();
        skip += 1;
    }
    table.rows.extend(rows);
    table.across.extend(next.across.drain(..).skip(skip));
    table.down.extend(next.down.drain(..).skip(skip));
    true
}

/// A table without lines that is still being put together.
struct Loose {
    /// The rows of the last page, which the next ones have to fit.
    recent: Vec<Vec<Piece>>,
    all: Vec<Vec<Piece>>,
    head: Vec<String>,
}

/// Whether every piece that shares a column in `own` still does in `both`, and no others join it.
fn keeps_columns(rows: &[Vec<Piece>], own: &Table, both: &Table) -> bool {
    let mut to = vec![None; own.widths.len()];
    let place = |t: &Table, p: &Piece| {
        let x = (p.area[0] + p.area[2]) * 0.5 - t.area[0];
        let inner = edges(t);
        inner.partition_point(|e| *e <= x).clamp(1, inner.len() - 1) - 1
    };
    let fits = rows.iter().flatten().all(|p| {
        let (a, b) = (place(own, p), place(both, p));
        *to[a].get_or_insert(b) == b
    });
    let used: Vec<usize> = to.into_iter().flatten().collect();
    fits && used.windows(2).all(|w| w[0] < w[1])
}

/// Rows at the top of a page that are too few to draw lines of their own around, as the rest of a
/// table with lines.
fn join_rows(table: &mut Table, rows: &[Vec<Piece>]) -> bool {
    let inner: Vec<f32> = edges(table).iter().map(|e| e + table.area[0]).collect();
    let columns = inner.len() - 1;
    let mut new = Vec::new();
    for row in rows {
        let mut cells = vec![String::new(); columns];
        for p in row {
            let x = (p.area[0] + p.area[2]) * 0.5;
            let c = inner.partition_point(|e| *e <= x);
            if c == 0 || c > columns {
                return false;
            }
            let within = p.area[0] > inner[c - 1] - 1.0 && p.area[2] < inner[c] + 1.0;
            if !within || !cells[c - 1].is_empty() {
                return false;
            }
            cells[c - 1] = p.text().trim().to_owned();
        }
        new.push(cells);
    }
    table.across.extend(new.iter().map(|_| vec![1; columns]));
    table.down.extend(new.iter().map(|_| vec![1; columns]));
    table.rows.extend(new);
    true
}

/// Rows that were taken for the rest of a table and are none become text again.
fn as_text(item: &mut Item) {
    if let Item::Table(t) = item
        && (1..3).contains(&t.loose.len())
    {
        let (from, to) = (t.area[0], t.area[2]);
        let lines = std::mem::take(&mut t.loose);
        let lines = lines.into_iter().filter_map(super::in_one_line).collect();
        *item = Item::Text(Column { lines, from, to });
    }
}

fn text_of(row: &[Piece]) -> String {
    let texts: Vec<String> = row.iter().map(|p| p.text().trim().to_owned()).collect();
    texts.join(" ")
}

impl Loose {
    fn new(rows: Vec<Vec<Piece>>) -> Self {
        Self {
            recent: rows.clone(),
            head: rows.iter().take(5).map(|r| text_of(r)).collect(),
            all: rows,
        }
    }

    /// Adds the rows of the next page. Returns the area they had there, or `None` if they do not fit.
    fn join(&mut self, next: &Table, columns: usize) -> Option<usize> {
        let mut rows = next.loose.clone();
        let same = |(a, b): &(&String, &Vec<Piece>)| same_text(a, &text_of(b));
        let head = self.head.iter().zip(&rows).take_while(same).count();
        if head < rows.len() {
            rows.drain(..head);
        }
        let low = self.recent.last()?.first()?.base;
        let mut steps: Vec<f32> = [&self.recent, &rows]
            .iter()
            .flat_map(|r| r.windows(2))
            .map(|w| w[1][0].base - w[0][0].base)
            .collect();
        steps.sort_by(f32::total_cmp);
        // The largest usual step, so that a new row is not taken for a line of the last.
        let step = steps.get(steps.len() * 3 / 4).copied().unwrap_or(6.0);
        let down = low + step - rows.first()?.first()?.base;
        for p in rows.iter_mut().flatten() {
            p.area[1] += down;
            p.area[3] += down;
            p.base += down;
        }
        let own = next.widths.len();
        let left = |rows: &[Vec<Piece>]| {
            let ends = rows.iter().filter_map(|r| r.first()).map(|p| p.area[0]);
            ends.fold(f32::MAX, f32::min)
        };
        let aside = left(&self.recent) - left(&rows);
        // Left and right pages may have other margins.
        for shift in [0.0, aside] {
            let mut moved = rows.clone();
            for p in moved.iter_mut().flatten() {
                p.area[0] += shift;
                p.area[2] += shift;
            }
            let both = open_table(self.recent.iter().chain(&moved).cloned().collect());
            let found = both.widths.len();
            // One or two rows say little about columns.
            let count = found == columns.max(own) && (found == columns || next.loose.len() > 2);
            let alone = |rows: &[Vec<Piece>]| open_table(rows.to_vec());
            if count
                && keeps_columns(&self.recent, &alone(&self.recent), &both)
                && (moved.len() < 3 || keeps_columns(&moved, &alone(&moved), &both))
            {
                self.all.extend(moved.iter().cloned());
                self.recent = moved;
                return Some(found);
            }
        }
        None
    }
}

/// Joins tables that go on over the page.
pub(super) fn over_the_page(sheets: &mut [Sheet]) {
    let mut n = 0;
    while n + 1 < sheets.len() {
        let page = n;
        n += 1;
        let Some(at) = last_table(&mut sheets[page]) else {
            continue;
        };
        let Item::Table(host) = &mut sheets[page].items[at] else {
            continue;
        };
        // Taken out while it grows.
        let mut table = std::mem::replace(
            host,
            Table {
                area: Area::default(),
                widths: Vec::new(),
                rows: Vec::new(),
                across: Vec::new(),
                down: Vec::new(),
                loose: Vec::new(),
            },
        );
        let ruled = table.loose.is_empty();
        let mut loose = Loose::new(std::mem::take(&mut table.loose));
        let mut grew = false;
        while n < sheets.len() {
            let sheet = &mut sheets[n];
            let Some(first) = first_table(sheet) else {
                break;
            };
            let Item::Table(next) = &mut sheet.items[first] else {
                break;
            };
            let low = next.area[3];
            let fits = if ruled {
                match next.loose.len() {
                    0 => join_ruled(&mut table, next),
                    1 | 2 => join_rows(&mut table, &next.loose),
                    _ => false,
                }
            } else {
                let columns = table.widths.len();
                let found = (!next.loose.is_empty())
                    .then(|| loose.join(next, columns))
                    .flatten();
                if let Some(c) = found {
                    table.widths.resize(c, 0.0);
                }
                found.is_some()
            };
            if !fits {
                as_text(&mut sheet.items[first]);
                break;
            }
            grew = true;
            sheet.items.remove(first);
            // What said that the table goes on has no use any more.
            for item in &mut sheet.items[..first] {
                if let Item::Text(c) = item {
                    c.lines.retain(|l| {
                        let text = l.text();
                        !(says_continued(&text) || is_page_number(&text))
                    });
                }
            }
            let foot = sheet.high * FOOT;
            let more = low > sheet.high * 0.55
                && sheet.items[first..]
                    .iter()
                    .all(|i| matches!(i, Item::Text(c) if c.lines.iter().all(|l| l.base > foot)));
            if !more {
                break;
            }
            n += 1;
        }
        if !ruled {
            if grew {
                table = open_table(loose.all);
            } else {
                table.loose = loose.all;
            }
        }
        if grew {
            for item in &mut sheets[page].items[at + 1..] {
                if let Item::Text(c) = item {
                    c.lines.retain(|l| !is_page_number(&l.text()));
                }
            }
        }
        if let Item::Table(host) = &mut sheets[page].items[at] {
            *host = table;
        }
        if !grew {
            as_text(&mut sheets[page].items[at]);
        }
    }
}
