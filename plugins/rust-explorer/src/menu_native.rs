//! Native controls for the Windows dialog resource 901. Coordinates are in 96 DPI units.
#![allow(unsafe_op_in_unsafe_fn, clippy::too_many_arguments)]
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, HiDpi::*, WindowsAndMessaging::*},
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub trait Panel {
    fn init(&mut self, u: &mut Ui);
    fn event(&mut self, u: &mut Ui, msg: u32, w: usize, l: isize) -> bool;
}
pub struct Ui {
    pub h: HWND,
    pub dark: bool,
    pub hc: bool,
    pub dpi: i32,
    font: HFONT,
    bold: HFONT,
    brush: HBRUSH,
}
impl Drop for Ui {
    fn drop(&mut self) {
        unsafe {
            for p in [self.font, self.bold, self.brush] {
                if !p.is_null() {
                    DeleteObject(p);
                }
            }
        }
    }
}
pub fn dialog<T: Panel>(owner: HWND, value: &mut T, dark: bool) -> isize {
    unsafe {
        #[repr(C)]
        #[derive(Default)]
        struct Contrast {
            size: u32,
            flags: u32,
            scheme: *mut u16,
        }
        let mut hc = Contrast {
            size: std::mem::size_of::<Contrast>() as _,
            ..Default::default()
        };
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.size,
            (&mut hc as *mut Contrast).cast(),
            0,
        );
        let contrast = hc.flags & 1 != 0;
        let ui = Ui {
            h: null_mut(),
            dark: dark && !contrast,
            hc: contrast,
            dpi: 96,
            font: null_mut(),
            bold: null_mut(),
            brush: null_mut(),
        };
        let state = RefCell::new((ui, value));
        DialogBoxParamW(
            GetModuleHandleW(null()),
            901usize as _,
            owner,
            Some(proc::<T>),
            &state as *const _ as isize,
        )
    }
}
unsafe extern "system" fn proc<T: Panel>(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l);
    }
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const RefCell<(Ui, &mut T)>;
    if ptr.is_null() {
        return 0;
    }
    let Ok(mut state) = (*ptr).try_borrow_mut() else {
        return 0;
    };
    let (u, v) = &mut *state;
    if m == WM_INITDIALOG {
        u.h = h;
        v.init(u);
        return 1;
    }
    if !u.hc
        && matches!(
            m,
            WM_CTLCOLORSTATIC | WM_CTLCOLORDLG | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX
        )
    {
        SetTextColor(w as _, u.fg());
        SetBkColor(w as _, u.bg());
        return u.brush as isize;
    }
    if m == WM_DPICHANGED {
        let r = &*(l as *const RECT);
        SetWindowPos(
            h,
            null_mut(),
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOZORDER,
        );
        u.rescale((w & 65535) as i32);
        return 1;
    }
    if v.event(u, m, w, l) {
        return 1;
    }
    if m == WM_CLOSE || m == WM_COMMAND && w == 2 {
        EndDialog(h, 0);
        return 1;
    }
    0
}
impl Ui {
    pub fn bg(&self) -> u32 {
        if self.dark { 0x25211d } else { 0xfbf9f7 }
    }
    pub fn fg(&self) -> u32 {
        if self.dark { 0xfcfaf7 } else { 0x33251b }
    }
    pub fn px(&self, x: i32) -> i32 {
        (x * self.dpi + 48) / 96
    }
    unsafe fn fonts(&mut self) {
        let make = |size, weight| {
            CreateFontW(
                -self.px(size),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            )
        };
        (self.font, self.bold) = (make(16, 400), make(19, 600));
    }
    unsafe fn rescale(&mut self, dpi: i32) {
        let (old, f, b) = (self.dpi, self.font, self.bold);
        self.dpi = dpi;
        self.fonts();
        let mut child = GetWindow(self.h, GW_CHILD);
        while !child.is_null() {
            let mut r = RECT::default();
            GetWindowRect(child, &mut r);
            MapWindowPoints(null_mut(), self.h, (&mut r as *mut RECT).cast(), 2);
            let scale = |x: i32| x * dpi / old;
            MoveWindow(
                child,
                scale(r.left),
                scale(r.top),
                scale(r.right - r.left),
                scale(r.bottom - r.top),
                1,
            );
            let heavy = SendMessageW(child, WM_GETFONT, 0, 0) == b as isize;
            SendMessageW(
                child,
                WM_SETFONT,
                if heavy { self.bold } else { self.font } as usize,
                1,
            );
            child = GetWindow(child, GW_HWNDNEXT);
        }
        DeleteObject(f);
        DeleteObject(b);
    }
    pub fn frame(&mut self, title: &str, width: i32, height: i32) {
        unsafe {
            self.dpi = GetDpiForWindow(self.h).max(96) as i32;
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            GetMonitorInfoW(MonitorFromWindow(self.h, MONITOR_DEFAULTTONEAREST), &mut mi);
            let a = mi.rcWork;
            self.dpi = self
                .dpi
                .min((a.right - a.left - 22) * 96 / width)
                .min((a.bottom - a.top - 54) * 96 / height)
                .max(60);
            self.fonts();
            self.brush = CreateSolidBrush(self.bg());
            let mut r = RECT {
                right: self.px(width),
                bottom: self.px(height),
                ..Default::default()
            };
            AdjustWindowRectExForDpi(
                &mut r,
                GetWindowLongW(self.h, GWL_STYLE) as _,
                0,
                GetWindowLongW(self.h, GWL_EXSTYLE) as _,
                GetDpiForWindow(self.h),
            );
            let (x, y) = (r.right - r.left, r.bottom - r.top);
            SetWindowPos(
                self.h,
                null_mut(),
                (a.left + a.right - x) / 2,
                (a.top + a.bottom - y) / 2,
                x,
                y,
                SWP_NOZORDER,
            );
            SetWindowTextW(self.h, wide(title).as_ptr());
            if self.dark {
                let yes = 1i32;
                windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                    self.h,
                    20,
                    (&yes as *const i32).cast(),
                    4,
                );
            }
        }
    }
    pub fn get(&self, id: i32) -> HWND {
        unsafe { GetDlgItem(self.h, id) }
    }
    pub fn add(&self, id: i32, class: &str, text: &str, rect: [i32; 4], style: u32) -> HWND {
        unsafe {
            let [x, y, w, h] = rect.map(|x| self.px(x));
            let edit = class == "EDIT" || class == "LISTBOX";
            let c = CreateWindowExW(
                if edit { WS_EX_CLIENTEDGE } else { 0 },
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                x,
                y,
                w,
                h,
                self.h,
                id as _,
                GetModuleHandleW(null()),
                null(),
            );
            if self.dark {
                SetWindowTheme(c, wide("DarkMode_Explorer").as_ptr(), null());
            }
            SendMessageW(c, WM_SETFONT, self.font as _, 1);
            c
        }
    }
    pub fn label(&self, id: i32, text: &str, r: [i32; 4]) {
        self.add(id, "STATIC", text, r, 0x80);
    }
    pub fn title(&self, id: i32, text: &str, r: [i32; 4]) {
        self.label(id, text, r);
        self.send(id, WM_SETFONT, self.bold as _, 1);
    }
    pub fn btn(&self, id: i32, text: &str, r: [i32; 4]) {
        self.add(
            id,
            "BUTTON",
            text,
            r,
            WS_TABSTOP | BS_MULTILINE as u32 | u32::from(id == 1),
        );
    }
    pub fn edit(&self, id: i32, text: &str, r: [i32; 4], max: usize) {
        self.add(id, "EDIT", text, r, WS_TABSTOP | ES_AUTOHSCROLL as u32);
        self.send(id, EM_SETLIMITTEXT, max, 0);
    }
    pub fn send(&self, id: i32, m: u32, w: usize, l: isize) -> isize {
        unsafe { SendDlgItemMessageW(self.h, id, m, w, l) }
    }
    pub fn set(&self, id: i32, s: &str) {
        unsafe {
            SetDlgItemTextW(self.h, id, wide(s).as_ptr());
        }
    }
    pub fn text(&self, id: i32) -> String {
        unsafe {
            let mut buf = vec![0; GetWindowTextLengthW(self.get(id)) as usize + 1];
            let n = GetDlgItemTextW(self.h, id, buf.as_mut_ptr(), buf.len() as _);
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }
    pub fn close(&self, ok: bool) {
        unsafe {
            EndDialog(self.h, ok as _);
        }
    }
    pub fn info(&self, s: &str) {
        unsafe {
            MessageBoxW(
                self.h,
                wide(s).as_ptr(),
                wide("WinRust").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
}
