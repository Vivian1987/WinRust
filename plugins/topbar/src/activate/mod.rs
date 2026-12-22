//! topbar: bringing a window to the front, opening and closing apps.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

// windows topbar itself minimized while maximized: they must come back maximized even if the placement flags lost it (#268)

mod focus;
mod launch;

pub(crate) use focus::{force_fg, TogglePress, note_minimize, bring, bring_fast, restore_card, bring_group, click_group, key_input, tap_e8, masked_release};
pub(crate) use launch::{close_window, shift_click, launch_instance, open, activate_request, activate_here};
#[cfg(test)]
use launch::{instance_click, direct_app, packaged};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_toggle_pairs_button_downs_not_releases() {
        let press = |slot, down| TogglePress::at((1, slot), down, 500);
        assert!(!press(1, 0).repeats(11));    // released at 20
        assert!(press(1, 80).repeats(11));    // even if held until 650
        assert!(!press(1, 700).repeats(11));  // released at 1_180
        assert!(!press(1, 1_400).repeats(11)); // released at 1_420: the downs were 700 ms apart
        assert!(press(1, 1_460).repeats(11));
        assert!(press(1, 1_520).repeats(11)); // third click of the burst
        assert!(!press(2, 1_550).repeats(22));
        assert!(!press(1, 1_580).repeats(11));
        assert!(!press(1, 1_590).repeats(33)); // same slot, different window
        let _shift_or_drag = press(1, 1_600);   // no window toggle was dispatched
        assert!(!press(1, 1_610).repeats(33));
        assert!(!TogglePress::at((2, 1), 1_620, 500).repeats(33)); // another monitor's bar
    }

    #[test]
    fn only_packaged_ids_go_to_the_activation_manager() {
        assert!(packaged("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"));
        assert!(!packaged("Microsoft.Windows.RemoteDesktop"));
    }

    #[test]
    fn the_helper_gets_the_app_id_after_its_flag() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(activate_request(&args(&["topbar.exe", "--activate", "Pkg_8wekyb3d8bbwe!App"])), Some("Pkg_8wekyb3d8bbwe!App"));
        assert_eq!(activate_request(&args(&["topbar.exe", "--activate"])), None);
        assert_eq!(activate_request(&args(&["topbar.exe", "--activate", " "])), None);
        assert_eq!(activate_request(&args(&["topbar.exe"])), None);
        assert_eq!(activate_request(&args(&["topbar.exe", "--preview", "menu"])), None);
    }

    use windows_sys::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON, MK_MBUTTON, MK_SHIFT};

    #[test]
    fn only_a_plain_shift_left_click_requests_an_instance() {
        let keys = MK_LBUTTON | MK_SHIFT;
        assert!(instance_click(WM_LBUTTONDOWN, keys, false));
        for other in [MK_LBUTTON, MK_LBUTTON | MK_CONTROL, keys | MK_CONTROL, keys | MK_MBUTTON] {
            assert!(!instance_click(WM_LBUTTONDOWN, other, false));
        }
        assert!(!instance_click(WM_LBUTTONDOWN, keys, true));
        assert!(!instance_click(WM_MBUTTONDOWN, MK_MBUTTON | MK_SHIFT, false));
        assert!(!instance_click(WM_RBUTTONDOWN, keys, false));
    }

    #[test]
    fn shift_click_does_not_run_the_shell_or_a_store_host_directly() {
        assert!(direct_app(r"C:\Program Files\App\App.EXE"));
        for path in ["", "Folder.lnk", "notes.txt", "ApplicationFrameHost.exe", r"C:\Windows\Explorer.exe", r"C:\Program Files\WindowsApps\Package\app.exe"] {
            assert!(!direct_app(path), "{path}");
        }
    }
}
