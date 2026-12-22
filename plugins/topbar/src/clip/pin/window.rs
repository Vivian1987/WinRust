use super::*;
use super::actions::{menu, opacity, passthrough, zoom};

pub(super) struct PinState {
    pub(super) bmp: HBITMAP,
    pub(super) src_w: i32,
    pub(super) src_h: i32,
    pub(super) full: Option<(i32, i32)>,
}

/// Spawns a lightweight always-on-top draggable and resizable preview window showing the captured snip.
/// Drag edges/corners or scroll wheel to resize; right-click for actions; double-click, or Esc closes it and frees its bitmap.
pub(in crate::clip) fn spawn_pinned_window(bmp: HBITMAP, x: i32, y: i32, w: i32, h: i32) {
    let bmp_raw = bmp as isize;
    std::thread::spawn(move || unsafe {
        windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(-4isize as _);
        let (cls, hi) = (crate::wide("WinRustSnipPin"), GetModuleHandleW(null()));
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(pin_proc);
        wc.style = CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW;
        wc.hInstance = hi;
        wc.hCursor = LoadCursorW(null_mut(), IDC_SIZEALL);
        wc.lpszClassName = cls.as_ptr();
        RegisterClassW(&wc);
        let hw = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            cls.as_ptr(),
            null(),
            WS_POPUP | WS_THICKFRAME,
            x,
            y,
            w + 4,
            h + 4,
            null_mut(),
            null_mut(),
            hi,
            null(),
        );
        if hw.is_null() {
            DeleteObject(bmp_raw as HBITMAP);
            return;
        }
        let st = Box::new(PinState { bmp: bmp_raw as HBITMAP, src_w: w.max(1), src_h: h.max(1), full: None });
        SetWindowLongPtrW(hw, GWLP_USERDATA, Box::into_raw(st) as isize);
        SetWindowPos(hw, null_mut(), x, y, w + 4, h + 4, SWP_NOZORDER | SWP_FRAMECHANGED);
        SetLayeredWindowAttributes(hw, 0, 255, LWA_ALPHA);
        WINDOWS.lock().unwrap().push(hw as usize);
        ShowWindow(hw, SW_SHOW);
        InvalidateRect(hw, null(), 0);
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    });
}

unsafe extern "system" fn pin_proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        PASS => { passthrough(hw, wp != 0); 0 }
        SHOW => { ShowWindow(hw, if wp == 0 { SW_HIDE } else { SW_SHOWNOACTIVATE }); 0 }
        WM_NCCALCSIZE if wp != 0 => 0,
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => {
            let mut wr: RECT = zeroed();
            GetWindowRect(hw, &mut wr);
            let (px, py) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
            let grip = 8;
            let (l, r, t, b) = (px < wr.left + grip, px >= wr.right - grip, py < wr.top + grip, py >= wr.bottom - grip);
            match (l, r, t, b) {
                (true, _, true, _) => HTTOPLEFT as LRESULT,
                (_, true, true, _) => HTTOPRIGHT as LRESULT,
                (true, _, _, true) => HTBOTTOMLEFT as LRESULT,
                (_, true, _, true) => HTBOTTOMRIGHT as LRESULT,
                (true, _, _, _) => HTLEFT as LRESULT,
                (_, true, _, _) => HTRIGHT as LRESULT,
                (_, _, true, _) => HTTOP as LRESULT,
                (_, _, _, true) => HTBOTTOM as LRESULT,
                _ => HTCAPTION as LRESULT,
            }
        }
        WM_SIZING => {
            let ptr = GetWindowLongPtrW(hw, GWLP_USERDATA) as *const PinState;
            if !ptr.is_null() && lp != 0 {
                let st = &*ptr;
                let r = &mut *(lp as *mut RECT);
                let out = ui::pin_aspect_rect(wp as u32, Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }, st.src_w, st.src_h);
                r.left = out.left;
                r.top = out.top;
                r.right = out.right;
                r.bottom = out.bottom;
            }
            1
        }
        WM_MOUSEWHEEL => {
            let dir = ((wp >> 16) as i16).signum() as i32;
            if wp & 8 != 0 { opacity(hw, dir); } else { zoom(hw, if dir > 0 { 3 } else { 4 }); }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hw, &mut ps);
            let mut rc: RECT = zeroed();
            GetClientRect(hw, &mut rc);
            let br = CreateSolidBrush(pal().accent);
            FillRect(dc, &rc, br);
            DeleteObject(br);
            let ptr = GetWindowLongPtrW(hw, GWLP_USERDATA) as *const PinState;
            if !ptr.is_null() {
                let st = &*ptr;
                let mem = CreateCompatibleDC(dc);
                let old = SelectObject(mem, st.bmp);
                SetStretchBltMode(dc, HALFTONE);
                SetBrushOrgEx(dc, 0, 0, null_mut());
                StretchBlt(dc, 2, 2, (rc.right - 4).max(1), (rc.bottom - 4).max(1), mem, 0, 0, st.src_w, st.src_h, SRCCOPY);
                SelectObject(mem, old);
                DeleteDC(mem);
            }
            EndPaint(hw, &ps);
            0
        }
        WM_NCRBUTTONDOWN => 0,
        WM_NCRBUTTONUP | WM_RBUTTONUP => { menu(hw); 0 }
        WM_NCLBUTTONDBLCLK | WM_LBUTTONDBLCLK => {
            DestroyWindow(hw);
            0
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            DestroyWindow(hw);
            0
        }
        WM_NCDESTROY => {
            WINDOWS.lock().unwrap().retain(|&p| p != hw as usize);
            let ptr = SetWindowLongPtrW(hw, GWLP_USERDATA, 0) as *mut PinState;
            if !ptr.is_null() {
                let st = Box::from_raw(ptr);
                if !st.bmp.is_null() {
                    DeleteObject(st.bmp);
                }
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}
