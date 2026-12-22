//! topbar: Dynamic Island state queries, sizing, spring physics, and button layout.

use super::*;

impl State {
    pub(super) fn flash(&mut self, glyph: &'static str, text: String, level: i32, ms: u64) {
        self.hud = Some(Hud { glyph, text, level, until: now() + ms });
        self.dirty = true;
    }
}

pub(super) fn on() -> bool {
    crate::opt(Opt::Island) != 0
}
pub(super) fn notch() -> bool {
    crate::opt(Opt::IslandNotch) != 0
}
/// What is left at rest: 0 the line, 1 nothing, 2 a pill with the clock.
pub(super) fn rest_mode() -> u32 {
    crate::opt(Opt::IslandRest).min(2)
}
/// It shows changes by itself.
pub(super) fn hud_on() -> bool {
    on() && crate::opt(Opt::IslandQuiet) == 0
}
pub(super) fn media() -> Option<crate::quick::Media> {
    crate::quick::MEDIA.lock().ok().and_then(|m| m.clone())
}
pub(super) fn now() -> u64 {
    unsafe { GetTickCount64() }
}

/// A fullscreen game, video or presentation, as Windows itself reports it (QUNS_BUSY / D3D fullscreen / presentation).
/// Not the bar's own rule: a maximized app must never hide the island.
/// Asked at most twice a second (it is not free, and every animation frame wants it).
pub(super) unsafe fn fullscreen_app() -> bool {
    if crate::opt(Opt::IslandFullscreen) != 0 {
        return false; // asked to stay over games and videos too
    }
    // the bar's own look at the window in front comes first: Windows' answer below needs Explorer's taskbar, which is
    // not there under WinRust (it then says nothing at all, and the island stood over videos and games)
    if FULLSCREEN.load(Relaxed) {
        return true;
    }
    thread_local! { static FS: Cell<(u64, bool)> = const { Cell::new((0, false)) }; }
    let (at, v) = FS.get();
    if now().saturating_sub(at) < 500 {
        return v;
    }
    let v = crate::quns_fullscreen();
    FS.set((now(), v));
    v
}

/// Does the open island stay open? `over`: the pointer is on it; `quiet`: ms since the pointer last moved there, or
/// since it left; `pinned`: a click asked to keep it. Nothing keeps it open for good.
pub(crate) fn stays_open(over: bool, quiet: u64, pinned: bool) -> bool {
    quiet < if pinned { PIN_MS } else if over { IDLE_MS } else { GRACE_MS }
}

/// Which size the island wants now. Pure, so the rules have tests. `open`: the pointer opened it or a click keeps it
/// open; `hud`: it has a change to show; `rest`: the setting (rest_mode); `covered`: a maximized window is under it.
pub(crate) fn target(open: bool, hud: bool, rest: u32, timer: bool, covered: bool, stats: bool) -> Size {
    if open {
        Size::Expanded
    } else if hud {
        Size::Hud
    } else if timer {
        Size::Compact // its countdown: the user asked for it
    } else if stats && !covered {
        Size::Compact // the stats live in the clock pill, whatever is left at rest
    } else {
        match rest {
            1 => Size::Hidden,
            2 if !covered => Size::Compact,
            _ => Size::Nub, // also the clock pill over a maximized window: it would sit on the title bar or the tabs
        }
    }
}

pub(super) fn dims(s: Size, wide: bool, has_media: bool) -> (f32, f32) {
    let (w, h) = match s {
        Size::Hidden => (NUB.0, 2.0),
        Size::Nub => NUB,
        Size::Compact if wide => COMPACT_WIDE,
        Size::Compact if stats() => COMPACT_STATS,
        Size::Compact => COMPACT,
        Size::Hud => HUD,
        Size::Expanded if has_media => EXPANDED,
        Size::Expanded => EXPANDED_IDLE,
    };
    // the notch's extra height is for what it shows; the line at rest stays as thin as it is
    (w, h + if notch() && !matches!(s, Size::Hidden | Size::Nub) { NOTCH_EXTRA } else { 0.0 })
}

