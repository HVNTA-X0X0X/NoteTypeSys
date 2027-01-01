//! Digital signatures in PDF files (ISO 32000-1 §12.8, `adbe.pkcs7.detached`).
//!
//! The keys and certificates belong to Windows: signing uses a certificate from the user's personal
//! certificate store, and private keys never pass through this program. People without a certificate
//! can have Windows make one for them. Such a certificate proves that a file was not changed after
//! signing, but nobody else vouches for the name in it, and checking says so.

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat, dictionary};

/// A certificate in the user's store that can sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub issuer: String,
    /// Last day on which it is valid, as `YYYY-MM-DD`.
    pub until: String,
    pub thumbprint: [u8; 20],
}

impl Identity {
    /// Made on this computer instead of issued by an authority.
    pub fn self_made(&self) -> bool {
        self.name == self.issuer
    }
}

#[derive(Clone, Debug, Default)]
pub struct SignOptions {
    pub reason: String,
    pub place: String,
    /// Draw a box with name and date on the last page.
    pub visible: bool,
}

/// What a check of one signature found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub signer: String,
    pub issuer: String,
    /// Date and time that the signer's computer gave, as `YYYY-MM-DD HH:MM`.
    pub when: String,
    /// The signed part of the file is exactly as it was when it was signed.
    pub intact: bool,
    /// Something was added to the file after this signature.
    pub added_later: bool,
    /// Windows trusts whoever issued the certificate.
    pub trusted: bool,
}

impl Checked {
    pub fn verdict(&self) -> &'static str {
        match (self.intact, self.added_later, self.trusted) {
            (false, _, _) => "Changed after signing, or damaged. Do not rely on it.",
            (true, true, true) => "Valid. Something was added to the file after signing.",
            (true, true, false) => {
                "The signed part is unchanged, but something was added after signing, and Windows \
                 does not know who issued the certificate."
            }
            (true, false, true) => "Valid and unchanged since signing.",
            (true, false, false) => {
                "Unchanged since signing. Windows does not know who issued the certificate, so the \
                 name is not confirmed."
            }
        }
    }
}

/// Room for the signature and its certificates, in bytes.
const ROOM: usize = 24 * 1024;

// ------------------------------------------------------------------------------------------------
// Writing
// ------------------------------------------------------------------------------------------------

fn write_name(out: &mut Vec<u8>, name: &[u8]) {
    out.push(b'/');
    for &b in name {
        if b.is_ascii_graphic() && !b"()<>[]{}/%#".contains(&b) {
            out.push(b);
        } else {
            out.extend(format!("#{b:02X}").bytes());
        }
    }
}

fn write_object(out: &mut Vec<u8>, o: &Object) {
    match o {
        Object::Null => out.extend(b"null"),
        Object::Boolean(b) => out.extend(b.to_string().bytes()),
        Object::Integer(i) => out.extend(i.to_string().bytes()),
        Object::Real(r) => out.extend(format!("{r}").bytes()),
        Object::Name(n) => write_name(out, n),
        Object::String(s, _) => {
            out.push(b'<');
            out.extend(s.iter().flat_map(|b| format!("{b:02X}").into_bytes()));
            out.push(b'>');
        }
        Object::Array(a) => {
            out.push(b'[');
            for (i, o) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write_object(out, o);
            }
            out.push(b']');
        }
        Object::Dictionary(d) => write_dictionary(out, d),
        Object::Stream(s) => {
            write_dictionary(out, &s.dict);
            out.extend(b"\nstream\n");
            out.extend(&s.content);
            out.extend(b"\nendstream");
        }
        Object::Reference((n, g)) => out.extend(format!("{n} {g} R").bytes()),
    }
}

fn write_dictionary(out: &mut Vec<u8>, d: &Dictionary) {
    out.extend(b"<<");
    for (k, v) in d.iter() {
        write_name(out, k);
        out.push(b' ');
        write_object(out, v);
    }
    out.extend(b">>");
}

