use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{HTCAPTION, WM_NCLBUTTONDOWN};

unsafe fn hit_at(pt: POINT) -> Option<Hit> {
    HITS.with_borrow(|v| {
        v.iter().rev().find(|(r, _)| pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom).map(|(_, h)| *h)
    })
}

pub(super) unsafe extern "system" fn wnd_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hw);
            0
        }
        WM_ACTIVATE if (wp & 0xFFFF) == 0 => {
            close_picker();
            0
        }
        WM_MOUSEMOVE => {
            let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            let next = hit_at(pt);
            if next != HOVER.get() {
                HOVER.set(next);
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            match hit_at(pt) {
                Some(Hit::Close) => close_picker(),
                Some(Hit::Grip) => {
                    ReleaseCapture();
                    SendMessageW(hw, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
                }
                Some(Hit::Search) => {
                    if SEL_ALL.replace(false) {
                        InvalidateRect(hw, null(), 0);
                    }
                }
                Some(Hit::Mode(sym)) => {
                    SYM_MODE.set(sym);
                    SEL.set(0);
                    SCROLL.set(0);
                    SEL_ALL.set(false);
                    QUERY.with_borrow_mut(|q| q.clear());
                    InvalidateRect(hw, null(), 0);
                }
                Some(Hit::Cat(c)) => {
                    CAT.set(c);
                    SEL.set(0);
                    SCROLL.set(0);
                    SEL_ALL.set(false);
                    QUERY.with_borrow_mut(|q| q.clear());
                    InvalidateRect(hw, null(), 0);
                }
                Some(Hit::Quick(i)) => {
                    if let Some(ch) = MRU.with_borrow(|v| v.get(i).copied()) {
                        pick_char(ch);
                    }
                }
                Some(Hit::Pick(i)) => {
                    if let Some(ch) = current_items().get(i).copied() {
                        pick_char(ch);
                    }
                }
                None => {}
            }
            0
        }
        WM_MOUSEWHEEL => {
            let up = (wp >> 16) as i16 > 0;
            let total_rows = current_items().len().div_ceil(COLS);
            let vis = VISIBLE_ROWS.get();
            let cur = SCROLL.get();
            let next = if up { cur.saturating_sub(3) } else { (cur + 3).min(total_rows.saturating_sub(vis)) };
            if next != cur {
                SCROLL.set(next);
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        winrust_common::touch::WM_GESTURENOTIFY => {
            winrust_common::touch::allow_vertical_pan(hw);
            DefWindowProcW(hw, msg, wp, lp)
        }
        winrust_common::touch::WM_GESTURE => {
            if let Some(steps) = winrust_common::touch::vertical_pan_steps(hw, lp, crate::sc(28).max(1)) {
                if steps != 0 {
                    let total_rows = current_items().len().div_ceil(COLS);
                    let vis = VISIBLE_ROWS.get();
                    let cur = SCROLL.get();
                    let next = if steps < 0 {
                        cur.saturating_sub(steps.unsigned_abs() as usize)
                    } else {
                        (cur + steps as usize).min(total_rows.saturating_sub(vis))
                    };
                    if next != cur {
                        SCROLL.set(next);
                        InvalidateRect(hw, null(), 0);
                    }
                }
                0
            } else {
                DefWindowProcW(hw, msg, wp, lp)
            }
        }
        WM_KEYDOWN => {
            let items = current_items();
            let n = items.len();
            match wp as u16 {
                VK_ESCAPE => close_picker(),
                VK_DELETE => {
                    let had = SEL_ALL.replace(false) || QUERY.with_borrow(|q| !q.is_empty());
                    if had {
                        QUERY.with_borrow_mut(|q| q.clear());
                        SEL.set(0);
                        SCROLL.set(0);
                        InvalidateRect(hw, null(), 0);
                    }
                }
                VK_RETURN if n > 0 => {
                    let idx = SEL.get().min(n - 1);
                    pick_char(items[idx]);
                }
                VK_LEFT if n > 0 => {
                    SEL.set(SEL.get().saturating_sub(1));
                    InvalidateRect(hw, null(), 0);
                }
                VK_RIGHT if n > 0 => {
                    SEL.set((SEL.get() + 1).min(n - 1));
                    InvalidateRect(hw, null(), 0);
                }
                VK_UP if n > 0 => {
                    let s = SEL.get().saturating_sub(COLS);
                    SEL.set(s);
                    SCROLL.set(SCROLL.get().min(s / COLS));
                    InvalidateRect(hw, null(), 0);
                }
                VK_DOWN if n > 0 => {
                    let s = (SEL.get() + COLS).min(n - 1);
                    SEL.set(s);
                    let row = s / COLS;
                    let vis = VISIBLE_ROWS.get();
                    if row >= SCROLL.get() + vis {
                        SCROLL.set(row + 1 - vis);
                    }
                    InvalidateRect(hw, null(), 0);
                }
                _ => {}
            }
            0
        }
        WM_CHAR => {
            let c = wp as u32;
            match c {
                1 => {
                    // Ctrl+A: select entire query
                    if QUERY.with_borrow(|q| !q.is_empty()) {
                        SEL_ALL.set(true);
                        InvalidateRect(hw, null(), 0);
                    }
                }
                127 => {
                    // Ctrl+Backspace: clear query
                    SEL_ALL.set(false);
                    QUERY.with_borrow_mut(|q| q.clear());
                    SEL.set(0);
                    SCROLL.set(0);
                    InvalidateRect(hw, null(), 0);
                }
                8 => {
                    if SEL_ALL.replace(false) {
                        QUERY.with_borrow_mut(|q| q.clear());
                    } else {
                        QUERY.with_borrow_mut(|q| { q.pop(); });
                    }
                    SEL.set(0);
                    SCROLL.set(0);
                    InvalidateRect(hw, null(), 0);
                }
                32.. if c != 127 => {
                    if let Some(ch) = char::from_u32(c) {
                        if SEL_ALL.replace(false) {
                            QUERY.with_borrow_mut(|q| q.clear());
                        }
                        QUERY.with_borrow_mut(|q| q.push(ch));
                        SEL.set(0);
                        SCROLL.set(0);
                        InvalidateRect(hw, null(), 0);
                    }
                }
                _ => {}
            }
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}
