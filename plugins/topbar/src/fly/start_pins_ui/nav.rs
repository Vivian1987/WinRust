//! Start menu keyboard navigation and app/pin activation.

use super::*;
use super::layout::{pin_tile_rect, start_vp_h};
use super::rename::{cancel_group_rename};
use super::layout::{recent_horizontal, visible_pin_count};

pub(in crate::fly) fn move_start_sel(w: i32, wp: usize) -> bool {
    // Win7: single-column linear list — Down/Up/Left/Right all move by one row.
    if style() == i18n::style::Style::Win7 {
        let (_, total) = win7_rows();
        if total == 0 {
            return false;
        }
        let cur = SEL.get().min(total - 1);
        let down = wp == VK_DOWN as usize || wp == VK_RIGHT as usize;
        let up = wp == VK_UP as usize || wp == VK_LEFT as usize;
        if !down && !up {
            return false;
        }
        let next = if down { (cur + 1).min(total - 1) } else { cur.saturating_sub(1) };
        SEL.set(next);
        // Scroll to keep the selected row in view (logical px; the list ends at the real panel height).
        let (_, h) = size(Kind::Start);
        let avail = win7::rows_avail(h);
        let row_top = win7::TOP_MARGIN + next as i32 * win7::ROW_H;
        let row_bottom = row_top + win7::ROW_H;
        let sy = SCROLL_Y.get();
        let vp_top = win7::TOP_MARGIN + sy;
        let vp_bottom = vp_top + avail;
        let mut next_sy = sy;
        if row_top < vp_top {
            next_sy = (row_top - win7::TOP_MARGIN).max(0);
        } else if row_bottom > vp_bottom {
            next_sy = (row_bottom - avail - win7::TOP_MARGIN).max(0);
        }
        SCROLL_Y.set(next_sy.clamp(0, win7::max_scroll(h, total)));
        return true;
    }
    let layout = start_layout(w);
    let total = layout.pin_count + layout.app_count;
    if total == 0 {
        return false;
    }
    let cur = SEL.get().min(total - 1);
    let in_pin = cur < layout.pin_count;
    let is_lr = wp == VK_LEFT as usize || wp == VK_RIGHT as usize;
    let in_recent = !in_pin && cur - layout.pin_count < layout.recent_count;
    let horizontal_keys = in_pin || if in_recent { layout.horizontal_recent } else { layout.all_grid };
    if is_lr && !horizontal_keys {
        return false;
    }
    let next = if in_recent && is_lr {
        recent_horizontal(cur, layout.pin_count, layout.recent_count, wp == VK_RIGHT as usize)
    } else if layout.recent_count > 0 && !is_lr {
        let rects = layout.nodes.iter().filter_map(|n| match *n {
            StartNode::PinTile { idx, left, top, right, .. } => Some((idx, left + right, top)),
            StartNode::AppRow { idx, left, top, right, .. } => Some((layout.pin_count + idx, left + right, top)),
            _ => None,
        });
        let (_, x, y) = rects.clone().find(|r| r.0 == cur).unwrap_or((cur, 0, 0));
        let down = wp == VK_DOWN as usize;
        rects.filter(|r| if down { r.2 > y } else { r.2 < y })
            .min_by_key(|r| (r.2.abs_diff(y), r.1.abs_diff(x)))
            .map_or(cur, |r| r.0)
    } else if in_pin {
        match wp as u16 {
            VK_LEFT => cur.saturating_sub(1),
            VK_RIGHT => (cur + 1).min(total - 1),
            VK_UP => cur.saturating_sub(GRID_COLS),
            VK_DOWN => {
                if cur + GRID_COLS < layout.pin_count {
                    cur + GRID_COLS
                } else if cur / GRID_COLS < (layout.pin_count - 1) / GRID_COLS {
                    layout.pin_count - 1
                } else if layout.app_count > 0 {
                    if layout.all_grid {
                        layout.pin_count + (cur % GRID_COLS).min(layout.app_count - 1)
                    } else {
                        layout.pin_count
                    }
                } else {
                    cur
                }
            }
            _ => cur,
        }
    } else {
        let ai = cur - layout.pin_count;
        if layout.all_grid {
            match wp as u16 {
                VK_LEFT => cur.saturating_sub(1),
                VK_RIGHT => (cur + 1).min(total - 1),
                VK_DOWN => (cur + GRID_COLS).min(total - 1),
                VK_UP => {
                    if ai >= GRID_COLS {
                        cur - GRID_COLS
                    } else if layout.pin_count > 0 {
                        let last_row_start = ((layout.pin_count - 1) / GRID_COLS) * GRID_COLS;
                        (last_row_start + ai).min(layout.pin_count - 1)
                    } else {
                        0
                    }
                }
                _ => cur,
            }
        } else {
            match wp as u16 {
                VK_DOWN => (cur + 1).min(total - 1),
                VK_UP => cur.saturating_sub(1),
                _ => cur,
            }
        }
    };
    SEL.set(next);
    let bounds = layout.nodes.iter().find_map(|n| match *n {
        StartNode::PinTile { idx, top, bottom, .. } if next < layout.pin_count && idx == next => Some((top, bottom)),
        StartNode::AppRow { idx, top, bottom, .. } if next >= layout.pin_count && idx == next - layout.pin_count => Some((top, bottom)),
        _ => None,
    });
    if let Some((top, bottom)) = bounds {
        let vp_h = start_vp_h();
        let mut sy = SCROLL_Y.get();
        if next == 0 {
            sy = 0;
        } else if top < sy {
            sy = top;
        } else if bottom > sy + vp_h {
            sy = bottom - vp_h;
        }
        SCROLL_Y.set(sy.clamp(0, max_scroll_y(layout.content_h)));
    }
    true
}