/// Add objects to the end of a file without touching what is there, so that earlier signatures
/// stay valid. The table of contents keeps the form that the file already uses.
fn append(
    pdf: &[u8],
    doc: &Document,
    mut objects: Vec<(ObjectId, Object)>,
) -> Result<Vec<u8>, String> {
    let marker = pdf
        .windows(9)
        .rposition(|w| w == b"startxref")
        .ok_or("The end of the PDF is damaged")?;
    let previous: usize = String::from_utf8_lossy(&pdf[marker + 9..])
        .split_whitespace()
        .next()
        .and_then(|t| t.parse().ok())
        .filter(|p| *p < pdf.len())
        .ok_or("The end of the PDF is damaged")?;
    let table = pdf[previous..].trim_ascii_start().starts_with(b"xref");

    let mut out = pdf.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    objects.sort_by_key(|(id, _)| *id);
    let mut at = Vec::new();
    for (id, o) in &objects {
        at.push((*id, out.len()));
        out.extend(format!("{} {} obj\n", id.0, id.1).bytes());
        write_object(&mut out, o);
        out.extend(b"\nendobj\n");
    }
    let mut trailer = Dictionary::new();
    for key in [&b"Root"[..], b"Info", b"ID"] {
        if let Ok(v) = doc.trailer.get(key) {
            trailer.set(key, v.clone());
        }
    }
    trailer.set("Prev", previous as i64);
    let top = objects.iter().map(|(id, _)| id.0).max().unwrap_or(0);
    let mut size = doc.max_id.max(top) + 1;
    let start = out.len();
    if table {
        trailer.set("Size", i64::from(size));
        out.extend(b"xref\n");
        for (id, offset) in &at {
            out.extend(format!("{} 1\n{offset:010} {:05} n \n", id.0, id.1).bytes());
        }
        out.extend(b"trailer\n");
        write_dictionary(&mut out, &trailer);
    } else {
        at.push(((size, 0), start));
        size += 1;
        let mut rows = Vec::new();
        for (id, offset) in &at {
            rows.push(1);
            rows.extend((*offset as u64).to_be_bytes());
            rows.extend(id.1.to_be_bytes());
        }
        let index = at
            .iter()
            .flat_map(|(id, _)| [i64::from(id.0).into(), 1.into()]);
        trailer.set("Type", "XRef");
        trailer.set("W", vec![1.into(), 8.into(), 2.into()]);
        trailer.set("Index", index.collect::<Vec<Object>>());
        trailer.set("Size", i64::from(size));
        trailer.set("Length", rows.len() as i64);
        out.extend(format!("{} 0 obj\n", size - 1).bytes());
        write_dictionary(&mut out, &trailer);
        out.extend(b"\nstream\n");
        out.extend(rows);
        out.extend(b"\nendstream\nendobj");
    }
    out.extend(format!("\nstartxref\n{start}\n%%EOF\n").bytes());
    Ok(out)
}

/// A moment with its distance from UTC, such as `D:20261224170000+01'00'`.
fn pdf_date(t: chrono::DateTime<chrono::Local>) -> String {
    let zone = t.format("%:z").to_string().replace(':', "'");
    format!("D:{}{zone}'", t.format("%Y%m%d%H%M%S"))
}

/// Text as PDF stores it outside of page contents.
fn pdf_text(s: &str) -> Object {
    let bytes = if s.is_ascii() {
        s.as_bytes().to_vec()
    } else {
        [0xFE, 0xFF]
            .into_iter()
            .chain(s.encode_utf16().flat_map(u16::to_be_bytes))
            .collect()
    };
    Object::String(bytes, StringFormat::Hexadecimal)
}

fn read_text(o: Option<&Object>) -> String {
    let Some(Object::String(s, _)) = o else {
        return String::new();
    };
    match s.strip_prefix(&[0xFE, 0xFF]) {
        Some(wide) => String::from_utf16_lossy(
            &wide
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect::<Vec<_>>(),
        ),
        None => s.iter().map(|b| *b as char).collect(),
    }
}

fn follow<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map_or(o, |(_, o)| o)
}

/// Appearance of the box on the page.
fn stamp(name: &str, options: &SignOptions, when: &str) -> (lopdf::Stream, [f32; 2]) {
    let mut lines = vec![
        ("Digitally signed by".to_owned(), 7.0, 11.0),
        (name.to_owned(), 12.0, 15.0),
        (when.to_owned(), 7.0, 11.0),
    ];
    for (label, value) in [("Reason", &options.reason), ("Place", &options.place)] {
        if !value.is_empty() {
            lines.push((format!("{label}: {value}"), 7.0, 10.0));
        }
    }
    let size = [190.0, 14.0 + lines.iter().map(|l| l.2).sum::<f32>()];
    let mut c = format!(
        "1 1 1 rg 0.75 0.77 0.8 RG 0.75 w 0.4 0.4 {} {} re B 0.1 0.45 0.9 rg 0 0 3 {} re f BT 0.1 0.1 0.12 rg ",
        size[0] - 0.8,
        size[1] - 0.8,
        size[1]
    )
    .into_bytes();
    let mut y = size[1] - 6.0;
    for (text, pt, step) in lines {
        y -= step;
        // Helvetica in its standard encoding knows the Latin letters; others become "?".
        let shown: Vec<u8> = text
            .chars()
            .take(48)
            .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
            .collect();
        c.extend(format!("/F {pt} Tf 1 0 0 1 12 {y} Tm ").bytes());
        write_object(&mut c, &Object::String(shown, StringFormat::Hexadecimal));
        c.extend(b" Tj ");
    }
    c.extend(b"ET");
    let font = dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    };
    let dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Form",
        "BBox" => vec![0.into(), 0.into(), size[0].into(), size[1].into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F" => font } },
        "Length" => c.len() as i64,
    };
    (lopdf::Stream::new(dict, c), size)
}

