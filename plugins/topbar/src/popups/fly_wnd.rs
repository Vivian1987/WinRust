//! Tray overflow flyout window procedure.

use crate::*;
use super::*;
use super::overflow::*;
use super::vol_osd::hint_font;

pub(crate) unsafe extern "system" fn fly_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE) && IsWindowVisible(hwnd) != 0 {
        fly_refresh();
    }
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let wdc = BeginPaint(hwnd, &mut ps);
            let mut r: RECT = zeroed();
            GetClientRect(hwnd, &mut r);
            // drawn off screen first: painting every animation frame straight to the window flickered (#199)
            let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, r.right, r.bottom));
            let screen_bmp = SelectObject(dc, bmp);
            fill(dc, r, pal().line, fly_px(12));
            fill(dc, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, pal().bg, fly_px(12));
            let over = over_idx();
            let cols = fly_cols(over.len());
            let f = hint_font(fly_px(12));
            let of = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as i32);
            let tip = fly_hint(over.is_empty());
            TAPPS.with_borrow(|t| {
                for (n, &ix) in over.iter().enumerate() {
                    let ti = &t[ix];
                    let (x, y) = (fly_px(8) + (n % cols) as i32 * fly_px(FCELL), fly_px(8) + (n / cols) as i32 * fly_px(FCELL));
                    if FHOT.get() == n as i32 {
                        fill(dc, RECT { left: x, top: y, right: x + fly_px(FCELL), bottom: y + fly_px(FCELL) }, tray::hover::color(), fly_px(6));
                    }
                    if !ti.icon.is_null() {
                        // 16 logical px, the small-icon size apps make theirs for: any other size gets resampled and blurs
                        let r = tray::overflow_icon_bounds(n, cols);
                        let size = r.right - r.left;
                        icon_contrast::draw(dc, r.left, r.top, ti.icon, size);
                        tray_attention(dc, ix, r.left, r.top, size);
                    }
                }
            });
            // the same footer band fly_size measured the hint wrapped into: below the icon grid (plus its pad gap), above the bottom pad (#677)
            let tr = if over.is_empty() {
                RECT { left: fly_px(10), top: fly_px(4), right: r.right - fly_px(10), bottom: r.bottom - fly_px(4) }
            } else {
                RECT { left: fly_px(10), top: fly_px(8) + over.len().div_ceil(cols) as i32 * fly_px(FCELL) + fly_px(8), right: r.right - fly_px(10), bottom: r.bottom - fly_px(4) }
            };
            winrust_common::dwrite::draw_text(dc, tip, tr, pal().dim, DT_LEFT | DT_NOPREFIX | DT_WORDBREAK);
            SelectObject(dc, of);
            DeleteObject(f);
            BitBlt(wdc, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, screen_bmp);
            DeleteObject(bmp);
            DeleteDC(dc);
            EndPaint(hwnd, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let n = fly_cell_at(lp, over_idx().len());
            let dragging = if let Some(mut press) = FLY_PRESS.get() {
                press.dragged = press.moved(lp);
                FLY_PRESS.set(Some(press));
                true
            } else {
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
                false
            };
            if FHOT.replace(n) != n {
                tray::hover::leave(hwnd);
                if n >= 0 && !dragging { tray::hover::start(hwnd, over_idx().get(n as usize).copied(), NONE); }
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            tray::hover::leave(hwnd);
            FHOT.set(-1);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => { cancel_fly_press(hwnd); 0 }
        WM_LBUTTONUP => {
            if let Some(press) = FLY_PRESS.take() { release_fly_press(hwnd, lp, press); }
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            tray::hover::leave(hwnd);
            cancel_fly_press(hwnd);
            let hidden = over_idx();
            let cell = hidden.get(fly_cell_at(lp, hidden.len()) as usize).copied();
            if let Some(i) = cell {
                let (owner, cb, ver, key) = TAPPS.with_borrow(|icons| {
                    let t = &icons[i]; ((t.hwnd, t.uid, t.guid), t.cb, t.ver, t.key.clone())
                });
                // middle-click, or Ctrl+left for touchpads without a middle button
                if msg == WM_MBUTTONDOWN || (msg == WM_LBUTTONDOWN && GetAsyncKeyState(VK_CONTROL as i32) < 0) {
                    toggle_shown(&key);
                    fly_refresh();
                } else if msg == WM_LBUTTONDOWN {
                    TRAY_MENU_OWNER.set(0);
                    TRAY_MENU_UNTIL.set(0);
                    SetCapture(hwnd);
                    FLY_PRESS.set(Some(FlyPress { owner, origin: lp, dragged: false }));
                } else {
                    let mut pid = 0;
                    GetWindowThreadProcessId(owner.0, &mut pid);
                    TRAY_MENU_OWNER.set(pid);
                    TRAY_MENU_UNTIL.set(now_ms() + 700);
                    tray_click((owner.0, owner.1, cb, ver), false);
                }
            }
            0
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize => {
            hide_tray_flyout(hwnd);
            0
        }
        WM_TIMER => {
            let (_, x, y) = TF_ANIM.get();
            let e = tf_progress(0);
            SetLayeredWindowAttributes(hwnd, 0, (255.0 * e) as u8, LWA_ALPHA);
            SetWindowPos(hwnd, null_mut(), x, y + tf_slide(e), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            InvalidateRect(hwnd, null(), 0);
            if e >= 1.0 {
                KillTimer(hwnd, 1);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

