//! topbar: mouse, wheel, button drag, and capture handlers for the main bar window.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) unsafe fn on_input(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
    match msg {
        WM_MOUSEMOVE => {
            let x = (lp & 0xffff) as i16 as i32;
            let y = (lp >> 16) as i16 as i32;
            let dragging = BUTTON_DRAG.with_borrow(|d| d.as_ref().is_some_and(|d| d.moved));
            let h = if dragging { NONE } else { hit(hwnd, x, y) };
            let moving = BUTTON_DRAG.with_borrow_mut(|d| d.as_mut()?.track(x, y, || button_key(h)));
            if let Some(from) = moving {
                if !arrange::locked() {
                    if let Some(to) = drag_target(hwnd, x, y) { reorder_buttons(from, to); }
                }
                hide_tip(hwnd);
                InvalidateRect(hwnd, null(), 0);
                return;
            }
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            if HOT.replace(h) != h {
                tray::hover::leave(hwnd);
                // the previews stay: the way up to them leaves the app's button, often across a neighbour's. They
                // close by themselves a moment after the pointer has left both them and their app (thumbs: timer 1)
                hide_tip(hwnd);
                KillTimer(hwnd, 42);
                if (TAPP + 1..TAPP + 100).contains(&h) {
                    tray::hover::start(hwnd, bar_idx().get((h - TAPP - 1) as usize).copied(), NONE);
                } else if matches!(h, TAPP | LANG | WIFI_I | VOL_I | BAT_I | DEV_I | CLOCK | BELL) {
                    tray::hover::start(hwnd, None, h);
                } else if h != NONE {
                    // the Mac shows an app's name at once; its windows' previews only when the pointer rests
                    SetTimer(hwnd, 2, if mac_dock() { 380 } else { 450 }, None);
                }
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            tray::hover::leave(hwnd);
            hide_tip(hwnd);
            KillTimer(hwnd, 42); // (not the previews: they are above the dock, and the pointer leaves it to reach them)
            HOT.set(-1);
            InvalidateRect(hwnd, null(), 0);
        }
        // the wheel on the Task View button goes through the virtual desktops (#367), with Explorer's own shortcuts
        WM_MOUSEWHEEL if HOT.get() == TASKVIEW && !find_other("Shell_TrayWnd").is_null() => step_desktops(if (wp >> 16) as i16 > 0 { -1 } else { 1 }),
        WM_MOUSEWHEEL => {
            add_volume(if (wp >> 16) as i16 > 0 { 2 } else { -2 }); // wheel anywhere on the bar = volume
            press(VOL_I); // the speaker flashes so it is clear what the wheel changed
            KillTimer(hwnd, 2);
            if !fly::any_open() && show_tip(vol_tip(), tip_cx(&bar_layout(hwnd), VOL_I), false) {
                SetTimer(hwnd, 6, 1200, None); // and the level shows above it for a moment
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            tray::hover::leave(hwnd);
            let x = (lp & 0xffff) as i16 as i32;
            let y = (lp >> 16) as i16 as i32;
            let h = hit(hwnd, x, y);
            let toggle = TogglePress::begin(hwnd, h);
            if msg == WM_LBUTTONDOWN {
                if let Some(button) = button_key(h) {
                    let grab = if vert() { 0 } else { (x - bar_layout(hwnd).btn_pos(h)).clamp(0, bar_layout(hwnd).bw) };
                    BUTTON_DRAG.set(Some(ButtonDrag { button, press: toggle, new_instance: shift_click(msg, wp), start_x: x, start_y: y, moved: false, grab, cur_x: x }));
                    SetCapture(hwnd);
                    hide_tip(hwnd);
                    thumbs::hide_preview();
                    press(h);
                    InvalidateRect(hwnd, null(), 0);
                    return;
                }
            }
            // a tray icon can be dragged to another place (#821): its click waits for the release
            if msg == WM_LBUTTONDOWN && GetAsyncKeyState(VK_CONTROL as i32) >= 0 && let Some(key) = tray_key(h) {
                TRAY_DRAG.set(Some(key));
                SetCapture(hwnd);
                hide_tip(hwnd);
                press(h);
                InvalidateRect(hwnd, null(), 0);
                return;
            }
            hide_tip(hwnd);
            thumbs::hide_preview();
            if h != NONE {
                press(h);
            }
            if h == NONE && msg == WM_RBUTTONDOWN {
                fly::context_menu(bar_click_axis(vert(), if vert() { crate::barmon::top() } else { bar_x_w().0 }, x, y)); // right click on an empty spot
            } else if h >= 1 && msg == WM_RBUTTONDOWN {
                app_menu(hwnd, h);
            } else {
                click(h, msg == WM_LBUTTONDOWN, msg == WM_MBUTTONDOWN);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONUP => {
            if let Some(key) = TRAY_DRAG.take() {
                ReleaseCapture();
                let h = hit(hwnd, (lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
                if let Some(target) = tray_key(h) {
                    if target == key { click(h, true, false); } else { drag_shown(&key, &target); }
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            let drag = BUTTON_DRAG.take();
            if let Some(drag) = drag {
                ReleaseCapture();
                let target = hit(hwnd, (lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
                if drag.moved {
                    if !arrange::locked() { // "Lock the taskbar" stops the buttons from being dragged into a new order
                        if let Some(to) = drag_target(hwnd, (lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32) { reorder_buttons(drag.button, to); }
                        save_button_order();
                    }
                } else if button_key(target).as_ref() == Some(&drag.button) {
                    if drag.new_instance { launch_instance(drag.button); } else { click_after_press(target, true, false, Some(drag.press)); }
                }
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_CAPTURECHANGED => { TRAY_DRAG.take(); if BUTTON_DRAG.take().is_some_and(|d| d.moved) { save_button_order(); } }
        _ => {}
    }
}