fn page_box(doc: &Document, page: ObjectId) -> [f32; 4] {
    let mut id = page;
    for _ in 0..32 {
        let Ok(d) = doc.get_dictionary(id) else { break };
        if let Ok(b) = d.get(b"MediaBox")
            && let Ok(a) = follow(doc, b).as_array()
            && let [x0, y0, x1, y1] = a.as_slice()
        {
            let n = |o: &Object| follow(doc, o).as_float().unwrap_or(0.0);
            return [n(x0), n(y0), n(x1), n(y1)];
        }
        let Ok(parent) = d.get(b"Parent").and_then(Object::as_reference) else {
            break;
        };
        id = parent;
    }
    [0.0, 0.0, 595.0, 842.0]
}

/// Sign `pdf` with `identity`. `now` is local time.
pub fn sign(
    pdf: &[u8],
    identity: &Identity,
    options: &SignOptions,
    now: chrono::DateTime<chrono::Local>,
) -> Result<Vec<u8>, String> {
    let (mut out, whole) = prepare(pdf, &identity.name, options, now)?;
    let blob = windows::sign(identity, [&out[..whole.0], &out[whole.1..]])?;
    if blob.len() > ROOM {
        return Err("The certificate chain is too long".into());
    }
    let hex: String = blob.iter().map(|b| format!("{b:02X}")).collect();
    out[whole.0 + 1..whole.0 + 1 + hex.len()].copy_from_slice(hex.as_bytes());
    Ok(out)
}

/// The file with an empty signature in it, and the range that the signature leaves out.
fn prepare(
    pdf: &[u8],
    name: &str,
    options: &SignOptions,
    now: chrono::DateTime<chrono::Local>,
) -> Result<(Vec<u8>, (usize, usize)), String> {
    let doc = Document::load_mem(pdf).map_err(|e| format!("This PDF cannot be read: {e}"))?;
    if doc.trailer.has(b"Encrypt") {
        return Err("Remove the password from the PDF before signing it".into());
    }
    let root = doc
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| "This PDF has no catalog")?;
    let page = *doc
        .get_pages()
        .values()
        .last()
        .ok_or("This PDF has no pages")?;
    let (sig, field, look) = (
        (doc.max_id + 1, 0),
        (doc.max_id + 2, 0),
        (doc.max_id + 3, 0),
    );
    let mut new: Vec<(ObjectId, Object)> = Vec::new();

    let mut value = dictionary! {
        "Type" => "Sig", "Filter" => "Adobe.PPKLite", "SubFilter" => "adbe.pkcs7.detached",
        "Name" => pdf_text(name),
        "M" => pdf_text(&pdf_date(now)),
        // Replaced once the length of the file is known
        "ByteRange" => vec![0.into(), 9_999_999_999i64.into(), 9_999_999_999i64.into(), 9_999_999_999i64.into()],
        "Contents" => Object::String(vec![0; ROOM], StringFormat::Hexadecimal),
    };
    for (key, text) in [("Reason", &options.reason), ("Location", &options.place)] {
        if !text.is_empty() {
            value.set(key, pdf_text(text));
        }
    }
    new.push((sig, Object::Dictionary(value)));

    let mut widget = dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig",
        "T" => pdf_text(&format!("Signature{}", field.0)),
        "V" => sig, "P" => page, "F" => 132,
        "Rect" => vec![0.into(), 0.into(), 0.into(), 0.into()],
    };
    if options.visible {
        let when = now.format("%Y-%m-%d %H:%M").to_string();
        let (stream, [w, h]) = stamp(name, options, &when);
        let b = page_box(&doc, page);
        let (x, y) = (b[2] - w - 36.0, b[1] + 36.0);
        widget.set(
            "Rect",
            vec![x.into(), y.into(), (x + w).into(), (y + h).into()],
        );
        widget.set("AP", dictionary! { "N" => look });
        new.push((look, Object::Stream(stream)));
    }
    new.push((field, Object::Dictionary(widget)));

    // The page lists the box among its annotations.
    let mut page_dict = doc
        .get_dictionary(page)
        .map_err(|e| format!("The last page is damaged: {e}"))?
        .clone();
    match page_dict.get(b"Annots") {
        Ok(Object::Reference(id)) => {
            let mut a = doc
                .get_object(*id)
                .and_then(Object::as_array)
                .cloned()
                .unwrap_or_default();
            a.push(field.into());
            new.push((*id, a.into()));
        }
        other => {
            let mut a = other
                .and_then(Object::as_array)
                .cloned()
                .unwrap_or_default();
            a.push(field.into());
            page_dict.set("Annots", a);
            new.push((page, page_dict.into()));
        }
    }

    // The form of the document lists it among its fields.
    let mut catalog = doc
        .get_dictionary(root)
        .map_err(|e| format!("The catalog is damaged: {e}"))?
        .clone();
    let form_id = catalog.get(b"AcroForm").and_then(Object::as_reference).ok();
    let mut form = catalog
        .get(b"AcroForm")
        .and_then(|f| follow(&doc, f).as_dict())
        .cloned()
        .unwrap_or_default();
    let mut fields = form
        .get(b"Fields")
        .and_then(|f| follow(&doc, f).as_array())
        .cloned()
        .unwrap_or_default();
    fields.push(field.into());
    form.set("Fields", fields);
    form.set("SigFlags", 3);
    if let Some(id) = form_id {
        new.push((id, form.into()));
    } else {
        catalog.set("AcroForm", form);
        new.push((root, catalog.into()));
    }

    let mut out = append(pdf, &doc, new)?;
    let find = |out: &[u8], what: &[u8]| {
        out[pdf.len()..]
            .windows(what.len())
            .position(|w| w == what)
            .map(|i| pdf.len() + i)
    };
    let gap = b"/Contents <0000";
    let from = find(&out, gap).ok_or("The signature could not be placed")? + gap.len() - 5;
    let to = from + 2 * ROOM + 2;
    let old = b"[0 9999999999 9999999999 9999999999]";
    let range = find(&out, old).ok_or("The signature could not be placed")?;
    let exact = format!("[0 {from} {to} {}]", out.len() - to);
    let padded = format!("{exact:<w$}", w = old.len());
    out[range..range + old.len()].copy_from_slice(padded.as_bytes());
    Ok((out, (from, to)))
}

