//! topbar flyouts: window lifecycle, animation, and open/close triggers.

use super::*;

pub fn init(hi: HINSTANCE) {
    pinned_load();
    unsafe {
        let class = wide("topbar_fly");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
    }
}

/// Starts the fade-out of the open flyout (it stays as a ghost window until the fade ends).
pub fn close() {
    let h = FH.replace(null_mut());
    unsafe {
        close_pin_group(h, true);
        cancel_pin_drag(true);
    }
    match FLY.replace(None) {
        Some(Kind::Start) => start_changed(),
        Some(Kind::Menu) => { MPICK.take(); } // release a pin's shell context menu even on dismissal
        _ => {}
    }
    START_HW.store(0, Relaxed);
    READ_TARGET.store(0, Relaxed);
    if h.is_null() {
        return;
    }
    unsafe {
        // closed mid-drag (it lost the focus with the button held): the release never comes here, so the slider
        // would stay grabbed and the next click in a later flyout would end it (with the volume sound)
        if DRAG.replace(0) != 0 && GetCapture() == h {
            ReleaseCapture();
        }
        repaint_bar(); // the search pill drops the typed text
        kill_ghost();
        if winrust_common::motion::enabled() {
            GHOST.set((h, now_ms(), FIN.get()));
            KillTimer(h, 1);
            KillTimer(h, 2);
            SetTimer(h, 3, 15, None);
        } else {
            DestroyWindow(h); // with Windows' animation effects off there is no fade-out
        }
    }
}

/// Closes without the fade (another flyout replaces it, or a fullscreen app needs the screen).
pub fn close_now() {
    close();
    unsafe { kill_ghost() };
}

unsafe fn kill_ghost() {
    let (g, _, _) = GHOST.replace((null_mut(), 0, (0, 0)));
    if !g.is_null() {
        DestroyWindow(g);
    }
}

pub(super) fn opening_opacity(now: u64) -> f32 {
    if !winrust_common::motion::enabled() {
        return 1.0; // there at once with Windows' animation effects off
    }
    let t = (now.saturating_sub(T0.get()) as f32 / 220.0).min(1.0);
    1.0 - (1.0 - t).powi(3)
}

