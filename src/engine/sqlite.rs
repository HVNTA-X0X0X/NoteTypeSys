//! Reads the tables of an SQLite file and writes simple ones, without SQLite itself.
//!
//! Only what other apps' files need: whole tables in the order they are stored, and a new file with
//! tables of rows. No queries, no changes in place.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Value {
    pub fn int(&self) -> i64 {
        match self {
            Self::Int(v) => *v,
            Self::Real(v) => *v as i64,
            Self::Text(t) => t.parse().unwrap_or(0),
            _ => 0,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Text(t) => t,
            _ => "",
        }
    }

    pub fn blob(&self) -> &[u8] {
        match self {
            Self::Blob(b) => b,
            Self::Text(t) => t.as_bytes(),
            _ => &[],
        }
    }
}

impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Self::Int(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::Text(v.to_owned())
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Self::Text(v)
    }
}

const MAGIC: &[u8; 16] = b"SQLite format 3\0";
const DAMAGED: &str = "The database in this file is damaged";

pub struct Database<'a> {
    data: &'a [u8],
    page: usize,
    usable: usize,
    /// Bytes of rows read from the current table. Real rows never overlap, so there cannot be more
    /// of them than the file has.
    used: std::cell::Cell<usize>,
    /// Name in lower case to its first page.
    tables: HashMap<String, usize>,
}

/// A number of 1 to 9 bytes and how many they were.
fn varint(b: &[u8]) -> Option<(i64, usize)> {
    let mut v = 0u64;
    for (i, &c) in b.iter().enumerate().take(9) {
        if i == 8 {
            return Some(((v << 8 | u64::from(c)) as i64, 9));
        }
        v = v << 7 | u64::from(c & 0x7f);
        if c < 0x80 {
            return Some((v as i64, i + 1));
        }
    }
    None
}

fn be(b: &[u8]) -> i64 {
    let start = if b.first().is_some_and(|b| b & 0x80 != 0) {
        -1
    } else {
        0
    };
    b.iter().fold(start, |v, b| v << 8 | i64::from(*b))
}

/// The values of one row.
fn record(b: &[u8]) -> Option<Vec<Value>> {
    let (head, mut at) = varint(b)?;
    let head = usize::try_from(head).ok()?;
    let mut body = head;
    let mut out = Vec::new();
    while at < head {
        let (kind, n) = varint(b.get(at..)?)?;
        at += n;
        let len = match kind {
            0 | 8 | 9 => 0,
            1..=4 => kind as usize,
            5 => 6,
            6 | 7 => 8,
            12.. => usize::try_from((kind - 12) / 2).ok()?,
            _ => return None,
        };
        let raw = b.get(body..body.checked_add(len)?)?;
        body += len;
        out.push(match kind {
            0 => Value::Null,
            1..=6 => Value::Int(be(raw)),
            7 => Value::Real(f64::from_be_bytes(raw.try_into().ok()?)),
            8 => Value::Int(0),
            9 => Value::Int(1),
            k if k % 2 == 0 => Value::Blob(raw.to_vec()),
            _ => Value::Text(String::from_utf8_lossy(raw).into_owned()),
        });
    }
    Some(out)
}