// ------------------------------------------------------------------------------------------------
// Checking
// ------------------------------------------------------------------------------------------------

/// The length of a DER value, header included. Signatures are padded with zeros.
fn der_len(b: &[u8]) -> Option<usize> {
    let first = usize::from(*b.get(1)?);
    if first < 0x80 {
        return Some(2 + first);
    }
    let n = first & 0x7F;
    if n == 0 || n > 4 {
        return None;
    }
    let len = b
        .get(2..2 + n)?
        .iter()
        .fold(0, |a, b| a << 8 | usize::from(*b));
    (2 + n + len <= b.len()).then_some(2 + n + len)
}

/// Compare the file with the digest inside the signature. Windows does this as well; a tampered
/// file must not pass if one of the two is lenient.
fn digest_fits(signature: &[u8], parts: [&[u8]; 2]) -> bool {
    use sha2::{Digest, Sha256, Sha384, Sha512};
    fn of<D: Digest>(parts: [&[u8]; 2]) -> Vec<u8> {
        let mut d = D::new();
        parts.iter().for_each(|p| d.update(p));
        d.finalize().to_vec()
    }
    // OID 1.2.840.113549.1.9.4 (message digest), then a set with one octet string
    const OID: [u8; 11] = [6, 9, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 1, 9, 4];
    let Some(at) = signature.windows(OID.len()).position(|w| w == OID) else {
        return true; // signed without attributes: only Windows can tell
    };
    let Some([0x31, _, 0x04, n, rest @ ..]) = signature.get(at + OID.len()..) else {
        return false;
    };
    let Some(given) = rest.get(..usize::from(*n)) else {
        return false;
    };
    match given.len() {
        32 => given == of::<Sha256>(parts),
        48 => given == of::<Sha384>(parts),
        64 => given == of::<Sha512>(parts),
        20 => true, // SHA-1, from old files: left to Windows
        _ => false,
    }
}

/// Check every signature in the file.
pub fn check(pdf: &[u8]) -> Result<Vec<Checked>, String> {
    let doc = Document::load_mem(pdf).map_err(|e| format!("This PDF cannot be read: {e}"))?;
    let mut found = Vec::new();
    for o in doc.objects.values() {
        let Ok(d) = o.as_dict() else { continue };
        if let (Ok(range), Ok(contents)) = (
            d.get(b"ByteRange").and_then(|r| follow(&doc, r).as_array()),
            d.get(b"Contents").and_then(|c| follow(&doc, c).as_str()),
        ) {
            let range: Vec<usize> = range
                .iter()
                .filter_map(|n| n.as_i64().ok().and_then(|n| usize::try_from(n).ok()))
                .collect();
            found.push((range, contents, d));
        }
    }
    found.sort_by_key(|(r, _, _)| r.get(2).copied());
    Ok(found
        .into_iter()
        .map(|(range, contents, d)| {
            let mut out = Checked {
                signer: read_text(d.get(b"Name").ok()),
                issuer: String::new(),
                when: read_date(&read_text(d.get(b"M").ok())),
                intact: false,
                added_later: false,
                trusted: false,
            };
            let [0, a, b, n] = range[..] else { return out };
            let end = b.saturating_add(n);
            // The part left out must be the signature itself and nothing else.
            let honest = a < b
                && end <= pdf.len()
                && pdf[a] == b'<'
                && pdf[b - 1] == b'>'
                && b - a - 2 == contents.len() * 2;
            if !honest {
                return out;
            }
            out.added_later = pdf[end..].iter().any(|b| !b.is_ascii_whitespace());
            let blob = &contents[..der_len(contents).unwrap_or(contents.len())];
            let parts = [&pdf[..a], &pdf[b..end]];
            if digest_fits(blob, parts)
                && let Some((name, issuer, trusted)) = windows::check(blob, parts)
            {
                (out.signer, out.issuer) = (name, issuer);
                (out.intact, out.trusted) = (true, trusted);
            }
            out
        })
        .collect())
}

