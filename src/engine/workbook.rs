//! Sheets of Excel files as text, with limits: a small file can claim to have billions of cells.

use std::io::{Cursor, Read, Write};

use calamine::{Data, Reader};

use crate::model::import_safety::FAR_LARGER;

/// Name and rows. All rows of a sheet are equally long.
pub type Sheet = (String, Vec<Vec<String>>);

/// The largest sheet, counted with its empty cells, and what all sheets may have together.
const MAX_CELLS: u64 = 10_000_000;
const TOO_LARGE: &str = "The sheet is too large";

/// Cells and bytes of text that the other sheets may still have. One long text can be shown in every
/// cell.
struct Left {
    cells: u64,
    text: u64,
}

const ALL: Left = Left {
    cells: 5 * MAX_CELLS,
    text: 512 << 20,
};
/// What an `.xlsx` may unpack to.
const MAX_UNPACKED: u64 = 1 << 30;

fn take(left: &mut u64, n: u64) -> Result<(), String> {
    *left = left.checked_sub(n).ok_or(FAR_LARGER)?;
    Ok(())
}

fn fits(rows: u64, columns: u64) -> Result<(), String> {
    let all = rows.saturating_mul(columns);
    (all <= MAX_CELLS).then_some(()).ok_or(TOO_LARGE.into())
}

fn shown(d: &Data) -> String {
    match d {
        Data::DateTime(t) if t.is_datetime() => {
            let (y, mo, d, h, mi, s, _) = t.to_ymd_hms_milli();
            match (h, mi, s) {
                (0, 0, 0) => format!("{y:04}-{mo:02}-{d:02}"),
                _ => format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}"),
            }
        }
        d => d.to_string(),
    }
}

/// Every sheet that has something in it, of an `.xlsx`, `.xlsm` or `.xls`.
pub fn sheets(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    // The reader panics on some damaged files.
    std::panic::catch_unwind(|| match bytes.starts_with(b"PK") {
        true => modern(bytes),
        false => old(bytes),
    })
    .unwrap_or(Err("The file is damaged".into()))
}

/// The reader keeps some parts in memory whole, so their size is checked before it sees them.
fn check_unpacked(bytes: &[u8]) -> Result<(), String> {
    // Nothing packs better than this with Deflate.
    const BEST: u64 = 1032;
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut left = MAX_UNPACKED;
    for i in 0..zip.len() {
        let Ok(part) = zip.by_index(i) else {
            continue;
        };
        let mut size = part.size();
        // A size can be a lie. Only a large part can lie enough to matter.
        if size <= left && part.compressed_size().saturating_mul(BEST) > MAX_UNPACKED {
            size = std::io::copy(&mut part.take(left + 1), &mut std::io::sink()).unwrap_or(size);
        }
        take(&mut left, size)?;
    }
    Ok(())
}

fn modern(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    check_unpacked(bytes)?;
    let mut rest = ALL;
    let mut book: calamine::Xlsx<_> = calamine::open_workbook_from_rs(Cursor::new(bytes))
        .map_err(|e: calamine::XlsxError| e.to_string())?;
    let mut out = Vec::new();
    for name in book.sheet_names() {
        let fail = |e: calamine::XlsxError| format!("{name}: {e}");
        let mut cells = Vec::new();
        // Charts on their own sheet have no cells.
        let Ok(mut reader) = book.worksheet_cells_reader(&name) else {
            continue;
        };
        while let Some(c) = reader.next_cell().map_err(fail)? {
            let (at, value) = (c.get_position(), Data::from(c.get_value().clone()));
            if value != Data::Empty {
                let text = shown(&value);
                take(&mut rest.text, text.len() as u64)?;
                cells.push((at, text));
            }
            fits(cells.len() as u64, 1)?;
        }
        let ends = |f: fn(&(u32, u32)) -> u32| {
            let all = || cells.iter().map(|(at, _)| f(at));
            (all().min().unwrap_or(0), all().max().unwrap_or(0))
        };
        let ((top, bottom), (left, right)) = (ends(|a| a.0), ends(|a| a.1));
        let (high, wide) = (u64::from(bottom - top) + 1, u64::from(right - left) + 1);
        fits(high, wide)?;
        if cells.is_empty() {
            continue;
        }
        take(&mut rest.cells, high * wide)?;
        let mut rows = vec![vec![String::new(); wide as usize]; high as usize];
        for ((r, c), text) in cells {
            rows[(r - top) as usize][(c - left) as usize] = text;
        }
        out.push((name, rows));
    }
    Ok(out)
}

