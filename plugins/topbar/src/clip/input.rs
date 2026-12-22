//! Snipping overlay mouse input handlers (down, move, up).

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
use super::actions::*;
use super::draw::*;

pub(super) unsafe fn on_lbutton_down(hw: HWND, lp: LPARAM) -> LRESULT {
    let (in_top, top_hit) = ST.with_borrow(|slot| {
        slot.as_ref().map_or((false, None), |s| {
            let tb = current_top_bar(s);
            (tb.bar.contains(pt), ui::hit_top_bar(&tb, pt))
        })
    });
    if in_top {
        if let Some(act) = top_hit {
            match act {
                TopAction::Video(true) if crate::rec::running() => {
                    crate::rec::stop();
                    DestroyWindow(hw);
                }
                TopAction::Video(video) => set_video(hw, video),
                TopAction::Mode(m) => {
                    ST.with_borrow_mut(|slot| {
                        if let Some(s) = slot.as_mut() {
                            let cur = press_width_scale(s.top_press_anim);
                            s.top_pressed = true;
                            s.top_press_anim = Some((cur, 0.55, Instant::now()));
                        }
                    });
                    SetCapture(hw);
                    SetTimer(hw, ANIM_TIMER, ANIM_TICK_MS, None);
                    set_mode(hw, m);
                }
                TopAction::Close => {
                    DestroyWindow(hw);
                }
            }
        }
        return 0;
    }
    let (in_sel_bar, sel_hit) = ST.with_borrow(|slot| {
        slot.as_ref().and_then(current_sel_bar).map_or((false, None), |sb| (sb.bar.contains(pt), ui::hit_sel_bar(&sb, pt)))
    });
    if in_sel_bar {
        if let Some(act) = sel_hit {
            handle_sel_action(hw, act);
        }
        return 0;
    }
    let mut need_capture = false;
    let mut start_anim = false;
    ST.with_borrow_mut(|slot| {
        let Some(s) = slot.as_mut() else { return };
        if let (Some(tool), Some(sel)) = (s.tool, s.sel)
            && sel.contains(pt)
        {
            s.active_stroke = Some(match tool {
                Tool::Pen => Stroke::Pen(vec![pt]),
                Tool::Rect => Stroke::Rect(pt, pt),
                Tool::Arrow => Stroke::Arrow(pt, pt),
                Tool::Blur => Stroke::Blur(pt, pt),
            });
            need_capture = true;
            return;
        }
        if let Some(sel) = s.sel {
            let radius = (8.0 * s.scale).round() as i32;
            if let Some(handle) = ui::hit_handle(sel, pt, radius) {
                s.drag = Some(DragKind::Resize { handle, orig: sel });
                s.sel_bar_at = None;
                need_capture = true;
                return;
            }
            if s.tool.is_none() && sel.contains(pt) {
                s.drag = Some(DragKind::Move { start: pt, orig: sel });
                s.sel_bar_at = None;
                need_capture = true;
                return;
            }
        }
        if s.mode == Mode::Window {
            if let Some(win_r) = ui::window_at(&s.windows, pt) {
                s.sel = Some(win_r);
                s.strokes.clear();
                s.tool = None;
                s.sel_bar_at = Some(Instant::now());
                start_anim = true;
            }
            return;
        }
        s.drag = Some(DragKind::New(pt.0, pt.1));
        s.sel = Some(Rect::from_corners(pt, pt));
        s.sel_bar_at = None;
        s.strokes.clear();
        s.tool = None;
        need_capture = true;
    });
    if need_capture {
        SetCapture(hw);
    }
    if start_anim {
        SetTimer(hw, ANIM_TIMER, ANIM_TICK_MS, None);
    }
    InvalidateRect(hw, null(), 0);
    0
}

