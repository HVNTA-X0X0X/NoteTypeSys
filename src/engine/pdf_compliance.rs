//! Tagged PDF (ISO 32000-1 §14.7–14.8) structure tree builder and PDF/A-2b
//! (ISO 19005-2) archival metadata, XMP packet, and embedded sRGB ICC v2.1 profile.

#[cfg(test)]
use std::collections::BTreeMap;
use std::io::Write as _;

use chrono::{DateTime, Utc};
use lopdf::{Document, Object, ObjectId, Stream, StringFormat, dictionary};
use sha2::{Digest as _, Sha256};

/// Standard PDF structure element types emitted by the text document exporter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructRole {
    Document,
    H1,
    H2,
    H3,
    P,
    L,
    LI,
    LBody,
    Table,
    TR,
    TH,
    TD,
    Figure,
    Formula,
    Note,
    Link,
}

impl StructRole {
    #[inline]
    pub const fn pdf_name(self) -> &'static str {
        match self {
            Self::Document => "Document",
            Self::H1 => "H1",
            Self::H2 => "H2",
            Self::H3 => "H3",
            Self::P => "P",
            Self::L => "L",
            Self::LI => "LI",
            Self::LBody => "LBody",
            Self::Table => "Table",
            Self::TR => "TR",
            Self::TH => "TH",
            Self::TD => "TD",
            Self::Figure => "Figure",
            Self::Formula => "Formula",
            Self::Note => "Note",
            Self::Link => "Link",
        }
    }
}

/// Child entry inside a [`StructNode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StructChild {
    /// Another node index inside [`StructTree::nodes`].
    Elem(usize),
    /// A marked-content sequence (`MCID`) on 0-based `page`.
    Mcid { page: usize, mcid: i64 },
    /// A Link annotation reference (`OBJR`) on 0-based `page`.
    AnnotObjr { page: usize, annot_idx: usize },
}

/// One node in the logical structure tree being built during PDF export.
#[derive(Clone, Debug)]
pub struct StructNode {
    pub role: StructRole,
    pub parent: Option<usize>,
    pub children: Vec<StructChild>,
    pub alt: Option<String>,
}

/// In-memory logical structure tree (node `0` is always the `Document` root element).
#[derive(Clone, Debug)]
pub struct StructTree {
    pub nodes: Vec<StructNode>,
}

impl Default for StructTree {
    fn default() -> Self {
        Self {
            nodes: vec![StructNode {
                role: StructRole::Document,
                parent: None,
                children: Vec::new(),
                alt: None,
            }],
        }
    }
}

impl StructTree {
    /// Index of the root `Document` structure element.
    #[inline]
    pub const fn root(&self) -> usize {
        0
    }

    /// Add a new child structure element under `parent` and return its index.
    pub fn add_elem(&mut self, parent: usize, role: StructRole, alt: Option<String>) -> usize {
        let idx = self.nodes.len();
        self.nodes.push(StructNode {
            role,
            parent: Some(parent),
            children: Vec::new(),
            alt,
        });
        if let Some(p) = self.nodes.get_mut(parent) {
            p.children.push(StructChild::Elem(idx));
        }
        idx
    }

    /// Attach a marked-content sequence (`MCID`) on `page` to `elem`.
    pub fn add_mcid(&mut self, elem: usize, page: usize, mcid: i64) {
        if let Some(node) = self.nodes.get_mut(elem) {
            node.children.push(StructChild::Mcid { page, mcid });
        }
    }

    /// Attach an annotation `OBJR` reference on `page` to `elem`.
    pub fn add_annot_objr(&mut self, elem: usize, page: usize, annot_idx: usize) {
        if let Some(node) = self.nodes.get_mut(elem) {
            node.children
                .push(StructChild::AnnotObjr { page, annot_idx });
        }
    }
}