fn old(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let clean = clean(bytes)?;
    let mut book: calamine::Xls<_> = calamine::open_workbook_from_rs(Cursor::new(clean))
        .map_err(|e: calamine::XlsError| e.to_string())?;
    let mut out = Vec::new();
    for name in book.sheet_names() {
        let sheet = book
            .worksheet_range(&name)
            .map_err(|e| format!("{name}: {e}"))?;
        let rows: Vec<Vec<String>> = sheet
            .rows()
            .map(|r| r.iter().map(shown).collect())
            .collect();
        if !rows.is_empty() {
            out.push((name, rows));
        }
    }
    Ok(out)
}

/// The same workbook in a new file with nothing else in it. The reader believes whatever a file
/// says about its own size, so it only gets one that was written and checked here.
fn clean(bytes: &[u8]) -> Result<Vec<u8>, String> {
    const DAMAGED: &str = "The file is damaged";
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| DAMAGED)?;
    let name = ["/Workbook", "/Book"]
        .into_iter()
        .find(|n| file.is_stream(n))
        .ok_or("This is not an Excel file")?;
    let mut book = Vec::new();
    file.open_stream(name)
        .and_then(|s| s.take(bytes.len() as u64).read_to_end(&mut book))
        .map_err(|_| DAMAGED)?;
    // The reader starts at the places that the list of sheets names.
    let mut starts = vec![0];
    records(&book, |kind, body| {
        if kind == 0x0085 {
            let at = body.get(..4).ok_or(DAMAGED)?;
            starts.push(u32::from_le_bytes([at[0], at[1], at[2], at[3]]) as usize);
        }
        Ok(())
    })?;
    if starts.len() > 1000 {
        return Err(DAMAGED.into());
    }
    let strings = string_sizes(&book);
    let mut left = ALL;
    for start in starts {
        cells_fit(book.get(start..).ok_or(DAMAGED)?, &strings, &mut left)?;
    }
    let version = cfb::Version::V3;
    let mut new = cfb::CompoundFile::create_with_version(version, Cursor::new(Vec::new()))
        .map_err(|e| e.to_string())?;
    new.create_stream(name)
        .and_then(|mut s| s.write_all(&book).and_then(|()| s.flush()))
        .and_then(|()| new.flush())
        .map_err(|e| e.to_string())?;
    Ok(new.into_inner().into_inner())
}

/// Each record of a workbook: its kind and what is in it.
fn records<'a>(
    mut rest: &'a [u8],
    mut each: impl FnMut(u16, &'a [u8]) -> Result<(), String>,
) -> Result<(), String> {
    while let [a, b, c, d, more @ ..] = rest {
        let len = usize::from(u16::from_le_bytes([*c, *d]));
        let Some((body, next)) = more.split_at_checked(len) else {
            break;
        };
        each(u16::from_le_bytes([*a, *b]), body)?;
        rest = next;
    }
    Ok(())
}

