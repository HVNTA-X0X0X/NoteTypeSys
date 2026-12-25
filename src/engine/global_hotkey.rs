//! System-Wide OS Global Hotkey listener for Instant Quick Capture (C019 / G041).
//!
//! On Windows, registers `Ctrl+Alt+N` via `RegisterHotKey` on a dedicated blocking message thread
//! (zero polling, 0% idle CPU) so pressing the shortcut from any other app immediately wakes
//! NoteTypeSys and opens Drafts Quick Capture. Gracefully no-ops if another app holds the shortcut.

use std::sync::atomic::{AtomicBool, Ordering};

static TRIGGERED: AtomicBool = AtomicBool::new(false);
static SNIP_TRIGGERED: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);

/// Command-line switch that opens Quick Capture.
pub const CAPTURE_ARG: &str = "--quick-capture";

/// Opens Quick Capture as if the hotkey had been pressed. Desktops without a hotkey API get the
/// same result by binding a shortcut to `notesys --quick-capture`.
pub fn request_capture() {
    TRIGGERED.store(true, Ordering::Release);
}

/// Start the OS-level global hotkey listener once (Windows: `Ctrl+Alt+N`).
pub fn start(ctx: egui::Context) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    let _ = std::thread::Builder::new()
        .name("notesys-global-hotkey".into())
        .spawn(move || {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                MOD_ALT, MOD_CONTROL, RegisterHotKey, UnregisterHotKey,
            };
            use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
            const HOTKEY_ID: i32 = 0x4E53; // "NS" (Ctrl+Alt+N Quick Capture)
            const SNIP_ID: i32 = 0x4E54; // "NT" (Ctrl+Alt+S Global Math/OCR Snip)
            const VK_N: u32 = 0x4E;
            const VK_S: u32 = 0x53;
            // SAFETY: registers thread-local hotkeys; unregistered on exit.
            let ok_n = unsafe {
                RegisterHotKey(std::ptr::null_mut(), HOTKEY_ID, MOD_CONTROL | MOD_ALT, VK_N)
            };
            let ok_s = unsafe {
                RegisterHotKey(std::ptr::null_mut(), SNIP_ID, MOD_CONTROL | MOD_ALT, VK_S)
            };
            if ok_n == 0 && ok_s == 0 {
                return; // conflict with another app: fail gracefully
            }
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                if msg.message == WM_HOTKEY {
                    if msg.wParam == HOTKEY_ID as usize {
                        TRIGGERED.store(true, Ordering::Release);
                    } else if msg.wParam == SNIP_ID as usize {
                        SNIP_TRIGGERED.store(true, Ordering::Release);
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    ctx.request_repaint();
                }
            }
            if ok_n != 0 {
                unsafe { UnregisterHotKey(std::ptr::null_mut(), HOTKEY_ID) };
            }
            if ok_s != 0 {
                unsafe { UnregisterHotKey(std::ptr::null_mut(), SNIP_ID) };
            }
        });
}

/// Poll once per UI frame: returns `true` if the system-wide Quick Capture hotkey (`Ctrl+Alt+N`) fired.
pub fn take_triggered() -> bool {
    TRIGGERED.swap(false, Ordering::AcqRel)
}

/// Poll once per UI frame: returns `true` if the system-wide Desktop Math/OCR Snip hotkey (`Ctrl+Alt+S`) fired.
pub fn take_snip_triggered() -> bool {
    SNIP_TRIGGERED.swap(false, Ordering::AcqRel)
}
