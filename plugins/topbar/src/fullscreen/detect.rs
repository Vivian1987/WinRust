use super::*;

const FRONT_STABLE_MS: u64 = 200;

/// A full screen window that is minimized or hidden while another program's window holds the front has been left (Win key,
/// Win+D, the game stepped aside): no game mode switch looks like that, so the bar need not wait out the settling time.
/// `stable_ms` is how long that other window has held the front.
pub(crate) fn left_for_real(minimized: bool, other_program_in_front: bool, stable_ms: u64) -> bool {
    minimized && other_program_in_front && stable_ms >= FRONT_STABLE_MS
}

/// How long `fg` has held the front, when it is an ordinary shown window of another program than `w`.
unsafe fn front_of_another_program(w: HWND, fg: HWND) -> Option<u64> {
    let now = now_ms();
    let (was, since) = FS_FRONT.get();
    let since = if was == fg as isize {
        since
    } else {
        FS_FRONT.set((fg as isize, now));
        now
    };
    let (mut mine, mut theirs) = (0u32, 0u32);
    GetWindowThreadProcessId(w, &mut mine);
    GetWindowThreadProcessId(fg, &mut theirs);
    (!fg.is_null() && IsWindowVisible(fg) != 0 && IsIconic(fg) == 0 && theirs != mine).then(|| now.saturating_sub(since))
}

/// True when the foreground window covers whole the monitor of the bar (game, F11 video, presentation).
/// A maximized window does not: the bar's reserved strip keeps it below the bar.
pub(crate) unsafe fn fullscreen_now(bar: HWND) -> bool {
    fullscreen_monitors(bar).iter().any(|&m| m == crate::barmon::rect())
}

pub(super) fn quns_is_fullscreen(state: i32) -> bool {
    matches!(state, 2..=4) // QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE
}

/// True when Windows reports a fullscreen game, video, or presentation via `SHQueryUserNotificationState`.
pub(crate) unsafe fn quns_fullscreen() -> bool {
    let mut q = 0;
    windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut q) >= 0 && quns_is_fullscreen(q)
}

/// Does a fullscreen window keep its monitor while `fg` has the focus? Yes unless something else was brought up on that
/// very monitor: working on another screen does not end a video or a game on this one.
pub(crate) fn keeps_fullscreen(is_fg: bool, fg_is_desktop: bool, fg_on_its_monitor: bool) -> bool {
    is_fg || fg_is_desktop || !fg_on_its_monitor
}

/// Every monitor a fullscreen window covers: the foreground one's, and those of windows seen fullscreen that still are.
pub(crate) unsafe fn fullscreen_monitors(bar: HWND) -> Vec<[i32; 4]> {
    thread_local!(static HELD: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) });
    let now = fg_covers(bar);
    let fg = GetForegroundWindow();
    let mut cls = [0u16; 16];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 16).max(0) as usize;
    let desktop = fg.is_null() || fg == GetShellWindow() || matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW");
    let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    let mut found: Vec<[i32; 4]> = now.iter().map(|m| [m.left, m.top, m.right, m.bottom]).collect();
    HELD.with_borrow_mut(|held| {
        if now.is_some() && !fg.is_null() && !held.contains(&(fg as isize)) {
            held.push(fg as isize);
        }
        held.retain(|&h| {
            let w = h as HWND;
            let mut cloaked = 0u32;
            if IsWindow(w) == 0 || IsWindowVisible(w) == 0 || IsIconic(w) != 0 {
                return false;
            }
            DwmGetWindowAttribute(w, 14, &mut cloaked as *mut _ as *mut _, 4);
            let mon = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) == 0 { return false; }
            let m = mi.rcMonitor;
            let keep = cloaked == 0 && window_covers_monitor(w, m, GetWindowLongW(w, GWL_STYLE) as u32, IsZoomed(w) != 0) && keeps_fullscreen(w == fg, desktop, mon == fg_mon);
            if keep {
                found.push([m.left, m.top, m.right, m.bottom]);
            }
            keep
        });
    });
    found
}

