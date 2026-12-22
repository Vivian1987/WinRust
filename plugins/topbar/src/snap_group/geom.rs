use super::*;


pub(super) fn rect_to_arr(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

pub(super) fn arr_to_rect(a: [i32; 4]) -> RECT {
    RECT { left: a[0], top: a[1], right: a[2], bottom: a[3] }
}

pub(super) fn width(r: [i32; 4]) -> i64 {
    i64::from(r[2]).saturating_sub(i64::from(r[0])).max(0)
}

pub(super) fn height(r: [i32; 4]) -> i64 {
    i64::from(r[3]).saturating_sub(i64::from(r[1])).max(0)
}

pub(super) fn area(r: [i32; 4]) -> i64 {
    width(r).saturating_mul(height(r))
}

pub(super) fn intersect(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

pub(super) fn clamp_to(r: [i32; 4], bounds: [i32; 4]) -> [i32; 4] {
    intersect(r, bounds)
}

pub(super) fn union_area(rects: &[[i32; 4]]) -> i64 {
    if rects.is_empty() {
        return 0;
    }
    let mut xs: Vec<i32> = Vec::with_capacity(rects.len() * 2);
    let mut ys: Vec<i32> = Vec::with_capacity(rects.len() * 2);
    for r in rects {
        if width(*r) > 0 && height(*r) > 0 {
            xs.push(r[0]);
            xs.push(r[2]);
            ys.push(r[1]);
            ys.push(r[3]);
        }
    }
    xs.sort_unstable();
    xs.dedup();
    ys.sort_unstable();
    ys.dedup();
    let mut total = 0i64;
    for xi in 0..xs.len().saturating_sub(1) {
        let (x0, x1) = (xs[xi], xs[xi + 1]);
        let dx = i64::from(x1) - i64::from(x0);
        for yi in 0..ys.len().saturating_sub(1) {
            let (y0, y1) = (ys[yi], ys[yi + 1]);
            if rects.iter().any(|r| r[0] <= x0 && r[2] >= x1 && r[1] <= y0 && r[3] >= y1) {
                total = total.saturating_add(dx.saturating_mul(i64::from(y1) - i64::from(y0)));
            }
        }
    }
    total
}

pub(super) fn near(a: i32, b: i32, tol: i32) -> bool {
    (i64::from(a) - i64::from(b)).abs() <= i64::from(tol)
}

pub(super) fn overlaps_range(a0: i32, a1: i32, b0: i32, b1: i32, tol: i32) -> bool {
    i64::from(a1.min(b1)) - i64::from(a0.max(b0)) > -i64::from(tol)
}

/// applying a `gap` inset on internal edges (edges that do not sit on the outer `work` border).
pub(crate) fn project_pane(canvas: [i32; 4], work: [i32; 4], pane: [i32; 4], gap: i32) -> Option<[i32; 4]> {
    let cw = width(canvas);
    let ch = height(canvas);
    let ww = width(work);
    let wh = height(work);
    if cw <= 0 || ch <= 0 || ww <= 0 || wh <= 0 {
        return None;
    }
    let p = clamp_to(pane, work);
    if width(p) <= 0 || height(p) <= 0 {
        return None;
    }
    let map_x = |x: i32| i64::from(canvas[0]) + (i64::from(x) - i64::from(work[0])) * cw / ww;
    let map_y = |y: i32| i64::from(canvas[1]) + (i64::from(y) - i64::from(work[1])) * ch / wh;
    let g = i64::from(gap.max(0));
    let mut left = map_x(p[0]);
    let mut top = map_y(p[1]);
    let mut right = map_x(p[2]);
    let mut bottom = map_y(p[3]);
    // Inset only internal edges so outer borders align flush with the canvas.
    let edge_eps = (ww.max(wh) / 64).max(4);
    if i64::from(p[0]) - i64::from(work[0]) > edge_eps {
        left += g;
    }
    if i64::from(work[2]) - i64::from(p[2]) > edge_eps {
        right -= g;
    }
    if i64::from(p[1]) - i64::from(work[1]) > edge_eps {
        top += g;
    }
    if i64::from(work[3]) - i64::from(p[3]) > edge_eps {
        bottom -= g;
    }
    let left = left.clamp(i64::from(canvas[0]), i64::from(canvas[2]) - 1);
    let top = top.clamp(i64::from(canvas[1]), i64::from(canvas[3]) - 1);
    let right = right.clamp(left + 1, i64::from(canvas[2]));
    let bottom = bottom.clamp(top + 1, i64::from(canvas[3]));
    Some([left as i32, top as i32, right as i32, bottom as i32])
}

pub(super) fn rects_close(a: [i32; 4], b: [i32; 4], tol: i32) -> bool {
    (0..4).all(|i| near(a[i], b[i], tol))
}

