//! topbar flyouts: Start: the app list, groups, search scoring and pins.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

#[derive(Clone)]
pub(super) struct AppEntry {
    pub(super) name: String,
    pub(super) lower: String,
    pub(super) initials: String,
    pub(super) pinyin: Vec<(String, String)>, // (full pinyin, initials) per reading of a name with Han characters: 音乐 -> yinle/yl, yinyue/yy
    pub(super) path: Vec<u16>,
    pub(super) path_str: String,
    pub(super) is_store: bool,
    pub(super) is_group: bool,
    pub(super) loose: bool,
    pub(super) group: Option<String>, // the folder row it is listed under: its Start menu folder, or Windows Tools
}

/// Pinyin search keys of a name with Han characters: (full pinyin, initials) per reading of every polyphonic character.
/// Empty when the name has no Han characters at all, so other names keep matching by their own letters only.
fn pinyin_keys(name: &str) -> Vec<(String, String)> {
    use pinyin::ToPinyinMulti;
    const MAX: usize = 32; // readings multiply: a sane ceiling for names with many polyphonic characters
    let mut han = false;
    let mut keys: Vec<(String, String)> = vec![(String::new(), String::new())];
    for c in name.chars() {
        let parts: Vec<(String, String)> = if let Some(multi) = c.to_pinyin_multi() {
            han = true;
            let mut v: Vec<(String, String)> = Vec::new();
            for p in multi {
                let plain = p.plain();
                let full = plain.to_string();
                let first = plain.chars().next().map(String::from).unwrap_or_default();
                if !v.iter().any(|x| x.0 == full) {
                    v.push((full, first));
                }
            }
            v
        } else if c.is_ascii_alphanumeric() {
            let lower = c.to_ascii_lowercase().to_string();
            vec![(lower.clone(), lower)]
        } else {
            continue;
        };
        let mut next = Vec::with_capacity((keys.len() * parts.len()).min(MAX));
        'outer: for (full, ini) in &keys {
            for (f, i) in &parts {
                if next.len() >= MAX {
                    break 'outer;
                }
                next.push((format!("{full}{f}"), format!("{ini}{i}")));
            }
        }
        keys = next;
    }
    if han { keys } else { Vec::new() }
}

impl AppEntry {
    pub(super) fn new(name: String, path: Vec<u16>, loose: bool) -> Self {
        let lower = name.to_lowercase();
        let initials: String = lower.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
        let pinyin = pinyin_keys(&name);
        let path_str = wstr(&path);
        let is_store = path_str.starts_with("shell:");
        let is_group = path_str.starts_with(GROUP);
        let group = group_of(&path_str).map(str::to_string);
        Self { name, lower, initials, pinyin, path, path_str, is_store, is_group, loose, group }
    }
}

pub(super) static APPS: Mutex<Vec<AppEntry>> = Mutex::new(Vec::new()); // Start menu shortcuts + precomputed search keys
pub(super) static APPS_GEN: AtomicU64 = AtomicU64::new(0);
pub(super) static LAST_APPS_LOAD: AtomicU64 = AtomicU64::new(0);
pub(super) static APPS_LOADING: AtomicBool = AtomicBool::new(false);
pub(super) static START_HW: AtomicIsize = AtomicIsize::new(0); // current open Start HWND for background worker notifications

/// The names apps go by in the Start menu, once load_apps has read it: by exe path and by store app id (both lower case).
pub(crate) static APP_NAMES: Mutex<Option<(std::collections::HashMap<String, String>, std::collections::HashMap<String, String>)>> = Mutex::new(None);
/// Shortcuts already opened for APP_NAMES: (target exe, has arguments), by .lnk path.
pub(super) static LNK_SEEN: Mutex<Option<std::collections::HashMap<Vec<u16>, (String, bool)>>> = Mutex::new(None);

/// Start's banner: the mod store lives in the search card (rs-launcher), opened on its "mods" page (hotkey id 3).
pub(super) unsafe fn open_store() -> bool {
    let h = FindWindowW(wide("rs_launcher").as_ptr(), null());
    if h.is_null() {
        return false;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    AllowSetForegroundWindow(pid); // the card must take the keyboard
    PostMessageW(h, WM_HOTKEY, 3, 0);
    true
}

// The touch keyboard's own switch: the COM object Windows' tray button uses (an undocumented but long-stable class). Starting
// TabTip.exe again does nothing while it already runs, which is how it sits from boot on (#807).
#[windows::core::interface("37c994e7-432b-4834-a2f7-dce1f13b834b")]
unsafe trait ITipInvocation: windows::core::IUnknown {
    fn toggle(&self, wnd: *mut std::ffi::c_void) -> windows::core::HRESULT;
}

unsafe fn toggle_touch_keyboard() -> bool {
    use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance};
    let clsid = windows::core::GUID::from_u128(0x4ce576fa_83dc_4f88_951c_9d0782b4e376);
    CoCreateInstance::<_, ITipInvocation>(&clsid, None, CLSCTX_LOCAL_SERVER)
        .is_ok_and(|t| t.toggle(GetDesktopWindow()).is_ok())
}

/// The touch keyboard (TabTip), else the classic on-screen keyboard. Windows opens it by itself only for the Explorer shell.
pub fn touch_keyboard() {
    if unsafe { toggle_touch_keyboard() } {
        return;
    }
    let tip = std::env::var_os("CommonProgramFiles").map(|p| std::path::PathBuf::from(p).join(r"microsoft shared\ink\TabTip.exe"));
    let exe = tip.filter(|p| p.is_file()).unwrap_or_else(|| "osk.exe".into());
    let _ = std::process::Command::new(exe).spawn();
}

/// The app list starts under the store banner, or in its place (#352); in the macOS style under the favourites and
/// the list's caption.

mod catalog;
mod favorites;
mod filter;
mod layout;
mod loader;
mod pins_io;
#[cfg(test)]
mod start_tests;

pub use catalog::{apps_folder};
pub(super) use catalog::{Shown, group_of, grouped, replaced_by_wintools, shown_like_windows, windows_tools};
pub(super) use favorites::{FAV_H, FAV_N, FAV_ROW, fav_on, favorites, favorites_lead, favs_lead, pin_alive};
pub(super) use filter::{EnterHover, EnterTarget, arrow_row, clear_windows_recent, enter_choice, filtered, note_windows_recent, note_windows_recent_launch};
pub(super) use layout::{FOLDER_HALF_ICON, LINK_H, LINK_PAD, SIDE_W, Seg, app_rect, cap_h, fav_h, fav_y, foot, grid, has_exe_suffix, is_open_folder_child, link_go, links, links_on, list_y, pick_recent, row_h, rows_in, scroll_max, show_start_search, start_h, start_rows, start_step, start_top, start_w, store_on, win7_links};
pub use loader::{load_apps};
pub use pins_io::{start_pin, start_pinned, start_toggle};
pub(super) use pins_io::{find_loose_exes, loose_worker, on_files, pin_file, pinned_load, save_pins, score};
#[cfg(test)]
pub(super) use catalog::apps_folder_target;
