//! Secondary monitor discovery, bar lifecycle, and work-area management.

use crate::*;
use super::*;
use super::wnd::proc;

/// The bar's rectangle on the monitor `m` in real pixels: the window is per-monitor aware.
pub(super) unsafe fn real_bar(m: [i32; 4]) -> [i32; 4] {
    let mon = MonitorFromPoint(POINT { x: (m[0] + m[2]) / 2, y: (m[1] + m[3]) / 2 }, MONITOR_DEFAULTTONEAREST);
    let ctx = SetThreadDpiAwarenessContext(PER_MONITOR_V2 as _);
    // asked as a per-monitor aware thread: a system-aware one is told the system DPI (96 here) for every monitor
    let (mut dx, mut dy) = (96u32, 96u32);
    GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let known = GetMonitorInfoW(mon, &mut mi) != 0;
    let scale = SCALE.replace(dx as f32 / 96.0);
    let h = height();
    SCALE.set(scale);
    SetThreadDpiAwarenessContext(ctx);
    if known {
        let r = mi.rcMonitor;
        bar_rect([r.left, r.top, r.right, r.bottom], h, at_top())
    } else {
        bar_rect(m, height(), at_top())
    }
}

/// Every monitor but the one that hosts the main bar.
pub unsafe fn others() -> Vec<[i32; 4]> {
    monitors().into_iter().map(|(m, ..)| m).collect()
}

/// The monitors that show one of Explorer's own taskbars (visible): their work area is Explorer's to reserve.
pub(super) unsafe fn taskbar_monitors() -> Vec<[i32; 4]> {
    tray().into_iter().filter(|&t| !t.is_null() && IsWindowVisible(t) != 0).filter_map(|t| {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(MonitorFromWindow(t, MONITOR_DEFAULTTONEAREST), &mut mi) != 0).then_some([mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom])
    }).collect()
}

/// Monitors other than the bar's own that get no WinRust bar and no visible Explorer taskbar, with their current work
/// area. Their work area must be the whole monitor: a stale smaller area would shrink their maximized windows.
pub(super) unsafe fn free_work_areas(barred: &[[i32; 4]]) -> Vec<([i32; 4], [i32; 4])> {
    let taskbars = taskbar_monitors();
    monitors().into_iter().map(|(m, w, _)| (m, w)).filter(|(m, _)| workarea::free_monitor(*m, barred, &taskbars)).collect()
}

/// The other monitors that get a bar: all but the displays without a taskbar. (monitor rect, current work area)
pub(super) unsafe fn with_bar() -> Vec<([i32; 4], [i32; 4])> {
    let list = hidden();
    monitors().into_iter().filter(|(.., dev)| !hidden_display(&list, dev)).map(|(m, w, _)| (m, w)).collect()
}

pub(super) type Monitor = ([i32; 4], [i32; 4], [u16; 32]);

/// Every monitor but the main bar's one: (monitor rect, current work area, GDI name).
pub(super) unsafe fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut mi: MONITORINFOEXW = zeroed();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut mi as *mut _ as *mut MONITORINFO) != 0 {
            let (r, w) = (mi.monitorInfo.rcMonitor, mi.monitorInfo.rcWork);
            let m = [r.left, r.top, r.right, r.bottom];
            if m != crate::barmon::rect() {
                (*(lp as *mut Vec<Monitor>)).push((m, [w.left, w.top, w.right, w.bottom], mi.szDevice));
            }
        }
        1
    }
    let mut v: Vec<Monitor> = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut _ as LPARAM);
    v
}

pub(super) fn height() -> i32 {
    if vert() { sc(BAR_H) } else { bar_h() }
}

