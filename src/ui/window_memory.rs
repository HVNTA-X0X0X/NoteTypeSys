//! Where the window was: monitor, place, size and whether it was maximised. It is kept in its own
//! small file beside the preferences, so it belongs to this computer, and only the first window
//! writes it.
//!
//! All places are screen pixels as Windows counts them for an app that knows each monitor's DPI.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi as gdi;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging as win;

/// The smallest window, in points; see `native_options`.
const SMALLEST: [i32; 2] = [920, 620];
/// The borders of a snapped window reach this far beyond the screen without being lost.
const SLACK: i32 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    fn of(r: RECT) -> Self {
        Self {
            x: r.left,
            y: r.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        }
    }

    fn shared(self, other: Self) -> i64 {
        let w = (self.x + self.w).min(other.x + other.w) - self.x.max(other.x);
        let h = (self.y + self.h).min(other.y + other.h) - self.y.max(other.y);
        i64::from(w.max(0)) * i64::from(h.max(0))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub name: String,
    /// The part without the taskbar.
    pub work: Area,
    pub dpi: u32,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    /// The window when it is not maximised.
    pub window: Area,
    pub maximized: bool,
    /// The monitor it was on, as it was then.
    pub monitor: String,
    pub work: Area,
    pub dpi: u32,
}

/// Where to put the window on the monitors there are now: wholly to be seen, on its old monitor if
/// that is still there, at the same size in points.
pub fn fit(kept: &Placement, monitors: &[Monitor]) -> Option<Area> {
    let overlap = |m: &&Monitor| m.work.shared(kept.window);
    let monitor = monitors
        .iter()
        .find(|m| m.name == kept.monitor)
        .or_else(|| {
            monitors
                .iter()
                .max_by_key(overlap)
                .filter(|m| overlap(m) > 0)
        })
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())?;
    let work = monitor.work;
    let scale = f64::from(monitor.dpi.max(48)) / f64::from(kept.dpi.max(48));
    let scaled = |v: i32| (f64::from(v) * scale).round() as i32;
    let size = |kept: i32, smallest: i32, room: i32| {
        let smallest = (f64::from(smallest) * f64::from(monitor.dpi) / 96.0).round() as i32;
        scaled(kept).max(smallest).min(room + SLACK)
    };
    let w = size(kept.window.w, SMALLEST[0], work.w);
    let h = size(kept.window.h, SMALLEST[1], work.h);
    let place = |from: i32, start: i32, len: i32, room: i32| {
        let at = start.saturating_add(scaled(from));
        let end = start + room - len;
        if at >= start - SLACK && at <= end + SLACK {
            at
        } else {
            at.min(end).max(start)
        }
    };
    Some(Area {
        x: place(kept.window.x.saturating_sub(kept.work.x), work.x, w, work.w),
        y: place(kept.window.y.saturating_sub(kept.work.y), work.y, h, work.h),
        w,
        h,
    })
}

unsafe extern "system" fn gather(
    handle: gdi::HMONITOR,
    _: gdi::HDC,
    _: *mut RECT,
    into: LPARAM,
) -> i32 {
    // SAFETY: `into` is the list that `monitors` passed, alive for the whole enumeration.
    let list = unsafe { &mut *(into as *mut Vec<Monitor>) };
    list.extend(monitor(handle));
    1
}

fn monitor(handle: gdi::HMONITOR) -> Option<Monitor> {
    // SAFETY: plain old data.
    let mut info: gdi::MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.monitorInfo.cbSize = size_of::<gdi::MONITORINFOEXW>() as u32;
    // SAFETY: the size says which of the two structures this is.
    if unsafe { gdi::GetMonitorInfoW(handle, (&raw mut info).cast()) } == 0 {
        return None;
    }
    let (mut dpi, mut other) = (96, 96);
    // SAFETY: both pointers are valid for the call; on failure they keep 96.
    unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut other) };
    let end = info.szDevice.iter().position(|c| *c == 0).unwrap_or(32);
    Some(Monitor {
        name: String::from_utf16_lossy(&info.szDevice[..end]),
        work: Area::of(info.monitorInfo.rcWork),
        dpi,
        // MONITORINFOF_PRIMARY
        primary: info.monitorInfo.dwFlags & 1 != 0,
    })
}

fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    // SAFETY: the callback only runs during this call and `list` outlives it.
    unsafe {
        gdi::EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(gather),
            (&raw mut list) as LPARAM,
        )
    };
    list
}

