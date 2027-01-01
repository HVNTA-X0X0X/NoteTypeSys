//! Looks for a newer version on GitHub, and installs it: when the user asks for it, or by itself
//! when the app is closed.
//!
//! An installed copy starts the installer. A portable copy swaps its own files and leaves `Data`
//! alone. The file that was fetched is only used if it is exactly the file that the release describes: GitHub
//! lists the size and SHA-256 of every file. It comes over an encrypted connection from the
//! project's own page. Once there is a [`SIGNING_KEY`], the list of checksums must also be signed
//! with it, so that not even somebody who takes over that page can send out a program.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;

const LATEST: &str = "https://api.github.com/repos/HVNTA-X0X0X/NoteTypeSys/releases/latest";
pub const RELEASES: &str = "https://github.com/HVNTA-X0X0X/NoteTypeSys/releases/latest";
const FROM: &str = "https://github.com/HVNTA-X0X0X/NoteTypeSys/releases/download/";

/// Where to ask, and where files must come from. Builds for developers can ask a server of their
/// own (`NOTESYS_UPDATES`); in a release this cannot be changed.
fn source() -> (String, String) {
    if cfg!(debug_assertions)
        && let Ok(own) = std::env::var("NOTESYS_UPDATES")
    {
        return (format!("{own}latest"), own);
    }
    (LATEST.into(), FROM.into())
}

/// The public key for updates: the middle line of `notetypesys-signing.pub`. The private key is only
/// with the owner; `docs/SIGNING.md` says how to make both. While this is empty, updates are
/// checked by their checksum alone.
const SIGNING_KEY: &str = "";
/// The checksums of all files of a release, as the workflow writes them. The signature lies beside
/// them, with `.sig` at the end.
const SUMS: &str = "SHA256SUMS.txt";
const UNSIGNED: &str = "The new version is not signed by NoteTypeSys. It was not installed";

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
    /// None if this copy cannot replace itself, or if the release has no file that can be checked.
    pub setup: Option<Setup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    name: String,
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

/// How this copy of the app came here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copy {
    Installed,
    Portable,
    /// Replaced by hand, or by a package manager.
    Other,
}

pub fn this_copy() -> Copy {
    if crate::model::storage::portable().is_some() {
        Copy::Portable
    } else if std::env::current_exe().is_ok_and(|e| e.with_file_name("Uninstall.exe").is_file()) {
        Copy::Installed
    } else {
        Copy::Other
    }
}

impl Copy {
    fn wants(self, name: &str) -> bool {
        match self {
            Self::Installed => name.starts_with("NoteTypeSys-Setup") && name.ends_with(".exe"),
            Self::Portable => name.starts_with("NoteTypeSys") && name.ends_with("-portable.zip"),
            Self::Other => false,
        }
    }

    /// The file as the workflow names it. The signed list has the version only in this name, so an
    /// old, signed program cannot be passed off as a new one.
    fn exact(self, version: &str) -> String {
        match self {
            Self::Portable => format!("NoteTypeSys-v{version}-portable.zip"),
            _ => format!("NoteTypeSys-Setup-v{version}.exe"),
        }
    }

    fn file(self) -> &'static str {
        match self {
            Self::Portable => "NoteTypeSys-portable.zip",
            _ => "NoteTypeSys-Setup.exe",
        }
    }
}

