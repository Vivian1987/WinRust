//! Window icons that follow the style and the chosen variant (A, B, C; %ProgramData%\WinRust\icons.txt). Each program
//! carries them as resources `id * 100 + variant * 10 + look`, drawn by scripts/make-icons.mjs; `id` is its plain icon's.
use crate::choices::{self, Choice};
use crate::style::{Style, style};
use std::{path::PathBuf, sync::Mutex};
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::Shell::SHDefExtractIconW,
    UI::WindowsAndMessaging::{GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW, WM_GETICON, WM_SETICON},
};

pub fn file() -> Option<PathBuf> {
    crate::style::data_file("icons.txt")
}

fn parse(s: &str) -> u8 {
    match s.trim() {
        "a" => 0,
        "b" => 1,
        _ => 2,
    }
}

/// 0 = A, 1 = B, 2 = C (the default, as the exe icons are).
pub fn variant() -> u8 {
    parse(&crate::style::read_file("icons.txt").unwrap_or_default())
}

/// The caller announces it with `style::broadcast()`.
pub fn try_set_variant(v: u8) -> std::io::Result<()> {
    crate::style::write_file("icons.txt", ["a", "b", "c"][v.min(2) as usize])
}

pub fn set_variant(v: u8) {
    let _ = try_set_variant(v);
}

// the order of LOOKS in scripts/make-icons.mjs
fn look(s: Style, light: bool) -> u16 {
    match s {
        Style::Normal | Style::Dock | Style::Mac | Style::Win11Light | Style::Win11Dark => light as u16,
        Style::Terminal => 2,
        Style::Tiling => 3,
        Style::Road => 4,
        Style::Ruby => 5,
        Style::Win98 => 6,
        Style::Win7 => 7,
    }
}

/// The icon resource of program `id` for the current style and variant.
pub fn resource(id: u16) -> u16 {
    let s = style();
    id * 100 + variant() as u16 * 10 + look(s, s.light())
}

/// Gives `hwnd` the icon of program `id` for the current style and variant. Call it once the window exists and on
/// every `style::msg()`; a program without these resources keeps the icon it has.
pub fn apply(hwnd: HWND, id: u16) {
    let res = resource(id);
    unsafe {
        for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let size = GetSystemMetrics(metric);
            let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), res as usize as *const u16, IMAGE_ICON, size, size, LR_SHARED);
            if !icon.is_null() && SendMessageW(hwnd, WM_GETICON, which as usize, 0) != icon as isize {
                SendMessageW(hwnd, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

/// The file and index of Rust Explorer's picture, as the user chose it: the blue folder the program itself (`exe`)
/// carries, the folder of its window icons (they follow the style and the variant), or Windows' own.
pub fn explorer_source(exe: &str) -> (String, i32) {
    match Choice::ExplorerIcon.get() {
        choices::ICON_WINRUST => (exe.to_string(), -(resource(1) as i32)),
        choices::ICON_WINDOWS => (format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())), 0),
        _ => (exe.to_string(), 0),
    }
}

/// `apply` for Rust Explorer's own windows, with the picture of `explorer_source`.
pub fn apply_explorer(hwnd: HWND) {
    // (picture, size, icon) of the last two looked up: a window keeps the handles it was given, so they are never destroyed
    static LAST: Mutex<[(String, i32, isize); 2]> = Mutex::new([const { (String::new(), 0, 0) }; 2]);
    let exe = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
    let (file, index) = explorer_source(&exe);
    let name = format!("{file},{index}");
    for (slot, (which, metric)) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)].into_iter().enumerate() {
        unsafe {
            let size = GetSystemMetrics(metric);
            let Ok(mut last) = LAST.lock() else { return };
            if last[slot].0 != name || last[slot].1 != size {
                let path: Vec<u16> = file.encode_utf16().chain([0]).collect();
                let mut icon = std::ptr::null_mut();
                if SHDefExtractIconW(path.as_ptr(), index, 0, &mut icon, std::ptr::null_mut(), size as u32 & 0xFFFF) != 0 || icon.is_null() {
                    return apply(hwnd, 1);
                }
                last[slot] = (name.clone(), size, icon as isize);
            }
            SendMessageW(hwnd, WM_SETICON, which as usize, last[slot].2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::ALL;

    #[test]
    fn every_style_has_a_drawn_look() {
        assert_eq!((parse("a\r\n"), parse("b"), parse(""), parse("x")), (0, 1, 2, 2));
        for s in ALL {
            assert!(look(s, false) < 8 && look(s, true) < 8);
        }
    }
}