/// `rcNormalPosition` is counted from the corner of the primary monitor's work area.
fn workspace_offset() -> (i32, i32) {
    // SAFETY: plain old data, filled by the call below.
    let mut r: RECT = unsafe { std::mem::zeroed() };
    // SAFETY: SPI_GETWORKAREA writes one RECT.
    unsafe { win::SystemParametersInfoW(win::SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) };
    (r.left, r.top)
}

/// The window as it is now, or `None` when it says nothing: minimised or hidden.
fn read(window: HWND, before: Option<&Placement>) -> Option<Placement> {
    // SAFETY: plain old data; a stale window handle makes the calls fail.
    let mut state: win::WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    state.length = size_of::<win::WINDOWPLACEMENT>() as u32;
    // SAFETY: as above.
    let shown = unsafe {
        win::IsWindowVisible(window) != 0
            && win::IsIconic(window) == 0
            && win::GetWindowPlacement(window, &mut state) != 0
    };
    if !shown {
        return None;
    }
    // SAFETY: the flag makes it always return a monitor.
    let on = monitor(unsafe { gdi::MonitorFromWindow(window, gdi::MONITOR_DEFAULTTONEAREST) })?;
    let maximized = state.showCmd == win::SW_SHOWMAXIMIZED as u32;
    let area = if maximized {
        // Keep where it was before, if that was on this monitor.
        let (dx, dy) = workspace_offset();
        let mut normal = Area::of(state.rcNormalPosition);
        (normal.x, normal.y) = (normal.x + dx, normal.y + dy);
        before
            .filter(|b| b.monitor == on.name)
            .map_or(normal, |b| b.window)
    } else {
        // SAFETY: plain old data, filled by the call.
        let mut r: RECT = unsafe { std::mem::zeroed() };
        // SAFETY: as above. Unlike the placement, this also says where a snapped window is.
        if unsafe { win::GetWindowRect(window, &mut r) } == 0 {
            return None;
        }
        Area::of(r)
    };
    Some(Placement {
        window: area,
        maximized,
        monitor: on.name,
        work: on.work,
        dpi: on.dpi,
    })
}

fn move_to(window: HWND, to: Area) {
    let flags = win::SWP_NOZORDER | win::SWP_NOACTIVATE;
    // Twice: arriving on a monitor with another DPI makes Windows resize the window.
    for _ in 0..2 {
        // SAFETY: a stale window handle makes the call fail.
        unsafe { win::SetWindowPos(window, std::ptr::null_mut(), to.x, to.y, to.w, to.h, flags) };
    }
}

fn set_placement(window: HWND, to: Area, maximized: bool) {
    let (dx, dy) = workspace_offset();
    // SAFETY: plain old data.
    let mut state: win::WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
    state.length = size_of::<win::WINDOWPLACEMENT>() as u32;
    state.showCmd = if maximized {
        win::SW_SHOWMAXIMIZED
    } else {
        win::SW_SHOWNORMAL
    } as u32;
    state.rcNormalPosition = RECT {
        left: to.x - dx,
        top: to.y - dy,
        right: to.x - dx + to.w,
        bottom: to.y - dy + to.h,
    };
    for _ in 0..2 {
        // SAFETY: the structure says its length; a stale window handle makes the call fail.
        unsafe { win::SetWindowPlacement(window, &state) };
    }
}

fn file() -> Option<PathBuf> {
    let dir = crate::model::storage::portable()
        .map(std::path::Path::to_path_buf)
        .or_else(|| eframe::storage_dir("NoteTypeSys"))?;
    Some(dir.join("window.json"))
}

/// The window of this run.
#[derive(Default)]
pub struct WindowMemory {
    window: isize,
    /// Still to be done once the window is shown.
    pending: Option<(Area, bool)>,
    kept: Option<Placement>,
    written: Option<Placement>,
    /// Only the first window writes, and not in safe mode or a recorded demo.
    writes: bool,
}

impl WindowMemory {
    /// Call while the window is still hidden. `first`: not a `--new-window`. `splash`: it opens
    /// maximised and takes its own place only when the splash is over.
    pub fn start(cc: &eframe::CreationContext<'_>, first: bool, splash: bool) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let fixed = crate::demo::enabled() || std::env::var_os("NOTESYS_DEMO_SIZE").is_some();
        let Some(RawWindowHandle::Win32(handle)) = cc.window_handle().ok().map(|h| h.as_raw())
        else {
            return Self::default();
        };
        if fixed || crate::starting::is_safe() {
            return Self::default();
        }
        let window = handle.hwnd.get();
        let kept: Option<Placement> = file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let mut memory = Self {
            window,
            pending: None,
            written: kept.clone(),
            kept,
            writes: first,
        };
        let Some(kept) = &memory.kept else {
            return memory;
        };
        let monitors = monitors();
        let Some(mut to) = fit(kept, &monitors) else {
            return memory;
        };
        if !first {
            // A second window does not hide the first one.
            (to.x, to.y) = (to.x + 32, to.y + 32);
        }
        if splash {
            // The splash fills the monitor the window will be on.
            if let Some(m) = monitors.iter().find(|m| m.work.shared(to) > 0) {
                move_to(window as HWND, m.work);
            }
        } else {
            move_to(window as HWND, to);
        }
        if splash || kept.maximized {
            memory.pending = Some((to, kept.maximized));
        }
        memory
    }