fn newer(json: &str, now: &str, copy: Copy, from: &str) -> Result<Option<Newer>, String> {
    let r: Release = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if numbers(&r.tag_name) <= numbers(now) {
        return Ok(None);
    }
    let setup = r.assets.into_iter().find_map(|a| {
        let sha256 = a.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let good = copy.wants(&a.name) && a.size < MOST && sha256.len() == 64;
        (good && a.browser_download_url.starts_with(from)).then_some(Setup {
            name: a.name,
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
    let (latest, from) = source();
    let mut answer = agent()
        .get(&latest)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub cannot be reached: {e}"))?;
    let json = answer.body_mut().read_to_string();
    let json = json.map_err(|e| e.to_string())?;
    let found = newer(&json, env!("CARGO_PKG_VERSION"), this_copy(), &from)?;
    if let Some((new, setup)) = found.as_ref().and_then(|n| Some((n, n.setup.as_ref()?)))
        && !SIGNING_KEY.is_empty()
    {
        let folder = setup.url.rsplit_once('/').ok_or(UNSIGNED)?.0;
        let get = |name: &str| {
            let mut answer = match agent().get(format!("{folder}/{name}")).call() {
                Err(ureq::Error::StatusCode(_)) => return Err(UNSIGNED.to_owned()),
                other => other.map_err(|e| e.to_string())?,
            };
            answer.body_mut().read_to_vec().map_err(|e| e.to_string())
        };
        let (sums, signature) = (get(SUMS)?, get(&format!("{SUMS}.sig"))?);
        if !signed(SIGNING_KEY, &sums, &signature)
            || !listed(&sums, setup, &this_copy().exact(&new.version))
        {
            return Err(UNSIGNED.into());
        }
    }
    Ok(found)
}

/// Whether `text` was signed with the private key to this public one. A key that cannot be read
/// signs nothing.
fn signed(key: &str, text: &[u8], signature: &[u8]) -> bool {
    use base64::Engine as _;
    // What comes before the 32 bytes of the key in the file that OpenSSL writes.
    const ED25519: [u8; 12] = [
        0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
    ];
    let key = base64::engine::general_purpose::STANDARD.decode(key.trim());
    let key = key.unwrap_or_default();
    let Some(key) = key.strip_prefix(&ED25519) else {
        return false;
    };
    let key = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key);
    key.verify(text, signature).is_ok()
}

/// Whether the signed list has this very file.
fn listed(sums: &[u8], setup: &Setup, exact: &str) -> bool {
    let sums = String::from_utf8_lossy(sums);
    let has = |l: &str| l.split_once("  ") == Some((setup.sha256.as_str(), exact));
    setup.name == exact && sums.lines().any(has)
}

fn update_dir() -> PathBuf {
    crate::model::storage::cache_dir().join("update")
}

/// Fetches the new version and checks it. `have` counts the bytes in thousandths of the whole.
pub fn fetch(setup: &Setup, have: &Arc<AtomicU64>) -> Result<PathBuf, String> {
    let dir = update_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(this_copy().file());
    // It may be there from last time.
    if checked(&file, setup).is_ok() {
        return Ok(file);
    }
    let part = dir.join("setup.part");
    let mut answer = agent().get(&setup.url).call().map_err(|e| e.to_string())?;
    let body = answer.body_mut().as_reader();
    let result = receive(body, setup, &part, have);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
    Ok(file)
}

fn receive(
    from: impl std::io::Read,
    setup: &Setup,
    to: &Path,
    have: &AtomicU64,
) -> Result<(), String> {
    let mut out = std::fs::File::create(to).map_err(|e| e.to_string())?;
    copy_checked(from, setup, &mut out, have)?;
    out.sync_all().map_err(|e| e.to_string())
}

/// Opens the file if it is the published one. Nobody can change it until the handle is dropped.
fn checked(file: &Path, setup: &Setup) -> Result<std::fs::File, String> {
    use std::os::windows::fs::OpenOptionsExt as _;
    let mut open = std::fs::OpenOptions::new();
    let read = windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let held = open.read(true).share_mode(read).open(file);
    let held = held.map_err(|e| e.to_string())?;
    copy_checked(&held, setup, &mut std::io::sink(), &AtomicU64::new(0))?;
    Ok(held)
}

fn copy_checked(
    from: impl std::io::Read,
    setup: &Setup,
    out: &mut dyn std::io::Write,
    have: &AtomicU64,
) -> Result<(), String> {
    use sha2::Digest;
    let mut from = from.take(setup.size + 1);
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
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    match (got == setup.size, sum == setup.sha256) {
        (true, true) => Ok(()),
        (false, _) => Err("The connection ended early. Try again".into()),
        _ => Err("The file is not the one that was published. It was deleted".into()),
    }
}

// ---- by itself ----------------------------------------------------------------------------------

/// A version that is here and waits until the app is closed.
struct Ready {
    version: String,
    setup: Setup,
    file: PathBuf,
    /// Open the app again afterwards.
    reopen: bool,
}

static READY: Mutex<Option<Ready>> = Mutex::new(None);

fn ready() -> std::sync::MutexGuard<'static, Option<Ready>> {
    READY.lock().unwrap_or_else(|e| e.into_inner())
}

/// The version that will be put in when the app closes.
pub fn waiting() -> Option<String> {
    ready().as_ref().map(|r| r.version.clone())
}

/// Puts this version in when the app closes.
pub fn at_close(newer: &Newer, file: PathBuf, reopen: bool) {
    if let Some(setup) = newer.setup.clone() {
        *ready() = Some(Ready {
            version: newer.version.clone(),
            setup,
            file,
            reopen,
        });
    }
}

/// The user does not want updates by themselves any more.
pub fn forget() {
    *ready() = None;
}

/// GitHub is asked no more often than this.
const EVERY: Duration = Duration::from_secs(20 * 3600);

/// Looks once a day and fetches what is new. The version, if there is one to tell the user about.
pub fn by_itself() -> Option<String> {
    let copy = this_copy();
    let dir = update_dir();
    let _ = std::fs::create_dir_all(&dir);
    let looked = dir.join("looked");
    let age = std::fs::metadata(&looked).and_then(|m| m.modified());
    if age.is_ok_and(|t| t.elapsed().is_ok_and(|e| e < EVERY)) {
        return None;
    }
    // Without a connection it tries again at the next start.
    let found = look().ok()?;
    let Some(found) = found else {
        let _ = std::fs::write(&looked, "");
        for old in [Copy::Installed.file(), Copy::Portable.file()] {
            let _ = std::fs::remove_file(dir.join(old));
        }
        return None;
    };
    let no = std::fs::read_to_string(dir.join("declined")).unwrap_or_default();
    if copy == Copy::Other || no.trim() == found.version {
        let _ = std::fs::write(&looked, "");
        return (no.trim() != found.version).then_some(found.version);
    }
    let file = fetch(found.setup.as_ref()?, &Arc::default()).ok()?;
    at_close(&found, file, false);
    Some(found.version)
}

/// The last thing the app does. Everything is saved by now.
pub fn finish() {
    let Some(r) = ready().take() else { return };
    // SAFETY: Only reads a number of the system.
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(0x2000) } != 0 {
        // Windows is shutting down.
        return;
    }
    let done = match this_copy() {
        Copy::Installed => start_installer(&r),
        Copy::Portable => swap_this(&r),
        Copy::Other => return,
    };
    if let Err(e) = done {
        log_info!("update", "{e}");
    }
}

fn start_installer(r: &Ready) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::Foundation::{ERROR_CANCELLED, GetLastError};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    let _held = checked(&r.file, &r.setup)?;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let (verb, file) = (wide("runas".as_ref()), wide(r.file.as_os_str()));
    let args = wide("--silent --update".as_ref());
    // SAFETY: Zero is a valid value for every field of this structure.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = args.as_ptr();
    // SAFETY: The texts end in zero and live until the call returns.
    let (ok, why) = unsafe { (ShellExecuteExW(&mut info), GetLastError()) };
    if ok != 0 {
        return Ok(());
    }
    if why == ERROR_CANCELLED {
        // The user said no to Windows. Do not ask again for this version.
        let _ = std::fs::write(update_dir().join("declined"), &r.version);
    }
    Err(format!("the installer did not start ({why})"))
}

