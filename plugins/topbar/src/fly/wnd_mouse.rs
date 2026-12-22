//! topbar flyouts: mouse and wheel message handling.

use super::*;

pub(super) unsafe fn on_mouse(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM, k: Kind, x: i32, y: i32) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            handle_group_rename_move(hw, wp, x);
            if let Some((t, down, _)) = TILE_GRAB.get() {
                TILE_GRAB.set(Some((t, down, (x, y))));
                InvalidateRect(hw, null(), 0);
            }
            if let Some(mut d) = PIN_DRAG.get() {
                if (wp & 1) == 0 /* MK_LBUTTON */ {
                    PIN_DRAG.set(None);
                    if d.active {
                        finish_pin_drag(hw, d, x, y);
                    }
                } else {
                    d.cur = (x, y);
                    let started = !d.active && drag_crossed(d.down, d.cur);
                    if started {
                        d.active = true;
                    }
                    if d.active {
                        live_pin_drag(&mut d);
                    }
                    PIN_DRAG.set(Some(d));
                    if started {
                        SetCapture(hw); // after PIN_DRAG.set so synchronous WM_CAPTURECHANGED is never overwritten
                    }
                    if d.active {
                        InvalidateRect(hw, null(), 0);
                    }
                }
            }
            if DRAG.get() != 0 {
                let want = if DRAG.get() == 1 { Act::VolSlide } else { Act::BrightSlide };
                let changed = rects(k).into_iter().find(|(_, a)| *a == want).is_some_and(|(rc, a)| slide(a, x, rc));
                if changed {
                    InvalidateRect(hw, null(), 0);
                }
            } else if !PIN_DRAG.get().is_some_and(|d| d.active) && now_ms().saturating_sub(T0.get()) >= 220 {
                let o = act_at(k, x, y).map(|a| a.1);
                if OVER.replace(o) != o {
                    InvalidateRect(hw, null(), 0);
                }
            }
        }
        WM_LBUTTONDOWN => {
            let hit = act_at(k, x, y);
            if CTX.with_borrow(|c| c.is_some()) && !matches!(hit, Some((_, Act::Ctx(_)))) {
                CTX.set(None); // a click beside the open menu only closes it
            } else if let Some((rc, a)) = hit {
                // a tile acts when the button comes up: until then it may be a drag
                if let Act::Tile(i) = a {
                    TILE_GRAB.set(Some((i, (x, y), (x, y))));
                    SetCapture(hw);
                } else if let Act::PinItem(idx) = a {
                    if style() == i18n::style::Style::Win7 {
                        run_act(a, rc, x);
                    } else {
                        PIN_DRAG.set(Some(PinDrag { src: PinDragSrc::Top(idx), down: (x, y), cur: (x, y), active: false, dirty: false }));
                    }
                } else if let Act::PinGroupMember(member) = a {
                    commit_group_rename(hw);
                    if let Some(og) = OPEN_PIN_GROUP.get() {
                        PIN_DRAG.set(Some(PinDrag { src: PinDragSrc::Member { group: og.idx, member }, down: (x, y), cur: (x, y), active: false, dirty: false }));
                    }
                } else {
                    run_act(a, rc, x);
                }
            }
            if FLY.get().is_some() {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_RBUTTONUP => {
            match (k, act_at(k, x, y)) {
                (Kind::Start, Some((_, Act::App(i)))) => app_menu(hw, i, x, y),
                (Kind::Start, Some((_, Act::Fav(ai)))) => app_menu_of(hw, ai, x, y), // a tile has the menu of its app
                (Kind::Start, Some((_, Act::PinItem(idx)))) => {
                    let path = lock_pins().items.get(idx).and_then(|it| match it {
                        crate::start_pins::StartItem::App(p) => Some(p.clone()),
                        crate::start_pins::StartItem::Group { .. } => None,
                    });
                    if let Some(path) = path {
                        app_menu_path(hw, &path, x, y);
                    }
                }
                (Kind::Start, Some((_, Act::PinGroupBackdrop))) => {
                    close_pin_group(hw, true);
                }
                (Kind::Start, Some((_, Act::PinGroupMember(m)))) => {
                    commit_group_rename(hw);
                    let path = OPEN_PIN_GROUP.get().and_then(|og| {
                        lock_pins().items.get(og.idx).and_then(|it| match it {
                            crate::start_pins::StartItem::Group { apps, .. } => apps.get(m).cloned(),
                            _ => None,
                        })
                    });
                    if let Some(path) = path {
                        app_menu_path(hw, &path, x, y);
                    }
                }
                (Kind::Start, Some((_, Act::Power(1)))) if style() != i18n::style::Style::Win7 => {
                    let mut at = POINT { x, y };
                    ClientToScreen(hw, &mut at);
                    crate::sleep_menu(if vert() { at.y } else { at.x });
                    return 0;
                }
                (Kind::Start, Some((_, Act::Power(2)))) if style() != i18n::style::Style::Win7 => {
                    let mut at = POINT { x, y };
                    ClientToScreen(hw, &mut at);
                    crate::restart_menu(if vert() { at.y } else { at.x });
                    return 0;
                }
                (Kind::Wifi, Some((_, Act::Net(_) | Act::NetOff(_)))) if PASS.with_borrow(|p| p.is_none()) => {
                    let i = if let Some((_, Act::Net(i) | Act::NetOff(i))) = act_at(k, x, y) { i } else { NETS.with_borrow(|n| n.iter().position(|n| n.connected)).unwrap_or(0) };
                    if let Some(ssid) = NETS.with_borrow(|n| n.get(i).map(|n| n.ssid.clone())) {
                        // keep the menu inside the panel
                        let (pw, ph) = (sc(size(k).0), sc(size(k).1));
                        let mh = sc(12 + CTX_ROW * ctx_items(&ssid).len() as i32);
                        CTX.set(Some((ssid, x.min(pw - sc(CTX_W) - sc(8)).max(sc(8)), y.min(ph - mh - sc(8)).max(sc(8)), now_ms())));
                    }
                }
                _ => {}
            }
            InvalidateRect(hw, null(), 0);
        }
        // a middle click on a window's row closes that window, as on a bar button (#401)
        WM_MBUTTONUP if k == Kind::Menu => {
            if let Some((rc, Act::Menu(i) | Act::MenuClose(i))) = act_at(k, x, y) {
                if MITEMS.with_borrow(|m| m.get(i as usize).is_some_and(|it| it.close)) {
                    run_act(Act::MenuClose(i), rc, x);
                }
            }
        }
        WM_LBUTTONUP => {
            end_group_rename_drag();
            if let Some(d) = PIN_DRAG.take() {
                finish_pin_drag(hw, d, x, y);
            }
            if let Some(g) = TILE_GRAB.take() {
                ReleaseCapture();
                match tile_under(x, y) {
                    // not moved: a click (a drag that came back to its own place does nothing)
                    Some(i) if i == g.0 && !dragging((g.0, g.1, (x, y))) => {
                        if let Some(rc) = tile_rect(i) {
                            run_act(Act::Tile(i), rc, x);
                        }
                    }
                    Some(i) if i != g.0 => set_order(moved(order(), g.0, i)),
                    _ => {}
                }
                if FLY.get().is_some() {
                    InvalidateRect(hw, null(), 0);
                }
            }
            let d = DRAG.replace(0);
            if d != 0 {
                ReleaseCapture();
                if d == 2 {
                    set_brightness(BRIGHT.get());
                } else if d == 1 {
                    read_volume();
                }
                // the volume slider let go: a short sound at the new level, so it can be heard (the Default Beep of the
                // sound scheme, at the system sounds level; none when muted or at 0, or with the "No Sounds" scheme)
                if d == 1 && VOL.get().0 > 0 && !VOL.get().1 {
                    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT, SND_SYSTEM};
                    let name: Vec<u16> = ".Default\0".encode_utf16().collect();
                    let _ = PlaySoundW(windows::core::PCWSTR(name.as_ptr()), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM);
                }
            }
        }
        WM_MOUSEWHEEL => {
            if k == Kind::Start {
                let up = (wp >> 16) as i16 > 0;
                if crate::mac() {
                    let st = if grid() { GRID_COLS } else { 2 };
                    SCROLL.set(if up { SCROLL.get().saturating_sub(st) } else { (SCROLL.get() + st).min(scroll_max()) });
                    InvalidateRect(hw, null(), 0);
                } else if style() == i18n::style::Style::Win7 && !(OPEN_PIN_GROUP.get().is_some() && QUERY.with_borrow(|q| q.is_empty())) {
                    let max_y = win7_max_scroll();
                    let cur = SCROLL_Y.get();
                    SCROLL_Y.set(if up { (cur - WHEEL_STEP).max(0) } else { (cur + WHEEL_STEP).min(max_y) });
                    clear_tile_glide();
                    InvalidateRect(hw, null(), 0);
                } else if OPEN_PIN_GROUP.get().is_some() {
                    if scroll_pin_group(up) {
                        InvalidateRect(hw, null(), 0);
                    }
                } else {
                    let max_y = max_scroll_y(start_layout(size(Kind::Start).0).content_h);
                    let cur = SCROLL_Y.get();
                    SCROLL_Y.set(if up { (cur - WHEEL_STEP).max(0) } else { (cur + WHEEL_STEP).min(max_y) });
                    clear_tile_glide();
                    InvalidateRect(hw, null(), 0);
                }
            }
        }
        winrust_common::touch::WM_GESTURENOTIFY if k == Kind::Start => {
            winrust_common::touch::allow_vertical_pan(hw);
            return DefWindowProcW(hw, msg, wp, lp);
        }
        winrust_common::touch::WM_GESTURE if k == Kind::Start => {
            let step = crate::sc(28).max(1);
            if crate::mac() {
                if let Some(steps) = winrust_common::touch::vertical_pan_steps(hw, lp, step) {
                    if steps != 0 {
                        let st = if grid() { GRID_COLS } else { 2 };
                        let cur = SCROLL.get();
                        let next = if steps < 0 {
                            cur.saturating_sub(steps.unsigned_abs() as usize * st)
                        } else {
                            (cur + steps as usize * st).min(scroll_max())
                        };
                        SCROLL.set(next);
                        InvalidateRect(hw, null(), 0);
                    }
                    return 0;
                }
            } else if style() == i18n::style::Style::Win7 && !(OPEN_PIN_GROUP.get().is_some() && QUERY.with_borrow(|q| q.is_empty())) {
                if let Some(dy) = winrust_common::touch::vertical_pan_logical(hw, lp, crate::sc(96).max(96) as u32) {
                    if dy != 0 {
                        let max_y = win7_max_scroll();
                        SCROLL_Y.set(SCROLL_Y.get().saturating_add(dy).clamp(0, max_y));
                        clear_tile_glide();
                        InvalidateRect(hw, null(), 0);
                    }
                    return 0;
                }
            } else if OPEN_PIN_GROUP.get().is_some() {
                if let Some(steps) = winrust_common::touch::vertical_pan_steps(hw, lp, step) {
                    let mut changed = false;
                    for _ in 0..steps.unsigned_abs().min(32) {
                        changed |= scroll_pin_group(steps < 0);
                    }
                    if changed { InvalidateRect(hw, null(), 0); }
                    return 0;
                }
            } else if let Some(dy) = winrust_common::touch::vertical_pan_logical(hw, lp, crate::sc(96).max(96) as u32) {
                if dy != 0 {
                    let max_y = max_scroll_y(start_layout(size(Kind::Start).0).content_h);
                    SCROLL_Y.set(SCROLL_Y.get().saturating_add(dy).clamp(0, max_y));
                    clear_tile_glide();
                    InvalidateRect(hw, null(), 0);
                }
                return 0;
            }
            return DefWindowProcW(hw, msg, wp, lp);
        }
        _ => return DefWindowProcW(hw, msg, wp, lp),
    }
    0
}
