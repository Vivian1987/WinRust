//! Hover preview popup lifecycle, layout, and window procedure.

use super::*;
use super::preview_draw::{paint_pv, register_pv_cards, release_pv};
use super::preview_state::{HoldInput, HoldStep, PV, PV_AWAY, PV_BTN, PV_GEN, PV_HOLD, PVWND, PreviewCard, PreviewHold, PvState, layout_pv_rects, media_flags, step_hold};

/// Shows the windows (and any snap groups containing them) of app button `btn` as live previews above it.
/// False when it has no windows (the caller shows the tip).
pub(crate) unsafe fn show_preview(btn: i32, cx: i32) -> bool {
    show_preview_inner(btn, cx, false)
}

/// Same as `show_preview`, but waits for the pointer to reach it (instead of hiding after 300 ms) so triggering from a tall menu header works (#713).
pub(crate) unsafe fn show_preview_pinned(btn: i32, cx: i32) -> bool {
    show_preview_inner(btn, cx, true)
}

unsafe fn show_preview_inner(btn: i32, cx: i32, pinned: bool) -> bool {
    let mut wins: Vec<HWND> = BTNS.with_borrow(|b| b.get(btn as usize).map(|b| b.wins.clone()).unwrap_or_default()).into_iter().filter(|&w| IsWindow(w) != 0).collect();
    crate::buttons::in_seen_order(&mut wins);
    let pv = PVWND.get();
    if wins.is_empty() || pv.is_null() || btn <= 0 {
        return false;
    }
    let groups = snap_group::groups_for_windows(&wins);
    let mut cards: Vec<PreviewCard> = Vec::with_capacity(groups.len() + wins.len());
    for g in groups {
        let focus = g.members.iter().map(|m| m.hwnd).find(|w| wins.contains(w)).unwrap_or(g.members[0].hwnd);
        let members = g.members.into_iter().map(|m| (m.hwnd, m.rect)).collect();
        cards.push(PreviewCard::Group { members, work: g.work, focus });
    }
    for w in wins {
        cards.push(PreviewCard::Window(w));
    }
    let hold = if pinned {
        if mouse_down() { PreviewHold::WaitingRelease } else { PreviewHold::Pinned(GetForegroundWindow() as isize) }
    } else {
        PreviewHold::Hover
    };
    PV_BTN.set(btn);
    PV_AWAY.set(0);
    PV_HOLD.set(hold);
    layout_cards(pv, cards, cx);
    SetTimer(pv, 1, if pinned { 50 } else { 150 }, None); // hides it once the pointer has left (or the user clicks away when pinned)
    // Refresh SMTC in the background so media controls work even when Dynamic Island / Quick Settings haven't polled yet.
    let pv_raw = pv as usize;
    std::thread::spawn(move || {
        crate::quick::read_media();
        unsafe { PostMessageW(pv_raw as HWND, PV_MEDIA_REFRESH, 0, 0); }
    });
    true
}