/// True when the bar has to place itself again: some other monitor's work area is not what its bar reserves (#601).
/// `primary` is the primary monitor's (reserved, current) work area, `None` when it could not be read.
pub(crate) unsafe fn drifted(primary: Option<([i32; 4], [i32; 4])>) -> bool {
    let autohide = i18n::style::autohide();
    let bar_list = if enabled() { with_bar() } else { Vec::new() };
    let barred: Vec<[i32; 4]> = bar_list.iter().map(|&(m, _)| m).collect();
    let mut others: Vec<([i32; 4], [i32; 4], i32)> = bar_list
        .into_iter()
        .map(|(m, w)| {
            let strip = if autohide { 0 } else { let b = real_bar(m); b[3] - b[1] };
            (m, w, strip)
        })
        .collect();
    for (m, w) in free_work_areas(&barred) {
        others.push((m, w, 0)); // whole monitor: nothing reserves a strip there
    }
    workarea::drifted(primary, &others, at_top())
}

/// Creates, moves or removes the bars to match the monitors and settings. Called whenever the main bar is placed.
pub(crate) unsafe fn sync() {
    APPLIED.set(Some(hidden()));
    let want: Vec<[i32; 4]> = if enabled() { with_bar().into_iter().map(|(m, _)| m).collect() } else { Vec::new() };
    if bars().iter().map(|b| b.1).ne(want.iter().copied()) {
        release();
        let hi = GetModuleHandleW(null());
        let class = wide("topbar_second");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() });
        // per-monitor aware (see `at_monitor`): made in that context, at the monitor's real top left, placed in real pixels below
        let ctx = SetThreadDpiAwarenessContext(PER_MONITOR_V2 as _);
        let made = want.iter().map(|&m| {
            let at = real_bar(m);
            (CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, at[0], at[1], 1, 1, null_mut(), null_mut(), hi, null()), m)
        }).collect();
        SetThreadDpiAwarenessContext(ctx);
        BARS.set(made);
        for (w, _) in bars() {
            crate::drop_target::install(w);
        }
    }
    for (w, m) in bars() {
        apply_opacity(w);
        let b = real_bar(m);
        let ctx = SetThreadDpiAwarenessContext(PER_MONITOR_V2 as _);
        SetWindowPos(w, HWND_TOPMOST, b[0], b[1], b[2] - b[0], b[3] - b[1], SWP_NOACTIVATE);
        SetThreadDpiAwarenessContext(ctx);
        let strip = if i18n::style::autohide() { 0 } else { b[3] - b[1] };
        set_work_area(rect(work(m, strip, at_top())));
        InvalidateRect(w, null(), 0);
    }
    // Monitors without a WinRust bar and without a visible Explorer taskbar (the primary with the main bar on another
    // monitor and "A bar on every monitor" off, or a display set to have no taskbar): give them their whole area back.
    for (m, _) in free_work_areas(&want) {
        set_work_area(rect(m));
    }
    update(BAR.load(Relaxed) as HWND);
}

/// Hidden under a fullscreen window of its monitor, and with auto-hide while the pointer is away.
pub(crate) unsafe fn update(main: HWND) {
    let list = bars();
    if list.is_empty() {
        return;
    }
    let covered = fullscreen_monitors(main);
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    for (w, m) in list {
        let shown = IsWindowVisible(w) != 0;
        let b = real_bar(m);
        let edge = if at_top() { pt.y <= m[1] } else { pt.y >= m[3] - 1 };
        let over = pt.x >= b[0] && pt.x < b[2] && (edge || (shown && pt.y >= b[1] && pt.y < b[3]));
        let hides = match i18n::style::autohide_mode() {
            i18n::style::AutoHide::Always => true,
            i18n::style::AutoHide::Smart => front_covers(w, b),
            i18n::style::AutoHide::Off => false,
        };
        let show = !covered.contains(&m) && (!hides || over || fly::any_open());
        if show != shown {
            if show {
                SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            } else {
                ShowWindow(w, SW_HIDE);
            }
        }
    }
}

pub(crate) unsafe fn invalidate() {
    for (w, _) in bars() {
        InvalidateRect(w, null(), 0);
    }
}

/// Removes the bars and gives their strips back.
pub(crate) unsafe fn release() {
    for (w, _) in BARS.take() {
        crate::drop_target::uninstall(w);
        DestroyWindow(w);
    }
    restore_work_areas();
}

/// Also for `--restore`: a killed bar's strips are still reserved.
pub(crate) unsafe fn restore_work_areas() {
    for m in others() {
        set_work_area(rect(m));
    }
}

