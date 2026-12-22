use crate::*;
use super::*;
use super::layout::*;
use super::monitors::real_bar;

#[test]
fn strip_at_the_monitors_edge() {
    let m = [1920, -200, 3840, 880]; // right of the primary, higher up
    assert_eq!(bar_rect(m, 40, false), [1920, 840, 3840, 880]);
    assert_eq!(bar_rect(m, 40, true), [1920, -200, 3840, -160]);
    assert_eq!(work(m, 40, false), [1920, -200, 3840, 840]);
    assert_eq!(work(m, 0, true), m); // auto-hide reserves nothing
}

#[test]
fn each_monitor_keeps_its_own_tray_icons() {
    let (a, b) = ([1920, 0, 3840, 1080], [-1280, 0, 0, 1024]);
    let f = flipped("", a, "steam");
    let f = flipped(&f, b, "discord");
    assert_eq!(kept(&f, a), ["steam"]);
    assert_eq!(kept(&f, b), ["discord"]);
    assert_eq!(kept(&flipped(&f, a, "steam"), a), Vec::<String>::new());
}

#[test]
fn buttons_centered_and_shrinking() {
    assert_eq!(row(1000, 3, 4, 14, 44, 96, false), (430, 44));
    assert_eq!(row(1000, 3, 4, 14, 44, 96, true), (4, 44));
    let (x0, bw) = row(1000, 40, 4, 14, 44, 96, false);
    let used = 40 * (bw + 4) - 4;
    assert!(bw < 44 && x0 >= 4 && x0 + used <= 1000 - 96 - 4); // pushed left, clear of the tray and clock
}

#[test]
fn a_portrait_monitor_keeps_full_size_buttons() {
    // a 1440 px wide portrait monitor at 125 % next to a 150 % primary: 1728 px in the bar's 150 % space, 23 buttons,
    // BTN_W 36 -> 54, gap 2 -> 3, the clock 144 + the chevron 42 on the right. Keeping clock + 8 tray icons free at
    // both ends left 768 px for the row, so every button was 30 px.
    let (x0, bw) = row(1728, 23, 3, 24, 54, 144 + 42, false);
    assert_eq!(bw, 54);
    assert!(x0 >= 3 && x0 + 23 * (bw + 3) - 3 <= 1728 - 186 - 3);
    assert_eq!(row(1728, 60, 3, 24, 54, 144 + 42, false).1, 24); // a row that cannot fit stops at the smallest width
}

// two other monitors as `mon_id` names them, and one with no window on it
const M: isize = 7;
const O: isize = 9;
const EMPTY: isize = 42;
const W: i32 = 1200;

fn e(mon: isize, pin: Option<usize>, running: bool) -> Entry {
    Entry { mon, pin, running }
}

/// BTNS without OwnMonitor: Start, an idle pin, a running pin, a running app, another idle pin.
fn mirrored() -> Vec<Entry> {
    vec![e(0, None, false), e(0, Some(0), false), e(0, Some(1), true), e(0, None, true), e(0, Some(2), false)]
}

/// BTNS as `by_monitor` lays them out with OwnMonitor on: the primary bar's entries (Start and every pin stay there),
/// then M's, then O's. Pin 1 runs on the primary and on M, pin 2 on O only.
fn per_monitor() -> Vec<Entry> {
    vec![
        e(0, None, false),    // 0 Start
        e(0, Some(0), false), // 1 pin 0, idle everywhere
        e(0, Some(1), true),  // 2 pin 1 on the primary
        e(0, Some(2), false), // 3 pin 2's primary entry: it runs on O only
        e(0, None, true),     // 4 an app on the primary
        e(M, Some(1), true),  // 5 pin 1 on M
        e(M, None, true),     // 6 an app on M
        e(O, Some(2), true),  // 7 pin 2 on O
    ]
}

/// The pick before the four settings: all of BTNS without OwnMonitor; Start, the idle pins, then the bar's own with it.
fn before(b: &[Entry], own: Option<isize>) -> Vec<usize> {
    let Some(m) = own else { return (0..b.len()).collect() };
    let idle = |i: &usize| *i > 0 && b[*i].mon == 0 && b[*i].pin.is_some() && !b.iter().any(|o| o.mon == m && o.pin == b[*i].pin);
    std::iter::once(0).chain((0..b.len()).filter(idle)).chain((0..b.len()).filter(|i| b[*i].mon == m)).collect()
}