/// Write `/StructTreeRoot`, `/ParentTree`, `/MarkInfo`, `/Lang`, and `/ViewerPreferences`
/// into `doc`. Also sets `/Tabs /S` (and `/StructParents` when needed) on every page and
/// `/StructParent` on every referenced Link annotation.
pub fn write_struct_tree(
    doc: &mut Document,
    catalog_id: ObjectId,
    page_ids: &[ObjectId],
    page_annot_ids: &[Vec<ObjectId>],
    lang: &str,
    tree: &StructTree,
) {
    let root_id = doc.new_object_id();
    let ids: Vec<ObjectId> = tree.nodes.iter().map(|_| doc.new_object_id()).collect();

    // Per-page MCID -> StructElem id map.
    let mut page_mcids: Vec<Vec<(i64, ObjectId)>> = vec![Vec::new(); page_ids.len()];
    let mut annot_parents: Vec<(i64, ObjectId)> = Vec::new();
    let mut next_key = page_ids.len() as i64;

    for (idx, node) in tree.nodes.iter().enumerate() {
        let elem_id = ids[idx];
        let parent_id = node
            .parent
            .and_then(|p| ids.get(p).copied())
            .unwrap_or(root_id);

        let mut direct_pages: Vec<usize> = Vec::new();
        for child in &node.children {
            let p = match *child {
                StructChild::Elem(_) => continue,
                StructChild::Mcid { page, .. } | StructChild::AnnotObjr { page, .. } => page,
            };
            if p < page_ids.len() && !direct_pages.contains(&p) {
                direct_pages.push(p);
            }
        }
        let single_pg = match direct_pages.as_slice() {
            &[p] => Some(p),
            _ => None,
        };

        let mut kids: Vec<Object> = Vec::with_capacity(node.children.len());
        for child in &node.children {
            match *child {
                StructChild::Elem(c) => {
                    if let Some(&cid) = ids.get(c) {
                        kids.push(Object::Reference(cid));
                    }
                }
                StructChild::Mcid { page, mcid } => {
                    if page >= page_ids.len() {
                        continue;
                    }
                    page_mcids[page].push((mcid, elem_id));
                    if single_pg == Some(page) {
                        kids.push(Object::Integer(mcid));
                    } else {
                        kids.push(Object::Dictionary(dictionary! {
                            "Type" => "MCR",
                            "Pg" => page_ids[page],
                            "MCID" => mcid,
                        }));
                    }
                }
                StructChild::AnnotObjr { page, annot_idx } => {
                    let Some(&annot_id) = page_annot_ids
                        .get(page)
                        .and_then(|list| list.get(annot_idx))
                    else {
                        continue;
                    };
                    let sp_key = next_key;
                    next_key += 1;
                    if let Ok(annot_dict) = doc.get_dictionary_mut(annot_id) {
                        annot_dict.set("StructParent", sp_key);
                    }
                    annot_parents.push((sp_key, elem_id));
                    kids.push(Object::Dictionary(dictionary! {
                        "Type" => "OBJR",
                        "Obj" => annot_id,
                        "Pg" => page_ids[page],
                    }));
                }
            }
        }

        let mut dict = dictionary! {
            "Type" => "StructElem",
            "S" => Object::Name(node.role.pdf_name().as_bytes().to_vec()),
            "P" => parent_id,
        };
        if let Some(p) = single_pg {
            dict.set("Pg", page_ids[p]);
        }
        if let Some(alt) = node.alt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            dict.set("Alt", lopdf::text_string(alt));
        }
        match kids.len() {
            0 => {}
            1 => dict.set("K", kids.pop().unwrap()),
            _ => dict.set("K", kids),
        }
        doc.objects.insert(elem_id, Object::Dictionary(dict));
    }

    let mut nums: Vec<Object> = Vec::new();
    for (page_idx, &page_id) in page_ids.iter().enumerate() {
        if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
            page_dict.set("Tabs", "S");
            if !page_mcids[page_idx].is_empty() {
                page_dict.set("StructParents", page_idx as i64);
            }
        }
        let entries = &page_mcids[page_idx];
        if entries.is_empty() {
            continue;
        }
        let max_mcid = entries.iter().map(|(m, _)| *m).max().unwrap_or(0).max(0) as usize;
        let mut arr = vec![Object::Null; max_mcid + 1];
        for &(mcid, elem_id) in entries {
            if let Ok(slot) = usize::try_from(mcid)
                && slot < arr.len()
            {
                arr[slot] = Object::Reference(elem_id);
            }
        }
        nums.push(Object::Integer(page_idx as i64));
        nums.push(Object::Array(arr));
    }
    for (sp_key, elem_id) in annot_parents {
        nums.push(Object::Integer(sp_key));
        nums.push(Object::Reference(elem_id));
    }

    let parent_tree_id = doc.add_object(dictionary! { "Nums" => nums });
    let doc_elem_id = ids[tree.root()];
    doc.objects.insert(
        root_id,
        Object::Dictionary(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => doc_elem_id,
            "ParentTree" => parent_tree_id,
            "ParentTreeNextKey" => next_key,
        }),
    );

    if let Ok(catalog) = doc.get_dictionary_mut(catalog_id) {
        catalog.set("StructTreeRoot", root_id);
        catalog.set("MarkInfo", dictionary! { "Marked" => true });
        let lang_clean = if lang.trim().is_empty() {
            "en"
        } else {
            lang.trim()
        };
        catalog.set("Lang", lopdf::text_string(lang_clean));
        catalog.set(
            "ViewerPreferences",
            dictionary! { "DisplayDocTitle" => true },
        );
    }
}

