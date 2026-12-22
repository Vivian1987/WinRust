//! Snipping overlay drawing primitives, selection chrome, stroke rendering, and bar layouts.

use super::*;
use super::ui::{DragKind, Handle, Mode, Rect, RectF, SelAction, SelBarLayout, Stroke, Tool, TopAction, TopBarLayout};
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::atomic::Ordering::Relaxed,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::{DwmFlush, DwmGetWindowAttribute},
        Gdi::*,
        GdiPlus::{
            FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath,
            GdipDeletePen, GdipDrawLine, GdipDrawPath, GdipFillEllipse, GdipFillPath, GdipSetPenEndCap, GdipSetPenStartCap, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GpBrush, GpGraphics,
            GpPath, GpPen, GpSolidFill, LineCapRound, PixelOffsetModeHalf, SmoothingModeAntiAlias, UnitPixel,
        },
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use winrust_common::style::{icon_face, on_accent, pal, rgb, ui_face};

pub(super) unsafe fn draw_rrect_f(dc: HDC, r: RectF, fill_col: u32, border_col: Option<u32>, rad: f32) {
    let (w, h) = (r.w(), r.h());
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if rad <= 0.0 || GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        let br = CreateSolidBrush(fill_col);
        let wr = RECT { left: r.left.round() as i32, top: r.top.round() as i32, right: r.right.round() as i32, bottom: r.bottom.round() as i32 };
        FillRect(dc, &wr, br);
        DeleteObject(br);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let (x, y, d) = (r.left, r.top, rad.min(w).min(h));
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(argb(fill_col, 246), &mut br);
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    if let Some(bc) = border_col {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(bc, 255), 1.0, UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
    }
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

pub(super) unsafe fn draw_rrect(dc: HDC, r: Rect, fill_col: u32, border_col: Option<u32>, rad: i32) {
    draw_rrect_f(dc, RectF { left: r.left as f32, top: r.top as f32, right: r.right as f32, bottom: r.bottom as f32 }, fill_col, border_col, rad as f32);
}

pub(super) unsafe fn draw_divider(dc: HDC, x: i32, bar: Rect, col: u32, scale: f32) {
    let inset = (8.0 * scale).round() as i32;
    let br = CreateSolidBrush(col);
    FillRect(dc, &RECT { left: x, top: bar.top + inset, right: x + 1, bottom: bar.bottom - inset }, br);
    DeleteObject(br);
}

pub(super) struct BtnStyle {
    pub(super) fg: u32,
    pub(super) bg: Option<u32>,
}

pub(super) fn press_width_scale(anim: Option<(f32, f32, Instant)>) -> f32 {
    match anim {
        Some((a, b, at)) => {
            let e = ui::ease_out_cubic(at.elapsed().as_secs_f32() * 1000.0 / PRESS_ANIM_MS);
            a + (b - a) * e
        }
        None => 1.0,
    }
}

pub(super) unsafe fn draw_btn(dc: HDC, r: Rect, glyph: &str, label: &str, f_ico: HFONT, f_ui: HFONT, st: BtnStyle, scale: f32) {
    if let Some(c) = st.bg {
        draw_rrect(dc, r, c, None, (10.0 * scale).round() as i32);
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, st.fg);
    let wg = super::wide(glyph);
    if label.is_empty() {
        let old = SelectObject(dc, f_ico);
        let mut tr = RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
        DrawTextW(dc, wg.as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, old);
    } else {
        let wl = super::wide(label);
        let gap = (5.0 * scale).round() as i32;
        let pad = (6.0 * scale).round() as i32;
        let mut gs: SIZE = zeroed();
        let mut ls: SIZE = zeroed();
        let old = SelectObject(dc, f_ico);
        GetTextExtentPoint32W(dc, wg.as_ptr(), (wg.len().saturating_sub(1)) as i32, &mut gs);
        SelectObject(dc, f_ui);
        GetTextExtentPoint32W(dc, wl.as_ptr(), (wl.len().saturating_sub(1)) as i32, &mut ls);
        let content_w = gs.cx + gap + ls.cx;
        let start_x = r.left + ((r.w() - content_w) / 2).max(pad);

        SelectObject(dc, f_ico);
        let mut ir = RECT { left: start_x, top: r.top, right: start_x + gs.cx, bottom: r.bottom };
        DrawTextW(dc, wg.as_ptr(), -1, &mut ir, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, f_ui);
        let mut lr = RECT { left: ir.right + gap, top: r.top, right: r.right - pad, bottom: r.bottom };
        DrawTextW(dc, wl.as_ptr(), -1, &mut lr, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, old);
    }
}

pub(super) unsafe fn draw_selection_chrome(dc: HDC, r: Rect, accent: u32, show_handles: bool, scale: f32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        let mut pen: *mut GpPen = null_mut();
        let bw = (1.5 * scale).max(1.5);
        if GdipCreatePen1(argb(accent, 255), bw, UnitPixel, &mut pen) == 0 && !pen.is_null() {
            let (l, t, rr, bb) = (r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
            GdipDrawLine(g, pen, l, t, rr, t);
            GdipDrawLine(g, pen, rr, t, rr, bb);
            GdipDrawLine(g, pen, rr, bb, l, bb);
            GdipDrawLine(g, pen, l, bb, l, t);
            GdipDeletePen(pen);
        }
        if show_handles {
            let outer_d = (10.0 * scale).round();
            let ring = (2.0 * scale).max(1.5);
            let inner_d = (outer_d - ring * 2.0).max(4.0);
            let mut br_acc: *mut GpSolidFill = null_mut();
            let mut br_wht: *mut GpSolidFill = null_mut();
            GdipCreateSolidFill(argb(accent, 255), &mut br_acc);
            GdipCreateSolidFill(0xFFFF_FFFF, &mut br_wht);
            if !br_acc.is_null() && !br_wht.is_null() {
                for (hx, hy) in [(r.left, r.top), (r.right, r.top), (r.left, r.bottom), (r.right, r.bottom)] {
                    let (fx, fy) = (hx as f32, hy as f32);
                    GdipFillEllipse(g, br_acc as *mut GpBrush, fx - outer_d / 2.0, fy - outer_d / 2.0, outer_d, outer_d);
                    GdipFillEllipse(g, br_wht as *mut GpBrush, fx - inner_d / 2.0, fy - inner_d / 2.0, inner_d, inner_d);
                }
            }
            if !br_acc.is_null() {
                GdipDeleteBrush(br_acc as *mut GpBrush);
            }
            if !br_wht.is_null() {
                GdipDeleteBrush(br_wht as *mut GpBrush);
            }
        }
        GdipDeleteGraphics(g);
    }
    if show_handles && r.w() >= 48 && r.h() >= 48 {
        let (mx, my) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let len = (10.0 * scale).round() as i32;
        let thick = (2.0 * scale).round().max(2.0) as i32;
        let pill_r = thick * 2;
        for pill in [
            Rect { left: mx - len, top: r.top - thick, right: mx + len, bottom: r.top + thick },
            Rect { left: mx - len, top: r.bottom - thick, right: mx + len, bottom: r.bottom + thick },
            Rect { left: r.left - thick, top: my - len, right: r.left + thick, bottom: my + len },
            Rect { left: r.right - thick, top: my - len, right: r.right + thick, bottom: my + len },
        ] {
            draw_rrect(dc, pill, rgb(255, 255, 255), Some(accent), pill_r);
        }
    }
}

pub(super) unsafe fn draw_stroke(dc: HDC, src: HDC, stroke: &Stroke, ox: i32, oy: i32, scale: f32) {
    let width = (2.5 * scale).max(2.0);
    if let Stroke::Blur(a, b) = *stroke {
        let r = Rect::from_corners(a, b);
        let (rw, rh) = (r.w(), r.h());
        if rw < 6 || rh < 6 {
            return;
        }
        let block = (8.0 * scale).round().max(6.0) as i32;
        let (sw, sh) = ((rw / block).max(1), (rh / block).max(1));
        // `src` already holds the capture: a bitmap cannot be selected into a second DC (that left a black box)
        let tiny_dc = CreateCompatibleDC(dc);
        let tiny_bmp = CreateCompatibleBitmap(dc, sw, sh);
        let old = SelectObject(tiny_dc, tiny_bmp);
        SetStretchBltMode(tiny_dc, COLORONCOLOR);
        StretchBlt(tiny_dc, 0, 0, sw, sh, src, r.left, r.top, rw, rh, SRCCOPY);
        SetStretchBltMode(dc, COLORONCOLOR);
        StretchBlt(dc, r.left - ox, r.top - oy, rw, rh, tiny_dc, 0, 0, sw, sh, SRCCOPY);
        SelectObject(tiny_dc, old);
        DeleteObject(tiny_bmp);
        DeleteDC(tiny_dc);
        return;
    }

    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let mut pen: *mut GpPen = null_mut();
    if GdipCreatePen1(argb(STROKE_COLOR, 255), width, UnitPixel, &mut pen) == 0 && !pen.is_null() {
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        match stroke {
            Stroke::Pen(pts) => {
                for seg in pts.windows(2) {
                    GdipDrawLine(g, pen, (seg[0].0 - ox) as f32, (seg[0].1 - oy) as f32, (seg[1].0 - ox) as f32, (seg[1].1 - oy) as f32);
                }
            }
            Stroke::Rect(a, b) => {
                let r = Rect::from_corners(*a, *b);
                let (l, t, rr, bb) = ((r.left - ox) as f32, (r.top - oy) as f32, (r.right - ox) as f32, (r.bottom - oy) as f32);
                GdipDrawLine(g, pen, l, t, rr, t);
                GdipDrawLine(g, pen, rr, t, rr, bb);
                GdipDrawLine(g, pen, rr, bb, l, bb);
                GdipDrawLine(g, pen, l, bb, l, t);
            }
            Stroke::Arrow(a, b) => {
                let (ax, ay, bx, by) = ((a.0 - ox) as f32, (a.1 - oy) as f32, (b.0 - ox) as f32, (b.1 - oy) as f32);
                GdipDrawLine(g, pen, ax, ay, bx, by);
                let [w1, w2] = ui::arrow_wings((a.0 - ox, a.1 - oy), (b.0 - ox, b.1 - oy), 13.0 * scale);
                GdipDrawLine(g, pen, bx, by, w1.0, w1.1);
                GdipDrawLine(g, pen, bx, by, w2.0, w2.1);
            }
            Stroke::Blur(_, _) => {}
        }
        GdipDeletePen(pen);
    }
    GdipDeleteGraphics(g);
}

pub(super) fn current_top_bar(s: &St) -> TopBarLayout {
    let elapsed = s.open_at.elapsed().as_secs_f32() * 1000.0;
    let dy = ui::anim_offset(elapsed, TOP_ANIM_MS, -(24.0 * s.scale).round() as i32);
    s.top_bar.offset_y(dy)
}

pub(super) fn current_sel_bar(s: &St) -> Option<SelBarLayout> {
    let sel = s.sel?;
    if s.drag.is_some() || sel.w() < 12 || sel.h() < 12 {
        return None;
    }
    let bounds = Rect { left: 0, top: 0, right: s.w, bottom: s.h };
    let sb = ui::sel_bar_layout(sel, bounds, s.top_bar.bar, s.video, !s.strokes.is_empty(), s.scale);
    let dy = if let Some(at) = s.sel_bar_at {
        let elapsed = at.elapsed().as_secs_f32() * 1000.0;
        let dist = (10.0 * s.scale).round() as i32;
        ui::anim_offset(elapsed, SEL_ANIM_MS, if sb.above { dist } else { -dist })
    } else {
        0
    };
    Some(sb.offset_y(dy))
}

