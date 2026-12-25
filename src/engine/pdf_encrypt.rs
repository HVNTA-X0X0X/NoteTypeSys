//! Password protection for exported PDFs: AES-256 as in PDF 2.0 (`/V 5 /R 6`, ISO 32000-2, 7.6.4).
//!
//! Every reader since Acrobat X opens it.

use aes::cipher::block_padding::{NoPadding, Pkcs7};
use aes::cipher::{BlockEncryptMut, KeyIvInit};
use lopdf::{Dictionary, Document, Object, StringFormat, dictionary};
use sha2::{Digest, Sha256, Sha384, Sha512};

type Cbc128 = cbc::Encryptor<aes::Aes128>;
type Cbc256 = cbc::Encryptor<aes::Aes256>;

/// What somebody who only has the opening password may do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Allowed {
    pub print: bool,
    pub copy: bool,
    pub change: bool,
}

impl Allowed {
    /// The bits of Table 22. Reading aloud (bit 10) is always allowed.
    fn bits(self) -> i32 {
        let mut p: u32 = 0xFFFF_F0C0 | 1 << 9;
        for (on, bits) in [
            (self.print, 1 << 2 | 1 << 11),
            (self.copy, 1 << 4),
            (self.change, 1 << 3 | 1 << 5 | 1 << 8 | 1 << 10),
        ] {
            if on {
                p |= bits;
            }
        }
        p as i32
    }
}

/// `open` is needed to read the file, `owner` lifts the limits in `allowed`.
///
/// Without an `owner` password a random one is used, so that nobody lifts them by chance.
pub fn protect(
    pdf: &[u8],
    open: &str,
    owner: Option<&str>,
    allowed: Allowed,
) -> Result<Vec<u8>, String> {
    let mut doc = Document::load_mem(pdf).map_err(|e| format!("The PDF could not be read: {e}"))?;
    if doc.trailer.has(b"Encrypt") {
        return Err("The PDF already has a password".into());
    }
    let file_key: [u8; 32] = random()?;
    let spare: [u8; 32] = random()?;
    let open = short(open);
    let owner = owner.filter(|p| !p.is_empty()).map_or(&spare[..], short);

    let salts: [u8; 16] = random()?;
    let u = verifier(open, &salts, &[]);
    let ue = cbc256(&hash(open, &salts[8..], &[]), &file_key);
    let salts: [u8; 16] = random()?;
    let o = verifier(owner, &salts, &u);
    let oe = cbc256(&hash(owner, &salts[8..], &u), &file_key);

    let p = allowed.bits();
    let mut perms = [0xFF; 16];
    perms[..4].copy_from_slice(&p.to_le_bytes());
    perms[8..12].copy_from_slice(b"Tadb");
    perms[12..].copy_from_slice(&random::<4>()?);
    // One block without a chain is the same as ECB.
    let perms = cbc256(&file_key, &perms);

    // Their contents are objects of their own by now.
    let packed = |o: &Object| {
        o.as_stream().is_ok_and(|s| {
            matches!(
                s.dict.get(b"Type").and_then(Object::as_name),
                Ok(b"XRef" | b"ObjStm")
            )
        })
    };
    doc.objects.retain(|_, o| !packed(o));
    for object in doc.objects.values_mut() {
        seal(object, &file_key)?;
    }
    if !doc.trailer.has(b"ID") {
        let id = Object::String(random::<16>()?.to_vec(), StringFormat::Hexadecimal);
        doc.trailer.set("ID", vec![id.clone(), id]);
    }
    let bytes = |b: &[u8]| Object::String(b.to_vec(), StringFormat::Hexadecimal);
    let filter = dictionary! { "CFM" => "AESV3", "AuthEvent" => "DocOpen", "Length" => 32 };
    // Written after everything was sealed: this dictionary stays readable.
    let encrypt = doc.add_object(dictionary! {
        "Filter" => "Standard", "V" => 5, "R" => 6, "Length" => 256,
        "CF" => dictionary! { "StdCF" => filter }, "StmF" => "StdCF", "StrF" => "StdCF",
        "U" => bytes(&u), "UE" => bytes(&ue), "O" => bytes(&o), "OE" => bytes(&oe),
        "P" => i64::from(p), "Perms" => bytes(&perms), "EncryptMetadata" => true,
    });
    doc.trailer.set("Encrypt", encrypt);
    doc.version = "2.0".into();
    super::pdf_files::save(&mut doc).map_err(|e| format!("The PDF could not be written: {e}"))
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut out = [0; N];
    getrandom::getrandom(&mut out).map_err(|e| format!("No random numbers: {e}"))?;
    Ok(out)
}

/// Passwords count up to 127 bytes.
fn short(password: &str) -> &[u8] {
    &password.as_bytes()[..password.len().min(127)]
}

