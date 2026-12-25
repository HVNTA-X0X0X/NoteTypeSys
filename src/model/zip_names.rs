//! Names of files inside ZIP archives.

use std::borrow::Cow;
use zip::ZipArchive;
use zip::result::ZipError;

/// The name as text. One that cannot be decoded keeps its readable part, so a single damaged name
/// never stops an import.
pub fn text(name: Result<Cow<'_, str>, ZipError>, raw: &[u8]) -> String {
    name.map_or_else(
        |_| String::from_utf8_lossy(raw).into_owned(),
        Cow::into_owned,
    )
}

/// Every name in the archive, in its order.
pub fn all<R: std::io::Read + std::io::Seek>(
    zip: &ZipArchive<R>,
) -> impl Iterator<Item = String> + '_ {
    zip.file_names()
        .zip(zip.file_names_raw())
        .map(|(name, raw)| text(name, raw))
}
