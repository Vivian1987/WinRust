//! topbar flyouts: keyboard and character input handling.

use super::*;

pub(super) unsafe fn on_key(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM, k: Kind) -> LRESULT {
    match msg {
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => {
            if k == Kind::Cal && REM_TEXT.with_borrow(|t| !t.is_empty()) {
                REM_TEXT.set(String::new()); // Esc clears the field first, the next one closes
            } else if k == Kind::Start && OPEN_PIN_GROUP.get().is_some() {
                close_pin_group(hw, false); // Esc closes the group pop-up (and cancels any rename)
            } else if k == Kind::Start && POWER_MENU.get() {
                POWER_MENU.set(false); // Esc closes the power menu first
            } else if k == Kind::Start && asks_power() {
                CONFIRM.set(-1); // ...then cancels the power question
                OVER.set(None);
            } else if CTX.with_borrow(|c| c.is_some()) {
                CTX.set(None);
            } else if PASS.with_borrow(|p| p.is_some()) {
                PASS.set(None);
            } else if k == Kind::Start && QUERY.with_borrow(|q| !q.is_empty()) {
                QUERY.set(String::new()); // Esc clears the search first, the next one closes
                ime::reset_query_caret();
                QUERY_GEN.set(QUERY_GEN.get().wrapping_add(1));
                SCROLL.set(0);
                SCROLL_Y.set(0);
                SEL.set(0);
                CHOSEN.set(false);
            } else {
                close();
                return 0;
            }
            InvalidateRect(hw, null(), 0);
            repaint_bar();
        }
        WM_KEYDOWN if k == Kind::Start && GROUP_RENAME.with_borrow(|r| r.is_some()) => {
            if handle_group_rename_key(hw, wp) {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_KEYDOWN if k == Kind::Start && !crate::mac() && OPEN_PIN_GROUP.get().is_some() && matches!(wp as u16, VK_DOWN | VK_UP | VK_LEFT | VK_RIGHT) => {
            if move_pin_group_sel(wp) {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_KEYDOWN if k == Kind::Start && OPEN_PIN_GROUP.get().is_none() && QUERY.with_borrow(|q| !q.is_empty())
            && matches!(wp as u16, VK_LEFT | VK_RIGHT | VK_HOME | VK_END | VK_DELETE) => {
            if ime::composing() {
                return DefWindowProcW(hw, msg, wp, lp);
            }
            if ime::query_key(wp as u16) {
                CHOSEN.set(false);
                query_changed(hw);
            }
            InvalidateRect(hw, null(), 0);
        }
        WM_KEYDOWN if k == Kind::Start && !crate::mac() && !(style() == i18n::style::Style::Win7 && POWER_MENU.get())
            && matches!(wp as u16, VK_DOWN | VK_UP | VK_LEFT | VK_RIGHT) => {
            if move_start_sel(size(Kind::Start).0, wp) {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_KEYDOWN if k == Kind::Start && crate::mac() && (wp == VK_DOWN as usize || wp == VK_UP as usize || grid() && (wp == VK_LEFT as usize || wp == VK_RIGHT as usize)) => {
            // arrows move the row (the tile) Enter opens; the list scrolls to keep it in view
            let n = filtered().len();
            if n > 0 {
                let st = if wp == VK_DOWN as usize || wp == VK_UP as usize { start_step() } else { 1 };
                let down = wp == VK_DOWN as usize || wp == VK_RIGHT as usize;
                let chosen = CHOSEN.get().then_some(SEL.get());
                let s = if grid() && (wp == VK_LEFT as usize || wp == VK_RIGHT as usize) {
                    arrow_row(Some(SEL.get()), down, st, n)
                } else {
                    arrow_row(chosen, down, st, n)
                };
                CHOSEN.set(true);
                SEL.set(s);
                let row = s - s % start_step(); // the grid scrolls by whole rows
                SCROLL.set(SCROLL.get().min(row).max((row + start_step()).saturating_sub(start_rows())));
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_CHAR => {
            let c = wp as u32;
            if c == 27 {
                return 0; // handled in WM_KEYDOWN(VK_ESCAPE)
            } else if k == Kind::Cal && !CAL_MINI.get() {
                // typing in the calendar goes to the reminder field (the month alone has none)
                REM_PAST.set(false);
                match c {
                    13 => rem_commit(),
                    8 => _ = REM_TEXT.with_borrow_mut(|t| t.pop()),
                    _ => if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) { REM_TEXT.with_borrow_mut(|t| if t.chars().count() < 80 { t.push(ch) }) },
                }
            } else if k == Kind::Start && GROUP_RENAME.with_borrow(|r| r.is_some()) {
                handle_group_rename_char(hw, c);
            } else if k == Kind::Wifi && PASS.with_borrow(|p| p.is_some()) {
                if c == 13 {
                    if let Some((i, p)) = PASS.take() {
                        NETS.with_borrow(|n| wifi_join(&n[i], &p));
                    }
                } else if let Some(p) = PASS.with_borrow_mut(|p| p.as_mut().map(|p| &mut p.1 as *mut String)) {
                    let p = &mut *p;
                    if c == 8 {
                        p.pop();
                    } else if let Some(ch) = char::from_u32(c).filter(|_| c >= 32) {
                        p.push(ch);
                    }
                }
            } else if k == Kind::Menu {
                let ch: String = char::from_u32(c).into_iter().flat_map(char::to_lowercase).collect();
                let hit = MKEYS.with_borrow_mut(|(typed, keys)| {
                    typed.push_str(&if ch.is_ascii() { ch } else { flip_layout(&ch) });
                    let hit = keys.iter().position(|k| *k == typed.as_str());
                    if !keys.iter().any(|k| k.starts_with(typed.as_str())) {
                        typed.clear();
                    }
                    hit
                });
                if let Some(i) = hit {
                    pick_menu(i);
                    return 0;
                }
            } else if k == Kind::Start {
                if c == 13 {
                    if style() == i18n::style::Style::Win7 && POWER_MENU.get() {
                        POWER_MENU.set(false); // Enter closes the power menu, it does not launch a row behind it
                    } else if !crate::mac() && OPEN_PIN_GROUP.get().is_some() {
                        if activate_pin_group_sel() {
                            close();
                            return 0;
                        }
                    } else if !crate::mac() {
                        if activate_start_sel(size(Kind::Start).0) {
                            close();
                            return 0;
                        }
                    } else {
                        run_act(enter_target(hw), zeroed(), 0);
                        return 0;
                    }
                } else if c == 22 {
                    // Ctrl+V: the search field is owner-drawn, so no EDIT control ever receives WM_PASTE
                    let mut clip = None;
                    for _ in 0..3 {
                        clip = unsafe { crate::hist::get_text_capped(hw, 256) };
                        if clip.is_some() { break }
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                    if let Some(clip) = clip {
                        if ime::query_paste(&clip) {
                            CHOSEN.set(false);
                            query_changed(hw);
                        }
                    }
                } else {
                    if ime::query_char(c) {
                        CHOSEN.set(false);
                        query_changed(hw);
                    }
                }
            }
            InvalidateRect(hw, null(), 0);
            repaint_bar();
        }
        _ => return DefWindowProcW(hw, msg, wp, lp),
    }
    0
}