impl<'a> Database<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, String> {
        if data.len() < 512 || &data[..16] != MAGIC {
            return Err("This is not an SQLite file".into());
        }
        let page = match u16::from_be_bytes([data[16], data[17]]) {
            1 => 65536,
            n if n >= 512 && n.is_power_of_two() => usize::from(n),
            _ => return Err(DAMAGED.into()),
        };
        if data[56..60] != [0, 0, 0, 1] && data[56..60] != [0; 4] {
            return Err("The text in this database is not UTF-8".into());
        }
        let mut db = Self {
            data,
            page,
            usable: page - usize::from(data[20]).min(page - 480),
            used: std::cell::Cell::new(0),
            tables: HashMap::new(),
        };
        let mut tables = HashMap::new();
        db.walk(1, &mut |_, row| {
            if let [kind, name, _, root, ..] = &row[..]
                && kind.text() == "table"
            {
                let root = usize::try_from(root.int()).unwrap_or(0);
                tables.insert(name.text().to_lowercase(), root);
            }
        })?;
        db.tables = tables;
        Ok(db)
    }

    pub fn has(&self, table: &str) -> bool {
        self.tables.contains_key(table)
    }

    /// Every row of a table with its number. A column that is the number itself is `Null` in the row.
    pub fn rows(&self, table: &str) -> Result<Vec<(i64, Vec<Value>)>, String> {
        let root = self
            .tables
            .get(table)
            .ok_or_else(|| format!("There is no table \u{201c}{table}\u{201d} in this file"))?;
        let mut out = Vec::new();
        self.walk(*root, &mut |id, row| out.push((id, row)))?;
        Ok(out)
    }

    fn sheet(&self, number: usize) -> Option<&'a [u8]> {
        let from = number.checked_sub(1)?.checked_mul(self.page)?;
        self.data.get(from..from.checked_add(self.page)?)
    }

    fn walk(&self, root: usize, each: &mut dyn FnMut(i64, Vec<Value>)) -> Result<(), String> {
        self.used.set(0);
        let mut seen = HashSet::new();
        // Pages still to be read, and cells of the pages between them in tables without numbers.
        enum Next<'b> {
            Page(usize),
            Cell(&'b [u8]),
        }
        let mut todo = vec![Next::Page(root)];
        while let Some(next) = todo.pop() {
            let number = match next {
                Next::Page(n) => n,
                Next::Cell(c) => {
                    self.cell(c, false, each).ok_or(DAMAGED)?;
                    continue;
                }
            };
            if !seen.insert(number) {
                return Err(DAMAGED.into());
            }
            let sheet = self.sheet(number).ok_or(DAMAGED)?;
            let head = if number == 1 { 100 } else { 0 };
            let kind = sheet[head];
            let inner = matches!(kind, 2 | 5);
            if !matches!(kind, 2 | 5 | 10 | 13) {
                return Err(DAMAGED.into());
            }
            let count = usize::from(u16::from_be_bytes([sheet[head + 3], sheet[head + 4]]));
            let list = head + if inner { 12 } else { 8 };
            let places = sheet.get(list..list + count * 2).ok_or(DAMAGED)?;
            let mut here = Vec::new();
            for at in places.as_chunks::<2>().0 {
                let at = usize::from(u16::from_be_bytes([at[0], at[1]]));
                let cell = sheet.get(at..).ok_or(DAMAGED)?;
                if inner {
                    let left = cell.get(..4).ok_or(DAMAGED)?;
                    here.push(Next::Page(be(&[&[0], left].concat()) as usize));
                    if kind == 2 {
                        here.push(Next::Cell(&cell[4..]));
                    }
                } else {
                    self.cell(cell, kind == 13, each).ok_or(DAMAGED)?;
                }
            }
            if inner {
                let right = &sheet[head + 8..head + 12];
                here.push(Next::Page(be(&[&[0], right].concat()) as usize));
            }
            todo.extend(here.into_iter().rev());
        }
        Ok(())
    }

    /// Reads a row, with what of it is on other pages.
    fn cell(
        &self,
        cell: &[u8],
        numbered: bool,
        each: &mut dyn FnMut(i64, Vec<Value>),
    ) -> Option<()> {
        let (len, mut at) = varint(cell)?;
        let len = usize::try_from(len).ok()?;
        self.used.set(self.used.get().saturating_add(len));
        if self.used.get() > self.data.len() {
            return None;
        }
        let mut id = 0;
        if numbered {
            let (n, more) = varint(&cell[at..])?;
            id = n;
            at += more;
        }
        let here = local(len, self.usable, numbered);
        let mut whole = cell.get(at..at + here)?.to_vec();
        if here < len {
            let link = cell.get(at + here..at + here + 4)?;
            let mut next = be(&[&[0], link].concat()) as usize;
            while whole.len() < len {
                let sheet = self.sheet(next)?;
                let n = (len - whole.len()).min(self.usable - 4);
                whole.extend_from_slice(&sheet[4..4 + n]);
                next = be(&[&[0], &sheet[..4]].concat()) as usize;
            }
        }
        each(id, record(&whole)?);
        Some(())
    }
}

/// How many bytes of a row stay on its own page.
fn local(len: usize, usable: usize, numbered: bool) -> usize {
    let most = if numbered {
        usable - 35
    } else {
        (usable - 12) * 64 / 255 - 23
    };
    if len <= most {
        return len;
    }
    let least = (usable - 12) * 32 / 255 - 23;
    let k = least + (len - least) % (usable - 4);
    if k <= most { k } else { least }
}

// ------------------------------------------------------------------------------------------------

fn put_varint(out: &mut Vec<u8>, v: u64) {
    if v >> 56 != 0 {
        for i in (0..8).rev() {
            out.push((v >> (8 + 7 * i)) as u8 & 0x7f | 0x80);
        }
        out.push(v as u8);
        return;
    }
    let bytes = (1..9).find(|n| v >> (7 * n) == 0).unwrap_or(8);
    for i in (0..bytes).rev() {
        let more = if i > 0 { 0x80 } else { 0 };
        out.push((v >> (7 * i)) as u8 & 0x7f | more);
    }
}

