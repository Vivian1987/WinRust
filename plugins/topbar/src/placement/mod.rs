//! topbar: the work area and how windows fit around the bar.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    pub(super) static BAR_WORK: Cell<(i32, i32, i32, i32)> = const { Cell::new((-1, -1, -1, -1)) }; // last work area reserved by place()
    pub(super) static BAR_SCREEN: Cell<[i32; 4]> = const { Cell::new([0, 0, 0, 0]) }; // bar monitor when BAR_WORK was computed
    pub(super) static LAST_APPBAR: Cell<(u32, i32, i32, i32, i32)> = const { Cell::new((u32::MAX, 0, 0, 0, 0)) }; // last (edge, rect) sent via ABM_SETPOS
    pub(super) static DISPLAY_AT: Cell<u64> = const { Cell::new(0) }; // timestamp of last WM_DISPLAYCHANGE
    pub(super) static DRIFT_GATE: Cell<(u64, u32)> = const { Cell::new((0, 0)) }; // work-area drift correction budget (#312)
}

/// Reserves a strip on the bar's screen edge so maximized windows stay clear of it.
pub(super) unsafe fn place(hwnd: HWND) {
    apply_opacity(hwnd);
    let [mx, my, mr, mb] = barmon::rect();
    let (cx, cy) = (mr - mx, mb - my);
    // the bar has left another monitor: that monitor gets its whole work area back before the new one is reserved
    let old = BAR_SCREEN.get();
    if old[2] > old[0] && old != [mx, my, mr, mb] {
        set_work_area(RECT { left: old[0], top: old[1], right: old[2], bottom: old[3] });
    }
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = hwnd;
    // the reserved strip: the bar itself plus the dock's gap under it
    // the dock reserves nothing: maximized windows take the whole screen and the dock slides away over them
    // the macOS dock keeps its strip like a Mac's Dock: windows (maximized ones too) stop above it, nothing is covered
    // (or, with "full screen" chosen in Oxid's settings, floats over them: mac::fit_app then sizes the exceptions)
    let strip = if i18n::style::autohide() || (mac_dock() && mac::floats()) { 0 } else if mac_dock() { bar_h() + dock_gap() } else if dock() { 0 } else { bar_h() };
    if vert() {
        let left = i18n::style::side() == i18n::style::Side::Left;
        ab.uEdge = if left { ABE_LEFT } else { ABE_RIGHT };
        ab.rc = if left { RECT { left: mx, top: my, right: mx + strip, bottom: my + cy } } else { RECT { left: mx + cx - strip, top: my, right: mx + cx, bottom: my + cy } };
        SHAppBarMessage(ABM_QUERYPOS, &mut ab);
        if left { ab.rc.left = mx + sane_edge(ab.rc.left - mx, cx) } else { ab.rc.right = mx + cx - sane_edge(mx + cx - ab.rc.right, cx) }
        if left { ab.rc.right = ab.rc.left + strip } else { ab.rc.left = ab.rc.right - strip }
    } else if at_top() {
        ab.uEdge = ABE_TOP;
        ab.rc = RECT { left: mx, top: my, right: mx + cx, bottom: my + strip };
        SHAppBarMessage(ABM_QUERYPOS, &mut ab);
        ab.rc.top = my + sane_edge(ab.rc.top - my, cy);
        ab.rc.bottom = ab.rc.top + strip;
    } else {
        ab.uEdge = ABE_BOTTOM;
        ab.rc = RECT { left: mx, top: my + cy - strip, right: mx + cx, bottom: my + cy };
        SHAppBarMessage(ABM_QUERYPOS, &mut ab);
        ab.rc.bottom = my + cy - sane_edge(my + cy - ab.rc.bottom, cy);
        ab.rc.top = ab.rc.bottom - strip;
    }
    let ab_key = (ab.uEdge, ab.rc.left, ab.rc.top, ab.rc.right, ab.rc.bottom);
    if LAST_APPBAR.replace(ab_key) != ab_key {
        SHAppBarMessage(ABM_SETPOS, &mut ab);
    }
    // No explorer (rs-shell / rust-explorer): nobody handles appbars, so set the work area ourselves. Without it maximized
    // windows slide under the bar and, covering the whole monitor, count as "fullscreen" and hide the bar.
    // Also with Explorer: it does not always honour the appbar when its own taskbar is hidden (#89).
    let work = if vert() { if ab.uEdge == ABE_LEFT { RECT { left: ab.rc.right, top: my, right: mx + cx, bottom: my + cy } } else { RECT { left: mx, top: my, right: ab.rc.left, bottom: my + cy } } } else if at_top() { RECT { left: mx, top: ab.rc.bottom, right: mx + cx, bottom: my + cy } } else { RECT { left: mx, top: my, right: mx + cx, bottom: ab.rc.top } };
    BAR_SCREEN.set([mx, my, mr, mb]);
    BAR_WORK.set((work.left, work.top, work.right, work.bottom));
    set_work_area(work);
    let (x, w) = bar_x_w();
    // the dock has rounded corners, the other styles are a plain strip. DWM smooths them; a window region is a 1-bit mask
    // and left a staircase (#349), so the pill is only for Windows 10, which has no DWM rounding.
    // The glass style cuts its own corners into the picture (liquid.rs), so Windows must not round the window as well:
    // its smaller rounding and the shadow that comes with it showed as a faint second outline around the dock's ends.
    let corner: i32 = if mac() || (dock() && style().square()) { 1 } else if dock() { 2 } else { 0 }; // DWMWA_WINDOW_CORNER_PREFERENCE: square / round / default
    let dwm = DwmSetWindowAttribute(hwnd, 33, &corner as *const i32 as _, 4) == 0;
    mac_glass(hwnd);
    SetWindowRgn(hwnd, if dock() && !style().square() && !dwm { CreateRoundRectRgn(0, 0, w + 1, bar_h() + 1, bar_h(), bar_h()) } else { null_mut() }, 1);
    if vert() {
        SetWindowPos(hwnd, HWND_TOPMOST, bar_x(), my, bar_h(), cy, SWP_NOACTIVATE | SWP_NOZORDER);
    } else {
        // SWP_NOZORDER: the bar is topmost from its creation on. Raising it again here (this runs on every display change, which
        // a game switching into fullscreen causes) put it over the game and knocked that out of fullscreen, in a loop.
        SetWindowPos(hwnd, HWND_TOPMOST, x, bar_y(), w, bar_h(), SWP_NOACTIVATE | SWP_NOZORDER);
    }
    InvalidateRect(hwnd, null(), 0);
    second::sync();
}

