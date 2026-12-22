//! topbar flyouts: window procedure and lifecycle/async message dispatch.

use super::*;

pub(super) unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hw);
    let scale = SCALE.replace(if dpi == 0 { SCALE.get() } else { dpi as f32 / 96.0 });
    let r = proc_at(hw, msg, wp, lp);
    SCALE.set(scale);
    r
}

unsafe fn proc_at(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TIMER && wp == 3 {
        anim_step(hw); // also for the fading-out ghost window
        return 0;
    }
    if hw != FH.get() {
        return DefWindowProcW(hw, msg, wp, lp); // ghost or a window still being created
    }
    let Some(k) = FLY.get() else { return DefWindowProcW(hw, msg, wp, lp) };
    if k == Kind::Start && GROUP_RENAME.with_borrow(|r| r.is_none())
        && let Some(result) = ime::message(hw, msg, wp, lp)
    {
        return result;
    }
    let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
    match msg {
        msg if msg == winrust_common::fg::WM_FORCE => {
            winrust_common::fg::take_foreground(hw);
            return 0;
        }
        READS_READY => deliver_reads(hw, k),
        WIFI_CHANGED if matches!(k, Kind::Quick | Kind::Wifi) => networks_changed(),
        BT_CHANGED if k == Kind::Bt => bt_devices_changed(),
        BRIGHTNESS_CHANGED if k == Kind::Quick => {
            BRIGHT_READ.with_borrow_mut(ReadSlot::refresh);
            deliver_reads(hw, k);
        }
        RADIOS_CHANGED if matches!(k, Kind::Quick | Kind::Bt) => {
            if crate::quick::take_radio_denied() {
                // the radio refused the switch, it was not lost: say so and show the page that holds the setting
                NOTE.set(t!("Windows не разрешает приложениям управлять радио, открываю параметры", "Windows does not let apps control radios, opening Settings", ja: "Windows がアプリによる無線の操作を許可していません。設定を開きます", pt: "O Windows não permite que aplicativos controlem os rádios, abrindo as Configurações", zh: "Windows 不允许应用控制无线电，正在打开设置", es: "Windows no permite que las aplicaciones controlen las radios; abriendo Configuración", de: "Windows lässt Apps die Funkgeräte nicht steuern, Einstellungen werden geöffnet", fr: "Windows n’autorise pas les applications à contrôler les radios, ouverture des Paramètres", tr: "Windows uygulamaların telsizleri denetlemesine izin vermiyor, Ayarlar açılıyor", tw: "Windows 不允許應用程式控制無線電，正在開啟設定", uk: "Windows не дозволяє програмам керувати радіомодулями, відкриваю параметри").into());
                open(&wide("ms-settings:privacy-radios"));
                close();
                return 0;
            }
            if k == Kind::Bt {
                bt_devices_changed();
            }
            resize_state_panel(hw, k);
            InvalidateRect(hw, null(), 0);
        }
        WM_PAINT => paint(hw, k),
        WM_ERASEBKGND => return 1,
        WM_APP_ICON => {
            if !ICON_WAIT.replace(true) {
                SetTimer(hw, ICON_TIMER, 60, None);
            }
        }
        WM_TIMER if wp == ICON_TIMER => {
            KillTimer(hw, ICON_TIMER);
            ICON_WAIT.set(false);
            if drain_ready_icons() {
                InvalidateRect(hw, null(), 0);
            }
        }
        WM_APP_APPS => {
            InvalidateRect(hw, null(), 0);
        }
        WM_ACTIVATE if wp & 0xffff == 0 && !PREVIEW.load(Relaxed) => {
            // A file drag that began elsewhere (desktop icon, folder window) deactivates this panel with the button still
            // down: keep Start open so the drop can land on it, and close once the button is up (timer 6).
            if k == Kind::Start && OPEN_PIN_GROUP.get().is_none() && GetAsyncKeyState(VK_LBUTTON as i32) < 0 {
                SetTimer(hw, 6, 150, None);
            } else if crate::run::suppressing_stock_start()
                && (crate::run::is_stock_start(GetForegroundWindow()) || now_ms().saturating_sub(T0.get()) < 200)
            {
                RECLAIM_TRIES.set(8);
                SetTimer(hw, RECLAIM_TIMER, 15, None);
            } else {
                DEACT.set((Some(k), now_ms()));
                close();
            }
        }
        WM_TIMER if wp == 6 => {
            if GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
                KillTimer(hw, 6);
                if GetForegroundWindow() != hw {
                    close();
                }
            }
        }
        WM_TIMER if wp == RECLAIM_TIMER => {
            if FLY.get() != Some(k) || FH.get() != hw {
                KillTimer(hw, RECLAIM_TIMER);
                RECLAIM_TRIES.set(0);
                return 0;
            }
            let fg = GetForegroundWindow();
            if fg == hw {
                KillTimer(hw, RECLAIM_TIMER);
                RECLAIM_TRIES.set(0);
            } else if (crate::run::is_stock_start(fg) || now_ms().saturating_sub(T0.get()) < 200) && RECLAIM_TRIES.get() > 0 {
                RECLAIM_TRIES.set(RECLAIM_TRIES.get() - 1);
                force_fg(hw);
            } else {
                KillTimer(hw, RECLAIM_TIMER);
                RECLAIM_TRIES.set(0);
                DEACT.set((Some(k), now_ms()));
                close();
            }
        }
        WM_DROPFILES => on_files(hw, wp as HDROP),
        WM_TIMER if wp == 2 => {
            InvalidateRect(hw, null(), 0);
        }
        WM_TIMER if wp == CARET_TIMER_ID => {
            CARET_ON.set(!CARET_ON.get());
            InvalidateRect(hw, null(), 0);
        }
        WM_TIMER => {
            if k == Kind::Cal {
                crate::notif::refresh();
            }
            if k == Kind::Quick {
                QUICK_READ.with_borrow_mut(ReadSlot::request);
            }
            if k == Kind::Wifi && PASS.with_borrow(|p| p.is_none()) {
                NET_READ.with_borrow_mut(ReadSlot::request);
            }
            if k == Kind::Bt {
                BT_READ.with_borrow_mut(ReadSlot::request);
            }
            if matches!(k, Kind::Quick | Kind::Wifi | Kind::Bt) {
                deliver_reads(hw, k);
            }
            InvalidateRect(hw, null(), 0);
        }
        WM_CAPTURECHANGED => {
            end_group_rename_drag();
            cancel_pin_drag(false);
            TILE_GRAB.set(None); // the button came up elsewhere: the tile must not stay stuck to the pointer
            InvalidateRect(hw, null(), 0);
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONUP | WM_LBUTTONUP | WM_MOUSEWHEEL
            | winrust_common::touch::WM_GESTURENOTIFY | winrust_common::touch::WM_GESTURE => {
            return wnd_mouse::on_mouse(hw, msg, wp, lp, k, x, y);
        }
        WM_KEYDOWN | WM_CHAR => {
            return wnd_key::on_key(hw, msg, wp, lp, k);
        }
        _ => return DefWindowProcW(hw, msg, wp, lp),
    }
    0
}
