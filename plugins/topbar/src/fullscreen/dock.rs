use super::*;

use super::detect::{fullscreen_now, fs_settled};
pub(super) unsafe fn tray_in_use() -> bool {
    IsWindowVisible(TRAYFLY.get()) != 0 || IsWindowVisible(FindWindowW(wide("#32768").as_ptr(), null())) != 0
}

/// A window in the way of a bar at `bar` ([left, top, right, bottom]). Our file manager and the desktop share a class
/// and the desktop is as big as the screen, so those count only maximized.
pub(super) fn in_the_way(class: &str, zoomed: bool, win: [i32; 4], bar: [i32; 4]) -> bool {
    if matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "WinRustClip") {
        return false;
    }
    zoomed || (class != "RustExplorer" && win[0] < bar[2] && win[2] > bar[0] && win[1] < bar[3] && win[3] > bar[1])
}

/// Smart auto-hide: the foreground window on the bar's monitor is maximized or reaches under the bar (#458).
pub(crate) unsafe fn front_covers(bar_wnd: HWND, bar: [i32; 4]) -> bool {
    let fg = GetForegroundWindow();
    if fg.is_null() || fg == bar_wnd || IsIconic(fg) != 0 || IsWindowVisible(fg) == 0
        || MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != crate::barmon::hmon() {
        return false;
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 64).max(0) as usize;
    let mut r: RECT = zeroed();
    GetWindowRect(fg, &mut r);
    in_the_way(&String::from_utf16_lossy(&cls[..n]), IsZoomed(fg) != 0, [r.left, r.top, r.right, r.bottom], bar)
}

/// Where the shown main bar is.
pub(super) unsafe fn bar_area() -> [i32; 4] {
    if vert() {
        let left = crate::barmon::left();
        let x = if i18n::style::side() == i18n::style::Side::Left { left } else { left + crate::barmon::width() - bar_h() };
        [x, crate::barmon::top(), x + bar_h(), crate::barmon::top() + crate::barmon::height()]
    } else {
        let (x, w) = bar_x_w();
        [x, bar_top(), x + w, bar_top() + bar_h()]
    }
}

// Start is an explicit request to see the bar, even during the fullscreen settling delay.
pub(super) fn hide_for_fullscreen(fullscreen: bool, start_open: bool) -> bool {
    fullscreen && !start_open
}

/// The pointer is on the primary screen. `sw` / `sh` themselves count: when Windows scales coordinates for this process,
/// the last pixel at the right or bottom edge rounds up to them, and auto-hide never came back there (#1036).
fn on_primary(x: i32, y: i32, sw: i32, sh: i32) -> bool {
    x >= 0 && x <= sw && y >= 0 && y <= sh
}

#[cfg(test)]
#[test]
fn a_pointer_rounded_to_the_far_edge_is_still_on_the_screen() {
    assert!(on_primary(1365, 300, 1365, 768)); // 2047 of 2048 pixels seen at 150 %
    assert!(on_primary(600, 768, 1365, 768));
    assert!(!on_primary(1366, 300, 1365, 768));
    assert!(!on_primary(-1, 300, 1365, 768));
}