pub(in crate::fly) unsafe fn activate_start_sel(w: i32) -> bool {
    // Win7: sel is a row index (0..N in the left-column linear list).
    if style() == i18n::style::Style::Win7 {
        let (pin_n, total) = win7_rows();
        if total == 0 {
            return false;
        }
        let sel = SEL.get().min(total - 1);
        if sel < pin_n {
            // Activate pinned item: open its app or group.
            let item = lock_pins().items.get(sel).cloned();
            match item {
                Some(crate::start_pins::StartItem::App(path)) => {
                    launch_path(&path);
                    return true;
                }
                Some(crate::start_pins::StartItem::Group { .. }) => {
                    // Enter on a group row opens the group card, as in the other styles; Start stays open.
                    open_pin_group_at(sel, win7::left_row(sel, SCROLL_Y.get()));
                    return false;
                }
                _ => { return false; }
            }
        } else {
            // Launch from filtered list.
            let ai = sel - pin_n;
            if launch(ai) {
                return true;
            }
            return false;
        }
    }
    let query_empty = QUERY.with_borrow(|q| q.is_empty());
    let pin_count = visible_pin_count(query_empty);
    let sel = SEL.get();
    if sel < pin_count {
        activate_pin_item(w, sel)
    } else {
        launch(sel - pin_count)
    }
}

pub(in crate::fly) fn app_name_for_path(apps: &[AppEntry], path: &str) -> String {
    if let Some(a) = apps.iter().find(|a| a.path_str.eq_ignore_ascii_case(path)) {
        return a.name.clone();
    }
    let stem = std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy().to_string();
    stem.chars().take(1).flat_map(char::to_uppercase).chain(stem.chars().skip(1)).collect()
}

pub(in crate::fly) unsafe fn launch_path(path: &str) {
    let store_name = lock_apps().iter().find(|a| a.path_str.eq_ignore_ascii_case(path) && a.is_store).map(|a| a.name.clone());
    if let Some(name) = store_name {
        bump_name(&name);
    }
    open(&wide(path));
}

pub(super) unsafe fn activate_pin_item(w: i32, idx: usize) -> bool {
    let item = lock_pins().items.get(idx).cloned();
    match item {
        Some(crate::start_pins::StartItem::App(path)) => {
            launch_path(&path);
            true
        }
        Some(crate::start_pins::StartItem::Group { .. }) => {
            let from = pin_tile_rect(w, idx).unwrap_or_else(|| r(w / 2 - 44, list_y(), w / 2 + 44, list_y() + PIN_H));
            open_pin_group_at(idx, from);
            false
        }
        None => false,
    }
}

/// Opens the Pinned Group card for pin `idx`, growing from `from` (the clicked tile or row). Shared by every style
/// that can open a group card, including Win7, where the card grows out of the group's left-column row.
pub(in crate::fly) unsafe fn open_pin_group_at(idx: usize, from: RECT) {
    OPEN_PIN_GROUP.set(Some(OpenPinGroup { idx, from, t0: std::time::Instant::now(), scroll_row: 0, sel: 0 }));
    cancel_group_rename(FH.get());
}

