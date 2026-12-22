//! The desktop icons of Windows' Personalization -> Themes -> "Desktop icon settings" dialog: shown or hidden per
//! namespace item through `HKCU\...\Explorer\HideDesktopIcons\NewStartPanel`. The dialog writes `1` for hidden and
//! `0` for shown; a value that is absent means shown. WinRust's desktop and settings follow the same values.

/// The key as `winrust_common::reg` wants it (root first).
pub const REG_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel";
/// The same key without the root, for a read or write through an already-known `HKEY_CURRENT_USER`.
pub const SETTINGS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel";

pub const THIS_PC: &str = "{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
pub const RECYCLE_BIN: &str = "{645FF040-5081-101B-9F08-00AA002F954E}";
/// "用户的文件": the user's home folder as the dialog's checkbox knows it.
pub const USERS_FILES: &str = "{59031A47-3F72-44A7-89C5-5595FE6B30EE}";
/// Windows 11's desktop Control Panel icon (the old `{21EC2020-…}` is gone from modern systems).
pub const CONTROL_PANEL: &str = "{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}";
/// The desktop Network icon on Windows 8 and newer.
pub const NETWORK: &str = "{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";

/// Pure rule of the key: only a `1` hides; nothing (or `0`) shows the icon.
pub fn value_hides(v: Option<u32>) -> bool { v == Some(1) }

/// Whether Windows shows this desktop icon.
pub fn hidden(clsid: &str) -> bool { value_hides(crate::reg::get_dword(REG_KEY, clsid)) }

/// Shows or hides the icon the way the dialog does: an explicit `0` for shown, `1` for hidden.
pub fn set_shown(clsid: &str, shown: bool) -> bool { crate::reg::set_dword(REG_KEY, clsid, u32::from(!shown)) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_hides_and_the_icon_set_is_distinct() {
        assert!(!value_hides(None));
        assert!(!value_hides(Some(0)));
        assert!(value_hides(Some(1)));
        assert!(!value_hides(Some(2)));
        let names = [THIS_PC, RECYCLE_BIN, USERS_FILES, CONTROL_PANEL, NETWORK];
        assert_eq!(names.len(), 5);
        for a in 0..names.len() {
            for b in (a + 1)..names.len() {
                assert_ne!(names[a], names[b]);
            }
        }
        assert!(names.iter().all(|n| n.starts_with('{') && n.ends_with('}') && n.len() == 38)); // {8-4-4-12}
    }
}
