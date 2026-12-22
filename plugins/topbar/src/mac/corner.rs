//! topbar: macOS dock hot-corner and window overlap helpers.

use super::*;

pub(super) static CORNER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub(super) unsafe extern "system" fn corner_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONUP => {
            let (down, up) = winrust_common::desktop::toggle_report();
            liquid::note(&format!("corner click: minimized {down}, restored {up}"));
            0
        }
        WM_MOUSEACTIVATE => 3, // MA_NOACTIVATE: the click takes the focus from nobody
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// The corner is there whenever the dock is up, over the desktop and over an app alike (a maximized one that reaches
/// under the dock too: "show the desktop" is wanted most from inside an app). Only full screen keeps it away.
pub(crate) fn corner_wanted(full_screen: bool, dock_up: bool, dock: bool, picking: bool) -> bool {
    dock && dock_up && !full_screen && !picking
}

pub(crate) unsafe fn corner_hide() {
    let c = CORNER.load(Relaxed) as HWND;
    if !c.is_null() {
        ShowWindow(c, SW_HIDE);
    }
}

/// Puts the corner where it belongs (made on first use): right of the bar, in the strip the bar keeps free. Hidden
/// while something fills the whole screen (a film, a game): its corner is its own.
pub(crate) unsafe fn corner_place(bar: HWND) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, RegisterClassW, SetLayeredWindowAttributes, LWA_ALPHA, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP};
    let mut c = CORNER.load(Relaxed) as HWND;
    if c.is_null() {
        let class = wide("topbar-corner");
        let inst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(corner_proc);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        wc.hbrBackground = GetStockObject(BLACK_BRUSH) as _;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        c = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, class.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), inst, null());
        if c.is_null() {
            return;
        }
        SetLayeredWindowAttributes(c, 0, 1, LWA_ALPHA);
        CORNER.store(c as isize, Relaxed);
    }
    let (ml, mt, sw, sh) = (crate::barmon::left(), crate::barmon::top(), crate::barmon::width(), crate::barmon::height());
    // the bar's own test (it is out of the way then too), and a look of its own: the bar's settles for a moment
    // first, and a click in that moment would be the film's
    let full = crate::FULLSCREEN.load(Relaxed) || crate::fullscreen_now(bar);
    let mut b: RECT = zeroed();
    GetWindowRect(bar, &mut b);
    // Not while a region of the screen is being picked either: the corner was raised over the dimmed screen again
    // every second, so a selection begun in it (the dock's right end, say) showed the desktop instead.
    if !corner_wanted(full, IsWindowVisible(bar) != 0, crate::mac_dock(), crate::clip::running()) {
        ShowWindow(c, SW_HIDE);
        return;
    }
    let w = sc(72).min(ml + sw - b.right - sc(2)).max(sc(5));
    let h = (mt + sh - b.top + sc(2)).clamp(sc(20), sc(90));
    // it is topmost from its creation on: once shown it keeps its place in the order, as the bar does, instead of
    // climbing over whatever came up since (a screen capture's overlay, a menu)
    let keep = if IsWindowVisible(c) != 0 { SWP_NOZORDER } else { 0 };
    SetWindowPos(c, HWND_TOPMOST, ml + sw - w, mt + sh - h, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW | keep);
}

/// Apps may reach under the dock: "fill the screen" is chosen, or some apps are set to. The dock keeps no strip of
/// the screen then, because Windows lets a maximized window be made smaller than the work area but never larger:
/// everything fills, and fit_app shortens the windows that are to stop above the dock.
pub(crate) fn floats() -> bool {
    i18n::style::glass_cfg().fill || !i18n::style::dock_apps().is_empty()
}

/// This window's app takes the whole screen when maximized (the setting, turned around for the apps in dock-apps.txt).
pub(super) unsafe fn fills(w: HWND) -> bool {
    let exe = exe_of(w);
    let name = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
    i18n::style::glass_cfg().fill != (!name.is_empty() && i18n::style::dock_apps().contains(&name))
}

/// The frame a maximized window of this bar's screen hangs over the edges by, None for any other window.
pub(super) unsafe fn zoomed_here(w: HWND) -> Option<(RECT, i32)> {
    if IsWindowVisible(w) == 0 || IsIconic(w) != 0 || IsZoomed(w) == 0 {
        return None;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(w, &mut r);
    let (ml, mt) = (crate::barmon::left(), crate::barmon::top());
    let frame = ml - r.left;
    ((0..=sc(16)).contains(&frame) && r.right == ml + crate::barmon::width() + frame && r.top == mt - frame).then_some((r, frame))
}

/// A maximized window gets the height its app is set to: the whole screen, or down to the dock. Only the size
/// changes, as when the work area changes: the window stays maximized.
pub(crate) unsafe fn fit_app(w: HWND) {
    if !crate::mac_dock() || i18n::style::autohide() || !floats() || IsHungAppWindow(w) != 0 {
        return;
    }
    let Some((r, frame)) = zoomed_here(w) else { return };
    if crate::bare(GetWindowLongW(w, GWL_STYLE) as u32) {
        return; // in full screen (a video): never cut down to the dock
    }
    let sh = crate::barmon::height();
    let want = if fills(w) { sh } else { sh - bar_h() - dock_gap() } + frame;
    let bottom = crate::barmon::top() + want;
    if (r.bottom - bottom).abs() > 1 {
        SetWindowPos(w, null_mut(), 0, 0, r.right - r.left, bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// The dock lies over an app that fills the screen and is set to get out of its way: the topmost window that
/// reaches under the dock is such a maximized one.
pub(crate) unsafe fn covered(bar: HWND) -> bool {
    if !floats() || i18n::style::glass_cfg().float || i18n::style::autohide() {
        return false;
    }
    app_under(bar)
}

/// The topmost window that reaches under the dock is an app that fills the screen (maximized and set to, or snapped
/// to a side): what shows around the dock is the app, not the desktop.
pub(crate) unsafe fn app_under(bar: HWND) -> bool {
    use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
    let (ml, mw, mt, mh) = (crate::barmon::left(), crate::barmon::width(), crate::barmon::top(), crate::barmon::height());
    let (sw, sh) = (ml + mw, mt + mh);
    let top = mt + mh - bar_h() - dock_gap();
    let (x, bw) = bar_x_w();
    let mut w = GetTopWindow(null_mut());
    let mut left = 400; // never the whole list: the answer is near the top
    while !w.is_null() && left > 0 {
        left -= 1;
        let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
        let mut r: RECT = zeroed();
        let mut cloak = 0u32;
        if w != bar && IsWindowVisible(w) != 0 && IsIconic(w) == 0 && ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) == 0 && GetWindowRect(w, &mut r) != 0 && r.bottom > top + sc(4) && r.right > x && r.left < x + bw && r.top < sh && r.left < sw {
            DwmGetWindowAttribute(w, 14, &mut cloak as *mut u32 as _, 4); // DWMWA_CLOAKED: another desktop's, or a sleeping store app's
            if cloak == 0 {
                let mut cls = [0u16; 32];
                let n = GetClassNameW(w, cls.as_mut_ptr(), 32).max(0) as usize;
                if matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW" | "RustExplorer") {
                    return false; // the desktop
                }
                // a maximized app that fills the screen, or a window snapped to a side (it runs the screen's whole height)
                return match zoomed_here(w) {
                    Some(_) => fills(w),
                    None => IsZoomed(w) == 0 && r.top >= -sc(16) && r.top <= sc(2) && r.bottom >= sh && r.bottom <= sh + sc(16),
                };
            }
        }
        w = GetWindow(w, GW_HWNDNEXT);
    }
    false
}
