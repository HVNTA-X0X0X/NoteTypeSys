//! Portable-Adjacent Self-Updater & OS Desktop Shortcut Refresher.

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct PortableLayout {
    pub is_portable: bool,
    pub library_dir: PathBuf,
}

pub fn detect_portable_layout() -> Option<PortableLayout> {
    let exe_path = std::env::current_exe().ok()?;
    let exe_dir = exe_path.parent()?.to_path_buf();
    let portable_lib = exe_dir.join("library");
    let portable_marker = exe_dir.join("portable.txt");
    let is_portable = portable_lib.is_dir() || portable_marker.is_file();
    let library_dir = if is_portable {
        portable_lib
    } else {
        dirs::document_dir()
            .unwrap_or_else(|| exe_dir.clone())
            .join("NoteTypeSys")
    };
    Some(PortableLayout {
        is_portable,
        library_dir,
    })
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
