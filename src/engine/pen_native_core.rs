//! Native pen input.
//!
//! On Windows this subclasses the window procedure and reads `WM_POINTER*` messages directly, which
//! gives what winit's touch events cannot: hover (in-range) tracking, both barrel switches, the
//! eraser end, tilt on every sample, every coalesced digitizer report between two frames, and
//! pressure at the digitizer's real resolution (4096 levels on Wacom AES 2.0 pens such as the
//! Lenovo Precision Pen 2).
//!
//! Everything is delivered through one queue of [`PenPacket`]s. [`inject`] feeds the same queue,
//! which is how tests and the developer pen simulator exercise the whole pipeline on any OS.

use std::sync::Mutex;

use super::pen_types::{PenPacket, TouchContactInfo};

static QUEUE: Mutex<Vec<PenPacket>> = Mutex::new(Vec::new());

/// Take every packet received since the last call, oldest first.
pub fn drain() -> Vec<PenPacket> {
    std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Queue packets as if they came from the digitizer.
pub fn inject(packets: impl IntoIterator<Item = PenPacket>) {
    QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend(packets);
}

/// Full touch contact telemetry (physical mm + hardware confidence/cancel flags, Windows only).
pub fn touch_contact_info(id: u64) -> Option<TouchContactInfo> {
    #[cfg(windows)]
    {
        win::touch_contact_info(id)
    }
    #[cfg(not(windows))]
    {
        let _ = id;
        None
    }
}

/// Contact size in millimetres of a touch pointer, for palm detection (Windows only).
pub fn touch_contact_mm(id: u64) -> Option<(f32, f32)> {
    touch_contact_info(id).map(|c| (c.width_mm, c.height_mm))
}

/// Synchronize live palm-rejection guard state into the Win32 `WM_POINTER` subclass (lock-free atomics).
pub fn sync_palm_guard(mode: u8, pen_in_range: bool, pen_in_contact: bool, palm_min_mm: f32) {
    #[cfg(windows)]
    {
        win::sync_palm_guard(mode, pen_in_range, pen_in_contact, palm_min_mm);
    }
    #[cfg(not(windows))]
    {
        let _ = (mode, pen_in_range, pen_in_contact, palm_min_mm);
    }
}

/// Install the native hook on a window (`hwnd` is a Win32 window handle as an integer).
/// `wake` is called, from the window's thread, whenever new packets are queued, so the UI can
/// repaint. Returns false where unsupported.
pub fn install_hwnd(hwnd: isize, wake: Box<dyn Fn() + Send + Sync>) -> bool {
    #[cfg(windows)]
    {
        win::install(hwnd, wake)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, wake);
        false
    }
}

