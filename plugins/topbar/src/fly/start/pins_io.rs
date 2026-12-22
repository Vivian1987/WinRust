//! Start menu pin persistence, drag-drop file pinning, and loose exe search.

use super::*;
use winrust_common::apps::score_pre;

/// How well an app name matches the query (both lower-case): 0 the name starts with it, 1 a word does, 2 the word
/// initials do ("vsc" = Visual Studio Code), 3 it is somewhere inside; None = no match.
#[cfg_attr(not(test), allow(dead_code))]
pub(in crate::fly) fn score(name: &str, q: &str) -> Option<u8> {
    let initials: String = name.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
    score_pre(name, &initials, q, q.chars().count())
}

pub(super) fn pin_file() -> PathBuf {
    appdata_file("topbar-start.txt")
}

pub(in crate::fly) fn pinned_load() {
    let next = std::fs::read_to_string(pin_file())
        .map(|s| crate::start_pins::PinLayout::parse_with_default(&s, default_group_name()))
        .unwrap_or_default();
    let mut g = lock_pins();
    if *g != next {
        *g = next;
        PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
    }
}

pub(in crate::fly) fn save_pins(layout: &crate::start_pins::PinLayout) {
    PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
    let _ = std::fs::write(pin_file(), layout.serialize());
}

pub fn start_pinned(path: &str) -> bool {
    lock_pins().contains(path)
}

/// Files dropped on the open Start panel are added to it; the panel stays open and the new row pulses.
pub(in crate::fly) unsafe fn on_files(hw: HWND, hd: HDROP) {
    let n = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
    let mut added = vec![];
    for i in 0..n {
        let len = DragQueryFileW(hd, i, null_mut(), 0) as usize;
        let mut b = vec![0u16; len + 1];
        DragQueryFileW(hd, i, b.as_mut_ptr(), b.len() as u32);
        let path = String::from_utf16_lossy(&b[..len]);
        if start_pin(&path) {
            added.push(std::path::Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().to_string());
        }
    }
    DragFinish(hd);
    note(&match added.len() {
        0 => t!("Уже в Пуске", "Already in Start", ja: "すでにスタートにあります", pt: "Já está no Iniciar", zh: "已在开始菜单中", es: "Ya está en Inicio", de: "Bereits im Start", fr: "Déjà dans Démarrer", tr: "Zaten Başlat'ta", tw: "已在開始功能表中", uk: "Уже в «Пуску»").to_string(),
        1 => winrust_common::tf!("Added to Start: {}", "Added to Start: {}", tw: "已將「{}」釘選到「開始」", uk: "Додано до Пуску: {}", added[0]),
        n => winrust_common::tf!("Added {n} items to Start", "Added {n} items to Start", tw: "已將 {n} 個項目釘選到「開始」", uk: "Додано елементів до Пуску: {n}"),
    });
    KillTimer(hw, 6);
    InvalidateRect(hw, null(), 0);
    force_fg(hw); // active again, so a later click elsewhere closes it as usual
}

/// Adds the app to the Start panel unless it is already there (a drop on the Start button). true = it was added.
pub fn start_pin(path: &str) -> bool {
    let added = {
        let mut layout = lock_pins();
        let added = layout.pin(path);
        if added {
            save_pins(&layout);
        }
        added
    };
    if added {
        JUST.set((path.to_string(), unsafe { now_ms() }));
    }
    added
}

/// Adds the app to the Start panel, or removes it when it is already there.
pub fn start_toggle(path: &str) {
    let empty_now = {
        let mut layout = lock_pins();
        layout.toggle(path);
        save_pins(&layout);
        layout.is_empty()
    };
    sync_start_after_pin_change(empty_now);
}

pub(super) fn loose_worker() -> &'static (Mutex<Option<(u64, String, isize)>>, Condvar) {
    LOOSE_WORK.get_or_init(|| {
        let pair = (Mutex::new(None), Condvar::new());
        std::thread::spawn(|| {
            let rs = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default()).join(r"rs-search\rs.exe");
            let (lock, cvar) = LOOSE_WORK.get().unwrap();
            let mut last_done = 0u64;
            loop {
                let (gen_, q, hw) = {
                    let mut g = lock.lock().unwrap();
                    loop {
                        if let Some((gn, ref qs, h)) = *g {
                            if gn != last_done {
                                break (gn, qs.clone(), h);
                            }
                        }
                        g = cvar.wait(g).unwrap();
                    }
                };
                // Debounce 150ms: if another keystroke arrives during the wait, wake up and restart on the newer query.
                let (g, _) = cvar.wait_timeout_while(lock.lock().unwrap(), std::time::Duration::from_millis(150), |req| {
                    req.as_ref().is_none_or(|(gn, ..)| *gn == gen_)
                }).unwrap();
                if g.as_ref().is_some_and(|(gn, ..)| *gn != gen_) {
                    continue;
                }
                drop(g);
                last_done = gen_;
                if q.chars().count() < 2 || !rs.is_file() {
                    continue;
                }
                // straight to the service's pipe: no rs.exe process per query (and no full disk scan when the service is down)
                let mut found = winrust_common::search::ask_all(&q);
                // like Windows' Start: no loose .exe (every app folder's helpers), only the desktop's shortcuts (#610)
                if crate::opt(crate::Opt::StartAll) == 0 {
                    found.retain(|p| p.to_lowercase().ends_with(".lnk"));
                }
                if EXE_GEN.load(Relaxed) != gen_ {
                    continue;
                }
                // the folders the Start shortcuts' programs run from: an .exe in there is a helper (OutlookUriLauncher.exe), no app
                let windir = std::env::var("SystemRoot").unwrap_or_default();
                let app_dirs = APP_NAMES.lock().unwrap().as_ref().map(|(exes, _)| crate::loose::app_dirs(exes.keys().map(String::as_str), &windir)).unwrap_or_default();
                let mut apps = APPS.lock().unwrap();
                apps.retain(|a| !a.loose);
                // one row per name, no build output or temp copies, no app's helpers, nothing Start already lists under that name
                let listed: Vec<&str> = apps.iter().map(|a| a.lower.as_str()).collect();
                let picked: Vec<(String, Vec<u16>)> = crate::loose::pick(&found, &listed, &app_dirs, 12).into_iter().map(|(n, p)| (n, wide(p))).collect();
                let added = !picked.is_empty();
                for (name, w) in picked {
                    apps.push(AppEntry::new(name, w, true));
                }
                drop(apps);
                if added {
                    APPS_GEN.fetch_add(1, Release);
                    if START_HW.load(Relaxed) == hw {
                        unsafe { PostMessageW(hw as HWND, WM_APP_APPS, 0, 0) };
                    }
                }
            }
        });
        pair
    })
}

/// Programs that have no Start menu shortcut (a loose loliland.exe): asks rust-search for .exe files matching what is typed
/// and adds them to the app list, where the normal ranking picks them up. Debounced on a single worker thread; never blocks UI.
pub(in crate::fly) fn find_loose_exes(hw: HWND) {
    let q = QUERY.with_borrow(|q| q.trim().to_string());
    let gen_ = EXE_GEN.fetch_add(1, Relaxed) + 1;
    if q.chars().count() < 2 {
        return;
    }
    let (lock, cvar) = loose_worker();
    *lock.lock().unwrap() = Some((gen_, q, hw as isize));
    cvar.notify_one();
}

