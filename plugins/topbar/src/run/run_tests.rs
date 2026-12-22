use super::desktops::{index_in, lock_pressed};
use super::hook_match::touchpad_search_tap;
use super::synth::{arm_suppress, is_remote_desktop_window, remote_win, should_probe_win, stuck_win, win_down_after};
use std::sync::atomic::AtomicBool;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_RWIN};

#[test]
fn touchpad_search_tap_is_win_ctrl_shift_only() {
    assert!(touchpad_search_tap(true, true, true, false));
    assert!(!touchpad_search_tap(true, true, true, true));
    assert!(!touchpad_search_tap(false, true, true, false));
    assert!(!touchpad_search_tap(true, false, true, false));
    assert!(!touchpad_search_tap(true, true, false, false));
}

#[test]
fn send_synth_is_nonblocking_and_respects_blocked_and_unavailable_states() {
    use super::synth::{SynthKey, send_synth};
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let lwin = SynthKey::Release { vk: VK_LWIN, extended: true };
    let rwin = SynthKey::Release { vk: VK_RWIN, extended: true };
    assert!(!send_synth(None, false, lwin), "uninitialized worker falls back to real release");
    assert!(!send_synth(Some(&tx), true, lwin), "UIPI-blocked foreground falls back to real release");
    assert!(send_synth(Some(&tx), false, SynthKey::Mask { tag: 0 }));
    assert!(send_synth(Some(&tx), false, lwin));
    assert!(!send_synth(Some(&tx), false, rwin), "full channel must not block");
    assert_eq!(rx.recv().unwrap(), SynthKey::Mask { tag: 0 });
    assert_eq!(rx.recv().unwrap(), lwin);
    drop(rx);
    assert!(!send_synth(Some(&tx), false, lwin), "disconnected worker falls back to real release");
}

#[test]
fn probe_skips_auto_repeat_and_normal_desktop() {
    assert!(!should_probe_win(false, false, false));
    assert!(!should_probe_win(true, true, true));
    assert!(should_probe_win(true, false, false));
    assert!(should_probe_win(false, true, false));
}

#[test]
fn a_win_key_the_remote_client_leaves_opens_our_start() {
    // feeds (taken by the client, Win, down, auto-repeat) events and says whether Start opened
    let run = |keys: &[(bool, bool, bool, bool)]| {
        keys.iter().fold((false, false), |(alone, opened), &(taken, win, down, repeat)| {
            let (alone, start) = remote_win(taken, win, down, repeat, alone);
            (alone, opened || start)
        }).1
    };
    let (down, held, up) = ((false, true, true, false), (false, true, true, true), (false, true, false, false));
    assert!(run(&[down, up]));
    assert!(run(&[down, held, held, up]));
    assert!(!run(&[(true, true, true, false), (true, true, false, false)]), "the client took Win");
    assert!(!run(&[(true, true, true, false), up]), "the client took only the press");
    assert!(!run(&[down, (false, false, true, false), (false, false, false, false), up]), "Win+key");
    assert!(!run(&[down, (false, false, true, false), held, up]), "a repeat after Win+key");
    assert!(!run(&[up]), "Win was pressed before the client came to the front");
}

#[test]
fn stock_start_suppress_window_arms_when_blocked_or_fullscreen() {
    assert_eq!(arm_suppress(1000, true, false), 0);
    assert_eq!(arm_suppress(1000, false, false), 2200);
    assert_eq!(arm_suppress(1000, true, true), 2200);
}

#[test]
fn only_a_released_win_key_is_stuck() {
    assert_eq!(stuck_win(0, 1), 1);
    assert_eq!(stuck_win(1, 1), 0); // really held
    assert_eq!(stuck_win(2, 3), 1);
    assert_eq!(stuck_win(1, 0), 0); // Windows cannot say (an elevated app in front)
}

#[test]
fn win_down_clears_on_release_and_win_l() {
    let m = win_down_after(0, VK_LWIN as u32, true);
    assert_eq!(m, 1);
    assert_eq!(win_down_after(m, b'E' as u32, true), 1);
    assert_eq!(win_down_after(m, b'L' as u32, true), 0); // Win+L goes to Secure Desktop
    assert_eq!(win_down_after(0, b'L' as u32, true), 0);
    let both = win_down_after(m, VK_RWIN as u32, true);
    assert_eq!(win_down_after(both, VK_LWIN as u32, false), 2);
}