pub(super) unsafe fn fs_update(hwnd: HWND) {
    update_remote_fg(GetForegroundWindow());
    second::update(hwnd);
    let fs = hide_for_fullscreen(fs_settled(fullscreen_now(hwnd)), fly::is_open(fly::Kind::Start));
    // a fullscreen game keeps the screen: the pointer at the bottom edge does not bring the bar (games park it at the
    // edges all the time); Win opens Start, which brings the bar with it
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    // auto-hide: the bar leaves 2 s after the pointer does and comes back at the bottom edge (an open flyout keeps it)
    let now = now_ms();
    let [ml, mt, mr, mb] = crate::barmon::rect();
    let (sw, sh) = (mr - ml, mb - mt);
    let (left, top) = (ml, mt);
    let on_main = on_primary(pt.x - ml, pt.y - mt, sw, sh);
    let over = (on_main && if vert() {
        if i18n::style::side() == i18n::style::Side::Left { pt.x <= left || (pt.x < left + bar_h() && BAR_P.get() > 0.0) } else { pt.x >= left + sw - 1 || (pt.x >= left + sw - bar_h() && BAR_P.get() > 0.0) }
    } else if at_top() { pt.y <= top || (pt.y < top + bar_h() && BAR_P.get() > 0.0) } else { pt.y >= top + sh - 1 || (pt.y >= top + sh - bar_h() - dock_gap() && BAR_P.get() > 0.0) }) || shelf::under(pt);
    if mac_dock() {
        mac::fit_app(GetForegroundWindow()); // a window just maximized gets its app's height without waiting for the 1 s tick
    }
    let mac_cov = mac_dock() && mac::covered(hwnd);
    let hides = mac_cov || match i18n::style::autohide_mode() {
        i18n::style::AutoHide::Always => true,
        i18n::style::AutoHide::Smart => !fly::any_open() && front_covers(hwnd, bar_area()),
        i18n::style::AutoHide::Off => dock_covered(),
    };
    if fs || !hides || fly::any_open() || over || tray_in_use() {
        DESK_T.set(now);
    }
    // out of a full-screen app's way at once; auto-hide waits for the pointer to be gone a while
    let delay = if mac_cov { 250 } else { match opt(Opt::HideDelay) { 0 if mac_dock() => 500, 0 => 2000, ms => ms as u64 } }; // #321
    if mac_dock() && !vert() && !at_top() {
        let watch = !fs && hides;
        if watch && !EDGE.get().0 {
            SetTimer(hwnd, 44, 20, None);
        } else if !watch && EDGE.get().0 {
            KillTimer(hwnd, 44);
        }
        EDGE.set((watch, delay));
    } else if EDGE.get().0 {
        KillTimer(hwnd, 44);
        EDGE.set((false, 0));
    }
    let desk = !fs && hides && now.saturating_sub(DESK_T.get()) >= delay;
    if DESK_HIDE.swap(desk, Relaxed) != desk {
        bar_anim(hwnd);
    }
    if FULLSCREEN.swap(fs, Relaxed) != fs {
        island::wake(); // hides over a fullscreen app, comes back after it
        if fs {
            mac::corner_hide(); // at once: the screen's corner is the film's (its "leave full screen" is often there)
            fly::close_now();
            hide_tip(hwnd);
            thumbs::hide_preview();
        } else {
            // coming back: re-assert the appbar strip and the work area at once. A fullscreen app can leave the
            // work area reset on the way out (#601), and Explorer's answer to our last correction is then the
            // only word — with the drift gate quiet, maximized windows sat under the bar for up to a minute
            // (the "windows under the taskbar after a fullscreen video" report). One place() now, and the gate
            // is fresh for whatever Explorer answers with.
            reset_drift_gate();
            place(hwnd);
        }
        bar_anim(hwnd);
    }
    // the 250 ms watch is only needed while the pointer decides (auto-hide, dock, bar away); otherwise
    // the foreground event, ABN_FULLSCREENAPP and the 1 s tick call this
    let poll = i18n::style::autohide() || dock() || DESK_HIDE.load(Relaxed) || FS_OFF.get() != 0;
    if FS_POLL.replace(poll) != poll {
        if poll {
            SetTimer(hwnd, 3, 250, None);
        } else {
            KillTimer(hwnd, 3);
        }
    }
}

/// The dock is in the way of the window in front (one dragged down under it): it hides like over the
/// desktop and comes back when the pointer touches the bottom edge.
pub(super) unsafe fn dock_covered() -> bool {
    if !dock() || mac_dock() {
        return false;
    }
    let fg = GetForegroundWindow();
    // a maximized window never hides the dock (it could stay gone until the window was restored)
    if fg.is_null() || IsIconic(fg) != 0 || IsZoomed(fg) != 0 || fg == BAR.load(Relaxed) as HWND || fly::any_open() {
        return false;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(fg, &mut r);
    let (x, w) = bar_x_w();
    let top = crate::barmon::top() + crate::barmon::height() - bar_h() - dock_gap();
    r.bottom > top && r.right > x && r.left < x + w
}

/// A bar that should be on screen but is hidden or off its edge (a late display change at boot) is put back (#287).
pub(super) unsafe fn keep_in_place(hwnd: HWND) {
    let mut r: RECT = zeroed();
    GetWindowRect(hwnd, &mut r);
    // A content-fit bar has to take its new width even while it is slid away: with auto-hide "always" the bar is off
    // screen most of the time and no window event would re-place it, so it kept the width of an earlier content and
    // the row ran over the tray and the widget pills (#540). Never touch it over a fullscreen game.
    let wrong_height = vert() && r.bottom - r.top != crate::barmon::height();
    let wrong_width = !vert() && r.right - r.left != bar_x_w().1;
    if !FULLSCREEN.load(Relaxed) && (wrong_height || wrong_width) {
        place(hwnd);
        return;
    }
    if FULLSCREEN.load(Relaxed) || DESK_HIDE.load(Relaxed) || i18n::style::autohide_mode() == i18n::style::AutoHide::Always {
        return;
    }
    if BAR_P.get() < 1.0 {
        bar_anim(hwnd);
        return;
    }
    if IsWindowVisible(hwnd) == 0 || (r.left, r.top) != bar_pos() {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        place(hwnd);
    }
}

