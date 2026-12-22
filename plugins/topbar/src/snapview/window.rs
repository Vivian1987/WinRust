use super::*;

pub(super) struct Pmv2(DPI_AWARENESS_CONTEXT);

impl Pmv2 {
    pub(super) unsafe fn enter() -> Pmv2 {
        Pmv2(SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2))
    }
}

impl Drop for Pmv2 {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

/// The pointer, its monitor and that monitor's work area, in physical pixels.
unsafe fn here() -> Option<(POINT, RECT, RECT)> {
    let _pm = Pmv2::enter();
    let mut pt: POINT = zeroed();
    if GetCursorPos(&mut pt) == 0 {
        return None;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    (GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi) != 0).then_some((pt, mi.rcMonitor, mi.rcWork))
}

/// Where a drop of window `w` with the pointer where it is now would put it, in physical pixels (None: no snap).
pub(crate) unsafe fn edge_target(w: HWND) -> Option<(Edge, RECT)> {
    if crate::opt(crate::Opt::NoDragSnap) != 0 {
        return None;
    }
    let (pt, m, a) = here()?;
    decide(pt, m, a, GetWindowLongW(w, GWL_STYLE) as u32 & WS_THICKFRAME != 0, IsZoomed(w) != 0)
}

/// Puts window `w`'s rectangle on `r` (physical pixels), as the drop always has (the full rectangle, not the frame).
pub(crate) unsafe fn put(w: HWND, r: RECT) {
    let _pm = Pmv2::enter();
    SetWindowPos(w, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
}

thread_local! {
    pub(super) static PREVIEW: Cell<HWND> = const { Cell::new(null_mut()) };
    /// the dragged window and when its drag started (GetTickCount64)
    pub(super) static DRAG: Cell<Option<(isize, u64)>> = const { Cell::new(None) };
    static DWELL: Cell<Dwell> = const { Cell::new(Dwell { on: None }) };
    /// what the preview shows now: the window it sits under and the rectangle
    static SHOWN: Cell<Option<(isize, Rt)>> = const { Cell::new(None) };
}

/// The preview window, made once (per-monitor aware, click-through, never active, no taskbar button).
unsafe fn window() -> HWND {
    let p = PREVIEW.get();
    if !p.is_null() && IsWindow(p) != 0 {
        return p;
    }
    let _pm = Pmv2::enter();
    let cls = wide("winrust_snap_preview");
    let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: GetModuleHandleW(null()), lpszClassName: cls.as_ptr(), ..zeroed() };
    RegisterClassW(&wc); // fails harmlessly when already registered
    let p = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        cls.as_ptr(),
        null(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        wc.hInstance,
        null(),
    );
    if p.is_null() {
        return p;
    }
    SetLayeredWindowAttributes(p, 0, ALPHA, LWA_ALPHA);
    let round = DWMWCP_ROUND;
    DwmSetWindowAttribute(p, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as *const _, size_of::<i32>() as u32);
    PREVIEW.set(p);
    p
}

/// A window starts moving or resizing (EVENT_SYSTEM_MOVESIZESTART): watch it.
pub(crate) unsafe fn start(w: HWND) {
    let p = window();
    if p.is_null() {
        return;
    }
    hide(p);
    DRAG.set(Some((w as isize, GetTickCount64())));
    DWELL.set(Dwell::default());
    SetTimer(p, TIMER, TICK_MS, None);
}

/// The drag ended (or must be given up): the preview goes away and the watch stops.
pub(crate) unsafe fn stop() {
    DRAG.set(None);
    DWELL.set(Dwell::default());
    let p = PREVIEW.get();
    if !p.is_null() {
        KillTimer(p, TIMER);
        hide(p);
    }
}

pub(super) unsafe fn hide(p: HWND) {
    SHOWN.set(None);
    if IsWindowVisible(p) != 0 {
        ShowWindow(p, SW_HIDE);
    }
}

/// Is `w`'s thread still in its move/size loop?
pub(super) unsafe fn moving(w: HWND) -> bool {
    let tid = GetWindowThreadProcessId(w, null_mut());
    let mut gi: GUITHREADINFO = zeroed();
    gi.cbSize = size_of::<GUITHREADINFO>() as u32;
    tid != 0 && GetGUIThreadInfo(tid, &mut gi) != 0 && gi.flags & GUI_INMOVESIZE != 0
}

unsafe fn on_tick() {
    let Some((w, t0)) = DRAG.get() else { return stop() };
    let w = w as HWND;
    let now = GetTickCount64();
    let exists = IsWindow(w) != 0;
    if !alive(now.saturating_sub(t0), exists, exists && moving(w), exists && IsHungAppWindow(w) != 0) {
        return stop();
    }
    let target = if IsWindowVisible(w) != 0 { edge_target(w) } else { None };
    let mut d = DWELL.get();
    let r = tick(&mut d, target, now);
    DWELL.set(d);
    match r {
        Some(r) => show_at(w, r),
        None => hide(PREVIEW.get()),
    }
}

/// Shows the preview on `r` (physical pixels), just below window `w` in the z-order (topmost too when `w` is).
pub(crate) unsafe fn show_at(w: HWND, r: RECT) {
    let p = window();
    if p.is_null() || SHOWN.get() == Some((w as isize, t(r))) {
        return;
    }
    let _pm = Pmv2::enter();
    let topmost = |h: HWND| GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
    let top = topmost(w);
    // twice at most: one live run (not reproduced) left the preview below a topmost window without topmost itself
    for _ in 0..2 {
        if top != topmost(p) {
            SetWindowPos(p, if top { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        SetWindowPos(p, w, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
        if top == topmost(p) {
            break;
        }
    }
    if IsWindowVisible(p) == 0 {
        ShowWindow(p, SW_SHOWNOACTIVATE);
    }
    InvalidateRect(p, null(), 0);
    SHOWN.set(Some((w as isize, t(r))));
}

/// The Windows accent colour (COLORREF), or a neutral grey when DWM has none.
unsafe fn accent() -> u32 {
    let (mut c, mut opaque) = (0u32, 0);
    if DwmGetColorizationColor(&mut c, &mut opaque) == 0 {
        rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
    } else {
        rgb(128, 128, 128)
    }
}

unsafe fn paint(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(h, &mut cr);
    let fill = accent();
    let edge = mix(fill, rgb(255, 255, 255), 0.45);
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let (bw, rad) = ((2 * dpi / 96).max(1), 16 * dpi / 96);
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_INSIDEFRAME, bw, edge);
    let (ob, op) = (SelectObject(dc, brush as _), SelectObject(dc, pen as _));
    RoundRect(dc, cr.left, cr.top, cr.right, cr.bottom, rad, rad);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(brush as _);
    DeleteObject(pen as _);
    EndPaint(h, &ps);
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_TIMER if wp == TIMER => {
            on_tick();
            0
        }
        WM_PAINT => {
            paint(h);
            0
        }
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