/// The hash a reader compares a password with, and the two salts after it.
fn verifier(password: &[u8], salts: &[u8; 16], user: &[u8]) -> [u8; 48] {
    let mut out = [0; 48];
    out[..32].copy_from_slice(&hash(password, &salts[..8], user));
    out[32..].copy_from_slice(salts);
    out
}

/// Algorithm 2.B: slow on purpose.
fn hash(password: &[u8], salt: &[u8], user: &[u8]) -> [u8; 32] {
    let mut k = Sha256::new()
        .chain_update(password)
        .chain_update(salt)
        .chain_update(user)
        .finalize()
        .to_vec();
    for round in 1.. {
        let mut e = [password, &k, user].concat().repeat(64);
        let len = e.len();
        let (key, iv) = (&k[..16], &k[16..32]);
        // The text is 64 times something, so it always fills its blocks.
        let Ok(_) = Cbc128::new(key.into(), iv.into()).encrypt_padded_mut::<NoPadding>(&mut e, len)
        else {
            unreachable!("64 repeats are whole blocks")
        };
        // 256 is 1 modulo 3, so the first 16 bytes as a number are as good as their sum.
        k = match e[..16].iter().map(|b| u32::from(*b)).sum::<u32>() % 3 {
            0 => Sha256::digest(&e).to_vec(),
            1 => Sha384::digest(&e).to_vec(),
            _ => Sha512::digest(&e).to_vec(),
        };
        if round >= 64 && u32::from(e[len - 1]) <= round - 32 {
            break;
        }
    }
    let mut out = [0; 32];
    out.copy_from_slice(&k[..32]);
    out
}

/// Whole blocks, from a zero start, as the keys are stored.
fn cbc256<const N: usize>(key: &[u8; 32], data: &[u8; N]) -> [u8; N] {
    let mut out = *data;
    let done =
        Cbc256::new(key.into(), &[0; 16].into()).encrypt_padded_mut::<NoPadding>(&mut out, N);
    debug_assert!(done.is_ok(), "{N} is not whole blocks");
    out
}

/// Strings and streams each start with their own random block.
fn sealed(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>, String> {
    let iv: [u8; 16] = random()?;
    let mut out = iv.to_vec();
    out.extend(Cbc256::new(key.into(), &iv.into()).encrypt_padded_vec_mut::<Pkcs7>(data));
    Ok(out)
}

fn seal(object: &mut Object, key: &[u8; 32]) -> Result<(), String> {
    let all = |dict: &mut Dictionary| dict.iter_mut().try_for_each(|(_, v)| seal(v, key));
    match object {
        Object::String(bytes, _) => *bytes = sealed(key, bytes)?,
        Object::Array(items) => items.iter_mut().try_for_each(|item| seal(item, key))?,
        Object::Dictionary(dict) => all(dict)?,
        Object::Stream(stream) => {
            all(&mut stream.dict)?;
            let content = sealed(key, &stream.content)?;
            stream.set_content(content);
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Allowed = Allowed {
        print: true,
        copy: true,
        change: true,
    };

    fn sample() -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let content = doc.add_object(lopdf::Stream::new(
            dictionary! {},
            b"BT /F1 24 Tf 20 100 Td (Readable words) Tj ET".to_vec(),
        ));
        let font = doc.add_object(
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
        );
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 200.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        });
        doc.objects.insert(
            pages,
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
        );
        let info =
            doc.add_object(dictionary! { "Title" => Object::string_literal("Secret title") });
        let root = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", root);
        doc.trailer.set("Info", info);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn nothing_readable_is_left_and_no_two_files_are_alike() {
        let has = |pdf: &[u8], words: &[u8]| pdf.windows(words.len()).any(|w| w == words);
        let plain = sample();
        assert!(has(&plain, b"Readable words") && has(&plain, b"Secret title"));
        let (a, b) = (
            protect(&plain, "pä55", None, ALL).unwrap(),
            protect(&plain, "pä55", None, ALL).unwrap(),
        );
        assert!(!has(&a, b"Readable words") && !has(&a, b"Secret title"));
        assert_ne!(a, b);
        assert!(protect(&a, "again", None, ALL).is_err());
        // For a look with other readers.
        if let Ok(dir) = std::env::var("NOTESYS_KEEP_PDF") {
            std::fs::write(format!("{dir}/open.pdf"), &a).unwrap();
            let strict = Allowed {
                print: false,
                copy: false,
                change: false,
            };
            std::fs::write(
                format!("{dir}/limits.pdf"),
                protect(&plain, "", Some("boss"), strict).unwrap(),
            )
            .unwrap();
        }
    }

    #[test]
    fn limits_are_the_bits_of_the_standard() {
        assert_eq!(ALL.bits(), -4);
        let none = Allowed {
            print: false,
            copy: false,
            change: false,
        };
        assert_eq!(none.bits(), 0xFFFF_F2C0_u32 as i32);
    }
}
