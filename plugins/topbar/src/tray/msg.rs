//! topbar: tray notification icon message handling (Shell_NotifyIcon).

use super::*;
use super::order::overflow_key;

fn hide_onedrive() -> bool {
    // topbar.cfg sits next to the exe (the launcher writes it); no file or no line = OneDrive hidden
    std::env::current_exe().ok().and_then(|e| std::fs::read_to_string(e.with_file_name("topbar.cfg")).ok()).is_none_or(|c| !c.contains("hide_onedrive=0"))
}

/// Tray icons the user chose to hide, from topbar-hide-tray-icons.txt (in %APPDATA%, like the other settings): one icon
/// per line, either the owner's exe name ("steam.exe") or the icon's GUID as 32 hex digits; "#" starts a comment.
/// Most apps register with a zero GUID, so those are matched by exe name only.
fn hidden_by_user(guid: &[u8; 16], exe: &str) -> bool {
    std::fs::read_to_string(appdata_file("topbar-hide-tray-icons.txt")).is_ok_and(|c| hidden_line(&c, guid, exe))
}

pub(super) fn hidden_line(content: &str, guid: &[u8; 16], exe: &str) -> bool {
    let hex: String = guid.iter().map(|b| format!("{b:02x}")).collect();
    content
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .any(|l| l.eq_ignore_ascii_case(exe) || (*guid != [0; 16] && l.eq_ignore_ascii_case(&hex)))
}

/// Explorer's volume, network and power icons ({7820AE73/74/75-23E3-4229-82C1-E41CB67D5B9C}): the bar draws those itself.
/// Its other icons (printer queue, Safely Remove Hardware, microphone in use) stay (#127).
pub(super) fn own_icon(guid: &[u8; 16]) -> bool {
    matches!(guid[0], 0x73..=0x75) && guid[1..] == [0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C]
}

/// WM_COPYDATA (dwData 1) from Shell_NotifyIcon: u32 magic, u32 NIM_*, then the platform-neutral NOTIFYICONDATA
/// (32-bit handles): hWnd@12 uID@16 uFlags@20 callback@24 hIcon@28 dwState@288 mask@292 version@808 guid@944.
pub(super) const TRAY_DATA: usize = 964;

/// The process that owns a window, 0 when it is gone.
pub(crate) unsafe fn window_pid(h: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    pid
}

/// A GUID icon belongs to the process that registered it, as in Explorer: another process may not re-bind it while the
/// owner is alive. Shell_NotifyIcon puts nid.hWnd in WM_COPYDATA wParam, which is 0 for GUID-only updates (H.NotifyIcon),
/// so ownership can only be checked when the message names a window. A GUID whose owner window is gone is free again.
pub(super) unsafe fn owns_guid(x: &TIcon, h: HWND) -> bool {
    if h.is_null() {
        return true; // GUID-only update: no window to check
    }
    let pid = window_pid(h);
    pid != 0 && (x.pid == pid || (!x.hwnd.is_null() && window_pid(x.hwnd) == 0))
}

