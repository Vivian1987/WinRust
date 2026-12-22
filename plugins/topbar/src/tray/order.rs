//! topbar: tray icon clicks, bar vs overflow ordering, and persisted overflow order.

use super::*;
use super::proc::LAST_CLICK;

thread_local! {
    pub(super) static OVER_ORDER: RefCell<OverflowOrder> = RefCell::new(OverflowOrder::read(appdata_file("topbar-overflow-order.txt")));
}


pub(super) unsafe fn post_icon(hwnd: HWND, uid: u32, cb: u32, ver: u32, ev: u32) {
    if ver >= 4 {
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        PostMessageW(hwnd, cb, ((pt.x as u32 & 0xffff) | (pt.y as u32) << 16) as usize, (ev | (uid & 0xffff) << 16) as isize);
    } else {
        PostMessageW(hwnd, cb, uid as usize, ev as isize);
    }
}

/// Posts the same messages explorer would for a click on the icon; the app shows its own window or menu.
pub(crate) unsafe fn tray_click(t: (HWND, u32, u32, u32), left: bool) {
    let (hwnd, uid, cb, ver) = t;
    if cb == 0 || hwnd.is_null() {
        return;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    AllowSetForegroundWindow(pid); // so the app can bring its popup menu to the front
    let post = |ev| post_icon(hwnd, uid, cb, ver, ev);
    // what Explorer sends: the raw button messages always, plus NIN_SELECT / WM_CONTEXTMENU from version 3 on
    // (Explorer sends these for version 3 icons too, and icons that only show their menu on WM_CONTEXTMENU missed
    // the right click when it was sent only for version 4). Many apps open only on the button-up or the double click
    // (Steam), so NIN_SELECT alone left them dead (#115).
    let now = windows_sys::Win32::System::SystemInformation::GetTickCount();
    let prev = if left { LAST_CLICK.replace((hwnd as usize, uid, now)) } else { (0, 0, 0) };
    let double = left && (prev.0, prev.1) == (hwnd as usize, uid) && now.wrapping_sub(prev.2) <= GetDoubleClickTime();
    if double {
        LAST_CLICK.set((0, 0, 0)); // a third click starts a new pair
    }
    match (left, ver >= 3) {
        (true, v3) => {
            [WM_LBUTTONDOWN, WM_LBUTTONUP].into_iter().for_each(post);
            if v3 { post(0x400); } // NIN_SELECT
            if double { post(WM_LBUTTONDBLCLK); }
        }
        (false, v3) => {
            [WM_RBUTTONDOWN, WM_RBUTTONUP].into_iter().for_each(post);
            if v3 { post(WM_CONTEXTMENU); }
        }
    }
}

/// Indices into TAPPS of the icons kept on the bar; the rest live in the chevron flyout ("every icon" keeps none there).
pub(crate) fn bar_idx() -> Vec<usize> {
    let shown = SHOWN.with_borrow(|s| s.clone());
    let all = show_all_icons();
    TAPPS.with_borrow(|t| {
        let mut v: Vec<usize> = t.iter().enumerate().filter(|(_, x)| !x.hidden && (all || shown.as_ref().is_some_and(|s| s.contains(&x.key)))).map(|(i, _)| i).collect();
        // the saved list is also the order (#821); icons not in it keep the order they registered in, after the others
        v.sort_by_key(|&i| shown.as_ref().and_then(|s| s.iter().position(|k| *k == t[i].key)).unwrap_or(usize::MAX));
        v
    })
}

/// Puts `key` where `target` is: before it when moving left, after it when moving right.
pub(super) fn move_key(list: &mut Vec<String>, key: &str, target: &str) {
    let find = |l: &[String], k: &str| l.iter().position(|x| x == k);
    let (Some(from), Some(to)) = (find(list, key), find(list, target)) else { return };
    let k = list.remove(from);
    list.insert(to, k);
}

pub(super) fn move_registered(cur: &mut Vec<String>, keys: impl IntoIterator<Item = String>, key: &str, target: &str) {
    for k in keys {
        if !cur.contains(&k) { cur.push(k); }
    }
    move_key(cur, key, target);
}

/// A tray icon dragged onto another one on the bar.
pub(crate) fn drag_shown(key: &str, target: &str) {
    let mut cur = SHOWN.with_borrow(|s| s.clone()).unwrap_or_default();
    // "show every icon": what is on the bar need not be in the list yet
    let keys: Vec<String> = TAPPS.with_borrow(|t| bar_idx().into_iter().map(|i| t[i].key.clone()).collect());
    move_registered(&mut cur, keys, key, target);
    let _ = std::fs::write(appdata_file("topbar-tray.txt"), cur.join("\n"));
    SHOWN.set(Some(cur));
}

/// Windows 11 keeps a "show on the taskbar" choice per icon (Settings, Personalization, Taskbar, other system tray icons):
/// the bar starts from it until the user makes choices of their own here. Exe names, lowercase, as `TIcon::key`.
/// Windows 10 has only the global "Always show all icons", which `style::tray_all` follows.
pub(crate) fn windows_promoted() -> Option<Vec<String>> {
    if !winrust_common::win11() {
        return None;
    }
    use winrust_common::reg;
    const KEY: &str = r"HKCU\Control Panel\NotifyIconSettings";
    let shown: Vec<String> = reg::subkeys(KEY)
        .into_iter()
        .map(|id| format!(r"{KEY}\{id}"))
        .filter(|k| reg::get_dword(k, "IsPromoted") == Some(1))
        .filter_map(|k| reg::get_text(&k, "ExecutablePath"))
        .filter_map(|p| p.rsplit('\\').next().map(str::to_lowercase))
        .collect();
    (!shown.is_empty()).then_some(shown)
}
/// True when the chevron has something to show: at least one tray icon lives only in its flyout.
pub(crate) fn chevron_shown() -> bool {
    !over_idx().is_empty()
}

/// Bar slots of the tray: the icons kept on the bar, plus the chevron when it is shown.
pub(crate) fn tray_count() -> usize {
    bar_idx().len() + usize::from(chevron_shown())
}

/// Bar slot of tray icon `k` (0-based among the icons kept on the bar): the chevron takes slot 0 when it is shown.
pub(crate) fn tray_slot(k: usize, chevron: bool) -> usize {
    k + usize::from(chevron)
}

// Overflow fixtures need an overflow even on machines configured to show every icon.
#[cfg(test)]
thread_local! {
    pub(crate) static TEST_SHOW_ALL: Cell<Option<bool>> = const { Cell::new(None) };
}

pub(super) fn show_all_icons() -> bool {
    #[cfg(test)]
    if let Some(all) = TEST_SHOW_ALL.get() { return all; }
    i18n::style::tray_all()
}

pub(super) struct OverflowOrder { pub(super) file: PathBuf, pub(super) keys: Vec<String> }

impl OverflowOrder {
    pub(super) fn read(file: PathBuf) -> Self {
        let keys = std::fs::read_to_string(&file).unwrap_or_default().lines().map(str::to_owned).collect();
        Self { file, keys }
    }
}

/// No restart-stable identity exists for identical non-GUID instances. Keep those distinct only for this run.
pub(super) fn overflow_key(icons: &mut [TIcon], exe: &str, uid: u32, guid: [u8; 16], hwnd: HWND) -> String {
    if guid != [0; 16] { return format!("{:032x}", u128::from_be_bytes(guid)); }
    if exe.is_empty() { return format!("\0{uid}:{:x}", hwnd as usize); }
    let base = if exe.rsplit('\\').next() == Some("intelgraphicssoftware.exe") { exe.to_owned() } else { format!("{uid}:{exe}") };
    let instance = |h: HWND| format!("{base}\0{:x}", h as usize);
    let mut ambiguous = false;
    for t in icons {
        if t.overflow_key.split('\0').next() == Some(base.as_str()) {
            ambiguous = true;
            if t.overflow_key == base {
                t.overflow_key = instance(t.hwnd);
                OVER_ORDER.with_borrow_mut(|order| {
                    if let Some(old) = order.keys.iter_mut().find(|k| **k == base) { old.clone_from(&t.overflow_key); }
                });
            }
        }
    }
    if ambiguous { return instance(hwnd); }
    // All previous instances may have exited between drags. Claim their first position, discard stale handles.
    OVER_ORDER.with_borrow_mut(|order| {
        let mut first = true;
        order.keys.retain_mut(|k| {
            if k.split('\0').next() != Some(base.as_str()) { return true; }
            k.truncate(base.len());
            std::mem::replace(&mut first, false)
        });
    });
    base
}

pub(crate) fn drag_overflow(keys: impl IntoIterator<Item = String>, key: &str, target: &str) {
    // Keep places for absent apps. HWND-qualified keys can order indistinguishable instances now, never across restarts.
    let keys: Vec<_> = keys.into_iter().collect();
    OVER_ORDER.with_borrow_mut(|order| {
        let mut seen = std::collections::HashSet::new();
        order.keys.retain_mut(|k| {
            if let Some((base, _)) = k.split_once('\0') {
                if !keys.contains(k) {
                    if base.is_empty() || keys.iter().any(|live| live.split_once('\0').is_some_and(|(b, _)| b == base)) { return false; }
                    k.truncate(base.len()); // last instance disappeared: keep its durable place
                }
            }
            seen.insert(k.clone())
        });
        move_registered(&mut order.keys, keys, key, target);
        let mut saved = Vec::new();
        for k in &order.keys {
            let base = k.split('\0').next().unwrap_or_default();
            if !base.is_empty() && !saved.contains(&base) { saved.push(base); }
        }
        let _ = std::fs::write(&order.file, saved.join("\n"));
    });
}

/// Indices into TAPPS of the icons only the flyout shows (everything not kept on the bar).
pub(crate) fn over_idx() -> Vec<usize> {
    let bar = bar_idx();
    TAPPS.with_borrow(|t| {
        let mut cells: Vec<_> = (0..t.len()).filter(|i| !t[*i].hidden && !bar.contains(i)).collect();
        OVER_ORDER.with_borrow(|order| {
            if !order.keys.is_empty() {
                cells.sort_by_key(|&i| order.keys.iter().position(|k| *k == t[i].overflow_key).unwrap_or(usize::MAX));
            }
        });
        cells
    })
}

/// Adds `key` to the shown list, or removes it when it is already there.
pub(super) fn flip_shown(cur: &mut Vec<String>, key: &str) {
    match cur.iter().position(|k| k == key) {
        Some(p) => drop(cur.remove(p)),
        None => cur.push(key.to_string()),
    }
}

/// Back to the icons a fresh install keeps on the bar.
pub(crate) fn reset_shown() {
    let _ = std::fs::remove_file(appdata_file("topbar-tray.txt"));
    SHOWN.set(windows_promoted());
    OVER_ORDER.with_borrow_mut(|order| { let _ = std::fs::remove_file(&order.file); order.keys.clear(); });
}

pub(crate) fn toggle_shown(key: &str) {
    let mut cur = SHOWN.with_borrow(|s| s.clone()).unwrap_or_else(|| TAPPS.with_borrow(|t| bar_idx().into_iter().map(|i| t[i].key.clone()).collect()));
    flip_shown(&mut cur, key);
    let _ = std::fs::write(appdata_file("topbar-tray.txt"), cur.join("\n"));
    SHOWN.set(Some(cur));
}

