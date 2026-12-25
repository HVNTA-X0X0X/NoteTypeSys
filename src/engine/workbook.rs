//! Sheets of Excel files as text, with limits: a small file can claim to have billions of cells.

use std::io::{Cursor, Read, Write};

use calamine::{Data, Reader};

/// Name and rows. All rows of a sheet are equally long.
pub type Sheet = (String, Vec<Vec<String>>);

/// The largest sheet, counted with its empty cells.
const MAX_CELLS: u64 = 10_000_000;
const TOO_LARGE: &str = "The sheet is too large";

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

fn modern(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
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
                cells.push((at, shown(&value)));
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
    for start in starts {
        cells_fit(book.get(start..).ok_or(DAMAGED)?)?;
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
fn records(
    mut rest: &[u8],
    mut each: impl FnMut(u16, &[u8]) -> Result<(), String>,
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

fn cells_fit(stream: &[u8]) -> Result<(), String> {
    let (mut rows, mut columns) = (0, 0);
    records(stream, |kind, body| {
        let short = |at: usize| {
            let two = body.get(at..at + 2);
            two.map_or(0, |b| u64::from(u16::from_le_bytes([b[0], b[1]])))
        };
        let long = |at: usize| short(at) | short(at + 2) << 16;
        match kind {
            // A new sheet.
            0x0809 => (rows, columns) = (0, 0),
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

    #[test]
    fn a_sheet_that_claims_too_much_is_refused() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/markdown/");
        let good = std::fs::read(format!("{dir}test.xlsx")).unwrap();
        assert!(sheets(&good).is_ok());
        let mut from = zip::ZipArchive::new(Cursor::new(good)).unwrap();
        let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..from.len() {
            let mut f = from.by_index(i).unwrap();
            to.start_file(f.name(), zip::write::SimpleFileOptions::default())
                .unwrap();
            if f.name().starts_with("xl/worksheets/sheet") {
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