/// One frame of a flyout fade: opening rises up from the bar while fading in, closing fades out while sinking back down.
pub(super) unsafe fn anim_step(hw: HWND) {
    let now = now_ms();
    let (g, gt0, gpos) = GHOST.get();
    if crate::mac() {
        if hw == g {
            kill_ghost();
        } else {
            if hw == FH.get() {
                let (x, y) = FIN.get();
                SetWindowPos(hw, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            KillTimer(hw, 3);
        }
        return;
    }
    if !winrust_common::motion::enabled() {
        // Windows' animation effects off: no fade or rise, a flyout is at its place opaque at once
        if hw == g {
            kill_ghost();
        } else if hw == FH.get() {
            let (x, y) = FIN.get();
            SetLayeredWindowAttributes(hw, 0, 255, LWA_ALPHA);
            SetWindowPos(hw, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            KillTimer(hw, 3);
        } else {
            KillTimer(hw, 3);
        }
        return;
    }
    if hw == g {
        let t = (now.saturating_sub(gt0) as f32 / 150.0).min(1.0);
        let q = t * t;
        SetLayeredWindowAttributes(hw, 0, ((1.0 - q) * 255.0) as u8, LWA_ALPHA);
        SetWindowPos(hw, null_mut(), gpos.0, gpos.1 + (q * sc(10) as f32) as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if t >= 1.0 {
            kill_ghost();
        }
    } else if hw == FH.get() {
        let p = opening_opacity(now);
        SetLayeredWindowAttributes(hw, 0, (p * 255.0) as u8, LWA_ALPHA);
        let (x, y) = FIN.get();
        SetWindowPos(hw, null_mut(), x, y + ((1.0 - p) * sc(14) as f32) as i32, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        if now.saturating_sub(T0.get()) >= 220 {
            KillTimer(hw, 3);
        }
    } else {
        KillTimer(hw, 3);
    }
}

/// toggle() for a click on the panel's own bar button. The click can deactivate the panel first (closing it), and a
/// plain toggle then opened it again with its animation (#140): a panel of this kind closed that way just now stays closed.
pub fn toggle_click(k: Kind) {
    let (dk, t) = DEACT.replace((None, 0));
    // the island's month closed by this click is not this button's panel: the bar's clock opens the whole calendar
    let island_month = k == Kind::Cal && CAL_MINI.get();
    if dk == Some(k) && !island_month && unsafe { now_ms() }.saturating_sub(t) < 400 {
        return;
    }
    toggle(k);
}

/// What is typed into Start's search while it is open: the bar's search pill shows it (#228).
pub(crate) fn typed() -> Option<String> {
    (FLY.get() == Some(Kind::Start)).then(|| QUERY.with_borrow(|q| q.clone()))
}

/// Puts the just opened Start panel over the bar's search pill, its left edge at screen `x` (#228).
pub(crate) fn move_over_pill(x: i32) {
    unsafe {
        at_main_bar(|mon, sys_mon| {
            let x = map_coord(x, sys_mon[0], sys_mon[2], mon[0], mon[2]);
            let x = x.min(mon[2] - sc(size(Kind::Start).0) - sc(8)).max(mon[0] + sc(8));
            let y = FIN.get().1;
            FIN.set((x, y));
            let rise = if crate::mac() || !winrust_common::motion::enabled() { 0 } else { sc(14) };
            SetWindowPos(FH.get(), null_mut(), x, y + rise, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        });
    }
}

// Re-evaluate visibility after the flyout transition, even if the fullscreen poll is asleep.
/// `--preview start` with OXID_PREVIEW_TYPE: Start as it is with `q` typed.
pub(crate) unsafe fn preview_type(q: &str) {
    QUERY.set(q.to_string());
    ime::reset_query_caret();
    QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
    InvalidateRect(FH.get(), null(), 0);
}

pub(super) fn start_changed() {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        unsafe { PostMessageW(bar, START_CHANGED, 0, 0) };
    }
}

pub(super) unsafe fn repaint_bar() {
    InvalidateRect(crate::BAR.load(Relaxed) as HWND, null(), 0);
}

pub fn toggle(k: Kind) {
    if k == Kind::Cal && CAL_MINI.replace(false) && FLY.get() == Some(Kind::Cal) {
        close(); // the island's month is open: the bar's clock asks for the whole calendar instead
    }
    open_panel(k, None);
}

/// The calendar as the month alone (no reminders, no notifications), centred under screen x `cx` with its top at screen
/// y `top`: a click on the island's date opens it, and a second one closes it.
pub(crate) fn toggle_month(cx: i32, top: i32) {
    if month_only() && unsafe { IsWindow(FH.get()) } != 0 {
        return close();
    }
    if is_open(Kind::Cal) {
        close(); // the whole calendar, from the bar's clock: the month takes its place
    }
    CAL_MINI.set(true);
    open_panel(Kind::Cal, None);
    if !is_open(Kind::Cal) {
        CAL_MINI.set(false);
        return;
    }
    unsafe {
        at_main_bar(|mon, sys_mon| {
            let cx = map_coord(cx, sys_mon[0], sys_mon[2], mon[0], mon[2]);
            let top = map_coord(top, sys_mon[1], sys_mon[3], mon[1], mon[3]);
            let w = sc(size(Kind::Cal).0);
            let x = (cx - w / 2).min(mon[2] - w - sc(8)).max(mon[0] + sc(8));
            FIN.set((x, top));
            FIN_TOP.set(true);
            let rise = if crate::mac() || !winrust_common::motion::enabled() { 0 } else { sc(14) };
            SetWindowPos(FH.get(), null_mut(), x, top + rise, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        });
    }
}

/// A standalone preview has no sign-in scan. Prepare the hidden flyout in
/// parallel with that scan, but always finish loading before its first paint.
pub fn preview_start(mut catalog: Option<std::thread::JoinHandle<()>>) {
    if catalog.is_none() { load_apps(); }
    if crate::mac() {
        // Glass sizes the window by its favorites, which need the catalog.
        if let Some(job) = catalog.take() { job.join().unwrap(); }
    }
    open_panel(Kind::Start, catalog);
}

/// Window region for the Win7 Start panel: rounded corners on the screen side, square corners where it sits on the bar.
pub(super) unsafe fn start_region(w: i32, h: i32) -> HRGN {
    let rad = rr(12).max(2);
    let round = CreateRoundRectRgn(0, 0, w + 1, h + 1, rad * 2, rad * 2);
    let square = if at_top() { CreateRectRgn(0, 0, w + 1, rad) } else { CreateRectRgn(0, h - rad, w + 1, h + 1) };
    let out = CreateRectRgn(0, 0, 0, 0);
    CombineRgn(out, round, square, RGN_OR);
    DeleteObject(round);
    DeleteObject(square);
    out
}