/// The macOS style's frosted glass and hairline border on a bar or panel window, or neither in the other styles.
pub(crate) unsafe fn mac_glass(hwnd: HWND) {
    // the macOS style: a layered window with per-pixel alpha, its glass drawn by rust-glass (liquid.rs)
    if mac() {
        // square for Windows (DWMWCP_DONOTROUND): the corners are in the picture, and a window Windows rounds gets a
        // shadow and a clip of its own radius, which showed around the glass
        let square: i32 = 1;
        DwmSetWindowAttribute(hwnd, 33, &square as *const i32 as _, 4);
        liquid::adopt(hwnd);
        liquid::warm();
    } else if !GetPropW(hwnd, wide("liquid").as_ptr()).is_null() {
        liquid::release(hwnd);
        settings::apply_opacity(hwnd);
    }
    if mac() {
        i18n::style::set_glass(hwnd, 0, None);
        let none = 0xFFFF_FFFEu32; // DWMWA_COLOR_NONE: the glass draws its own rim
        DwmSetWindowAttribute(hwnd, 34, &none as *const u32 as _, 4);
    } else {
        i18n::style::set_glass(hwnd, 0, None);
        let none = 0xFFFF_FFFFu32; // DWMWA_COLOR_DEFAULT
        DwmSetWindowAttribute(hwnd, 34, &none as *const u32 as _, 4);
    }
}

/// How far from its screen edge the bar may sit after ABM_QUERYPOS (room left for other appbars). Explorer sometimes answers
/// with a far-off edge (a stale or huge appbar entry), and the work area then shrank to half the screen (#106): past a
/// quarter of the screen, or off it, the bar goes back to the edge.
pub(super) fn sane_edge(offset: i32, size: i32) -> i32 {
    if (0..=size / 4).contains(&offset) { offset } else { 0 }
}

