//! Face, finger or PIN in place of the password for locked notebooks.
//!
//! Windows keeps a key that it only uses after Windows Hello said yes. The app lets it sign a
//! fixed text, and the password for the notebooks is encrypted with what comes out. The file alone
//! is therefore of no use, neither on another computer nor to another program of the same user.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Security::Credentials::{
    KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::core::{Array, HSTRING};
use zeroize::Zeroizing;

use crate::model::lock::{self, KdfParams};

const TEXT: &[u8] = b"NoteTypeSys: open locked notebooks";

/// The password, or what went wrong.
type Answer = Result<Zeroizing<String>, String>;
static ANSWER: Mutex<Option<Answer>> = Mutex::new(None);

fn file() -> PathBuf {
    crate::model::archive::app_data_dir().join("hello.bin")
}

/// Whether this computer has Windows Hello set up. It is asked once.
pub fn available() -> bool {
    static YES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *YES.get_or_init(|| {
        let ask = || KeyCredentialManager::IsSupportedAsync()?.get();
        std::thread::spawn(move || ask().unwrap_or(false))
            .join()
            .unwrap_or(false)
    })
}

/// Whether a password is kept.
pub fn is_ready() -> bool {
    file().is_file()
}

pub fn forget() {
    let _ = std::fs::remove_file(file());
}

/// Asks Windows Hello and gives the text that only its key can make.
fn signature(fresh: bool) -> Result<Zeroizing<String>, String> {
    let why = |e: windows::core::Error| format!("Windows Hello did not answer: {}", e.message());
    let name = HSTRING::from("NoteTypeSys");
    let found = if fresh {
        KeyCredentialManager::RequestCreateAsync(
            &name,
            KeyCredentialCreationOption::ReplaceExisting,
        )
    } else {
        KeyCredentialManager::OpenAsync(&name)
    };
    let found = found.and_then(|f| f.get()).map_err(why)?;
    let check = |s: KeyCredentialStatus| match s {
        KeyCredentialStatus::Success => Ok(()),
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Err(String::new())
        }
        _ => Err("Windows Hello did not work. Enter the password.".to_owned()),
    };
    check(found.Status().map_err(why)?)?;
    let sign = || -> windows::core::Result<_> {
        let text = CryptographicBuffer::CreateFromByteArray(TEXT)?;
        found.Credential()?.RequestSignAsync(&text)?.get()
    };
    let signed = sign().map_err(why)?;
    check(signed.Status().map_err(why)?)?;
    let mut bytes = Array::<u8>::new();
    signed
        .Result()
        .and_then(|b| CryptographicBuffer::CopyToByteArray(&b, &mut bytes))
        .map_err(why)?;
    if bytes.len() < 64 {
        return Err("Windows Hello gave no usable answer.".into());
    }
    Ok(Zeroizing::new(super::base64::encode(&bytes)))
}

fn keep(path: &Path, password: &str, secret: &str, params: KdfParams) -> Result<(), String> {
    let sealed = lock::seal(password.as_bytes(), &lock::new_key(secret, params)?)?;
    std::fs::write(path, sealed).map_err(|e| e.to_string())
}

fn kept(path: &Path, secret: &str) -> Answer {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (plain, _) = lock::open(&bytes, secret)?;
    let plain = Zeroizing::new(plain);
    let text = std::str::from_utf8(&plain).map_err(|e| e.to_string())?;
    Ok(Zeroizing::new(text.to_owned()))
}

/// Keeps the password for the next time. Windows asks for the face, finger or PIN once.
pub fn remember(ctx: &egui::Context, password: &str) {
    let (ctx, password) = (ctx.clone(), Zeroizing::new(password.to_owned()));
    std::thread::spawn(move || {
        let done = signature(true).and_then(|s| keep(&file(), &password, &s, KdfParams::STRONG));
        if let Err(e) = done {
            eprintln!("Windows Hello: {e}");
        }
        ctx.request_repaint();
    });
}

/// Asks for the face, finger or PIN; [`answer`] has the password afterwards.
pub fn ask(ctx: &egui::Context) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let got = signature(false).and_then(|s| kept(&file(), &s));
        *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
        ctx.request_repaint();
    });
}

pub fn answer() -> Option<Answer> {
    ANSWER.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_only_comes_back_with_the_same_signature() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hello.bin");
        keep(&path, "sesame", "signature", KdfParams::TEST).unwrap();
        assert_eq!(*kept(&path, "signature").unwrap(), "sesame");
        assert!(kept(&path, "another").is_err());
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"sesame"));
        std::fs::write(&path, b"broken").unwrap();
        assert!(kept(&path, "signature").is_err());
    }
}