fn read_date(s: &str) -> String {
    let d: Vec<char> = s.trim_start_matches("D:").chars().take(12).collect();
    if d.len() < 12 || !d.iter().all(char::is_ascii_digit) {
        return String::new();
    }
    let t = |a: usize, b: usize| d[a..b].iter().collect::<String>();
    format!(
        "{}-{}-{} {}:{}",
        t(0, 4),
        t(4, 6),
        t(6, 8),
        t(8, 10),
        t(10, 12)
    )
}

pub use windows::{create_identity, identities, import_identity};

/// The part that Windows does.
#[allow(unsafe_code)]
mod windows {
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::Security::Cryptography::*;
    use windows_sys::Win32::System::Time::FileTimeToSystemTime;

    use super::Identity;

    const ENCODING: u32 = X509_ASN_ENCODING | PKCS_7_ASN_ENCODING;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn failed(what: &str) -> String {
        format!("{what}: {}", std::io::Error::last_os_error())
    }

    /// A certificate that is given back when it goes out of use.
    struct Cert(*const CERT_CONTEXT);

    impl Drop for Cert {
        fn drop(&mut self) {
            // SAFETY: the pointer came from a call that hands over one reference.
            unsafe { CertFreeCertificateContext(self.0) };
        }
    }

    struct Store(HCERTSTORE);

    impl Store {
        fn personal() -> Result<Self, String> {
            // SAFETY: the name is a zero-terminated wide string.
            let s = unsafe { CertOpenSystemStoreW(0, wide("MY").as_ptr()) };
            if s.is_null() {
                Err(failed("The Windows certificate store did not open"))
            } else {
                Ok(Self(s))
            }
        }

        fn certificates(&self) -> Vec<Cert> {
            let mut out = Vec::new();
            let mut last: *const CERT_CONTEXT = null();
            loop {
                // SAFETY: the store is open, and `last` is null or the certificate returned before.
                unsafe {
                    last = CertEnumCertificatesInStore(self.0, last);
                    if last.is_null() {
                        return out;
                    }
                    out.push(Cert(CertDuplicateCertificateContext(last)));
                }
            }
        }
    }

    impl Drop for Store {
        fn drop(&mut self) {
            // SAFETY: opened by us; certificates keep their own reference.
            unsafe { CertCloseStore(self.0, 0) };
        }
    }

    fn name(c: *const CERT_CONTEXT, issuer: bool) -> String {
        let flag = if issuer { CERT_NAME_ISSUER_FLAG } else { 0 };
        let mut buf = [0u16; 256];
        // SAFETY: the certificate is alive and the length matches the buffer.
        let n = unsafe {
            let (p, len) = (buf.as_mut_ptr(), buf.len() as u32);
            CertGetNameStringW(c, CERT_NAME_SIMPLE_DISPLAY_TYPE, flag, null(), p, len)
        };
        String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
    }

    fn property(c: *const CERT_CONTEXT, id: u32) -> Option<Vec<u8>> {
        let mut len = 0;
        // SAFETY: the first call asks for the length, the second fills a buffer of that length.
        unsafe {
            if CertGetCertificateContextProperty(c, id, null_mut(), &mut len) == 0 {
                return None;
            }
            let mut v = vec![0u8; len as usize];
            let ok = CertGetCertificateContextProperty(c, id, v.as_mut_ptr().cast(), &mut len);
            v.truncate(len as usize);
            (ok != 0).then_some(v)
        }
    }

    fn day(t: &FILETIME) -> String {
        // SAFETY: plain old data.
        let mut s: SYSTEMTIME = unsafe { std::mem::zeroed() };
        // SAFETY: both pointers are valid for the call.
        unsafe { FileTimeToSystemTime(t, &mut s) };
        chrono::NaiveDate::from_ymd_opt(s.wYear.into(), s.wMonth.into(), s.wDay.into())
            .map(|d| crate::i18n::Said::said(&d, "%Y-%m-%d"))
            .unwrap_or_default()
    }

    fn identity(c: &Cert) -> Option<Identity> {
        property(c.0, CERT_KEY_PROV_INFO_PROP_ID)?;
        let thumbprint = property(c.0, CERT_HASH_PROP_ID)?.try_into().ok()?;
        // SAFETY: a certificate context always has its info; null means "now".
        let (now, until) = unsafe {
            let info = (*c.0).pCertInfo;
            (CertVerifyTimeValidity(null(), info), day(&(*info).NotAfter))
        };
        (now == 0).then(|| Identity {
            name: name(c.0, false),
            issuer: name(c.0, true),
            until,
            thumbprint,
        })
    }

    /// The certificates of this Windows account that have a private key and are valid today.
    pub fn identities() -> Vec<Identity> {
        let Ok(store) = Store::personal() else {
            return Vec::new();
        };
        store.certificates().iter().filter_map(identity).collect()
    }

