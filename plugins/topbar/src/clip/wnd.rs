//! Snipping overlay window procedure.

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
use super::input::*;
use super::paint_view::paint;

pub(super) unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let pt = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            let cur = ST.with_borrow(|slot| slot.as_ref().map_or(IDC_CROSS, |s| s.cursor));
            SetCursor(LoadCursorW(null_mut(), cur));
            1
        }
        WM_TIMER if wp == ANIM_TIMER => {
            let mut dirty: [Option<RECT>; 2] = [None, None];
            let done = ST.with_borrow_mut(|slot| {
                let Some(s) = slot.as_mut() else { return true };
                let pad = (4.0 * s.scale).round() as i32;
                let top_slide = (26.0 * s.scale).round() as i32;
                let sel_slide = (12.0 * s.scale).round() as i32;

                let top_done = s.open_at.elapsed().as_secs_f32() * 1000.0 >= TOP_ANIM_MS;
                let sel_done = s.sel_bar_at.is_none_or(|t| t.elapsed().as_secs_f32() * 1000.0 >= SEL_ANIM_MS);
                let mode_active = s.mode_anim.is_some();
                let mode_done = s.mode_anim.is_none_or(|(_, t)| t.elapsed().as_secs_f32() * 1000.0 >= MODE_ANIM_MS);
                if mode_done {
                    s.mode_anim = None;
                }
                let video_active = s.video_anim.is_some();
                let video_done = s.video_anim.is_none_or(|t| t.elapsed().as_secs_f32() * 1000.0 >= MODE_ANIM_MS);
                if video_done {
                    s.video_anim = None;
                }
                let tool_active = s.tool_anim.is_some();
                let tool_done = s.tool_anim.is_none_or(|(_, t)| t.elapsed().as_secs_f32() * 1000.0 >= MODE_ANIM_MS);
                if tool_done {
                    s.tool_anim = None;
                }
                let top_press_active = s.top_press_anim.is_some();
                let top_press_done = s.top_press_anim.is_none_or(|(_, _, t)| t.elapsed().as_secs_f32() * 1000.0 >= PRESS_ANIM_MS);
                let sel_press_active = s.sel_press_anim.is_some();
                let sel_press_done = s.sel_press_anim.is_none_or(|(_, _, t)| t.elapsed().as_secs_f32() * 1000.0 >= PRESS_ANIM_MS);

                if !top_done || mode_active || video_active || top_press_active {
                    let b = s.top_bar.bar;
                    dirty[0] = Some(RECT { left: b.left - pad, top: (b.top - top_slide).max(0), right: b.right + pad, bottom: b.bottom + pad });
                }
                if (!sel_done || tool_active || sel_press_active)
                    && let Some(sel) = s.sel
                    && s.drag.is_none()
                    && sel.w() >= 12
                    && sel.h() >= 12
                {
                    let bounds = Rect { left: 0, top: 0, right: s.w, bottom: s.h };
                    let sb = ui::sel_bar_layout(sel, bounds, s.top_bar.bar, s.video, !s.strokes.is_empty(), s.scale);
                    let b = sb.bar;
                    dirty[1] = Some(RECT { left: b.left - pad, top: (b.top - sel_slide).max(0), right: b.right + pad, bottom: b.bottom + sel_slide });
                }
                top_done && sel_done && mode_done && video_done && tool_done && top_press_done && sel_press_done
            });
            if done {
                KillTimer(hw, ANIM_TIMER);
            }
            for r in dirty.into_iter().flatten() {
                InvalidateRect(hw, &r, 0);
            }
            0
        }
        WM_PAINT => {
            paint(hw);
            0
        }
        WM_LBUTTONDOWN => on_lbutton_down(hw, lp),
        WM_MOUSEMOVE => on_mouse_move(hw, lp),
        WM_LBUTTONUP => on_lbutton_up(hw),
        WM_RBUTTONDOWN => {
            DestroyWindow(hw);
            0
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            let video = ST.with_borrow(|slot| slot.as_ref().is_some_and(|s| s.video));
            if wp == VK_ESCAPE as usize {
                let had_sel = ST.with_borrow(|slot| slot.as_ref().is_some_and(|s| s.sel.is_some()));
                if had_sel {
                    handle_sel_action(hw, SelAction::Clear);
                } else {
                    DestroyWindow(hw);
                }
            } else if video {
                if wp == VK_RETURN as usize {
                    record(hw);
                }
            } else if matches!(wp as u16, VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN) {
                lens::nudge(hw, wp as u16, ctrl, GetKeyState(VK_SHIFT as i32) < 0);
            } else if !ctrl && wp == b'C' as usize && lens::enabled() {
                if lens::copy_color(hw) { DestroyWindow(hw); }
            } else if ctrl && wp == b'Z' as usize {
                handle_sel_action(hw, SelAction::Undo);
            } else if (ctrl && wp == b'C' as usize) || wp == VK_RETURN as usize {
                complete(hw, CompleteKind::Copy);
            } else if ctrl && wp == b'S' as usize {
                complete(hw, CompleteKind::Save);
            }
            0
        }
        WM_DESTROY => {
            KillTimer(hw, ANIM_TIMER);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}