fn put_record(values: &[Value]) -> Vec<u8> {
    let (mut kinds, mut body) = (Vec::new(), Vec::new());
    for v in values {
        match v {
            Value::Null => put_varint(&mut kinds, 0),
            Value::Int(0) => put_varint(&mut kinds, 8),
            Value::Int(1) => put_varint(&mut kinds, 9),
            Value::Int(v) => {
                let (kind, n) = [(1, 1), (2, 2), (3, 3), (4, 4), (5, 6)]
                    .into_iter()
                    .find(|(_, n)| (-(1i64 << (8 * n - 1))..1i64 << (8 * n - 1)).contains(v))
                    .unwrap_or((6, 8));
                put_varint(&mut kinds, kind);
                body.extend_from_slice(&v.to_be_bytes()[8 - n..]);
            }
            Value::Real(v) => {
                put_varint(&mut kinds, 7);
                body.extend_from_slice(&v.to_be_bytes());
            }
            Value::Text(t) => {
                put_varint(&mut kinds, t.len() as u64 * 2 + 13);
                body.extend_from_slice(t.as_bytes());
            }
            Value::Blob(b) => {
                put_varint(&mut kinds, b.len() as u64 * 2 + 12);
                body.extend_from_slice(b);
            }
        }
    }
    // The head counts its own length, which can be one byte longer for that.
    let mut out = Vec::new();
    let mut len = kinds.len() + 1;
    put_varint(&mut out, len as u64);
    if out.len() > 1 {
        len = kinds.len() + out.len();
        out.clear();
        put_varint(&mut out, len as u64);
    }
    out.extend(kinds);
    out.extend(body);
    out
}

const PAGE: usize = 4096;

/// A table for a new file. The rows have to be in the order of their numbers.
pub struct Table<'a> {
    pub name: &'a str,
    pub sql: &'a str,
    pub rows: Vec<(i64, Vec<Value>)>,
}

/// A page of cells. `head` is the space before it on the first page.
fn page_of(kind: u8, cells: &[Vec<u8>], right: Option<u32>, head: usize) -> Vec<u8> {
    let mut page = vec![0; PAGE];
    let mut list = head + if right.is_some() { 12 } else { 8 };
    let mut end = PAGE;
    for cell in cells {
        end -= cell.len();
        page[end..end + cell.len()].copy_from_slice(cell);
        page[list..list + 2].copy_from_slice(&(end as u16).to_be_bytes());
        list += 2;
    }
    page[head] = kind;
    page[head + 3..head + 5].copy_from_slice(&(cells.len() as u16).to_be_bytes());
    page[head + 5..head + 7].copy_from_slice(&(end as u16).to_be_bytes());
    if let Some(right) = right {
        page[head + 8..head + 12].copy_from_slice(&right.to_be_bytes());
    }
    page
}

fn leaf_cell(pages: &mut Vec<Vec<u8>>, id: i64, values: &[Value]) -> Vec<u8> {
    let whole = put_record(values);
    let here = local(whole.len(), PAGE, true);
    let mut cell = Vec::with_capacity(here + 20);
    put_varint(&mut cell, whole.len() as u64);
    put_varint(&mut cell, id as u64);
    cell.extend_from_slice(&whole[..here]);
    if here < whole.len() {
        let parts = whole[here..].chunks(PAGE - 4);
        let count = parts.len();
        cell.extend_from_slice(&(pages.len() as u32 + 1).to_be_bytes());
        for (i, part) in parts.enumerate() {
            let next = if i + 1 < count {
                pages.len() as u32 + 2
            } else {
                0
            };
            let mut page = next.to_be_bytes().to_vec();
            page.extend_from_slice(part);
            page.resize(PAGE, 0);
            pages.push(page);
        }
    }
    cell
}

/// Splits cells into groups that fit on a page each.
fn groups<T>(items: Vec<T>, head: usize, size: impl Fn(&T) -> usize) -> Vec<Vec<T>> {
    let mut out: Vec<Vec<T>> = vec![Vec::new()];
    let mut used = head;
    for item in items {
        let need = size(&item) + 2;
        if used + need > PAGE {
            out.push(Vec::new());
            used = head;
        }
        used += need;
        if let Some(last) = out.last_mut() {
            last.push(item);
        }
    }
    out
}

