//! The small companion in the notification area: it reminds while the app is closed and opens it
//! with a click. It is this program again, started with `--background`, without window or graphics.

use std::path::PathBuf;
use std::ptr::{null, null_mut};

use chrono::{Duration, Local, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows_sys::Win32::System::Registry as reg;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::{
    ExtractIconExW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_USER, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging as win;

use crate::engine::calendar;
use crate::ui::state::NoteSysApp;

pub const ARG: &str = "--background";
/// The setup looks for a window of this class before it replaces the program.
const CLASS: &str = "NoteTypeSysCompanion";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const COMPANION: &str = "NoteTypeSys Companion";
const WINDOW: &str = "NoteTypeSys";
const TRAY: u32 = win::WM_APP + 1;
const CLICKED: u32 = win::WM_USER + 5;
/// A reminder this old is still shown when the computer was off.
const LATE: i64 = 12;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Reminder {
    at: NaiveDateTime,
    title: String,
    text: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn file(name: &str) -> PathBuf {
    let dir = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
    dir.join("NoteTypeSys").join("run").join(name)
}

// ---- starting with Windows ----------------------------------------------------------------------

fn starts(name: &str) -> bool {
    let mut size = 0;
    // SAFETY: Both names end in zero; only the size of the value is asked for.
    unsafe {
        reg::RegGetValueW(
            reg::HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide(name).as_ptr(),
            reg::RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &raw mut size,
        ) == 0
    }
}

fn set_start(name: &str, args: Option<&str>) -> Result<(), String> {
    let (key, value) = (wide(RUN), wide(name));
    let code = match args {
        Some(args) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let line = wide(format!("\"{}\" {args}", exe.display()).trim_end());
            // SAFETY: All texts end in zero, and the size counts the bytes of `line`.
            unsafe {
                reg::RegSetKeyValueW(
                    reg::HKEY_CURRENT_USER,
                    key.as_ptr(),
                    value.as_ptr(),
                    reg::REG_SZ,
                    line.as_ptr().cast(),
                    (line.len() * 2) as u32,
                )
            }
        }
        // SAFETY: Both texts end in zero.
        None => unsafe {
            reg::RegDeleteKeyValueW(reg::HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr())
        },
    };
    match code {
        0 => Ok(()),
        n => Err(std::io::Error::from_raw_os_error(n as i32).to_string()),
    }
}

pub fn reminds() -> bool {
    starts(COMPANION)
}

pub fn opens_with_windows() -> bool {
    starts(WINDOW)
}

pub fn set_opens(on: bool) -> Result<(), String> {
    set_start(WINDOW, on.then_some(""))
}

pub fn set_reminds(on: bool) -> Result<(), String> {
    set_start(COMPANION, on.then_some(ARG))?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        std::process::Command::new(exe)
            .arg(ARG)
            .spawn()
            .map_err(|e| e.to_string())?;
    } else {
        // SAFETY: The class name ends in zero; a window that is gone is no harm.
        unsafe {
            let window = win::FindWindowW(wide(CLASS).as_ptr(), null());
            if !window.is_null() {
                win::PostMessageW(window, win::WM_CLOSE, 0, 0);
            }
        }
        let _ = std::fs::remove_file(file("reminders.bin"));
    }
    Ok(())
}

/// Starts the companion if it should be there. A second one ends by itself.
pub fn wake() {
    if reminds() {
        open_app(&[ARG]);
    }
}

// ---- what the app leaves for the companion ------------------------------------------------------

fn coming(app: &NoteSysApp, now: NaiveDateTime) -> Vec<Reminder> {
    let end = now + Duration::days(60);
    let mut out = Vec::new();
    for e in &app.knowledge_space.events {
        let Some(lead) = e.alert_min else { continue };
        let lead = Duration::minutes(i64::from(lead));
        let start = if e.all_day { 9 * 60 } else { e.start_min };
        for day in calendar::occurrences(e, now.date(), (end + lead).date()) {
            let begins = day.and_time(NaiveTime::MIN) + Duration::minutes(i64::from(start));
            let mut text = begins.format("%A, %-d %B").to_string();
            if !e.all_day {
                text = format!("{text}, {}", begins.format("%H:%M"));
            }
            if !e.location.is_empty() {
                text = format!("{text}, {}", e.location);
            }
            out.push(Reminder {
                at: begins - lead,
                title: e.title.clone(),
                text,
            });
        }
    }
    for t in app.task_store.items.iter().filter(|t| !t.completed) {
        let Some(day) = t.date.as_deref().and_then(calendar::parse_day) else {
            continue;
        };
        let minute = t.time.as_deref().and_then(calendar::parse_time);
        let at =
            day.and_time(NaiveTime::MIN) + Duration::minutes(i64::from(minute.unwrap_or(9 * 60)));
        out.push(Reminder {
            at,
            title: t.title.clone(),
            text: crate::i18n::say("Task for today").into(),
        });
    }
    for h in &app.knowledge_space.habits {
        let Some(minute) = h.remind else { continue };
        // Every day for two weeks: what is ticked off later is written down anew.
        for day in now.date().iter_days().take(14) {
            let open = day != now.date() || h.wants_reminder(day);
            if open && h.is_due(day) {
                let at = day.and_time(NaiveTime::MIN) + Duration::minutes(i64::from(minute));
                out.push(Reminder {
                    at,
                    title: h.name.clone(),
                    text: crate::ui::habits::reminder(h, now.date()),
                });
            }
        }
    }
    out.retain(|r| r.at > now && r.at < end);
    out.sort_by_key(|r| r.at);
    out.truncate(500);
    out
}

/// Writes down what is coming. The file is sealed like the tasks.
pub fn leave_reminders(app: &NoteSysApp) {
    if !reminds() {
        return;
    }
    let items = coming(app, Local::now().naive_local())
        .into_iter()
        .map(|r| crate::model::tasks::SavedTaskItem {
            title: r.title,
            project: r.text,
            date: Some(r.at.format("%Y-%m-%dT%H:%M:%S").to_string()),
            ..Default::default()
        })
        .collect();
    let list = crate::model::tasks::TaskStore { items };
    if let Err(e) = list.save_to(&file("reminders.bin")) {
        log_info!("reminders", "not written: {e}");
    }
}

fn reminders() -> Vec<Reminder> {
    let list = crate::model::tasks::TaskStore::load_from(&file("reminders.bin")).items;
    list.into_iter()
        .filter_map(|t| {
            Some(Reminder {
                at: t.date?.parse().ok()?,
                title: t.title,
                text: t.project,
            })
        })
        .collect()
}

/// Those that came due since the last look, and not too long ago.
fn due(list: &[Reminder], after: NaiveDateTime, now: NaiveDateTime) -> Vec<&Reminder> {
    let after = after.max(now - Duration::hours(LATE));
    list.iter()
        .filter(|r| r.at > after && r.at <= now)
        .collect()
}

// ---- the companion ------------------------------------------------------------------------------

fn put(to: &mut [u16], text: &str) {
    let room = to.len() - 1;
    let mut n = 0;
    for c in text.chars() {
        let mut pair = [0; 2];
        let units = c.encode_utf16(&mut pair);
        if n + units.len() > room {
            break;
        }
        to[n..n + units.len()].copy_from_slice(units);
        n += units.len();
    }
    to[n] = 0;
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    // SAFETY: The structure is plain data, for which zeros are valid.
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = 1;
    data
}

fn show_icon(window: HWND) {
    let mut data = icon_data(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = TRAY;
    put(&mut data.szTip, "NoteTypeSys");
    if let Ok(exe) = std::env::current_exe() {
        // SAFETY: The path ends in zero and room for one icon is given.
        unsafe {
            ExtractIconExW(
                wide(&exe.to_string_lossy()).as_ptr(),
                0,
                null_mut(),
                &raw mut data.hIcon,
                1,
            )
        };
    }
    // SAFETY: `data` is complete and lives until the call returns.
    unsafe { Shell_NotifyIconW(NIM_ADD, &raw const data) };
}

fn open_app(args: &[&str]) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(args).spawn();
    }
}

