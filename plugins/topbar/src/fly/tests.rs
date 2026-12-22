//! topbar flyouts: unit tests.

use super::*;

#[cfg(test)]
mod tile_glide_tests {
    #[test]
    fn glides_reach_their_place() {
        let mut x = 0.0;
        for _ in 0..10 {
            x = super::glide(x, 100.0, 16.0);
        }
        assert!(x > 85.0 && x < 100.0, "{x}");
        assert_eq!(super::glide(0.0, 100.0, 500.0), 100.0); // the panel just opened: no glide
    }
}

#[cfg(test)]
mod group_tests {
    #[test]
    fn folders_keep_their_apps_until_opened() {
        let p = |s: &str| format!(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\{s}");
        assert_eq!(super::group_of(&p(r"Git\Git Bash.lnk")), Some("Git"));
        assert_eq!(super::group_of(&p("Paint.lnk")), None);
        let paths = ["group:Git".to_string(), p(r"Git\Git Bash.lnk"), p(r"Git\Git GUI.lnk"), p("Paint.lnk"), p(r"Solo\Solo.lnk")];
        let keys: Vec<(Option<&str>, Option<&str>)> = paths.iter().map(|p| (super::group_of(p), p.strip_prefix(super::GROUP))).collect();
        assert_eq!(super::grouped(&keys, vec![], ""), [0, 3, 4]); // a folder with one app has no row: the app is listed
        assert_eq!(super::grouped(&keys, vec![], "Git"), [0, 1, 2, 3, 4]);
        assert_eq!(super::grouped(&keys, vec![3], ""), [3, 0, 4]);
        // an entry listed under another folder than its own (a Windows tool): it opens with that folder's row
        let keys = [(None, Some("Windows Tools")), (Some("Windows Tools"), None), (Some("Windows Tools"), None), (None, None)];
        assert_eq!(super::grouped(&keys, vec![], ""), [0, 3]);
        assert_eq!(super::grouped(&keys, vec![], "Windows Tools"), [0, 1, 2, 3]);
    }

    #[test]
    fn the_list_leaves_out_what_windows_start_leaves_out() {
        use super::Shown::*;
        let w = r"c:\windows";
        let lnk = |f, n, t| super::shown_like_windows(f, n, t, w, true); // a shortcut of the Start menu folders
        let item = |f, n, t| super::shown_like_windows(f, n, t, w, false); // an Apps folder item or one of our own entries
        // apps stay, wherever they sit
        assert_eq!(lnk(None, "Bitwarden", r"c:\users\a\appdata\local\programs\bitwarden\bitwarden.exe"), App);
        assert_eq!(lnk(Some("VideoLAN"), "VLC media player", r"c:\program files\videolan\vlc\vlc.exe"), App);
        assert_eq!(item(None, "Calculator", "microsoft.windowscalculator_8wekyb3d8bbwe!app"), App);
        assert_eq!(lnk(None, "Office", ""), App); // an advertised shortcut names no file
        // ... also when they start a program of the Windows folder
        assert_eq!(lnk(Some("Accessibility"), "Magnifier", r"c:\windows\system32\magnify.exe"), App);
        assert_eq!(lnk(Some("Visual Studio 2026"), "Developer Command Prompt for VS", r"c:\windows\system32\cmd.exe"), App);
        assert_eq!(lnk(None, "WSL", r"c:\windows\system32\wsl.exe"), App);
        // manuals, web links, installers and uninstallers go
        assert_eq!(lnk(Some("PuTTY (64-bit)"), "PuTTY Manual", r"c:\program files\putty\putty.chm"), No);
        assert_eq!(lnk(Some("Python 3.12"), "Python 3.12 Manuals (64-bit)", r"c:\python312\doc\html\index.html"), No);
        assert_eq!(item(Some("VideoLAN"), "Release Notes", r"{6d809377-6af0-444b-8957-a3773f02200e}\videolan\vlc\news.txt"), No);
        assert_eq!(item(None, "Node.js website", "https://nodejs.org/"), No);
        assert_eq!(item(None, "Nsight Redistributable", r"c:\programdata\nvidia\nsight.msi"), No);
        assert_eq!(lnk(Some("ONLYOFFICE"), "Uninstall", r"c:\program files\onlyoffice\unins000.exe"), No);
        assert_eq!(lnk(Some("Startup"), "Steam", r"c:\program files\steam\steam.exe"), No);
        assert_eq!(lnk(None, "Administrative Tools", ""), No);
        assert_eq!(item(None, "Windows Tools", "microsoft.windows.administrativetools"), No); // the folder row stands for it
        // Windows' own tools: in Windows Tools
        assert_eq!(lnk(Some("Administrative Tools"), "Services", r"c:\windows\system32\services.msc"), Tool);
        assert_eq!(lnk(Some("System Tools"), "Command Prompt", r"c:\windows\system32\cmd.exe"), Tool);
        assert_eq!(lnk(Some("Windows PowerShell"), "Windows PowerShell", r"c:\windows\system32\windowspowershell\v1.0\powershell.exe"), Tool);
        assert_eq!(item(None, "Component Services", r"{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}\comexp.msc"), Tool);
        assert_eq!(item(None, "Programs and Features", r"c:\windows\system32\appwiz.cpl"), Tool);
        assert_eq!(item(None, "Windows App", r"c:\windowsapps\app.exe"), App); // "c:\windows" is not a prefix of "c:\windowsapps"
    }

    #[test]
    fn apps_folder_ids_name_their_file() {
        assert_eq!(super::apps_folder_target(r"C:\Tools\x.EXE").as_deref(), Some(r"c:\tools\x.exe"));
        assert_eq!(super::apps_folder_target("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), None);
        assert_eq!(super::apps_folder_target("electron.app.Bitwarden"), None);
        let win = std::env::var("SystemRoot").unwrap().to_lowercase();
        assert_eq!(super::apps_folder_target(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe"), Some(format!(r"{win}\system32\cmd.exe")));
    }
}

#[cfg(test)]
mod fly_tests {
    #[test]
    fn flyout_timer_ids_are_distinct() {
        let mut ids = [1, 2, 3, 6, super::ICON_TIMER, super::RECLAIM_TIMER, super::CARET_TIMER_ID];
        ids.sort_unstable();
        for w in ids.windows(2) {
            assert_ne!(w[0], w[1], "duplicate flyout timer id {}", w[0]);
        }
    }

    #[test]
    fn search_exe_suffix_handles_unicode_paths() {
        for path in ["", "exe", "微", "微信", "游戏库", "文件.gz", "工具.exe备份", "🙂中文"] {
            assert!(!super::has_exe_suffix(path));
        }
        assert!(super::has_exe_suffix(r"C:\程序\微信.ExE"));
        assert!(super::has_exe_suffix("tool.exe"));
    }

    use super::{flip_layout, score, init, is_open, toggle, close_now, Kind, FLY, FH, GetModuleHandleW, GetUpdateRect, SetProcessDPIAware, null, null_mut, DestroyWindow, IsWindow};

    #[test]
    fn outputs_mark_the_default_and_distinguish_identical_names() {
        use winrust_common::audio::Dev;
        let devices = ["LG", "USB", "LG"].map(|name| name.to_string());
        let devices: Vec<_> = devices.into_iter().enumerate().map(|(i, name)| Dev { name, id: i.to_string(), default: i == 2 }).collect();
        let items = super::output_items(&devices);
        assert_eq!(items.iter().map(|it| (it.label.as_str(), it.on)).collect::<Vec<_>>(), [("1. LG", false), ("USB", false), ("2. LG", true)]);
    }

    #[test]
    fn recent_apps_are_the_new_ones_then_the_last_used() {
        use super::pick_recent;
        let (day, now) = (24 * 3600, 1_000 * 24 * 3600);
        // (index, installed, last used, launches)
        let apps = [
            (0, now - day, 0, 0),        // installed yesterday, never opened: new
            (1, now - 3 * day, 0, 0),    // three days ago: new, after the newer one
            (2, now - 30 * day, 0, 0),   // a month ago and never opened: neither new nor used
            (3, now - day, now - 60, 1), // installed yesterday and opened since: used, not new
            (4, 0, now - 3600, 9),       // used an hour ago
            (5, 0, 0, 4),                // counted before use was timed: after the timed ones, by its count
            (6, 0, 0, 7),
        ];
        assert_eq!(pick_recent(&apps, now, 6), (vec![0, 1, 3, 4, 6, 5], 2));
        // the new ones take half the rows at most while used ones wait for the rest
        assert_eq!(pick_recent(&apps, now, 2), (vec![0, 3], 1));
        // nothing used yet (a new PC): the new ones fill the rows
        assert_eq!(pick_recent(&apps[..3], now, 4), (vec![0, 1], 2));
        assert_eq!(pick_recent(&apps, now, 0), (vec![], 0));
        // a suite's shortcuts, made by one installer a minute and a half apart: two stand for all of them
        let suite: Vec<_> = (0..9).map(|i| (i, now - day - 90 * i as u64, 0, 0)).chain([(9, now - 2 * day, 0, 0)]).collect();
        assert_eq!(pick_recent(&suite, now, 6), (vec![0, 1, 9], 3));
    }

    #[test]
    fn start_keeps_its_rows_on_a_short_screen() {
        use super::{rows_in, ROWS};
        if crate::mac() {
            // this machine's own style is the macOS one: lower rows and a lower foot, eight rows under the caption
            assert_eq!(rows_in(66 + 26 + 8 * 36 + 72, 66 + 26), 8);
            assert_eq!(rows_in(66 + 8 * 36 + 26 + 72, 66), 8, "a search: the rows the caption's room does not make nine");
            return;
        }
        assert_eq!(rows_in(640, 128), ROWS); // the usual panel: ten rows under the store banner
        assert_eq!(rows_in(640, 66), ROWS, "no banner: still ten, the panel keeps its size");
        assert_eq!(rows_in(480, 128), 6); // 1600x1200 at 200 %: a shorter panel, the search field stays on screen
        assert_eq!(rows_in(128 + 112 + 3 * 40, 128), 3);
        assert_eq!(rows_in(100, 128), 0, "nonsense in, nothing out");
    }

    /// A window's row in an app's menu has a × of its own, inside the row and on top of it; other rows have none (#401).
    #[test]
    fn a_window_row_has_its_own_close_box() {
        use super::{act_at, rects, Act, MItem, MHEAD, MITEMS};
        MHEAD.set(None);
        MITEMS.set(vec![MItem::new("Edge – a").closable(), MItem::new("Edge – b").closable(), MItem::new("New window").sep()]);
        let rs = rects(Kind::Menu);
        let at = |a: Act| rs.iter().find(|(_, b)| *b == a).map(|(r, _)| *r);
        for i in 0..2u8 {
            let (row, x) = (at(Act::Menu(i)).unwrap(), at(Act::MenuClose(i)).unwrap());
            assert!(x.left > row.left && x.right <= row.right && x.top >= row.top && x.bottom <= row.bottom, "inside its row");
            let hit = act_at(Kind::Menu, (x.left + x.right) / 2, (x.top + x.bottom) / 2).map(|a| a.1);
            assert!(hit == Some(Act::MenuClose(i)), "a click on the × closes, it does not activate");
            let hit = act_at(Kind::Menu, row.left + 4, (row.top + row.bottom) / 2).map(|a| a.1);
            assert!(hit == Some(Act::Menu(i)), "the rest of the row still activates the window");
        }
        assert!(at(Act::MenuClose(2)).is_none(), "only window rows");
        MITEMS.set(Vec::new());
    }

    #[test]
    fn dismissing_a_menu_drops_its_launcher_and_picking_runs_once() {
        use super::{close, pick_menu, MPICK};
        use std::rc::Rc;
        let seen = Rc::new(std::cell::Cell::new(0));
        for choose in [false, true] {
            let value = seen.clone();
            FLY.set(Some(Kind::Menu));
            MPICK.set(Some(Box::new(move |i| value.set(i))));
            if choose { pick_menu(1); } else { close(); }
            assert_eq!(Rc::strong_count(&seen), 1);
            assert_eq!(seen.get(), usize::from(choose));
            assert!(MPICK.take().is_none());
        }
    }

    #[test]
    fn menu_header_is_only_clickable_with_an_action() {
        use super::{act_at, rects, Act, MItem, MHEAD, MHEAD_ACT, MITEMS};
        use std::ptr::null_mut;
        MITEMS.set(vec![MItem::new("New window")]);
        MHEAD.set(Some((null_mut(), "", "App".into(), "Running".into())));
        MHEAD_ACT.set(None);
        assert!(rects(Kind::Menu).iter().all(|(_, a)| *a != Act::MenuHead), "plain header is not a hit target");
        MHEAD_ACT.set(Some(Box::new(|| {})));
        let rs = rects(Kind::Menu);
        let head = rs.iter().find(|(_, a)| *a == Act::MenuHead).unwrap().0;
        let row = rs.iter().find(|(_, a)| *a == Act::Menu(0)).unwrap().0;
        assert!(head.bottom < row.top, "header stays above the first item");
        assert!(act_at(Kind::Menu, (head.left + head.right) / 2, (head.top + head.bottom) / 2).map(|a| a.1) == Some(Act::MenuHead));
        MHEAD.set(None);
        assert!(rects(Kind::Menu).iter().all(|(_, a)| *a != Act::MenuHead), "no header, no target");
        MHEAD_ACT.set(None);
        MITEMS.set(Vec::new());
    }

    #[test]
    fn layout_flip_both_ways() {
        assert_eq!(flip_layout("сркщьу"), "chrome");
        assert_eq!(flip_layout("ntktuhfv"), "телеграм");
        assert_eq!(flip_layout("vs code"), "мы сщву");
    }

    #[test]
    fn wheel_only_scrolls_the_start_flyout() {
        use super::*;
        if crate::mac() {
            return; // this PC runs the Oxid style, whose Start scrolls by rows
        }
        unsafe {
            let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP | WS_VISIBLE, -32000, -32000, 100, 100, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            assert!(!hwnd.is_null());
            FH.set(hwnd);
            FLY.set(Some(Kind::Quick));
            SCROLL_Y.set(80);
            ValidateRect(hwnd, null());
            proc(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
            assert_eq!(SCROLL_Y.get(), 80);
            assert_eq!(GetUpdateRect(hwnd, null_mut(), 0), 0);

            FLY.set(Some(Kind::Start));
            proc(hwnd, WM_MOUSEWHEEL, 120 << 16, 0);
            assert_eq!(SCROLL_Y.get(), 0);
            assert_ne!(GetUpdateRect(hwnd, null_mut(), 0), 0);
            FH.set(null_mut());
            FLY.set(None);
            DestroyWindow(hwnd);
        }
    }

    /// The Win button always opens Start: a press right after a close is not dropped, and a state left saying "open" with no
    /// window behind it (CreateWindowExW failed) does not turn the button into a close-only no-op.
    #[test]
    fn win_button_always_opens_start() {
        unsafe {
            SetProcessDPIAware();
            init(GetModuleHandleW(null()));
            toggle(Kind::Start);
            assert!(is_open(Kind::Start), "the first press opens Start");
            assert_eq!(GetUpdateRect(FH.get(), null_mut(), 0), 0, "Start paints before returning to the message loop");
            toggle(Kind::Start);
            assert!(!is_open(Kind::Start), "the second press closes it");
            toggle(Kind::Start);
            assert!(is_open(Kind::Start), "a press right after the close opens it again");
            let live = FH.get();
            assert!(!live.is_null() && IsWindow(live) != 0);
            DestroyWindow(live);
            close_now();
            // the window is gone but the state still says "open" (what a failed creation or a kill behind our back leaves)
            FLY.set(Some(Kind::Start));
            FH.set(null_mut());
            toggle(Kind::Start);
            assert!(is_open(Kind::Start) && IsWindow(FH.get()) != 0, "the press opens a real panel");
            close_now();
        }
    }

    #[test]
    fn ranking() {
        assert_eq!(score("visual studio code", "vis"), Some(0));
        assert_eq!(score("visual studio code", "cod"), Some(1));
        assert_eq!(score("visual studio code", "vsc"), Some(2));
        assert_eq!(score("calculator", "cul"), Some(3));
        assert_eq!(score("calculator", "xyz"), None);
        assert_eq!(score("calculator", ""), None);
        assert_eq!(score("v", "v"), Some(0)); // one-letter initials do not count, the prefix does
    }
}

#[cfg(test)]
mod tile_tests {
    use super::*;

    #[test]
    fn night_menu_lists_every_strength_light_to_strong() {
        let k = crate::quick::NIGHT_STEPS;
        assert!(k.windows(2).all(|w| w[0] > w[1]), "warmer down the list");
        let labels: Vec<String> = k.iter().map(|&k| night_step_label(k)).collect();
        assert!(labels.iter().zip(k).all(|(l, k)| l.ends_with(&format!("{k} K"))));
        assert_eq!(labels.iter().collect::<std::collections::HashSet<_>>().len(), k.len(), "no two rows alike");
    }

    #[test]
    fn saved_order_survives_junk_and_moves() {
        assert_eq!(parse_order(""), [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(parse_order("2 2 99 x 0"), [2, 0, 1, 3, 4, 5, 6, 7, 8, 9]);
        // an order saved before the VPN tile came keeps its places, the VPN tile last
        assert_eq!(parse_order("8 7 6 5 4 3 2 1 0"), [8, 7, 6, 5, 4, 3, 2, 1, 0, 9]);
        let o = parse_order("");
        assert_eq!(moved(o, 0, 2), [1, 2, 0, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(moved(o, 8, 0), [8, 0, 1, 2, 3, 4, 5, 6, 7, 9]);
        assert_eq!(moved(o, 4, 4), o);
    }

    #[test]
    fn each_start_power_icon_offers_cancel_and_returns_to_the_row() {
        use super::{Act, CONFIRM, power_order, rects, run_act};
        if crate::mac() {
            return; // that style arms the button instead of asking
        }
        if crate::win7() {
            return; // the Win7 style keeps power actions behind its power menu
        }
        CONFIRM.set(-1);
        for &p in power_order() {
            let at = |a| rects(Kind::Start).into_iter().find(|&(_, v)| v == a).unwrap().0;
            let icon = at(Act::Power(p));
            // Only dispatch the icon and Cancel. Never execute the action under test.
            unsafe { run_act(Act::Power(p), icon, icon.left) };
            assert_eq!(CONFIRM.get(), p as i32);
            assert!(!rects(Kind::Start).iter().any(|(_, a)| matches!(a, Act::Power(_))));
            let cancel = at(Act::PowerNo);
            assert!(at(Act::PowerGo(p)).right < cancel.left);
            unsafe { run_act(Act::PowerNo, cancel, cancel.left) };
            assert_eq!(CONFIRM.get(), -1);
            assert_eq!(rects(Kind::Start).iter().filter(|(_, a)| matches!(a, Act::Power(_))).count(), power_order().len());
        }
    }

    #[test]
    fn visible_order_hides_missing_radios_and_preserves_saved_order() {
        let base = parse_order("");
        let none = TileCaps { wifi: false, bluetooth: false, airplane: false, hotspot: false, vpn: false };
        let vis = visible_order(base, none);
        assert_eq!(vis, vec![3, 4, 5, 7, 8]);
        assert_eq!(tile_rows_for(vis.len()), 2);
        // Reordering visible tiles preserves hidden IDs so plugging in a USB adapter restores them.
        let reordered = moved(base, 8, 3);
        assert_eq!(visible_order(reordered, none), vec![8, 3, 4, 5, 7]);
        assert_eq!(visible_order(reordered, TileCaps { wifi: true, bluetooth: false, airplane: true, hotspot: true, vpn: false }), vec![0, 2, 8, 3, 4, 5, 6, 7]);
        // the VPN tile shows only where there is a VPN to switch
        assert_eq!(visible_order(base, TileCaps { wifi: true, bluetooth: true, airplane: true, hotspot: true, vpn: true }), (0..10).collect::<Vec<u8>>());
        assert_eq!(tile_rows_for(10), 4);
        assert_eq!(tile_rows_for(9), 3);
    }
}

#[cfg(test)]
mod flyout_pos_tests {
    use super::{Kind, flyout_x};

    #[test]
    fn flyouts_align_with_full_width_dock_and_fitted_bars() {
        // Full-width bar [0, 1920): keeps the 8 px margin from screen edges
        assert_eq!(flyout_x(Kind::Quick, 360, 1920, 0, 1920, false, 0, 8), 1552);
        assert_eq!(flyout_x(Kind::Wifi, 360, 1920, 0, 1920, false, 0, 8), 1552);
        assert_eq!(flyout_x(Kind::Cal, 360, 1920, 0, 1920, false, 0, 8), 1552);
        assert_eq!(flyout_x(Kind::Start, 520, 1920, 0, 1920, true, 0, 8), 8);
        assert_eq!(flyout_x(Kind::Start, 520, 1920, 0, 1920, false, 0, 8), 700);
        assert_eq!(flyout_x(Kind::Tools, 228, 1920, 0, 1920, true, 0, 8), 8);
        assert_eq!(flyout_x(Kind::Menu, 240, 1920, 0, 1920, false, 400, 8), 400);

        // Floating Dock (60% width: [384, 1536))
        assert_eq!(flyout_x(Kind::Quick, 360, 1920, 384, 1152, false, 0, 8), 1176); // right edge = 1536
        assert_eq!(flyout_x(Kind::Wifi, 360, 1920, 384, 1152, false, 0, 8), 1176);
        assert_eq!(flyout_x(Kind::Cal, 360, 1920, 384, 1152, false, 0, 8), 1176);
        assert_eq!(flyout_x(Kind::Start, 520, 1920, 384, 1152, true, 0, 8), 384); // left edge = 384
        assert_eq!(flyout_x(Kind::Start, 520, 1920, 384, 1152, false, 0, 8), 700);

        // "Length fits the contents" bar ([640, 1280))
        assert_eq!(flyout_x(Kind::Quick, 360, 1920, 640, 640, false, 0, 8), 920); // right edge = 1280
        assert_eq!(flyout_x(Kind::Cal, 360, 1920, 640, 640, false, 0, 8), 920);
        assert_eq!(flyout_x(Kind::Start, 520, 1920, 640, 640, true, 0, 8), 640); // left edge = 640
        assert_eq!(flyout_x(Kind::Start, 520, 1920, 640, 640, false, 0, 8), 700);

        // Nearly full-width fitted bar ([3, 1917)): respects screen margins
        assert_eq!(flyout_x(Kind::Quick, 360, 1920, 3, 1914, false, 0, 8), 1552);
        assert_eq!(flyout_x(Kind::Start, 520, 1920, 3, 1914, true, 0, 8), 8);

        // Narrow bar (240 px) and screen narrower than flyout: stays on screen without panicking
        assert_eq!(flyout_x(Kind::Quick, 360, 1920, 840, 240, false, 0, 8), 720);
        assert_eq!(flyout_x(Kind::Start, 520, 400, 0, 400, false, 0, 8), 8);
    }

    #[test]
    fn map_coord_translates_virtualized_coords_after_scale_change() {
        use super::map_coord;
        // Scale unchanged: identity
        assert_eq!(map_coord(640, 0, 1920, 0, 1920), 640);
        // Scale increased 100% -> 150%: 1920x1080 virtualized to 1280x720
        assert_eq!(map_coord(0, 0, 1280, 0, 1920), 0);
        assert_eq!(map_coord(640, 0, 1280, 0, 1920), 960);
        assert_eq!(map_coord(1280, 0, 1280, 0, 1920), 1920);
        // Scale decreased 150% -> 100%: 1920x1080 virtualized to 2880x1620
        assert_eq!(map_coord(1440, 0, 2880, 0, 1920), 960);
        // Non-zero origin monitor
        assert_eq!(map_coord(2560, 1920, 3200, 1920, 3840), 2880);
        // Degenerate span: safe fallback
        assert_eq!(map_coord(100, 0, 0, 0, 1920), 100);
    }
}

#[cfg(test)]
mod disconnect_tests {
    use super::*;

    fn net(ssid: &str, connected: bool, g: u128) -> Net {
        Net { ssid: ssid.into(), raw: ssid.as_bytes().to_vec(), q: 3, secure: true, profile: Some(ssid.into()), connected, auth: 8, g: windows_sys::core::GUID::from_u128(g) }
    }

    #[test]
    fn disconnect_targets_only_the_clicked_network() {
        let a = 0x1111_1111_1111_1111_1111_1111_1111_1111u128;
        let b = 0x2222_2222_2222_2222_2222_2222_2222_2222u128;
        let nets = [net("hotspot", true, a), net("work", true, b)];
        // GUID has no PartialEq/Debug here: compare its first field
        assert_eq!(disconnect_target(&nets, 0).map(|g| g.data1), Some(0x1111_1111));
        assert_eq!(disconnect_target(&nets, 1).map(|g| g.data1), Some(0x2222_2222));
        assert_eq!(disconnect_target(&nets, 2).map(|g| g.data1), None);
    }
}
