//! topbar: Win+X menu tables and primary bar click dispatch.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// Right click on Start: the Win+X menu (Explorer's own is gone with the bar).
/// Win+X: (label in ru/en/ja/pt/zh, target); "!" targets are actions of ours, the rest goes through `open`.
pub(crate) const WINX_TOOLS: [(&str, &str, &str, &str, &str, &str); 16] = [
    ("Центр мобильности", "Mobility Center", "モビリティ センター", "Central de Mobilidade", "移动中心", "mblctr.exe"),
    ("Приложения и возможности", "Apps and Features", "アプリと機能", "Aplicativos e Recursos", "应用和功能", "ms-settings:appsfeatures"),
    ("Электропитание", "Power Options", "電源オプション", "Opções de Energia", "电源选项", "powercfg.cpl"),
    ("Просмотр событий", "Event Viewer", "イベント ビューアー", "Visualizador de Eventos", "事件查看器", "eventvwr.msc"),
    ("Система", "System", "システム", "Sistema", "系统", "ms-settings:about"),
    ("Диспетчер устройств", "Device Manager", "デバイス マネージャー", "Gerenciador de Dispositivos", "设备管理器", "devmgmt.msc"),
    ("Сетевые подключения", "Network Connections", "ネットワーク接続", "Conexões de Rede", "网络连接", "ms-settings:network"),
    ("Управление дисками", "Disk Management", "ディスクの管理", "Gerenciamento de Disco", "磁盘管理", "diskmgmt.msc"),
    ("Управление компьютером", "Computer Management", "コンピューターの管理", "Gerenciamento do Computador", "计算机管理", "compmgmt.msc"),
    ("Терминал", "Terminal", "ターミナル", "Terminal", "终端", "!term"),
    ("Диспетчер задач", "Task Manager", "タスク マネージャー", "Gerenciador de Tarefas", "任务管理器", "taskmgr.exe"),
    ("Параметры", "Settings", "設定", "Configurações", "设置", "ms-settings:"),
    ("Проводник", "File Explorer", "エクスプローラー", "Explorador de Arquivos", "文件资源管理器", "shell:MyComputerFolder"),
    ("Выполнить", "Run", "ファイル名を指定して実行", "Executar", "运行", "!run"),
    ("Рабочий стол", "Desktop", "デスクトップ", "Área de Trabalho", "桌面", "!desktop"),
    ("Представление задач", "Task View", "タスク ビュー", "Visão de Tarefas", "任务视图", "!taskview"),
];
pub(crate) const WINX_POWER: [(&str, &str, &str, &str, &str, &str); 5] = [
    ("Блокировка", "Lock", "ロック", "Bloquear", "锁定", "!lock"),
    ("Сон", "Sleep", "スリープ", "Suspender", "睡眠", "!sleep"),
    ("Гибернация", "Hibernate", "休止状態", "Hibernar", "休眠", "!hibernate"),
    ("Перезагрузка", "Restart", "再起動", "Reiniciar", "重启", "!restart"),
    ("Завершение работы", "Shut down", "シャットダウン", "Desligar", "关机", "!shutdown"),
];
/// The letters of each Win+X item in order, Windows' own (#321): Win+X, U, U shuts down; U, R restarts. The test below
/// keeps them on their items: one item added on top once shifted them all, and U, U hibernated.
pub(crate) const WINX_KEYS: [&str; 21] = ["b", "f", "o", "v", "y", "m", "w", "k", "g", "i", "t", "n", "e", "r", "d", "", "", "us", "uh", "ur", "uu"];

// ---------- window magnet (#133): a dragged window that ends near a screen edge or another window's edge sticks to it ----------


