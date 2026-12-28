//! Looks for a newer version on GitHub, and installs it, when the user asks for it.
//!
//! The installer is only started if it is exactly the file that the release describes: GitHub
//! lists the size and SHA-256 of every file. It comes over an encrypted connection from the
//! project's own page.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use serde::Deserialize;

const LATEST: &str = "https://api.github.com/repos/HVNTA-X0X0X/NoteTypeSys/releases/latest";
pub const RELEASES: &str = "https://github.com/HVNTA-X0X0X/NoteTypeSys/releases/latest";
const FROM: &str = "https://github.com/HVNTA-X0X0X/NoteTypeSys/releases/download/";
/// No installer is this large.
const MOST: u64 = 1 << 30;

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    pub version: String,
    /// What has changed, as Markdown.
    pub notes: String,
    /// None if this release has no installer that can be checked.
    pub setup: Option<Setup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    url: String,
    size: u64,
    sha256: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .user_agent("NoteTypeSys")
        .build()
        .into()
}

fn numbers(version: &str) -> Vec<u32> {
    let plain = version.trim().trim_start_matches(['v', 'V']);
    let plain = plain.split(['-', '+']).next().unwrap_or("");
    let mut all: Vec<u32> = plain.split('.').map(|n| n.parse().unwrap_or(0)).collect();
    all.resize(3, 0);
    all
}

fn newer(json: &str, now: &str) -> Result<Option<Newer>, String> {
    let r: Release = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if numbers(&r.tag_name) <= numbers(now) {
        return Ok(None);
    }
    let setup = r.assets.into_iter().find_map(|a| {
        let named = a.name.starts_with("NoteTypeSys-Setup") && a.name.ends_with(".exe");
        let sha256 = a.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let good = named && a.size < MOST && sha256.len() == 64;
        (good && a.browser_download_url.starts_with(FROM)).then_some(Setup {
            url: a.browser_download_url,
            size: a.size,
            sha256,
        })
    });
    Ok(Some(Newer {
        version: r.tag_name.trim_start_matches(['v', 'V']).to_owned(),
        notes: r.body.unwrap_or_default(),
        setup,
    }))
}

/// Asks GitHub. None: this is the newest version. Takes a moment, so call it in the background.
pub fn look() -> Result<Option<Newer>, String> {
    let mut answer = agent()
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub cannot be reached: {e}"))?;
    let json = answer.body_mut().read_to_string();
    newer(&json.map_err(|e| e.to_string())?, env!("CARGO_PKG_VERSION"))
}

/// Whether this copy was put here by the installer. Others are replaced by hand.
pub fn is_installed() -> bool {
    std::env::current_exe().is_ok_and(|e| e.with_file_name("Uninstall.exe").is_file())
}

/// Fetches the installer and checks it. `have` counts the bytes in thousandths of the whole.
pub fn fetch(setup: &Setup, have: &Arc<AtomicU64>) -> Result<PathBuf, String> {
    let dir = crate::model::storage::cache_dir().join("update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = dir.join("setup.part");
    let mut answer = agent().get(&setup.url).call().map_err(|e| e.to_string())?;
    let body = answer.body_mut().as_reader();
    let result = receive(body, setup, &part, have);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    let file = dir.join("NoteTypeSys-Setup.exe");
    std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    Ok(file)
}

fn receive(
    from: impl std::io::Read,
    setup: &Setup,
    to: &Path,
    have: &AtomicU64,
) -> Result<(), String> {
    use sha2::Digest;
    let mut from = from.take(setup.size + 1);
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    let (mut hash, mut got, mut buffer) = (sha2::Sha256::new(), 0_u64, vec![0; 1 << 16]);
    loop {
        let n = from.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        out.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        got += n as u64;
        have.store(got * 1000 / setup.size.max(1), Relaxed);
    }
    out.sync_all().map_err(|e| e.to_string())?;
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    match (got == setup.size, sum == setup.sha256) {
        (true, true) => Ok(()),
        (false, _) => Err("The connection ended early. Try again".into()),
        _ => Err("The file is not the one that was published. It was deleted".into()),
    }
}

pub fn refresh_desktop_shortcut() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Locate executable: {e}"))?;
    let desktop =
        dirs::desktop_dir().ok_or_else(|| "Could not locate Desktop folder".to_owned())?;

    let lnk = desktop.join("NoteTypeSys.lnk");
    let ps_exe = exe.display().to_string().replace('\'', "''");
    let ps_lnk = lnk.display().to_string().replace('\'', "''");
    let ps_dir = exe
        .parent()
        .map(|p| p.display().to_string().replace('\'', "''"))
        .unwrap_or_default();
    let script = format!(
        "$s=(New-Object -COM WScript.Shell).CreateShortcut('{ps_lnk}');$s.TargetPath='{ps_exe}';$s.WorkingDirectory='{ps_dir}';$s.Save()"
    );
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .status()
        .map_err(|e| format!("Run shortcut helper: {e}"))?;
    if !status.success() {
        return Err("Failed to create Windows Desktop shortcut".to_owned());
    }
    Ok(lnk)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, url: &str, digest: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","body":"- New","assets":[
                {{"name":"NoteTypeSys.exe","size":1,"browser_download_url":"{FROM}x"}},
                {{"name":"NoteTypeSys-Setup-v9.exe","size":3,"browser_download_url":"{url}","digest":"{digest}"}}]}}"#
        )
    }

    #[test]
    fn only_a_higher_version_is_newer() {
        let sum = format!("sha256:{}", "a".repeat(64));
        let url = format!("{FROM}v0.10.0/s.exe");
        for (tag, now, is) in [
            ("v0.10.0", "0.9.9", true),
            ("0.7.1", "0.7.1", false),
            ("v0.7", "0.7.1", false),
            ("v0.50", "0.60.0", false),
        ] {
            let found = newer(&release(tag, &url, &sum), now).unwrap();
            assert_eq!(found.is_some(), is, "{tag} after {now}");
        }
        let found = newer(&release("v1.0.0", &url, &sum), "0.7.1")
            .unwrap()
            .unwrap();
        assert!(found.setup.is_some() && found.version == "1.0.0");
    }

    #[test]
    fn an_installer_that_cannot_be_checked_is_not_offered() {
        let sum = format!("sha256:{}", "a".repeat(64));
        let url = format!("{FROM}v1/s.exe");
        for (url, sum) in [
            (url.as_str(), ""),
            (url.as_str(), "md5:1234"),
            ("https://example.com/s.exe", sum.as_str()),
        ] {
            let found = newer(&release("v1.0.0", url, sum), "0.7.1").unwrap();
            assert_eq!(found.unwrap().setup, None, "{url} {sum}");
        }
    }

    #[test]
    fn a_changed_or_cut_off_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("x");
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let setup = Setup {
            url: String::new(),
            size: 3,
            sha256: abc.into(),
        };
        let try_it = |bytes: &[u8]| receive(bytes, &setup, &to, &AtomicU64::new(0));
        assert!(try_it(b"abc").is_ok());
        assert!(try_it(b"abd").is_err() && try_it(b"ab").is_err() && try_it(b"abcd").is_err());
    }
}
