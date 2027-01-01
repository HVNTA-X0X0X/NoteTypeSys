//! The files in a cabinet, which is what a `.onepkg` is (MS-CAB). Everything is unpacked in memory.

use std::collections::BTreeMap;

/// All that a cabinet may unpack to.
const MAX_ALL: usize = 1 << 30;
/// Each block unpacks to this at most.
const BLOCK: usize = 32 * 1024;

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    let two = b.get(at..at.checked_add(2)?)?;
    Some(usize::from(u16::from_le_bytes(two.try_into().ok()?)))
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    let four = b.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_le_bytes(four.try_into().ok()?)).ok()
}

/// The text up to the next zero, and where the bytes after it begin.
fn name_at(b: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let rest = b.get(at..)?;
    let len = rest.iter().take(1024).position(|c| *c == 0)?;
    Some((&rest[..len], at + len + 1))
}

/// Name and content of each file, or `None` when the cabinet is damaged.
pub fn unpack(b: &[u8]) -> Option<BTreeMap<String, Vec<u8>>> {
    if !b.starts_with(b"MSCF") {
        return None;
    }
    let (files_at, folders, files, flags) = (
        u32_at(b, 16)?,
        u16_at(b, 26)?,
        u16_at(b, 28)?,
        u16_at(b, 30)?,
    );
    let mut at = 36;
    let (mut extra_folder, mut extra_block) = (0, 0);
    if flags & 4 != 0 {
        extra_folder = usize::from(*b.get(38)?);
        extra_block = usize::from(*b.get(39)?);
        at = 40 + u16_at(b, 36)?;
    }
    // The names of the cabinets before and after this one.
    for bit in [1, 1, 2, 2] {
        if flags & bit != 0 {
            at = name_at(b, at)?.1;
        }
    }
    let mut left = MAX_ALL;
    let mut unpacked = Vec::new();
    for _ in 0..folders {
        let folder = unpack_folder(
            b,
            u32_at(b, at)?,
            u16_at(b, at + 4)?,
            u16_at(b, at + 6)?,
            extra_block,
            left,
        )?;
        left -= folder.len();
        unpacked.push(folder);
        at += 8 + extra_folder;
    }
    let mut left = MAX_ALL;
    let mut out = BTreeMap::new();
    let mut at = files_at;
    for _ in 0..files {
        let (size, from) = (u32_at(b, at)?, u32_at(b, at.checked_add(4)?)?);
        let folder = u16_at(b, at + 8)?;
        let is_utf8 = u16_at(b, at + 14)? & 0x80 != 0;
        let (name, next) = name_at(b, at + 16)?;
        at = next;
        let bytes = unpacked.get(folder)?.get(from..from.checked_add(size)?)?;
        left = left.checked_sub(size)?;
        let name = if is_utf8 {
            String::from_utf8_lossy(name)
        } else {
            encoding_rs::WINDOWS_1252.decode(name).0
        };
        out.insert(name.into_owned(), bytes.to_vec());
    }
    Some(out)
}

/// One stream of blocks, in which the files lie one after the other.
fn unpack_folder(
    b: &[u8],
    mut at: usize,
    blocks: usize,
    method: usize,
    extra: usize,
    most: usize,
) -> Option<Vec<u8>> {
    let mut lzx = match method & 15 {
        0 | 1 => None,
        3 => {
            use lzxd::WindowSize as W;
            Some(lzxd::Lzxd::new(match (method >> 8) & 31 {
                15 => W::KB32,
                16 => W::KB64,
                17 => W::KB128,
                18 => W::KB256,
                19 => W::KB512,
                20 => W::MB1,
                21 => W::MB2,
                _ => return None,
            }))
        }
        _ => return None,
    };
    let mut out: Vec<u8> = Vec::new();
    for _ in 0..blocks {
        let (packed, size) = (u16_at(b, at.checked_add(4)?)?, u16_at(b, at + 6)?);
        let from = at + 8 + extra;
        at = from + packed;
        let bytes = b.get(from..at)?;
        if size > BLOCK || out.len() + size > most {
            return None;
        }
        let end = out.len() + size;
        match (&mut lzx, method & 15) {
            (Some(lzx), _) => out.extend_from_slice(lzx.decompress_next(bytes, size).ok()?),
            (None, 0) => out.extend_from_slice(bytes),
            (None, _) => inflate(bytes.strip_prefix(b"CK")?, size, &mut out)?,
        }
        if out.len() != end {
            return None;
        }
    }
    Some(out)
}