pub(crate) unsafe fn click(h: i32, left: bool, mid: bool) {
    liquid::note(&format!("click {h} left {left}"));
    match h {
        // the wide pill is a search field itself: typing goes into it, the results open over it (#228)
        SEARCH if left && lead_keys().iter().filter(|&&k| k == SEARCH).count() > 1 => {
            fly::toggle(fly::Kind::Start);
            let bar = BAR.load(Relaxed) as HWND;
            let (mut r, mut c): (RECT, RECT) = (zeroed(), zeroed());
            GetWindowRect(bar, &mut r);
            GetClientRect(bar, &mut c);
            if fly::is_open(fly::Kind::Start) {
                if let Some(x) = layout(c.right).lead_pos(SEARCH) {
                    fly::move_over_pill(r.left + x);
                }
            }
        }
        SEARCH if left => {
            // our search (rs-launcher listens for Alt+Space); without it the Start panel's own search
            let exe = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join(r"rs-search\rs-launcher.exe")).filter(|p| p.is_file());
            if let Some(exe) = exe {
                if !open_launcher() {
                    // killed: restart it; faked Alt+Space opens the window menu (#291)
                    let _ = i18n::launch::program(&exe.to_string_lossy());
                    fly::toggle(fly::Kind::Start);
                }
            } else {
                fly::toggle(fly::Kind::Start);
            }
        }
        // virtual desktops (#83). Task View lives in explorer's shell: without it Win+Tab does nothing (#120), so the button
        // opens our window grid instead (the Alt+Tab one: click a card, arrows + Enter, Esc or the button again closes)
        TASKVIEW if left && !find_other("Shell_TrayWnd").is_null() => keys(&[VK_LWIN, VK_TAB]),
        // right click: the virtual desktops (#367). Windows' own shortcuts for them need Explorer, like Win+Tab above
        TASKVIEW if !left && !mid && !find_other("Shell_TrayWnd").is_null() => desktops_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), TASKVIEW)),
        TASKVIEW if left => {
            if IsWindowVisible(SWWND.get()) != 0 {
                SWITCHING.store(false, Relaxed);
                alt_done(true);
            } else {
                SWITCHING.store(true, Relaxed);
                alt_tab(false);
                // no Alt to release here, so an outside click has to close it (#863)
                SetTimer(SWWND.get(), SW_OUTSIDE_TIMER, 30, None);
            }
        }
        // left: the language picker; right: straight to the next one (Win+Space is explorer's, gone under rs-shell)
        LANG if left => lang_menu(BAR.load(Relaxed) as HWND),
        LANG => next_lang(BAR.load(Relaxed) as HWND, false),
        WIFI_I if left => fly::toggle_click(fly::Kind::Quick),
        WIFI_I => match net_right_click(quick::has_wifi()) {
            NetRightClick::WifiFlyout => fly::toggle_click(fly::Kind::Wifi),
            NetRightClick::SettingsMenu => {
                // right click with no wireless adapter: only Network settings (like Windows 11's Ethernet icon)
                let items = vec![
                    fly::MItem::new(t!("Параметры сети", "Network settings", ja: "ネットワーク設定", pt: "Configurações de rede", zh: "网络设置", es: "Configuración de red", de: "Netzwerkeinstellungen", fr: "Paramètres réseau", tr: "Ağ ayarları", tw: "網路設定", uk: "Параметри мережі")),
                ];
                fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), WIFI_I), None, items, |_| {
                    open(&wide("ms-settings:network"));
                });
            }
        },
        // right click on the speaker: straight to the list of sound outputs
        VOL_I if !left => {
            fly::close_now();
            fly::output_menu(false);
        }
        VOL_I | BAT_I | DEV_I => fly::toggle_click(fly::Kind::Quick),
        CLOCK | BELL if left => fly::toggle_click(fly::Kind::Cal), // the notifications are under the calendar
        CLOCK => clock_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), CLOCK)), // right click: date and time and notifications (#126)
        SHOWDESK if left => winrust_common::desktop::toggle(),
        POW_R | POW_S | POW_H if left => power_click(h),
        POW_R => restart_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), POW_R)),
        KEYB if left => fly::touch_keyboard(),
        TRASH if left => { open(&wide("shell:RecycleBinFolder")); }
        TRASH => {
            let items = vec![fly::MItem::new(t!("Очистить корзину", "Empty Recycle Bin", ja: "ごみ箱を空にする", pt: "Esvaziar Lixeira", zh: "清空回收站", es: "Vaciar la Papelera", de: "Papierkorb leeren", fr: "Vider la Corbeille", tr: "Geri Dönüşüm Kutusunu boşalt", tw: "清理資源回收筒", ko: "휴지통 비우기", uk: "Очистити Кошик"))];
            fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), TRASH), None, items, |_| {
                // Windows asks before it deletes; its own thread, a big bin takes a while
                std::thread::spawn(|| unsafe { windows_sys::Win32::UI::Shell::SHEmptyRecycleBinW(null_mut(), null(), 0) });
            });
        }
        // WinRust Settings, as asked (#852); the bar's own settings are on right-click. Without it: the bar's.
        TOOLS if left => fly::toggle_click(fly::Kind::Tools),
        TOOLS => {}
        GEAR => match winrust_settings().map(|exe| i18n::launch::program(&exe.to_string_lossy())) {
            Some(true) => {}
            _ => bar_settings(),
        },
        TAPP..=-900 => {
            let slot = (h - TAPP) as usize;
            if slot == 0 {
                if left {
                    fly_toggle();
                } else if !mid {
                    choose_shown(); // right-click / two-finger tap: manage which icons stay on the bar
                }
            } else if mid || (left && GetAsyncKeyState(VK_CONTROL as i32) < 0) {
                if let Some(k) = bar_idx().get(slot - 1).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| x.key.clone()))) {
                    toggle_shown(&k); // back into the flyout
                    fly_refresh();
                }
            } else {
                let ti = bar_idx().get(slot - 1).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| (x.hwnd, x.uid, x.cb, x.ver))));
                ti.into_iter().for_each(|ti| tray_click(ti, left));
            }
        }
        0 if left => fly::toggle_click(fly::Kind::Start),
        0 => start_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), 0)),
        1.. => {
            if mid && opt(Opt::MidNew) != 0 {
                if let Some(button) = button_key(h) {
                    launch_instance(button);
                }
                return;
            }
            let (wins, pin) = BTNS.with_borrow(|b| b.get(h as usize).map(|b| (b.wins.clone(), b.pin))).unwrap_or_default();
            match (wins.first(), left) {
                // not running: launch the pinned app (a Store app may have updated since the pins were loaded)
                (None, true) => {
                    let launch = PINS.with_borrow_mut(|pins| pin.and_then(|i| pins.get_mut(i)).map(|p| {
                        if !p.file_manager {
                            p.target = fix_msix_pin(&p.lnk, &p.target).unwrap_or(std::mem::take(&mut p.target));
                        }
                        (p.file_manager, p.lnk.clone(), p.target.clone())
                    }));
                    if let Some((manager, lnk, target)) = launch {
                        if mac_dock() {
                            // the Mac's launch bounce, until the app's window shows up
                            if let Some(p) = pin {
                                mac::bounce(-(p as isize) - 1, false);
                            }
                        }
                        if manager {
                            if let Some(exe) = file_manager::replacement() { open_file_manager(&exe, false); }
                        } else if let Some(w) = hidden_window_of(&target) {
                            // the app is running with its window hidden: show it instead of starting a second instance
                            if IsIconic(w) != 0 { ShowWindow(w, SW_RESTORE); } else { ShowWindow(w, SW_SHOW); }
                            bring(w);
                        } else {
                            open(&lnk);
                        }
                    }
                }
                (Some(&w), false) => close_window(w), // right / middle click
                // several windows of one app: pick which one (the same list the right-click menu opens with)
                (Some(_), true) if wins.len() > 1 => {
                    if !click_group(&wins) {
                        let bar = BAR.load(Relaxed) as HWND;
                        if opt(Opt::MenuClick) != 0 || !thumbs::show_preview(h, tip_cx(&bar_layout(bar), h)) {
                            app_menu(bar, h); // (#358)
                        }
                    }
                }
                (Some(&w), true) => {
                    // like the Windows taskbar: the active app's button minimizes it, a minimized one restores, any other raises
                    let fg = GetForegroundWindow();
                    if wins.contains(&fg) && IsIconic(fg) == 0 {
                        note_minimize(fg);
                        ShowWindowAsync(fg, SW_MINIMIZE); // never wait for the app: a busy one held the bar
                    } else {
                        bring(w);
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}
