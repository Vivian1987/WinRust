use super::*;
use super::input::wnd_proc;
use std::cell::{Cell, RefCell};
use std::sync::Once;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, ClientToScreen, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, GetMonitorInfoW, HFONT, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetCursorPos, GetGUIThreadInfo, GetWindowThreadProcessId,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Hit {
    Close,
    Grip,
    Mode(bool), // false = emoji, true = symbols
    Cat(u8),
    Pick(usize),
    Quick(usize),
    Search,
}

thread_local! {
    pub(super) static HW: Cell<HWND> = const { Cell::new(null_mut()) };
    pub(super) static TARGET: Cell<HWND> = const { Cell::new(null_mut()) };
    pub(super) static SYM_MODE: Cell<bool> = const { Cell::new(false) };
    pub(super) static CAT: Cell<u8> = const { Cell::new(1) };
    pub(super) static SEL: Cell<usize> = const { Cell::new(0) };
    pub(super) static SCROLL: Cell<usize> = const { Cell::new(0) };
    pub(super) static VISIBLE_ROWS: Cell<usize> = const { Cell::new(4) };
    pub(super) static HOVER: Cell<Option<Hit>> = const { Cell::new(None) };
    pub(super) static SEL_ALL: Cell<bool> = const { Cell::new(false) };
    pub(super) static QUERY: RefCell<String> = const { RefCell::new(String::new()) };
    pub(super) static MRU: RefCell<Vec<&'static str>> = RefCell::new(vec!["🔥", "👍", "😂", "🎉", "❤️", "🦀", "🚀"]);
    pub(super) static HITS: RefCell<Vec<(RECT, Hit)>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn push_mru(v: &mut Vec<&'static str>, ch: &'static str) {
    v.retain(|&x| x != ch);
    v.insert(0, ch);
    v.truncate(MRU_CAP);
}

pub(super) fn filter_items(sym_mode: bool, cat: u8, query: &str, mru: &[&'static str]) -> Vec<&'static str> {
    filter_localized(sym_mode, cat, query, mru, lang!() == winrust_common::Lang::ZhTw)
}

pub(super) fn filter_localized(sym_mode: bool, cat: u8, query: &str, mru: &[&'static str], tw: bool) -> Vec<&'static str> {
    let q = query.trim().to_ascii_lowercase();
    let pool = if sym_mode { SYMBOLS } else { EMOJIS };
    if !q.is_empty() {
        return pool
            .iter()
            .enumerate()
            .filter(|(i, e)| e.name.contains(&q) || e.kw.contains(&q) ||
                (tw && labels_tw(sym_mode).get(*i).is_some_and(|(_, name, kw)| name.contains(&q) || kw.contains(&q))))
            .map(|(_, e)| e.ch)
            .collect();
    }
    if sym_mode {
        return SYMBOLS.iter().map(|e| e.ch).collect();
    }
    if cat == 0 {
        return mru.to_vec();
    }
    EMOJIS.iter().filter(|e| e.cat == cat).map(|e| e.ch).collect()
}

pub(super) fn utf16_inputs(s: &str) -> Vec<INPUT> {
    let mut out = Vec::new();
    for code in s.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            let mut inp: INPUT = unsafe { zeroed() };
            inp.r#type = INPUT_KEYBOARD;
            inp.Anonymous = INPUT_0 {
                ki: KEYBDINPUT { wVk: 0, wScan: code, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            };
            out.push(inp);
        }
    }
    out
}

pub(super) fn clamp_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let min_x = work.left + 8;
    let max_x = (work.right - w - 8).max(min_x);
    let min_y = work.top + 8;
    let max_y = (work.bottom - h - 8).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

pub(super) unsafe fn anchor_pos(target: HWND, w: i32, h: i32) -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    let mut found = false;
    if !target.is_null() {
        let tid = GetWindowThreadProcessId(target, null_mut());
        let mut gui: GUITHREADINFO = zeroed();
        gui.cbSize = size_of::<GUITHREADINFO>() as u32;
        if tid != 0 && GetGUIThreadInfo(tid, &mut gui) != 0 && !gui.hwndFocus.is_null() {
            let rc = gui.rcCaret;
            if rc.right > rc.left || rc.bottom > rc.top {
                pt = POINT { x: rc.left, y: rc.bottom + sc(6) };
                if ClientToScreen(gui.hwndFocus, &mut pt) != 0 {
                    found = true;
                }
            }
        }
    }
    if !found {
        GetCursorPos(&mut pt);
        pt.y += sc(14);
    }
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) != 0 {
        clamp_to_work(pt.x, pt.y, w, h, mi.rcWork)
    } else {
        (pt.x.max(8), pt.y.max(8))
    }
}

pub(super) unsafe fn make_font(px: i32, face: &str, weight: i32) -> HFONT {
    let f = wide(face);
    CreateFontW(
        -px, 0, 0, 0, weight, 0, 0, 0,
        DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32, (DEFAULT_PITCH | FF_DONTCARE) as u32, f.as_ptr(),
    )
}

pub(super) unsafe fn close_picker() {
    let hw = HW.get();
    if !hw.is_null() {
        ShowWindow(hw, SW_HIDE);
    }
}

pub(super) unsafe fn pick_char(ch: &'static str) {
    let target = TARGET.get();
    close_picker();
    if !SYM_MODE.get() {
        MRU.with_borrow_mut(|v| push_mru(v, ch));
    }
    if !target.is_null() && IsWindow(target) != 0 {
        force_fg(target);
        let inputs = utf16_inputs(ch);
        if !inputs.is_empty() {
            SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32);
        }
    }
}

pub(super) fn entry_name(sym_mode: bool, ch: &str) -> &'static str {
    if lang!() == winrust_common::Lang::ZhTw {
        return labels_tw(sym_mode).iter().find(|e| e.0 == ch).map(|e| e.1).unwrap_or("");
    }
    let pool = if sym_mode { SYMBOLS } else { EMOJIS };
    pool.iter().find(|e| e.ch == ch).map(|e| e.name).unwrap_or("")
}

