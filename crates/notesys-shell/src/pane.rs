//! The preview pane: the pages below each other, as wide as the pane, moved with the wheel.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{
    E_FAIL, E_NOTIMPL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, S_FALSE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, COLOR_WINDOW, CreateCompatibleDC, DeleteDC, DeleteObject, EndPaint, FillRect,
    GetSysColorBrush, HALFTONE, HBITMAP, InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject,
    SetBrushOrgEx, SetStretchBltMode, StretchBlt,
};
use windows::Win32::System::Com::IStream;
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleHandleExW,
};
use windows::Win32::System::Ole::{
    IObjectWithSite, IObjectWithSite_Impl, IOleWindow, IOleWindow_Impl,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Impl,
};
use windows::Win32::UI::Shell::{IPreviewHandler, IPreviewHandler_Impl};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetClientRect, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, MSG, MoveWindow, RegisterClassW,
    SetParent, SetWindowLongPtrW, WINDOW_EX_STYLE, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEWHEEL,
    WM_NCDESTROY, WM_PAINT, WNDCLASSW, WS_CHILD, WS_VISIBLE,
};
use windows_core::{GUID, IUnknown, Interface, Result, implement, w};

use crate::{Alive, bitmap, guard, pages};

const MARGIN: i32 = 12;

#[implement(IPreviewHandler, IInitializeWithStream, IObjectWithSite, IOleWindow)]
pub struct Pane {
    stream: RefCell<Option<IStream>>,
    site: RefCell<Option<IUnknown>>,
    parent: Cell<HWND>,
    room: Cell<RECT>,
    window: Cell<HWND>,
    _alive: Alive,
}

impl Pane {
    pub fn new() -> Self {
        Self {
            stream: RefCell::default(),
            site: RefCell::default(),
            parent: Cell::default(),
            room: Cell::default(),
            window: Cell::default(),
            _alive: Alive::new(),
        }
    }

    fn place(&self) {
        let (r, window) = (self.room.get(), self.window.get());
        if !window.is_invalid() {
            // SAFETY: The window is ours and exists until `Unload`.
            let _ = unsafe {
                MoveWindow(
                    window,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    true,
                )
            };
        }
    }

    fn close(&self) {
        let window = self.window.take();
        if !window.is_invalid() {
            // SAFETY: The window is ours. It frees its picture when it goes.
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

impl IInitializeWithStream_Impl for Pane_Impl {
    fn Initialize(&self, stream: Option<&IStream>, _mode: u32) -> Result<()> {
        self.stream.replace(stream.cloned());
        Ok(())
    }
}

impl IObjectWithSite_Impl for Pane_Impl {
    fn SetSite(&self, site: Option<&IUnknown>) -> Result<()> {
        self.site.replace(site.cloned());
        Ok(())
    }

    fn GetSite(&self, iid: *const GUID, out: *mut *mut core::ffi::c_void) -> Result<()> {
        let site = self.site.borrow().clone().ok_or(E_FAIL)?;
        // SAFETY: Windows passes a valid interface id and room for a pointer.
        unsafe { site.query(iid, out).ok() }
    }
}

impl IOleWindow_Impl for Pane_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.parent.get())
    }

    fn ContextSensitiveHelp(&self, _on: windows::Win32::Foundation::BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IPreviewHandler_Impl for Pane_Impl {
    fn SetWindow(&self, parent: HWND, room: *const RECT) -> Result<()> {
        self.parent.set(parent);
        if !self.window.get().is_invalid() {
            // SAFETY: Both windows exist.
            unsafe { SetParent(self.window.get(), parent)? };
        }
        self.SetRect(room)
    }

    fn SetRect(&self, room: *const RECT) -> Result<()> {
        // SAFETY: Windows passes a valid rectangle, or none.
        if let Some(r) = unsafe { room.as_ref() } {
            self.room.set(*r);
        }
        self.place();
        Ok(())
    }

    fn DoPreview(&self) -> Result<()> {
        guard(|| {
            self.close();
            let stream = self.stream.borrow().clone().ok_or(E_FAIL)?;
            let image = pages(&stream).ok_or(E_FAIL)?;
            let view = Box::new(View {
                picture: bitmap(&image)?,
                w: image.w as i32,
                h: image.h as i32,
                at: Cell::new(0),
            });
            self.window
                .set(open(self.parent.get(), self.room.get(), view)?);
            Ok(())
        })
    }

    fn Unload(&self) -> Result<()> {
        self.close();
        self.stream.replace(None);
        Ok(())
    }

    fn SetFocus(&self) -> Result<()> {
        // SAFETY: The window is ours; without one, nothing happens.
        let _ = unsafe { SetFocus(self.window.get()) };
        Ok(())
    }

    fn QueryFocus(&self) -> Result<HWND> {
        // SAFETY: It takes no arguments.
        Ok(unsafe { GetFocus() })
    }

    fn TranslateAccelerator(&self, _msg: *const MSG) -> Result<()> {
        Err(S_FALSE.into())
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.close();
    }
}

/// What the window shows. The window owns it.
struct View {
    picture: HBITMAP,
    w: i32,
    h: i32,
    /// How far it is moved up.
    at: Cell<i32>,
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: The bitmap is ours and in no device context any more.
        let _ = unsafe { DeleteObject(self.picture) };
    }
}

impl View {
    /// Width and height on the screen, for a window this wide.
    fn size(&self, room: &RECT) -> (i32, i32) {
        let w = (room.right - 2 * MARGIN).clamp(1, self.w.max(1));
        (
            w,
            (i64::from(self.h) * i64::from(w) / i64::from(self.w.max(1))) as i32,
        )
    }

