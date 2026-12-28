//! What the File Explorer shows of a notebook: its first page as the small picture, and the pages
//! in the preview pane.
//!
//! Windows loads this into a process of its own (`dllhost.exe`, `prevhost.exe`), never into the
//! Explorer. It only reads: the small picture inside the file, or the sharper one that the app has
//! left in its cache for the same page. A locked notebook shows nothing.

#![cfg(windows)]
// The file is called like this.
#![allow(non_snake_case)]

mod file;
mod pane;

use std::ffi::c_void;
use std::io::{Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};

use windows::Win32::Foundation::{
    BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, S_FALSE, S_OK,
};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{
    IClassFactory, IClassFactory_Impl, IStream, STREAM_SEEK_CUR, STREAM_SEEK_SET,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Impl,
};
use windows::Win32::UI::Shell::{
    IThumbnailProvider, IThumbnailProvider_Impl, WTS_ALPHATYPE, WTSAT_RGB,
};
use windows_core::{GUID, HRESULT, IUnknown, Interface, Result, implement};

/// The same as in `src/engine/win_shell.rs`, which registers them.
const PICTURE: GUID = GUID::from_u128(0x6b1f3f0a_5b2c_4e0e_9a53_3c1d7e80a701);
const PANE: GUID = GUID::from_u128(0x6b1f3f0a_5b2c_4e0e_9a53_3c1d7e80a702);

/// Objects that are alive; the library stays loaded for them.
static ALIVE: AtomicI32 = AtomicI32::new(0);

pub(crate) struct Alive;

impl Alive {
    pub(crate) fn new() -> Self {
        ALIVE.fetch_add(1, SeqCst);
        Self
    }
}

impl Drop for Alive {
    fn drop(&mut self) {
        ALIVE.fetch_sub(1, SeqCst);
    }
}

/// A panic must not run into Windows.
pub(crate) fn guard<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(E_FAIL.into()))
}

struct Stream(IStream);

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let (mut n, len) = (0, buf.len().min(1 << 20) as u32);
        // SAFETY: `buf` has room for `len` bytes and `n` lives until the call returns.
        let done = unsafe { self.0.Read(buf.as_mut_ptr().cast(), len, Some(&mut n)) };
        done.ok()
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?;
        Ok(n.min(len) as usize)
    }
}

impl Seek for Stream {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let (by, from) = match to {
            SeekFrom::Start(n) => (n as i64, STREAM_SEEK_SET),
            SeekFrom::Current(n) => (n, STREAM_SEEK_CUR),
            SeekFrom::End(_) => return Err(std::io::ErrorKind::Unsupported.into()),
        };
        let mut at = 0;
        // SAFETY: `at` lives until the call returns.
        unsafe { self.0.Seek(by, from, Some(&mut at)) }
            .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))?;
        Ok(at)
    }
}

/// The pages of the notebook in this stream, as sharp as there are any.
pub(crate) fn pages(stream: &IStream) -> Option<file::Image> {
    let mut stream = Stream(stream.clone());
    stream.seek(SeekFrom::Start(0)).ok()?;
    let (page, small) = file::picture(&mut stream)?;
    let plain = page.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    let sharp = plain.then(|| std::fs::read(cache()?.join(format!("{page}.png"))).ok());
    let sharp = sharp.flatten().and_then(|png| file::decode(&png));
    sharp.or_else(|| file::decode(&small))
}

/// Where the app keeps the sharper pictures.
fn cache() -> Option<PathBuf> {
    let own = std::env::var_os("NOTESYS_DATA_DIR").map(PathBuf::from);
    let usual = || Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("NoteTypeSys"));
    Some(own.or_else(usual)?.join("previews"))
}

/// Copies the picture into a bitmap of Windows. The caller owns it.
pub(crate) fn bitmap(image: &file::Image) -> Result<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: image.w as i32,
            // From the top.
            biHeight: -(image.h as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    // SAFETY: On success, `bits` points to w * h * 4 bytes, which is the length of `bgra`.
    unsafe {
        let made = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        if bits.is_null() {
            return Err(E_FAIL.into());
        }
        std::ptr::copy_nonoverlapping(image.bgra.as_ptr(), bits.cast(), image.bgra.len());
        Ok(made)
    }
}

#[implement(IThumbnailProvider, IInitializeWithStream)]
struct Picture {
    stream: std::cell::RefCell<Option<IStream>>,
    _alive: Alive,
}

impl IInitializeWithStream_Impl for Picture_Impl {
    fn Initialize(&self, stream: Option<&IStream>, _mode: u32) -> Result<()> {
        self.stream.replace(stream.cloned());
        Ok(())
    }
}

impl IThumbnailProvider_Impl for Picture_Impl {
    fn GetThumbnail(&self, side: u32, out: *mut HBITMAP, alpha: *mut WTS_ALPHATYPE) -> Result<()> {
        guard(|| {
            if out.is_null() || alpha.is_null() {
                return Err(E_POINTER.into());
            }
            let stream = self.stream.borrow().clone().ok_or(E_FAIL)?;
            let image = pages(&stream).ok_or(E_FAIL)?;
            let made = bitmap(&image.first_page().fit(side.min(4096)))?;
            // SAFETY: Neither is null, and the caller gives room for one value each.
            unsafe {
                out.write(made);
                alpha.write(WTSAT_RGB);
            }
            Ok(())
        })
    }
}

