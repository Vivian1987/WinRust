//! Virtual desktop switching, Run dialog launch, and lock-key edge detection.

use super::*;

fn desktops() -> Option<(usize, usize)> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    let key = wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops");
    let get = |name: &str| -> Option<Vec<u8>> {
        let n = wide(name);
        let mut buf = vec![0u8; 1024];
        let mut len = buf.len() as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), n.as_ptr(), RRF_RT_REG_BINARY, null_mut(), buf.as_mut_ptr().cast(), &mut len) };
        (r == 0).then(|| { buf.truncate(len as usize); buf })
    };
    index_in(&get("VirtualDesktopIDs")?, &get("CurrentVirtualDesktop")?)
}

pub(super) fn index_in(ids: &[u8], cur: &[u8]) -> Option<(usize, usize)> {
    let i = ids.as_chunks::<16>().0.iter().position(|c| c == cur)?;
    Some((i, ids.len() / 16))
}

/// Switches to virtual desktop `target` using Win+Ctrl+Left/Right (if `with_win` is false, Win is already held by the user).
/// shortcut: relies on Windows' own virtual desktop shortcuts being enabled.
pub(super) fn switch_desktop(target: usize, with_win: bool) {
    let Some((cur, count)) = desktops() else { return };
    if target == cur || target >= count { return }
    PREV_DESKTOP.store(cur, Relaxed);
    let key = if target > cur { VK_RIGHT } else { VK_LEFT };
    let tap = |vk: u16, up: bool| key_input(vk, if up { KEYEVENTF_KEYUP } else { 0 }, 0);
    for _ in 0..cur.abs_diff(target) {
        if with_win {
            let seq = [tap(VK_LWIN, false), tap(VK_CONTROL, false), tap(key, false), tap(key, true), tap(VK_CONTROL, true), tap(0xE8, false), tap(0xE8, true), tap(VK_LWIN, true)];
            unsafe { SendInput(seq.len() as u32, seq.as_ptr(), size_of::<INPUT>() as i32) };
        } else {
            let seq = [tap(VK_CONTROL, false), tap(key, false), tap(key, true), tap(VK_CONTROL, true)];
            unsafe { SendInput(seq.len() as u32, seq.as_ptr(), size_of::<INPUT>() as i32) };
        }
    }
}

/// The Task View button's right-click menu while Explorer is the shell (#367, #294): one row per virtual desktop (the
/// current one marked, a click goes there), then a new desktop, closing this one and Task View, through Windows' own
/// shortcuts. Moving a window to another desktop is in Task View itself.
pub(crate) unsafe fn desktops_menu(x: i32) {
    let (cur, count) = desktops().map_or((0, 1), |(c, n)| (c, n.clamp(1, 9)));
    let mut items: Vec<fly::MItem> = (0..count)
        .map(|i| fly::MItem::new(tf!("Рабочий стол {}", "Desktop {}", ja: "デスクトップ {}", pt: "Área de trabalho {}", zh: "桌面 {}", es: "Escritorio {}", de: "Desktop {}", fr: "Bureau {}", tr: "Masaüstü {}", tw: "桌面 {}", ko: "데스크톱 {}", uk: "Робочий стіл {}", i + 1)).on(i == cur))
        .collect();
    items.push(fly::MItem::new(t!("Новый рабочий стол", "New desktop", ja: "新しいデスクトップ", pt: "Nova área de trabalho", zh: "新建桌面", es: "Nuevo escritorio", de: "Neuer Desktop", fr: "Nouveau bureau", tr: "Yeni masaüstü", tw: "新增桌面", ko: "새 데스크톱", uk: "Новий робочий стіл")).hint("Ctrl+Win+D").sep());
    if count > 1 {
        items.push(fly::MItem::new(t!("Закрыть этот рабочий стол", "Close this desktop", ja: "このデスクトップを閉じる", pt: "Fechar esta área de trabalho", zh: "关闭此桌面", es: "Cerrar este escritorio", de: "Diesen Desktop schließen", fr: "Fermer ce bureau", tr: "Bu masaüstünü kapat", tw: "關閉此桌面", ko: "이 데스크톱 닫기", uk: "Закрити цей робочий стіл")).hint("Ctrl+Win+F4"));
    }
    items.push(fly::MItem::new(t!("Представление задач", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas", zh: "任务视图", es: "Vista de tareas", de: "Aktive Anwendungen", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기", uk: "Подання завдань")).hint("Win+Tab").sep());
    let title = t!("Рабочие столы", "Desktops", ja: "デスクトップ", pt: "Áreas de trabalho", zh: "桌面", es: "Escritorios", de: "Desktops", fr: "Bureaux", tr: "Masaüstleri", tw: "桌面", ko: "데스크톱", uk: "Робочі столи");
    let sub = t!("Колесо мыши на кнопке тоже переключает", "The mouse wheel on the button switches too", ja: "ボタン上のホイールでも切り替え", pt: "A roda do mouse no botão também alterna", zh: "在按钮上滚动滚轮也可切换", es: "La rueda del ratón en el botón también cambia", de: "Das Mausrad auf der Schaltfläche wechselt auch", fr: "La molette sur le bouton change aussi de bureau", tr: "Düğme üzerinde fare tekerleği de geçiş yapar", tw: "在按鈕上捲動滾輪也可切換", ko: "버튼 위에서 마우스 휠로도 전환", uk: "Коліщатко миші на кнопці також перемикає");
    fly::menu(x, Some((null_mut(), "\u{E7C4}", title.to_string(), sub.to_string())), items, move |i| match i {
        i if i < count => step_desktops(i as isize - cur as isize),
        i if i == count => keys(&[VK_CONTROL, VK_LWIN, b'D' as u16]),
        i if i == count + 1 && count > 1 => keys(&[VK_CONTROL, VK_LWIN, VK_F4]),
        _ => keys(&[VK_LWIN, VK_TAB]),
    });
}

/// Moves `by` virtual desktops to the right (left when negative) with Ctrl+Win+arrow, which needs Explorer.
pub(crate) unsafe fn step_desktops(by: isize) {
    for _ in 0..by.unsigned_abs() {
        keys(&[VK_CONTROL, VK_LWIN, if by > 0 { VK_RIGHT } else { VK_LEFT }]);
    }
}

/// The Windows "Run" box. `rundll32 shell32.dll,#61` cannot do it: ordinal 61 is RunFileDlg(hwnd, icon, dir, title,
/// prompt, flags) and rundll32 passes other arguments. Its own thread: the box runs a modal loop until closed.
fn run_dialog() {
    std::thread::spawn(|| unsafe {
        let sh = LoadLibraryW(wide("shell32.dll").as_ptr());
        if let Some(f) = GetProcAddress(sh, 61 as *const u8) {
            type RunFileDlg = unsafe extern "system" fn(HWND, HICON, *const u16, *const u16, *const u16, u32);
            std::mem::transmute::<_, RunFileDlg>(f)(null_mut(), null_mut(), null(), null(), null(), 0);
        }
    });
}

/// Win+R and the Start menu's "Run": rs-launcher's own Run mode when it runs (history, folder completion, the WinRust
/// look), else the Windows box.
pub(crate) unsafe fn run_box() {
    let h = launcher_hwnd();
    if h.is_null() {
        return run_dialog();
    }
    allow_fg(h); // the card must take the keyboard, or the typing goes to the window below
    PostMessageW(h, WM_HOTKEY, 2, 0); // id 2: Run mode (1 is its Alt+Space)
}

pub(super) fn lock_pressed(held: &AtomicBool, down: bool) -> bool {
    !held.swap(down, Relaxed) && down
}

