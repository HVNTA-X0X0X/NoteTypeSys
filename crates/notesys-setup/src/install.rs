//! What installing and uninstalling actually do. Plain functions over a [`Layout`] so the whole
//! thing can be tested against a temporary directory.

use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use crate::services::{CHOICES_FILE, Service, Where, notesys_folder};
use crate::{payload, platform};

pub(crate) fn is_service_installed(svc: Service, w: &Where) -> bool {
    if svc.sync_folder(w).is_some() {
        return true;
    }
    let pf = |rel: &str| {
        ["ProgramFiles", "ProgramFiles(x86)"]
            .iter()
            .filter_map(std::env::var_os)
            .any(|b| Path::new(&b).join(rel).exists())
    };
    let local = |rel: &str| {
        w.local_app_data
            .as_ref()
            .is_some_and(|b| b.join(rel).exists())
    };
    match svc {
        Service::ICloud => pf("Common Files/Apple") || pf("iCloud"),
        Service::GoogleDrive => pf("Google/Drive File Stream"),
        Service::OneDrive => local("Microsoft/OneDrive/OneDrive.exe") || pf("Microsoft OneDrive"),
        Service::Dropbox => pf("Dropbox/Client/Dropbox.exe") || local("Dropbox"),
        Service::ProtonDrive => {
            pf("Proton/Proton Drive")
                || local("Programs/Proton Drive")
                || local("Proton/Proton Drive")
        }
    }
}

fn choices_to_json(ids: &[Service]) -> String {
    let list: Vec<String> = ids.iter().map(|s| format!("\"{}\"", s.id())).collect();
    format!("{{\"services\":[{}]}}", list.join(","))
}

pub const APP_NAME: &str = "NoteTypeSys";
pub const EXE_NAME: &str = payload::APP_EXE;
const PREVIEWER: &str = "NoteTypeSysPreview.dll";
pub const UNINSTALLER_NAME: &str = "Uninstall.exe";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The three places NoteTypeSys uses.
#[derive(Clone, Debug)]
pub struct Layout {
    /// The program: `C:\Program Files\NoteTypeSys`.
    pub install_dir: PathBuf,
    /// Caches and logs: `%LOCALAPPDATA%\NoteTypeSys`.
    pub local_data: PathBuf,
    /// The user's notebooks and profile: `Documents\NoteTypeSys`.
    pub user_data: PathBuf,
}

impl Layout {
    pub fn resolve(install_dir: PathBuf) -> Self {
        let local_data = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join(APP_NAME);
        // Same rule as the app itself (NOTESYS_DATA_DIR overrides Documents).
        // A folder chosen in the settings of the app comes before the usual one.
        let chosen = std::env::var_os("NOTESYS_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| chosen_folder(&local_data));
        let user_data = match chosen {
            Some(p) => p,
            None => dirs::document_dir()
                .map(|d| d.join(APP_NAME))
                .unwrap_or_else(|| local_data.clone()),
        };
        Self {
            install_dir,
            local_data,
            user_data,
        }
    }
    pub fn exe(&self) -> PathBuf {
        self.install_dir.join(EXE_NAME)
    }
    pub fn uninstaller(&self) -> PathBuf {
        self.install_dir.join(UNINSTALLER_NAME)
    }
}

/// The folder the user has moved the library to.
fn chosen_folder(local_data: &Path) -> Option<PathBuf> {
    let json = fs::read(local_data.join("storage.json")).ok()?;
    let record: serde_json::Value = serde_json::from_slice(&json).ok()?;
    let path = record.get("path")?.as_str()?;
    (!path.is_empty()).then(|| PathBuf::from(path))
}

pub fn default_install_dir() -> PathBuf {
    platform::program_files().join(APP_NAME)
}

/// Pre-check whether an existing installation's EXE is currently locked/running before staging
/// or swapping runtime DLLs so upgrades never fail halfway through.
fn ensure_not_running(install_dir: &Path) -> Result<(), String> {
    let exe = install_dir.join(EXE_NAME);
    if !exe.exists() {
        return Ok(());
    }
    platform::close_companion();
    match fs::OpenOptions::new().write(true).open(&exe) {
        Ok(_) => Ok(()),
        // 32: another program has the file open.
        Err(e)
            if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) =>
        {
            Err(format!(
                "{} is currently running or locked. Close NoteTypeSys and try again.",
                exe.display()
            ))
        }
        Err(_) => Ok(()),
    }
}

