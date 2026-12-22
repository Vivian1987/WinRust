//! Snipping overlay WM_PAINT compositor.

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
use super::draw::*;

pub(super) unsafe fn paint(hw: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hw, &mut ps);
    let p = ps.rcPaint;
    let (pw, ph) = ((p.right - p.left).max(1), (p.bottom - p.top).max(1));
    let (hdc, back) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, pw, ph));
    let old_back = SelectObject(hdc, back);
    SetWindowOrgEx(hdc, p.left, p.top, null_mut());

    ST.with_borrow(|slot| {
        let Some(s) = slot.as_ref() else { return };
        let pal = pal();
        let paint_r = Rect { left: p.left, top: p.top, right: p.right, bottom: p.bottom };
        let mem = CreateCompatibleDC(hdc);
        let old = SelectObject(mem, if s.sel.is_some() { s.dim_sel } else { s.dim });
        BitBlt(hdc, p.left, p.top, pw, ph, mem, p.left, p.top, SRCCOPY);

        let top_bar = current_top_bar(s);
        let active_rect = s.sel.or(if s.mode == Mode::Window { s.hover_win } else { None });
        if let Some(r) = active_rect
            && r.w() > 2
            && r.h() > 2
        {
            let (l, t, rr, b) = (r.left.max(p.left), r.top.max(p.top), r.right.min(p.right), r.bottom.min(p.bottom));
            if rr > l && b > t {
                SelectObject(mem, s.orig);
                BitBlt(hdc, l, t, rr - l, b - t, mem, l, t, SRCCOPY);
                let clip_rgn = CreateRectRgn(r.left - p.left, r.top - p.top, r.right - p.left, r.bottom - p.top);
                SelectClipRgn(hdc, clip_rgn);
                // a recording has no marks; they are back when the user returns to Photo
                for st in s.strokes.iter().filter(|_| !s.video) {
                    draw_stroke(hdc, mem, st, 0, 0, s.scale);
                }
                if let Some(st) = &s.active_stroke {
                    draw_stroke(hdc, mem, st, 0, 0, s.scale);
                }
                SelectClipRgn(hdc, null_mut());
                DeleteObject(clip_rgn);
            }

            let hpad = (12.0 * s.scale).round() as i32;
            let chrome_r = Rect { left: r.left - hpad, top: r.top - hpad, right: r.right + hpad, bottom: r.bottom + hpad };
            if chrome_r.intersects(paint_r) {
                draw_selection_chrome(hdc, r, pal.accent, s.sel.is_some(), s.scale);
            }

            let bounds = Rect { left: 0, top: 0, right: s.w, bottom: s.h };
            let chip = ui::dim_chip_rect(r, bounds, top_bar.bar, s.scale);
            if chip.intersects(paint_r) {
                draw_rrect(hdc, chip, pal.bg, Some(pal.line), (8.0 * s.scale).round() as i32);
                SetBkMode(hdc, TRANSPARENT as i32);
                SetTextColor(hdc, pal.text);
                let old_f = SelectObject(hdc, s.f_dim);
                let txt = super::wide(&format!("{} \u{00D7} {}", r.w(), r.h()));
                let mut tr = to_win_rect(chip);
                DrawTextW(hdc, txt.as_ptr(), -1, &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                SelectObject(hdc, old_f);
            }
        }
        SelectObject(mem, old);
        DeleteDC(mem);

        let bar_rad = (14.0 * s.scale).round() as i32;
        let btn_rad = 10.0 * s.scale;

        // Top segmented capture bar (Photo | Video, Region | Window | Full, Close)
        if top_bar.bar.intersects(paint_r) {
            draw_rrect(hdc, top_bar.bar, pal.bg, Some(pal.line), bar_rad);
            for sx in top_bar.seps {
                draw_divider(hdc, sx, top_bar.bar, pal.line, s.scale);
            }
            let mode_t = s.mode_anim.map_or(1.0, |(_, at)| (at.elapsed().as_secs_f32() * 1000.0 / MODE_ANIM_MS).clamp(0.0, 1.0));
            let mode_from = s.mode_anim.and_then(|(m, _)| ui::top_rect(&top_bar, TopAction::Mode(m)));
            let mode_to = ui::top_rect(&top_bar, TopAction::Mode(s.mode));
            let video_t = s.video_anim.map_or(1.0, |at| (at.elapsed().as_secs_f32() * 1000.0 / MODE_ANIM_MS).clamp(0.0, 1.0));
            let video_to = ui::top_rect(&top_bar, TopAction::Video(s.video));
            let video_from = if s.video_anim.is_some() { ui::top_rect(&top_bar, TopAction::Video(!s.video)) } else { video_to };
            for (from, to, t) in [(video_from, video_to, video_t), (mode_from.or(mode_to), mode_to, mode_t)] {
                if let (Some(a), Some(b)) = (from, to) {
                    draw_rrect_f(hdc, ui::lerp_rect(a, b, t), pal.active, Some(pal.line), btn_rad);
                }
            }
            for (act, r) in top_bar.items {
                let (glyph, label) = top_item_meta(act);
                let is_active = act == TopAction::Mode(s.mode) || act == TopAction::Video(s.video);
                let is_hover = s.hover_top == Some(act);
                let st = if is_active {
                    BtnStyle { fg: pal.text, bg: None }
                } else if is_hover {
                    BtnStyle { fg: pal.text, bg: Some(pal.hover) }
                } else {
                    BtnStyle { fg: pal.dim, bg: None }
                };
                draw_btn(hdc, r, glyph, label, s.f_ico, s.f_ui, st, s.scale);
            }
            let press = press_width_scale(s.top_press_anim);
            for ind in [ui::indicator_rect(video_from, video_to, video_t, 1.0, s.scale), ui::indicator_rect(mode_from.or(mode_to), mode_to, mode_t, press, s.scale)].into_iter().flatten() {
                draw_rrect_f(hdc, ind, pal.accent, None, ind.h());
            }
        }

        // Floating selection action bar (Icons + Labels, conditional Undo)
        if let Some(sb) = current_sel_bar(s)
            && sb.bar.intersects(paint_r)
        {
            draw_rrect(hdc, sb.bar, pal.bg, Some(pal.line), bar_rad);
            for sx in sb.seps {
                if sx > 0 {
                    draw_divider(hdc, sx, sb.bar, pal.line, s.scale);
                }
            }
            let tool_t = s.tool_anim.map_or(1.0, |(_, at)| (at.elapsed().as_secs_f32() * 1000.0 / MODE_ANIM_MS).clamp(0.0, 1.0));
            let tool_from = s.tool_anim.and_then(|(opt, _)| opt.and_then(|t| ui::sel_tool_rect(&sb, t)));
            let tool_to = s.tool.and_then(|t| ui::sel_tool_rect(&sb, t));
            if let Some(b) = tool_to {
                draw_rrect_f(hdc, ui::lerp_rect(tool_from.unwrap_or(b), b, tool_t), pal.active, Some(pal.line), btn_rad);
            }
            for &(act, r) in &sb.items {
                let (glyph, label) = sel_item_meta(act);
                let is_primary = matches!(act, SelAction::Copy | SelAction::Record);
                let is_active = matches!(act, SelAction::Tool(t) if s.tool == Some(t));
                let is_hover = s.hover_sel == Some(act);
                let st = if is_primary {
                    BtnStyle { fg: on_accent(), bg: Some(pal.accent) }
                } else if is_active {
                    BtnStyle { fg: pal.text, bg: None }
                } else if is_hover {
                    BtnStyle { fg: pal.text, bg: Some(pal.hover) }
                } else {
                    BtnStyle { fg: pal.dim, bg: None }
                };
                draw_btn(hdc, r, glyph, label, s.f_ico, s.f_ui, st, s.scale);
            }
            let ind_from = if s.tool_anim.is_some() { tool_from } else { tool_to };
            if let Some(ind) = ui::indicator_rect(ind_from, tool_to, tool_t, press_width_scale(s.sel_press_anim), s.scale) {
                draw_rrect_f(hdc, ind, pal.accent, None, ind.h());
            }
        }
        lens::paint(hdc, s);
    });

    BitBlt(wdc, p.left, p.top, pw, ph, hdc, p.left, p.top, SRCCOPY);
    SelectObject(hdc, old_back);
    DeleteObject(back);
    DeleteDC(hdc);
    EndPaint(hw, &ps);
}

