//! Pure-Rust Zotero / BibTeX (`.bib`) Citation Manager (APA, IEEE, MLA, Chicago).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CitationStyle {
    #[default]
    Apa,
    Ieee,
    Mla,
    Chicago,
}

impl CitationStyle {
    pub const ALL: [Self; 4] = [Self::Apa, Self::Ieee, Self::Mla, Self::Chicago];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Apa => "APA 7th",
            Self::Ieee => "IEEE",
            Self::Mla => "MLA 9th",
            Self::Chicago => "Chicago",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BibEntry {
    pub entry_type: String,
    pub key: String,
    pub fields: BTreeMap<String, String>,
}

impl BibEntry {
    pub fn field(&self, name: &str) -> &str {
        self.fields
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn format_inline(&self, style: CitationStyle, ieee_index: usize) -> String {
        let author = self.field("author");
        let first_surname = author
            .split(" and ")
            .next()
            .unwrap_or("Anon")
            .split(',')
            .next()
            .and_then(|p| p.split_whitespace().last())
            .unwrap_or("Anon");
        let year = self.field("year");
        match style {
            CitationStyle::Apa | CitationStyle::Chicago => {
                if year.is_empty() {
                    format!("({first_surname})")
                } else {
                    format!("({first_surname}, {year})")
                }
            }
            CitationStyle::Ieee => format!("[{ieee_index}]"),
            CitationStyle::Mla => format!("({first_surname})"),
        }
    }

    pub fn format_reference(&self, style: CitationStyle, ieee_index: usize) -> String {
        let author = self.field("author");
        let title = self.field("title");
        let year = self.field("year");
        let venue = if !self.field("journal").is_empty() {
            self.field("journal")
        } else if !self.field("booktitle").is_empty() {
            self.field("booktitle")
        } else {
            self.field("publisher")
        };
        match style {
            CitationStyle::Apa => format!("{author} ({year}). {title}. {venue}."),
            CitationStyle::Ieee => {
                format!("[{ieee_index}] {author}, \"{title},\" {venue}, {year}.")
            }
            CitationStyle::Mla => format!("{author}. \"{title}.\" {venue}, {year}."),
            CitationStyle::Chicago => format!("{author}. {year}. \"{title}.\" {venue}."),
        }
    }
}

/// Parse a BibTeX `.bib` library (exported from Zotero, JabRef, Google Scholar, or arXiv).
pub fn parse_bibtex(raw: &str) -> Vec<BibEntry> {
    let mut entries = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    let n = bytes.len();

    while i < n {
        if bytes[i] != b'@' {
            i += 1;
            continue;
        }
        i += 1;
        let t_start = i;
        while i < n && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let entry_type = raw[t_start..i].to_ascii_lowercase();
        while i < n && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n || bytes[i] != b'{' {
            continue;
        }
        i += 1;
        let body_start = i;
        let mut depth = 1i32;
        while i < n && depth > 0 {
            match bytes[i] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        if depth != 0 || i <= body_start {
            continue;
        }
        let body = &raw[body_start..i - 1];
        if let Some((key_raw, rest)) = body.split_once(',') {
            let key = key_raw.trim().to_owned();
            if key.is_empty() {
                continue;
            }
            let fields = parse_bib_fields(rest);
            entries.push(BibEntry {
                entry_type,
                key,
                fields,
            });
        }
    }
    entries
}

fn parse_bib_fields(src: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let n = bytes.len();
    while i < n {
        while i < n && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        let k_start = i;
        while i < n && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-') {
            i += 1;
        }
        let key = src[k_start..i].trim().to_ascii_lowercase();
        while i < n && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n || bytes[i] != b'=' {
            while i < n && bytes[i] != b',' {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < n && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n {
            break;
        }
        let val = if bytes[i] == b'{' {
            i += 1;
            let vs = i;
            let mut d = 1i32;
            while i < n && d > 0 {
                if bytes[i] == b'{' {
                    d += 1;
                } else if bytes[i] == b'}' {
                    d -= 1;
                }
                i += 1;
            }
            src[vs..i.saturating_sub(1)].trim().to_owned()
        } else if bytes[i] == b'"' {
            i += 1;
            let vs = i;
            while i < n && bytes[i] != b'"' {
                i += 1;
            }
            let out = src[vs..i].trim().to_owned();
            if i < n {
                i += 1;
            }
            out
        } else {
            let vs = i;
            while i < n && bytes[i] != b',' {
                i += 1;
            }
            src[vs..i].trim().to_owned()
        };
        if !key.is_empty() {
            map.insert(key, val);
        }
    }
    map
}

/// Resolve `[@key]` markers in `text` and append a formatted `## References` bibliography.
pub fn resolve_citations_in_text(
    text: &str,
    entries: &[BibEntry],
    style: CitationStyle,
) -> (String, String) {
    let mut out = text.to_owned();
    let mut cited_keys: Vec<usize> = Vec::new();
    for (idx, e) in entries.iter().enumerate() {
        let marker = format!("[@{}]", e.key);
        if out.contains(&marker) {
            cited_keys.push(idx);
            let num = cited_keys.len();
            out = out.replace(&marker, &e.format_inline(style, num));
        }
    }
    let mut bib = String::new();
    for (pos, &idx) in cited_keys.iter().enumerate() {
        if pos > 0 {
            bib.push('\n');
        }
        bib.push_str(&entries[idx].format_reference(style, pos + 1));
    }
    (out, bib)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bibtex_and_formats_apa_ieee() {
        let bib = r#"@article{vaswani2017, author={Vaswani, Ashish and Shazeer, Noam}, title={Attention Is All You Need}, journal={NeurIPS}, year={2017}}"#;
        let entries = parse_bibtex(bib);
        assert_eq!(entries.len(), 1);
        let (txt, refs) =
            resolve_citations_in_text("Transformers [@vaswani2017].", &entries, CitationStyle::Apa);
        assert_eq!(txt, "Transformers (Vaswani, 2017).");
        assert!(refs.contains("Attention Is All You Need"));
    }
}