#[test]
fn by_default_a_bar_shows_what_it_showed() {
    for f in [mirrored(), per_monitor(), Vec::new(), vec![e(0, None, false)]] {
        for own in [None, Some(M), Some(O), Some(EMPTY), Some(0)] {
            assert_eq!(pick(&f, own, false, false), before(&f, own), "{own:?} n {}", f.len());
        }
    }
    assert_eq!(pick(&mirrored(), None, false, false), [0, 1, 2, 3, 4]);
    assert_eq!(pick(&per_monitor(), Some(M), false, false), [0, 1, 3, 5, 6]);
    assert_eq!(pick(&per_monitor(), Some(O), false, false), [0, 1, 2, 7]);
    assert_eq!(pick(&per_monitor(), Some(EMPTY), false, false), [0, 1, 2, 3]);
}

#[test]
fn without_pins_only_the_idle_ones_go() {
    // mirrored: the running pin stays, both idle ones go
    assert_eq!(pick(&mirrored(), None, false, true), [0, 2, 3]);
    assert_eq!(pick(&mirrored(), None, true, true), [2, 3]);
    assert_eq!(pick(&mirrored(), None, true, false), [1, 2, 3, 4]);
    // own monitor: the local running pin and app stay; the primary's pin entries go, pin 2's too though it runs on O
    assert_eq!(pick(&per_monitor(), Some(M), false, true), [0, 5, 6]);
    assert_eq!(pick(&per_monitor(), Some(M), true, true), [5, 6]);
    assert_eq!(pick(&per_monitor(), Some(M), true, false), [1, 3, 5, 6]);
    assert_eq!(pick(&per_monitor(), Some(O), false, true), [0, 7]);
    // a monitor without windows: Start alone, then nothing
    assert_eq!(pick(&per_monitor(), Some(EMPTY), false, true), [0]);
    assert_eq!(pick(&per_monitor(), Some(EMPTY), true, true), Vec::<usize>::new());
}

#[test]
fn no_buttons_at_all() {
    // before BTNS fills, OwnMonitor lists Start's 0 as it always did (every lookup of it goes through `get`)
    for own in [None, Some(M), Some(0)] {
        for bits in 0..4 {
            let (no_start, no_pins) = (bits & 1 != 0, bits & 2 != 0);
            let want = if own.is_some() && !no_start { vec![0] } else { Vec::new() };
            assert_eq!(pick(&[], own, no_start, no_pins), want, "{own:?} {bits}");
        }
        let start = [e(0, None, false)];
        assert_eq!(pick(&start, own, false, false), before(&start, own), "{own:?}");
        assert!(pick(&start, own, true, false).is_empty(), "{own:?}");
    }
}

#[test]
fn an_unknown_monitor_keeps_the_old_pick() {
    // mon_id answers 0 when the monitor cannot be read: with the settings off, what the old pick made of that
    for f in [mirrored(), per_monitor()] {
        assert_eq!(pick(&f, Some(0), false, false), before(&f, Some(0)), "n {}", f.len());
        // a hidden Start is gone there too, every time 0 would have come
        for no_pins in [false, true] {
            let list = pick(&f, Some(0), true, no_pins);
            assert!(list.iter().all(|&i| i > 0 && i < f.len()), "n {} {no_pins}", f.len());
        }
    }
}

#[test]
fn the_right_group_by_default_is_the_old_one() {
    for n in 0..5usize {
        let s = Side::new(true, true, n, 96, 28);
        assert_eq!(s.width(), 96 + (n as i32 + 1) * 28);
        for k in 0..=n + 1 {
            assert_eq!(s.tray_x(W, k), W - 96 - (n as i32 + 1 - k as i32) * 28);
        }
        assert_eq!(s.tray_x(W, n + 1), W - 96); // the last cell meets the clock
        assert_eq!(s.hit(W, W - 96), Some(CLOCK));
        assert_eq!(s.hit(W, W + 5), Some(CLOCK)); // past the edge, as before
        assert_eq!(s.hit(W, W - 97), Some(if n == 0 { CHEV } else { TAPP + n as i32 - 1 }));
        assert_eq!(s.hit(W, s.tray_x(W, 0)), Some(CHEV));
        assert_eq!(s.hit(W, s.tray_x(W, 0) - 1), None);
        for k in 0..n {
            assert_eq!(s.hit(W, s.tray_x(W, k + 1)), Some(TAPP + k as i32));
            assert_eq!(s.hit(W, s.tray_x(W, k + 2) - 1), Some(TAPP + k as i32));
        }
    }
}

