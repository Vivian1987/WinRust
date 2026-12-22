//! topbar: macOS dock rounded primitives and vector glyphs.

use super::*;

/// A rounded rectangle path (`rad` = corner radius) in `g`.
pub(super) unsafe fn round_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    let d = (2.0 * rad).min(w).min(h).max(0.5);
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

pub(super) fn argb(c: u32, a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0).round() as u32) << 24 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}

/// A hairline on glass (dividers, separators in panels): solid, a step off the glass.
pub(crate) fn hair() -> u32 {
    if style().light() { rgb(198, 201, 208) } else { rgb(72, 72, 78) }
}

pub(crate) unsafe fn fill_round(dc: HDC, x: f32, y: f32, w: f32, h: f32, rad: f32, c: u32, a: f32) {
    if a <= 0.004 || w <= 0.0 || h <= 0.0 || liquid::fill(dc, x, y, w, h, rad, c, a) {
        return;
    }
    let g = canvas(dc);
    if g.is_null() {
        return;
    }
    let path = round_path(x, y, w, h, rad);
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(argb(c, a), &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

/// A soft rounded wash over the glass (hover, the app in front, the open panel's item) of strength `a`: a veil of
/// white on dark glass, of black on light glass.
pub(crate) unsafe fn wash(dc: HDC, r: RECT, a: f32, rad: i32) {
    let (c, a) = if style().light() { (rgb(20, 24, 34), a * 0.62) } else { (rgb(255, 255, 255), a) };
    fill_round(dc, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, rad as f32, c, a);
}

/// A field on the glass (the search pill): lighter than the glass around it.
pub(crate) unsafe fn field(dc: HDC, r: RECT, lit: f32, rad: i32) {
    let a = if style().light() { 0.5 + 0.3 * lit } else { 0.09 + 0.08 * lit };
    fill_round(dc, r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32, rad as f32, rgb(255, 255, 255), a);
}

/// Start: four rounded squares in the text colour.
pub(super) unsafe fn start_mark(dc: HDC, cx: f32, cy: f32, s: f32, c: u32, a: f32) {
    let gap = (s * 0.1).round().max(1.0);
    let q = ((s - gap) / 2.0).round();
    let (x, y) = ((cx - q - gap / 2.0).round(), (cy - q - gap / 2.0).round());
    for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        fill_round(dc, x + i as f32 * (q + gap), y + j as f32 * (q + gap), q, q, q * 0.22, c, a);
    }
}

/// Task View: a window with another behind it, in outline.
pub(super) unsafe fn windows_mark(dc: HDC, cx: f32, cy: f32, s: f32, c: u32, a: f32) {
    let g = canvas(dc);
    if g.is_null() {
        return;
    }
    let mut pen: *mut GpPen = null_mut();
    let t = (s * 0.1).max(1.0);
    GdipCreatePen1(argb(c, a), t, UnitPixel, &mut pen);
    let (w, h, off) = (s * 0.72, s * 0.6, s * 0.26);
    let (x, y) = (cx - s / 2.0, cy - (h + off) / 2.0);
    // the one behind: only what shows past the front one (its top and right edges)
    let back = round_path(x + off, y, w, h, s * 0.14);
    windows_sys::Win32::Graphics::GdiPlus::GdipSetClipRectI(g, (x + w + t).floor() as i32, (y - t) as i32, s as i32, (h + off) as i32, windows_sys::Win32::Graphics::GdiPlus::CombineModeReplace);
    windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, back);
    windows_sys::Win32::Graphics::GdiPlus::GdipSetClipRectI(g, x as i32, (y - t) as i32, (s + t) as i32, (off - t * 0.5).ceil() as i32, windows_sys::Win32::Graphics::GdiPlus::CombineModeReplace);
    windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, back);
    windows_sys::Win32::Graphics::GdiPlus::GdipResetClip(g);
    GdipDeletePath(back);
    let front = round_path(x, y + off, w, h, s * 0.14);
    windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, front);
    GdipDeletePath(front);
    GdipDeletePen(pen);
    GdipDeleteGraphics(g);
}

/// A magnifier, drawn (the icon font is sized by the icon setting, a drawn one stays crisp at any size).
pub(super) unsafe fn magnifier(dc: HDC, cx: f32, cy: f32, s: f32, c: u32, a: f32) {
    let g = canvas(dc);
    if g.is_null() {
        return;
    }
    let mut pen: *mut GpPen = null_mut();
    GdipCreatePen1(argb(c, a), (s * 0.13).max(1.0), UnitPixel, &mut pen);
    let d = s * 0.68;
    let (x, y) = (cx - s / 2.0, cy - s / 2.0);
    windows_sys::Win32::Graphics::GdiPlus::GdipDrawEllipse(g, pen, x, y, d, d);
    GdipDrawLine(g, pen, x + d * 0.86, y + d * 0.86, x + s, y + s);
    GdipDeletePen(pen);
    GdipDeleteGraphics(g);
}

/// An upright hairline (a divider).
pub(super) unsafe fn divider(dc: HDC, x: i32, h: i32) {
    let air = (h as f32 * 0.28).min(sc(13) as f32); // a small dock keeps a line worth the name
    fill_round(dc, x as f32, air, sc(1).max(1) as f32, h as f32 - 2.0 * air, 0.0, pal().text, 0.2);
}
