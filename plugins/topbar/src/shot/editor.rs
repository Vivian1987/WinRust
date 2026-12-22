use super::*;

use super::upload::{is_video};

/// Puts a picture file on the clipboard as a bitmap (which the clipboard then owns).
pub(super) unsafe fn copy_image(file: &std::path::Path) -> bool {
    use windows_sys::Win32::Graphics::GdiPlus::{GdipCreateBitmapFromFile, GdipCreateHBITMAPFromBitmap, GdipDisposeImage, GpBitmap};
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    let mut bm: *mut GpBitmap = null_mut();
    if GdipCreateBitmapFromFile(wide(&file.to_string_lossy()).as_ptr(), &mut bm) != 0 || bm.is_null() {
        return false;
    }
    let mut hb: HBITMAP = null_mut();
    let ok = GdipCreateHBITMAPFromBitmap(bm as _, &mut hb, 0xFF00_0000) == 0 && !hb.is_null();
    GdipDisposeImage(bm as _);
    if !ok {
        return false;
    }
    let mut ok = false;
    if OpenClipboard(BAR.load(Relaxed) as HWND) != 0 {
        EmptyClipboard();
        ok = !SetClipboardData(2, hb as _).is_null(); // CF_BITMAP: the clipboard owns the bitmap from here on
        CloseClipboard();
    }
    if !ok {
        DeleteObject(hb);
    }
    ok
}

/// Opens a saved screenshot in the user's session via `--edit` (falls back to direct `edit`).
pub(crate) unsafe fn open_editor(file: &std::path::Path) {
    // The bar runs with admin rights and the editors are store apps, which belong to the user's own session:
    // the bar starts itself again there (`--edit`), with the user's normal token, and that one opens the picture.
    let own = std::env::current_exe().map(|exe| i18n::launch::executable_args(&exe, &["--edit", &file.to_string_lossy()])).unwrap_or(false);
    if !own {
        edit(file);
    }
}

/// Opens a picture for editing: in Snipping Tool (its window is made for marking a screenshot up, copying and sharing
/// it), else in Paint, else in whatever edits or opens such a file. A recording opens in the video player. `topbar --edit <file>` does the same.
pub(crate) unsafe fn edit(file: &std::path::Path) -> bool {
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
    let path = wide(&file.to_string_lossy());
    let video = is_video(file);
    if let Some(class) = if video { None } else { editor_class(&png_apps()) } {
        let (class, verb) = (wide(&class), wide("open"));
        let mut i: SHELLEXECUTEINFOW = zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = 0x1 | 0x400; // SEE_MASK_CLASSNAME, and no message box of its own when it fails
        i.lpVerb = verb.as_ptr();
        i.lpFile = path.as_ptr();
        i.lpClass = class.as_ptr();
        i.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut i) != 0 {
            return true;
        }
    }
    let verbs: &[&str] = if video { &["open"] } else { &["edit", "open"] };
    verbs.iter().any(|verb| ShellExecuteW(null_mut(), wide(verb).as_ptr(), path.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize > 32)
}

/// The apps that offer to open PNG files: the class each is registered under, and its app id.
unsafe fn png_apps() -> Vec<(String, String)> {
    use windows_sys::Win32::System::Registry::*;
    let mut k = null_mut();
    if RegOpenKeyExW(HKEY_CLASSES_ROOT, wide(r".png\OpenWithProgids").as_ptr(), 0, KEY_READ, &mut k) != 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for i in 0..64 {
        let (mut name, mut n) = ([0u16; 128], 128u32);
        if RegEnumValueW(k, i, name.as_mut_ptr(), &mut n, null(), null_mut(), null_mut(), null_mut()) != 0 {
            break;
        }
        let class = String::from_utf16_lossy(&name[..n as usize]);
        let (mut app, mut len) = ([0u16; 200], 400u32);
        let key = wide(&format!(r"{class}\Application"));
        if RegGetValueW(HKEY_CLASSES_ROOT, key.as_ptr(), wide("AppUserModelID").as_ptr(), RRF_RT_REG_SZ, null_mut(), app.as_mut_ptr().cast(), &mut len) == 0 {
            let app = String::from_utf16_lossy(&app[..(len as usize / 2).min(200)]);
            out.push((class, app.trim_end_matches('\0').to_string()));
        }
    }
    RegCloseKey(k);
    out
}

/// Which of them edits a screenshot: Snipping Tool before Paint.
pub(crate) fn editor_class(apps: &[(String, String)]) -> Option<String> {
    ["microsoft.screensketch_", "microsoft.paint_"].iter().find_map(|want| apps.iter().find(|(_, app)| app.to_lowercase().starts_with(want)).map(|(class, _)| class.clone()))
}