/// Saving may take a moment after the window is gone.
pub fn wait_until_closed(install_dir: &Path, most: std::time::Duration) {
    let start = std::time::Instant::now();
    while ensure_not_running(install_dir).is_err() && start.elapsed() < most {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Only new files: shortcuts, file types and clouds stay as the user has them.
    pub update: bool,
    pub start_menu: bool,
    pub desktop: bool,
    /// Open `.notes` files with NoteTypeSys.
    pub associate: bool,
    /// The program file to copy (without its payload) as `Uninstall.exe`; `None` skips it.
    pub uninstaller_from: Option<PathBuf>,
    /// Register with Windows ("Apps & features") and create shortcuts. Off for portable/test runs.
    pub shell: bool,
    /// Uninstall only: also delete the user's notebooks and profile.
    pub delete_user_data: bool,
    /// Cloud services the user picked: missing apps are installed with winget and each gets a
    /// `NoteTypeSys` folder inside its sync folder.
    pub cloud: Vec<Service>,
    /// The winget program (a test swaps in a stand-in).
    pub winget: PathBuf,
    /// Where to look for the services' folders; `None` = this computer.
    pub places: Option<Where>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            update: false,
            start_menu: true,
            desktop: true,
            associate: true,
            uninstaller_from: std::env::current_exe().ok(),
            shell: true,
            delete_user_data: false,
            cloud: Vec::new(),
            winget: crate::guard::winget(),
            places: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Files,
    Folders,
    Cloud,
    Shortcuts,
    Register,
    Done,
}

impl Step {
    pub fn install_label(self) -> &'static str {
        match self {
            Step::Files => "Copying NoteTypeSys",
            Step::Folders => "Creating your data folders",
            Step::Cloud => "Setting up cloud services",
            Step::Shortcuts => "Adding shortcuts",
            Step::Register => "Registering with Windows",
            Step::Done => "Finished",
        }
    }
    pub fn uninstall_label(self) -> &'static str {
        match self {
            Step::Shortcuts => "Removing shortcuts",
            Step::Register => "Unregistering from Windows",
            Step::Files => "Removing program files",
            Step::Folders => "Cleaning up",
            Step::Cloud => "Cleaning up",
            Step::Done => "Finished",
        }
    }
}

/// Check a folder the user typed or picked.
pub fn validate_dir(p: &Path) -> Result<(), String> {
    let s = p.to_string_lossy();
    if s.trim().is_empty() {
        return Err("Choose a folder.".into());
    }
    if !p.is_absolute() {
        return Err("Use a full path, such as C:\\Program Files\\NoteTypeSys.".into());
    }
    if p.parent().is_none() {
        return Err("Pick a folder, not a whole drive.".into());
    }
    let name_part = s.split_once(':').map_or(s.as_ref(), |x| x.1);
    if name_part
        .chars()
        .any(|c| c == ':' || c < ' ' || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return Err("That folder name has characters Windows does not allow.".into());
    }
    if p.is_file() {
        return Err("That path is a file, not a folder.".into());
    }
    Ok(())
}

/// Turn a folder picked in a dialog into the install folder: add `NoteTypeSys` unless it is already there.
pub fn dir_from_picked(picked: PathBuf) -> PathBuf {
    if picked
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case(APP_NAME))
    {
        picked
    } else {
        picked.join(APP_NAME)
    }
}