/// The app shows its reminders itself while it is in front.
fn app_in_front() -> bool {
    let mut title = [0u16; 64];
    // SAFETY: The buffer has the length that is given.
    let n = unsafe {
        win::GetWindowTextW(
            win::GetForegroundWindow(),
            title.as_mut_ptr(),
            title.len() as i32,
        )
    };
    String::from_utf16_lossy(&title[..n.max(0) as usize]).contains("NoteTypeSys")
}

fn look(window: HWND) {
    let now = Local::now().naive_local();
    let seen = file("reminded.txt");
    let last = std::fs::read_to_string(&seen)
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(now);
    let list = reminders();
    let news = due(&list, last, now);
    let _ = std::fs::write(&seen, now.format("%Y-%m-%dT%H:%M:%S").to_string());
    let Some(first) = news.first().filter(|_| !app_in_front()) else {
        return;
    };
    let mut data = icon_data(window);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_USER;
    if news.len() == 1 {
        put(&mut data.szInfoTitle, &first.title);
        put(&mut data.szInfo, &first.text);
    } else {
        put(
            &mut data.szInfoTitle,
            &crate::i18n::fill("{} reminders", &[&news.len()]),
        );
        let lines: Vec<_> = news.iter().map(|r| r.title.as_str()).collect();
        put(&mut data.szInfo, &lines.join("\n"));
    }
    if data.szInfo[0] == 0 {
        put(&mut data.szInfo, crate::i18n::say("Now"));
    }
    // SAFETY: `data` is complete and lives until the call returns.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const data) };
}

