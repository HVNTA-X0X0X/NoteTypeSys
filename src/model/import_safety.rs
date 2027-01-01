//! Shared file-import, magic-byte, and archive-extraction safety helpers.
//!
//! Protects NoteTypeSys against Zip Slip path traversal, Windows reserved device names,
//! decompression bombs (spoofed ZIP/gzip headers), and extension-spoofed imports.

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// Hard ceiling for a single imported file (512 MiB).
pub const MAX_IMPORT_FILE_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportKind {
    ZipArchive,
    Pdf,
    Png,
    Jpeg,
    Tiff,
    Bmp,
    Gif,
    Svg,
}

fn is_windows_reserved_stem(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or(component);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Sanitize an archive entry path to prevent Zip Slip, absolute/UNC writes, and Windows device-name hazards.
pub fn sanitize_archive_entry_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.contains('\0') {
        return Err("Archive entry path is empty or contains NUL byte".into());
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') || normalized.starts_with("//") {
        return Err(format!("Rejected absolute/UNC archive path: {raw}"));
    }
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("Rejected drive-qualified archive path: {raw}"));
    }
    let mut out = PathBuf::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(format!("Rejected path traversal in archive entry: {raw}"));
        }
        if is_windows_reserved_stem(seg) {
            return Err(format!(
                "Rejected Windows reserved name in archive entry: {raw}"
            ));
        }
        for c in Path::new(seg).components() {
            match c {
                Component::Normal(p) => out.push(p),
                _ => {
                    return Err(format!(
                        "Rejected unsafe path component in archive entry: {raw}"
                    ));
                }
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(format!("Archive entry resolved to empty path: {raw}"));
    }
    Ok(out)
}

/// Read up to `max_bytes` from `reader` without trusting reported archive sizes (anti-zip-bomb).
pub fn read_bounded<R: Read>(reader: R, max_bytes: u64, label: &str) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    reader
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| format!("{label}: {e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err(format!(
            "{label}: decompressed data exceeds {} MiB safety limit",
            max_bytes / (1024 * 1024)
        ));
    }
    Ok(buf)
}

/// What the user reads when a file goes past a limit that no real file comes near.
pub const FAR_LARGER: &str = "This file is far larger inside than it should be";
pub const TOO_DEEP: &str = "This file is nested far deeper than it should be";

pub fn is_over_limit(error: &str) -> bool {
    error == FAR_LARGER || error == TOO_DEEP
}

/// Elements inside elements. The XML reader calls itself for each level, so some thousands of them
/// would end the program.
const MAX_XML_DEPTH: usize = 256;
/// Of one element. The reader compares each one with all before it.
const MAX_XML_ATTRIBUTES: usize = 1000;
const MAX_XML_NODES: u32 = 10_000_000;

/// Reads XML that came from outside. Use this and never `Document::parse`.
pub fn parse_xml(text: &str) -> Result<roxmltree::Document<'_>, String> {
    let options = roxmltree::ParsingOptions {
        nodes_limit: MAX_XML_NODES,
        ..Default::default()
    };
    parse_xml_with(text, options)
}

pub fn parse_xml_with(
    text: &str,
    options: roxmltree::ParsingOptions,
) -> Result<roxmltree::Document<'_>, String> {
    // The reader sets aside room for as many elements and attributes as there are of these.
    // They are counted in small pieces, as many at a time as the processor can.
    let few = |piece: &[u8], sign| piece.iter().map(|b| u8::from(*b == sign)).sum::<u8>();
    let pieces = || text.as_bytes().chunks(255);
    let count = |sign: u8| pieces().map(|p| usize::from(few(p, sign))).sum::<usize>();
    let most = options.nodes_limit as usize;
    if count(b'<') > most || count(b'=') > most.saturating_mul(2) {
        return Err(FAR_LARGER.to_owned());
    }
    check_xml_depth(text)?;
    roxmltree::Document::parse_with_options(text, options).map_err(|e| match e {
        roxmltree::Error::NodesLimitReached => FAR_LARGER.to_owned(),
        e => e.to_string(),
    })
}