pub(super) fn current_items() -> Vec<&'static str> {
    QUERY.with_borrow(|q| MRU.with_borrow(|mru| filter_items(SYM_MODE.get(), CAT.get(), q, mru)))
}

pub(super) unsafe fn draw_color_emojis(mem: HDC, rc: &RECT, draws: &[(&str, RECT, bool, u32)]) -> bool {
    let px_grid = sc(20);
    let px_tab = sc(14);
    let batch: Vec<(&str, RECT, i32, u32)> = draws
        .iter()
        .map(|&(ch, r, is_tab, col)| (ch, r, if is_tab { px_tab } else { px_grid }, col))
        .collect();
    winrust_common::dwrite::draw_text_batch(
        mem,
        *rc,
        "Segoe UI Emoji",
        400,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        &batch,
    )
}

/// Win+. / Win+;: opens the emoji picker near the active caret (or cursor), toggling closed if already open.
pub unsafe fn show() {
    static REG: Once = Once::new();
    let cls = wide("topbar_emoji");
    REG.call_once(|| {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        RegisterClassW(&wc);
    });

    let mut hw = HW.get();
    if !hw.is_null() && IsWindowVisible(hw) != 0 {
        close_picker();
        return;
    }

    let target = GetForegroundWindow();
    TARGET.set(target);
    SEL.set(0);
    SCROLL.set(0);
    HOVER.set(None);
    SEL_ALL.set(false);
    QUERY.with_borrow_mut(|q| q.clear());

    let (w, h) = (sc(W_DP), sc(H_DP));
    if hw.is_null() {
        hw = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            cls.as_ptr(),
            null(),
            WS_POPUP,
            0, 0, w, h,
            null_mut(), null_mut(), GetModuleHandleW(null()), null(),
        );
        if hw.is_null() {
            return;
        }
        HW.set(hw);
        let corner: i32 = 2; // DWMWCP_ROUND
        DwmSetWindowAttribute(hw, 33, &corner as *const i32 as _, 4);
    }

    let (x, y) = anchor_pos(target, w, h);
    SetWindowPos(hw, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
    InvalidateRect(hw, null(), 0);
    force_fg(hw);
}