pub(super) unsafe fn on_mouse_move(hw: HWND, lp: LPARAM) -> LRESULT {
    let mut changed = lens::enabled();
    let mut cursor = IDC_CROSS;
    ST.with_borrow_mut(|slot| {
        let Some(s) = slot.as_mut() else { return };
        let bounds = Rect { left: 0, top: 0, right: s.w, bottom: s.h };
        let clamped = (pt.0.clamp(0, s.w), pt.1.clamp(0, s.h));
        if let Some(st) = s.active_stroke.as_mut() {
            match st {
                Stroke::Pen(pts) => pts.push(clamped),
                Stroke::Rect(_, b) | Stroke::Arrow(_, b) | Stroke::Blur(_, b) => *b = clamped,
            }
            s.cursor = IDC_CROSS;
            changed = true;
            return;
        }
        if let Some(drag) = s.drag {
            if wp & 1 != 0 {
                match drag {
                    DragKind::New(ax, ay) => {
                        s.sel = Some(Rect::from_corners((ax, ay), clamped));
                    }
                    DragKind::Resize { handle, orig } => {
                        s.sel = Some(ui::apply_resize(orig, handle, clamped, bounds));
                        cursor = handle_cursor(handle);
                    }
                    DragKind::Move { start, orig } => {
                        s.sel = Some(ui::apply_move(orig, start, clamped, bounds));
                        cursor = IDC_SIZEALL;
                    }
                }
                s.cursor = cursor;
                changed = true;
            }
            return;
        }
        let tb = current_top_bar(s);
        let in_top = tb.bar.contains(pt);
        let ht = if in_top { ui::hit_top_bar(&tb, pt) } else { None };
        let (in_sel, hs) = current_sel_bar(s).map_or((false, None), |sb| {
            let inside = sb.bar.contains(pt);
            (inside, if inside { ui::hit_sel_bar(&sb, pt) } else { None })
        });
        let over_ui = in_top || in_sel;
        if ht.is_some() || hs.is_some() {
            cursor = IDC_HAND;
        } else if over_ui {
            cursor = IDC_ARROW;
        } else if let Some(sel) = s.sel {
            let radius = (8.0 * s.scale).round() as i32;
            if let Some(handle) = ui::hit_handle(sel, pt, radius) {
                cursor = handle_cursor(handle);
            } else if s.tool.is_none() && sel.contains(pt) {
                cursor = IDC_SIZEALL;
            }
        }
        s.cursor = cursor;
        if ht != s.hover_top || hs != s.hover_sel {
            s.hover_top = ht;
            s.hover_sel = hs;
            changed = true;
        }
        if s.mode == Mode::Window && s.sel.is_none() {
            let hw_r = if over_ui { None } else { ui::window_at(&s.windows, pt) };
            if hw_r != s.hover_win {
                s.hover_win = hw_r;
                changed = true;
            }
        }
    });
    SetCursor(LoadCursorW(null_mut(), cursor));
    if changed {
        InvalidateRect(hw, null(), 0);
    }
    0
}

pub(super) unsafe fn on_lbutton_up(hw: HWND) -> LRESULT {
    ReleaseCapture();
    let mut changed = false;
    let mut start_anim = false;
    ST.with_borrow_mut(|slot| {
        let Some(s) = slot.as_mut() else { return };
        if s.top_pressed {
            s.top_pressed = false;
            let cur = press_width_scale(s.top_press_anim);
            s.top_press_anim = Some((cur, 1.0, Instant::now()));
            start_anim = true;
            changed = true;
        }
        if s.sel_pressed {
            s.sel_pressed = false;
            let cur = press_width_scale(s.sel_press_anim);
            s.sel_press_anim = Some((cur, 1.0, Instant::now()));
            start_anim = true;
            changed = true;
        }
        if let Some(st) = s.active_stroke.take() {
            s.strokes.push(st);
            changed = true;
            return;
        }
        if s.drag.take().is_some() {
            if s.sel.is_some_and(|r| r.w() < 12 || r.h() < 12) {
                s.sel = None;
                s.sel_bar_at = None;
            } else if s.sel.is_some() {
                s.sel_bar_at = Some(Instant::now());
                start_anim = true;
            }
            changed = true;
        }
    });
    if start_anim {
        SetTimer(hw, ANIM_TIMER, ANIM_TICK_MS, None);
    }
    if changed {
        InvalidateRect(hw, null(), 0);
    }
    0
}