pub fn unpack(payload_gz: &[u8]) -> Result<Vec<u8>, String> {
    if payload_gz.is_empty() {
        return Err(
            "This copy of Setup does not contain NoteTypeSys. Build it with NOTESYS_EXE set."
                .into(),
        );
    }
    const MAX_PAYLOAD_BYTES: u64 = 512 * 1024 * 1024;
    let mut out = Vec::new();
    std::io::Read::take(
        flate2::read::GzDecoder::new(payload_gz),
        MAX_PAYLOAD_BYTES + 1,
    )
    .read_to_end(&mut out)
    .map_err(|e| format!("The installer is damaged ({e}). Download it again."))?;
    if out.len() as u64 > MAX_PAYLOAD_BYTES {
        return Err("The installer payload exceeds the maximum allowed size.".into());
    }
    if out.is_empty() {
        return Err("The installer is damaged. Download it again.".into());
    }
    Ok(out)
}

fn remove_installed_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(io_msg("Could not remove", path, error)),
    }
}

fn io_msg(what: &str, path: &Path, e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!(
            "{what} {}: access denied. Close NoteTypeSys if it is open and run Setup as administrator.",
            path.display()
        ),
        _ => format!("{what} {}: {e}", path.display()),
    }
}

/// Write a file by writing a sibling and renaming, so an interrupted install never leaves a
/// half-written program behind.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().unwrap_or_default().to_string_lossy()
    ));
    fs::write(&tmp, bytes).map_err(|e| io_msg("Could not write", &tmp, e))?;
    rename_with_defender_retry(&tmp, path)
}

fn rename_with_defender_retry(tmp: &Path, path: &Path) -> Result<(), String> {
    for attempt in 0..6u8 {
        match fs::rename(tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && attempt < 5 => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => {
                let _ = fs::remove_file(tmp);
                return Err(match e.kind() {
                    std::io::ErrorKind::PermissionDenied => {
                        format!(
                            "{} is in use. Close NoteTypeSys and try again.",
                            path.display()
                        )
                    }
                    _ => io_msg("Could not replace", path, e),
                });
            }
        }
    }
    Ok(())
}

/// The File Explorer may be using the previews at this moment. A file that is in use can still get
/// another name, and is removed the next time.
fn step_aside(install_dir: &Path) {
    let old = |n: u32| install_dir.join(format!("{PREVIEWER}.old{n}"));
    for n in 0..9 {
        let _ = fs::remove_file(old(n));
    }
    if let Some(free) = (0..9).map(old).find(|f| !f.exists()) {
        let _ = fs::rename(install_dir.join(PREVIEWER), free);
    }
}