/// How many letters each text has that cells only point to.
fn string_sizes(book: &[u8]) -> Vec<u64> {
    // The list goes on in the records right after it.
    let (mut parts, mut inside) = (Vec::new(), false);
    let _ = records(book, |kind, body| {
        inside = kind == 0x00FC || inside && kind == 0x003C;
        if inside {
            parts.push(body);
        }
        Ok(())
    });
    let mut parts = parts.into_iter();
    let mut now = parts.next().and_then(|p| p.get(8..)).unwrap_or_default();
    let mut out = Vec::new();
    let number = |b: &[u8]| b.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b));
    loop {
        if now.is_empty() {
            match parts.next() {
                Some(p) => now = p,
                None => return out,
            }
        }
        let Some((&[a, b, how], rest)) = now.split_first_chunk::<3>() else {
            return out;
        };
        now = rest;
        let mut letters = number(&[a, b]);
        out.push(letters as u64);
        // What says how the text looks and sounds comes after it.
        let mut extra = 0;
        for (bit, len, each) in [(8, 2, 4), (4, 4, 1)] {
            if how & bit != 0 {
                let Some((n, rest)) = now.split_at_checked(len) else {
                    return out;
                };
                extra += number(n) * each;
                now = rest;
            }
        }
        let mut wide = usize::from(how & 1);
        while letters > 0 {
            let here = letters.min(now.len() >> wide);
            letters -= here;
            now = &now[here << wide..];
            if letters > 0 {
                let Some((how, rest)) = parts.next().and_then(<[u8]>::split_first) else {
                    return out;
                };
                (wide, now) = (usize::from(how & 1), rest);
            }
        }
        while extra > 0 {
            let here = extra.min(now.len());
            extra -= here;
            now = &now[here..];
            if extra > 0 {
                match parts.next() {
                    Some(p) => now = p,
                    None => return out,
                }
            }
        }
    }
}

