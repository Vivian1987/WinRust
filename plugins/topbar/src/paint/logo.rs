//! Start button navigation metrics and Start/Windows logo rendering.

use super::*;

/// Use the same scaled size on each bar without changing hit targets.
pub(crate) fn navigation_px(r: RECT) -> Option<i32> {
    app_icon::navigation_px(opt(Opt::NavigationIconPx), display_scale(), (r.right - r.left).min(r.bottom - r.top))
}

pub(crate) unsafe fn start_logo(dc: HDC, r: RECT, hover: f32, press: f32) {
    if win7() {
        win10_logo(dc, r, hover, press);
        return;
    }
    let (cx, mid) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let g = sc(1).max(1);
    let size = navigation_px(r);
    let tile = app_icon::start_tile(size, g, icon_sc(8));
    let mut t = (tile as f32 * (1.0 + 0.12 * hover) * (1.0 - 0.2 * press)) as i32;
    if size.is_some() {
        t = t.clamp(1, ((r.right - r.left).min(r.bottom - r.top) / 2 - g).max(1));
    }
    let tint = [mix(pal().accent, pal().text, 0.35), mix(pal().accent, pal().text, 0.15), mix(pal().accent, pal().text, 0.15), pal().accent];
    for (k, (dx, dy)) in [(-1, -1), (0, -1), (-1, 0), (0, 0)].into_iter().enumerate() {
        let (px, py) = (cx + if dx < 0 { -t - g } else { g }, mid + if dy < 0 { -t - g } else { g });
        unsafe { fill(dc, RECT { left: px, top: py, right: px + t, bottom: py + t }, tint[k], sc(3)) };
    }
}

/// The Windows 10 Start logo: four light panes in a gentle perspective (the right side a little taller), growing on
/// hover and squeezing on click. On the dark Windows 7 bar it is the classic white logo with a hint of the accent.
unsafe fn win10_logo(dc: HDC, r: RECT, hover: f32, press: f32) {
    use windows_sys::Win32::Graphics::GdiPlus::{GdipFillPolygonI, Point};
    let p = pal();
    let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
    let side = (((r.bottom - r.top) as f32 * 0.40) * (1.0 + 0.08 * hover) * (1.0 - 0.10 * press)).max(6.0);
    let col = mix(p.text, p.accent, (0.55 * hover).min(1.0));
    let (x0, x1) = (cx - side / 2.0, cx + side / 2.0);
    let (tl, bl) = (cy - side * 0.42, cy + side * 0.42);
    let (tr, br) = (cy - side * 0.50, cy + side * 0.50);
    let gap = (side * 0.085).max(1.0);
    let half = gap / 2.0;
    let xm = (x0 + x1) / 2.0;
    let edge = |x: f32| {
        let t = ((x - x0) / side).clamp(0.0, 1.0);
        (tl + (tr - tl) * t, bl + (br - bl) * t)
    };
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        // no GDI+: four plain panes, better than nothing
        let q = side * 0.42;
        for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let l = (cx + sx * (q + gap) / 2.0 - q / 2.0).round() as i32;
            let t = (cy + sy * (q + gap) / 2.0 - q / 2.0).round() as i32;
            fill(dc, RECT { left: l, top: t, right: l + q.round() as i32, bottom: t + q.round() as i32 }, col, 0);
        }
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let mut br: *mut GpSolidFill = null_mut();
    let argb = 0xFF00_0000 | (col & 255) << 16 | (col & 0xFF00) | (col >> 16 & 255);
    GdipCreateSolidFill(argb, &mut br);
    let pane = |xa: f32, xb: f32, top: bool| {
        if br.is_null() {
            return;
        }
        let (ta, ba) = edge(xa);
        let (tb, bb) = edge(xb);
        let (ma, mb) = ((ta + ba) / 2.0, (tb + bb) / 2.0);
        let q = |x: f32, y: f32| Point { X: x.round() as i32, Y: y.round() as i32 };
        let pts = if top { [q(xa, ta), q(xb, tb), q(xb, mb - half), q(xa, ma - half)] } else { [q(xa, ma + half), q(xb, mb + half), q(xb, bb), q(xa, ba)] };
        GdipFillPolygonI(g, br as *mut GpBrush, pts.as_ptr(), 4, FillModeAlternate);
    };
    for (xa, xb) in [(x0, xm - half), (xm + half, x1)] {
        pane(xa, xb, true);
        pane(xa, xb, false);
    }
    if !br.is_null() {
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