/// Stream the installer payload to sibling `.tmp` files first, then atomically rename after all
/// entries are verified so a damaged bundle never leaves a mixed-version install.
fn extract_bundle_to(install_dir: &Path, bytes: &[u8]) -> Result<u64, String> {
    if !bytes.starts_with(b"PK\x03\x04") {
        let exe_bytes = unpack(bytes)?;
        fs::create_dir_all(install_dir).map_err(|e| io_msg("Could not create", install_dir, e))?;
        let len = exe_bytes.len() as u64;
        write_atomic(&install_dir.join(EXE_NAME), &exe_bytes)?;
        return Ok(len);
    }
    let damaged = |err: &dyn std::fmt::Display| {
        format!("The installer is damaged ({err}). Download it again.")
    };
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| damaged(&e))?;
    // Verify all required entries exist and are non-empty before creating or modifying `install_dir`.
    for name in payload::RUNTIME_FILES.iter().copied().chain([EXE_NAME]) {
        let f = archive.by_name(name).map_err(|error| damaged(&error))?;
        if f.size() == 0 {
            return Err(damaged(&format_args!("empty file {name}")));
        }
    }
    fs::create_dir_all(install_dir).map_err(|e| io_msg("Could not create", install_dir, e))?;
    ensure_not_running(install_dir)?;
    let mut total_size = 0u64;
    let mut staged: Vec<(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
    let cleanup_staged = |list: &[(std::path::PathBuf, std::path::PathBuf)]| {
        for (tmp, _) in list {
            let _ = fs::remove_file(tmp);
        }
    };
    for name in payload::RUNTIME_FILES.iter().copied().chain([EXE_NAME]) {
        let mut file = match archive.by_name(name) {
            Ok(f) => f,
            Err(error) => {
                cleanup_staged(&staged);
                return Err(damaged(&error));
            }
        };
        let dest = install_dir.join(name);
        let tmp = dest.with_extension(format!(
            "{}.tmp",
            dest.extension().unwrap_or_default().to_string_lossy()
        ));
        let mut out = match fs::File::create(&tmp) {
            Ok(f) => std::io::BufWriter::with_capacity(64 * 1024, f),
            Err(e) => {
                cleanup_staged(&staged);
                return Err(io_msg("Could not write", &tmp, e));
            }
        };
        let mut buf = [0u8; 64 * 1024];
        let mut copied = 0u64;
        loop {
            let n = match std::io::Read::read(&mut file, &mut buf) {
                Ok(n) => n,
                Err(e) => {
                    drop(out);
                    let _ = fs::remove_file(&tmp);
                    cleanup_staged(&staged);
                    return Err(damaged(&e));
                }
            };
            if n == 0 {
                break;
            }
            if let Err(e) = std::io::Write::write_all(&mut out, &buf[..n]) {
                drop(out);
                let _ = fs::remove_file(&tmp);
                cleanup_staged(&staged);
                return Err(io_msg("Could not write", &tmp, e));
            }
            copied += n as u64;
        }
        if let Err(e) = std::io::Write::flush(&mut out) {
            drop(out);
            let _ = fs::remove_file(&tmp);
            cleanup_staged(&staged);
            return Err(io_msg("Could not flush", &tmp, e));
        }
        drop(out);
        if copied == 0 {
            let _ = fs::remove_file(&tmp);
            cleanup_staged(&staged);
            return Err(damaged(&format_args!("empty file {name}")));
        }
        total_size = total_size.saturating_add(copied);
        staged.push((tmp, dest));
    }
    step_aside(install_dir);
    for (i, (tmp, dest)) in staged.iter().enumerate() {
        if let Err(e) = rename_with_defender_retry(tmp, dest) {
            cleanup_staged(&staged[i + 1..]);
            return Err(e);
        }
    }
    for name in payload::FORMER_FILES {
        // A leftover does no harm, so this never fails an update.
        let _ = remove_installed_file(&install_dir.join(name));
    }
    Ok(total_size)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct InstallRecord {
    version: String,
    install_dir: String,
    installed_unix: u64,
}

/// What the cloud step said, one line per service, for the last page of Setup.
pub const CLOUD_REPORT: &str = "cloud_setup.log";

/// winget's "this package is already installed" result (0x8A150061).
const WINGET_ALREADY_INSTALLED: i32 = 0x8A15_0061_u32 as i32;

/// Install a service's app with winget and wait for it.
fn winget_install(winget: &Path, s: Service) -> Result<(), String> {
    let mut cmd = std::process::Command::new(winget);
    cmd.args(s.winget_args())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());

    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000); // no console window

    match cmd.status() {
        Ok(st) if st.success() || st.code() == Some(WINGET_ALREADY_INSTALLED) => Ok(()),
        Ok(st) => Err(format!(
            "winget stopped with code {}",
            st.code().map_or("?".into(), |c| format!("{c:#x}"))
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Err("winget was not found (install \"App Installer\" from the Microsoft Store)".into())
        }
        Err(e) => Err(format!("winget could not start: {e}")),
    }
}

