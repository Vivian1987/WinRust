use super::*;
pub(crate) fn hit_top_bar(layout: &TopBarLayout, pt: (i32, i32)) -> Option<TopAction> {
    layout.items.iter().find(|(_, r)| r.contains(pt)).map(|(a, _)| *a)
}

pub(crate) fn hit_sel_bar(layout: &SelBarLayout, pt: (i32, i32)) -> Option<SelAction> {
    layout.items.iter().find(|(_, r)| r.contains(pt)).map(|(a, _)| *a)
}

pub(crate) fn top_rect(layout: &TopBarLayout, act: TopAction) -> Option<Rect> {
    layout.items.iter().find(|(a, _)| *a == act).map(|(_, r)| *r)
}

pub(crate) fn sel_tool_rect(layout: &SelBarLayout, tool: Tool) -> Option<Rect> {
    layout.items.iter().find(|(a, _)| *a == SelAction::Tool(tool)).map(|(_, r)| *r)
}

/// Hit-tests the 4 corners and 4 edges of `sel` within `radius` pixels.
pub(crate) fn hit_handle(sel: Rect, pt: (i32, i32), radius: i32) -> Option<Handle> {
    let near = |a: i32, b: i32| (a - b).abs() <= radius;
    let in_x = pt.0 >= sel.left - radius && pt.0 <= sel.right + radius;
    let in_y = pt.1 >= sel.top - radius && pt.1 <= sel.bottom + radius;
    if !in_x || !in_y {
        return None;
    }
    match (near(pt.0, sel.left), near(pt.0, sel.right), near(pt.1, sel.top), near(pt.1, sel.bottom)) {
        (true, _, true, _) => Some(Handle::NW),
        (_, true, true, _) => Some(Handle::NE),
        (true, _, _, true) => Some(Handle::SW),
        (_, true, _, true) => Some(Handle::SE),
        (_, _, true, _) => Some(Handle::N),
        (_, _, _, true) => Some(Handle::S),
        (true, _, _, _) => Some(Handle::W),
        (_, true, _, _) => Some(Handle::E),
        _ => None,
    }
}

/// Updates `orig` by dragging `handle` to `pt`, clamped inside `bounds`.
pub(crate) fn apply_resize(orig: Rect, handle: Handle, pt: (i32, i32), bounds: Rect) -> Rect {
    let (mut l, mut t, mut r, mut b) = (orig.left, orig.top, orig.right, orig.bottom);
    match handle {
        Handle::NW => { l = pt.0; t = pt.1; }
        Handle::N => { t = pt.1; }
        Handle::NE => { r = pt.0; t = pt.1; }
        Handle::E => { r = pt.0; }
        Handle::SE => { r = pt.0; b = pt.1; }
        Handle::S => { b = pt.1; }
        Handle::SW => { l = pt.0; b = pt.1; }
        Handle::W => { l = pt.0; }
    }
    Rect::from_corners((l, t), (r, b)).clamp_to(bounds)
}

/// Moves `orig` by `(pt - start)`, keeping its width and height intact inside `bounds`.
pub(crate) fn apply_move(orig: Rect, start: (i32, i32), pt: (i32, i32), bounds: Rect) -> Rect {
    let (w, h) = (orig.w(), orig.h());
    let max_l = (bounds.right - w).max(bounds.left);
    let max_t = (bounds.bottom - h).max(bounds.top);
    let left = (orig.left + pt.0 - start.0).clamp(bounds.left, max_l);
    let top = (orig.top + pt.1 - start.1).clamp(bounds.top, max_t);
    Rect { left, top, right: left + w, bottom: top + h }
}

/// Keeps a pinned preview window's outer rect locked to the source bitmap's aspect ratio (accounting for 4px border).
/// `edge` uses Win32 `WMSZ_*` values (1: left, 2: right, 3: top, 4: top-left, 5: top-right, 6: bottom, 7: bottom-left, 8: bottom-right).
pub(crate) fn pin_aspect_rect(edge: u32, r: Rect, src_w: i32, src_h: i32) -> Rect {
    let (sw, sh) = (src_w.max(1) as f64, src_h.max(1) as f64);
    let min_dim = 64;
    let cw = (r.w() - 4).max(min_dim);
    let ch = (r.h() - 4).max(min_dim);
    let (new_w, new_h) = match edge {
        3 | 6 => (((ch as f64) * sw / sh).round() as i32 + 4, ch + 4),
        _ => (cw + 4, ((cw as f64) * sh / sw).round() as i32 + 4),
    };
    let (new_w, new_h) = (new_w.max(min_dim + 4), new_h.max(min_dim + 4));
    match edge {
        1 | 4 | 7 => {
            let left = r.right - new_w;
            let top = if edge == 4 { r.bottom - new_h } else { r.top };
            Rect { left, top, right: r.right, bottom: top + new_h }
        }
        3 | 5 => {
            let top = r.bottom - new_h;
            Rect { left: r.left, top, right: r.left + new_w, bottom: r.bottom }
        }
        _ => Rect { left: r.left, top: r.top, right: r.left + new_w, bottom: r.top + new_h },
    }
}

/// First (topmost Z-order) window rectangle containing `pt`.
pub(crate) fn window_at(windows: &[Rect], pt: (i32, i32)) -> Option<Rect> {
    windows.iter().copied().find(|r| r.contains(pt))
}

/// Two wing tip coordinates for an arrowhead pointing from `a` to `b`.
pub(crate) fn arrow_wings(a: (i32, i32), b: (i32, i32), head_len: f32) -> [(f32, f32); 2] {
    let angle = ((b.1 - a.1) as f32).atan2((b.0 - a.0) as f32);
    let spread = std::f32::consts::FRAC_PI_6;
    let (bx, by) = (b.0 as f32, b.1 as f32);
    [
        (bx - head_len * (angle - spread).cos(), by - head_len * (angle - spread).sin()),
        (bx - head_len * (angle + spread).cos(), by - head_len * (angle + spread).sin()),
    ]
}
