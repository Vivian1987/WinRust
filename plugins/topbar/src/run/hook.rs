//! Low-level keyboard hook (`WH_KEYBOARD_LL`): lock keys, volume/touchpad, remote desktop, Alt+Tab, and lone Win key.

use super::*;
use super::desktops::lock_pressed;
use super::hook_match::touchpad_search_tap;
use super::hook_shortcuts::handle_shortcuts;
use super::synth::{note_suppress, queue_mask, queue_release, remote_win, should_probe_win, stuck_win, win_down_after};

/// Win key on its own opens our Start. Runs on its own thread so a busy bar can never stall the system keyboard.
pub(crate) unsafe extern "system" fn kb_hook(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n >= 0 {
        let k = &*(l as *const KBDLLHOOKSTRUCT);
        let down0 = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
        // the settings window waits for the new screenshot hotkey
        if down0 && settings::record_key(k.vkCode) {
            WIN_ALONE.store(false, Relaxed); // Win+something: letting Win go must not open Start
            return 1;
        }
        // Auto-repeat must not flash a second state. The two locks are independent.
        if matches!(k.vkCode as u16, VK_CAPITAL | VK_NUMLOCK) {
            static CAPS: AtomicBool = AtomicBool::new(false);
            static NUM: AtomicBool = AtomicBool::new(false);
            let held = if k.vkCode == VK_NUMLOCK as u32 { &NUM } else { &CAPS };
            if lock_pressed(held, down0) { island::keys(k.vkCode as usize); }
        } else if down0 && [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE].iter().any(|&vk| k.vkCode == vk as u32) {
            island::keys(0);
        }
        // without explorer nobody handles the volume keys, and Surface's power + volume-up arrives as an injected Win+PrtSc
        // (the injected events are skipped below, so these two are taken before that check)
        if !EXPLORER_UP.load(Relaxed) {
            let vol = [(VK_VOLUME_UP, 0), (VK_VOLUME_DOWN, 1), (VK_VOLUME_MUTE, 2)].into_iter().find(|&(vk, _)| k.vkCode == vk as u32);
            if let Some((_, v)) = vol {
                if down0 {
                    crate::popups::request_vol_osd();
                    PostMessageW(BAR.load(Relaxed) as HWND, VOLKEY, v, 0);
                }
                return 1;
            }
            if k.vkCode == VK_SNAPSHOT as u32 && k.flags & LLKHF_INJECTED != 0 && !crate::snip::external_capture_running() {
                if down0 {
                    let alt = GetAsyncKeyState(VK_MENU as i32) < 0;
                    PostMessageW(BAR.load(Relaxed) as HWND, SNIP, if alt { 3 } else { 1 }, 0);
                }
                return 1;
            }
        }
        // A three-finger touchpad tap set to "Search" (the default) is injected by Windows as Win+Ctrl+Shift+F22. Our hook skips
        // injected keys below, so it opened Windows' own search and shell flyout over the bar. With rust-search running, the tap
        // opens our search card as Win+S does; the F22 is swallowed and an E8 stands in for it, so Win's release opens no Start.
        if k.vkCode == VK_F22 as u32 && k.flags & LLKHF_INJECTED != 0 {
            let held = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
            if touchpad_search_tap(held(VK_LWIN) || held(VK_RWIN), held(VK_CONTROL), held(VK_SHIFT), held(VK_MENU)) {
                let h = FindWindowW(wide("rs_launcher").as_ptr(), null());
                if !h.is_null() {
                    if down0 {
                        queue_mask(0);
                        let mut pid = 0;
                        GetWindowThreadProcessId(h, &mut pid);
                        AllowSetForegroundWindow(pid);
                        PostMessageW(h, WM_HOTKEY, 1, 0); // id 1: search mode, like Win+S
                    }
                    return 1;
                }
            }
        }
        // Ignore our own SendInput capability probe so it never clears WIN_ALONE.
        if k.vkCode == 0xE8 && k.dwExtraInfo == PROBE_TAG {
            return CallNextHookEx(null_mut(), n, w, l);
        }
        // 0xE8 means "Win was used"
        if k.vkCode == 0xE8 && down0 {
            WIN_ALONE.store(false, Relaxed);
        }
        let prev_win = WIN_DOWN.load(Relaxed);
        let next_win = win_down_after(prev_win, k.vkCode, down0);
        if next_win != prev_win {
            WIN_DOWN.store(next_win, Relaxed);
            if k.vkCode == b'L' as u32 && down0 {
                WIN_ALONE.store(false, Relaxed); // Win+L release goes to the Secure Desktop
            }
        } else if !matches!(k.vkCode as u16, VK_LWIN | VK_RWIN) && down0 && k.flags & LLKHF_INJECTED == 0 {
            // a lost release leaves Win held: typing G then opened the Game Bar (#308). Win+V's panel steals the keyboard
            // while Win is mid-release and can leave it held the same way: swallow the key that catches the stuck state, so
            // it is not read as a Win+shortcut (typing e opened Explorer, Win+E) while the release lands.
            let sys = (GetAsyncKeyState(VK_LWIN as i32) < 0) as u8 | ((GetAsyncKeyState(VK_RWIN as i32) < 0) as u8) << 1;
            let stuck = stuck_win(next_win, sys);
            if stuck != 0 {
                for (bit, vk) in [(1, VK_LWIN), (2, VK_RWIN)] {
                    if stuck & bit != 0 {
                        queue_release(vk, true);
                    }
                }
                return 1;
            }
        }
        if k.flags & LLKHF_INJECTED == 0 {
            if !down0 && WIN_HELD.load(Relaxed) == k.vkCode {
                WIN_HELD.store(0, Relaxed); // also when Win was let go first
            }
            // the release of a key swallowed at key-down (SendInput blocked) is swallowed too
            if !down0 {
                if k.vkCode == b'L' as u32 && SWALLOWED_L.swap(false, Relaxed) {
                    return 1;
                }
                let swallowed_key = SWALLOWED_KEYS.with_borrow_mut(|keys| {
                    keys.iter().position(|&vk| vk == k.vkCode).map(|i| keys.swap_remove(i)).is_some()
                });
                if swallowed_key {
                    return 1;
                }
            }
            // Let remote desktop / VM clients handle Win, Win+<key>, and Alt+Tab themselves (#771). A lone Win the client does
            // not take opens our Start instead of Windows' own.
            if REMOTE_FG.load(Relaxed) && !SWITCHING.load(Relaxed) {
                let r = CallNextHookEx(null_mut(), n, w, l);
                let win = matches!(k.vkCode as u16, VK_LWIN | VK_RWIN);
                let (alone, start) = remote_win(r != 0, win, down0, next_win == prev_win, WIN_ALONE.load(Relaxed));
                WIN_ALONE.store(alone, Relaxed);
                if start && queue_release(k.vkCode as u16, true) {
                    note_suppress(true);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
                    return 1;
                }
                return r;
            }
            // The clipboard panel is WS_EX_NOACTIVATE: it never owns the focus, so its navigation keys
            // must be routed here instead of arriving as WM_KEYDOWN. Eat them so the window behind it
            // (Start's search box, an input field) does not act on the same press.
            if down0
                && crate::hist::is_open()
                && GetAsyncKeyState(VK_LWIN as i32) >= 0
                && GetAsyncKeyState(VK_RWIN as i32) >= 0
                && GetAsyncKeyState(VK_CONTROL as i32) >= 0
                && GetAsyncKeyState(VK_MENU as i32) >= 0
                && matches!(k.vkCode as u16, VK_UP | VK_DOWN | VK_RETURN | VK_DELETE | VK_ESCAPE)
            {
                crate::hist::forward_key(k.vkCode as u16);
                return 1;
            }
            if handle_shortcuts(k, down0) {
                return 1;
            }
            let down = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
            let bar = BAR.load(Relaxed) as HWND;
            // Alt+Tab: our own switcher. Without explorer Windows only flips to the next window blindly, and a fullscreen
            // game often takes the focus straight back.
            if k.vkCode == VK_TAB as u32 && k.flags & LLKHF_ALTDOWN != 0 && GetAsyncKeyState(VK_CONTROL as i32) >= 0 {
                if down {
                    SWITCHING.store(true, Relaxed);
                    PostMessageW(bar, ALT_TAB, (GetAsyncKeyState(VK_SHIFT as i32) < 0) as usize, 0);
                }
                return 1;
            }
            if SWITCHING.load(Relaxed) {
                if k.vkCode == VK_ESCAPE as u32 && down {
                    SWITCHING.store(false, Relaxed);
                    PostMessageW(bar, ALT_UP, 1, 0);
                    return 1;
                }
                // the switcher owns these keys while open (they must not reach the app behind it, #92)
                if matches!(k.vkCode as u16, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_DELETE | VK_RETURN) {
                    if down {
                        match k.vkCode as u16 {
                            VK_LEFT | VK_UP => { PostMessageW(bar, ALT_TAB, 1, 0); }
                            VK_RIGHT | VK_DOWN => { PostMessageW(bar, ALT_TAB, 0, 0); }
                            VK_DELETE => { PostMessageW(bar, ALT_UP, 2, 0); }
                            _ => {
                                // Enter: switch now; the Alt release afterwards must not open the menu bar
                                SWITCHING.store(false, Relaxed);
                                PostMessageW(bar, ALT_UP, 0, 0);
                                queue_mask(0);
                            }
                        }
                    }
                    return 1;
                }
                if matches!(k.vkCode as u16, VK_LMENU | VK_RMENU | VK_MENU) && !down {
                    SWITCHING.store(false, Relaxed);
                    // Swallow the real Alt release and send [0xE8, Alt-up] atomically off-hook so the real Alt-up
                    // cannot outrun the mask and open the target app's menu bar.
                    let queued = queue_release(k.vkCode as u16, k.vkCode as u16 == VK_RMENU);
                    PostMessageW(bar, ALT_UP, 0, 0);
                    if queued {
                        return 1;
                    }
                }
            }
            if k.vkCode == VK_LWIN as u32 || k.vkCode == VK_RWIN as u32 {
                let win_bit = if k.vkCode == VK_LWIN as u32 { 1 } else { 2 };
                if down {
                    let already_down = prev_win & win_bit != 0;
                    if !already_down {
                        // Clear any stale bit left behind by Win+L switching straight to the Secure Desktop.
                        SWALLOWED_WIN.fetch_and(!win_bit, Relaxed);
                        WIN_ALONE.store(true, Relaxed);
                    }
                    if SWALLOWED_WIN.load(Relaxed) & win_bit != 0 {
                        return 1;
                    }
                    // a protected game blocks SendInput: then no 0xE8 can keep the stock Start shut, so Win is swallowed
                    if should_probe_win(FULLSCREEN.load(Relaxed), SENDINPUT_BLOCKED.load(Relaxed), already_down) {
                        if SENDINPUT_BLOCKED.load(Relaxed) {
                            SWALLOWED_WIN.fetch_or(win_bit, Relaxed);
                            return 1;
                        }
                        queue_mask(PROBE_TAG);
                    }
                } else if SWALLOWED_WIN.fetch_and(!win_bit, Relaxed) & win_bit != 0 {
                    if WIN_ALONE.swap(false, Relaxed) {
                        note_suppress(false);
                        PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
                    }
                    CHORD_NEEDS_E8.store(false, Relaxed);
                    return 1;
                } else if WIN_ALONE.swap(false, Relaxed) {
                    // A lone Win *release* is what opens Windows' own Start. An E8 sent from here used to be queued behind
                    // the release already being dispatched, so the shell sometimes saw no other key in time and opened its
                    // Start on top of ours. Swallow the real release and hand the shell an E8 and then a synthetic Win-up:
                    // it sees a key between down and up (so no Start), and the synthetic up still clears the Win key for
                    // everything else (our own hook skips it: injected). A Win+key chord never reaches here: the key down
                    // clears WIN_ALONE before the release.
                    let queued = queue_release(k.vkCode as u16, true);
                    if queued {
                        note_suppress(true);
                        PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
                        return 1; // otherwise (UIPI/blocked, queue full, or worker unavailable) let the real release through without double Start
                    }
                    note_suppress(false);
                } else if CHORD_NEEDS_E8.swap(false, Relaxed) {
                    // If a chord's 0xE8 failed while a protected game had focus, try masked_release now that focus may have moved.
                    if queue_release(k.vkCode as u16, true) {
                        return 1;
                    }
                    note_suppress(false);
                }
            } else if down {
                WIN_ALONE.store(false, Relaxed); // Win+something else: a shortcut, not a Start press
                if SWALLOWED_WIN.load(Relaxed) != 0 && !sc::is_modifier_vk(k.vkCode) {
                    SWALLOWED_KEYS.with_borrow_mut(|keys| {
                        if !keys.contains(&k.vkCode) {
                            keys.push(k.vkCode);
                        }
                    });
                    return 1; // prevent unhandled Win+key (e.g. Win+Tab, Win+G) from leaking a bare key into the game
                }
            }
        }
    }
    CallNextHookEx(null_mut(), n, w, l)
}