#[test]
fn finds_desktop_index() {
    let ids = [[1u8; 16], [2; 16], [3; 16]].concat();
    assert_eq!(index_in(&ids, &[2; 16]), Some((1, 3)));
    assert_eq!(index_in(&ids, &[9; 16]), None);
}

#[test]
fn detects_remote_desktop_and_vm_windows_without_catching_dialogs_or_local_apps() {
    // Microsoft RDP (mstsc / msrdc): live session matches, connection dialog does not
    assert!(is_remote_desktop_window("TscShellContainerClass", "mstsc.exe"));
    assert!(is_remote_desktop_window("TscShellContainerClass", "msrdc.exe"));
    assert!(!is_remote_desktop_window("#32770", "mstsc.exe"));

    // Sunlogin and other remote desktop / VM clients (case-insensitive exe names)
    for (cls, exe) in [
        ("SunloginRemoteWnd", "SunloginClient.exe"),
        ("OrayWnd", "OrayRemote.exe"),
        ("ToDeskWnd", "ToDesk.exe"),
        ("AnyDeskWnd", "AnyDesk.exe"),
        ("FLUTTER_RUNNER_WIN32_WINDOW", "rustdesk.exe"),
        ("TV_CClientWindowClass", "TeamViewer.exe"),
        ("ParsecWnd", "parsecd.exe"),
        ("SDL_app", "Moonlight.exe"),
        ("VMUIFrame", "vmware.exe"),
        ("VMPlayerFrame", "vmplayer.exe"),
        ("QWidget", "VirtualBoxVM.exe"),
        ("HwndWrapper[vmconnect.exe]", "vmconnect.exe"),
        ("SDL_app", "qemu-system-x86_64.exe"),
    ] {
        assert!(is_remote_desktop_window(cls, exe), "expected match for {cls} / {exe}");
    }

    // Standard dialogs on remote clients and ordinary local apps stay local
    assert!(!is_remote_desktop_window("#32770", "SunloginClient.exe"));
    assert!(!is_remote_desktop_window("#32768", "ToDesk.exe"));
    assert!(!is_remote_desktop_window("Chrome_WidgetWin_1", "chrome.exe"));
    assert!(!is_remote_desktop_window("CabinetWClass", "explorer.exe"));
    assert!(!is_remote_desktop_window("QWidget", "obs64.exe"));
}

#[test]
fn emoji_and_win_q_fallbacks_respect_remaps_and_disables() {
    use super::{VK_OEM_1, VK_OEM_PERIOD};
    use super::hook_match::{matches_emoji_hook, matches_win_q_fallback};
    use crate::i18n::shortcuts::{self as sc, defaults, Action, Shortcut, MOD_CONTROL, MOD_SHIFT, MOD_WIN, NONE};
    let t = defaults();
    let dot = VK_OEM_PERIOD as u32;
    let semi = VK_OEM_1 as u32;

    // Defaults trigger when Explorer is down, defer to Explorer when up
    assert!(matches_emoji_hook(&t, MOD_WIN, dot, false));
    assert!(matches_emoji_hook(&t, MOD_WIN, semi, false));
    assert!(!matches_emoji_hook(&t, MOD_WIN, dot, true));
    assert!(!matches_emoji_hook(&t, MOD_WIN, semi, true));
    assert!(matches_win_q_fallback(&t, MOD_WIN, 0x51));

    // Remapping BarEmoji takes over even while Explorer runs, and stops Win+; fallback
    let mut custom = t;
    let alt_emoji = Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'E' as u32);
    custom[Action::BarEmoji as usize] = alt_emoji;
    assert!(matches_emoji_hook(&custom, MOD_CONTROL | MOD_SHIFT, b'E' as u32, true));
    assert!(!matches_emoji_hook(&custom, MOD_WIN, dot, false));
    assert!(!matches_emoji_hook(&custom, MOD_WIN, semi, false));

    // Disabling BarEmoji disables both Win+. and Win+;
    let mut off = t;
    off[Action::BarEmoji as usize] = NONE;
    assert!(!matches_emoji_hook(&off, MOD_WIN, dot, false));
    assert!(!matches_emoji_hook(&off, MOD_WIN, semi, false));

    // Binding another global action to Win+; suppresses the Win+; fallback
    let mut semi_taken = t;
    semi_taken[Action::BarClip as usize] = Shortcut::new(MOD_WIN, semi);
    assert!(matches_emoji_hook(&semi_taken, MOD_WIN, dot, false));
    assert!(!matches_emoji_hook(&semi_taken, MOD_WIN, semi, false));

    // Disabling SearchWinS or binding another global action to Win+Q suppresses the fallback
    let mut search_off = t;
    search_off[Action::SearchWinS as usize] = NONE;
    assert!(!matches_win_q_fallback(&search_off, MOD_WIN, 0x51));
    let mut q_taken = t;
    q_taken[Action::BarClip as usize] = Shortcut::new(sc::MOD_WIN, 0x51);
    assert!(!matches_win_q_fallback(&q_taken, MOD_WIN, 0x51));
}