fn menu(window: HWND) {
    // SAFETY: The menu is made, shown and destroyed here; all texts end in zero.
    let picked = unsafe {
        let menu = win::CreatePopupMenu();
        for (id, text) in [
            (1, crate::i18n::say("Open NoteTypeSys")),
            (2, crate::i18n::say("Quick note")),
            (3, crate::i18n::say("Today's page")),
            (0, ""),
            (4, crate::i18n::say("Quit until the next start of Windows")),
        ] {
            let kind = if id == 0 {
                win::MF_SEPARATOR
            } else {
                win::MF_STRING
            };
            win::AppendMenuW(menu, kind, id, wide(text).as_ptr());
        }
        win::SetMenuDefaultItem(menu, 1, 0);
        let mut at = POINT { x: 0, y: 0 };
        win::GetCursorPos(&raw mut at);
        // Without this the menu stays when one clicks beside it.
        win::SetForegroundWindow(window);
        let flags = win::TPM_RETURNCMD | win::TPM_NONOTIFY | win::TPM_RIGHTBUTTON;
        let picked = win::TrackPopupMenu(menu, flags, at.x, at.y, 0, window, null());
        win::DestroyMenu(menu);
        picked
    };
    match picked {
        1 => open_app(&[]),
        2 => open_app(&[crate::engine::global_hotkey::CAPTURE_ARG]),
        3 => open_app(&["notesys://today"]),
        // SAFETY: The window belongs to this thread.
        4 => drop(unsafe { win::DestroyWindow(window) }),
        _ => {}
    }
}

unsafe extern "system" fn on_message(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        win::WM_TIMER => look(window),
        TRAY => match l as u32 & 0xffff {
            win::WM_LBUTTONUP | CLICKED => open_app(&[]),
            win::WM_RBUTTONUP => menu(window),
            _ => {}
        },
        win::WM_DESTROY => {
            let data = icon_data(window);
            // SAFETY: `data` names the icon of this window.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &raw const data);
                win::PostQuitMessage(0);
            }
        }
        _ => {
            // The taskbar was started again and has lost all icons.
            // SAFETY: The name ends in zero; what is not handled goes to Windows.
            if msg == unsafe { win::RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) } {
                show_icon(window);
            }
            return unsafe { win::DefWindowProcW(window, msg, w, l) };
        }
    }
    0
}

/// Runs until it is told to quit.
pub fn run() {
    // SAFETY: Plain Windows calls with texts that end in zero; the class outlives the window.
    unsafe {
        let _one = CreateMutexW(null(), 0, wide("NoteTypeSysCompanionRuns").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        crate::cloud::tasks_seal::install();
        let name = wide(CLASS);
        let mut class: win::WNDCLASSW = std::mem::zeroed();
        class.lpfnWndProc = Some(on_message);
        class.lpszClassName = name.as_ptr();
        win::RegisterClassW(&raw const class);
        // A real window, not one for messages only: those do not hear of a new taskbar.
        let window = win::CreateWindowExW(
            0,
            name.as_ptr(),
            name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if window.is_null() {
            return;
        }
        show_icon(window);
        look(window);
        win::SetTimer(window, 1, 20_000, None);
        let mut msg: win::MSG = std::mem::zeroed();
        while win::GetMessageW(&raw mut msg, null_mut(), 0, 0) > 0 {
            win::DispatchMessageW(&raw const msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminders_come_once_and_not_days_later() {
        let at = |s: &str| s.parse::<NaiveDateTime>().unwrap();
        let one = |s: &str| Reminder {
            at: at(s),
            title: s.into(),
            text: String::new(),
        };
        let list = [
            one("2026-10-01T08:00:00"),
            one("2026-10-03T08:00:00"),
            one("2026-10-03T09:00:00"),
        ];
        let now = at("2026-10-03T08:00:10");
        assert_eq!(due(&list, at("2026-10-03T07:59:50"), now), [&list[1]]);
        assert!(due(&list, now, at("2026-10-03T08:00:30")).is_empty());
        // The computer was off for days: only what is not too old.
        assert_eq!(due(&list, at("2026-09-01T00:00:00"), now), [&list[1]]);
    }

    #[test]
    fn long_titles_are_cut_between_letters() {
        let mut room = [9u16; 8];
        put(&mut room, "abcdef\u{1f600}x");
        assert_eq!(String::from_utf16_lossy(&room[..6]), "abcdef");
        assert_eq!(room[6], 0);
    }
}