/// Any process may send this (the bar lets WM_COPYDATA through UIPI), so a short payload is dropped here as well as by the
/// caller: with panic = "abort" one bad slice would end the bar (#423). Tells `(accepted, changed)`: what Shell_NotifyIcon
/// answers its caller, and whether what the bar draws changed (an icon added, removed or replaced, or its visibility), so
/// the caller repaints at once: apps flash their tray icon by toggling NIM_MODIFY, which a one-second tick cannot
/// show (#545). Accepted is false for a request the bar cannot carry out, above all NIM_MODIFY of an icon that was never
/// added: a tray library that first tries to modify and only then adds trusts Shell_NotifyIcon's answer and would
/// otherwise never add its icon.
pub(super) unsafe fn tray_msg(d: &[u8]) -> (bool, bool) {
    if d.len() < TRAY_DATA {
        return (false, false);
    }
    let u = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    let (op, flags, uid) = (u(4), u(20), u(16));
    let h = u(12) as i32 as isize as HWND;
    let guid: [u8; 16] = if flags & 0x20 != 0 { d[944..960].try_into().unwrap() } else { [0; 16] };
    if op == 0 && h.is_null() {
        return (false, false); // NIM_ADD without a callback window: a click would post to topbar's own message queue
    }
    let mut changed = false;
    let ok = TAPPS.with_borrow_mut(|t| {
        // A GUID icon is identified by its GUID alone: H.NotifyIcon (Wave Link) sends modify, set version and delete
        // with hWnd = 0 and uID = 0. Without a GUID, window and id identify the icon.
        let pos = if guid != [0; 16] {
            t.iter().position(|x| x.guid == guid)
        } else {
            t.iter().position(|x| x.hwnd == h && x.uid == uid && x.guid == guid)
        };
        if guid != [0; 16] && pos.is_some_and(|i| !owns_guid(&t[i], h)) {
            return false; // another process's GUID icon: refuse instead of pretending it worked
        }
        match (op, pos) {
            (2, Some(i)) => {
                DestroyIcon(t.remove(i).icon);
                changed = true;
                true
            }
            (2, None) => true, // deleting an icon that is not there: nothing to do, nothing to report
            (4, Some(i)) => {
                t[i].ver = u(808);
                true
            }
            (0 | 1, _) => {
                let i = match pos {
                    Some(i) => i,
                    None if op == 1 => return false, // modify of an icon we never saw: fail so the app adds it
                    None => {
                        let exe = exe_of(h);
                        let n = exe.rsplit('\\').next().unwrap_or("");
                        if (n == "explorer.exe" && own_icon(&guid)) || n == "topbar.exe" || (n == "onedrive.exe" && hide_onedrive()) {
                            return true; // the system's own icons are drawn by the bar itself; report success so they don't retry
                        }
                        if hidden_by_user(&guid, n) {
                            return true; // the user hid this icon (topbar-hide-tray-icons.txt, #1214)
                        }
                        // TaskbarCreated can change the window (#799). Intel Graphics Software also
                        // re-registers its single icon with a new uid on the same window.
                        let pid = window_pid(h);
                        if let Some(j) = t.iter().position(|x| {
                            let intel = n == "intelgraphicssoftware.exe" && x.hwnd == h && x.pid == pid;
                            pid != 0 && x.guid == guid && (x.uid == uid || intel) && window_pid(x.hwnd) == pid
                        }) {
                            j
                        } else {
                            let overflow_key = overflow_key(t, &exe, uid, guid, h);
                            t.push(TIcon { hwnd: h, uid, guid, pid, icon: null_mut(), cb: 0, ver: 0, hidden: false, standard_tip: false, tip: String::new(), key: n.to_string(), overflow_key });
                            changed = true;
                            t.len() - 1
                        }
                    }
                };
                let x = &mut t[i];
                if !h.is_null() {
                    // the owner recreated its window: NIM_ADD or NIM_MODIFY carries the new handle
                    x.hwnd = h;
                    x.uid = uid;
                }
                if flags & 1 != 0 {
                    x.cb = u(24);
                }
                if flags & 2 != 0 {
                    // hIcon = 0 is the off half of a blink, not a no-op (#622)
                    let raw = u(28) as i32 as isize as HICON;
                    let ic = if raw.is_null() { null_mut() } else { CopyIcon(raw) };
                    match tray_icon::icon_frame(!x.icon.is_null(), raw.is_null(), !ic.is_null()) {
                        tray_icon::IconFrame::Clear => {
                            DestroyIcon(x.icon);
                            x.icon = null_mut();
                            changed = true;
                        }
                        tray_icon::IconFrame::Show => {
                            if !x.icon.is_null() {
                                DestroyIcon(x.icon);
                            }
                            x.icon = ic;
                            changed = true;
                        }
                        tray_icon::IconFrame::Keep => {}
                    }
                }
                if op == 0 || flags & (4 | 0x80) != 0 {
                    x.standard_tip = flags & 0x80 != 0; // NIF_SHOWTIP survives icon-only updates
                }
                if flags & 4 != 0 {
                    let w: Vec<u16> = d[32..288].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
                    let tip = String::from_utf16_lossy(&w);
                    if x.tip != tip {
                        x.tip = tip;
                        changed = true;
                    }
                }
                if flags & 8 != 0 && u(292) & 1 != 0 {
                    let hidden = u(288) & 1 != 0; // NIS_HIDDEN
                    if x.hidden != hidden {
                        x.hidden = hidden;
                        changed = true;
                    }
                }
                true
            }
            _ => true,
        }
    });
    if changed || op == 4 { hover::refresh(); }
    (ok, changed)
}
