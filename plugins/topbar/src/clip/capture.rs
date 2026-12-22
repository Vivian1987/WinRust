//! Snipping overlay window enumeration, monitor lookup, and overlay session runner.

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
use super::wnd::proc;

/// Enumerates visible, non-cloaked top-level windows: their bounds in overlay-local coordinates and their handles.
pub(super) unsafe fn collect_windows(vx: i32, vy: i32, bounds: Rect) -> (Vec<Rect>, Vec<isize>) {
    struct Ctx {
        vx: i32,
        vy: i32,
        bounds: Rect,
        out: (Vec<Rect>, Vec<isize>),
    }
    unsafe extern "system" fn cb(w: HWND, lp: LPARAM) -> i32 {
        let ctx = &mut *(lp as *mut Ctx);
        if IsWindowVisible(w) == 0 || IsIconic(w) != 0 {
            return 1;
        }
        let mut cloaked: u32 = 0;
        DwmGetWindowAttribute(w, 14, &mut cloaked as *mut u32 as _, 4);
        if cloaked != 0 {
            return 1;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(w, class.as_mut_ptr(), 32).max(0) as usize;
        let cls = String::from_utf16_lossy(&class[..n]);
        if matches!(cls.as_str(), "Progman" | "WorkerW" | "WinRustClip" | "Shell_TrayWnd" | "WinRustRec" | "WinRustRecFrame") {
            return 1;
        }
        let mut r: RECT = zeroed();
        if DwmGetWindowAttribute(w, 9, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32) != 0 {
            GetWindowRect(w, &mut r);
        }
        let local = Rect { left: r.left - ctx.vx, top: r.top - ctx.vy, right: r.right - ctx.vx, bottom: r.bottom - ctx.vy }.clamp_to(ctx.bounds);
        if local.w() >= 32 && local.h() >= 32 {
            ctx.out.0.push(local);
            ctx.out.1.push(w as isize);
        }
        1
    }
    let mut ctx = Ctx { vx, vy, bounds, out: Default::default() };
    EnumWindows(Some(cb), &mut ctx as *mut Ctx as LPARAM);
    ctx.out
}

/// The monitor the pointer is on, in overlay-local coordinates.
pub(super) unsafe fn pointer_monitor(vx: i32, vy: i32, bounds: Rect) -> Rect {
    let mut p = POINT { x: 0, y: 0 };
    GetCursorPos(&mut p);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi);
    let r = mi.rcMonitor;
    Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }.offset(-vx, -vy).clamp_to(bounds)
}

/// The overlay from opening to the end. `topbar --clip` calls it directly.
pub(crate) unsafe fn run(video: bool) {
    // physical pixels on every monitor: with system awareness a secondary monitor at another scale is cut short (#77)
    windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(-4isize as _);
    let (vx, vy, w, h) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    if w <= 0 || h <= 0 {
        return;
    }
    let scr = GetDC(null_mut());
    let scale = (GetDeviceCaps(scr, LOGPIXELSX as i32) as f32 / 96.0).max(1.0);
    let (mem, dd, ds, one) = (CreateCompatibleDC(scr), CreateCompatibleDC(scr), CreateCompatibleDC(scr), CreateCompatibleDC(scr));
    let (orig, dim, dim_sel, black) = (
        CreateCompatibleBitmap(scr, w, h),
        CreateCompatibleBitmap(scr, w, h),
        CreateCompatibleBitmap(scr, w, h),
        CreateCompatibleBitmap(scr, 1, 1),
    );
    let (o1, o2, o3, o4) = (SelectObject(mem, orig), SelectObject(dd, dim), SelectObject(ds, dim_sel), SelectObject(one, black));
    BitBlt(mem, 0, 0, w, h, scr, vx, vy, SRCCOPY | 0x4000_0000); // CAPTUREBLT: layered windows too
    BitBlt(dd, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    PatBlt(one, 0, 0, 1, 1, BLACKNESS);
    AlphaBlend(dd, 0, 0, w, h, one, 0, 0, 1, 1, BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 120, AlphaFormat: 0 });
    BitBlt(ds, 0, 0, w, h, dd, 0, 0, SRCCOPY);
    AlphaBlend(ds, 0, 0, w, h, one, 0, 0, 1, 1, BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 68, AlphaFormat: 0 });
    SelectObject(mem, o1);
    SelectObject(dd, o2);
    SelectObject(ds, o3);
    SelectObject(one, o4);
    for d in [mem, dd, ds, one] {
        DeleteDC(d);
    }
    DeleteObject(black);
    ReleaseDC(null_mut(), scr);

    let bounds = Rect { left: 0, top: 0, right: w, bottom: h };
    let primary = Rect { left: -vx, top: -vy, right: -vx + GetSystemMetrics(SM_CXSCREEN), bottom: -vy + GetSystemMetrics(SM_CYSCREEN) }.clamp_to(bounds);
    let (windows, handles) = collect_windows(vx, vy, bounds);
    let top_bar = ui::top_bar_layout(primary, scale);
    let f_ui = CreateFontW(-((13.0 * scale).round() as i32), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, super::wide(ui_face()).as_ptr());
    let f_ico = CreateFontW(-((15.0 * scale).round() as i32), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, super::wide(icon_face()).as_ptr());
    let f_dim = CreateFontW(-((12.0 * scale).round() as i32), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, super::wide(ui_face()).as_ptr());

    ST.set(Some(St {
        orig,
        dim,
        dim_sel,
        vx,
        vy,
        w,
        h,
        scale,
        mode: Mode::Region,
        video,
        mon: pointer_monitor(vx, vy, bounds),
        film: None,
        sel: None,
        drag: None,
        tool: None,
        strokes: Vec::new(),
        active_stroke: None,
        windows,
        handles,
        hover_win: None,
        hover_top: None,
        hover_sel: None,
        top_bar,
        open_at: Instant::now(),
        sel_bar_at: None,
        mode_anim: None,
        video_anim: None,
        tool_anim: None,
        top_pressed: false,
        top_press_anim: None,
        sel_pressed: false,
        sel_press_anim: None,
        cursor: IDC_CROSS,
        app: super::window_name(GetForegroundWindow()),
        f_ui,
        f_ico,
        f_dim,
    }));

    let (cls, hi) = (super::wide("WinRustClip"), GetModuleHandleW(null()));
    let mut wc: WNDCLASSW = zeroed();
    wc.lpfnWndProc = Some(proc);
    wc.hInstance = hi;
    wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS);
    wc.lpszClassName = cls.as_ptr();
    RegisterClassW(&wc); // 0 when it exists already (a second clip): fine
    let hw = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, cls.as_ptr(), null(), WS_POPUP | WS_VISIBLE, vx, vy, w, h, null_mut(), null_mut(), hi, null());
    if !hw.is_null() {
        super::force_fg(hw);
        SetTimer(hw, ANIM_TIMER, ANIM_TICK_MS, None);
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    DeleteObject(f_ui);
    DeleteObject(f_ico);
    DeleteObject(f_dim);
    DeleteObject(orig);
    DeleteObject(dim);
    DeleteObject(dim_sel);
    if let Some((r, win)) = ST.take().and_then(|s| s.film) {
        if win != 0 {
            super::force_fg(win as HWND);
        }
        DwmFlush(); // the overlay is really gone: the first picture is the desktop again
        crate::rec::start((r.left, r.top, r.right, r.bottom), sound_on());
    }
}

