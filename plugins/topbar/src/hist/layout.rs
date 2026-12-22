//! Clipboard history panel geometry, text preview formatting, and hit testing.

use super::*;

/// Text preview formatted cleanly for multi-line card display (collapses excessive blank lines/tabs).
pub(super) fn preview_text(s: &str) -> String {
    let mut lines = Vec::new();
    for line in s.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.split_whitespace().collect::<Vec<_>>().join(" "));
            if lines.len() == 4 {
                break;
            }
        }
    }
    let joined = if lines.is_empty() {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        lines.join("\n")
    };
    if joined.chars().count() > 240 {
        format!("{}…", joined.chars().take(240).collect::<String>())
    } else {
        joined
    }
}

/// Scales `(w, h)` proportionally to fit inside `(max_w, max_h)`.
pub(super) fn fit_image(w: i32, h: i32, max_w: i32, max_h: i32) -> (i32, i32) {
    if w <= 0 || h <= 0 || max_w <= 0 || max_h <= 0 {
        return (max_w.max(1), max_h.max(1));
    }
    let s = (max_w as f32 / w as f32).min(max_h as f32 / h as f32).min(1.0);
    (((w as f32 * s).round() as i32).max(1), ((h as f32 * s).round() as i32).max(1))
}

/// Clamps a `(w, h)` popup into the monitor's work area `work` with an 8px margin.
pub(super) fn clamp_to_work(x: i32, y: i32, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let min_x = work.left + 8;
    let max_x = (work.right - w - 8).max(min_x);
    let min_y = work.top + 8;
    let max_y = (work.bottom - h - 8).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

/// Logical height of all cards stacked, and panel logical height.
pub(super) fn content_and_panel_h(v: &[Entry]) -> (i32, i32) {
    if v.is_empty() {
        return (0, HEAD_H + EMPTY_H);
    }
    let cards: i32 = v.iter().map(|e| e.card_height() + CARD_GAP).sum::<i32>() + 6;
    let total = (HEAD_H + cards).clamp(HEAD_H + TEXT_CARD_H + 18, PANEL_MAX_H);
    (cards, total)
}

pub(super) fn max_scroll(v: &[Entry], panel_h: i32) -> i32 {
    let (content_h, _) = content_and_panel_h(v);
    let view_h = (panel_h - HEAD_H).max(0);
    (content_h - view_h).max(0)
}

pub(super) fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: crate::sc(l), top: crate::sc(t), right: crate::sc(r), bottom: crate::sc(b) }
}

pub(super) fn pt_in(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub(super) fn close_btn_rect() -> RECT {
    rc(PANEL_W - 34, 6, PANEL_W - 10, 26)
}

/// Right edge aligns flush with the clipboard cards (`PANEL_W - PAD_X`).
pub(super) fn clear_btn_rect() -> RECT {
    rc(PANEL_W - PAD_X - 88, 30, PANEL_W - PAD_X, 56)
}

/// Logical `(top, bottom)` of each card inside the scroll container (before scroll offset).
pub(super) fn card_spans(v: &[Entry]) -> Vec<(i32, i32)> {
    let mut y = 2;
    v.iter()
        .map(|e| {
            let h = e.card_height();
            let span = (y, y + h);
            y += h + CARD_GAP;
            span
        })
        .collect()
}

pub(super) fn card_rects(top: i32, bottom: i32, scroll: i32) -> (RECT, RECT, RECT) {
    let t = HEAD_H + top - scroll;
    let b = HEAD_H + bottom - scroll;
    let card = rc(PAD_X, t, PANEL_W - PAD_X, b);
    let rx = PANEL_W - PAD_X - 8 - BTN_SZ;
    let rem = rc(rx, t + 8, rx + BTN_SZ, t + 8 + BTN_SZ);
    let pin = rc(rx, b - 8 - BTN_SZ, rx + BTN_SZ, b - 8);
    (card, rem, pin)
}

pub(super) fn hit_test(v: &[Entry], scroll: i32, panel_h: i32, x: i32, y: i32) -> Option<Hit> {
    if pt_in(close_btn_rect(), x, y) {
        return Some(Hit::Close);
    }
    if v.iter().any(|e| !e.pinned) && pt_in(clear_btn_rect(), x, y) {
        return Some(Hit::Clear);
    }
    let view_top = crate::sc(HEAD_H);
    let view_bot = crate::sc(panel_h);
    if y < view_top || y >= view_bot {
        return None;
    }
    for (i, (top, bottom)) in card_spans(v).into_iter().enumerate() {
        let (card, rem, pin) = card_rects(top, bottom, scroll);
        if card.bottom <= view_top || card.top >= view_bot {
            continue;
        }
        if pt_in(rem, x, y) {
            return Some(Hit::Remove(i));
        }
        if pt_in(pin, x, y) {
            return Some(Hit::Pin(i));
        }
        if pt_in(card, x, y) {
            return Some(Hit::Card(i));
        }
    }
    None
}

