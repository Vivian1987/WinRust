//! Inline pin group title renaming (keyboard, mouse selection, clipboard).

use super::*;
use super::group::{group_rename_hit_char};
use super::group::{reset_caret_timer, stop_caret_timer};

pub(in crate::fly) unsafe fn start_group_rename(hw: HWND, title_rc: RECT, x: i32) {
    let existing = GROUP_RENAME.with_borrow(|slot| slot.as_ref().map(|r| r.buf.clone()));
    if let Some(buf) = existing {
        let hit = group_rename_hit_char(hw, title_rc, &buf, x);
        GROUP_RENAME.with_borrow_mut(|slot| {
            if let Some(r) = slot.as_mut() {
                r.cursor = hit;
                r.anchor = hit;
                r.dragging = true;
            }
        });
        reset_caret_timer(hw);
        SetCapture(hw);
        return;
    }
    if let Some((_, name, _)) = open_group_snapshot() {
        let hit = group_rename_hit_char(hw, title_rc, &name, x);
        GROUP_RENAME.set(Some(GroupRename { buf: name, cursor: hit, anchor: hit, dragging: true }));
        reset_caret_timer(hw);
        SetCapture(hw);
    }
}

pub(super) unsafe fn cancel_group_rename(hw: HWND) {
    end_group_rename_drag();
    GROUP_RENAME.set(None);
    stop_caret_timer(hw);
}

pub(in crate::fly) unsafe fn commit_group_rename(hw: HWND) {
    end_group_rename_drag();
    stop_caret_timer(hw);
    let Some(r) = GROUP_RENAME.take() else { return };
    let Some(og) = OPEN_PIN_GROUP.get() else { return };
    let mut layout = lock_pins();
    if layout.rename_group(og.idx, &r.buf) {
        save_pins(&layout);
    }
}

pub(in crate::fly) unsafe fn handle_group_rename_move(hw: HWND, wp: WPARAM, x: i32) {
    if !GROUP_RENAME.with_borrow(|slot| slot.as_ref().is_some_and(|r| r.dragging)) {
        return;
    }
    if (wp & 1) == 0 /* MK_LBUTTON */ {
        end_group_rename_drag();
    } else if let Some((_, _, members)) = open_group_snapshot() {
        let (sw, sh) = size(Kind::Start);
        let title_rc = group_title_rect(group_card_rect(sw, sh, members.len()));
        let buf = GROUP_RENAME.with_borrow(|slot| slot.as_ref().map(|r| r.buf.clone()).unwrap_or_default());
        let hit = group_rename_hit_char(hw, title_rc, &buf, x);
        GROUP_RENAME.with_borrow_mut(|slot| {
            if let Some(r) = slot.as_mut() {
                r.cursor = hit;
            }
        });
        InvalidateRect(hw, null(), 0);
    }
}

pub(in crate::fly) unsafe fn handle_group_rename_key(hw: HWND, wp: usize) -> bool {
    let shift = GetKeyState(VK_SHIFT as i32) < 0;
    let handled = GROUP_RENAME.with_borrow_mut(|slot| {
        let Some(r) = slot.as_mut() else { return false };
        let len = r.buf.chars().count();
        r.cursor = r.cursor.min(len);
        r.anchor = r.anchor.min(len);
        match wp as u16 {
            VK_LEFT => {
                if !shift && r.has_sel() {
                    r.cursor = r.sel_range().0;
                } else {
                    r.cursor = r.cursor.saturating_sub(1);
                }
                if !shift {
                    r.anchor = r.cursor;
                }
                true
            }
            VK_RIGHT => {
                if !shift && r.has_sel() {
                    r.cursor = r.sel_range().1;
                } else {
                    r.cursor = (r.cursor + 1).min(len);
                }
                if !shift {
                    r.anchor = r.cursor;
                }
                true
            }
            VK_HOME => {
                r.cursor = 0;
                if !shift {
                    r.anchor = 0;
                }
                true
            }
            VK_END => {
                r.cursor = len;
                if !shift {
                    r.anchor = len;
                }
                true
            }
            VK_DELETE => {
                if !r.delete_sel() && r.cursor < len {
                    let b = char_byte_idx(&r.buf, r.cursor);
                    r.buf.remove(b);
                }
                true
            }
            _ => false,
        }
    });
    if handled {
        reset_caret_timer(hw);
    }
    handled
}

