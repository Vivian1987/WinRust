//! topbar flyouts: calendar, notification, network, Start, and power actions.

use super::*;

pub(super) unsafe fn run_panel_act(a: Act, rect: RECT, x: i32) {
    match a {
        Act::CalPrev | Act::CalNext => {
            let (mut y, mut m) = CAL.get();
            m += if a == Act::CalNext { 1 } else { -1 };
            (y, m) = if m < 1 { (y - 1, 12) } else if m > 12 { (y + 1, 1) } else { (y, m) };
            CAL.set((y, m));
        }
        Act::Note(id) => crate::notif::dismiss(id),
        Act::NoteOpen(id) => crate::notif::open(id),
        Act::NoteClear => crate::notif::clear(),
        Act::CalToday => {
            let t = display_now();
            CAL.set((t.wYear as i32, t.wMonth as i32));
            SELDAY.set((0, 0, 0));
        }
        Act::CalDay(d) => {
            let (y, m) = CAL.get();
            SELDAY.set((y, m, d));
        }
        Act::RemAdd => {
            REM_PAST.set(false);
            rem_commit();
        }
        Act::RemDel(i) => {
            if let Some(r) = crate::rem::on_day(pick_day()).get(i) {
                crate::rem::remove(r);
            }
        }
        Act::Net(i) => {
            let n = NETS.with_borrow(|n| n.get(i).map(|n| (n.connected, n.profile.clone(), n.auth, n.secure, n.ssid.clone(), n.g)));
            let Some((connected, profile, auth, secure, ssid, iface)) = n else { return };
            if connected {
                // the card is information; its Disconnect button is the action
            } else if let Some(p) = profile {
                wifi_connect(&p, &iface);
                start_connecting(&ssid);
            } else if !secure {
                NETS.with_borrow(|l| wifi_join(&l[i], ""));
            } else if matches!(auth, 4 | 7 | 9) {
                PASS.set(Some((i, String::new())));
            } else {
                open(&wide("ms-settings:network-wifi"));
                close();
            }
        }
        Act::NetOff(i) => {
            // only the clicked network's adapter: a second adapter keeps its connection (#1335)
            if let Some(g) = NETS.with_borrow(|n| disconnect_target(n, i)) {
                with_iface(&g, |h, g| _ = WlanDisconnect(h, g, null()));
            }
            CONNECTING.set(None);
            NOTE.set(t!("Отключено", "Disconnected", ja: "切断", pt: "Desconectado", zh: "已断开", es: "Desconectado", de: "Getrennt", fr: "Déconnecté", tr: "Bağlı değil", tw: "已中斷連線", uk: "Відключено").into());
            networks_changed();
        }
        Act::Ctx(j) => {
            let Some((ssid, ..)) = CTX.take() else { return };
            match ctx_items(&ssid).get(j as usize).map(|i| i.1) {
                Some(0) => {
                    if let Some(i) = NETS.with_borrow(|n| n.iter().position(|n| n.ssid == ssid)) {
                        run_act(Act::Net(i), rect, x);
                    }
                }
                Some(1) => {
                    if let Some(i) = NETS.with_borrow(|n| n.iter().position(|n| n.ssid == ssid)) {
                        run_act(Act::NetOff(i), rect, x);
                    }
                }
                Some(2) => forget(&ssid),
                Some(3) => {
                    open(&wide("ms-settings:network-wifisettings"));
                    close();
                }
                _ => {}
            }
        }
        Act::App(i) => {
            if launch(i) {
                close();
            }
        }
        Act::Fav(ai) => {
            let Some(app) = APPS.lock().unwrap().get(ai).cloned() else { return };
            if app.is_store {
                bump_name(&app.name);
            }
            open(&app.path);
            close();
        }
        Act::PinGroupBackdrop | Act::PinGroupCard => {
            close_pin_group(FH.get(), true);
        }
        Act::PinGroupTitle => {
            start_group_rename(FH.get(), rect, x);
        }
        Act::PinItem(idx) => {
            // In Win7 style Start, a pin item is a left-column row: open its app, or open its group card for a group.
            // Non-Win7 styles activate pins on mouse-up via activate_pin_item in finish_pin_drag.
            if style() == i18n::style::Style::Win7 {
                let item = lock_pins().items.get(idx).cloned();
                match item {
                    Some(crate::start_pins::StartItem::App(path)) => {
                        launch_path(&path);
                        close();
                    }
                    Some(crate::start_pins::StartItem::Group { .. }) => {
                        POWER_MENU.set(false);
                        open_pin_group_at(idx, rect);
                    }
                    None => {}
                }
            }
        }
        Act::PinGroupMember(_) => {}
        Act::PowerMenu => {
            // Win7 Start's shut-down arrow: open or close the power menu above the button.
            if style() == i18n::style::Style::Win7 {
                let (w, h) = size(Kind::Start);
                let open = !POWER_MENU.get() && win7::power_menu_rows(w, h, power_order().len()) > 0;
                POWER_MENU.set(open);
                CONFIRM.set(-1);
                OVER.set(None);
                if open {
                    close_pin_group(FH.get(), true);
                }
            }
        }
        Act::PowerMenuClose => {
            POWER_MENU.set(false);
            OVER.set(None);
        }
        // lock, sleep, hibernate, restart and shut down ask first (two buttons in place of the icons); nothing happens
        // before the red one is pressed
        Act::Power(p) if !crate::mac() => {
            POWER_MENU.set(false);
            CONFIRM.set(p as i32);
            OVER.set(None); // the question's buttons now sit where the icons were: no stale hover (and name hint) of the icon
        }
        Act::PowerNo => {
            CONFIRM.set(-1);
            OVER.set(None);
        }
        Act::Power(p) | Act::PowerGo(p) => {
            if a == Act::Power(p) && matches!(p, 2 | 3) && CONFIRM.get() != p as i32 {
                CONFIRM.set(p as i32); // the macOS style: the first click only arms it
                return;
            }
            close();
            match p {
                0 => {
                    let _ = Command::new("rundll32.exe").args(["user32.dll,LockWorkStation"]).creation_flags(NO_WINDOW).spawn();
                }
                1 => {
                    // on its own thread: the call returns only after wake-up
                    std::thread::spawn(sleep_now);
                }
                // the macOS style with a Windows update waiting: the buttons say "Update and ...", and do that
                2 if update_at_power() && crate::mac::power_with_update(true) => {}
                3 if update_at_power() && crate::mac::power_with_update(false) => {}
                2 => {
                    let args = winrust_common::power::Action::Restart.shutdown_args().unwrap_or(&["/r", "/t", "0"]);
                    let _ = Command::new("shutdown").args(args).creation_flags(NO_WINDOW).spawn();
                }
                4 => {
                    let _ = Command::new("shutdown").arg("/h").creation_flags(NO_WINDOW).spawn();
                }
                _ => {
                    let args = winrust_common::power::Action::ShutDown.shutdown_args().unwrap_or(&["/s", "/t", "0"]);
                    let _ = Command::new("shutdown").args(args).creation_flags(NO_WINDOW).spawn();
                }
            }
        }
        _ => {}
    }
}
