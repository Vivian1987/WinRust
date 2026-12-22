//! topbar: programs, shortcuts, package ids and their icons.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

const MAX_AUMID_RETRIES: u8 = 3;

thread_local! {
    pub(super) static EXE_CACHE: RefCell<HashMap<usize, (u32, String)>> = RefCell::new(HashMap::new()); // hwnd -> (pid, exe): refresh runs twice a second
    pub(super) static EXE_ICONS: RefCell<HashMap<String, HICON>> = RefCell::new(HashMap::new()); // crisp icons of running apps, by exe
    static AUMID_FAILS: RefCell<HashMap<(String, i32), u8>> = RefCell::new(HashMap::new()); // bounded retries for transient shell:AppsFolder failures, keyed by (aumid, px)
}


mod exe;
mod icons;
mod process;
mod win_icon;
mod msix;

pub(crate) use exe::{exe_of, exe_raw, collect, hidden_window_of, resolve_cmd, expand_env, lnk_path, read_link, lnk_target};
pub(crate) use icons::{lnk_icon_at, lnk_icon, msix_exe_icon, icon_px, labeled_icon_cap, item_icon, reload_icons};
pub(crate) use process::{end_app};
pub(crate) use win_icon::{is_app_frame, win_icon, store_frame_aumid, store_icon_at, proc_aumid};
pub(crate) use msix::{msix_family, fix_msix_pin, package_dir, pin_order_file, save_pin_order, pin_key, lnk_aumid, win_relaunch_icon, win_relaunch_name, relaunch_icon, win_aumid};
#[cfg(test)]
pub(crate) use exe::app_style;
#[cfg(test)]
use icons::{is_apps_folder};
#[cfg(test)]
use process::{may_sweep_descendants};
#[cfg(test)]
use win_icon::{cached_aumid_icon, cached_icon_with, own_app_id, store_aumid};

#[cfg(test)]
mod tests {
    use super::*;

    /// A web app installed from a browser runs in the browser's exe but names the app: its button must not take the
    /// browser's icon (#684).
    #[test]
    fn an_installed_web_app_is_an_app_of_its_own() {
        assert!(own_app_id("chrome._crx_abcdef", "chrome"));
        assert!(own_app_id("brave.profile2", "brave"), "a second profile of one browser");
        assert!(own_app_id("chrome._crx_abcdef", ""), "a process with no app id still runs an app");
    }

