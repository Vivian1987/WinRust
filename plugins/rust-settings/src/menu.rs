//! The right-click menu (#300): the COM extensions programs add to it, each of which Windows skips when its CLSID is listed
//! under "Shell Extensions\Blocked". Only the HKCU list is written, so turning a row back on undoes it completely.
//! Our entries carry the data "WinRust": uninstalling rust-settings removes exactly those (src/install/tools.rs).
// shortcut: only COM handlers (7-Zip, antivirus, cloud drives...), not the plain "shell\verb" entries; add them if asked.

use crate::sys::{self, wide};
use std::path::Path;
use windows_sys::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};

const BLOCKED: &str = r"Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked";
const ROOTS: [&str; 6] = ["*", "AllFilesystemObjects", "Directory", r"Directory\Background", "Folder", "Drive"];

pub struct Entry {
    pub name: String,
    pub clsid: String,
    pub on: bool,
}

/// A handler's CLSID: the key's default value, or the key's own name.
fn clsid_of(key: &str, value: Option<&str>) -> Option<String> {
    [value.unwrap_or(""), key].into_iter().map(str::trim).find(|s| s.len() == 38 && s.starts_with('{') && s.ends_with('}')).map(str::to_ascii_uppercase)
}

fn blocked(root: HKEY, clsid: &str) -> bool {
    sys::string(root, BLOCKED, clsid).is_some()
}

/// The path inside a server value: the bare path, or the quoted one when arguments follow.
fn server_path(v: &str) -> Option<&str> {
    let v = v.trim();
    match v.strip_prefix('"') {
        Some(stripped) => {
            let end = stripped.find('"')?; // the closing quote of the path
            Some(&stripped[..end])
        }
        None => Some(v),
    }
}

/// Whether the handler's COM server is really on disk. Registrations left behind by uninstalled programs
/// point at nothing: a page that lists them lies about what is in the system (patch 1).
fn server_alive(clsid: &str) -> bool {
    ["InprocServer32", "LocalServer32"].iter().any(|server| {
        sys::string(HKEY_CLASSES_ROOT, &format!(r"CLSID\{clsid}\{server}"), "")
            .and_then(|v| server_path(&v).map(|p| Path::new(p).is_file()))
            .unwrap_or(false)
    })
}

/// Every handler once, by name — and only ones whose COM server exists (patch 1). The ones blocked for all
/// users (HKLM) are left out too: they can't be turned on from here.
pub fn entries() -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    for r in ROOTS {
        let base = format!(r"{r}\shellex\ContextMenuHandlers");
        for key in sys::subkeys(HKEY_CLASSES_ROOT, &base) {
            let value = sys::string(HKEY_CLASSES_ROOT, &format!(r"{base}\{key}"), "");
            let Some(clsid) = clsid_of(&key, value.as_deref()) else { continue };
            if out.iter().any(|e| e.clsid == clsid) || blocked(HKEY_LOCAL_MACHINE, &clsid) || !server_alive(&clsid) {
                continue;
            }
            // the key name says more than the class name ("7-Zip" vs "7-Zip Shell Extension"); a bare CLSID needs the class name
            let name = if key.starts_with('{') { sys::string(HKEY_CLASSES_ROOT, &format!(r"CLSID\{clsid}"), "").filter(|s| !s.is_empty()).unwrap_or(key) } else { key };
            let on = !blocked(HKEY_CURRENT_USER, &clsid);
            out.push(Entry { name, clsid, on });
        }
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

pub fn set(clsid: &str, on: bool) {
    unsafe {
        if on {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(BLOCKED).as_ptr(), wide(clsid).as_ptr());
        } else {
            let data = wide("WinRust");
            let rc = RegSetKeyValueW(HKEY_CURRENT_USER, wide(BLOCKED).as_ptr(), wide(clsid).as_ptr(), REG_SZ, data.as_ptr() as _, (data.len() * 2) as u32);
            debug_assert_eq!(rc, ERROR_SUCCESS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{clsid_of, server_path};

    #[test]
    fn the_clsid_is_the_value_or_the_key_name() {
        let id = "{23170F69-40C1-278A-1000-000100020000}";
        assert_eq!(clsid_of("7-Zip", Some(id)).as_deref(), Some(id));
        assert_eq!(clsid_of(&id.to_lowercase(), None).as_deref(), Some(id));
        assert_eq!(clsid_of("Broken", Some("not a clsid")), None);
    }

    #[test]
    fn the_server_path_is_the_bare_or_the_quoted_part() {
        assert_eq!(server_path(r"C:\Tools\7z.exe"), Some(r"C:\Tools\7z.exe"));
        assert_eq!(server_path("\"C:\\Tools\\7z.exe\" /quick"), Some(r"C:\Tools\7z.exe"));
        assert_eq!(server_path("\"unterminated"), None);
    }
}
