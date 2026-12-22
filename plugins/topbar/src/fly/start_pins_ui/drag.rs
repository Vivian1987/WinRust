//! Pin tile drag tracking, live reorder animation, and tile glide interpolation.

use super::*;
use super::group::{pt_in_rect};

pub(in crate::fly) fn drag_crossed(down: (i32, i32), cur: (i32, i32)) -> bool {
    let (dx, dy) = (cur.0 - down.0, cur.1 - down.1);
    let lim = sc(6);
    dx * dx + dy * dy >= lim * lim
}

pub(super) fn top_drop_hit(pin_layout: &crate::start_pins::PinLayout, w: i32, from: usize, pt: (i32, i32)) -> Option<(usize, crate::start_pins::DropAction, RECT)> {
    if pt.1 < sc(list_y()) || pt.1 >= sc(start_vp_bottom()) {
        return None;
    }
    let dragged_is_group = matches!(pin_layout.items.get(from), Some(crate::start_pins::StartItem::Group { .. }));
    let sy = SCROLL_Y.get();
    let cw = (w - 24) / GRID_COLS as i32;
    let pin_top = START_HEADER_H;
    for idx in 0..pin_layout.items.len() {
        let (c, row) = ((idx % GRID_COLS) as i32, (idx / GRID_COLS) as i32);
        let rc = start_node_rect(12 + c * cw, pin_top + row * PIN_H, 12 + (c + 1) * cw, pin_top + (row + 1) * PIN_H, sy);
        if pt_in_rect(rc, pt.0, pt.1) {
            let action = crate::start_pins::classify_drop(dragged_is_group, from, idx, pt.0 - rc.left, rc.right - rc.left);
            return Some((idx, action, rc));
        }
    }
    None
}

pub(in crate::fly) fn clear_tile_glide() {
    TILE_GLIDE.with_borrow_mut(HashMap::clear);
}

pub(in crate::fly) fn pin_item_glide_key(item: &crate::start_pins::StartItem) -> String {
    match item {
        crate::start_pins::StartItem::App(p) => format!("a:{}", p.to_lowercase()),
        crate::start_pins::StartItem::Group { name, apps } => {
            format!("g:{}:{}", name, apps.first().map(|s| s.to_lowercase()).unwrap_or_default())
        }
    }
}

pub(in crate::fly) fn group_member_glide_key(path: &str) -> String {
    format!("m:{}", path.to_lowercase())
}

pub(super) fn tile_glide_current(key: &str, now: std::time::Instant) -> (f32, f32) {
    TILE_GLIDE.with_borrow(|m| {
        let Some(&(dx, dy, t0)) = m.get(key) else { return (0.0, 0.0) };
        let elapsed = now.saturating_duration_since(t0).as_secs_f32() * 1000.0;
        if elapsed >= TILE_GLIDE_MS {
            return (0.0, 0.0);
        }
        let rem = 1.0 - ease(elapsed / TILE_GLIDE_MS);
        (dx * rem, dy * rem)
    })
}

pub(in crate::fly) fn tile_glide_offset(key: &str, now: std::time::Instant) -> (i32, i32) {
    let (off, active) = TILE_GLIDE.with_borrow_mut(|m| {
        let Some(&(dx, dy, t0)) = m.get(key) else { return ((0, 0), false) };
        let elapsed = now.saturating_duration_since(t0).as_secs_f32() * 1000.0;
        if elapsed >= TILE_GLIDE_MS {
            m.remove(key);
            return ((0, 0), false);
        }
        let rem = 1.0 - ease(elapsed / TILE_GLIDE_MS);
        (((dx * rem).round() as i32, (dy * rem).round() as i32), true)
    });
    if active {
        BUSY.set(true);
    }
    off
}

/// Shared diff helper that seeds `TILE_GLIDE` offsets from previous visual positions to new slot origins.
pub(super) fn seed_tile_glide(old_pos: &[(String, f32, f32)], new_slots: impl Iterator<Item = (String, i32, i32)>, now: std::time::Instant) {
    let old_map: HashMap<&str, (f32, f32)> = old_pos.iter().map(|(k, x, y)| (k.as_str(), (*x, *y))).collect();
    TILE_GLIDE.with_borrow_mut(|m| {
        for (key, nx, ny) in new_slots {
            if let Some(&(ox, oy)) = old_map.get(key.as_str()) {
                let (dx, dy) = (ox - nx as f32, oy - ny as f32);
                if dx.abs() > 0.5 || dy.abs() > 0.5 {
                    m.insert(key, (dx, dy, now));
                } else {
                    m.remove(&key);
                }
            }
        }
    });
}

/// Safely cancels any active pin drag, releasing mouse capture and persisting dirty reorders.
pub(in crate::fly) unsafe fn cancel_pin_drag(release_capture: bool) {
    if let Some(d) = PIN_DRAG.take() {
        if release_capture && d.active {
            ReleaseCapture();
        }
        if d.dirty {
            let layout = lock_pins();
            save_pins(&layout);
        }
    }
    clear_tile_glide();
}