/// For every service the user picked: install its app if it is missing, make a `NoteTypeSys` folder in its
/// sync folder when that exists, and record the choice so NoteTypeSys switches the service on as soon as
/// the app is signed in. One failing service never stops Setup; the lines say what happened.
pub fn setup_cloud(
    layout: &Layout,
    opts: &Options,
    progress: &mut dyn FnMut(Step, f32),
) -> Vec<String> {
    let mut lines = Vec::new();
    if opts.cloud.is_empty() {
        progress(Step::Cloud, 1.0);
        return lines;
    }
    let places = opts.places.clone().unwrap_or_else(Where::real);
    let _ = fs::create_dir_all(&layout.local_data);
    let _ = fs::write(
        layout.local_data.join(CHOICES_FILE),
        choices_to_json(&opts.cloud),
    );
    let n = opts.cloud.len() as f32;
    for (i, svc) in opts.cloud.iter().copied().enumerate() {
        progress(Step::Cloud, i as f32 / n);
        if !is_service_installed(svc, &places) {
            match winget_install(&opts.winget, svc) {
                Ok(()) => lines.push(format!("{}: installed. Open it and sign in.", svc.name())),
                Err(e) => {
                    lines.push(format!(
                        "{}: not installed ({e}). Install it yourself, then NoteTypeSys picks it up.",
                        svc.name()
                    ));
                    continue;
                }
            }
        }
        match svc.sync_folder(&places) {
            Some(folder) => {
                let target = notesys_folder(&folder);
                match fs::create_dir_all(&target) {
                    Ok(()) => lines.push(format!(
                        "{}: notes are saved to {}",
                        svc.name(),
                        target.display()
                    )),
                    Err(e) => lines.push(format!(
                        "{}: could not create {} ({e})",
                        svc.name(),
                        target.display()
                    )),
                }
            }
            None => lines.push(format!(
                "{}: sign in to it once; NoteTypeSys then starts saving there by itself.",
                svc.name()
            )),
        }
    }
    progress(Step::Cloud, 1.0);
    lines
}