fn swap_this(r: &Ready) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = exe.parent().ok_or("no folder")?;
    let zip = checked(&r.file, &r.setup)?;
    swap(zip, folder)?;
    let _ = std::fs::remove_file(&r.file);
    if r.reopen {
        let mut next = std::process::Command::new(&exe);
        let _ = next.arg(crate::starting::AGAIN).spawn();
    }
    Ok(())
}

const OLD: &str = "old-version";
const NEW: &str = "new-version";

/// Takes the files of the program out of `zip` and puts them into `folder`. A program that runs
/// can be renamed, but not replaced, so the files before get another name until the next start.
/// If anything fails, they are put back.
fn swap(zip: impl std::io::Read + std::io::Seek, folder: &Path) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(zip).map_err(|e| e.to_string())?;
    let mut names: Vec<String> = Vec::new();
    let aside = |name: &str, end: &str| folder.join(format!("{name}.{end}"));
    let unpacked = (|| {
        for i in 0..zip.len() {
            let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
            // One folder with the files of the program. Anything deeper is not ours.
            let path = file.name().map_err(|e| e.to_string())?.replace('\\', "/");
            let Some((_, name)) = path.split_once('/') else {
                continue;
            };
            let plain = |c: char| c.is_ascii_alphanumeric() || "._- ".contains(c);
            if name.is_empty() || !name.chars().all(plain) || name.starts_with('.') {
                continue;
            }
            // This file makes the copy a portable one, and is there already.
            if name.eq_ignore_ascii_case("portable.txt") {
                continue;
            }
            names.push(name.to_owned());
            let mut out = std::fs::File::create(aside(name, NEW)).map_err(|e| e.to_string())?;
            std::io::copy(&mut file, &mut out).map_err(|e| e.to_string())?;
            out.sync_all().map_err(|e| e.to_string())?;
        }
        let program = names.iter().any(|n| n == "NoteTypeSys.exe");
        program.then_some(()).ok_or("the program is missing".into())
    })();
    let moved: Result<(), (usize, String)> = match unpacked {
        Err(e) => Err((0, e)),
        Ok(()) => names.iter().enumerate().try_for_each(|(i, name)| {
            let here = folder.join(name);
            let old = aside(name, OLD);
            let _ = std::fs::remove_file(&old);
            if here.exists() {
                std::fs::rename(&here, &old).map_err(|e| (i, e.to_string()))?;
            }
            std::fs::rename(aside(name, NEW), &here).map_err(|e| (i + 1, e.to_string()))
        }),
    };
    moved.map_err(|(touched, e)| {
        for name in &names[..touched] {
            if aside(name, OLD).exists() {
                let _ = std::fs::rename(aside(name, OLD), folder.join(name));
            }
        }
        for name in &names {
            let _ = std::fs::remove_file(aside(name, NEW));
        }
        e
    })
}

