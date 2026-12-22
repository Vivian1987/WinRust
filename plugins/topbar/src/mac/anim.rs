//! topbar: macOS dock magnification and bounce animations.

use super::*;

/// The apps on the dock, written down for Oxid's settings app when they change (it lists them for the exceptions).
pub(super) unsafe fn seen_apps() {
    thread_local! { static LAST: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) }; }
    let n = BTNS.with_borrow(|b| b.len());
    let mut v: Vec<(String, String)> = vec![];
    for i in 1..n {
        let Some((p, w, pin_id, stem)) = button_app(i) else { continue };
        let file = p.rsplit('\\').next().unwrap_or("").to_lowercase();
        if file.ends_with(".exe") && !is_host(&p) && !v.iter().any(|x| x.0 == file) {
            let name = real_name(&p, w, &pin_id);
            v.push((file, if name.is_empty() { stem } else { name }));
        }
    }
    if LAST.with_borrow(|l| *l != v) {
        i18n::style::set_dock_seen(&v);
        LAST.set(v);
    }
}

/// Once a second: when the window in front lies under the bar (or just left), the glass copies the screen again.
/// A maximized window never does: the bar keeps its own strip.
pub(crate) unsafe fn tick(hwnd: HWND) {
    let fg = GetForegroundWindow();
    let (mut over, mut at) = (false, [0; 4]);
    if !fg.is_null() && fg != hwnd && IsIconic(fg) == 0 && IsWindowVisible(fg) != 0 && IsWindowVisible(hwnd) != 0 {
        let (mut r, mut b): (RECT, RECT) = (zeroed(), zeroed());
        GetWindowRect(fg, &mut r);
        GetWindowRect(hwnd, &mut b);
        // a maximized window hangs over its edges by its (invisible) frame: that part does not count
        let frame = if IsZoomed(fg) != 0 {
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            let mon_left = if GetMonitorInfoW(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 { mi.rcMonitor.left } else { 0 };
            (mon_left - r.left).clamp(0, sc(16))
        } else {
            0
        };
        over = r.bottom - frame > b.top && r.top < b.bottom && r.right > b.left && r.left < b.right;
        at = [r.left, r.top, r.right, r.bottom];
    }
    // "fill the screen" switched, or the list of exceptions changed: the strip comes or goes, the windows follow
    thread_local! { static FIT: RefCell<Option<(bool, Vec<String>)>> = const { RefCell::new(None) }; }
    fit_app(fg);
    let now = (i18n::style::glass_cfg().fill, i18n::style::dock_apps());
    if FIT.with_borrow(|f| f.as_ref() != Some(&now)) {
        let first = FIT.replace(Some(now)).is_none();
        if !first {
            place(hwnd);
        }
        BTNS.with_borrow(|b| b.iter().flat_map(|b| &b.wins).for_each(|&w| fit_app(w)));
    }
    seen_apps();
    // what lies under the glass moves (a page scrolls): looked at again every other second (the setting: every one
    // to ten, or never), not while the bar is in use. The new look is blended in, not swapped (fade.rs).
    thread_local! { static AGE: Cell<u32> = const { Cell::new(0) }; }
    let age = AGE.get() + 1;
    AGE.set(age);
    let every = i18n::style::glass_cfg().look as u32;
    if over && every > 0 && age.is_multiple_of(every) && HOT.get() == NONE && !fly::any_open() {
        liquid::refresh(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
    corner_place(hwnd);
    // the bell's number: Windows is asked every few seconds (in a thread), the answer is counted here
    if i18n::style::glass_cfg().bell {
        thread_local! { static N: Cell<u32> = const { Cell::new(0) }; }
        let n = N.get();
        N.set(n + 1);
        if n % 5 == 1 {
            notif::refresh();
        }
        let count = notif::LIST.lock().map(|l| l.as_ref().map_or(0, |v| v.len())).unwrap_or(0);
        if NOTES.replace(count) != count {
            InvalidateRect(hwnd, null(), 0);
        }
    }
    let (was, was_at) = UNDER.replace((over, at));
    if over != was || (over && at != was_at) {
        liquid::refresh(hwnd);
        InvalidateRect(hwnd, null(), 0);
    }
}

/// An app starts (or asks for attention): its icon bounces until a window shows up (at most a few seconds).
pub(crate) unsafe fn bounce(key: isize, attention: bool) {
    BOUNCE.with_borrow_mut(|m| {
        m.entry(key).or_insert((now_ms(), attention));
    });
    let bar = BAR.load(Relaxed) as HWND;
    InvalidateRect(bar, null(), 0);
}

/// How high the icon of `key` is in its bounce now (0 = resting). `running`: its window is up, the launch bounce ends
/// with the hop it is in. With Windows' animation effects off the icon rests, bounce asked for or not.
pub(super) unsafe fn hop(key: isize, running: bool, attention: bool) -> f32 {
    const PERIOD: f32 = 420.0;
    if !winrust_common::motion::enabled() {
        BOUNCE.with_borrow_mut(|m| {
            m.remove(&key);
        });
        return 0.0;
    }
    let now = now_ms();
    if attention {
        BOUNCE.with_borrow_mut(|m| {
            m.entry(key).or_insert((now, true));
        });
    }
    let Some((t0, att)) = BOUNCE.with_borrow(|m| m.get(&key).copied()) else { return 0.0 };
    let t = now.saturating_sub(t0) as f32;
    let n = (t / PERIOD).floor();
    // a launch hops until the window shows (12 s at most); attention hops three times and rests, again while it flashes
    let over = if att { !attention && n >= 1.0 || n >= 3.0 } else { running && n >= 1.0 || t > 12_000.0 };
    if over {
        BOUNCE.with_borrow_mut(|m| m.remove(&key));
        if att && attention {
            // still flashing: a pause, then three more hops
            BOUNCE.with_borrow_mut(|m| m.insert(key, (now + 1600, true)));
        }
        return 0.0;
    }
    if t < 0.0 || now < t0 {
        return 0.0;
    }
    BUSY.set(true);
    let p = (t % PERIOD) / PERIOD;
    (std::f32::consts::PI * p).sin() * if att { 0.7 } else { 1.0 }
}