#[implement(IClassFactory)]
struct Factory {
    what: GUID,
    _alive: Alive,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Option<&IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let made: IUnknown = if self.what == PICTURE {
            let (stream, _alive) = (Default::default(), Alive::new());
            Picture { stream, _alive }.into()
        } else {
            pane::Pane::new().into()
        };
        // SAFETY: Windows passes a valid interface id and room for a pointer.
        unsafe { made.query(iid, out).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        ALIVE.fetch_add(if lock.as_bool() { 1 } else { -1 }, SeqCst);
        Ok(())
    }
}

/// # Safety
/// Windows calls this with two valid ids and room for a pointer.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if class.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: Checked above.
    let what = unsafe {
        out.write(std::ptr::null_mut());
        *class
    };
    if what != PICTURE && what != PANE {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let _alive = Alive::new();
    let made: IUnknown = Factory { what, _alive }.into();
    // SAFETY: Checked above.
    unsafe { made.query(iid, out) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if ALIVE.load(SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::UI::Shell::{IPreviewHandler, SHCreateMemStream};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, GW_CHILD, GetClientRect, GetWindow, SendMessageW, WINDOW_EX_STYLE,
        WM_MOUSEWHEEL, WM_PAINT, WS_OVERLAPPEDWINDOW,
    };
    use windows_core::w;

    fn notebook(w: u32, h: u32) -> IStream {
        let mut png = Vec::new();
        let mut e = png::Encoder::new(&mut png, w, h);
        e.set_color(png::ColorType::Rgb);
        let mut e = e.write_header().unwrap();
        e.write_image_data(&[200, 100, 50].repeat((w * h) as usize))
            .unwrap();
        e.finish().unwrap();
        let mut out = b"NSYSNOTE\x00\x02\x01\x00\x01\x00".to_vec();
        let name = b"thumbnails/none.png";
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(name);
        for n in [png.len() as u32, png.len() as u32, 0] {
            out.extend(n.to_le_bytes());
        }
        out.extend(png);
        // SAFETY: It copies the bytes.
        unsafe { SHCreateMemStream(Some(&out)) }.unwrap()
    }

    /// As Windows does it.
    fn make<T: Interface>(class: GUID) -> T {
        let mut factory: Option<IClassFactory> = None;
        let out = std::ptr::from_mut(&mut factory).cast();
        // SAFETY: Both ids are valid, and there is room for the pointer.
        unsafe {
            DllGetClassObject(&class, &IClassFactory::IID, out).unwrap();
            factory.unwrap().CreateInstance(None).unwrap()
        }
    }

    #[test]
    fn windows_gets_a_picture_and_a_pane() {
        // SAFETY: Everything is made and used on this thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let small: IThumbnailProvider = make(PICTURE);
            let give: IInitializeWithStream = small.cast().unwrap();
            give.Initialize(&notebook(300, 420), 0).unwrap();
            let (mut made, mut alpha) = (HBITMAP::default(), WTS_ALPHATYPE::default());
            small.GetThumbnail(96, &mut made, &mut alpha).unwrap();
            let mut about = BITMAP::default();
            let out = std::ptr::from_mut(&mut about).cast();
            GetObjectW(made, size_of::<BITMAP>() as i32, Some(out));
            assert_eq!((about.bmWidth, about.bmHeight), (68, 96));
            let _ = DeleteObject(made);

            // Without a desktop there are no windows.
            let Ok(parent) = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                400,
                300,
                None,
                None,
                None,
                None,
            ) else {
                return;
            };
            let pane: IPreviewHandler = make(PANE);
            let give: IInitializeWithStream = pane.cast().unwrap();
            give.Initialize(&notebook(300, 900), 0).unwrap();
            let room = RECT {
                left: 0,
                top: 0,
                right: 200,
                bottom: 150,
            };
            pane.SetWindow(parent, &room).unwrap();
            pane.DoPreview().unwrap();
            let window = GetWindow(parent, GW_CHILD).unwrap();
            for message in [WM_PAINT, WM_MOUSEWHEEL, WM_PAINT] {
                let down = windows::Win32::Foundation::WPARAM(((-120i32) << 16) as u32 as usize);
                SendMessageW(window, message, down, None);
            }
            pane.SetRect(&RECT { right: 320, ..room }).unwrap();
            let mut now = RECT::default();
            GetClientRect(window, &mut now).unwrap();
            assert_eq!((now.right, now.bottom), (320, 150));
            assert_eq!(DllCanUnloadNow(), S_FALSE);
            pane.Unload().unwrap();
            assert!(
                GetWindow(parent, GW_CHILD)
                    .unwrap_or(HWND::default())
                    .is_invalid()
            );
            // A file that is no notebook shows nothing.
            let other = SHCreateMemStream(Some(b"NSLOCK01 secret")).unwrap();
            give.Initialize(&other, 0).unwrap();
            assert!(pane.DoPreview().is_err());
        }
    }
}