/// Removes what the last update of a portable copy left behind.
pub fn clean_up() {
    if this_copy() != Copy::Portable {
        return;
    }
    let exe = std::env::current_exe().ok();
    let files = exe.and_then(|e| std::fs::read_dir(e.parent()?).ok());
    for file in files.into_iter().flatten().flatten() {
        let name = file.file_name();
        if [OLD, NEW]
            .iter()
            .any(|end| name.to_string_lossy().ends_with(&format!(".{end}")))
        {
            let _ = std::fs::remove_file(file.path());
        }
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
    let status = std::process::Command::new(crate::guard::powershell())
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
    use std::io::Write as _;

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
            let found = newer(&release(tag, &url, &sum), now, Copy::Installed, FROM).unwrap();
            assert_eq!(found.is_some(), is, "{tag} after {now}");
        }
        let found = newer(
            &release("v1.0.0", &url, &sum),
            "0.7.1",
            Copy::Installed,
            FROM,
        )
        .unwrap()
        .unwrap();
        assert!(found.setup.is_some() && found.version == "1.0.0");
        // This release has only an installer, so the other copies are told about it at most.
        for copy in [Copy::Portable, Copy::Other] {
            let found = newer(&release("v1.0.0", &url, &sum), "0.7.1", copy, FROM).unwrap();
            assert_eq!(found.unwrap().setup, None);
        }
        assert!(Copy::Portable.wants("NoteTypeSys-v0.8.0-portable.zip"));
        assert!(!Copy::Portable.wants("NoteTypeSys-v0.8.0-standalone.zip"));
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
            let found =
                newer(&release("v1.0.0", url, sum), "0.7.1", Copy::Installed, FROM).unwrap();
            assert_eq!(found.unwrap().setup, None, "{url} {sum}");
        }
    }

    #[test]
    fn only_what_the_owner_signed_is_taken() {
        use base64::Engine as _;
        use ring::signature::{Ed25519KeyPair, KeyPair as _};
        // The published example key of RFC 8032, 7.1, test 1. It protects nothing.
        let seed = [
            0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec,
            0x2c, 0xc4, 0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69, 0x19, 0x70, 0x3b, 0xac, 0x03,
            0x1c, 0xae, 0x7f, 0x60,
        ];
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        // The same key as OpenSSL writes it into its file.
        let key = "MCowBQYDK2VwAyEA11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";
        let raw = base64::engine::general_purpose::STANDARD
            .decode(key)
            .unwrap();
        assert_eq!(&raw[12..], pair.public_key().as_ref());

        let sum = "a".repeat(64);
        let sums = format!("{sum}  NoteTypeSys-Setup-v0.8.0.exe\r\n");
        let sums = sums.as_bytes();
        let signature = pair.sign(sums);
        let signature = signature.as_ref();
        assert!(signed(key, sums, signature));
        assert!(!signed(key, &sums[1..], signature));
        assert!(!signed(key, sums, &signature[1..]));
        // An empty or broken key takes nothing.
        for wrong in ["", "x", &key[4..], &key.replace("11qY", "21qY")] {
            assert!(!signed(wrong, sums, signature), "{wrong}");
        }

        let setup = |name: &str, sha256: &str| Setup {
            name: name.into(),
            url: String::new(),
            size: 1,
            sha256: sha256.into(),
        };
        let name = Copy::Installed.exact("0.8.0");
        assert!(listed(sums, &setup(&name, &sum), &name));
        assert!(!listed(sums, &setup(&name, &"b".repeat(64)), &name));
        // The old program under the name of a new version, and as itself.
        let new = Copy::Installed.exact("9.0.0");
        assert!(!listed(sums, &setup(&new, &sum), &new));
        assert!(!listed(sums, &setup(&name, &sum), &new));
        assert!(Copy::Portable.wants(&Copy::Portable.exact("0.8.0")));
    }

    #[test]
    fn the_key_for_updates_is_empty_or_whole() {
        use base64::Engine as _;
        let raw = base64::engine::general_purpose::STANDARD.decode(SIGNING_KEY);
        assert!(matches!(raw.unwrap().len(), 0 | 44));
    }

    fn packed(files: &[(&str, &str)]) -> std::io::Cursor<Vec<u8>> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in files {
            let how = zip::write::SimpleFileOptions::default();
            zip.start_file(*name, how).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap()
    }

    #[test]
    fn a_portable_copy_gets_the_new_program_and_keeps_its_notes() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let read = |name: &str| std::fs::read_to_string(at(name)).unwrap_or_default();
        std::fs::create_dir(at("Data")).unwrap();
        for name in ["NoteTypeSys.exe", "a.dll", "portable.txt", "Data/notes"] {
            std::fs::write(at(name), "mine").unwrap();
        }
        let new = packed(&[
            ("N-portable/NoteTypeSys.exe", "new"),
            ("N-portable\\a.dll", "new"),
            ("N-portable/b.dll", "new"),
            ("N-portable/portable.txt", "new"),
            ("N-portable/Data/notes", "new"),
            ("N-portable/../../evil.exe", "new"),
        ]);
        swap(new, dir.path()).unwrap();
        for name in ["NoteTypeSys.exe", "a.dll", "b.dll"] {
            assert_eq!(read(name), "new", "{name}");
        }
        assert_eq!(
            (read("portable.txt"), read("Data/notes")),
            ("mine".into(), "mine".into())
        );
        assert!(!dir.path().parent().unwrap().join("evil.exe").exists());
    }

    #[test]
    fn an_update_that_fails_half_way_leaves_the_program_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("NoteTypeSys.exe"), "mine").unwrap();
        // The file before cannot step aside, because a folder has that name.
        std::fs::write(at("b.dll"), "mine").unwrap();
        std::fs::create_dir_all(at("b.dll.old-version/x")).unwrap();
        let new = [("N/NoteTypeSys.exe", "new"), ("N/b.dll", "new")];
        assert!(swap(packed(&new), dir.path()).is_err());
        // Without the program it is not an update at all.
        assert!(swap(packed(&[("N/b.dll", "new")]), dir.path()).is_err());
        for name in ["NoteTypeSys.exe", "b.dll"] {
            assert_eq!(std::fs::read_to_string(at(name)).unwrap(), "mine");
            assert!(!at(&format!("{name}.new-version")).exists());
        }
    }

    #[test]
    fn a_changed_or_cut_off_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("x");
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let setup = Setup {
            name: String::new(),
            url: String::new(),
            size: 3,
            sha256: abc.into(),
        };
        let try_it = |bytes: &[u8]| receive(bytes, &setup, &to, &AtomicU64::new(0));
        assert!(try_it(b"abc").is_ok() && checked(&to, &setup).is_ok());
        assert!(try_it(b"abd").is_err() && try_it(b"ab").is_err() && try_it(b"abcd").is_err());
        assert!(checked(&to, &setup).is_err());
    }
}
