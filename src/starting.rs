//! What happens before the window is there: starting again, safe mode, and a library whose folder
//! cannot be found.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows_sys::Win32::UI::WindowsAndMessaging as win;

use crate::i18n::{fill, say};
use crate::model::{archive, storage};

/// This start comes from the app itself: wait until the copy before is gone.
pub const AGAIN: &str = "--again";
/// Without plugins, and with the look the app comes with.
pub const SAFE: &str = "--safe";
/// So many starts may break off before safe mode is offered.
const TRIES: u32 = 2;

static IS_SAFE: AtomicBool = AtomicBool::new(false);

pub fn is_safe() -> bool {
    IS_SAFE.load(Relaxed)
}

/// Closes the app and opens it again.
pub fn again(ctx: &egui::Context, safe: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut next = std::process::Command::new(exe);
    next.arg(AGAIN).args(safe.then_some(SAFE));
    next.spawn().map_err(|e| e.to_string())?;
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    Ok(())
}

pub fn has(arg: &str) -> bool {
    std::env::args_os().any(|a| a == arg)
}

fn ask(text: &str, buttons: win::MESSAGEBOX_STYLE) -> win::MESSAGEBOX_RESULT {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("NoteTypeSys"));
    let style = buttons | win::MB_ICONWARNING | win::MB_SETFOREGROUND;
    // SAFETY: Both texts end in zero and live until the call returns. There is no owner window.
    unsafe { win::MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), style) }
}

/// Makes sure that the library can be opened, and finishes moving it. False: do not start.
/// The second value is something to tell the user.
pub fn library() -> (bool, Option<String>) {
    let said = match storage::open() {
        storage::Opened::Usual => None,
        storage::Opened::Moved(to) => Some(fill("Your library is now in {}", &[&to.display()])),
        storage::Opened::Failed(why) => Some(fill("The library stays where it was. {}", &[&why])),
    };
    while let Some(path) = storage::missing() {
        let text = format!(
            "{}\n{}\n\n{}\n\n{}\n{}\n{}",
            say("Your library cannot be found:"),
            path.display(),
            say(
                "Is the drive connected, and has your cloud app finished starting? Nothing has been deleted by NoteTypeSys."
            ),
            say("Try Again: look once more"),
            say("Continue: show where the library is now"),
            say("Cancel: close"),
        );
        match ask(&text, win::MB_CANCELTRYCONTINUE) {
            win::IDTRYAGAIN => {}
            win::IDCONTINUE => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder()
                    && let Err(why) = storage::point_to(&dir)
                {
                    ask(&why, win::MB_OK);
                }
            }
            _ => return (false, None),
        }
    }
    archive::forget_app_data_dir();
    (true, said)
}

fn language_file() -> PathBuf {
    storage::cache_dir().join("language")
}

/// Speaks the chosen language before the settings are read, and in the companion, which never
/// reads them.
pub fn speak_as_before() {
    if let Ok(code) = std::fs::read_to_string(language_file()) {
        crate::i18n::set_preference(Some(code.trim()));
    }
}

/// Sets the language of the app, `None` for the one of Windows, and keeps it for the next start.
pub fn speak(code: Option<&str>) {
    static KEPT: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);
    crate::i18n::set_preference(code);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.as_ref().is_none_or(|k| k.as_deref() != code) {
        let _ = match code {
            Some(code) => std::fs::write(language_file(), code),
            None => std::fs::remove_file(language_file()),
        };
        *kept = Some(code.map(str::to_owned));
    }
}

fn tries_file() -> PathBuf {
    storage::cache_dir().join("starting")
}

/// Counts this start, and offers safe mode if the last ones broke off.
pub fn count() {
    let before = std::fs::read_to_string(tries_file()).ok();
    let before: u32 = before.and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    let mut safe = has(SAFE);
    if !safe && before >= TRIES {
        let text = format!(
            "{}\n\n{}",
            say("NoteTypeSys did not start properly the last times."),
            say(
                "Start it in safe mode? That leaves out plugins and your look. Your notes are not changed."
            ),
        );
        safe = ask(&text, win::MB_YESNO) == win::IDYES;
    }
    IS_SAFE.store(safe, Relaxed);
    let _ = std::fs::write(tries_file(), (before + 1).to_string());
}

/// How files with pages in the temporary folder begin.
pub const PRINTED: &str = "NoteTypeSys-print-";
pub const COPIED: &str = "NoteTypeSys-page-";

/// Files with pages are deleted when the app closes. After a crash, or if the printer still had
/// one open, they go now. Earlier versions left some behind under the other two names.
pub fn clear_temporary(folder: &std::path::Path, age: std::time::Duration) {
    let ours = [PRINTED, COPIED, "notesys_print_", "notesys-undo-spill-"];
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // `DirEntry` does not follow links, so a link is neither a folder nor a file here.
        let (Ok(kind), Ok(about)) = (entry.file_type(), entry.metadata()) else {
            continue;
        };
        let old = about
            .modified()
            .is_ok_and(|t| t.elapsed().is_ok_and(|e| e >= age));
        if !old || !ours.iter().any(|o| name.starts_with(o)) {
            continue;
        }
        let _ = match kind.is_dir() {
            true => std::fs::remove_dir_all(entry.path()),
            false => std::fs::remove_file(entry.path()),
        };
    }
}

/// The app runs.
pub fn went_well() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Relaxed) {
        let _ = std::fs::remove_file(tries_file());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_files_of_the_app_are_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        std::fs::create_dir(at("notesys-undo-spill-12")).unwrap();
        std::fs::write(at("notesys-undo-spill-12/snap-1.json.gz"), "page").unwrap();
        for name in [
            "NoteTypeSys-print-a.pdf",
            "NoteTypeSys-page-b.notes",
            "mine.pdf",
        ] {
            std::fs::write(at(name), "page").unwrap();
        }
        clear_temporary(dir.path(), std::time::Duration::from_secs(3600));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 4);
        clear_temporary(dir.path(), std::time::Duration::ZERO);
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
        assert!(left.len() == 1 && left[0].file_name() == "mine.pdf");
    }
}