    fn turn(&self, by: i32, room: &RECT) {
        let most = (self.size(room).1 + 2 * MARGIN - room.bottom).max(0);
        self.at.set((self.at.get() - by).clamp(0, most));
    }
}

fn module() -> HINSTANCE {
    let mut module = Default::default();
    let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let here = windows_core::PCWSTR(
        (crate::DllCanUnloadNow as extern "system" fn() -> windows_core::HRESULT) as *const u16,
    );
    // SAFETY: The address is inside this library.
    let _ = unsafe { GetModuleHandleExW(how, here, &mut module) };
    module.into()
}

fn open(parent: HWND, r: RECT, view: Box<View>) -> Result<HWND> {
    let class = w!("NoteTypeSysPreview");
    // SAFETY: The class and its procedure live as long as the library, which stays loaded while
    // there are windows, as their owner counts as alive.
    unsafe {
        RegisterClassW(&WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(on_message),
            hInstance: module(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: class,
            ..Default::default()
        });
        let window = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("NoteTypeSys"),
            WS_CHILD | WS_VISIBLE,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            parent,
            None,
            module(),
            None,
        )?;
        SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(view) as isize);
        let _ = InvalidateRect(window, None, true);
        Ok(window)
    }
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
) -> LRESULT {
    // SAFETY: The pointer was set by `open` and is taken back once, when the window goes. All
    // messages of a window come on one thread.
    unsafe {
        let own = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut View;
        if message == WM_NCDESTROY && !own.is_null() {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            drop(Box::from_raw(own));
        }
        let Some(view) = own.as_ref().filter(|_| message != WM_NCDESTROY) else {
            return DefWindowProcW(window, message, wide, long);
        };
        let mut room = RECT::default();
        let _ = GetClientRect(window, &mut room);
        match message {
            WM_ERASEBKGND => LRESULT(1),
            WM_LBUTTONDOWN => {
                let _ = SetFocus(window);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let by = i32::from((wide.0 >> 16) as u16 as i16);
                view.turn(by, &room);
                let _ = InvalidateRect(window, None, false);
                LRESULT(0)
            }
            WM_PAINT => {
                view.turn(0, &room);
                paint(window, view, &room);
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, wide, long),
        }
    }
}

/// # Safety
/// `window` exists and is being asked to paint.
unsafe fn paint(window: HWND, view: &View, room: &RECT) {
    // SAFETY: Everything that is made here is given back below, in reverse order.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut paint);
        let (w, h) = view.size(room);
        let x = (room.right - w) / 2;
        let y = MARGIN - view.at.get();
        let back = GetSysColorBrush(COLOR_WINDOW);
        // Around the pages only, so that nothing flickers.
        for r in [
            RECT { bottom: y, ..*room },
            RECT {
                top: y + h,
                ..*room
            },
            RECT { right: x, ..*room },
            RECT {
                left: x + w,
                ..*room
            },
        ] {
            FillRect(dc, &r, back);
        }
        let from = CreateCompatibleDC(dc);
        let before = SelectObject(from, view.picture);
        SetStretchBltMode(dc, HALFTONE);
        let _ = SetBrushOrgEx(dc, 0, 0, None);
        let _ = StretchBlt(dc, x, y, w, h, from, 0, 0, view.w, view.h, SRCCOPY);
        SelectObject(from, before);
        let _ = DeleteDC(from);
        let _ = EndPaint(window, &paint);
    }
}