#[test]
fn window_mgmt_hotkeys_follow_config_and_explorer_state() {
    use super::{VK_DOWN, VK_HOME, VK_LEFT, VK_RIGHT, VK_UP, WIN_ARROW, WIN_MIN};
    use super::hook_match::match_window_mgmt_hook;
    use crate::i18n::shortcuts::{defaults, Action, Shortcut, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, NONE};
    let t = defaults();
    let cases = [
        (Action::BarSnapLeft, MOD_WIN, VK_LEFT as u32, (WIN_ARROW, 0, 0)),
        (Action::BarSnapRight, MOD_WIN, VK_RIGHT as u32, (WIN_ARROW, 1, 0)),
        (Action::BarSnapUp, MOD_WIN, VK_UP as u32, (WIN_ARROW, 2, 0)),
        (Action::BarSnapDown, MOD_WIN, VK_DOWN as u32, (WIN_ARROW, 3, 0)),
        (Action::BarMoveLeftMonitor, MOD_WIN | MOD_SHIFT, VK_LEFT as u32, (WIN_ARROW, 0, 1)),
        (Action::BarMoveRightMonitor, MOD_WIN | MOD_SHIFT, VK_RIGHT as u32, (WIN_ARROW, 1, 1)),
        (Action::BarMinimizeAll, MOD_WIN, 0x4D, (WIN_MIN, 0, 0)),
        (Action::BarRestoreAll, MOD_WIN | MOD_SHIFT, 0x4D, (WIN_MIN, 1, 0)),
        (Action::BarMinimizeOthers, MOD_WIN, VK_HOME as u32, (WIN_MIN, 2, 0)),
    ];
    // All 9 defaults fire when Explorer is down and defer when Explorer is up
    for (act, mods, vk, expected) in cases {
        assert_eq!(match_window_mgmt_hook(&t, mods, vk, false), Some(expected), "{}", act.id());
        assert_eq!(match_window_mgmt_hook(&t, mods, vk, true), None, "{}", act.id());
    }
    // Ctrl+Win+Left/Right never match (preserved for Windows virtual desktops)
    assert_eq!(match_window_mgmt_hook(&t, MOD_WIN | MOD_CONTROL, VK_LEFT as u32, false), None);
    assert_eq!(match_window_mgmt_hook(&t, MOD_WIN | MOD_CONTROL, VK_RIGHT as u32, false), None);

    // Custom remap takes effect even when Explorer is up, and old default stops matching
    let mut custom = t;
    custom[Action::BarSnapLeft as usize] = Shortcut::new(MOD_ALT | MOD_WIN, 0x48); // Win+Alt+H
    assert_eq!(match_window_mgmt_hook(&custom, MOD_ALT | MOD_WIN, 0x48, true), Some((WIN_ARROW, 0, 0)));
    assert_eq!(match_window_mgmt_hook(&custom, MOD_WIN, VK_LEFT as u32, false), None);

    // NONE disables the shortcut even when Explorer is down
    let mut off = t;
    off[Action::BarMinimizeAll as usize] = NONE;
    assert_eq!(match_window_mgmt_hook(&off, MOD_WIN, 0x4D, false), None);
}