    /// Have Windows make a key and a certificate for `who`, valid for five years.
    pub fn create_identity(who: &str) -> Result<Identity, String> {
        let who = who.trim();
        if who.is_empty() {
            return Err("Enter the name that the signature should show".into());
        }
        let store = Store::personal()?;
        let text = wide(&format!("CN=\"{}\"", who.replace('"', "\"\"")));
        let mut subject = vec![0u8; 1024];
        let mut len = subject.len() as u32;
        // SAFETY: strings are zero-terminated, and `len` holds the size of the buffer.
        let ok = unsafe {
            CertStrToNameW(
                X509_ASN_ENCODING,
                text.as_ptr(),
                CERT_X500_NAME_STR,
                null(),
                subject.as_mut_ptr(),
                &mut len,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(failed("That name cannot be used"));
        }
        let mut container = wide(&format!("NoteTypeSys {}", uuid::Uuid::new_v4()));
        let mut provider = wide("Microsoft Enhanced RSA and AES Cryptographic Provider");
        let (mut hprov, mut key) = (0usize, 0usize);
        // SAFETY: a new key container is made, a 2048-bit key is put in it, and both handles are
        // closed again; the key stays in the container.
        unsafe {
            if CryptAcquireContextW(
                &mut hprov,
                container.as_ptr(),
                provider.as_ptr(),
                PROV_RSA_AES,
                CRYPT_NEWKEYSET,
            ) == 0
            {
                return Err(failed("Windows could not make a key"));
            }
            let ok = CryptGenKey(hprov, AT_SIGNATURE, 2048 << 16, &mut key);
            let error = failed("Windows could not make a key");
            if ok != 0 {
                CryptDestroyKey(key);
            }
            CryptReleaseContext(hprov, 0);
            if ok == 0 {
                return Err(error);
            }
        }
        let info = CRYPT_KEY_PROV_INFO {
            pwszContainerName: container.as_mut_ptr(),
            pwszProvName: provider.as_mut_ptr(),
            dwProvType: PROV_RSA_AES,
            dwFlags: 0,
            cProvParam: 0,
            rgProvParam: null_mut(),
            dwKeySpec: AT_SIGNATURE,
        };
        let algorithm = CRYPT_ALGORITHM_IDENTIFIER {
            pszObjId: szOID_RSA_SHA256RSA.cast_mut(),
            Parameters: blob(&mut []),
        };
        // Key usage: digital signature and non-repudiation
        let mut usage = [0x03u8, 0x02, 0x06, 0xC0];
        let mut extension = CERT_EXTENSION {
            pszObjId: szOID_KEY_USAGE.cast_mut(),
            fCritical: 1,
            Value: blob(&mut usage),
        };
        let extensions = CERT_EXTENSIONS {
            cExtension: 1,
            rgExtension: &mut extension,
        };
        let end = system_time(chrono::Utc::now() + chrono::Duration::days(5 * 365));
        let name = blob(&mut subject[..len as usize]);
        // SAFETY: every pointer refers to a local that outlives the calls.
        let cert = unsafe {
            CertCreateSelfSignCertificate(0, &name, 0, &info, &algorithm, null(), &end, &extensions)
        };
        if cert.is_null() {
            return Err(failed("Windows could not make the certificate"));
        }
        let cert = Cert(cert);
        // SAFETY: both handles are open; the property is copied.
        let added = unsafe {
            CertSetCertificateContextProperty(
                cert.0,
                CERT_KEY_PROV_INFO_PROP_ID,
                0,
                (&raw const info).cast(),
            );
            CertAddCertificateContextToStore(
                store.0,
                cert.0,
                CERT_STORE_ADD_REPLACE_EXISTING,
                null_mut(),
            )
        };
        if added == 0 {
            return Err(failed("Windows could not keep the certificate"));
        }
        identity(&cert).ok_or_else(|| "The new certificate cannot sign".into())
    }

    /// Put the certificates of a `.pfx` or `.p12` file into the user's store.
    pub fn import_identity(file: &[u8], password: &str) -> Result<Identity, String> {
        let mut bytes = file.to_vec();
        let data = blob(&mut bytes);
        // SAFETY: the data and the password outlive the call.
        let from = unsafe { PFXImportCertStore(&data, wide(password).as_ptr(), CRYPT_USER_KEYSET) };
        if from.is_null() {
            return Err("The password is wrong, or this is not a certificate file".into());
        }
        let from = Store(from);
        let store = Store::personal()?;
        let mut main = None;
        for c in from.certificates() {
            // SAFETY: both stores are open.
            let ok = unsafe {
                CertAddCertificateContextToStore(
                    store.0,
                    c.0,
                    CERT_STORE_ADD_REPLACE_EXISTING,
                    null_mut(),
                )
            };
            if ok == 0 {
                return Err(failed("Windows could not keep the certificate"));
            }
            main = main.or_else(|| identity(&c));
        }
        main.ok_or_else(|| "The file has no certificate that can sign today".into())
    }

    fn blob(b: &mut [u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: b.len() as u32,
            pbData: if b.is_empty() {
                null_mut()
            } else {
                b.as_mut_ptr()
            },
        }
    }

    fn system_time(t: chrono::DateTime<chrono::Utc>) -> SYSTEMTIME {
        use chrono::{Datelike as _, Timelike as _};
        SYSTEMTIME {
            wYear: t.year() as u16,
            wMonth: t.month() as u16,
            wDayOfWeek: t.weekday().num_days_from_sunday() as u16,
            wDay: t.day() as u16,
            wHour: t.hour() as u16,
            wMinute: t.minute() as u16,
            wSecond: t.second() as u16,
            wMilliseconds: 0,
        }
    }

    /// The certificate and those of its issuers, and whether Windows trusts the last one.
    fn chain(c: *const CERT_CONTEXT, extra: HCERTSTORE) -> (Vec<Cert>, bool) {
        // SAFETY: the structure is plain data; the chain is read before it is freed, and every
        // certificate taken from it gets its own reference.
        unsafe {
            let mut para: CERT_CHAIN_PARA = std::mem::zeroed();
            para.cbSize = size_of::<CERT_CHAIN_PARA>() as u32;
            let mut found: *mut CERT_CHAIN_CONTEXT = null_mut();
            let ok = CertGetCertificateChain(0, c, null(), extra, &para, 0, null(), &mut found);
            if ok == 0 || found.is_null() {
                return (vec![Cert(CertDuplicateCertificateContext(c))], false);
            }
            let trusted = (*found).TrustStatus.dwErrorStatus == CERT_TRUST_NO_ERROR;
            let mut out = Vec::new();
            if (*found).cChain > 0 {
                let first = *(*found).rgpChain;
                for i in 0..(*first).cElement as usize {
                    let e = *(*first).rgpElement.add(i);
                    out.push(Cert(CertDuplicateCertificateContext((*e).pCertContext)));
                }
            }
            CertFreeCertificateChain(found);
            (out, trusted)
        }
    }

    /// A detached PKCS #7 signature over the two parts together.
    pub fn sign(who: &Identity, parts: [&[u8]; 2]) -> Result<Vec<u8>, String> {
        let store = Store::personal()?;
        let cert = store
            .certificates()
            .into_iter()
            .find(|c| property(c.0, CERT_HASH_PROP_ID).is_some_and(|h| h == who.thumbprint))
            .ok_or("That certificate is no longer on this computer")?;
        let (chain, _) = chain(cert.0, null_mut());
        let mut certs: Vec<*mut CERT_CONTEXT> = chain.iter().map(|c| c.0.cast_mut()).collect();
        if certs.is_empty() {
            certs.push(cert.0.cast_mut());
        }

        let mut stamp = [0u8; 15];
        let now = chrono::Utc::now().format("%y%m%d%H%M%SZ").to_string();
        stamp[..2].copy_from_slice(&[0x17, 13]);
        stamp[2..].copy_from_slice(now.as_bytes());
        let mut time = blob(&mut stamp);
        let mut attribute = CRYPT_ATTRIBUTE {
            pszObjId: szOID_RSA_signingTime.cast_mut(),
            cValue: 1,
            rgValue: &mut time,
        };
        // SAFETY: zero is a valid value for every field that is not set below.
        let mut para: CRYPT_SIGN_MESSAGE_PARA = unsafe { std::mem::zeroed() };
        para.cbSize = size_of::<CRYPT_SIGN_MESSAGE_PARA>() as u32;
        para.dwMsgEncodingType = ENCODING;
        para.pSigningCert = cert.0;
        para.HashAlgorithm.pszObjId = szOID_NIST_sha256.cast_mut();
        para.cMsgCert = certs.len() as u32;
        para.rgpMsgCert = certs.as_mut_ptr();
        para.cAuthAttr = 1;
        para.rgAuthAttr = &mut attribute;
        let ptrs = parts.map(<[u8]>::as_ptr);
        let lens = parts.map(|p| p.len() as u32);
        let mut out = vec![0u8; super::ROOM * 2];
        let mut len = out.len() as u32;
        // SAFETY: all pointers refer to locals or to `parts`, and the lengths match.
        let ok = unsafe {
            CryptSignMessage(
                &para,
                1,
                2,
                ptrs.as_ptr(),
                lens.as_ptr(),
                out.as_mut_ptr(),
                &mut len,
            )
        };
        if ok == 0 {
            return Err(failed("Windows could not sign the file"));
        }
        out.truncate(len as usize);
        Ok(out)
    }

    /// Signer, issuer and trust when the signature fits the two parts; `None` when it does not.
    pub fn check(signature: &[u8], parts: [&[u8]; 2]) -> Option<(String, String, bool)> {
        let para = CRYPT_VERIFY_MESSAGE_PARA {
            cbSize: size_of::<CRYPT_VERIFY_MESSAGE_PARA>() as u32,
            dwMsgAndCertEncodingType: ENCODING,
            hCryptProv: 0,
            pfnGetSignerCertificate: None,
            pvGetArg: null_mut(),
        };
        let whole = parts.concat();
        let mut cert: *mut CERT_CONTEXT = null_mut();
        // SAFETY: all pointers refer to locals or arguments, and the lengths match.
        let ok = unsafe {
            CryptVerifyDetachedMessageSignature(
                &para,
                0,
                signature.as_ptr(),
                signature.len() as u32,
                1,
                &whole.as_ptr(),
                &(whole.len() as u32),
                &mut cert,
            )
        };
        if ok == 0 || cert.is_null() {
            return None;
        }
        let cert = Cert(cert);
        // SAFETY: the certificate is alive; its store holds the others from the signature.
        let extra = unsafe { (*cert.0).hCertStore };
        let trusted = chain(cert.0, extra).1;
        Some((name(cert.0, false), name(cert.0, true), trusted))
    }

    /// Remove a certificate again; `false` when it is still there.
    #[cfg(test)]
    pub fn forget(who: &Identity) -> bool {
        let store = Store::personal().unwrap();
        let mine = |c: &Cert| property(c.0, CERT_HASH_PROP_ID).is_some_and(|h| h == who.thumbprint);
        for c in store.certificates().iter().filter(|c| mine(c)) {
            // SAFETY: the call takes over the reference that is made for it.
            unsafe { CertDeleteCertificateFromStore(CertDuplicateCertificateContext(c.0)) };
        }
        !store.certificates().iter().any(mine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(stream_table: bool) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages = doc.new_object_id();
        let content = doc.add_object(lopdf::Stream::new(
            Dictionary::new(),
            b"0 0 9 9 re f".to_vec(),
        ));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
        });
        doc.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }
            .into(),
        );
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        if stream_table {
            doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceStream;
        }
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn the_empty_signature_leaves_out_only_itself() {
        for stream in [false, true] {
            let pdf = sample(stream);
            let options = SignOptions {
                reason: "Approved".into(),
                place: "Zürich".into(),
                visible: true,
            };
            let (out, (a, b)) = prepare(&pdf, "Ada (L)", &options, chrono::Local::now()).unwrap();
            assert!(out.starts_with(&pdf), "nothing that was there may move");
            assert_eq!((out[a], out[b - 1]), (b'<', b'>'));
            assert!(out[a + 1..b - 1].iter().all(|c| *c == b'0'));
            let again = Document::load_mem(&out).unwrap();
            assert_eq!(again.get_pages().len(), 1);
            let form = again
                .catalog()
                .unwrap()
                .get(b"AcroForm")
                .unwrap()
                .as_dict()
                .unwrap();
            assert_eq!(form.get(b"Fields").unwrap().as_array().unwrap().len(), 1);
            let c = &check(&out).unwrap()[0];
            assert!(!c.intact, "an empty signature is not a signature");
            assert_eq!(c.signer, "Ada (L)");
        }
        assert!(check(&sample(false)).unwrap().is_empty());
        assert!(check(b"not a pdf").is_err());
    }

    #[test]
    fn a_signed_file_checks_out_until_it_is_changed() {
        let who = create_identity("Test \"Signer\" of NoteTypeSys").unwrap();
        assert!(who.self_made());
        assert!(identities().contains(&who));
        let result = std::panic::catch_unwind(|| {
            for stream in [false, true] {
                let options = SignOptions {
                    visible: true,
                    ..SignOptions::default()
                };
                let signed = sign(&sample(stream), &who, &options, chrono::Local::now()).unwrap();
                if let Ok(dir) = std::env::var("NOTESYS_KEEP_SIGNED") {
                    std::fs::write(format!("{dir}/signed_{stream}.pdf"), &signed).unwrap();
                }
                let c = check(&signed).unwrap();
                assert_eq!(c.len(), 1);
                assert!(c[0].intact && !c[0].added_later && !c[0].trusted, "{c:?}");
                assert_eq!(c[0].signer, who.name);

                let mut bad = signed.clone();
                let i = bad.windows(4).position(|w| w == b"9 9 ").unwrap();
                bad[i] = b'8';
                assert!(!check(&bad).unwrap()[0].intact);

                // A second signature leaves the first one valid.
                let twice = sign(&signed, &who, &options, chrono::Local::now()).unwrap();
                let c = check(&twice).unwrap();
                assert_eq!(c.len(), 2);
                assert!(c[0].intact && c[0].added_later, "{c:?}");
                assert!(c[1].intact && !c[1].added_later, "{c:?}");
            }
        });
        assert!(windows::forget(&who));
        result.unwrap();
    }

    #[test]
    fn dates_and_lengths_are_read() {
        assert_eq!(read_date("D:20261224160501+01'00'"), "2026-12-24 16:05");
        assert_eq!(read_date("yesterday"), "");
        assert_eq!(der_len(&[0x30, 0x03, 1, 2, 3, 0, 0]), Some(5));
        assert_eq!(der_len(&[0x30, 0x81, 0x80]), None);
    }
}