#[test]
fn a_hidden_tray_leaves_no_chevron_and_no_icons() {
    let s = Side::new(false, true, 3, 96, 28);
    assert_eq!((s.icons, s.width()), (0, 96));
    for x in -10..W + 10 {
        let h = s.hit(W, x);
        assert!(h.is_none() || h == Some(CLOCK), "{x}: {h:?}");
        assert_eq!(h == Some(CLOCK), x >= W - 96, "{x}");
    }
}

#[test]
fn a_hidden_clock_lets_the_tray_meet_the_edge() {
    let s = Side::new(true, false, 3, 96, 28);
    assert_eq!(s.width(), 4 * 28);
    assert_eq!(s.tray_x(W, 4), W);
    assert_eq!(s.hit(W, W - 1), Some(TAPP + 2));
    assert_eq!(s.hit(W, W - 28), Some(TAPP + 2));
    assert_eq!(s.hit(W, W - 29), Some(TAPP + 1));
    assert_eq!(s.hit(W, W - 112), Some(CHEV));
    assert_eq!(s.hit(W, W - 113), None);
    assert_eq!(s.hit(W, W), Some(NONE)); // no icon past the last one
    assert_eq!(s.hit(W, W + 40), Some(NONE));
    assert!((-10..W + 60).all(|x| s.hit(W, x) != Some(CLOCK)));
}

#[test]
fn nothing_on_the_right_when_both_are_hidden() {
    let s = Side::new(false, false, 5, 96, 28);
    assert_eq!((s.icons, s.width()), (0, 0));
    assert!((-10..W + 10).all(|x| s.hit(W, x).is_none()));
    // the row centres on the whole bar, and a crowded one gets the freed room
    assert_eq!(row_slots(1000, 3, 4, 14, 44, s.width(), false), [(430, 44), (478, 44), (526, 44)]);
    let free = row_slots(400, 10, 4, 14, 44, 0, false);
    let kept = row_slots(400, 10, 4, 14, 44, 200, false);
    assert!(free[0].1 > kept[0].1);
    let last = free[9];
    assert!(free[0].0 >= 4 && last.0 + last.1 <= 400 - 4);
}

#[test]
fn a_zero_cell_divides_nothing_by_zero() {
    let s = Side::new(true, true, 2, 0, 0);
    assert_eq!((s.cell, s.width()), (1, 3));
    assert!((-5..W + 5).all(|x| s.hit(W, x).is_none_or(|h| [CLOCK, CHEV, TAPP, TAPP + 1].contains(&h))));
    assert_eq!(s.hit(W, W), Some(CLOCK));
    assert_eq!(s.hit(W, W - 1), Some(TAPP + 1));
    assert_eq!(Side::new(true, true, 2, -50, 28).clock_w, 0);
}

#[test]
fn tray_icons_sit_in_their_cells() {
    let client = RECT { left: 0, top: 0, right: W, bottom: 48 };
    for clock in [true, false] {
        let s = Side::new(true, clock, 3, 96, 28);
        for k in 0..3 {
            let b = tray_icon_bounds(client, &s, k, 16);
            assert_eq!(b.left, s.tray_x(W, k + 1) + 6, "{clock} {k}");
            assert!(b.right <= s.tray_x(W, k + 2), "{clock} {k}");
            assert_eq!((b.top, b.bottom), (16, 32));
            assert_eq!(s.hit(W, (b.left + b.right) / 2), Some(TAPP + k as i32));
        }
        assert!(tray_icon_bounds(client, &s, 2, 16).right <= W - if clock { 96 } else { 0 });
    }
}

