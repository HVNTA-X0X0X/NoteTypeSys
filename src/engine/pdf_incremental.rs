//! ISO 32000-1 §7.5.6 Incremental PDF Delta Appender.

use std::fmt::Write as _;

#[derive(Debug, Clone)]
pub struct ExistingPdfTrailer {
    pub prev_xref_offset: usize,
    pub size: u32,
    pub root_ref: String,
    pub info_ref: Option<String>,
}

pub fn parse_existing_trailer(pdf: &[u8]) -> Result<ExistingPdfTrailer, String> {
    let tail_len = pdf.len().min(64 * 1024);
    let tail = &pdf[pdf.len() - tail_len..];
    let tail_str = String::from_utf8_lossy(tail);

    let sx_pos = tail_str
        .rfind("startxref")
        .ok_or_else(|| "PDF missing startxref marker".to_owned())?;
    let after_sx = &tail_str[sx_pos + "startxref".len()..];
    let prev_xref_offset: usize = after_sx
        .split_whitespace()
        .next()
        .and_then(|tok| tok.parse().ok())
        .ok_or_else(|| "Invalid startxref byte offset".to_owned())?;

    let tr_slice = tail_str
        .rfind("trailer")
        .map(|p| &tail_str[p..sx_pos])
        .unwrap_or(&tail_str[..sx_pos]);

    let size =
        extract_pdf_u32(tr_slice, "/Size").ok_or_else(|| "PDF trailer missing /Size".to_owned())?;
    let root_ref = extract_pdf_ref(tr_slice, "/Root")
        .ok_or_else(|| "PDF trailer missing /Root reference".to_owned())?;
    let info_ref = extract_pdf_ref(tr_slice, "/Info");

    Ok(ExistingPdfTrailer {
        prev_xref_offset,
        size,
        root_ref,
        info_ref,
    })
}

fn extract_pdf_u32(src: &str, key: &str) -> Option<u32> {
    let idx = src.rfind(key)?;
    // Many programs leave out the space after the number, as in `/Size 12/Root 1 0 R`.
    let rest = src[idx + key.len()..].trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn extract_pdf_ref(src: &str, key: &str) -> Option<String> {
    let idx = src.rfind(key)?;
    let mut it = src[idx + key.len()..].split_whitespace();
    let num: u32 = it.next()?.parse().ok()?;
    let generation: u16 = it.next()?.parse().ok()?;
    let r = it.next()?;
    if r.starts_with('R') {
        Some(format!("{num} {generation} R"))
    } else {
        None
    }
}

#[derive(Debug, Clone)]
pub struct IncrementalObject {
    pub obj_num: u32,
    pub gen_num: u16,
    pub body: Vec<u8>,
}

pub fn append_incremental_update(
    original_pdf: &[u8],
    objects: &[IncrementalObject],
) -> Result<Vec<u8>, String> {
    if objects.is_empty() {
        return Ok(original_pdf.to_vec());
    }
    let tr = parse_existing_trailer(original_pdf)?;
    let mut out = Vec::with_capacity(original_pdf.len() + objects.len() * 256 + 512);
    out.extend_from_slice(original_pdf);
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }

    let mut offsets: Vec<(u32, u16, usize)> = Vec::with_capacity(objects.len());
    let mut max_obj = tr.size.saturating_sub(1);

    for obj in objects {
        let off = out.len();
        offsets.push((obj.obj_num, obj.gen_num, off));
        max_obj = max_obj.max(obj.obj_num);
        let hdr = format!("{} {} obj\n", obj.obj_num, obj.gen_num);
        out.extend_from_slice(hdr.as_bytes());
        out.extend_from_slice(&obj.body);
        if !obj.body.ends_with(b"\n") {
            out.push(b'\n');
        }
        out.extend_from_slice(b"endobj\n");
    }

    offsets.sort_unstable_by_key(|&(n, _, _)| n);
    let xref_offset = out.len();
    let mut xref = String::with_capacity(offsets.len() * 32 + 128);
    xref.push_str("xref\n");
    for (num, generation, off) in &offsets {
        let _ = writeln!(xref, "{num} 1");
        let _ = writeln!(xref, "{off:010} {generation:05} n ");
    }
    let new_size = max_obj + 1;
    xref.push_str("trailer\n<< ");
    let _ = write!(xref, "/Size {new_size} /Root {} ", tr.root_ref);
    if let Some(ref info) = tr.info_ref {
        let _ = write!(xref, "/Info {info} ");
    }
    let _ = writeln!(xref, "/Prev {} >>", tr.prev_xref_offset);
    let _ = writeln!(xref, "startxref\n{xref_offset}\n%%EOF");
    out.extend_from_slice(xref.as_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_valid_incremental_prev_xref_delta() {
        let base = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Count 0 /Kids [] >>\nendobj\nxref\n0 3\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \ntrailer\n<< /Size 3 /Root 1 0 R >>\nstartxref\n115\n%%EOF\n";
        let updated = append_incremental_update(
            base,
            &[IncrementalObject {
                obj_num: 3,
                gen_num: 0,
                body: b"<< /Type /Annot /Subtype /Text /Contents (NoteTypeSys) >>".to_vec(),
            }],
        )
        .unwrap();
        assert!(updated.starts_with(base));
        let tr = parse_existing_trailer(&updated).unwrap();
        assert_eq!(tr.size, 4);
        assert_eq!(tr.root_ref, "1 0 R");
        assert!(tr.prev_xref_offset > 115);
    }
}