/// Goes through the tags once. What is not XML is left for the reader to find.
fn check_xml_depth(text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    let after = |from: usize, end: &str| {
        let found = text.get(from..).and_then(|t| t.find(end));
        found.map_or(bytes.len(), |n| from + n + end.len())
    };
    // The place of the next of these signs that is not in quotes, and how many quotes there were.
    let unquoted = |from: usize, signs: &[u8]| {
        let (mut at, mut quotes) = (from, 0);
        while let Some(&b) = bytes.get(at) {
            if b == b'"' || b == b'\'' {
                quotes += 1;
                let end = bytes[at + 1..].iter().position(|c| *c == b);
                at += end.map_or(bytes.len(), |n| n + 1);
            } else if signs.contains(&b) {
                break;
            }
            at += 1;
        }
        (at.min(bytes.len()), quotes)
    };
    let (mut at, mut depth) = (0, 0usize);
    while let Some(n) = bytes
        .get(at..)
        .and_then(|t| t.iter().position(|b| *b == b'<'))
    {
        at += n;
        let rest = &bytes[at..];
        at = if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            at + 2
        } else if rest.starts_with(b"<!--") {
            after(at + 4, "-->")
        } else if rest.starts_with(b"<![CDATA[") {
            after(at + 9, "]]>")
        } else if rest.starts_with(b"<?") {
            after(at + 2, "?>")
        } else if rest.starts_with(b"<!DOCTYPE") {
            unquoted(at, b"[>").0
        } else if rest.starts_with(b"<!ENTITY") {
            // Elements in such a shorthand could hide any depth, and nobody writes them.
            let end = unquoted(at, b">").0;
            if bytes[at + 1..end].contains(&b'<') {
                return Err(TOO_DEEP.to_owned());
            }
            end
        } else if rest.starts_with(b"<!") {
            after(at, ">")
        } else {
            let (end, attributes) = unquoted(at, b">");
            if attributes > MAX_XML_ATTRIBUTES {
                return Err(FAR_LARGER.to_owned());
            }
            depth += usize::from(bytes[end - 1] != b'/');
            if depth > MAX_XML_DEPTH {
                return Err(TOO_DEEP.to_owned());
            }
            end
        };
    }
    Ok(())
}

/// Verify magic bytes / file signature so renamed or disguised files are rejected before parsing.
pub fn validate_magic_bytes(bytes: &[u8], kind: ImportKind) -> Result<(), String> {
    let ok = match kind {
        ImportKind::ZipArchive => {
            bytes.starts_with(b"PK\x03\x04")
                || bytes.starts_with(b"PK\x05\x06")
                || bytes.starts_with(b"PK\x07\x08")
        }
        ImportKind::Pdf => {
            // Allow up to 1024 leading bytes per PDF spec, but require %PDF- header.
            let head = &bytes[..bytes.len().min(1024)];
            head.windows(5).any(|w| w == b"%PDF-")
        }
        ImportKind::Png => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        ImportKind::Jpeg => bytes.starts_with(b"\xFF\xD8\xFF"),
        ImportKind::Tiff => bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*"),
        ImportKind::Bmp => bytes.starts_with(b"BM"),
        ImportKind::Gif => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        ImportKind::Svg => {
            let head =
                String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
            let has_svg = head.contains("<svg");
            let full = String::from_utf8_lossy(bytes).to_ascii_lowercase();
            let dangerous = full.contains("<script")
                || full.contains("javascript:")
                || full.contains("onload=")
                || full.contains("onerror=");
            has_svg && !dangerous
        }
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "File signature does not match expected {kind:?} format"
        ))
    }
}