pub(in crate::fly) unsafe fn handle_group_rename_char(hw: HWND, c: u32) {
    match c {
        13 => {
            commit_group_rename(hw);
            return;
        }
        1 => GROUP_RENAME.with_borrow_mut(|slot| {
            if let Some(r) = slot.as_mut() {
                r.anchor = 0;
                r.cursor = r.buf.chars().count();
            }
        }), // Ctrl+A
        3 => {
            let txt = GROUP_RENAME.with_borrow(|slot| {
                let r = slot.as_ref()?;
                if r.buf.is_empty() {
                    return None;
                }
                let (lo, hi) = r.sel_range();
                if lo < hi {
                    Some(r.buf[char_byte_idx(&r.buf, lo)..char_byte_idx(&r.buf, hi)].to_string())
                } else {
                    Some(r.buf.clone())
                }
            });
            if let Some(txt) = txt {
                crate::hist::set_text(hw, &txt);
            }
        } // Ctrl+C
        24 => {
            let txt = GROUP_RENAME.with_borrow_mut(|slot| {
                let r = slot.as_mut()?;
                let (lo, hi) = r.sel_range();
                if lo >= hi {
                    return None;
                }
                let (lb, hb) = (char_byte_idx(&r.buf, lo), char_byte_idx(&r.buf, hi));
                let out = r.buf[lb..hb].to_string();
                r.buf.drain(lb..hb);
                r.cursor = lo;
                r.anchor = lo;
                Some(out)
            });
            if let Some(txt) = txt {
                crate::hist::set_text(hw, &txt);
            }
        } // Ctrl+X
        22 => {
            if let Some(clip) = crate::hist::get_text_capped(hw, 40) {
                let clean: String = clip.chars().filter(|&ch| (ch as u32) >= 32 && !matches!(ch, '[' | ']')).collect();
                if !clean.is_empty() {
                    GROUP_RENAME.with_borrow_mut(|slot| {
                        if let Some(r) = slot.as_mut() {
                            r.delete_sel();
                            let len = r.buf.chars().count();
                            r.cursor = r.cursor.min(len);
                            let room = 40usize.saturating_sub(len);
                            let piece: String = clean.chars().take(room).collect();
                            let added = piece.chars().count();
                            let b = char_byte_idx(&r.buf, r.cursor);
                            r.buf.insert_str(b, &piece);
                            r.cursor += added;
                            r.anchor = r.cursor;
                        }
                    });
                }
            }
        } // Ctrl+V
        8 => GROUP_RENAME.with_borrow_mut(|slot| {
            if let Some(r) = slot.as_mut() {
                if !r.delete_sel() && r.cursor > 0 {
                    let b = char_byte_idx(&r.buf, r.cursor - 1);
                    r.buf.remove(b);
                    r.cursor -= 1;
                    r.anchor = r.cursor;
                }
            }
        }),
        127 => GROUP_RENAME.with_borrow_mut(|slot| {
            if let Some(r) = slot.as_mut() {
                if !r.delete_sel() && r.cursor > 0 {
                    let end_b = char_byte_idx(&r.buf, r.cursor);
                    let head = &r.buf[..end_b];
                    let t = head.trim_end().len();
                    let start_b = head[..t].rfind(' ').map_or(0, |i| i + 1);
                    let removed = r.buf[start_b..end_b].chars().count();
                    r.buf.drain(start_b..end_b);
                    r.cursor -= removed;
                    r.anchor = r.cursor;
                }
            }
        }),
        _ => {
            if let Some(ch) = char::from_u32(c).filter(|&ch| c >= 32 && !matches!(ch, '[' | ']')) {
                GROUP_RENAME.with_borrow_mut(|slot| {
                    if let Some(r) = slot.as_mut() {
                        r.delete_sel();
                        let len = r.buf.chars().count();
                        if len < 40 {
                            r.cursor = r.cursor.min(len);
                            let b = char_byte_idx(&r.buf, r.cursor);
                            r.buf.insert(b, ch);
                            r.cursor += 1;
                            r.anchor = r.cursor;
                        }
                    }
                });
            }
        }
    }
    reset_caret_timer(hw);
}