    /// Call every frame once the splash is over.
    pub fn frame(&mut self, ctx: &egui::Context) {
        if self.window == 0 {
            return;
        }
        let window = self.window as HWND;
        // SAFETY: a stale window handle makes the call fail.
        if unsafe { win::IsWindowVisible(window) } == 0 {
            if self.pending.is_some() {
                ctx.request_repaint();
            }
            return;
        }
        if let Some((to, maximized)) = self.pending.take() {
            set_placement(window, to, maximized);
            if !maximized {
                move_to(window, to);
            }
            return;
        }
        let fullscreen = super::chrome::is_fullscreen(ctx);
        if !fullscreen && let Some(now) = read(window, self.kept.as_ref()) {
            self.kept = Some(now);
        }
    }

    /// Writes the file when the window has moved since the last time.
    pub fn save(&mut self) {
        if !self.writes || self.kept == self.written {
            return;
        }
        let (Some(path), Some(kept)) = (file(), &self.kept) else {
            return;
        };
        if save_to(&path, kept) {
            self.written = self.kept.clone();
        }
    }
}

fn save_to(path: &std::path::Path, kept: &Placement) -> bool {
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    serde_json::to_vec(kept)
        .is_ok_and(|bytes| crate::model::archive::write_file_atomically(path, &bytes).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: i32, y: i32, w: i32, h: i32) -> Area {
        Area { x, y, w, h }
    }

    fn monitor(name: &str, work: Area, dpi: u32, primary: bool) -> Monitor {
        Monitor {
            name: name.into(),
            work,
            dpi,
            primary,
        }
    }

    fn on_second() -> Placement {
        Placement {
            window: area(2020, 100, 1200, 900),
            maximized: false,
            monitor: "two".into(),
            work: area(1920, 0, 1920, 1040),
            dpi: 96,
        }
    }

    #[test]
    fn the_window_comes_back_where_it_was() {
        let both = [
            monitor("one", area(0, 0, 1920, 1040), 96, true),
            monitor("two", area(1920, 0, 1920, 1040), 96, false),
        ];
        assert_eq!(fit(&on_second(), &both), Some(on_second().window));
        // Snapped to a half, with its borders a little outside.
        let snapped = Placement {
            window: area(1913, 0, 974, 1047),
            ..on_second()
        };
        assert_eq!(fit(&snapped, &both), Some(snapped.window));
    }

    #[test]
    fn without_its_monitor_it_is_wholly_on_another() {
        let one = [monitor("one", area(0, 0, 1366, 720), 96, true)];
        let to = fit(&on_second(), &one).unwrap();
        assert_eq!(to, area(100, 0, 1200, 720 + SLACK));
        // Far off the screen, on the same monitor.
        let lost = Placement {
            window: area(9000, -4000, 1000, 700),
            monitor: "one".into(),
            work: area(0, 0, 1920, 1040),
            ..on_second()
        };
        let to = fit(&lost, &one).unwrap();
        assert_eq!(to, area(366, 0, 1000, 700));
        assert_eq!(fit(&lost, &[]), None);
    }

    #[test]
    fn another_dpi_keeps_the_size_in_points() {
        // The second monitor moved to the left and now shows at 150 %.
        let now = [
            monitor("one", area(0, 0, 1920, 1040), 96, true),
            monitor("two", area(-3840, 0, 3840, 2100), 144, false),
        ];
        assert_eq!(fit(&on_second(), &now), Some(area(-3690, 150, 1800, 1350)));
    }

    #[test]
    fn placement_round_trips_atomically_and_keeps_maximized_normal_rect() {
        let dir =
            std::env::temp_dir().join(format!("notesys_winmem_test_{}", uuid::Uuid::new_v4()));
        let path = dir.join("nested").join("window.json");
        let saved = Placement {
            window: area(2020, 100, 1200, 900),
            maximized: true,
            monitor: "two".into(),
            work: area(1920, 0, 1920, 1040),
            dpi: 120,
        };
        assert!(save_to(&path, &saved));
        let back: Placement = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(back, saved);
        assert!(back.maximized);
        assert_eq!(back.window, area(2020, 100, 1200, 900));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