fn cells_fit(stream: &[u8], strings: &[u64], left: &mut Left) -> Result<(), String> {
    let (mut rows, mut columns) = (0, 0);
    // Charts are sheets inside a sheet. Only the sheet that starts here is counted.
    let (mut depth, mut own) = (0u32, true);
    records(stream, |kind, body| {
        let short = |at: usize| {
            let two = body.get(at..at + 2);
            two.map_or(0, |b| u64::from(u16::from_le_bytes([b[0], b[1]])))
        };
        let long = |at: usize| short(at) | short(at + 2) << 16;
        match kind {
            // A new sheet.
            0x0809 => {
                if depth == 0 && !own {
                    (rows, columns) = (0, 0);
                }
                depth += 1;
            }
            // The end of one.
            0x000A => {
                if depth <= 1 && own {
                    take(&mut left.cells, rows * columns)?;
                    own = false;
                }
                depth = depth.saturating_sub(1);
            }
            // How large it says it is: first and last row, first and last column.
            0x0200 => {
                let (top, bottom, columns) = match body.len() {
                    10 => (short(0), short(2), short(6)),
                    _ => (long(0), long(4), short(10)),
                };
                let rows = bottom.checked_sub(top).ok_or(TOO_LARGE)?;
                fits(rows + 1, columns + 1)?;
            }
            // Cells, one or several in a row.
            0x0006 | 0x0201 | 0x0203..=0x0205 | 0x00D6 | 0x00FD | 0x027E => {
                rows = rows.max(short(0) + 1);
                columns = columns.max(short(2) + 1);
                if kind == 0x00FD && own {
                    let text = strings.get(long(6) as usize);
                    take(&mut left.text, text.copied().unwrap_or(0))?;
                }
            }
            0x00BD | 0x00BE => {
                rows = rows.max(short(0) + 1);
                columns = columns.max(short(body.len().saturating_sub(2)) + 1);
            }
            _ => {}
        }
        fits(rows, columns)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file with another first sheet, and with these shared texts.
    fn altered(rows: &str, texts: &str) -> Vec<u8> {
        let good = include_bytes!("../../tests/data/markdown/test.xlsx").as_slice();
        let mut from = zip::ZipArchive::new(Cursor::new(good)).unwrap();
        let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
        const NAMES: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
        for i in 0..from.len() {
            let mut f = from.by_index(i).unwrap();
            let name = f.name().unwrap().into_owned();
            to.start_file(&*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            if name.starts_with("xl/worksheets/sheet") {
                write!(
                    to,
                    "<worksheet {NAMES}><sheetData>{rows}</sheetData></worksheet>"
                )
                .unwrap();
            } else if name == "xl/sharedStrings.xml" {
                write!(to, "<sst {NAMES}>{texts}</sst>").unwrap();
            } else {
                std::io::copy(&mut f, &mut to).unwrap();
            }
        }
        to.finish().unwrap().into_inner()
    }

    #[test]
    fn a_long_text_in_every_cell_is_refused() {
        let text = |n: usize| format!("<si><t>{}</t></si>", "x".repeat(n));
        let cells = |n: usize| {
            let row = |r| format!("<row r=\"{r}\"><c r=\"A{r}\" t=\"s\"><v>0</v></c></row>");
            (1..=n).map(row).collect::<String>()
        };
        let fine = sheets(&altered(&cells(100), &text(1 << 10))).unwrap();
        assert_eq!((fine[0].1.len(), fine[0].1[99][0].len()), (100, 1 << 10));
        let bad = altered(&cells(1000), &text(1 << 20));
        assert_eq!(sheets(&bad), Err(FAR_LARGER.into()));
    }

    #[test]
    fn a_workbook_that_unpacks_to_too_much_is_refused() {
        let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["xl/workbook.xml", "xl/sharedStrings.xml"] {
            to.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            for _ in 0..520 {
                to.write_all(&vec![b' '; 1 << 20]).unwrap();
            }
        }
        let bad = to.finish().unwrap().into_inner();
        assert_eq!(sheets(&bad), Err(FAR_LARGER.into()));
    }

    #[test]
    fn shared_texts_of_an_old_file_are_measured() {
        // Over a border with a new kind of letters there, with looks and sounds, and an empty one.
        let first = b"\0\0\0\0\0\0\0\0\x03\0\0abc\x05\0\x0D\x01\0\x02\0\0\0a\0b\0";
        let second = b"\0cdeRUNSex\0\0\0";
        let third = b"\x02\0\0ok";
        let mut book = Vec::new();
        for (kind, body) in [
            (0x00FCu16, first.as_slice()),
            (0x003C, second),
            (0x003C, third),
            (0x0085, b"\0\0"),
            (0x003C, third),
        ] {
            book.extend(kind.to_le_bytes());
            book.extend((body.len() as u16).to_le_bytes());
            book.extend(body);
        }
        assert_eq!(string_sizes(&book), [3, 5, 0, 2]);
        let mut old = include_bytes!("../../tests/data/markdown/test.xls").to_vec();
        assert!(sheets(&old).is_ok());
        for at in (0..old.len()).step_by(97) {
            old[at] ^= 0x5A;
            let _ = sheets(&old);
            old[at] ^= 0x5A;
        }
    }

    #[test]
    fn a_sheet_that_claims_too_much_is_refused() {
        let good = include_bytes!("../../tests/data/markdown/test.xlsx").as_slice();
        assert!(sheets(good).is_ok());
        let mut from = zip::ZipArchive::new(Cursor::new(good)).unwrap();
        let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..from.len() {
            let mut f = from.by_index(i).unwrap();
            to.start_file(f.name().unwrap(), zip::write::SimpleFileOptions::default())
                .unwrap();
            if f.name().unwrap().starts_with("xl/worksheets/sheet") {
                to.write_all(
                    br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
                    <row r="1"><c r="A1"><v>1</v></c></row>
                    <row r="1048576"><c r="XFD1048576"><v>2</v></c></row></sheetData></worksheet>"#,
                )
                .unwrap();
            } else {
                std::io::copy(&mut f, &mut to).unwrap();
            }
        }
        let bad = to.finish().unwrap().into_inner();
        assert_eq!(sheets(&bad), Err(TOO_LARGE.into()));
    }
}