/// The monitor the foreground window covers whole, if it covers one.
pub(super) unsafe fn fg_covers(bar: HWND) -> Option<RECT> {
    let fg = GetForegroundWindow();
    if fg.is_null() || fg == bar || IsWindowVisible(fg) == 0 {
        return None;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 { return None; }
    let m = mi.rcMonitor;
    // A fullscreen game brought back with Alt+Tab gets the foreground while still minimized and only then switches the screen
    // over: if the bar stayed on top then, the game lost fullscreen again. The window that was fullscreen counts as such
    // while it comes back, and so does any Direct3D game Windows itself reports as fullscreen.
    let mut quns = 0;
    if windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut quns) >= 0 && quns == 3 {
        return Some(m); // QUNS_RUNNING_D3D_FULL_SCREEN
    }
    if IsIconic(fg) != 0 {
        return (fg as isize == FS_WND.get()).then_some(m);
    }
    let mut cls = [0u16; 64];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 64).max(0) as usize;
    if matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "RustExplorer" | "WinRustClip" | "WinRustBarSettings") {
        return None; // the desktop itself is full size (rs-shell's desktop is a rust-explorer window; a file manager is never "fullscreen")
    }
    // a maximized window that fills the screen under the macOS dock is an app, not a game: the dock decides for itself.
    // Not one that dropped its whole frame, though: that is a browser's video or a player gone full screen
    let style = GetWindowLongW(fg, GWL_STYLE) as u32;
    let zoomed = IsZoomed(fg) != 0;
    let fs = window_covers_monitor(fg, m, style, zoomed) && !(zoomed && mac_dock() && mac::floats() && !bare(style));
    // Screen-capture tools keep their own full-screen overlay (topmost, borderless, usually a tool window) up while
    // the selection is made: the bar sliding away under it flickered (#224) and, for overlays held for the whole
    // capture, the bar sat the capture out and only came back ~1.5 s after it. Keep the bar in place for them.
    // Known exes first (portable builds rename the exe, so Sniplite is matched by its file-name prefix), then any
    // borderless topmost tool/layered window: a fullscreen game or video is neither while covering the screen.
    let exe = if fs { exe_of(fg).to_lowercase() } else { String::new() };
    let file = exe.rsplit('\\').next().unwrap_or("");
    let capture = file.starts_with("sniplite")
        || [
            "snippingtool.exe", "screenclippinghost.exe", "snipaste.exe", "pixpin.exe", "fscapture.exe",
            "greenshot.exe", "sharex.exe", "screentogif.exe", "flameshot.exe", "winshuncapture.exe",
            "picpick.exe",
        ].contains(&file);
    let exs = GetWindowLongW(fg, GWL_EXSTYLE) as u32;
    let overlay = exs & WS_EX_TOPMOST != 0
        && exs & WS_EX_APPWINDOW == 0
        && exs & (WS_EX_TOOLWINDOW | WS_EX_LAYERED) != 0;
    if capture || overlay {
        return None;
    }
    if fs {
        FS_WND.set(fg as isize);
    }
    fs.then_some(m)
}

/// A game switching into fullscreen leaves the screen without any foreground window for a moment, again and again until it
/// settles: the bar must not come back in that moment (it would land on top and knock the game out of fullscreen, which then
/// tries again, in a loop). So the bar returns only once fullscreen has been gone for 1.5 s without a break.
pub(super) unsafe fn fs_settled(now_fs: bool) -> bool {
    if now_fs {
        FS_OFF.set(0);
        return true;
    }
    if !FULLSCREEN.load(Relaxed) {
        return false;
    }
    if now_ms().saturating_sub(FS_LEFT.get()) < 1500 {
        FS_OFF.set(0);
        return false;
    }
    // the same window back with a frame (video left fullscreen) or gone: no game switching, no wait (#269)
    let w = FS_WND.get() as HWND;
    if !w.is_null() && (IsWindow(w) == 0 || (GetForegroundWindow() == w && IsIconic(w) == 0 && GetWindowLongW(w, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION)) {
        FS_OFF.set(0);
        return false;
    }
    // minimized or hidden, and another program's window has held the front for a moment: the user left it, no waiting (a
    // game that only switches modes keeps its window shown)
    let front = front_of_another_program(w, GetForegroundWindow());
    if !w.is_null() && left_for_real(IsIconic(w) != 0 || IsWindowVisible(w) == 0, front.is_some(), front.unwrap_or(0)) {
        FS_OFF.set(0);
        return false;
    }
    let now = now_ms();
    if FS_OFF.get() == 0 {
        FS_OFF.set(now);
    }
    if now.saturating_sub(FS_OFF.get()) < 1500 {
        return true;
    }
    FS_OFF.set(0);
    false
}

/// A window with no frame left at all, neither a title nor a sizing border. Maximized and as big as the monitor it is
/// an app in full screen: Chromium browsers and some players stay "maximized" when their video takes the screen,
/// and they take off both. An app that is frameless by design keeps the sizing border while it is merely maximized.
pub(crate) fn bare(style: u32) -> bool {
    style & WS_CAPTION != WS_CAPTION && style & WS_THICKFRAME == 0
}

unsafe fn window_covers_monitor(w: HWND, monitor: RECT, style: u32, zoomed: bool) -> bool {
    let mut outer: RECT = zeroed();
    if GetWindowRect(w, &mut outer) == 0 {
        return false;
    }
    covers_monitor(outer, monitor, style & WS_CAPTION == WS_CAPTION, zoomed, || {
        let mut client: RECT = zeroed();
        let mut origin = POINT { x: 0, y: 0 };
        if GetClientRect(w, &mut client) == 0 || ClientToScreen(w, &mut origin) == 0 {
            return None;
        }
        Some(RECT { left: origin.x, top: origin.y, right: origin.x + client.right, bottom: origin.y + client.bottom })
    })
}

/// A framed maximized window overhangs the monitor (#88). A windowed game can also place its
/// title bar above the screen, but in that case the client area itself covers the monitor.
pub(crate) fn covers_monitor(outer: RECT, monitor: RECT, caption: bool, zoomed: bool, client: impl FnOnce() -> Option<RECT>) -> bool {
    let covers = |r: RECT| r.left <= monitor.left && r.top <= monitor.top && r.right >= monitor.right && r.bottom >= monitor.bottom;
    if !covers(outer) || (caption && zoomed) {
        return false;
    }
    if caption && (outer.left < monitor.left - 1 || outer.top < monitor.top - 1) {
        return client().is_some_and(covers);
    }
    true
}

