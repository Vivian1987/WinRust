//! Bar settings: window creation and Win32 message procedure.

use super::*;

pub(crate) unsafe fn bar_settings() {
    let w = WIN.get();
    if !w.is_null() && IsWindow(w) != 0 {
        if IsIconic(w) != 0 {
            ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
        return;
    }
    fly::close(); // a flyout still open (the clock's, a menu) fades out
    let (hi, class) = (GetModuleHandleW(null()), wide(CLASS));
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hIcon: LoadIconW(hi, 1 as _), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
    RegisterClassW(&wc); // 0 the second time: the class is there already
    // in the middle of the monitor the bar is on
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(crate::barmon::hmon(), &mut mi); // not the hidden bar's own place: that can be on another monitor
    let a = mi.rcWork;
    let (ww, wh) = (sc(840).min(a.right - a.left), sc(600).min(a.bottom - a.top));
    SEC.set(0); FOCUS.set(None); IN_SIDE.set(true); SCROLL.set(0); ARMED.set(false); HOVER.set(None);
    let h = CreateWindowExW(0, class.as_ptr(), wide(title()).as_ptr(), WS_OVERLAPPEDWINDOW & !WS_MAXIMIZEBOX, a.left + (a.right - a.left - ww) / 2, a.top + (a.bottom - a.top - wh) / 2, ww, wh, null_mut(), null_mut(), hi, null());
    if h.is_null() {
        return;
    }
    WIN.set(h);
    frame(h);
    winrust_common::icons::apply(h, 1);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
}

/// Title bar and border in the style's colours (Windows 11; older Windows keeps its own), as in rust-settings.

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        m if m == WM_APP + 86 => commit_key(h, wp as u32),
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(h, null(), 0);
        }
        WM_DPICHANGED => {
            if lp != 0 {
                let r = &*(lp as *const RECT);
                SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            InvalidateRect(h, null(), 0);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            mm.ptMinTrackSize = POINT { x: sc(620), y: sc(480) }; // the section list and the search field under it
        }
        WM_MOUSEMOVE => {
            let mut te = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut te);
            let now = hit(x, y);
            if HOVER.replace(now) != now {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            if HOVER.replace(None).is_some() {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONDOWN => {
            KEYS.set(false);
            autoscroll(h, false, x, y);
            let clicked = hit(x, y);
            if FIELD.with(|f| f.borrow().is_some()) {
                let on_field = matches!(clicked, Some(Hit::Row(i)) if matches!(rows(SEC.get()).get(i).map(|r| &r.kind), Some(Kind::Field)));
                if !on_field {
                    FIELD.with(|f| *f.borrow_mut() = None); // a click elsewhere drops the open text box
                } else {
                    return 0;
                }
            }
            match clicked {
                Some(Hit::Search) => {
                    SEARCH_F.set(true); // the caret comes up: what is typed goes to the search
                    IN_SIDE.set(false);
                    InvalidateRect(h, null(), 0);
                }
                Some(Hit::Reset) => {
                    // the first click asks (the pill turns red), the second resets this section's settings
                    if RESET_ARMED.replace(false) {
                        let sec = SEC.get().min(sections().len() - 1);
                        reset_section(h, sec);
                        if IsWindow(h) != 0 {
                            SetWindowTextW(h, wide(title()).as_ptr()); // the language may have changed
                            frame(h);
                        }
                    } else {
                        RESET_ARMED.set(true);
                        InvalidateRect(h, null(), 0);
                    }
                }
                Some(Hit::Side(s)) => {
                    RESET_ARMED.set(false);
                    IN_SIDE.set(true);
                    goto(h, s);
                }
                Some(Hit::Row(i)) => {
                    SEARCH_F.set(false);
                    IN_SIDE.set(false); FOCUS.set(Some(i));
                    activate(h, i, None);
                }
                Some(Hit::MenuRow(_)) => {} // a row of the menu's picture: only its chips edit it
                Some(Hit::Chip(i, k)) => {
                    SEARCH_F.set(false);
                    IN_SIDE.set(false); FOCUS.set(Some(i));
                    activate(h, i, Some(k));
                }
                None => {
                    SEARCH_F.set(false); // a click outside the field blurs it
                    InvalidateRect(h, null(), 0);
                }
            }
        }
        WM_MBUTTONDOWN => {
            KEYS.set(false);
            autoscroll(h, true, x, y);
        }
        WM_MBUTTONUP | WM_RBUTTONDOWN => {
            autoscroll(h, false, x, y);
        }
        WM_CAPTURECHANGED => {
            MID_ON.set(false);
            KillTimer(h, MID_TIMER);
            InvalidateRect(h, null(), 0);
        }
        WM_TIMER => {
            if wp == MID_TIMER as WPARAM && MID_ON.get() {
                // the pointer's distance from the anchor is the speed: near it nothing moves, at the dead
                // zone's edge it crawls, further out it runs (about a screen of rows in a second and a half)
                let mut pt: POINT = zeroed();
                GetCursorPos(&mut pt);
                _ = ScreenToClient(h, &mut pt);
                let dy = ((pt.y - MIDS.get().1) as f32 / SCALE.get()) as i32;
                let dead = sc(8);
                MID_V.set(if dy.abs() <= dead { 0 } else { (dy - dead * dy.signum()) / 5 });
                if MID_V.get() != 0 {
                    let total = TOPS.with_borrow(|v| v.last().copied().unwrap_or(0));
                    let max = max_scroll(total, content_h(h));
                    SCROLL.set((SCROLL.get() + MID_V.get()).clamp(0, max));
                    HOVER.set(None);
                    InvalidateRect(h, null(), 0);
                }
            } else if wp == SLIDE_TIMER as WPARAM && ANIM.get() {
                SLIDE.set(SLIDE.get().wrapping_add(33));
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSEWHEEL => {
            let d = (wp >> 16) as i16 as i32;
            SCROLL.set((SCROLL.get() - d * ROW / 120 * 2).max(0)); // paint clamps the bottom end
            HOVER.set(None);
            InvalidateRect(h, null(), 0);
        }
        winrust_common::touch::WM_GESTURENOTIFY => {
            winrust_common::touch::allow_vertical_pan(h);
            return DefWindowProcW(h, msg, wp, lp);
        }
        winrust_common::touch::WM_GESTURE => {
            if let Some(dy) = winrust_common::touch::vertical_pan_logical(h, lp, crate::sc(96).max(96) as u32) {
                if dy != 0 {
                    SCROLL.set(SCROLL.get().saturating_add(dy).max(0)); // paint clamps the bottom end
                    HOVER.set(None);
                    InvalidateRect(h, null(), 0);
                }
                return 0;
            }
            return DefWindowProcW(h, msg, wp, lp);
        }
        WM_KEYDOWN => {
            autoscroll(h, false, 0, 0); // any key lets go of the autoscroll, Esc included
            if FIELD.with(|f| f.borrow().is_some()) {
                field_key(h, wp as u16);
            } else {
                key(h, wp as u16);
            }
        }
        WM_CHAR => {
            RESET_ARMED.set(false); // the search's list has no section to reset
            if FIELD.with(|f| f.borrow().is_some()) {
                if wp < 32 || wp == 127 {
                    return 0; // keys that closed a field still send their character: never beep
                }
                field_char(h, wp as u32);
                return 0;
            }
            // the search takes what is typed wherever the keyboard sits: Backspace erases, Enter and Esc stay WM_KEYDOWN's
            let c = wp as u32;
            match c {
                8 => {
                    Q.with_borrow_mut(|q| { q.pop(); });
                }
                13 | 27 => {}
                _ => if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) {
                    Q.with_borrow_mut(|q| if q.chars().count() < 64 { q.push(ch) });
                }
            }
            SEARCH_F.set(true);
            IN_SIDE.set(false);
            FOCUS.set(None);
            SCROLL.set(0);
            InvalidateRect(h, null(), 0);
        }
        WM_DESTROY => {
            autoscroll(h, false, 0, 0);
            KillTimer(h, SLIDE_TIMER);
            SLIDE_T.set(false);
            WIN.set(null_mut());
            HITS.set(Vec::new());
            Q.with_borrow_mut(|q| q.clear()); // the next window opens on a section, not on the last search
            SEARCH_F.set(false);
            FIELD.with(|f| *f.borrow_mut() = None);
            COPIED.set(None);
        }
        m if m == i18n::style::msg() => {
            i18n::style::reload(); // the bar's own window procedure may not have run yet
            SetWindowTextW(h, wide(title()).as_ptr());
            frame(h);
            winrust_common::icons::apply(h, 1);
            InvalidateRect(h, null(), 0);
        }
        m if m == i18n::shortcuts::msg() => {
            i18n::shortcuts::reload();
            InvalidateRect(h, null(), 0);
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