pub(super) unsafe fn set_work_area(mut want: RECT) {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let mon = MonitorFromRect(&want, MONITOR_DEFAULTTONEAREST);
    GetMonitorInfoW(mon, &mut mi);
    let cur = mi.rcWork;
    let changed = (cur.left, cur.top, cur.right, cur.bottom) != (want.left, want.top, want.right, want.bottom);
    if changed {
        // SPIF_SENDCHANGE waits for every top-level window (took ~3 s, #94): set quietly and post the notice instead
        SystemParametersInfoW(SPI_SETWORKAREA, 0, &mut want as *mut _ as *mut _, 0);
        PostMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, SPI_SETWORKAREA as usize, 0);
    }
    // the desktop icon list too: with the bar on the top edge Explorer only keeps new icons (a file saved to the
    // Desktop) inside the work area when it knows it, otherwise they land behind the bar
    desk_icons::apply(want);
    let refit_all = DISPLAY_AT.get() != 0 && now_ms().saturating_sub(DISPLAY_AT.get()) < 2500;
    if changed || refit_all {
        let wf = WorkFit { mon, screen: mi.rcMonitor, old: cur, want, refit_all };
        EnumWindows(Some(fit_maximized), &wf as *const WorkFit as isize);
    }
}

fn cached_work((left, top, right, bottom): (i32, i32, i32, i32)) -> Option<RECT> {
    (left < right && top < bottom).then_some(RECT { left, top, right, bottom })
}

/// Restores the main bar's work area after Explorer overwrites it. If the bar's monitor changed, re-places the bar;
/// otherwise only re-asserts SPI_SETWORKAREA without re-sending ABM_SETPOS to Explorer (which can make Explorer
/// carve out its hidden taskbar edge again).
pub(super) unsafe fn fix_work_area_drift(hwnd: HWND) {
    if BAR_SCREEN.get() != barmon::rect() {
        place(hwnd);
        return;
    }
    if let Some(want) = cached_work(BAR_WORK.get()) {
        set_work_area(want);
    }
    // the other monitors too: after a restart Explorer's hidden secondary taskbars gave their strips back after our bars
    // had claimed theirs, and only the primary was put right, so maximized windows went under the side bars for good
    second::sync();
}

/// Explorer and display changes can reset the work area after the bar has already claimed its edge.
pub(super) unsafe fn work_area_drifted() -> bool {
    let Some(want) = cached_work(BAR_WORK.get()) else { return false };
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let hmon = MonitorFromRect(&want, MONITOR_DEFAULTTONEAREST);
    let main = (GetMonitorInfoW(hmon, &mut mi) != 0)
        .then_some(([want.left, want.top, want.right, want.bottom], [mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom]));
    second::drifted(main) // and every other monitor: a fullscreen app can reset one without touching the bar's (#601)
}

/// Explorer can insist on its own work area and answer every correction with another change: maximized windows then
/// resized without end (#312). Three corrections a minute, then Explorer's answer stays until the minute is over.
pub(super) fn drift_gate((start, n): (u64, u32), now: u64) -> ((u64, u32), bool) {
    if n == 0 || now.saturating_sub(start) > 60_000 { ((now, 1), true) } else { ((start, n.min(3) + 1), n < 3) }
}

pub(super) unsafe fn may_fix_drift() -> bool {
    let (next, ok) = drift_gate(DRIFT_GATE.get(), now_ms());
    DRIFT_GATE.set(next);
    ok
}

pub(super) fn reset_drift_gate() {
    DRIFT_GATE.set((0, 0));
}


mod fit;

use fit::fit_maximized;
pub(crate) use fit::{clamp_rect, workspace, fit_normal, fit_restored};
#[cfg(test)]
pub(crate) use fit::{frame_overhang, maximized_rect};

#[cfg(test)]
#[test]
fn negative_monitor_coordinates_are_not_an_empty_reservation() {
    assert!(cached_work((-1920, 40, 0, 1080)).is_some());
    assert!(cached_work((-1, -1, -1, -1)).is_none());
}