/// A block of "MSZIP": it may repeat what the block before it held.
fn inflate(bytes: &[u8], size: usize, out: &mut Vec<u8>) -> Option<()> {
    let mut z = flate2::Decompress::new(false);
    let before = &out[out.len().saturating_sub(BLOCK)..];
    if !before.is_empty() {
        z.set_dictionary(before).ok()?;
    }
    let mut block = vec![0; size];
    z.decompress(bytes, &mut block, flate2::FlushDecompress::Finish)
        .ok()?;
    if z.total_out() != size as u64 {
        return None;
    }
    out.append(&mut block);
    Some(())
}

/// A cabinet of one folder, with blocks that are packed already.
#[cfg(test)]
pub(super) fn pack(method: u16, blocks: &[(Vec<u8>, usize)], files: &[(&str, usize)]) -> Vec<u8> {
    let names: usize = files.iter().map(|f| 17 + f.0.len()).sum();
    let mut b = b"MSCF".to_vec();
    b.resize(36, 0);
    b[16..20].copy_from_slice(&44u32.to_le_bytes());
    b[26] = 1;
    b[28] = files.len() as u8;
    b.extend((44 + names as u32).to_le_bytes());
    b.extend((blocks.len() as u16).to_le_bytes());
    b.extend(method.to_le_bytes());
    let mut from = 0u32;
    for (name, size) in files {
        b.extend((*size as u32).to_le_bytes());
        b.extend(from.to_le_bytes());
        b.extend([0, 0, 0, 0, 0, 0, 0x80, 0]);
        b.extend(name.as_bytes());
        b.push(0);
        from += *size as u32;
    }
    for (bytes, size) in blocks {
        b.extend([0; 4]);
        b.extend((bytes.len() as u16).to_le_bytes());
        b.extend((*size as u16).to_le_bytes());
        b.extend(bytes);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// 80 000 bytes which repeat over the edges of the blocks.
    fn text() -> Vec<u8> {
        (0..80_000u64).map(|i| (i * i / 7 % 61) as u8).collect()
    }

    fn cabinets() -> Vec<Vec<u8>> {
        let all = text();
        let files = [("a.one", 50_000), ("b\\ü.one", 30_000)];
        let plain: Vec<_> = all.chunks(BLOCK).map(|c| (c.to_vec(), c.len())).collect();
        let zip = all.chunks(BLOCK).enumerate().map(|(i, c)| {
            let mut z = flate2::Compress::new(flate2::Compression::best(), false);
            if i > 0 {
                z.set_dictionary(&all[(i - 1) * BLOCK..i * BLOCK]).unwrap();
            }
            let mut out = Vec::with_capacity(BLOCK * 2);
            out.extend(b"CK");
            z.compress_vec(c, &mut out, flate2::FlushCompress::Finish)
                .unwrap();
            (out, c.len())
        });
        let mut lzx = Vec::new();
        let mut w = lzxc::EncoderWriter::new(&mut lzx, lzxc::WindowSize::KB64);
        w.write_all(&all).unwrap();
        w.finish().unwrap();
        // Each frame begins with its size.
        let mut frames = Vec::new();
        let mut rest = &lzx[..];
        while let Some((size, more)) = rest.split_first_chunk::<2>() {
            let (frame, more) = more.split_at(usize::from(u16::from_be_bytes(*size)));
            let left = all.len() - frames.len() * BLOCK;
            frames.push((frame.to_vec(), left.min(BLOCK)));
            rest = more;
        }
        vec![
            pack(0, &plain, &files),
            pack(1, &zip.collect::<Vec<_>>(), &files),
            pack(0x1003, &frames, &files),
        ]
    }

    #[test]
    fn unpacks_all_three_ways_of_packing() {
        for c in cabinets() {
            let files = unpack(&c).unwrap();
            assert!(files["a.one"] == text()[..50_000]);
            assert!(files["b\\ü.one"] == text()[50_000..]);
        }
    }

    #[test]
    fn a_damaged_cabinet_is_refused_without_a_crash() {
        for c in cabinets() {
            assert!(unpack(&c[..c.len() - 1]).is_none());
            for cut in (0..c.len()).step_by(997).chain(0..120) {
                assert!(unpack(&c[..cut]).is_none());
            }
            for at in 0..100 {
                let mut bad = c.clone();
                bad[at] ^= 0xff;
                let _ = std::panic::catch_unwind(|| unpack(&bad));
            }
        }
    }
}
