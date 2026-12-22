//! topbar: Dynamic Island watch/step animation loop.

use super::*;

/// Looks for what the island shows by itself: the volume, the sound output, the charger, the brightness, the timer.
/// Cheap (no drawing, nothing asked of another process but the screen's brightness twice a second), called about
/// ten times a second.
pub(super) unsafe fn watch(t: u64) {
    let rang = ST.with_borrow_mut(|s| {
        let rang = s.timer_end != 0 && t >= s.timer_end;
        if rang {
            s.timer_end = 0;
            s.flash(G_TIMER, t!("Таймер закончился", "Timer finished", tw: "計時器時間到", zh: "计时结束", uk: "Таймер завершився").to_string(), -1, 6000);
        }
        rang
    });
    if rang {
        windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(0x40);
    }
    if !hud_on() {
        return;
    }
    // The bar reads the volume once a second and whenever it changes it itself: that copy costs nothing. Asking the
    // sound device takes 5 ms, so it is asked only in the half second after a volume key, when the answer is news.
    if ST.with_borrow(|s| t < s.burst) {
        read_volume();
    }
    let vol = Some(VOL.get()).filter(|v| v.0 >= 0);
    let name = OUTPUT_NAME.with_borrow(Clone::clone);
    let (pct, ac) = BAT.get();
    let bright = ST.with_borrow(|s| !s.no_lcd && t.saturating_sub(s.last_bright) >= 500).then(crate::fly::brightness_fast);
    ST.with_borrow_mut(|s| {
        let open = s.hover || s.pinned; // an open island shows these in its own buttons
        if let Some(v) = vol {
            if s.out != name {
                if !s.out.is_empty() && !name.is_empty() && !open {
                    s.flash(G_OUTPUT, name.clone(), -1, 2400);
                }
                s.out = name;
            } else if s.vol.is_some_and(|old| old != v) && !open {
                if v.1 {
                    s.flash(G_MUTE, t!("Без звука", "Muted", tw: "已靜音", zh: "已静音", uk: "Без звуку").to_string(), -1, 1600);
                } else {
                    s.flash(vol_glyph(v.0), String::new(), v.0, 1600);
                }
            }
            s.vol = Some(v);
        }
        let plugged = pct >= 0 && s.ac.is_some_and(|a| a != ac);
        if plugged && !open {
            let what = if ac { t!("Заряжается", "Charging", tw: "充電中", zh: "正在充电", uk: "Заряджається") } else { t!("От батареи", "On battery", tw: "使用電池", zh: "使用电池", uk: "Від батареї") };
            s.flash(if ac { "\u{E83E}" } else { "\u{E83F}" }, format!("{what} {pct}%"), -1, 2400);
        }
        if pct >= 0 {
            s.ac = Some(ac);
        }
        if let Some(b) = bright {
            s.last_bright = t;
            match b {
                // the panel has one brightness on the charger and one on the battery: plugging in is not a change of it
                Some(b) => {
                    if s.bright.is_some_and(|old| old != b) && !open && !plugged {
                        s.flash(G_SUN, String::new(), b, 1600);
                    }
                    s.bright = Some(b);
                }
                None => s.no_lcd = true, // no such panel: do not ask again
            }
        }
    });
}

/// One frame: the spring, the fade, the window's place, the drawing; returns whether anything still moves.
pub(super) unsafe fn step(fs: bool) -> bool {
    let m = media();
    let playing = m.as_ref().is_some_and(|m| m.playing);
    let t = now();
    let cov = covered();
    let show = hud_on();
    let (hwnd, moving, draw) = ST.with_borrow_mut(|s| {
        // a new track is named for a moment
        let title = m.as_ref().map(|m| m.title.clone()).unwrap_or_default();
        if !title.is_empty() && title != s.track && !s.track.is_empty() && show && !(s.hover || s.pinned) {
            s.flash(G_NOTE, title.clone(), -1, 2600);
        }
        s.track = title;
        if s.hud.as_ref().is_some_and(|h| t >= h.until) {
            s.hud = None;
            s.dirty = true;
        }
        let timer = s.timer_end != 0;
        let size = target(s.hover || s.pinned, s.hud.is_some(), rest_mode(), timer, cov, stats());
        let wide = playing && !timer;
        let (tw, th) = dims(size, wide, m.is_some());
        // real elapsed time: a late WM_TIMER must not slow the animation down (clamped after a rest)
        let dt = (t.saturating_sub(s.last_frame) as f32 / 1000.0).clamp(0.004, 0.05) * speed();
        s.last_frame = t;
        let animate = winrust_common::motion::enabled();
        let ta = match size {
            _ if !on() || fs => 0.0,
            Size::Hidden => 0.0,
            Size::Nub => NUB_ALPHA,
            _ => 1.0,
        };
        if animate {
            (s.w, s.vw) = spring(s.w, s.vw, tw, dt);
            (s.h, s.vh) = spring(s.h, s.vh, th, dt);
            s.alpha += (ta - s.alpha) * 0.3;
            if (s.alpha - ta).abs() < 0.01 {
                s.alpha = ta;
            }
            if playing {
                s.phase += dt;
            }
        } else {
            // with Windows' animation effects off it is there at its new size and opacity at once
            (s.w, s.h, s.vw, s.vh) = (tw, th, 0.0, 0.0);
            s.alpha = ta;
        }
        let settled = (s.w - tw).abs() < 0.3 && (s.h - th).abs() < 0.3 && s.vw.abs() < 1.0 && s.vh.abs() < 1.0 && s.alpha == ta;
        if settled {
            (s.w, s.h, s.vw, s.vh) = (tw, th, 0.0, 0.0);
        }
        // the equalizer moves in the clock pill while music plays; an open island is drawn while the pointer is on it anyway
        let animating = !settled || (animate && wide && size == Size::Compact && s.alpha > 0.0);
        // at rest the clock and the countdown are drawn once a second; the line never changes (drawn again now and
        // then all the same: the colours or the screen's scale may have)
        let every = if matches!(size, Size::Nub | Size::Hidden) { 10_000 } else { 1000 };
        let draw = animating || s.dirty || s.hover || t.saturating_sub(s.last_draw) >= every;
        if draw {
            s.last_draw = t;
            s.dirty = false;
        }
        (s.hwnd, animating, draw)
    });
    let alpha = ST.with_borrow(|s| s.alpha);
    if alpha <= 0.0 {
        if ST.with_borrow(|s| s.shown) {
            ShowWindow(hwnd, SW_HIDE);
            ST.with_borrow_mut(|s| s.shown = false);
        }
        return moving;
    }
    if draw {
        render(hwnd, m.as_ref());
    }
    moving
}

/// Today's next reminder, as "18:00 call mum".
pub(super) fn next_reminder() -> Option<String> {
    let n = crate::rem::now();
    crate::rem::on_day((n.0, n.1, n.2)).into_iter().filter(|r| r.at > n).min_by_key(|r| r.at).map(|r| format!("{:02}:{:02} {}", r.at.3, r.at.4, r.text))
}