/// Validate a file on disk against both `max_bytes` and its expected magic-byte signature.
pub fn validate_import_file(path: &Path, kind: ImportKind, max_bytes: u64) -> Result<(), String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if meta.len() > max_bytes {
        return Err(format!(
            "File {} ({:.1} MiB) exceeds {} MiB limit",
            path.display(),
            meta.len() as f64 / (1024.0 * 1024.0),
            max_bytes / (1024 * 1024)
        ));
    }
    let mut f = File::open(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    let probe_len = if kind == ImportKind::Svg {
        256 * 1024
    } else {
        4096
    };
    let mut buf = Vec::with_capacity(probe_len.min(meta.len() as usize));
    f.by_ref()
        .take(probe_len as u64)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    validate_magic_bytes(&buf, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_path_sanitizer_rejects_traversal_and_reserved_names() {
        assert!(sanitize_archive_entry_path("../evil.txt").is_err());
        assert!(sanitize_archive_entry_path("a/../../evil.txt").is_err());
        assert!(sanitize_archive_entry_path("/etc/passwd").is_err());
        assert!(sanitize_archive_entry_path(r"\\server\share\x").is_err());
        assert!(sanitize_archive_entry_path(r"C:\Windows\win.ini").is_err());
        assert!(sanitize_archive_entry_path("CON.txt").is_err());
        assert!(sanitize_archive_entry_path("sub/NUL").is_err());
        assert!(sanitize_archive_entry_path("bad\0name").is_err());
        assert_eq!(
            sanitize_archive_entry_path("assets/img_1.png").unwrap(),
            PathBuf::from("assets").join("img_1.png")
        );
    }

    #[test]
    fn xml_nested_without_end_is_refused_before_it_is_read() {
        let nested = |n: usize| format!("{}x{}", "<a>".repeat(n), "</a>".repeat(n));
        let small_stack = move || {
            assert!(parse_xml(&nested(256)).is_ok());
            assert_eq!(parse_xml(&nested(257)).unwrap_err(), TOO_DEEP);
            assert_eq!(parse_xml(&nested(1_000_000)).unwrap_err(), TOO_DEEP);
            assert_eq!(parse_xml(&"<a>".repeat(300)).unwrap_err(), TOO_DEEP);
        };
        // As much as a thread gets that asks for nothing.
        let thread = std::thread::Builder::new().stack_size(2 << 20);
        thread.spawn(small_stack).unwrap().join().unwrap();
        // None of these is an element inside another.
        for flat in [
            "<a/>",
            "<a b='>' c=\"/>'\"/>",
            "<a b='/'></a>",
            "<!-- <a> > <a> ' -->",
            "<![CDATA[<a><a>]] > ' <a>]]>",
            "<?note <a> > ' ?>",
            "it's <a\n>\"</a >",
        ] {
            let all = format!("<?xml version=\"1.0\"?><r>{}</r>", flat.repeat(1000));
            parse_xml(&all).unwrap_or_else(|e| panic!("{flat}: {e}"));
        }
        // Brackets in the text of an attribute do not hide the depth.
        let hidden = "<a b='/>' c=\"<!--\">".repeat(300);
        assert_eq!(parse_xml(&hidden).unwrap_err(), TOO_DEEP);
        let dtd = || roxmltree::ParsingOptions {
            allow_dtd: true,
            nodes_limit: 100,
        };
        let entity = "<!DOCTYPE a SYSTEM \"<!--\" [<!ELEMENT <!-- ><!ENTITY b '<x>'>]><a>&b;</a>";
        assert_eq!(parse_xml_with(entity, dtd()).unwrap_err(), TOO_DEEP);
        let fine = "<!DOCTYPE a [<!-- ' --><!ENTITY b \"it's\">]><a>&b;</a>";
        assert!(parse_xml_with(fine, dtd()).is_ok());
        let many = format!("<a>{}</a>", "<b/>".repeat(90));
        assert!(parse_xml_with(&many, dtd()).is_ok());
        let many = format!("<a>{}</a>", "<b/>t".repeat(60));
        assert_eq!(parse_xml_with(&many, dtd()).unwrap_err(), FAR_LARGER);
        let wide: String = (0..2000).map(|i| format!(" a{i}=''")).collect();
        assert_eq!(parse_xml(&format!("<a{wide}/>")).unwrap_err(), FAR_LARGER);
    }

    #[test]
    fn bounded_reader_blocks_decompression_bombs() {
        let data = vec![0x41u8; 1024];
        assert_eq!(
            read_bounded(data.as_slice(), 1024, "test").unwrap().len(),
            1024
        );
        assert!(read_bounded(data.as_slice(), 1023, "test").is_err());
    }

    #[test]
    fn magic_byte_validator_checks_signatures_and_svg_scripts() {
        assert!(validate_magic_bytes(b"PK\x03\x04rest", ImportKind::ZipArchive).is_ok());
        assert!(validate_magic_bytes(b"NOTAZIP", ImportKind::ZipArchive).is_err());
        assert!(validate_magic_bytes(b"%PDF-1.7\n", ImportKind::Pdf).is_ok());
        assert!(validate_magic_bytes(b"MZ\x90\x00", ImportKind::Pdf).is_err());
        assert!(validate_magic_bytes(b"\x89PNG\r\n\x1a\n", ImportKind::Png).is_ok());
        assert!(validate_magic_bytes(b"<svg viewBox='0 0 10 10'></svg>", ImportKind::Svg).is_ok());
        assert!(
            validate_magic_bytes(b"<svg><script>alert(1)</script></svg>", ImportKind::Svg).is_err()
        );
    }
}