pub(in crate::fly) fn sync_start_after_pin_change(empty_now: bool) {
    if empty_now {
        unsafe {
            close_pin_group(FH.get(), false);
            cancel_pin_drag(true);
        }
    } else if let Some(og) = OPEN_PIN_GROUP.get() {
        let still_group = matches!(lock_pins().items.get(og.idx), Some(crate::start_pins::StartItem::Group { .. }));
        if !still_group {
            unsafe { close_pin_group(FH.get(), false) };
        }
    }
    clamp_start_scroll(size(Kind::Start).0);
}

pub(in crate::fly) unsafe fn live_pin_drag(d: &mut PinDrag) {
    let (w, h) = size(Kind::Start);
    match d.src {
        PinDragSrc::Top(from) => {
            let mut layout = lock_pins();
            let Some((_, crate::start_pins::DropAction::Reorder(to), _)) = top_drop_hit(&layout, w, from, d.cur) else {
                return;
            };
            if to == from {
                return;
            }
            let now = std::time::Instant::now();
            let sy = SCROLL_Y.get();
            let cw = (w - 24) / GRID_COLS as i32;
            let slot_xy = |idx: usize| -> (i32, i32) {
                let (c, row) = ((idx % GRID_COLS) as i32, (idx / GRID_COLS) as i32);
                let rc = start_node_rect(12 + c * cw, START_HEADER_H + row * PIN_H, 12 + (c + 1) * cw, START_HEADER_H + (row + 1) * PIN_H, sy);
                (rc.left, rc.top)
            };
            let old_pos: Vec<(String, f32, f32)> = layout.items.iter().enumerate().map(|(i, item)| {
                let key = pin_item_glide_key(item);
                let (bx, by) = slot_xy(i);
                let (gx, gy) = tile_glide_current(&key, now);
                (key, bx as f32 + gx, by as f32 + gy)
            }).collect();
            if !layout.reorder_top(from, to) {
                return;
            }
            d.src = PinDragSrc::Top(to);
            d.dirty = true;
            PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
            seed_tile_glide(
                &old_pos,
                layout.items.iter().enumerate().filter(|&(i, _)| i != to).map(|(i, item)| {
                    let (nx, ny) = slot_xy(i);
                    (pin_item_glide_key(item), nx, ny)
                }),
                now,
            );
        }
        PinDragSrc::Member { group, member } => {
            let scroll_row = OPEN_PIN_GROUP.get().map_or(0, |og| og.scroll_row);
            let mut layout = lock_pins();
            let member_count = match layout.items.get(group) {
                Some(crate::start_pins::StartItem::Group { apps, .. }) => apps.len(),
                _ => return,
            };
            if member_count == 0 {
                return;
            }
            let vis_rows = group_visible_rows(h, member_count);
            let card = group_card_rect(w, h, member_count);
            if !pt_in_rect(card, d.cur.0, d.cur.1) {
                return;
            }
            let mut to = None;
            for j in 0..member_count {
                if let Some(mrc) = group_member_rect(card, j, scroll_row, vis_rows) {
                    if pt_in_rect(mrc, d.cur.0, d.cur.1) {
                        to = Some(crate::start_pins::reorder_index(member, j, d.cur.0 - mrc.left, mrc.right - mrc.left));
                        break;
                    }
                }
            }
            let Some(to) = to else { return };
            if to == member {
                return;
            }
            let now = std::time::Instant::now();
            let old_pos: Vec<(String, f32, f32)> = match layout.items.get(group) {
                Some(crate::start_pins::StartItem::Group { apps, .. }) => apps.iter().enumerate().filter_map(|(j, path)| {
                    let mrc = group_member_rect(card, j, scroll_row, vis_rows)?;
                    let key = group_member_glide_key(path);
                    let (gx, gy) = tile_glide_current(&key, now);
                    Some((key, mrc.left as f32 + gx, mrc.top as f32 + gy))
                }).collect(),
                _ => return,
            };
            if !layout.reorder_in_group(group, member, to) {
                return;
            }
            d.src = PinDragSrc::Member { group, member: to };
            d.dirty = true;
            PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
            if let Some(crate::start_pins::StartItem::Group { apps, .. }) = layout.items.get(group) {
                seed_tile_glide(
                    &old_pos,
                    apps.iter().enumerate().filter(|&(j, _)| j != to).filter_map(|(j, path)| {
                        let mrc = group_member_rect(card, j, scroll_row, vis_rows)?;
                        Some((group_member_glide_key(path), mrc.left, mrc.top))
                    }),
                    now,
                );
            }
        }
    }
}

pub(in crate::fly) fn pin_drop_preview(w: i32, d: PinDrag) -> Option<(usize, crate::start_pins::DropAction, RECT)> {
    let PinDragSrc::Top(from) = d.src else { return None };
    if !d.active {
        return None;
    }
    let layout = lock_pins();
    top_drop_hit(&layout, w, from, d.cur)
}