/// Metadata written to both `/Info` and the XMP packet for PDF/A-2b conformance.
#[derive(Clone, Debug)]
pub struct PdfAMeta<'a> {
    pub title: &'a str,
    pub author: &'a str,
    pub subject: &'a str,
    pub keywords: &'a str,
    pub producer: &'a str,
    pub creator_tool: &'a str,
    pub lang: &'a str,
    pub timestamp_utc: DateTime<Utc>,
}

/// Format a UTC timestamp as a PDF date string (`D:YYYYMMDDHHMMSSZ`).
pub fn pdf_date_utc(dt: DateTime<Utc>) -> String {
    dt.format("D:%Y%m%d%H%M%SZ").to_string()
}

fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Build an uncompressed UTF-8 XMP metadata packet (with optional `pdfaid:part=2`,
/// `pdfaid:conformance=B` identification for PDF/A-2b).
pub fn xmp_packet(meta: &PdfAMeta<'_>, pdf_a_2b: bool) -> String {
    let iso_dt = meta.timestamp_utc.format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let lang = if meta.lang.trim().is_empty() {
        "x-default"
    } else {
        meta.lang.trim()
    };
    let mut s = String::with_capacity(1400);
    s.push_str("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n");
    s.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n");
    s.push_str("<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");

    // Dublin Core description
    s.push_str(
        "  <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n",
    );
    s.push_str("    <dc:format>application/pdf</dc:format>\n");
    s.push_str("    <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">");
    s.push_str(&xml_escape(meta.title.trim()));
    s.push_str("</rdf:li></rdf:Alt></dc:title>\n");
    if !meta.author.trim().is_empty() {
        s.push_str("    <dc:creator><rdf:Seq><rdf:li>");
        s.push_str(&xml_escape(meta.author.trim()));
        s.push_str("</rdf:li></rdf:Seq></dc:creator>\n");
    }
    if !meta.subject.trim().is_empty() {
        s.push_str("    <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">");
        s.push_str(&xml_escape(meta.subject.trim()));
        s.push_str("</rdf:li></rdf:Alt></dc:description>\n");
    }
    s.push_str("    <dc:language><rdf:Bag><rdf:li>");
    s.push_str(&xml_escape(lang));
    s.push_str("</rdf:li></rdf:Bag></dc:language>\n");
    s.push_str("  </rdf:Description>\n");

    // PDF properties
    s.push_str("  <rdf:Description rdf:about=\"\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">\n");
    s.push_str("    <pdf:Producer>");
    s.push_str(&xml_escape(meta.producer.trim()));
    s.push_str("</pdf:Producer>\n");
    if !meta.keywords.trim().is_empty() {
        s.push_str("    <pdf:Keywords>");
        s.push_str(&xml_escape(meta.keywords.trim()));
        s.push_str("</pdf:Keywords>\n");
    }
    s.push_str("  </rdf:Description>\n");

    // XMP basic properties
    s.push_str("  <rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n");
    s.push_str("    <xmp:CreatorTool>");
    s.push_str(&xml_escape(meta.creator_tool.trim()));
    s.push_str("</xmp:CreatorTool>\n");
    s.push_str("    <xmp:CreateDate>");
    s.push_str(&iso_dt);
    s.push_str("</xmp:CreateDate>\n");
    s.push_str("    <xmp:ModifyDate>");
    s.push_str(&iso_dt);
    s.push_str("</xmp:ModifyDate>\n");
    s.push_str("  </rdf:Description>\n");

    // PDF/A identification
    if pdf_a_2b {
        s.push_str(
            "  <rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n",
        );
        s.push_str("    <pdfaid:part>2</pdfaid:part>\n");
        s.push_str("    <pdfaid:conformance>B</pdfaid:conformance>\n");
        s.push_str("  </rdf:Description>\n");
    }

    s.push_str("</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>\n");
    s
}

#[inline]
fn s15fixed16(v: f64) -> [u8; 4] {
    ((v * 65536.0).round() as i32).to_be_bytes()
}

fn push_xyz_tag(buf: &mut Vec<u8>, x: f64, y: f64, z: f64) {
    buf.extend_from_slice(b"XYZ ");
    buf.extend_from_slice(&[0; 4]);
    buf.extend_from_slice(&s15fixed16(x));
    buf.extend_from_slice(&s15fixed16(y));
    buf.extend_from_slice(&s15fixed16(z));
}

fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

/// Build a self-contained, spec-compliant ICC v2.1.0 sRGB IEC 61966-2.1 display profile.
/// Uses Bradford D65→D50 primaries and a 256-entry exact IEC 61966-2.1 transfer curve.
pub fn srgb_icc_profile() -> Vec<u8> {
    let mut tags_data: Vec<(&[u8; 4], Vec<u8>)> = Vec::with_capacity(8);

    // 1. desc (textDescriptionType)
    let desc_ascii = b"sRGB IEC61966-2.1\0";
    let mut desc = Vec::with_capacity(90 + desc_ascii.len());
    desc.extend_from_slice(b"desc");
    desc.extend_from_slice(&[0; 4]);
    desc.extend_from_slice(&(desc_ascii.len() as u32).to_be_bytes());
    desc.extend_from_slice(desc_ascii);
    // Unicode language code (4) + Unicode count (4)
    desc.extend_from_slice(&[0; 8]);
    // ScriptCode code (2) + count (1) + 67-byte string
    desc.extend_from_slice(&[0; 70]);
    tags_data.push((b"desc", desc));

    // 2. cprt (textType)
    let cprt_ascii = b"Public Domain\0";
    let mut cprt = Vec::with_capacity(8 + cprt_ascii.len());
    cprt.extend_from_slice(b"text");
    cprt.extend_from_slice(&[0; 4]);
    cprt.extend_from_slice(cprt_ascii);
    tags_data.push((b"cprt", cprt));

    // 3. wtpt (D65 media white point)
    let mut wtpt = Vec::with_capacity(20);
    push_xyz_tag(&mut wtpt, 0.95045, 1.0, 1.08905);
    tags_data.push((b"wtpt", wtpt));

    // 4. bkpt (black point)
    let mut bkpt = Vec::with_capacity(20);
    push_xyz_tag(&mut bkpt, 0.0, 0.0, 0.0);
    tags_data.push((b"bkpt", bkpt));

    // 5-7. D65 -> D50 Bradford-adapted sRGB primaries
    let mut r_xyz = Vec::with_capacity(20);
    push_xyz_tag(&mut r_xyz, 0.43607, 0.22249, 0.01392);
    tags_data.push((b"rXYZ", r_xyz));

    let mut g_xyz = Vec::with_capacity(20);
    push_xyz_tag(&mut g_xyz, 0.38515, 0.71687, 0.09708);
    tags_data.push((b"gXYZ", g_xyz));

    let mut b_xyz = Vec::with_capacity(20);
    push_xyz_tag(&mut b_xyz, 0.14307, 0.06061, 0.71410);
    tags_data.push((b"bXYZ", b_xyz));

    // 8. Shared 256-entry IEC 61966-2.1 sRGB tone reproduction curve (rTRC, gTRC, bTRC)
    let mut curv = Vec::with_capacity(12 + 256 * 2);
    curv.extend_from_slice(b"curv");
    curv.extend_from_slice(&[0; 4]);
    curv.extend_from_slice(&256u32.to_be_bytes());
    for i in 0..256usize {
        let x = i as f64 / 255.0;
        let y = if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        };
        let q = (y.clamp(0.0, 1.0) * 65535.0).round() as u16;
        curv.extend_from_slice(&q.to_be_bytes());
    }
    tags_data.push((b"rTRC", curv));

    // 10 tag table entries: 7 unique + rTRC, gTRC, bTRC sharing the same curv payload
    const TAG_COUNT: u32 = 10;
    let table_end = 128 + 4 + (TAG_COUNT as usize) * 12;
    let mut body = Vec::with_capacity(1024);
    let mut entries: Vec<(&[u8; 4], u32, u32)> = Vec::with_capacity(TAG_COUNT as usize);
    let mut trc_loc = (0u32, 0u32);
    for (sig, payload) in &tags_data {
        pad4(&mut body);
        let offset = (table_end + body.len()) as u32;
        let len = payload.len() as u32;
        body.extend_from_slice(payload);
        entries.push((sig, offset, len));
        if *sig == b"rTRC" {
            trc_loc = (offset, len);
        }
    }
    entries.push((b"gTRC", trc_loc.0, trc_loc.1));
    entries.push((b"bTRC", trc_loc.0, trc_loc.1));
    pad4(&mut body);

    let total_size = table_end + body.len();
    let mut out = Vec::with_capacity(total_size);
    // 128-byte ICC v2.1.0 header
    out.resize(128, 0);
    out[0..4].copy_from_slice(&(total_size as u32).to_be_bytes());
    out[4..8].copy_from_slice(b"none"); // CMM type
    out[8..12].copy_from_slice(&0x0210_0000u32.to_be_bytes()); // ICC v2.1.0
    out[12..16].copy_from_slice(b"mntr"); // Display device class
    out[16..20].copy_from_slice(b"RGB "); // Data colour space
    out[20..24].copy_from_slice(b"XYZ "); // Profile connection space
    // Date/time: 2026-01-01 00:00:00
    out[24..26].copy_from_slice(&2026u16.to_be_bytes());
    out[26..28].copy_from_slice(&1u16.to_be_bytes());
    out[28..30].copy_from_slice(&1u16.to_be_bytes());
    out[36..40].copy_from_slice(b"acsp"); // Profile file signature
    out[48..52].copy_from_slice(b"NTS "); // Device manufacturer
    out[64..68].copy_from_slice(&0u32.to_be_bytes()); // Perceptual rendering intent
    // PCS illuminant: D50 (0.9642, 1.0000, 0.8249)
    out[68..72].copy_from_slice(&0x0000_F6D6u32.to_be_bytes());
    out[72..76].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    out[76..80].copy_from_slice(&0x0000_D32Du32.to_be_bytes());
    out[80..84].copy_from_slice(b"NTS "); // Profile creator

    // Tag table
    out.extend_from_slice(&TAG_COUNT.to_be_bytes());
    for (sig, offset, len) in entries {
        out.extend_from_slice(sig);
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&len.to_be_bytes());
    }
    out.extend_from_slice(&body);
    debug_assert_eq!(out.len(), total_size);
    out
}

fn flate_compress(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(raw).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

/// Apply PDF/A-2b conformance structures to `doc`: PDF 1.7 header, matching `/Info` and
/// uncompressed XMP metadata (`pdfaid:part=2`, `pdfaid:conformance=B`), embedded sRGB
/// `/OutputIntents` ICC profile, trailer `/ID`, and no `/Encrypt`.
pub fn apply_pdfa_2b(
    doc: &mut Document,
    catalog_id: ObjectId,
    info_id: ObjectId,
    meta: &PdfAMeta<'_>,
    seed_bytes: &[u8],
) -> Result<(), String> {
    doc.version = "1.7".to_owned();
    doc.trailer.remove(b"Encrypt");

    let pdf_dt = pdf_date_utc(meta.timestamp_utc);
    if let Ok(info) = doc.get_dictionary_mut(info_id) {
        info.set("Producer", Object::string_literal(meta.producer.as_bytes()));
        info.set(
            "Creator",
            Object::string_literal(meta.creator_tool.as_bytes()),
        );
        info.set("CreationDate", Object::string_literal(pdf_dt.as_bytes()));
        info.set("ModDate", Object::string_literal(pdf_dt.as_bytes()));
    }

    // XMP metadata MUST be uncompressed per ISO 19005-2 §6.6.2.1.
    let xmp_bytes = xmp_packet(meta, true).into_bytes();
    let mut xmp_stream = Stream::new(
        dictionary! {
            "Type" => "Metadata",
            "Subtype" => "XML",
        },
        xmp_bytes,
    );
    xmp_stream.allows_compression = false;
    let xmp_id = doc.add_object(xmp_stream);

    // Embedded sRGB ICC v2.1 output intent profile.
    let icc_raw = srgb_icc_profile();
    let icc_zip = flate_compress(&icc_raw)?;
    let mut icc_stream = Stream::new(
        dictionary! {
            "N" => 3,
            "Alternate" => "DeviceRGB",
            "Filter" => "FlateDecode",
        },
        icc_zip,
    );
    icc_stream.allows_compression = false;
    let icc_id = doc.add_object(icc_stream);

    let intent = dictionary! {
        "Type" => "OutputIntent",
        "S" => "GTS_PDFA1",
        "OutputConditionIdentifier" => Object::string_literal("sRGB IEC61966-2.1"),
        "RegistryName" => Object::string_literal("http://www.color.org"),
        "Info" => Object::string_literal("sRGB IEC61966-2.1"),
        "DestOutputProfile" => icc_id,
    };

    let catalog = doc
        .get_dictionary_mut(catalog_id)
        .map_err(|e| e.to_string())?;
    catalog.set("Metadata", xmp_id);
    catalog.set("OutputIntents", vec![Object::Dictionary(intent)]);

    let mut hasher = Sha256::new();
    hasher.update(seed_bytes);
    hasher.update(b"\0");
    hasher.update(meta.title.as_bytes());
    hasher.update(b"\0");
    hasher.update(meta.timestamp_utc.timestamp().to_le_bytes());
    let digest = hasher.finalize();
    let id = digest[..16].to_vec();
    doc.trailer.set(
        "ID",
        vec![
            Object::String(id.clone(), StringFormat::Hexadecimal),
            Object::String(id, StringFormat::Hexadecimal),
        ],
    );
    Ok(())
}

/// Summary of a Tagged PDF / PDF/A-2b validation pass (used in tests).
#[cfg(test)]
#[derive(Debug, Default)]
pub struct ComplianceReport {
    pub page_count: usize,
    pub roles: BTreeMap<String, usize>,
    pub has_alt_on_figure: bool,
    pub has_alt_on_formula: bool,
    pub has_link_objr: bool,
    pub artifact_count: usize,
    pub embedded_fonts: usize,
    pub xmp_len: usize,
    pub icc_len: usize,
}

#[cfg(test)]
fn check_xml_well_formed(xml: &str) -> Result<(), String> {
    let body = xml
        .split_once("?>")
        .map_or(xml, |(_, rest)| rest)
        .rsplit_once("<?xpacket")
        .map_or(xml, |(head, _)| head);
    roxmltree::Document::parse(body.trim())
        .map(|_| ())
        .map_err(|e| format!("Invalid XMP XML: {e}"))
}

/// Validate Tagged PDF structure and (when `expect_pdfa` is true) core PDF/A-2b invariants.
#[cfg(test)]
pub fn validate_tagged_pdfa(bytes: &[u8], expect_pdfa: bool) -> Result<ComplianceReport, String> {
    // Header & binary comment (>= 4 bytes >= 0x80 on line 2).
    if !bytes.starts_with(b"%PDF-1.7") {
        return Err("PDF header is not %PDF-1.7".into());
    }
    let line2_start = bytes
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("Missing header newline")?
        + 1;
    let line2_end = bytes[line2_start..]
        .iter()
        .position(|&b| b == b'\n' || b == b'\r')
        .map_or(bytes.len(), |n| line2_start + n);
    let binary_bytes = bytes[line2_start..line2_end]
        .iter()
        .filter(|&&b| b >= 0x80)
        .count();
    if binary_bytes < 4 {
        return Err(format!(
            "Expected >=4 binary header bytes, got {binary_bytes}"
        ));
    }

    let doc = Document::load_mem(bytes).map_err(|e| format!("Failed to parse PDF: {e}"))?;
    let catalog = doc.catalog().map_err(|e| e.to_string())?;

    let mark_info = catalog
        .get(b"MarkInfo")
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_dict())
        .map_err(|_| "Missing /MarkInfo")?;
    if mark_info.get(b"Marked").and_then(Object::as_bool).ok() != Some(true) {
        return Err("/MarkInfo /Marked is not true".into());
    }
    if !catalog.has(b"Lang") {
        return Err("Missing catalog /Lang".into());
    }

    let struct_root = catalog
        .get(b"StructTreeRoot")
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_dict())
        .map_err(|_| "Missing /StructTreeRoot")?;
    if !struct_root.has(b"ParentTree") {
        return Err("Missing /StructTreeRoot /ParentTree".into());
    }

    let mut report = ComplianceReport::default();
    let mut visited = std::collections::HashSet::new();
    let mut stack: Vec<ObjectId> = Vec::new();
    if let Ok(k) = struct_root.get(b"K") {
        match k {
            Object::Reference(id) => stack.push(*id),
            Object::Array(arr) => {
                for item in arr {
                    if let Ok(id) = item.as_reference() {
                        stack.push(id);
                    }
                }
            }
            _ => {}
        }
    }
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Ok(d) = doc.get_dictionary(id) else {
            continue;
        };
        if let Ok(s) = d.get(b"S").and_then(Object::as_name) {
            let role = String::from_utf8_lossy(s).into_owned();
            *report.roles.entry(role.clone()).or_default() += 1;
            if role == "Figure" && d.has(b"Alt") {
                report.has_alt_on_figure = true;
            }
            if role == "Formula" && d.has(b"Alt") {
                report.has_alt_on_formula = true;
            }
            if role == "Link" {
                let has_objr = match d.get(b"K") {
                    Ok(Object::Dictionary(kd)) => {
                        kd.get(b"Type").and_then(Object::as_name).ok() == Some(b"OBJR")
                    }
                    Ok(Object::Array(arr)) => arr.iter().any(|it| {
                        it.as_dict().ok().is_some_and(|kd| {
                            kd.get(b"Type").and_then(Object::as_name).ok() == Some(b"OBJR")
                        })
                    }),
                    _ => false,
                };
                if has_objr {
                    report.has_link_objr = true;
                }
            }
        }
        if let Ok(k) = d.get(b"K") {
            match k {
                Object::Reference(cid) => stack.push(*cid),
                Object::Array(arr) => {
                    for item in arr {
                        if let Ok(cid) = item.as_reference() {
                            stack.push(cid);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let pages = doc.get_pages();
    report.page_count = pages.len();
    for (&page_no, &page_id) in &pages {
        let pdict = doc.get_dictionary(page_id).map_err(|e| e.to_string())?;
        if pdict.get(b"Tabs").and_then(Object::as_name).ok() != Some(b"S") {
            return Err(format!("Page {page_no} missing /Tabs /S"));
        }
        let content_bytes = doc.get_page_content(page_id);
        let content = lopdf::content::Content::decode(&content_bytes)
            .map_err(|e| format!("Page {page_no} content parse failed: {e}"))?;
        let mut depth: i32 = 0;
        for op in &content.operations {
            match op.operator.as_str() {
                "BMC" => {
                    depth += 1;
                    if op.operands.first().and_then(|o| o.as_name().ok()) == Some(b"Artifact") {
                        report.artifact_count += 1;
                    }
                }
                "BDC" => depth += 1,
                "EMC" => {
                    depth -= 1;
                    if depth < 0 {
                        return Err(format!("Page {page_no} has extra EMC"));
                    }
                }
                _ => {}
            }
        }
        if depth != 0 {
            return Err(format!(
                "Page {page_no} has unclosed BDC/BMC (depth={depth})"
            ));
        }

        if expect_pdfa {
            // Every Link annotation must set Print flag (bit 3 = 4).
            if let Ok(annots) = pdict
                .get(b"Annots")
                .and_then(|o| doc.dereference(o))
                .and_then(|(_, o)| o.as_array())
            {
                for a in annots {
                    let ad = doc
                        .dereference(a)
                        .and_then(|(_, o)| o.as_dict())
                        .map_err(|_| "Bad annot")?;
                    if ad.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Link") {
                        let flags = ad.get(b"F").and_then(Object::as_i64).unwrap_or(0);
                        if flags & 4 == 0 {
                            return Err(format!(
                                "Page {page_no} Link annotation missing Print flag (/F 4)"
                            ));
                        }
                    }
                }
            }

            // Every referenced font must be embedded.
            let res = doc
                .dereference(pdict.get(b"Resources").map_err(|_| "Missing /Resources")?)
                .and_then(|(_, o)| o.as_dict())
                .map_err(|_| "Bad /Resources")?;
            if let Ok(fonts) = res
                .get(b"Font")
                .and_then(|o| doc.dereference(o))
                .and_then(|(_, o)| o.as_dict())
            {
                for (fname, fref) in fonts.iter() {
                    let fd = doc
                        .dereference(fref)
                        .and_then(|(_, o)| o.as_dict())
                        .map_err(|_| "Bad font dict")?;
                    let target_dict =
                        if fd.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Type0") {
                            let desc_arr = fd
                                .get(b"DescendantFonts")
                                .and_then(|o| doc.dereference(o))
                                .and_then(|(_, o)| o.as_array())
                                .map_err(|_| "Type0 font missing DescendantFonts")?;
                            doc.dereference(&desc_arr[0])
                                .and_then(|(_, o)| o.as_dict())
                                .map_err(|_| "Bad descendant font")?
                        } else {
                            fd
                        };
                    let descriptor = target_dict
                        .get(b"FontDescriptor")
                        .and_then(|o| doc.dereference(o))
                        .and_then(|(_, o)| o.as_dict())
                        .map_err(|_| {
                            format!(
                                "Font {} missing /FontDescriptor (unembedded)",
                                String::from_utf8_lossy(fname)
                            )
                        })?;
                    let embedded = descriptor.has(b"FontFile")
                        || descriptor.has(b"FontFile2")
                        || descriptor.has(b"FontFile3");
                    if !embedded {
                        return Err(format!(
                            "Font {} is not embedded",
                            String::from_utf8_lossy(fname)
                        ));
                    }
                    report.embedded_fonts += 1;
                }
            }
        }
    }

    if expect_pdfa {
        if doc.trailer.has(b"Encrypt") {
            return Err("PDF/A forbids /Encrypt".into());
        }
        let ids = doc
            .trailer
            .get(b"ID")
            .and_then(Object::as_array)
            .map_err(|_| "PDF/A requires trailer /ID")?;
        if ids.len() != 2
            || ids
                .iter()
                .any(|o| o.as_str().ok().is_none_or(<[u8]>::is_empty))
        {
            return Err("Trailer /ID must hold two non-empty byte strings".into());
        }

        // Uncompressed XMP metadata stream
        let xmp_stream = catalog
            .get(b"Metadata")
            .and_then(|o| doc.dereference(o))
            .and_then(|(_, o)| o.as_stream())
            .map_err(|_| "PDF/A requires catalog /Metadata stream")?;
        if xmp_stream.dict.has(b"Filter") {
            return Err("PDF/A XMP /Metadata stream must be uncompressed".into());
        }
        let xmp_text =
            std::str::from_utf8(&xmp_stream.content).map_err(|_| "XMP stream is not UTF-8")?;
        check_xml_well_formed(xmp_text)?;
        if !xmp_text.contains("<pdfaid:part>2</pdfaid:part>")
            || !xmp_text.contains("<pdfaid:conformance>B</pdfaid:conformance>")
        {
            return Err("XMP missing pdfaid:part=2 or pdfaid:conformance=B".into());
        }
        report.xmp_len = xmp_stream.content.len();

        // OutputIntents with valid ICC profile
        let intents = catalog
            .get(b"OutputIntents")
            .and_then(|o| doc.dereference(o))
            .and_then(|(_, o)| o.as_array())
            .map_err(|_| "PDF/A requires /OutputIntents")?;
        let intent = intents
            .first()
            .and_then(|o| doc.dereference(o).ok())
            .and_then(|(_, o)| o.as_dict().ok())
            .ok_or("Empty /OutputIntents")?;
        if intent.get(b"S").and_then(Object::as_name).ok() != Some(b"GTS_PDFA1") {
            return Err("/OutputIntent /S must be /GTS_PDFA1".into());
        }
        let icc_stream = intent
            .get(b"DestOutputProfile")
            .and_then(|o| doc.dereference(o))
            .and_then(|(_, o)| o.as_stream())
            .map_err(|_| "Missing /DestOutputProfile")?;
        let icc_raw = if icc_stream.dict.has(b"Filter") {
            icc_stream
                .decompressed_content()
                .map_err(|e| e.to_string())?
        } else {
            icc_stream.content.clone()
        };
        if icc_raw.len() < 128 || &icc_raw[36..40] != b"acsp" {
            return Err("Invalid ICC profile header".into());
        }
        let declared_size =
            u32::from_be_bytes([icc_raw[0], icc_raw[1], icc_raw[2], icc_raw[3]]) as usize;
        if declared_size != icc_raw.len() {
            return Err(format!(
                "ICC declared size {declared_size} != actual {}",
                icc_raw.len()
            ));
        }
        report.icc_len = icc_raw.len();
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_icc_profile_has_valid_header_and_tags() {
        let icc = srgb_icc_profile();
        assert!(icc.len() > 600);
        assert!(icc.len().is_multiple_of(4));
        let declared = u32::from_be_bytes([icc[0], icc[1], icc[2], icc[3]]) as usize;
        assert_eq!(declared, icc.len());
        assert_eq!(&icc[8..12], &0x0210_0000u32.to_be_bytes());
        assert_eq!(&icc[12..16], b"mntr");
        assert_eq!(&icc[16..20], b"RGB ");
        assert_eq!(&icc[20..24], b"XYZ ");
        assert_eq!(&icc[36..40], b"acsp");
        // D50 illuminant in header
        assert_eq!(&icc[68..72], &0x0000_F6D6u32.to_be_bytes());
        assert_eq!(&icc[72..76], &0x0001_0000u32.to_be_bytes());
        assert_eq!(&icc[76..80], &0x0000_D32Du32.to_be_bytes());

        let count = u32::from_be_bytes([icc[128], icc[129], icc[130], icc[131]]);
        assert_eq!(count, 10);
        let mut seen = Vec::new();
        let mut curv_offset = None;
        for i in 0..count as usize {
            let base = 132 + i * 12;
            let sig = &icc[base..base + 4];
            let offset =
                u32::from_be_bytes([icc[base + 4], icc[base + 5], icc[base + 6], icc[base + 7]])
                    as usize;
            let len =
                u32::from_be_bytes([icc[base + 8], icc[base + 9], icc[base + 10], icc[base + 11]])
                    as usize;
            assert!(offset.is_multiple_of(4), "unaligned tag offset");
            assert!(offset + len <= icc.len(), "tag overflows profile");
            seen.push(std::str::from_utf8(sig).unwrap().to_owned());
            if sig == b"rTRC" {
                curv_offset = Some(offset);
            }
        }
        for req in [
            "desc", "cprt", "wtpt", "bkpt", "rXYZ", "gXYZ", "bXYZ", "rTRC", "gTRC", "bTRC",
        ] {
            assert!(seen.iter().any(|s| s == req), "missing tag {req}");
        }
        let c = curv_offset.unwrap();
        assert_eq!(&icc[c..c + 4], b"curv");
        let n = u32::from_be_bytes([icc[c + 8], icc[c + 9], icc[c + 10], icc[c + 11]]);
        assert_eq!(n, 256);
        let first = u16::from_be_bytes([icc[c + 12], icc[c + 13]]);
        let last = u16::from_be_bytes([icc[c + 12 + 255 * 2], icc[c + 12 + 255 * 2 + 1]]);
        assert_eq!(first, 0);
        assert_eq!(last, 65535);
    }
}
