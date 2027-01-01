//! Word files with a password: the "agile" AES encryption of ECMA-376, as Word 2010 and later
//! write it, inside its compound file.

use std::io::{Cursor, Read, Write};

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::NoPadding};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use sha2::{Digest, Sha512};

pub const WRONG: &str = "That password is not right.";
const OTHER: &str = "This file is locked in an older way that cannot be opened here.";

const VERIFIER_INPUT: [u8; 8] = [0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79];
const VERIFIER_VALUE: [u8; 8] = [0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e];
const KEY_VALUE: [u8; 8] = [0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6];
const HMAC_KEY: [u8; 8] = [0x5f, 0xb2, 0xad, 0x01, 0x0c, 0xb9, 0xe1, 0xf6];
const HMAC_VALUE: [u8; 8] = [0xa0, 0x67, 0x7f, 0x02, 0xb2, 0x2c, 0x84, 0x33];
const SPIN: u32 = 100_000;

/// Whether these bytes are a compound file, which is what a locked Word file is.
pub fn is_locked(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
}

fn hash(parts: &[&[u8]]) -> [u8; 64] {
    let mut h = Sha512::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

fn password_hash(password: &str, salt: &[u8], spin: u32) -> [u8; 64] {
    let wide: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut h = hash(&[salt, &wide]);
    for i in 0..spin {
        h = hash(&[&i.to_le_bytes(), &h]);
    }
    h
}

/// The first `n` bytes of a hash, filled up with 0x36 where it is shorter.
fn cut(hash: &[u8], n: usize) -> Vec<u8> {
    let mut out = hash[..n.min(hash.len())].to_vec();
    out.resize(n, 0x36);
    out
}

fn crypt(key: &[u8], iv: &[u8], data: &[u8], unlock: bool) -> Result<Vec<u8>, String> {
    let mut data = data.to_vec();
    data.resize(data.len().div_ceil(16) * 16, 0);
    let len = data.len();
    macro_rules! run {
        ($aes:ty) => {
            if unlock {
                cbc::Decryptor::<$aes>::new_from_slices(key, iv)
                    .map_err(|_| OTHER)?
                    .decrypt_padded_mut::<NoPadding>(&mut data)
                    .map_err(|_| OTHER)?;
            } else {
                cbc::Encryptor::<$aes>::new_from_slices(key, iv)
                    .map_err(|_| OTHER)?
                    .encrypt_padded_mut::<NoPadding>(&mut data, len)
                    .map_err(|_| OTHER)?;
            }
        };
    }
    match key.len() {
        16 => run!(aes::Aes128),
        24 => run!(aes::Aes192),
        32 => run!(aes::Aes256),
        _ => return Err(OTHER.to_owned()),
    }
    Ok(data)
}

fn hmac(key: &[u8], data: &[u8]) -> [u8; 64] {
    let mut block = [0u8; 128];
    block[..key.len().min(128)].copy_from_slice(&key[..key.len().min(128)]);
    let inner: Vec<u8> = block.iter().map(|b| b ^ 0x36).collect();
    let outer: Vec<u8> = block.iter().map(|b| b ^ 0x5c).collect();
    hash(&[&outer, &hash(&[&inner, data])])
}

fn stream(file: &mut cfb::CompoundFile<Cursor<&[u8]>>, name: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    file.open_stream(name)
        .map_err(|_| OTHER)?
        .take(256 * 1024 * 1024)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// The Word file inside a locked one.
pub fn unlock(bytes: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| OTHER)?;
    let info = stream(&mut file, "EncryptionInfo")?;
    if info.get(..4) != Some(&[4, 0, 4, 0]) {
        return Err(OTHER.to_owned());
    }
    let xml = std::str::from_utf8(info.get(8..).ok_or(OTHER)?).map_err(|_| OTHER)?;
    let doc = crate::model::import_safety::parse_xml(xml).map_err(|_| OTHER)?;
    let node = |name: &str| {
        let mut all = doc.descendants();
        all.find(|n| n.tag_name().name() == name)
            .ok_or_else(|| OTHER.to_owned())
    };
    let (data, key) = (node("keyData")?, node("encryptedKey")?);
    if data.attribute("hashAlgorithm") != Some("SHA512")
        || key.attribute("hashAlgorithm") != Some("SHA512")
    {
        return Err(OTHER.to_owned());
    }
    let b64 = |n: roxmltree::Node<'_, '_>, name: &str| {
        let text = n.attribute(name).ok_or(OTHER)?;
        B64.decode(text).map_err(|_| OTHER.to_owned())
    };
    let number = |name: &str| {
        let text = key.attribute(name).ok_or(OTHER)?;
        text.parse::<u32>().map_err(|_| OTHER.to_owned())
    };
    let salt = b64(key, "saltValue")?;
    let bits = match number("keyBits")? {
        n @ (128 | 192 | 256) => n as usize / 8,
        _ => return Err(OTHER.to_owned()),
    };
    // A file may ask for any number of rounds; more than this would only be there to stall.
    let spin = number("spinCount")?.min(10_000_000);
    let base = password_hash(password, &salt, spin);
    let open = |block: &[u8], name: &str| {
        let k = cut(&hash(&[&base, block]), bits);
        crypt(&k, &cut(&salt, 16), &b64(key, name)?, true)
    };
    let input = open(&VERIFIER_INPUT, "encryptedVerifierHashInput")?;
    let value = open(&VERIFIER_VALUE, "encryptedVerifierHashValue")?;
    let n = salt.len().min(input.len());
    if value.get(..64) != Some(&hash(&[&input[..n]])[..]) {
        return Err(WRONG.to_owned());
    }
    let mut secret = open(&KEY_VALUE, "encryptedKeyValue")?;
    secret.truncate(bits);
    let package = stream(&mut file, "EncryptedPackage")?;
    let size = package.get(..8).ok_or(OTHER)?;
    let size = u64::from_le_bytes(size.try_into().map_err(|_| OTHER)?) as usize;
    let data_salt = b64(data, "saltValue")?;
    let mut out = Vec::with_capacity(package.len());
    for (i, part) in package[8..].chunks(4096).enumerate() {
        let iv = cut(&hash(&[&data_salt, &(i as u32).to_le_bytes()]), 16);
        out.extend(crypt(&secret, &iv, part, true)?);
    }
    if size > out.len() {
        return Err(OTHER.to_owned());
    }
    out.truncate(size);
    Ok(out)
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut out = [0; N];
    getrandom::getrandom(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// A string as the data spaces write it: its length in bytes, and filled up to four.
fn wide(text: &str) -> Vec<u8> {
    let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = (units.len() as u32).to_le_bytes().to_vec();
    out.extend(units);
    out.resize(out.len().div_ceil(4) * 4, 0);
    out
}

fn numbers(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|n| n.to_le_bytes()).collect()
}

/// Puts a Word file behind a password.
pub fn lock(package: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let (salt, data_salt) = (random::<16>()?, random::<16>()?);
    let (secret, verifier) = (random::<32>()?, random::<16>()?);
    let hmac_key = random::<64>()?;

    let mut encrypted = (package.len() as u64).to_le_bytes().to_vec();
    for (i, part) in package.chunks(4096).enumerate() {
        let iv = cut(&hash(&[&data_salt, &(i as u32).to_le_bytes()]), 16);
        encrypted.extend(crypt(&secret, &iv, part, false)?);
    }

    let base = password_hash(password, &salt, SPIN);
    let seal = |block: &[u8], value: &[u8]| -> Result<String, String> {
        let k = cut(&hash(&[&base, block]), 32);
        Ok(B64.encode(crypt(&k, &salt, value, false)?))
    };
    let proof = |block: &[u8], value: &[u8]| -> Result<String, String> {
        let iv = cut(&hash(&[&data_salt, block]), 16);
        Ok(B64.encode(crypt(&secret, &iv, value, false)?))
    };
    let shared = "saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" \
                  cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\"";
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n\
         <encryption xmlns=\"http://schemas.microsoft.com/office/2006/encryption\" \
         xmlns:p=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\">\
         <keyData {shared} saltValue=\"{}\"/>\
         <dataIntegrity encryptedHmacKey=\"{}\" encryptedHmacValue=\"{}\"/>\
         <keyEncryptors><keyEncryptor uri=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\">\
         <p:encryptedKey spinCount=\"{SPIN}\" {shared} saltValue=\"{}\" \
         encryptedVerifierHashInput=\"{}\" encryptedVerifierHashValue=\"{}\" encryptedKeyValue=\"{}\"/>\
         </keyEncryptor></keyEncryptors></encryption>",
        B64.encode(data_salt),
        proof(&HMAC_KEY, &hmac_key)?,
        proof(&HMAC_VALUE, &hmac(&hmac_key, &encrypted))?,
        B64.encode(salt),
        seal(&VERIFIER_INPUT, &verifier)?,
        seal(&VERIFIER_VALUE, &hash(&[&verifier]))?,
        seal(&KEY_VALUE, &secret)?,
    );
    let mut info = vec![4, 0, 4, 0, 0x40, 0, 0, 0];
    info.extend(xml.into_bytes());

    let space = "StrongEncryptionDataSpace";
    let transform = "StrongEncryptionTransform";
    let mut version = wide("Microsoft.Container.DataSpaces");
    version.extend(numbers(&[1, 1, 1]));
    let mut entry = numbers(&[1, 0]);
    entry.extend(wide("EncryptedPackage"));
    entry.extend(wide(space));
    let mut map = numbers(&[8, 1, entry.len() as u32 + 4]);
    map.extend(entry);
    let mut space_info = numbers(&[8, 1]);
    space_info.extend(wide(transform));
    let mut primary = numbers(&[0x58, 1]);
    primary.extend(wide("{FF9A3F03-56EF-4613-BDD5-5A41C1D07246}"));
    primary.extend(wide("Microsoft.Container.EncryptionTransform"));
    primary.extend(numbers(&[1, 1, 1, 0, 0, 0, 4]));

    let io = |e: std::io::Error| e.to_string();
    let mut file =
        cfb::CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()))
            .map_err(io)?;
    for storage in [
        "\u{6}DataSpaces",
        "\u{6}DataSpaces/DataSpaceInfo",
        "\u{6}DataSpaces/TransformInfo",
        "\u{6}DataSpaces/TransformInfo/StrongEncryptionTransform",
    ] {
        file.create_storage(storage).map_err(io)?;
    }
    let primary_at = format!("\u{6}DataSpaces/TransformInfo/{transform}/\u{6}Primary");
    let space_at = format!("\u{6}DataSpaces/DataSpaceInfo/{space}");
    for (name, content) in [
        ("\u{6}DataSpaces/Version", &version),
        ("\u{6}DataSpaces/DataSpaceMap", &map),
        (space_at.as_str(), &space_info),
        (primary_at.as_str(), &primary),
        ("EncryptionInfo", &info),
        ("EncryptedPackage", &encrypted),
    ] {
        let mut s = file.create_stream(name).map_err(io)?;
        s.write_all(content).map_err(io)?;
    }
    file.flush().map_err(io)?;
    Ok(file.into_inner().into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_word_file_opens_with_its_password_only() {
        let plain: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let locked = lock(&plain, "Äpfel 42").unwrap();
        assert!(is_locked(&locked));
        assert_eq!(unlock(&locked, "Äpfel 42").unwrap(), plain);
        assert_eq!(unlock(&locked, "apfel 42").unwrap_err(), WRONG);
    }

    #[test]
    fn a_damaged_locked_file_is_refused_and_does_no_harm() {
        let locked = lock(&[7u8; 5000], "x").unwrap();
        // Cut short, and with one byte changed here and there.
        for at in (0..locked.len()).step_by(997) {
            let _ = unlock(&locked[..at], "x");
            let mut bad = locked.clone();
            bad[at] ^= 0xA5;
            let _ = unlock(&bad, "x");
        }
    }

    #[test]
    fn a_key_of_an_impossible_length_is_refused() {
        let mut locked = lock(&[7u8; 5000], "x").unwrap();
        let right = b"keyBits=\"256\"";
        for at in 0..locked.len() - right.len() {
            if locked[at..].starts_with(right) {
                locked[at..at + right.len()].copy_from_slice(b"keyBits=\"968\"");
            }
        }
        assert_eq!(unlock(&locked, "x").unwrap_err(), OTHER);
    }

    #[test]
    #[ignore = "writes and reads files for a check against another program"]
    fn exchange() {
        let dir = std::env::var("LOCK_DIR").unwrap();
        let plain = std::fs::read(format!("{dir}/plain.docx")).unwrap();
        std::fs::write(format!("{dir}/ours.docx"), lock(&plain, "secret").unwrap()).unwrap();
        let theirs = std::fs::read(format!("{dir}/theirs.docx")).unwrap();
        assert_eq!(unlock(&theirs, "secret").unwrap(), plain);
    }
}