    /// A Store app's window id is its process's: nothing of its own to resolve.
    #[test]
    fn a_window_named_like_its_process_is_the_process() {
        assert!(!own_app_id("microsoft.windowscalculator_8wekyb3d8bbwe!app", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!own_app_id("", "chrome"), "a window with no id has nothing to tell");
    }

    #[test]
    fn is_apps_folder_matches_case_insensitively() {
        assert!(is_apps_folder(r"shell:AppsFolder\Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App"));
        assert!(is_apps_folder(r"SHELL:APPSFOLDER\app"));
        assert!(!is_apps_folder(r"C:\Windows\notepad.exe"));
        assert!(!is_apps_folder(r"shell:AppsFolder"));
        assert!(!is_apps_folder(r"C:\Users\日本語フォルダ\app.exe"));
    }

    #[test]
    fn store_aumid_falls_back_to_window_id() {
        assert_eq!(store_aumid("Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App", "fallback"), Some("Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App"));
        assert_eq!(store_aumid("", "microsoft.microsoftstickynotes_8wekyb3d8bbwe!app"), Some("microsoft.microsoftstickynotes_8wekyb3d8bbwe!app"));
        assert_eq!(store_aumid("", ""), None);
    }

    #[test]
    fn is_app_frame_requires_path_separator() {
        assert!(is_app_frame(r"c:\windows\system32\applicationframehost.exe"));
        assert!(!is_app_frame("applicationframehost.exe"));
        assert!(!is_app_frame(r"c:\apps\myapplicationframehost.exe"));
    }

    #[test]
    fn cached_aumid_icon_retries_up_to_limit_per_size_and_caches_non_null() {
        let key = "test:sticky-notes-icon";
        EXE_ICONS.with_borrow_mut(|m| { m.remove(key); });
        AUMID_FAILS.with_borrow_mut(|m| { m.remove(&(key.to_string(), 24)); });

        let mut calls = 0;
        let first = unsafe { cached_aumid_icon(key, 24, || { calls += 1; null_mut() }) };
        assert!(first.is_null());
        assert_eq!(calls, 1);

        let (mut a, mut b) = (1u8, 2u8);
        let fake: HICON = std::ptr::from_mut(&mut a).cast();
        let other: HICON = std::ptr::from_mut(&mut b).cast();
        let second = unsafe { cached_aumid_icon(key, 24, || { calls += 1; fake }) };
        assert_eq!(second, fake);
        assert_eq!(calls, 2, "a transient null must retry");

        let third = unsafe { cached_aumid_icon(key, 24, || { calls += 1; other }) };
        assert_eq!(third, fake);
        assert_eq!(calls, 2, "a loaded icon should be served from cache");

        EXE_ICONS.with_borrow_mut(|m| { m.remove(key); });
        AUMID_FAILS.with_borrow_mut(|m| { m.remove(&(key.to_string(), 24)); });

        let fail_key = "test:sticky-notes-fail-cap";
        EXE_ICONS.with_borrow_mut(|m| { m.remove(fail_key); });
        AUMID_FAILS.with_borrow_mut(|m| {
            m.remove(&(fail_key.to_string(), 24));
            m.remove(&(fail_key.to_string(), 36));
        });
        let mut fail_calls = 0;
        for _ in 0..(MAX_AUMID_RETRIES + 2) {
            assert!(unsafe { cached_aumid_icon(fail_key, 24, || { fail_calls += 1; null_mut() }) }.is_null());
        }
        assert_eq!(fail_calls, MAX_AUMID_RETRIES as usize, "persistent failures must stop retrying after the cap");
        let mut other_scale_calls = 0;
        assert!(unsafe { cached_aumid_icon(fail_key, 36, || { other_scale_calls += 1; null_mut() }) }.is_null());
        assert_eq!(other_scale_calls, 1, "failures at one icon size must not lock out another size");
        AUMID_FAILS.with_borrow_mut(|m| {
            m.remove(&(fail_key.to_string(), 24));
            m.remove(&(fail_key.to_string(), 36));
        });
    }

    #[test]
    fn shell_and_file_manager_roots_skip_descendant_sweep() {
        assert!(!may_sweep_descendants(r"c:\windows\explorer.exe", false));
        assert!(!may_sweep_descendants(r"c:\program files\winrust\rust-explorer.exe", false));
        assert!(!may_sweep_descendants(r"c:\custom\shell.exe", true));
        assert!(may_sweep_descendants(r"c:\program files\google\chrome\application\chrome.exe", false));
        assert!(may_sweep_descendants(r"c:\windows\system32\notepad.exe", false));
        assert!(may_sweep_descendants(r"c:\users\dev\appdata\local\programs\microsoft vs code\code.exe", false));
    }

    #[test]
    fn exe_icon_cache_releases_borrow_across_reentrant_load() {
        let cache = RefCell::new(HashMap::<String, usize>::new());
        let destroyed = RefCell::new(Vec::<usize>::new());
        let got = cached_icon_with(
            &cache,
            "a.exe",
            || {
                let inner_other = cached_icon_with(&cache, "b.exe", || 20, |v| v == 0, |v| destroyed.borrow_mut().push(v));
                assert_eq!(inner_other, 20);
                let inner_same = cached_icon_with(&cache, "a.exe", || 10, |v| v == 0, |v| destroyed.borrow_mut().push(v));
                assert_eq!(inner_same, 10);
                11
            },
            |v| v == 0,
            |v| destroyed.borrow_mut().push(v),
        );
        assert_eq!(got, 10);
        assert_eq!(*destroyed.borrow(), vec![11]);
        assert_eq!(cache.borrow().get("a.exe").copied(), Some(10));
        assert_eq!(cache.borrow().get("b.exe").copied(), Some(20));
    }
}