#[cfg(windows)]
mod win {
    use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::Controls::POINTER_DEVICE_PROPERTY;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::Pointer::{
        GetPointerDeviceProperties, GetPointerDeviceRects, GetPointerPenInfo,
        GetPointerPenInfoHistory, GetPointerTouchInfo, GetPointerType, GetRawPointerDeviceData,
        POINTER_PEN_INFO, POINTER_TOUCH_INFO,
    };
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        PT_PEN, PT_TOUCH, WM_NCDESTROY, WM_POINTERDOWN, WM_POINTERENTER, WM_POINTERLEAVE,
        WM_POINTERUP, WM_POINTERUPDATE,
    };

    use super::super::pen_types::{
        POINTER_FLAG_CANCELED, POINTER_FLAG_CONFIDENCE, PenPacket, TouchContactInfo,
        parse_pointer_flags,
    };

    static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    static TOUCH: Mutex<Option<HashMap<u64, TouchContactInfo>>> = Mutex::new(None);
    static SWALLOWED_TOUCH: Mutex<Option<HashSet<u32>>> = Mutex::new(None);
    static TOUCH_SCALE: Mutex<Option<HashMap<usize, (f32, f32)>>> = Mutex::new(None);
    static DEVICES: Mutex<Option<HashMap<usize, Arc<DeviceInfo>>>> = Mutex::new(None);

    static PALM_MODE: AtomicU8 = AtomicU8::new(2);
    static PEN_IN_RANGE: AtomicBool = AtomicBool::new(false);
    static PEN_IN_CONTACT: AtomicBool = AtomicBool::new(false);
    static PALM_MIN_MM_X10: AtomicU32 = AtomicU32::new(160);

    struct DeviceInfo {
        props: Vec<POINTER_DEVICE_PROPERTY>,
        pressure_index: Option<usize>,
        pressure_max: u32,
    }

    const SUBCLASS_ID: usize = 0x4E53_5053;
    const HID_PAGE_GENERIC_DESKTOP: u16 = 0x01;
    const HID_USAGE_X: u16 = 0x30;
    const HID_USAGE_Y: u16 = 0x31;
    const HID_PAGE_DIGITIZER: u16 = 0x0D;
    const HID_USAGE_TIP_PRESSURE: u16 = 0x30;

    pub fn touch_contact_info(id: u64) -> Option<TouchContactInfo> {
        TOUCH.lock().ok()?.as_ref()?.get(&id).copied()
    }

    pub fn sync_palm_guard(mode: u8, pen_in_range: bool, pen_in_contact: bool, palm_min_mm: f32) {
        PALM_MODE.store(mode, Ordering::Relaxed);
        PEN_IN_RANGE.store(pen_in_range, Ordering::Relaxed);
        PEN_IN_CONTACT.store(pen_in_contact, Ordering::Relaxed);
        PALM_MIN_MM_X10.store(
            (palm_min_mm.clamp(8.0, 32.0) * 10.0).round() as u32,
            Ordering::Relaxed,
        );
    }

    pub fn install(hwnd: isize, wake: Box<dyn Fn() + Send + Sync>) -> bool {
        let _ = WAKE.set(wake);
        let hwnd = hwnd as HWND;
        // SAFETY: `hwnd` is this process's window and `subclass_proc` has the SUBCLASSPROC signature.
        unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0) != 0 }
    }

    unsafe extern "system" fn subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if msg == WM_NCDESTROY {
            // SAFETY: detach our subclass before the window handle is destroyed.
            unsafe { RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID) };
            // SAFETY: forward WM_NCDESTROY to the next subclass / default window proc.
            return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        }
        if matches!(
            msg,
            WM_POINTERENTER | WM_POINTERUPDATE | WM_POINTERDOWN | WM_POINTERUP | WM_POINTERLEAVE
        ) {
            let id = (wparam & 0xFFFF) as u32;
            let swallow = std::panic::catch_unwind(|| observe(hwnd, msg, id)).unwrap_or(false);
            if swallow {
                return 0;
            }
        }
        // SAFETY: forwarding the unmodified message to the next procedure in the chain.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    fn observe(hwnd: HWND, msg: u32, id: u32) -> bool {
        let mut ty = 0;
        // SAFETY: `ty` is a valid out pointer.
        if unsafe { GetPointerType(id, &mut ty) } == 0 {
            return false;
        }
        if ty == PT_PEN {
            observe_pen(hwnd, msg, id);
            false
        } else if ty == PT_TOUCH {
            observe_touch(hwnd, msg, id)
        } else {
            false
        }
    }

    fn device_info(info: &POINTER_PEN_INFO) -> Option<Arc<DeviceInfo>> {
        let device = info.pointerInfo.sourceDevice;
        let key = device as usize;
        {
            let guard = DEVICES.lock().ok()?;
            if let Some(map) = guard.as_ref()
                && let Some(d) = map.get(&key)
            {
                return Some(Arc::clone(d));
            }
        }
        let mut count = 0u32;
        // SAFETY: first call asks for the property count.
        if unsafe { GetPointerDeviceProperties(device, &mut count, std::ptr::null_mut()) } == 0
            || count == 0
        {
            return None;
        }
        // SAFETY: POINTER_DEVICE_PROPERTY is plain data; zeroed is a valid initial value.
        let mut props: Vec<POINTER_DEVICE_PROPERTY> =
            vec![unsafe { std::mem::zeroed() }; count as usize];
        // SAFETY: `props` holds `count` entries.
        if unsafe { GetPointerDeviceProperties(device, &mut count, props.as_mut_ptr()) } == 0 {
            return None;
        }
        props.truncate(count as usize);
        let pressure_index = props.iter().position(|p| {
            p.usagePageId == HID_PAGE_DIGITIZER && p.usageId == HID_USAGE_TIP_PRESSURE
        });
        let pressure_max = pressure_index
            .map(|i| props[i].logicalMax.max(1) as u32)
            .unwrap_or(0);
        let d = Arc::new(DeviceInfo {
            props,
            pressure_index,
            pressure_max,
        });
        if let Ok(mut guard) = DEVICES.lock() {
            let map = guard.get_or_insert_with(HashMap::default);
            map.insert(key, Arc::clone(&d));
        }
        Some(d)
    }

    fn observe_pen(hwnd: HWND, msg: u32, id: u32) {
        thread_local! {
            static INFOS: RefCell<Vec<POINTER_PEN_INFO>> = const { RefCell::new(Vec::new()) };
            static RAW_VALS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
            static PKTS: RefCell<Vec<PenPacket>> = const { RefCell::new(Vec::new()) };
        }
        let mut count = 0u32;
        // SAFETY: first call retrieves the number of history entries.
        if unsafe { GetPointerPenInfoHistory(id, &mut count, std::ptr::null_mut()) } == 0
            || count == 0
        {
            count = 1;
        }
        INFOS.with(|infos_cell| {
            let mut infos = infos_cell.borrow_mut();
            infos.clear();
            // SAFETY: POINTER_PEN_INFO is plain data.
            infos.resize(count as usize, unsafe { std::mem::zeroed() });
            let mut got = count;
            // SAFETY: `infos` holds `count` entries.
            let ok = unsafe { GetPointerPenInfoHistory(id, &mut got, infos.as_mut_ptr()) } != 0;
            if !ok {
                // SAFETY: single-entry out pointer.
                if unsafe { GetPointerPenInfo(id, infos.as_mut_ptr()) } == 0 {
                    return;
                }
                got = 1;
            }
            infos.truncate(got as usize);
            let Some(&first) = infos.first() else {
                return;
            };
            let dev = device_info(&first);

            RAW_VALS.with(|raw_cell| {
                let mut values = raw_cell.borrow_mut();
                let raw_info = dev.as_ref().and_then(|d| {
                    let idx = d.pressure_index?;
                    let n = d.props.len();
                    values.clear();
                    values.resize(infos.len() * n, 0);
                    // SAFETY: `values` holds history * properties entries; `props` holds `n`.
                    let ok = unsafe {
                        GetRawPointerDeviceData(
                            id,
                            infos.len() as u32,
                            n as u32,
                            d.props.as_ptr(),
                            values.as_mut_ptr(),
                        )
                    } != 0;
                    ok.then_some((idx, n, d.pressure_max))
                });

                PKTS.with(|pkts_cell| {
                    let mut out = pkts_cell.borrow_mut();
                    out.clear();
                    out.reserve(infos.len());
                    for (h, info) in infos.iter().enumerate().rev() {
                        let pi = &info.pointerInfo;
                        let mut pt = POINT {
                            x: pi.ptPixelLocationRaw.x,
                            y: pi.ptPixelLocationRaw.y,
                        };
                        // SAFETY: valid window handle and point.
                        unsafe { ScreenToClient(hwnd, &mut pt) };
                        let mut flags = pi.pointerFlags;
                        if msg == WM_POINTERLEAVE {
                            flags &= !(0x2 | 0x4);
                        }
                        let (pressure_raw, pressure_max) = match raw_info {
                            Some((idx, n, m)) if m > 0 => {
                                match values.get(h.saturating_mul(n).saturating_add(idx)).copied() {
                                    Some(v) if v >= 0 => (v as u32, m),
                                    _ => (info.pressure, 1024),
                                }
                            }
                            _ => (info.pressure, 1024),
                        };
                        let time_ms = if pi.PerformanceCount != 0 {
                            pi.PerformanceCount as f64 / 1000.0
                        } else {
                            pi.dwTime as f64
                        };
                        out.push(PenPacket {
                            pointer_id: id,
                            pos_px: [pt.x as f32, pt.y as f32],
                            pressure_raw,
                            pressure_max,
                            tilt_deg: [info.tiltX as f32, info.tiltY as f32],
                            rotation_deg: info.rotation as f32,
                            time_ms,
                            physical: parse_pointer_flags(flags, info.penFlags),
                        });
                    }
                    super::inject(out.drain(..));
                });
            });
        });
        if let Some(wake) = WAKE.get() {
            wake();
        }
    }

    fn hid_extent_to_mm(prop: &POINTER_DEVICE_PROPERTY) -> Option<f32> {
        let span = (prop.physicalMax as i64 - prop.physicalMin as i64).abs() as f64;
        if span <= 0.0 {
            return None;
        }
        let exp_raw = (prop.unitExponent & 0x0F) as i32;
        let exp = if exp_raw >= 8 { exp_raw - 16 } else { exp_raw };
        let scale = 10.0_f64.powi(exp);
        let mm = match prop.unit & 0xFF {
            0x11 => span * scale * 10.0,
            0x13 => span * scale * 25.4,
            _ => return None,
        };
        if mm.is_finite() && (30.0..=2500.0).contains(&mm) {
            Some(mm as f32)
        } else {
            None
        }
    }

    fn touch_mm_per_px(hwnd: HWND, device: windows_sys::Win32::Foundation::HANDLE) -> (f32, f32) {
        let key = device as usize;
        if key != 0
            && let Ok(guard) = TOUCH_SCALE.lock()
            && let Some(map) = guard.as_ref()
            && let Some(&scale) = map.get(&key)
        {
            return scale;
        }
        let mut computed: Option<(f32, f32)> = None;
        if key != 0 {
            let mut count = 0u32;
            // SAFETY: queries property count for a valid pointer device handle.
            if unsafe { GetPointerDeviceProperties(device, &mut count, std::ptr::null_mut()) } != 0
                && count > 0
            {
                // SAFETY: `POINTER_DEVICE_PROPERTY` is a plain-old-data Win32 struct.
                let mut props: Vec<POINTER_DEVICE_PROPERTY> =
                    vec![unsafe { std::mem::zeroed() }; count as usize];
                // SAFETY: `props` has capacity `count`.
                if unsafe { GetPointerDeviceProperties(device, &mut count, props.as_mut_ptr()) }
                    != 0
                {
                    props.truncate(count as usize);
                    let phys_w = props
                        .iter()
                        .find(|p| {
                            p.usagePageId == HID_PAGE_GENERIC_DESKTOP && p.usageId == HID_USAGE_X
                        })
                        .and_then(hid_extent_to_mm);
                    let phys_h = props
                        .iter()
                        .find(|p| {
                            p.usagePageId == HID_PAGE_GENERIC_DESKTOP && p.usageId == HID_USAGE_Y
                        })
                        .and_then(hid_extent_to_mm);
                    // SAFETY: plain zeroed RECT structs.
                    let mut dev_rect: RECT = unsafe { std::mem::zeroed() };
                    // SAFETY: plain zeroed RECT structs.
                    let mut disp_rect: RECT = unsafe { std::mem::zeroed() };
                    // SAFETY: `device` is a valid pointer device handle and both `RECT` pointers are valid.
                    if let (Some(pw), Some(ph)) = (phys_w, phys_h)
                        && unsafe { GetPointerDeviceRects(device, &mut dev_rect, &mut disp_rect) }
                            != 0
                    {
                        let dw = (disp_rect.right - disp_rect.left).unsigned_abs() as f32;
                        let dh = (disp_rect.bottom - disp_rect.top).unsigned_abs() as f32;
                        if dw > 100.0 && dh > 100.0 {
                            computed = Some((pw / dw, ph / dh));
                        }
                    }
                }
            }
        }
        let scale = computed.unwrap_or_else(|| {
            // SAFETY: valid window handle.
            let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32;
            let mm_per_px = 25.4 / dpi;
            (mm_per_px, mm_per_px)
        });
        if key != 0
            && let Ok(mut guard) = TOUCH_SCALE.lock()
        {
            guard
                .get_or_insert_with(HashMap::default)
                .insert(key, scale);
        }
        scale
    }

    fn observe_touch(hwnd: HWND, msg: u32, id: u32) -> bool {
        if msg == WM_POINTERUP || msg == WM_POINTERLEAVE {
            if let Ok(mut map) = TOUCH.lock()
                && let Some(m) = map.as_mut()
            {
                m.remove(&(id as u64));
            }
            if let Ok(mut sw) = SWALLOWED_TOUCH.lock()
                && let Some(set) = sw.as_mut()
                && set.remove(&id)
            {
                return true;
            }
            return false;
        }
        // SAFETY: POINTER_TOUCH_INFO is plain data.
        let mut info: POINTER_TOUCH_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: valid out pointer.
        if unsafe { GetPointerTouchInfo(id, &mut info) } == 0 {
            return false;
        }
        let flags = info.pointerInfo.pointerFlags;
        let canceled = (flags & POINTER_FLAG_CANCELED) != 0;
        let confident = !canceled && (flags == 0 || (flags & POINTER_FLAG_CONFIDENCE) != 0);
        let (sx, sy) = touch_mm_per_px(hwnd, info.pointerInfo.sourceDevice);
        let rc = info.rcContact;
        let width_mm = (rc.right - rc.left).unsigned_abs() as f32 * sx;
        let height_mm = (rc.bottom - rc.top).unsigned_abs() as f32 * sy;
        let contact = TouchContactInfo {
            width_mm,
            height_mm,
            confident,
            canceled,
        };
        if let Ok(mut map) = TOUCH.lock() {
            map.get_or_insert_with(HashMap::default)
                .insert(id as u64, contact);
        }

        let mode = PALM_MODE.load(Ordering::Relaxed);
        if mode == 0 {
            return false;
        }
        let min_mm = PALM_MIN_MM_X10.load(Ordering::Relaxed) as f32 * 0.1;
        let oversized = width_mm.max(height_mm) >= min_mm;
        let pen_down = PEN_IN_CONTACT.load(Ordering::Relaxed);

        let mut sw_guard = SWALLOWED_TOUCH.lock().unwrap_or_else(|e| e.into_inner());
        let sw_set = sw_guard.get_or_insert_with(HashSet::default);
        if sw_set.contains(&id) {
            return true;
        }
        let should_swallow = !confident
            || canceled
            || oversized
            || (matches!(msg, WM_POINTERDOWN | WM_POINTERENTER) && pen_down);
        if should_swallow && matches!(msg, WM_POINTERDOWN | WM_POINTERENTER) {
            sw_set.insert(id);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::pen_types::PenPhysical;

    #[test]
    fn injected_packets_come_out_once_in_order() {
        // The queue is process-wide; use a distinctive pointer id and filter, so parallel tests
        // that also inject cannot interfere.
        let mk = |t: f64| PenPacket {
            pointer_id: 4_242_424,
            pos_px: [t as f32, 0.0],
            pressure_raw: 1,
            pressure_max: 4095,
            tilt_deg: [0.0; 2],
            rotation_deg: 0.0,
            time_ms: t,
            physical: PenPhysical::default(),
        };
        inject([mk(1.0), mk(2.0), mk(3.0)]);
        let mine: Vec<PenPacket> = drain()
            .into_iter()
            .filter(|p| p.pointer_id == 4_242_424)
            .collect();
        assert_eq!(
            mine.iter().map(|p| p.time_ms).collect::<Vec<_>>(),
            vec![1.0, 2.0, 3.0]
        );
        assert!(
            drain().iter().all(|p| p.pointer_id != 4_242_424),
            "drained packets are gone"
        );
    }
}
