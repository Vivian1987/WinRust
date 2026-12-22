#![allow(unsafe_op_in_unsafe_fn)]
use super::{Data, Row, label, local_exe, matches_search, move_row, save};
use crate::{menu_text::*, native::*};
use std::{path::Path, ptr::null_mut, sync::mpsc::Receiver};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::{
    Foundation::*,
    UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::ExtractIconExW, WindowsAndMessaging::*},
};
struct Editor {
    item: Row,
    used: Vec<Row>,
}
impl Panel for Editor {
    fn init(&mut self, u: &mut Ui) {
        u.frame(
            if self.item.path.is_empty() {
                add()
            } else {
                edit()
            },
            600,
            290,
        );
        u.label(10, name(), [22, 20, 550, 26]);
        u.edit(11, &self.item.name, [22, 48, 556, 38], 90);
        u.label(12, path(), [22, 106, 550, 26]);
        u.edit(13, &self.item.path, [22, 140, 392, 38], 4096);
        u.btn(14, browse(), [424, 136, 154, 44]);
        u.btn(2, cancel(), [252, 221, 156, 46]);
        u.btn(1, apply(), [422, 221, 156, 46]);
    }
    fn event(&mut self, u: &mut Ui, m: u32, w: usize, _: isize) -> bool {
        if m != WM_COMMAND {
            return false;
        }
        match w {
            14 => {
                if let Some(p) = winrust_picker::choose(u.h, "EXE|*.exe|", || unsafe {
                    crate::openwith::native_program(u.h, "EXE")
                }) {
                    u.set(13, &p.to_string_lossy());
                    if u.text(11).is_empty() {
                        u.set(11, &p.file_stem().unwrap_or_default().to_string_lossy());
                    }
                }
            }
            1 => {
                let n = u.text(11).trim().to_owned();
                let p = u.text(13).trim().to_owned();
                if n.is_empty()
                    || n.contains(char::is_control)
                    || !local_exe(Path::new(&p))
                    || self
                        .used
                        .iter()
                        .any(|r| r.name.eq_ignore_ascii_case(&n) || r.path.eq_ignore_ascii_case(&p))
                {
                    u.info(invalid())
                } else {
                    self.item.name = n;
                    self.item.path = p;
                    u.close(true)
                }
            }
            _ => return false,
        }
        true
    }
}
struct Page {
    data: Data,
    raw: Option<String>,
    scope: usize,
    left: Vec<usize>,
    right: Vec<usize>,
    drag: Option<usize>,
    icons: HIMAGELIST,
    rx: Receiver<[Vec<String>; 2]>,
    cache: std::collections::HashMap<String, i32>,
}
impl Drop for Page {
    fn drop(&mut self) {
        unsafe {
            if self.icons != 0 as _ {
                ImageList_Destroy(self.icons);
            }
        }
    }
}
fn selected(u: &Ui, id: i32) -> usize {
    u.send(id, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as _) as usize
}
fn focus(u: &Ui, id: i32, i: usize) {
    unsafe {
        let state = LVITEMW {
            stateMask: 3,
            state: 3,
            ..Default::default()
        };
        u.send(id, LVM_SETITEMSTATE, i, &state as *const _ as _);
        u.send(id, LVM_ENSUREVISIBLE, i, 0);
        SetFocus(u.get(id));
    }
}
impl Page {
    fn list(&self, u: &Ui, id: i32, ids: &[usize]) {
        unsafe {
            u.send(id, WM_SETREDRAW, 0, 0);
            u.send(id, LVM_DELETEALLITEMS, 0, 0);
            for (pos, &i) in ids.iter().enumerate() {
                let r = &self.data[self.scope][i];
                let mut text = wide(label(&r.name));
                let key = if r.name == "7-Zip" && r.path.is_empty() {
                    "7-Zip"
                } else {
                    &r.path
                };
                let item = LVITEMW {
                    mask: LVIF_TEXT | LVIF_IMAGE | LVIF_STATE,
                    iItem: pos as _,
                    pszText: text.as_mut_ptr(),
                    iImage: *self.cache.get(key).unwrap_or(&-1),
                    stateMask: LVIS_STATEIMAGEMASK,
                    state: if id == 30 { (1 + r.on as u32) << 12 } else { 0 },
                    ..Default::default()
                };
                u.send(id, LVM_INSERTITEMW, 0, &item as *const _ as _);
                if id == 30 {
                    u.send(id, LVM_SETITEMSTATE, pos, &item as *const _ as _);
                }
            }
            u.send(id, WM_SETREDRAW, 1, 0);
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(u.get(id), null_mut(), 1);
        }
    }
    fn load(&mut self, u: &Ui) {
        let q = u.text(16);
        let data = &self.data[self.scope];
        self.left.clear();
        for (i, r) in data.iter().enumerate() {
            if matches_search(label(&r.name), &q) {
                self.left.push(i)
            }
            let (key, path) = if r.name == "7-Zip" && r.path.is_empty() {
                ("7-Zip", r"C:\Program Files\7-Zip\7zFM.exe")
            } else {
                (r.path.as_str(), r.path.as_str())
            };
            if !self.cache.contains_key(key) && local_exe(Path::new(path)) {
                unsafe {
                    let mut icon = null_mut();
                    ExtractIconExW(wide(path).as_ptr(), 0, &mut icon, null_mut(), 1);
                    if !icon.is_null() {
                        self.cache
                            .insert(key.to_string(), ImageList_ReplaceIcon(self.icons, -1, icon));
                        DestroyIcon(icon);
                    }
                }
            }
        }
        self.list(u, 30, &self.left);
        self.refresh(u);
    }
    fn refresh(&mut self, u: &Ui) {
        self.right = self.data[self.scope]
            .iter()
            .enumerate()
            .filter(|(_, r)| r.on)
            .map(|(i, _)| i)
            .collect();
        self.list(u, 31, &self.right);
        u.set(15, &format!("{}  ({})", pinned(), self.right.len()));
    }
    fn shift(&mut self, u: &Ui, a: usize, b: usize) {
        if let (Some(&i), Some(&j)) = (self.right.get(a), self.right.get(b)) {
            move_row(&mut self.data[self.scope], i, j);
            self.load(u);
            focus(u, 31, b);
        }
    }
    fn modify(&mut self, u: &Ui, i: Option<usize>) {
        let data = &mut self.data[self.scope];
        let item = i.map(|p| data[p].clone()).unwrap_or(Row {
            name: String::new(),
            path: String::new(),
            on: true,
        });
        let mut e = Editor {
            item,
            used: data
                .iter()
                .enumerate()
                .filter(|(j, _)| Some(*j) != i)
                .map(|(_, r)| r.clone())
                .collect(),
        };
        if dialog(u.h, &mut e, u.dark) == 1 {
            if let Some(i) = i {
                data[i] = e.item
            } else {
                data.push(e.item)
            }
            self.load(u);
        }
    }
    fn actions(&mut self, u: &Ui) {
        unsafe {
            let pos = selected(u, 31);
            let Some(&i) = self.right.get(pos) else {
                return;
            };
            let app = !self.data[self.scope][i].path.is_empty();
            let m = CreatePopupMenu();
            let mut r = RECT::default();
            u.send(31, LVM_GETITEMRECT, pos, &mut r as *mut _ as _);
            let mut pt = POINT {
                x: u.px(200),
                y: r.bottom,
            };
            windows_sys::Win32::Graphics::Gdi::ClientToScreen(u.get(31), &mut pt);
            for (id, t, enabled) in [
                (1, "↑  Alt + ↑", pos > 0),
                (2, "↓  Alt + ↓", pos + 1 < self.right.len()),
                (3, edit(), app),
                (4, remove(), true),
            ] {
                AppendMenuW(m, if enabled { 0 } else { MF_GRAYED }, id, wide(t).as_ptr());
            }
            let n = TrackPopupMenu(m, TPM_RETURNCMD, pt.x, pt.y, 0, u.h, null_mut());
            DestroyMenu(m);
            match n {
                1 => self.shift(u, pos, pos.saturating_sub(1)),
                2 => self.shift(u, pos, pos + 1),
                3 => self.modify(u, Some(i)),
                4 => {
                    if app {
                        self.data[self.scope].remove(i);
                    } else {
                        self.data[self.scope][i].on = false;
                    }
                    self.load(u)
                }
                _ => (),
            }
        }
    }
}
unsafe extern "system" fn keys(h: HWND, m: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
    if m == WM_SYSKEYDOWN && (w == VK_UP as usize || w == VK_DOWN as usize) {
        SendMessageW(
            GetParent(h),
            WM_COMMAND,
            if w == VK_UP as usize { 21 } else { 22 },
            0,
        );
        return 0;
    }
    DefSubclassProc(h, m, w, l)
}
impl Panel for Page {
    fn init(&mut self, u: &mut Ui) {
        unsafe {
            u.frame(caption(), 944, 634);
            u.title(7, caption(), [24, 18, 880, 32]);
            for (i, t) in [files(), folders(), background()].iter().enumerate() {
                u.add(
                    10 + i as i32,
                    "BUTTON",
                    t,
                    [24 + 302 * i as i32, 62, 292, 46],
                    WS_TABSTOP | BS_AUTORADIOBUTTON as u32 | BS_PUSHLIKE as u32,
                );
            }
            u.send(10, BM_SETCHECK, 1, 0);
            u.title(14, available(), [24, 132, 425, 32]);
            u.title(15, pinned(), [488, 132, 430, 32]);
            u.edit(16, "", [24, 174, 430, 38], 120);
            u.send(16, EM_SETCUEBANNER, 1, wide(search()).as_ptr() as _);
            u.label(17, order(), [488, 180, 430, 36]);
            self.icons = ImageList_Create(u.px(28), u.px(34), ILC_COLOR32, 4, 4);
            for (id, x, t) in [(30, 24, available()), (31, 488, pinned())] {
                u.add(
                    id,
                    "SysListView32",
                    t,
                    [x, 222, 430, 268],
                    WS_TABSTOP
                        | WS_BORDER
                        | LVS_SHAREIMAGELISTS
                        | LVS_REPORT
                        | LVS_NOCOLUMNHEADER
                        | LVS_SINGLESEL
                        | LVS_SHOWSELALWAYS,
                );
                u.send(id, LVM_SETIMAGELIST, LVSIL_SMALL as _, self.icons as _);
                let col = LVCOLUMNW {
                    mask: LVCF_WIDTH,
                    cx: u.px(398),
                    ..Default::default()
                };
                u.send(id, LVM_INSERTCOLUMNW, 0, &col as *const _ as _);
                u.send(
                    id,
                    LVM_SETEXTENDEDLISTVIEWSTYLE,
                    0,
                    (LVS_EX_FULLROWSELECT
                        | LVS_EX_DOUBLEBUFFER
                        | if id == 30 { LVS_EX_CHECKBOXES } else { 0 }) as _,
                );
                if !u.hc {
                    for (msg, col) in [
                        (LVM_SETBKCOLOR, u.bg()),
                        (LVM_SETTEXTBKCOLOR, u.bg()),
                        (LVM_SETTEXTCOLOR, u.fg()),
                    ] {
                        u.send(id, msg, 0, col as _);
                    }
                }
            }
            SetWindowSubclass(u.get(31), Some(keys), 1, 0);
            u.btn(20, &format!("＋  {}", add()), [24, 502, 266, 44]);
            u.btn(21, "↑", [488, 502, 64, 44]);
            u.btn(22, "↓", [558, 502, 64, 44]);
            u.btn(23, &format!("⋯  {}", more()), [632, 502, 286, 44]);
            u.btn(24, reset(), [24, 570, 266, 46]);
            u.btn(2, cancel(), [548, 570, 176, 46]);
            u.btn(1, apply(), [738, 570, 180, 46]);
            self.load(u);
            SetTimer(u.h, 1, 120, None);
        }
    }
    fn event(&mut self, u: &mut Ui, m: u32, w: usize, l: isize) -> bool {
        unsafe {
            match m {
                WM_TIMER => {
                    if let Ok(pages) = self.rx.try_recv() {
                        KillTimer(u.h, 1);
                        for (i, p) in pages.into_iter().enumerate() {
                            for n in p {
                                if !self.data[i].iter().any(|r| r.name == n) {
                                    self.data[i].push(Row {
                                        name: n,
                                        path: String::new(),
                                        on: false,
                                    });
                                }
                            }
                        }
                        self.load(u);
                    }
                }
                WM_COMMAND => match w {
                    10..=12 => {
                        self.scope = w - 10;
                        u.set(16, "");
                        self.load(u);
                    }
                    20 => self.modify(u, None),
                    21 | 22 => {
                        let p = selected(u, 31);
                        self.shift(
                            u,
                            p,
                            if w == 21 {
                                p.saturating_sub(1)
                            } else {
                                p.saturating_add(1)
                            },
                        );
                    }
                    23 => self.actions(u),
                    24 => {
                        let page = &mut self.data[self.scope];
                        page.retain(|r| r.path.is_empty());
                        for r in page.iter_mut() {
                            r.on = self.scope != 2 && r.name == "7-Zip"
                        }
                        if self.scope != 2 && !page.iter().any(|r| r.on) {
                            page.insert(
                                0,
                                Row {
                                    name: "7-Zip".into(),
                                    path: String::new(),
                                    on: true,
                                },
                            )
                        }
                        self.load(u);
                    }
                    1 => {
                        if save(&self.raw, &self.data).is_ok() {
                            u.close(true)
                        } else {
                            u.info(failed())
                        }
                    }
                    _ if w & 65535 == 16 && w >> 16 == EN_CHANGE as usize => self.load(u),
                    _ => return false,
                },
                WM_NOTIFY => {
                    let n = &*(l as *const NMHDR);
                    match (n.idFrom, n.code) {
                        (30, LVN_ITEMCHANGED) => {
                            let e = &*(l as *const NMLISTVIEW);
                            if e.uChanged & LVIF_STATE != 0
                                && (e.uNewState ^ e.uOldState) & LVIS_STATEIMAGEMASK != 0
                            {
                                if let Some(&i) = self.left.get(e.iItem as usize) {
                                    self.data[self.scope][i].on = e.uNewState >> 12 == 2;
                                    self.refresh(u);
                                }
                            }
                        }
                        (31, NM_DBLCLK) | (31, NM_RCLICK) => self.actions(u),
                        (31, LVN_BEGINDRAG) => {
                            self.drag = Some((*(l as *const NMLISTVIEW)).iItem as usize);
                            SetCapture(u.h);
                        }
                        (31, LVN_KEYDOWN) => {
                            let k = (*(l as *const NMLVKEYDOWN)).wVKey;
                            if GetKeyState(VK_MENU as _) < 0 && (k == VK_UP || k == VK_DOWN) {
                                let p = selected(u, 31);
                                self.shift(
                                    u,
                                    p,
                                    if k == VK_UP {
                                        p.saturating_sub(1)
                                    } else {
                                        p.saturating_add(1)
                                    },
                                );
                                SetWindowLongPtrW(u.h, DWLP_MSGRESULT as _, 1);
                                return true;
                            }
                        }
                        _ => return false,
                    }
                }
                WM_LBUTTONUP if self.drag.is_some() => {
                    let a = self.drag.take().unwrap();
                    ReleaseCapture();
                    let mut info = LVHITTESTINFO::default();
                    GetCursorPos(&mut info.pt);
                    windows_sys::Win32::Graphics::Gdi::ScreenToClient(u.get(31), &mut info.pt);
                    let b = u.send(31, LVM_HITTEST, 0, &mut info as *mut _ as _) as usize;
                    self.shift(u, a, b);
                }
                WM_CAPTURECHANGED => self.drag = None,
                _ => return false,
            }
            false
        }
    }
}
pub(super) fn show(h: HWND, raw: Option<String>, data: Data, rx: Receiver<[Vec<String>; 2]>) {
    let mut page = Page {
        raw,
        data,
        scope: 0,
        left: vec![],
        right: vec![],
        drag: None,
        icons: 0 as _,
        rx,
        cache: Default::default(),
    };
    if dialog(h, &mut page, !winrust_common::style::style().light()) < 0 {
        crate::actions::warn(h, failed());
    }
}
