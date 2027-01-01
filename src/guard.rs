//! What the app and its installer do before anything else, so that no foreign library or program
//! runs in their place.
//!
//! Libraries are only looked for in the program's own folder and in Windows, never in the current
//! folder or along `PATH`. The other programs of Windows are started by their full path.
//!
//! Left out on purpose, because they stop things people need: "signed by Microsoft only" and "no new
//! code" (graphics drivers, ONNX Runtime), "no extension points" (older input methods), "no other
//! fonts", and "no libraries from the network" in the app, which may itself lie on a network drive.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::PathBuf;

use windows_sys::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    SetDllDirectoryW,
};
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows_sys::Win32::System::Threading::{ProcessImageLoadPolicy, SetProcessMitigationPolicy};

/// The first thing in `main` of the app. Libraries may also lie beside the program.
pub fn app() {
    start(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, NO_LOW);
}

/// The first thing in `main` of the installer. It lies among downloads, and runs as administrator,
/// so nothing beside it is ever loaded.
pub fn installer() {
    start(LOAD_LIBRARY_SEARCH_SYSTEM32, NO_LOW | NO_REMOTE);
}

/// The bits of `PROCESS_MITIGATION_IMAGE_LOAD_POLICY`: libraries from another computer, and those
/// that a sandboxed program, such as a tab of a browser, has written.
const NO_REMOTE: u32 = 1;
const NO_LOW: u32 = 2;

fn start(folders: u32, images: u32) {
    let nothing = [0_u16];
    // SAFETY: The text ends in zero, and the policy is the one number that Windows expects, with
    // its size. Both live until the calls return. An older Windows says no, which changes nothing.
    unsafe {
        SetDllDirectoryW(nothing.as_ptr());
        SetDefaultDllDirectories(folders);
        SetProcessMitigationPolicy(
            ProcessImageLoadPolicy,
            (&raw const images).cast(),
            size_of::<u32>(),
        );
    }
}

fn folder(ask: unsafe extern "system" fn(*mut u16, u32) -> u32) -> PathBuf {
    let mut text = [0_u16; 1024];
    // SAFETY: Windows writes at most as many characters as it is told there are.
    let n = unsafe { ask(text.as_mut_ptr(), text.len() as u32) } as usize;
    PathBuf::from(OsString::from_wide(&text[..n.min(text.len())]))
}

/// A program in `System32`, such as `notepad.exe`.
pub fn system(program: &str) -> PathBuf {
    folder(GetSystemDirectoryW).join(program)
}

pub fn explorer() -> PathBuf {
    folder(GetWindowsDirectoryW).join("explorer.exe")
}

pub fn powershell() -> PathBuf {
    system(r"WindowsPowerShell\v1.0\powershell.exe")
}

/// winget comes with the App Installer, which puts a link into a folder of the user. If it is not
/// there, only its name.
pub fn winget() -> PathBuf {
    let apps = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    apps.map(|a| a.join(r"Microsoft\WindowsApps\winget.exe"))
        // The link is not a file that could be opened, so only its entry is looked at.
        .filter(|p| p.is_absolute() && p.symlink_metadata().is_ok())
        .unwrap_or_else(|| "winget".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_of_windows_have_their_full_path() {
        for program in [
            explorer(),
            powershell(),
            system("notepad.exe"),
            system("rundll32.exe"),
        ] {
            assert!(program.is_absolute(), "{program:?}");
            assert!(program.is_file(), "{program:?}");
        }
    }

    #[test]
    fn a_library_in_the_current_folder_is_not_loaded() {
        use std::os::windows::ffi::OsStrExt as _;
        use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
        const FLAG: &str = "NOTESYS_GUARD_TEST";
        const NAME: &str = "ns_planted.dll";
        let load = || {
            let name: Vec<u16> = std::ffi::OsStr::new(NAME)
                .encode_wide()
                .chain([0])
                .collect();
            // SAFETY: The name ends in zero. The library is a copy of one of Windows.
            !unsafe { LoadLibraryW(name.as_ptr()) }.is_null()
        };
        // These settings hold for the whole process, so a second copy of the test tries them.
        if let Ok(how) = std::env::var(FLAG) {
            if how == "app" {
                app();
            }
            std::process::exit(if load() { 7 } else { 8 });
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(system("version.dll"), dir.path().join(NAME)).unwrap();
        let run = |how: &str| {
            let mut again = std::process::Command::new(std::env::current_exe().unwrap());
            again
                .arg("a_library_in_the_current_folder")
                .arg("--test-threads=1");
            let done = again.env(FLAG, how).current_dir(dir.path()).status();
            done.unwrap().code()
        };
        assert_eq!(run("app"), Some(8), "it was loaded");
        assert_eq!(run("none"), Some(7), "the test itself finds it");
    }
}