/// One step of a critically-damped-ish spring toward `to` (Apple's island overshoots a touch: so does this).
pub(crate) fn spring(mut x: f32, mut v: f32, to: f32, dt: f32) -> (f32, f32) {
    const K: f32 = 700.0; // stiffness: open / close in about a quarter second
    const D: f32 = 48.0; // damping: a hint of overshoot
    // small fixed sub-steps: a late frame (50 ms) must not make the spring blow up
    let n = (dt / 0.004).ceil().max(1.0) as u32;
    let h = dt / n as f32;
    for _ in 0..n {
        v += (K * (to - x) - D * v) * h;
        x += v * h;
    }
    (x, v)
}

/// The window's top-left y in screen px: under a bar at the top, else at the screen edge (a notch touches it).
pub(super) unsafe fn top_y() -> i32 {
    edge_y() + if notch() { 0 } else { sc(TOP_GAP as i32) }
}

/// The y the island's zone starts at: the screen's top edge, or the lower edge of a bar that is there.
pub(super) unsafe fn edge_y() -> i32 {
    crate::barmon::top() + if at_top() { bar_h() } else { 0 }
}

/// The open island's buttons, in window px. With a player: its position line and previous, play / pause, next at the
/// left of the bottom row. Always: mute, the next sound output, a screenshot and the timer (wider while it runs: it
/// shows the time left) at the right, in the bottom row with a player and beside the clock without one. Without a player
/// the date line under the clock (`date_w` px wide, 0 when it is not drawn) opens the month; it stops short of the battery.
pub(crate) fn buttons(w: i32, h: i32, has_media: bool, timer: bool, date_w: i32) -> Vec<(RECT, Btn)> {
    let mut v = Vec::with_capacity(9);
    if !has_media && date_w > 0 {
        let cy = h - sc(19);
        v.push((RECT { left: sc(9), top: cy - sc(12), right: (sc(25) + date_w).min(w - sc(104)), bottom: cy + sc(12) }, Btn::Date));
    }
    let cy = h - sc(if has_media { 22 } else { 57 });
    let sq = |x: i32, d: i32| RECT { left: x, top: cy - d / 2, right: x + d, bottom: cy - d / 2 + d };
    if has_media {
        v.push((RECT { left: sc(14), top: h - sc(53), right: w - sc(14), bottom: h - sc(39) }, Btn::Seek));
        v.push((sq(sc(14), sc(26)), Btn::Prev));
        v.push((sq(sc(46), sc(30)), Btn::Play));
        v.push((sq(sc(82), sc(26)), Btn::Next));
    }
    let tw = sc(if timer { 54 } else { 26 });
    let mut x = w - sc(14) - tw;
    v.push((RECT { left: x, top: cy - sc(13), right: x + tw, bottom: cy - sc(13) + sc(26) }, Btn::Timer));
    for b in [Btn::Shot, Btn::Output, Btn::Mute] {
        x -= sc(32);
        v.push((sq(x, sc(26)), b));
    }
    v
}

/// How far below the island's top the month from its date starts, logical px: clear of the clock pill at rest.
pub(super) fn month_gap() -> i32 {
    (COMPACT.1 + if notch() { NOTCH_EXTRA } else { 0.0 }) as i32 + 10
}

/// The open island is tall enough for its buttons (they appear once it has grown).
pub(super) fn has_controls(h: i32) -> bool {
    h > sc(68)
}

pub(super) fn hit(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub(super) fn mmss(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

/// Where the track is now: a playing one has moved on since its position was read.
pub(super) fn pos_now(m: &crate::quick::Media) -> i64 {
    let on = if m.playing { crate::quick::wall_ms().saturating_sub(m.at) as i64 } else { 0 };
    (m.pos + on).clamp(0, m.len.max(0))
}