unsafe fn layout_cards(pv: HWND, cards: Vec<PreviewCard>, cx: i32) {
    let media = media_flags(&cards);
    let group_n = cards.iter().filter(|c| c.is_group()).count();
    let win_n = cards.len() - group_n;
    let pad = sc(GAP);
    let (ml, mt, scw, sch) = (crate::barmon::left(), crate::barmon::top(), crate::barmon::width(), crate::barmon::height());
    let group_ch = sc(CARD_H);
    let win_ch = sc(CARD_H + if media.iter().any(|&b| b) { MEDIA_H } else { 0 });
    let (rects, sep_y, w, h) = layout_pv_rects(group_n, win_n, scw - sc(16) - 2 * pad, sch / 2, sc(CARD_W), group_ch, win_ch, sc(GAP), pad);
    let mut old = PV.take();
    let epoch = PV_GEN.get().wrapping_add(1);
    PV_GEN.set(epoch);
    release_pv(&mut old);
    SetWindowRgn(pv, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(18), rr(18)), 1);
    if vert() {
        let y = (cx - h / 2).min(mt + sch - h - sc(4)).max(mt + sc(4));
        SetWindowPos(pv, HWND_TOPMOST, side_x(w), y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    } else {
        let x = (cx - w / 2).min(ml + scw - w - sc(4)).max(ml + sc(4));
        SetWindowPos(pv, HWND_TOPMOST, x, if at_top() { mt + bar_h() - bar_off() + sc(6) } else { bar_top() + bar_off() - h - sc(6) }, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    let (thumbs, icons) = register_pv_cards(pv, &cards, &rects, &media);
    if PV_GEN.get() == epoch {
        PV.set(PvState { cards, rects, thumbs, icons, sep_y, sel: None, media, media_hot: None, cx });
        InvalidateRect(pv, null(), 0);
    } else {
        let mut stale = PvState { thumbs, icons, ..PvState::default() };
        release_pv(&mut stale);
    }
}

/// The app button whose previews are open (NONE: none are).
pub(crate) fn preview_of() -> i32 {
    PV_BTN.get()
}

pub(crate) unsafe fn hide_preview() {
    let pv = PVWND.get();
    if !pv.is_null() && IsWindowVisible(pv) != 0 {
        KillTimer(pv, 1);
        ShowWindow(pv, SW_HIDE);
    }
    let mut old = PV.take();
    PV_GEN.set(PV_GEN.get().wrapping_add(1));
    release_pv(&mut old);
    PV_BTN.set(NONE);
    PV_AWAY.set(0);
    PV_HOLD.set(PreviewHold::Hover);
}

pub(crate) unsafe extern "system" fn pv_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
    match msg {
        WM_PAINT => {
            let epoch = PV_GEN.get();
            let mut state = PV.take();
            paint_pv(hwnd, &state);
            if PV_GEN.get() == epoch {
                PV.set(state);
            } else {
                release_pv(&mut state);
            }
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        CARD_ICON_READY => take_exe_icons(),
        PV_MEDIA_REFRESH => {
            if IsWindowVisible(hwnd) == 0 { return 0; }
            let (cards, had_media, cx) = PV.with_borrow(|p| (p.cards.clone(), p.media.clone(), p.cx));
            if cards.is_empty() { return 0; }
            if media_flags(&cards) != had_media {
                layout_cards(hwnd, cards, cx);
            } else if had_media.iter().any(|&b| b) {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSEMOVE => {
            let changed = PV.with_borrow_mut(|p| {
                let k = card_at(&p.rects, x, y);
                let mh = k.filter(|&idx| p.media.get(idx).copied().unwrap_or(false)).and_then(|idx| media_hit(&p.rects[idx], x, y).map(|b| (idx, b)));
                let c = p.sel != k || p.media_hot != mh;
                p.sel = k;
                p.media_hot = mh;
                c
            });
            thread_local!(static ON_X: Cell<bool> = const { Cell::new(false) });
            let on_x = PV.with_borrow(|p| card_at(&p.rects, x, y).is_some_and(|k| close_hot(hwnd, &p.rects[k])));
            if ON_X.replace(on_x) != on_x || changed {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_LBUTTONUP | WM_MBUTTONUP => {
            if msg == WM_LBUTTONUP && PV_HOLD.get() == PreviewHold::WaitingRelease {
                // a header click released over a card (e.g. top bar or multi-row grid) must not pick or close that window
                PV_HOLD.set(PreviewHold::Hover);
                PV_AWAY.set(0);
                SetTimer(hwnd, 1, 150, None);
                return 0;
            }
            let Some((k, card, r, media)) = PV.with_borrow(|p| card_at(&p.rects, x, y).map(|k| (k, p.cards[k].clone(), p.rects[k], p.media.get(k).copied().unwrap_or(false)))) else { return 0 };
            if msg == WM_LBUTTONUP && media {
                if let Some(j) = media_hit(&r, x, y) {
                    crate::quick::media(j);
                    InvalidateRect(hwnd, null(), 0);
                    return 0;
                }
            }
            let c = close_rect(&r);
            let is_close = msg == WM_MBUTTONUP || (x >= c.left && x < c.right && y >= c.top && y < c.bottom);
            match card {
                PreviewCard::Group { members, focus, .. } => {
                    let member_hwnds: Vec<HWND> = members.iter().map(|&(w, _)| w).collect();
                    if is_close {
                        for &w in &member_hwnds {
                            close_window(w);
                        }
                        let mut rest = PV.with_borrow(|p| p.cards.clone());
                        if k < rest.len() && rest[k].is_group() {
                            rest.remove(k);
                        }
                        rest.retain(|card| match card {
                            PreviewCard::Window(w) => !member_hwnds.contains(w),
                            PreviewCard::Group { .. } => true,
                        });
                        if rest.is_empty() {
                            hide_preview();
                        } else {
                            let mut wr: RECT = zeroed();
                            GetWindowRect(hwnd, &mut wr);
                            layout_cards(hwnd, rest, if vert() { (wr.top + wr.bottom) / 2 } else { (wr.left + wr.right) / 2 });
                        }
                    } else {
                        hide_preview();
                        bring_group(&member_hwnds, Some(focus));
                    }
                }
                PreviewCard::Window(w) => {
                    if is_close {
                        close_window(w);
                        let mut rest = PV.with_borrow(|p| p.cards.clone());
                        if rest.is_empty() {
                            return 0;
                        }
                        if k < rest.len() && rest[k].window_hwnd() == Some(w) {
                            rest.remove(k);
                        } else {
                            rest.retain(|card| card.window_hwnd() != Some(w));
                        }
                        let mut pruned = Vec::with_capacity(rest.len());
                        for card in rest {
                            match card {
                                PreviewCard::Group { mut members, work, focus } => {
                                    members.retain(|&(mw, _)| mw != w);
                                    if members.len() >= 2 {
                                        let next_focus = if members.iter().any(|&(mw, _)| mw == focus) { focus } else { members[0].0 };
                                        pruned.push(PreviewCard::Group { members, work, focus: next_focus });
                                    }
                                }
                                other => pruned.push(other),
                            }
                        }
                        if pruned.is_empty() {
                            hide_preview();
                        } else {
                            let mut wr: RECT = zeroed();
                            GetWindowRect(hwnd, &mut wr);
                            layout_cards(hwnd, pruned, if vert() { (wr.top + wr.bottom) / 2 } else { (wr.left + wr.right) / 2 });
                        }
                    } else {
                        hide_preview();
                        bring(w);
                    }
                }
            }
        }
        WM_TIMER if wp == 1 => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let mut wr: RECT = zeroed();
            GetWindowRect(hwnd, &mut wr);
            let inside = pt.x >= wr.left && pt.x < wr.right && pt.y >= wr.top && pt.y < wr.bottom;
            let hold = PV_HOLD.get();
            let input = HoldInput {
                inside,
                on_btn: HOT.get() == PV_BTN.get(),
                down: hold != PreviewHold::Hover && mouse_down(),
                esc: hold != PreviewHold::Hover && GetAsyncKeyState(VK_ESCAPE as i32) < 0,
                fly_open: fly::any_open(),
                fg: if hold != PreviewHold::Hover { GetForegroundWindow() as isize } else { 0 },
            };
            match step_hold(hold, PV_AWAY.get(), now_ms(), input) {
                HoldStep::Keep(next, away) => {
                    PV_HOLD.set(next);
                    PV_AWAY.set(away);
                    if hold != PreviewHold::Hover && next == PreviewHold::Hover {
                        SetTimer(hwnd, 1, 150, None);
                    }
                }
                HoldStep::Hide => hide_preview(),
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