#[test]
fn shell_hotkeys_follow_config_including_terminal() {
    use super::hook_match::{ShellHook, match_shell_hook};
    use crate::i18n::shortcuts::{defaults, Action, Shortcut, MOD_ALT, MOD_CONTROL, MOD_WIN, NONE};
    let t = defaults();
    assert_eq!(match_shell_hook(&t, MOD_WIN, b'E' as u32), Some(ShellHook::Files));
    assert_eq!(match_shell_hook(&t, MOD_WIN, b'D' as u32), Some(ShellHook::Desktop));
    assert_eq!(match_shell_hook(&t, MOD_WIN, b'I' as u32), Some(ShellHook::Settings));
    assert_eq!(match_shell_hook(&t, MOD_WIN, b'T' as u32), Some(ShellHook::Terminal));
    assert_eq!(match_shell_hook(&t, MOD_WIN | MOD_ALT, b'T' as u32), None);
    assert_eq!(match_shell_hook(&t, MOD_CONTROL | MOD_ALT, b'T' as u32), None);

    let mut custom = t;
    custom[Action::ShellOpenTerminal as usize] = Shortcut::new(MOD_CONTROL | MOD_ALT, b'K' as u32);
    assert_eq!(match_shell_hook(&custom, MOD_CONTROL | MOD_ALT, b'K' as u32), Some(ShellHook::Terminal));
    assert_eq!(match_shell_hook(&custom, MOD_WIN, b'T' as u32), None);

    let mut off = t;
    off[Action::ShellOpenTerminal as usize] = NONE;
    assert_eq!(match_shell_hook(&off, MOD_WIN, b'T' as u32), None);

    use super::hook_match::owns_shell_hook;
    assert!(owns_shell_hook(ShellHook::Files, false, false)); // a remapped shortcut is still ours
    assert!(owns_shell_hook(ShellHook::Files, true, true)); // WinRust's file manager handles it
    assert!(!owns_shell_hook(ShellHook::Files, true, false)); // default Win+E goes to Windows / Arke
    assert!(owns_shell_hook(ShellHook::Desktop, true, false));
    assert!(owns_shell_hook(ShellHook::Terminal, true, false));
}

#[test]
fn show_desktop_shortcut_picks_primary_only_when_opted_in() {
    use super::hook_match::{ShellHook, match_shell_hook, owns_shell_hook};
    use crate::i18n::shortcuts::{defaults, Action, Shortcut, MOD_CONTROL, MOD_SHIFT, MOD_WIN, NONE};
    use winrust_common::desktop::{shortcut_action, toggle, toggle_primary};
    let all: fn() = toggle;
    let primary: fn() = toggle_primary;
    // default Win+D and a user's remap both reach the Desktop hook, which the bar owns
    let t = defaults();
    let mut remap = t;
    remap[Action::ShellShowDesktop as usize] = Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'M' as u32);
    for (table, cur, vk) in [(&t, MOD_WIN, b'D' as u32), (&remap, MOD_CONTROL | MOD_SHIFT, b'M' as u32)] {
        let hook = match_shell_hook(table, cur, vk);
        assert_eq!(hook, Some(ShellHook::Desktop));
        assert!(owns_shell_hook(hook.unwrap(), true, false));
    }
    assert_eq!(match_shell_hook(&remap, MOD_WIN, b'D' as u32), None); // remapped away: Win+D is not ours
    let mut off = t;
    off[Action::ShellShowDesktop as usize] = NONE;
    assert_eq!(match_shell_hook(&off, MOD_WIN, b'D' as u32), None);
    // the hook's worker dispatches through this selector: every monitor by default, the primary one when opted in
    assert!(std::ptr::fn_addr_eq(shortcut_action(false), all));
    assert!(std::ptr::fn_addr_eq(shortcut_action(true), primary));
    assert!(!std::ptr::fn_addr_eq(shortcut_action(false), primary));
    assert!(!std::ptr::fn_addr_eq(shortcut_action(true), all));
}

#[test]
fn lock_key_repeat_and_release_do_not_retrigger() {
    let num = AtomicBool::new(false);
    let caps = AtomicBool::new(false);
    assert!(lock_pressed(&num, true));
    assert!(!lock_pressed(&num, true));
    assert!(lock_pressed(&caps, true));
    assert!(!lock_pressed(&num, false));
    assert!(lock_pressed(&num, true));
}