#[test]
fn an_empty_bar_answers_none() {
    let side = Side::new(false, false, 0, 96, 28);
    let slots = row_slots(W, 0, 2, 16, 36, side.width(), false);
    assert!(slots.is_empty());
    assert!((-8..W + 8).all(|x| classify(&side, W, x, &slots, &[]) == NONE));
    // slots and buttons that do not pair up never index past either
    assert_eq!(classify(&side, W, 10, &[(0, 20)], &[]), NONE);
    assert_eq!(classify(&side, W, 10, &[], &[3]), NONE);
}

#[test]
fn every_setting_with_and_without_own_monitor() {
    let gap = 2;
    for bits in 0..16u32 {
        let (no_start, no_pins, no_tray, no_clock) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
        for f in [mirrored(), per_monitor(), Vec::new(), vec![e(0, None, false)]] {
            for own in [None, Some(M), Some(O), Some(EMPTY)] {
                let at = format!("bits {bits:04b} own {own:?} n {}", f.len());
                let list = pick(&f, own, no_start, no_pins);
                // in bounds (but Start's 0, which OwnMonitor lists before BTNS fills), once each, Start first or nowhere
                assert!(list.iter().all(|&i| i < f.len() || (i == 0 && own.is_some())), "{at}");
                let mut seen = list.clone();
                seen.sort();
                seen.dedup();
                assert_eq!(seen.len(), list.len(), "{at}");
                assert_eq!(list.contains(&0), !no_start && (own.is_some() || !f.is_empty()), "{at}");
                assert!(list.iter().skip(1).all(|&i| i != 0), "{at}");
                // the old pick less what the settings take away, in the same order
                let idle = |i: usize| match own {
                    None => f[i].pin.is_some() && !f[i].running,
                    Some(_) => f[i].mon == 0,
                };
                let want: Vec<usize> = before(&f, own).into_iter().filter(|&i| !(no_start && i == 0) && !(no_pins && i > 0 && idle(i))).collect();
                assert_eq!(list, want, "{at}");
                // every running button of this bar stays
                for (i, b) in f.iter().enumerate().skip(1) {
                    if b.running && own.is_none_or(|m| b.mon == m) {
                        assert!(list.contains(&i), "{at}: {i}");
                    }
                }

                let side = Side::new(!no_tray, !no_clock, 2, 96, 28);
                assert_eq!(side.width(), (if no_clock { 0 } else { 96 }) + (if no_tray { 0 } else { 3 * 28 }), "{at}");
                let slots = row_slots(W, list.len(), gap, 16, 36, side.width(), false);
                assert_eq!(slots.len(), list.len(), "{at}");
                for (&(sx, sw), &i) in slots.iter().zip(&list) {
                    assert!(sx >= gap && sx + sw <= W - side.width() - gap, "{at}");
                    assert_eq!(classify(&side, W, sx + sw / 2, &slots, &list), i as i32, "{at}");
                }
                // nothing hidden answers: no Start, chevron, tray icon or clock that is not drawn
                for x in -8..W + 8 {
                    let h = classify(&side, W, x, &slots, &list);
                    let ok = match h {
                        NONE => true,
                        CLOCK => !no_clock,
                        CHEV => !no_tray,
                        h if (TAPP..TAPP + 2).contains(&h) => !no_tray,
                        h => h >= 0 && list.contains(&(h as usize)),
                    };
                    assert!(ok, "{at}: x {x} hit {h}");
                }
                let edge = match (no_tray, no_clock) {
                    (_, false) => CLOCK,
                    (false, true) => TAPP + 1,
                    (true, true) => NONE,
                };
                assert_eq!(classify(&side, W, W - 1, &slots, &list), edge, "{at}");
            }
        }
    }
}

#[test]
fn secondary_clock_fits_both_lines_at_each_scale() {
    let old = SCALE.get();
    for scale in [1.0, 1.25, 1.5, 2.0] {
        SCALE.set(scale);
        unsafe {
            let [_, small, _, bold] = bar_fonts();
            let dc = CreateCompatibleDC(null_mut());
            let (time, date) = clock_texts();
            let required = clock_cell_w(text_size(dc, bold, &time).0, text_size(dc, small, &date).0);
            DeleteDC(dc);
            assert_eq!(clock_w() - sc(6), required, "secondary clock at {scale}x");
        }
    }
    SCALE.set(old);
}