pub fn write(tables: &[Table<'_>]) -> Result<Vec<u8>, String> {
    // The first page lists the tables and is made last.
    let mut pages: Vec<Vec<u8>> = vec![Vec::new()];
    let mut schema = Vec::new();
    for (n, table) in tables.iter().enumerate() {
        let cells: Vec<_> = table
            .rows
            .iter()
            .map(|(id, row)| (*id, leaf_cell(&mut pages, *id, row)))
            .collect();
        // Each level is the page number and the highest row number in it.
        let mut level: Vec<(u32, i64)> = Vec::new();
        for group in groups(cells, 8, |c| c.1.len()) {
            let last = group.last().map_or(0, |c| c.0);
            let cells: Vec<_> = group.into_iter().map(|c| c.1).collect();
            pages.push(page_of(13, &cells, None, 0));
            level.push((pages.len() as u32, last));
        }
        while level.len() > 1 {
            let mut above = Vec::new();
            let mut parts = groups(level, 12, |_| 13);
            // A page needs at least one cell beside the last child.
            if parts.last().is_some_and(|p| p.len() < 2)
                && let Some(alone) = parts.pop()
                && let Some(before) = parts.last_mut()
            {
                let moved = before.pop();
                parts.push(moved.into_iter().chain(alone).collect());
            }
            for mut part in parts {
                let Some((right, last)) = part.pop() else {
                    continue;
                };
                let cells: Vec<_> = part
                    .iter()
                    .map(|(page, last)| {
                        let mut cell = page.to_be_bytes().to_vec();
                        put_varint(&mut cell, *last as u64);
                        cell
                    })
                    .collect();
                pages.push(page_of(5, &cells, Some(right), 0));
                above.push((pages.len() as u32, last));
            }
            level = above;
        }
        let root = i64::from(level[0].0);
        let row = [
            "table".into(),
            table.name.into(),
            table.name.into(),
            root.into(),
            table.sql.into(),
        ];
        schema.push(leaf_cell(&mut pages, n as i64 + 1, &row));
    }
    if schema.iter().map(|c| c.len() + 2).sum::<usize>() + 108 > PAGE {
        return Err("There are too many tables for one file".into());
    }
    let mut first = page_of(13, &schema, None, 100);
    first[..16].copy_from_slice(MAGIC);
    first[16..18].copy_from_slice(&(PAGE as u16).to_be_bytes());
    first[18..24].copy_from_slice(&[1, 1, 0, 64, 32, 32]);
    let count = pages.len() as u32;
    // Offsets of numbers that are not 0: changes, pages, schema, its format, UTF-8, version.
    for (at, v) in [
        (24, 1),
        (28, count),
        (40, 1),
        (44, 4),
        (56, 1),
        (92, 1),
        (96, 3_045_000),
    ] {
        first[at..at + 4].copy_from_slice(&u32::to_be_bytes(v));
    }
    pages[0] = first;
    Ok(pages.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_again() {
        let odd = [
            0,
            1,
            -1,
            127,
            128,
            -128,
            -129,
            40_000,
            1 << 30,
            1 << 45,
            i64::MAX,
            i64::MIN,
        ];
        let mut rows: Vec<(i64, Vec<Value>)> = (1..=9000)
            .map(|i| {
                let text = "ä".repeat((i % 97) as usize);
                (
                    i * 3,
                    vec![
                        Value::Null,
                        i.into(),
                        text.into(),
                        Value::Real(i as f64 / 7.0),
                    ],
                )
            })
            .collect();
        for (i, v) in odd.into_iter().enumerate() {
            rows.push((40_000 + i as i64, vec![v.into()]));
        }
        for (i, len) in [4000, 4061, 4062, 4090, 9000, 200_000]
            .into_iter()
            .enumerate()
        {
            rows.push((i64::MAX / 2 + i as i64, vec![Value::Blob(vec![7; len])]));
        }
        let tables = [
            Table {
                name: "big",
                sql: "CREATE TABLE big (id integer primary key, n, t, r)",
                rows: rows.clone(),
            },
            Table {
                name: "none",
                sql: "CREATE TABLE none (a)",
                rows: Vec::new(),
            },
        ];
        let file = write(&tables).unwrap();
        let db = Database::open(&file).unwrap();
        assert_eq!(db.rows("big").unwrap(), rows);
        assert!(db.rows("none").unwrap().is_empty());
        assert!(db.rows("other").is_err() && !db.has("other"));
    }

    #[test]
    fn a_damaged_file_is_an_error_and_never_a_crash() {
        let rows = (0..500)
            .map(|i| (i, vec![Value::Text("x".repeat(90))]))
            .collect();
        let table = Table {
            name: "t",
            sql: "CREATE TABLE t (a)",
            rows,
        };
        let good = write(&[table]).unwrap();
        for i in 0..good.len() {
            // Every byte of the first page and the heads of the others, and some in between.
            if i > 200 && i % 4096 > 24 && i % 37 != 0 {
                continue;
            }
            let mut bad = good.clone();
            for v in [0, 0xff, bad[i] ^ 0x81] {
                bad[i] = v;
                if let Ok(db) = Database::open(&bad) {
                    let _ = db.rows("t");
                }
            }
        }
        for n in [0, 16, 511, 600, 4096, 5000] {
            let _ = Database::open(&good[..n]).map(|db| db.rows("t"));
        }
    }
}