pub fn read_cloud_report(layout: &Layout) -> Vec<String> {
    fs::read_to_string(layout.local_data.join(CLOUD_REPORT))
        .map(|t| {
            t.lines()
                .filter(|l| !l.trim().is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

pub fn install(
    layout: &Layout,
    opts: &Options,
    payload_gz: &[u8],
    progress: &mut dyn FnMut(Step, f32),
) -> Result<(), String> {
    validate_dir(&layout.install_dir)?;

    progress(Step::Files, 0.02);
    let program_size = extract_bundle_to(&layout.install_dir, payload_gz)?;
    progress(Step::Files, 0.6);
    // The uninstaller is this same program without the payload, copied next to the app.
    if let Some(me) = &opts.uninstaller_from
        && *me != layout.uninstaller()
    {
        let tmp = layout.uninstaller().with_extension("tmp");
        payload::copy_without_payload(me, &tmp).map_err(|e| io_msg("Could not write", &tmp, e))?;
        if let Err(e) = rename_with_defender_retry(&tmp, &layout.uninstaller()) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    }

    progress(Step::Folders, 0.0);
    for d in [
        layout.local_data.join("logs"),
        layout.local_data.join("cache"),
    ] {
        fs::create_dir_all(&d).map_err(|e| io_msg("Could not create", &d, e))?;
    }
    let record = InstallRecord {
        version: VERSION.into(),
        install_dir: layout.install_dir.to_string_lossy().into_owned(),
        installed_unix: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    if let Ok(json) = serde_json::to_vec_pretty(&record) {
        let _ = fs::write(layout.local_data.join("install.json"), json);
    }

    if !opts.update {
        progress(Step::Cloud, 0.0);
        let report = setup_cloud(layout, opts, progress);
        let _ = fs::write(layout.local_data.join(CLOUD_REPORT), report.join("\n"));
    }

    progress(Step::Shortcuts, 0.0);
    if opts.shell && !opts.update {
        if opts.start_menu
            && let Some(programs) = platform::start_menu_programs()
        {
            let dir = programs.join(APP_NAME);
            platform::make_shortcut(
                &dir.join("NoteTypeSys.lnk"),
                &layout.exe(),
                &layout.install_dir,
                "NoteTypeSys: notes, ink and study",
            )?;
            platform::make_shortcut(
                &dir.join("Uninstall NoteTypeSys.lnk"),
                &layout.uninstaller(),
                &layout.install_dir,
                "Remove NoteTypeSys from this computer",
            )?;
        }
        if opts.desktop
            && let Some(desktop) = platform::public_desktop()
        {
            platform::make_shortcut(
                &desktop.join("NoteTypeSys.lnk"),
                &layout.exe(),
                &layout.install_dir,
                "NoteTypeSys: notes, ink and study",
            )?;
        }
    }

    progress(Step::Register, 0.0);
    if opts.shell {
        if opts.associate && !opts.update {
            platform::register_file_type(&layout.exe())?;
        }
        platform::register_uninstall(&platform::Registration {
            version: VERSION,
            install_dir: &layout.install_dir,
            exe: &layout.exe(),
            uninstaller: &layout.uninstaller(),
            size_kb: (program_size
                + fs::metadata(layout.uninstaller()).map_or(0, |meta| meta.len()))
            .div_ceil(1024) as u32,
        })?;
    }
    progress(Step::Done, 1.0);
    Ok(())
}

pub fn uninstall(
    layout: &Layout,
    opts: &Options,
    progress: &mut dyn FnMut(Step, f32),
) -> Result<(), String> {
    progress(Step::Shortcuts, 0.0);
    if opts.shell {
        if let Some(programs) = platform::start_menu_programs() {
            let _ = fs::remove_dir_all(programs.join(APP_NAME));
        }
        if let Some(desktop) = platform::public_desktop() {
            let _ = fs::remove_file(desktop.join("NoteTypeSys.lnk"));
        }
    }
    progress(Step::Register, 0.0);
    if opts.shell {
        platform::unregister_file_type();
        platform::unregister_uninstall();
    }

    progress(Step::Files, 0.0);
    platform::close_companion();
    let exe = layout.exe();
    if exe.exists() {
        fs::remove_file(&exe).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => {
                "NoteTypeSys is still running. Close it and try again.".to_string()
            }
            _ => io_msg("Could not remove", &exe, e),
        })?;
    }
    step_aside(&layout.install_dir);
    // And away with it, if nothing uses it.
    step_aside(&layout.install_dir);
    for name in payload::RUNTIME_FILES.iter().chain(payload::FORMER_FILES) {
        remove_installed_file(&layout.install_dir.join(name))?;
    }
    progress(Step::Folders, 0.0);
    // Only what Setup created: never sweep a whole folder the user may have put other things in.
    for f in ["install.json", CHOICES_FILE, CLOUD_REPORT, "starting"] {
        let _ = fs::remove_file(layout.local_data.join(f));
    }
    for d in ["logs", "cache", "previews"] {
        let _ = fs::remove_dir_all(layout.local_data.join(d));
    }
    let _ = fs::remove_dir(&layout.local_data);
    if opts.delete_user_data {
        // Refuse anything that is not clearly a NoteTypeSys folder.
        let named = layout
            .user_data
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(APP_NAME));
        if named && layout.user_data.parent().is_some() {
            fs::remove_dir_all(&layout.user_data)
                .map_err(|e| io_msg("Could not remove", &layout.user_data, e))?;
        }
    }
    let me = std::env::current_exe().ok();
    let up = layout.uninstaller();
    if me.as_deref() == Some(up.as_path()) {
        platform::delete_self_later(&up, &layout.install_dir);
    } else {
        let _ = fs::remove_file(&up);
        let _ = fs::remove_dir(&layout.install_dir);
    }
    progress(Step::Done, 1.0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn payload(bytes: &[u8]) -> Vec<u8> {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(bytes).unwrap();
        gz.finish().unwrap()
    }

    fn layout(root: &Path) -> Layout {
        Layout {
            install_dir: root.join("Program Files").join("NoteTypeSys"),
            local_data: root.join("Local").join("NoteTypeSys"),
            user_data: root.join("Documents").join("NoteTypeSys"),
        }
    }

    fn quiet() -> Options {
        Options {
            shell: false,
            uninstaller_from: None,
            ..Options::default()
        }
    }

    #[test]
    fn no_cloud_choice_writes_nothing_and_reports_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let l = layout(tmp.path());
        install(&l, &quiet(), &payload(b"exe"), &mut |_, _| {}).unwrap();
        assert!(!l.local_data.join(CHOICES_FILE).exists());
        assert!(read_cloud_report(&l).is_empty());
    }

    #[test]
    fn install_puts_the_program_and_the_data_folders_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let l = layout(tmp.path());
        let mut steps = Vec::new();
        install(&l, &quiet(), &payload(b"MZ-fake-exe"), &mut |s, _| {
            steps.push(s)
        })
        .unwrap();
        assert_eq!(fs::read(l.exe()).unwrap(), b"MZ-fake-exe");
        assert!(
            !l.user_data.exists(),
            "the app makes it, where the user wants it"
        );
        assert!(l.local_data.join("logs").is_dir() && l.local_data.join("install.json").is_file());
        assert_eq!(steps.last(), Some(&Step::Done));
        assert!(steps.contains(&Step::Files) && steps.contains(&Step::Folders));
    }

    #[test]
    fn runtime_files_are_installed_and_removed_with_the_app() {
        let tmp = tempfile::tempdir().unwrap();
        let layout = layout(tmp.path());
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in payload::RUNTIME_FILES.iter().copied().chain([EXE_NAME]) {
            archive
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            archive.write_all(name.as_bytes()).unwrap();
        }
        let bundle = archive.finish().unwrap().into_inner();
        install(&layout, &quiet(), &bundle, &mut |_, _| {}).unwrap();
        for name in payload::RUNTIME_FILES.iter().copied().chain([EXE_NAME]) {
            assert_eq!(
                fs::read(layout.install_dir.join(name)).unwrap(),
                name.as_bytes()
            );
        }
        let former = layout.install_dir.join(payload::FORMER_FILES[0]);
        fs::write(&former, b"from an earlier version").unwrap();
        install(&layout, &quiet(), &bundle, &mut |_, _| {}).unwrap();
        assert!(!former.exists(), "an update clears what is no longer used");
        fs::write(&former, b"from an earlier version").unwrap();
        uninstall(&layout, &quiet(), &mut |_, _| {}).unwrap();
        assert!(!layout.install_dir.exists());
    }

    #[test]
    fn the_uninstaller_is_the_setup_program_without_its_payload() {
        let tmp = tempfile::tempdir().unwrap();
        let l = layout(tmp.path());
        let setup = tmp.path().join("NoteTypeSys-Setup.exe");
        fs::write(
            &setup,
            payload::append(b"setup-program", &payload(b"the-app")),
        )
        .unwrap();
        let opts = Options {
            uninstaller_from: Some(setup.clone()),
            ..quiet()
        };
        install(&l, &opts, &payload(b"the-app"), &mut |_, _| {}).unwrap();
        assert_eq!(fs::read(l.uninstaller()).unwrap(), b"setup-program");
        assert!(payload::read_payload(&l.uninstaller()).unwrap().is_none());
        assert!(fs::metadata(l.uninstaller()).unwrap().len() < fs::metadata(&setup).unwrap().len());
    }

    #[test]
    fn reinstalling_updates_the_program_and_keeps_the_users_notebooks() {
        let tmp = tempfile::tempdir().unwrap();
        let l = layout(tmp.path());
        install(&l, &quiet(), &payload(b"v1"), &mut |_, _| {}).unwrap();
        fs::create_dir_all(l.user_data.join("notebooks")).unwrap();
        fs::write(
            l.user_data.join("notebooks").join("mine.notes"),
            b"my notes",
        )
        .unwrap();
        install(&l, &quiet(), &payload(b"v2"), &mut |_, _| {}).unwrap();
        assert_eq!(fs::read(l.exe()).unwrap(), b"v2");
        assert_eq!(
            fs::read(l.user_data.join("notebooks").join("mine.notes")).unwrap(),
            b"my notes"
        );
    }

    #[test]
    fn uninstall_keeps_the_users_data_unless_asked() {
        let tmp = tempfile::tempdir().unwrap();
        let l = layout(tmp.path());
        install(&l, &quiet(), &payload(b"exe"), &mut |_, _| {}).unwrap();
        fs::create_dir_all(l.user_data.join("notebooks")).unwrap();
        fs::write(l.user_data.join("notebooks").join("mine.notes"), b"x").unwrap();
        fs::write(l.install_dir.join("readme-from-user.txt"), b"keep").unwrap();
        uninstall(&l, &quiet(), &mut |_, _| {}).unwrap();
        assert!(!l.exe().exists(), "the program is removed");
        assert!(
            l.user_data.join("notebooks").join("mine.notes").exists(),
            "notebooks stay"
        );
        assert!(
            l.install_dir.join("readme-from-user.txt").exists(),
            "unknown files are never swept"
        );
        assert!(
            !l.local_data.exists(),
            "setup's own cache folder is cleaned up"
        );

        install(&l, &quiet(), &payload(b"exe"), &mut |_, _| {}).unwrap();
        uninstall(
            &l,
            &Options {
                delete_user_data: true,
                ..quiet()
            },
            &mut |_, _| {},
        )
        .unwrap();
        assert!(!l.user_data.exists(), "deleted on request");
    }

    #[test]
    fn user_data_outside_a_notesys_folder_is_never_deleted() {
        let tmp = tempfile::tempdir().unwrap();
        let mut l = layout(tmp.path());
        l.user_data = tmp.path().join("Documents");
        fs::create_dir_all(&l.user_data).unwrap();
        fs::write(l.user_data.join("thesis.docx"), b"important").unwrap();
        install(&l, &quiet(), &payload(b"exe"), &mut |_, _| {}).unwrap();
        uninstall(
            &l,
            &Options {
                delete_user_data: true,
                ..quiet()
            },
            &mut |_, _| {},
        )
        .unwrap();
        assert!(l.user_data.join("thesis.docx").exists());
    }

    #[test]
    fn a_missing_or_damaged_payload_is_reported_not_installed() {
        let tmp = tempfile::tempdir().unwrap();
        let l = layout(tmp.path());
        assert!(
            install(&l, &quiet(), &[], &mut |_, _| {})
                .unwrap_err()
                .contains("NOTESYS_EXE")
        );
        assert!(
            install(&l, &quiet(), b"not gzip", &mut |_, _| {})
                .unwrap_err()
                .contains("damaged")
        );
        assert!(
            !l.install_dir.exists(),
            "nothing is created when the payload is bad"
        );
    }

    #[test]
    fn folders_are_checked_before_anything_is_written() {
        assert!(validate_dir(Path::new("")).is_err());
        assert!(validate_dir(Path::new("relative/path")).is_err());
        let root = Path::new(r"C:\");
        let valid_sample = Path::new(r"C:\opt\NoteTypeSys");
        assert!(validate_dir(root).is_err());
        assert!(validate_dir(valid_sample).is_ok());
        assert_eq!(
            dir_from_picked(PathBuf::from("/opt")),
            PathBuf::from("/opt/NoteTypeSys")
        );
        assert_eq!(
            dir_from_picked(PathBuf::from("/opt/notetypesys")),
            PathBuf::from("/opt/notetypesys")
        );
    }
}
