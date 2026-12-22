use super::*;

pub(crate) fn frame_overhang(style: u32, r: RECT, old: RECT, sys_fx: i32, sys_fy: i32) -> (i32, i32) {
    if style & WS_THICKFRAME == 0 {
        return (0, 0);
    }
    if r.left >= old.left && r.top >= old.top && r.right <= old.right && r.bottom <= old.bottom {
        return (0, 0);
    }
    (sys_fx, sys_fy)
}

/// Target rectangle for an already-maximized window when the work area moves from `old` to `want`: trims edges that
/// now overhang `want`, and expands edges that `want` released (or all four edges right after a display change).
pub(crate) fn maximized_rect(r: RECT, old: RECT, want: RECT, fx: i32, fy: i32, refit_all: bool) -> RECT {
    let (wl, wt, wr, wb) = (want.left - fx, want.top - fy, want.right + fx, want.bottom + fy);
    RECT {
        left: if r.left < wl || (r.left > wl && (want.left < old.left || refit_all)) { wl } else { r.left },
        top: if r.top < wt || (r.top > wt && (want.top < old.top || refit_all)) { wt } else { r.top },
        right: if r.right > wr || (r.right < wr && (want.right > old.right || refit_all)) { wr } else { r.right },
        bottom: if r.bottom > wb || (r.bottom < wb && (want.bottom > old.bottom || refit_all)) { wb } else { r.bottom },
    }
}

/// A window that was already maximized keeps its old bounds when the work area shrinks or grows back (e.g. after
/// Explorer briefly reserves its hidden taskbar edge on a display resolution switch): resize it without restoring.
pub(super) unsafe extern "system" fn fit_maximized(h: HWND, lp: isize) -> i32 {
    let wf = &*(lp as *const WorkFit);
    // the work area belongs to one monitor: a window maximized on another one would be cut to a sliver
    if IsWindowVisible(h) == 0 || IsZoomed(h) == 0 || IsHungAppWindow(h) != 0 || MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) != wf.mon {
        return 1;
    }
    let mut r: RECT = zeroed();
    if GetWindowRect(h, &mut r) == 0 {
        return 1;
    }
    let style = GetWindowLongW(h, GWL_STYLE) as u32;
    if covers_monitor(r, wf.screen, style & WS_CAPTION == WS_CAPTION, true, || None) {
        return 1; // borderless fullscreen window with WS_MAXIMIZE set: leave it alone
    }
    let pad = GetSystemMetrics(SM_CXPADDEDBORDER);
    let (fx, fy) = frame_overhang(style, r, wf.old, GetSystemMetrics(SM_CXFRAME) + pad, GetSystemMetrics(SM_CYFRAME) + pad);
    let n = maximized_rect(r, wf.old, wf.want, fx, fy, wf.refit_all);
    if (n.left, n.top, n.right, n.bottom) != (r.left, r.top, r.right, r.bottom) && n.right > n.left && n.bottom > n.top {
        SetWindowPos(h, null_mut(), n.left, n.top, n.right - n.left, n.bottom - n.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
    fit_normal(h);
    1
}

/// Shrink `n` (a restore rectangle) into `work`, keeping it as large as still fits. Returns true if it changed.
pub(crate) fn clamp_rect(n: &mut RECT, work: RECT) -> bool {
    let maxw = work.right - work.left;
    let maxh = work.bottom - work.top;
    let nw = (n.right - n.left).min(maxw);
    let nh = (n.bottom - n.top).min(maxh);
    let x = n.left.max(work.left).min(work.right - nw);
    let y = n.top.max(work.top).min(work.bottom - nh);
    if (n.left, n.top, n.right, n.bottom) == (x, y, x + nw, y + nh) {
        return false;
    }
    *n = RECT { left: x, top: y, right: x + nw, bottom: y + nh };
    true
}

/// `rcNormalPosition` is in workspace coordinates: shifted by what bars take on the top and left.
pub(crate) fn workspace(work: RECT, monitor: RECT) -> RECT {
    let (dx, dy) = (work.left - monitor.left, work.top - monitor.top);
    RECT { left: work.left - dx, top: work.top - dy, right: work.right - dx, bottom: work.bottom - dy }
}

/// A window maximized while the work area was the whole monitor keeps that size as its restore rectangle, so
/// restoring it later leaves it past the screen edge and under the bar (#268). Clamp a maximized window's normal
/// placement into its monitor's work area; the next restore then lands inside it. Only maximized windows: a
/// borderless fullscreen game or a window spanning monitors is not zoomed and is left alone.
pub(crate) unsafe fn fit_normal(w: HWND) {
    if IsWindowVisible(w) == 0 || IsIconic(w) != 0 || IsZoomed(w) == 0 || IsHungAppWindow(w) != 0 {
        return;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    let mut wp: WINDOWPLACEMENT = zeroed();
    wp.length = size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(w, &mut wp) == 0 {
        return;
    }
    if clamp_rect(&mut wp.rcNormalPosition, workspace(mi.rcWork, mi.rcMonitor)) {
        wp.showCmd = 8; // SW_SHOWNA: SW_SHOWMAXIMIZED would steal the focus
        wp.flags |= 4; // WPF_ASYNCWINDOWPLACEMENT: a busy app must not stall the bar
        let _ = SetWindowPlacement(w, &wp);
    }
}

/// A window restored from maximized keeps the maximized frame (the monitor plus its invisible resize border), which
/// leaves it past the screen edge and under the bar (#268); being restored, fit_normal no longer sees it. Shrink exactly
/// that shape to the work area: larger than the monitor on both axes but by no more than the border. A window spanning
/// monitors or one genuinely larger is much bigger and left alone.
pub(crate) unsafe fn fit_restored(w: HWND) {
    let framed = GetWindowLongW(w, GWL_STYLE) as u32 & (WS_CAPTION | WS_THICKFRAME) == WS_CAPTION | WS_THICKFRAME;
    if !framed || IsWindowVisible(w) == 0 || IsIconic(w) != 0 || IsZoomed(w) != 0 || IsHungAppWindow(w) != 0 {
        return;
    }
    let mut r: RECT = zeroed();
    if GetWindowRect(w, &mut r) == 0 {
        return;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    let (ww, wh) = (r.right - r.left, r.bottom - r.top);
    let (mw, mh) = (mi.rcMonitor.right - mi.rcMonitor.left, mi.rcMonitor.bottom - mi.rcMonitor.top);
    if ww < mw + 8 || wh < mh + 8 || ww > mw + 32 || wh > mh + 32 {
        return;
    }
    let work = mi.rcWork;
    SetWindowPos(w, null_mut(), work.left, work.top, work.right - work.left, work.bottom - work.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
}

