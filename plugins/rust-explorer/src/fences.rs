//! Desktop fences (收纳格): panels on the desktop that group desktop icons into sheets (pages), can mirror a folder
//! live, and show their items as icons or as a list with an icon-size setting. Sheets of items hide their names from
//! the open desktop (the listing asks `fenced_names`); a folder sheet only shows what the folder holds. Everything
//! lives here; the upstream files keep three hooks: the background menu's "New fence", the listing filter and the
//! startup call that shows the saved fences. State persists in %APPDATA%\WinRust\fences.txt.

use super::*;
use crate::ui::{sc, ui_face};
use std::sync::Mutex;
use winrust_common::{style, t};
use windows::core::implement;
use windows_sys::Win32::Graphics::Gdi::*;

/// The title bar height: the label font plus its padding, so the tab text never clips (a fixed 30 DIP cut taller UI fonts).
fn title_h() -> i32 { unsafe { desk_alpha::label_font_px() }.round() as i32 + sc(16) }
const EDGE: i32 = 6; // the resize grip along each edge, DIP
const PAD: i32 = 8; // the gap around the items, DIP
const ROW: i32 = 22; // a list row, DIP
const TITLE_INSET: i32 = 6; // the gap before the first tab and after the last title control, DIP
const TAB_GAP: i32 = 2; // the gap between title controls, DIP
const PLUS_W: i32 = 22; // the "+" button width, DIP
/// Extra blank title-bar width after the "+" at the minimum fence width, equal to one "+" button. It is not a
/// control: it is grabbable move space so a fence packed with tabs can still be dragged without hitting a tab or "+".
const PLUS_TRAILING_GAP: i32 = PLUS_W;
const RENAME_PAD: i32 = 10; // horizontal text inset in the inline sheet-name box, DIP
const RENAME_RADIUS: i32 = 8; // corner radius of the inline sheet-name box, DIP
const MAX_SHEETS: usize = 32; // a sane cap per fence, like the pins'
const FILE: &str = "fences.txt";
const WM_RENAME_TAB: u32 = crate::wm::WM_FENCE_RENAME; // the menu's "Rename this sheet": open the inline name box
const WM_EDIT_KILL: u32 = crate::wm::WM_FENCE_EDIT_KILL; // the name box lost focus: commit on the next message-loop turn
const PROP_OLD_PROC: &str = "WinRustFenceEditOldProc";
// the inline sheet-name box: the EDIT popup and the window procedure it replaced (the window procedure of the control)
static TAB_EDIT: Mutex<(isize, isize, isize)> = Mutex::new((0, 0, 0)); // (edit hwnd, old wndproc, fence index)
thread_local! { static EDIT_BRUSH: std::cell::Cell<HBRUSH> = const { std::cell::Cell::new(ptr::null_mut()) }; } // the name box's background, deleted with the box
thread_local! { static EDIT_FONT: std::cell::Cell<isize> = const { std::cell::Cell::new(0) }; } // the name box's HFONT, deleted with the box

#[derive(Clone, Copy, PartialEq, Debug)]
enum View { Icons, List }

struct Sheet {
    title: String,
    /// A sheet of items: the names of desktop files that the fence holds. A folder sheet lists what the folder holds.
    items: Vec<String>,
    folder: Option<PathBuf>,
    view: View,
    scale: u32, // the icon size as a desktop size preset in percent (75/85/100/125): the same steps as the desktop's
}

impl Sheet {
    fn new(title: &str) -> Sheet { Sheet { title: title.into(), items: vec![], folder: None, view: View::Icons, scale: desktop::desktop_scale() } }
    fn dir(&self) -> Option<&PathBuf> { self.folder.as_ref() }
    /// The icon size in DIP: the desktop's own icon size for the sheet's preset (a new fence starts at the desktop's).
    fn px(&self) -> i32 { crate::desk_metrics::desktop_metrics(self.scale).0 }
}

/// Multi-selection of the active sheet's items (runtime only). `items` is sorted and unique; `anchor` remembers the
/// item a Shift-click range extends from. Empty means no highlight at all.
#[derive(Default, Debug)]
struct Selection {
    items: Vec<usize>,
    anchor: Option<usize>,
}

impl Selection {
    fn clear(&mut self) { self.items.clear(); self.anchor = None; }
    fn contains(&self, k: usize) -> bool { self.items.contains(&k) }
    fn select_only(&mut self, k: usize) { self.items.clear(); self.items.push(k); self.anchor = Some(k); }
    fn toggle(&mut self, k: usize) {
        if let Some(p) = self.items.iter().position(|&v| v == k) { self.items.remove(p); } else { self.items.push(k); self.items.sort_unstable(); }
        self.anchor = Some(k);
    }
    fn extend_to(&mut self, k: usize) {
        let anchor = self.anchor.unwrap_or(k);
        self.items = (anchor.min(k)..=anchor.max(k)).collect();
        self.anchor = Some(anchor);
    }
    fn select_all(&mut self, n: usize) { self.items = (0..n).collect(); self.anchor = (n > 0).then_some(0); }
    fn retain(&mut self, n: usize) {
        self.items.retain(|&k| k < n);
        if self.anchor.is_some_and(|a| a >= n) { self.anchor = None; }
    }
}

struct Fence {
    sheets: Vec<Sheet>,
    active: usize,
    x: i32, y: i32, w: i32, h: i32, // the place in the desktop window's client coordinates
    hwnd: std::cell::Cell<isize>,
    sel: std::cell::RefCell<Selection>, // selected items of the active sheet, runtime only
}

static FENCES: Mutex<Vec<Fence>> = Mutex::new(Vec::new());
static LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CLASS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static IN_MOVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false); // a fence drag is applying SetWindowPos right now
static ICONS: Mutex<Vec<(String, i32)>> = Mutex::new(Vec::new()); // file path -> system image-list index, kept while the session runs
pub(crate) const WM_PROBE: u32 = crate::wm::WM_FENCE_PROBE; // watchdog -> chrome: "are you still pumping messages?"
pub(crate) static PROBE_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The UI-thread hang watchdog: posts a probe to the chrome every 500 ms; if the chrome does not answer within 1.5 s
/// the UI thread is stuck. The watchdog thread is independent of the UI thread, so it survives the hang and writes a
/// minidump (stacks + modules) of the whole process once per hang, for post-mortem analysis.
pub(super) fn start_hang_watchdog(chrome: isize) {
    std::thread::spawn(move || unsafe {
        let chrome = chrome as *mut std::ffi::c_void;
        let pid = std::process::id() as u32;
        let mut dumped = 0usize;
        loop {
            windows_sys::Win32::System::Threading::Sleep(500);
            PROBE_DONE.store(false, Relaxed);
            PostMessageW(chrome, WM_PROBE, 0, 0);
            let mut hung = true;
            for _ in 0..6 {
                windows_sys::Win32::System::Threading::Sleep(250);
                if PROBE_DONE.swap(false, Relaxed) { hung = false; break; }
            }
            if !hung { continue; }
            trace(&format!("UI THREAD UNRESPONSIVE >1.5s (probe #{})", dumped + 1));
            if dumped >= 3 { continue; } // three dumps per instance are plenty
            dumped += 1;
            let Some(dir) = env::var_os("APPDATA") else { continue };
            let path = PathBuf::from(dir).join(format!(r"WinRust\selfhang-{}.dmp", dumped));
            use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAG_WRITE_THROUGH};
            let hfile = CreateFileW(windows::core::PCWSTR(w(&path.to_string_lossy()).as_ptr()), 0x40000000, windows::Win32::Storage::FileSystem::FILE_SHARE_READ, None, windows::Win32::Storage::FileSystem::CREATE_ALWAYS, FILE_FLAG_WRITE_THROUGH, None);
            match hfile {
                Ok(hf) => {
                    let dump = windows::Win32::System::Diagnostics::Debug::MiniDumpWriteDump(
                        windows::Win32::Foundation::HANDLE(windows_sys::Win32::System::Threading::GetCurrentProcess() as *mut _), pid, hf,
                        windows::Win32::System::Diagnostics::Debug::MINIDUMP_TYPE(0),
                        None, None, None,
                    );
                    let _ = windows::Win32::Foundation::CloseHandle(hf);
                    trace(&format!("self minidump ok={} -> {}", dump.is_ok() as u8, path.display()));
                }
                Err(e) => trace(&format!("self minidump create failed: {e}")),
            }
        }
    });
}

/// Crash/diagnosis trace for the fence windows: one line per tracked event into %APPDATA%\WinRust\fence-trace.log.
pub(crate) fn trace(msg: &str) {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let line = format!("{ms} {msg}\n");
    if let Some(dir) = env::var_os("APPDATA") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(PathBuf::from(dir).join(r"WinRust\fence-trace.log")) {
            use std::io::Write as _;
            let _ = f.write_all(line.as_bytes());
        }
    }
}
// a title-bar move or an edge resize in progress: (fence window, mode, start point, start rect)
static TRACK: Mutex<Option<(isize, u8, i32, i32, i32, i32, i32)>> = Mutex::new(None); // mode 0 move, 1 size

/// Where a dragged sheet would land on release: another slot of a fence, or on the bare desktop as its own fence.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SheetDrop { Fence { fence: usize, slot: usize }, Detach }

/// A sheet tab pressed on: a click only switches the sheet; once the pointer passes the drag threshold it becomes
/// a drag, with `target` updated on every move for the insertion marker. `grab_x` / `grab_y` are the pointer's
/// offset inside the dragged tab, so a detached fence can be placed with that tab still under the pointer.
#[derive(Clone, Copy, Debug)]
struct SheetDrag {
    fence: usize,
    from: usize,
    start_x: i32,
    start_y: i32,
    grab_x: i32,
    grab_y: i32,
    dragging: bool,
    target: Option<SheetDrop>,
}
static SHEET_DRAG: Mutex<Option<SheetDrag>> = Mutex::new(None);

/// A left press on a selected item of an items sheet. It stays a click until the pointer passes the drag threshold;
/// then the whole selection can be dragged off all fences and dropped on the bare desktop to release its membership.
#[derive(Clone, Copy, Debug)]
struct ItemDrag {
    fence: usize,
    item: usize,
    start_x: i32,
    start_y: i32,
    dragging: bool,
    collapse_on_up: bool, // plain click on one item of a multi-selection collapses to that item if no drag starts
    target: Option<usize>, // destination cell within the same sheet while dragging; None outside or over the selection
}
static ITEM_DRAG: Mutex<Option<ItemDrag>> = Mutex::new(None);

/// Rubber-band selection started on a fence's blank client area. `start`/`current` are fence-client pixels; the live
/// selection is recomputed as item cells intersect the rectangle.
#[derive(Clone, Copy)]
struct Marquee { fence: usize, start: POINT, current: POINT }
static MARQUEE: Mutex<Option<Marquee>> = Mutex::new(None);

/// What `move_sheet` changed: the destination's final index, the moved sheet's new active slot there, and the window
/// handle of a source fence that became empty and must be destroyed outside the state lock.
#[derive(Debug, PartialEq)]
struct SheetMove { target: usize, at: usize, removed_hwnd: isize }

// ---------- persistence ----------

fn file() -> PathBuf { PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("WinRust").join(FILE) }

/// Pure: the saved text of the fences (fields tab-separated; a title's tabs become spaces, like the pins file's rules).
fn save_text(fences: &[Fence]) -> String {
    let mut s = String::new();
    for f in fences {
        s.push_str(&format!("fence\t{}\t{}\t{}\t{}\n", f.x, f.y, f.w, f.h));
        // its own line so builds before the active-tab memory keep reading this file (they ignore unknown lines)
        s.push_str(&format!("active\t{}\n", f.active));
        for sh in &f.sheets {
            let title = sh.title.replace('\t', " ");
            match &sh.folder {
                Some(dir) => {
                    s.push_str(&format!("sheet\t{}\tfolder\t{}\t{}\t{}\n", title, dir.to_string_lossy(), if sh.view == View::Icons { "icons" } else { "list" }, sh.scale));
                    // The folder stays live, but remember the user's manual/sorted display order of its known members.
                    for name in &sh.items { s.push_str(&format!("item\t{}\n", name.replace('\t', " "))); }
                }
                None => {
                    s.push_str(&format!("sheet\t{}\titems\t{}\t{}\n", title, if sh.view == View::Icons { "icons" } else { "list" }, sh.scale));
                    for i in &sh.items { s.push_str(&format!("item\t{}\n", i.replace('\t', " "))); }
                }
            }
        }
    }
    s
}

/// The icon size field of a saved sheet: a desktop preset in percent (75/85/100/125). Files from before the presets
/// stored pixels (16/32/48): they map onto the nearest preset, so an old fence keeps its size.
fn parse_scale(s: &str) -> u32 {
    let v = s.parse::<u32>().unwrap_or(100);
    match v {
        75 | 85 | 100 | 125 => v,
        0..=24 => 75,   // the old 16 px
        25..=40 => 100, // the old 32 px
        _ => 125,       // the old 48 px
    }
}

/// Pure: the fences of a saved text (unknown or short lines are skipped, so older and newer files both load).
fn load_text(s: &str) -> Vec<Fence> {
    let mut out: Vec<(Fence, Option<usize>)> = vec![]; // the saved active tab, None in files from before it was remembered
    for line in s.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "fence" if f.len() == 5 => {
                let n = |i: usize| f[i].parse::<i32>().unwrap_or(0);
                out.push((Fence { sheets: vec![], active: 0, x: n(1), y: n(2), w: n(3), h: n(4).max(sc(80)), hwnd: std::cell::Cell::new(0), sel: std::cell::RefCell::new(Selection::default()) }, None));
            }
            "active" if f.len() == 2 => {
                let Some((_, saved)) = out.last_mut() else { continue };
                *saved = Some(f[1].parse::<usize>().unwrap_or(0));
            }
            "sheet" if f.len() >= 5 => {
                let Some((last, _)) = out.last_mut() else { continue };
                if last.sheets.len() >= MAX_SHEETS { continue; }
                // `sheet <tab> title <tab> items <tab> view <tab> scale`, or `… folder <tab> path <tab> view <tab> scale`
                let (folder, view_s, scale_s) = if f[2] == "folder" {
                    (Some(PathBuf::from(f.get(3).copied().unwrap_or_default())), f.get(4).copied().unwrap_or("icons"), f.get(5).copied().unwrap_or("100"))
                } else {
                    (None, f.get(3).copied().unwrap_or("icons"), f.get(4).copied().unwrap_or("100"))
                };
                let view = if view_s == "list" { View::List } else { View::Icons };
                last.sheets.push(Sheet { title: f[1].into(), items: vec![], folder, view, scale: parse_scale(scale_s) });
            }
            "item" if f.len() == 2 => {
                let Some((last, _)) = out.last_mut() else { continue };
                if let Some(sh) = last.sheets.last_mut() { if sh.items.len() < 512 { sh.items.push(f[1].into()); } }
            }
            _ => {}
        }
    }
    out.retain(|(f, _)| !f.sheets.is_empty());
    out.into_iter().map(|(mut f, saved)| {
        // files from before the active tab was saved kept the old behaviour (the last sheet); a stale index is clamped
        f.active = saved.unwrap_or(f.sheets.len() - 1).min(f.sheets.len() - 1);
        // saved by an older build (or with fewer tabs): never come back narrower than its title controls
        f.w = f.w.max(min_fence_width(f.sheets.len()));
        // Mapping now defaults the tab title to the folder's own name. Migrate mirrors saved by earlier builds while
        // their title is still the generated blank-sheet name ("Fence 6" / "收纳格 6"); custom names are preserved.
        for sh in &mut f.sheets {
            if let Some(folder) = sh.folder.as_deref() {
                if looks_auto_sheet_title(&sh.title) {
                    if let Some(name) = folder_sheet_title(folder) { sh.title = name; }
                }
            }
        }
        f
    }).collect()
}

/// True for the names generated when adding a blank sheet (`<Fence word> <number>`), so a mirror created before the
/// default-title behavior can be renamed on load without overwriting a name the user chose deliberately.
fn looks_auto_sheet_title(title: &str) -> bool {
    let Some((prefix, number)) = title.rsplit_once(' ') else { return false };
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) && matches!(prefix.to_lowercase().as_str(), "fence" | "收纳格" | "收納格")
}

/// Writes the fences to their file (the desktop's own names only: items keep living in the desktop folder).
fn save() {
    let text = FENCES.lock().map(|f| save_text(&f)).unwrap_or_default();
    let path = file();
    if let Some(dir) = path.parent() { let _ = fs::create_dir_all(dir); }
    let _ = fs::write(path, text);
}

/// The names the fences hold: the desktop listing hides them from the open desktop.
pub(super) fn fenced_names() -> std::collections::HashSet<String> {
    FENCES.lock().map(|f| f.iter().flat_map(|f| f.sheets.iter().filter_map(|s| s.dir().is_none().then_some(&s.items)).flatten().cloned()).collect()).unwrap_or_default()
}

// ---------- item selection ----------

fn invalidate_hwnds(hwnds: &[isize]) {
    for &hw in hwnds { if hw != 0 { unsafe { InvalidateRect(hw as *mut _, ptr::null(), 0); } } }
}

/// Clears the icon selection in every fence. Called when the user clicks fence chrome/background or anywhere on the
/// desktop, so highlights never linger after focus moves away. Safe to call from non-fence windows (desk_alpha.rs).
pub(crate) fn clear_selections() {
    let mut changed = vec![];
    if let Ok(mut fences) = FENCES.lock() {
        for f in fences.iter_mut() {
            let mut sel = f.sel.borrow_mut();
            if !sel.items.is_empty() || sel.anchor.is_some() {
                sel.clear();
                changed.push(f.hwnd.get());
            }
        }
    }
    invalidate_hwnds(&changed);
}

fn selection_indices(i: usize) -> Vec<usize> {
    FENCES.lock().ok().and_then(|f| f.get(i).map(|f| f.sel.borrow().items.clone())).unwrap_or_default()
}

/// Applies a left press on item `k`: plain click selects one, Ctrl toggles, Shift selects the range from the anchor.
/// Selecting in this fence clears highlights in every other fence. Returns the pending drag state for any non-empty
/// sheet: a drag inside the sheet reorders positions; only an items sheet can also release membership on the desktop.
fn press_item(i: usize, k: usize, ctrl: bool, shift: bool) -> Option<ItemDrag> {
    let mut changed = vec![];
    let mut pending = None;
    if let Ok(mut fences) = FENCES.lock() {
        for (j, f) in fences.iter_mut().enumerate() {
            if j == i { continue; }
            let mut sel = f.sel.borrow_mut();
            if !sel.items.is_empty() { sel.clear(); changed.push(f.hwnd.get()); }
        }
        if let Some(f) = fences.get_mut(i) {
            let n = f.sheets.get(f.active).map(|s| s.items.len()).unwrap_or(0);
            let mut collapse = false;
            let mut can_drag = false;
            {
                let mut sel = f.sel.borrow_mut();
                sel.retain(n);
                if k >= n {
                    sel.clear();
                } else if shift {
                    sel.extend_to(k);
                    can_drag = sel.contains(k);
                } else if ctrl {
                    sel.toggle(k);
                    can_drag = sel.contains(k);
                } else if sel.contains(k) {
                    // keep a multi-selection intact at mouse-down so the whole selection can be dragged; an ordinary
                    // click without a drag collapses it on mouse-up
                    collapse = sel.items.len() > 1;
                    can_drag = true;
                } else {
                    sel.select_only(k);
                    can_drag = true;
                }
            }
            changed.push(f.hwnd.get());
            if can_drag {
                pending = Some(ItemDrag { fence: i, item: k, start_x: 0, start_y: 0, dragging: false, collapse_on_up: collapse, target: None });
            }
        }
    }
    invalidate_hwnds(&changed);
    pending
}

/// Ctrl+A: select every item of this fence's active sheet and clear selections in other fences.
fn select_all_items(i: usize) {
    let mut changed = vec![];
    if let Ok(mut fences) = FENCES.lock() {
        for (j, f) in fences.iter_mut().enumerate() {
            let mut sel = f.sel.borrow_mut();
            if j == i { sel.select_all(f.sheets.get(f.active).map(|s| s.items.len()).unwrap_or(0)); }
            else if !sel.items.is_empty() { sel.clear(); }
            if !sel.items.is_empty() || j == i { changed.push(f.hwnd.get()); }
        }
    }
    invalidate_hwnds(&changed);
}

/// Opens each selected item, in display order. Used by Enter and by the Open entry of the multi-selection menu.
fn open_items(h: HWND, i: usize, indices: &[usize]) {
    let targets: Vec<(PathBuf, bool)> = FENCES.lock().ok().and_then(|f| {
        let f = f.get(i)?;
        let s = f.sheets.get(f.active)?;
        Some(indices.iter().filter_map(|&k| {
            let name = s.items.get(k)?;
            let path = item_path(s, name);
            let is_dir = path.is_dir();
            Some((path, is_dir))
        }).collect())
    }).unwrap_or_default();
    for (path, is_dir) in targets { unsafe { activate(h, path, is_dir); } }
}

/// Pure: removes each selected index once from an items list, in descending order so earlier indices stay valid.
fn release_names(items: &mut Vec<String>, indices: &[usize]) -> usize {
    let mut wanted = indices.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    let mut removed = 0usize;
    for k in wanted.into_iter().rev() {
        if k < items.len() { items.remove(k); removed += 1; }
    }
    removed
}

/// Releases selected names from the active items sheet. Their files never left the desktop folder, so removing the
/// names from the fence makes the icons reappear on the desktop. Folder mirrors are left untouched.
fn release_items(h: HWND, i: usize, indices: &[usize]) -> bool {
    let mut removed = 0usize;
    if let Ok(mut fences) = FENCES.lock() {
        if let Some(f) = fences.get_mut(i) {
            let active = f.active;
            if let Some(s) = f.sheets.get_mut(active).filter(|s| s.dir().is_none()) {
                removed = release_names(&mut s.items, indices);
            }
            if removed > 0 { f.sel.borrow_mut().clear(); }
        }
    }
    if removed > 0 {
        save();
        unsafe { InvalidateRect(h, ptr::null(), 0); reload_desktop(h); }
    }
    removed > 0
}

// ---------- showing ----------

/// Called once the desktop window exists: shows the saved fences (and reads their file the first time).
pub(super) fn load_and_show(h: HWND) {
    if !LOADED.swap(true, Relaxed) {
        let text = fs::read_to_string(file()).unwrap_or_default();
        let fences = load_text(&text);
        if let Ok(mut f) = FENCES.lock() { *f = fences; }
        save(); // normalize: a fresh install writes an empty file, so a later first save has something to grow from
    }
    refresh_folder_sheets(); // a mirror sheet's items are a runtime cache of its saved folder; fill it before painting
    prune_missing_item_members();
    let idxs: Vec<usize> = FENCES.lock().map(|f| (0..f.len()).collect()).unwrap_or_default();
    for i in idxs { show(h, i); }
}

/// The background menu's "New fence": an empty items sheet near the pointer.
pub(super) fn create(h: HWND, at: Option<Option<POINT>>) {
    let n = FENCES.lock().map(|f| f.len()).unwrap_or(0);
    let mut pt = at.flatten().unwrap_or(POINT { x: sc(160), y: sc(120) });
    unsafe { ScreenToClient(h, &mut pt) };
    let (fw, fh) = (sc(320), sc(260));
    let title = t!("收纳格", "Fence", ja: "収納", pt: "Cerca", zh: "收纳格", es: "Valla", de: "Fence", fr: "Fence", tr: "Çit", tw: "收納格", ko: "펜스").to_string();
    let fence = Fence { sheets: vec![Sheet::new(&format!("{title} {}", n + 1))], active: 0, x: pt.x, y: pt.y, w: fw, h: fh, hwnd: std::cell::Cell::new(0), sel: std::cell::RefCell::new(Selection::default()) };
    if let Ok(mut f) = FENCES.lock() { f.push(fence); }
    let i = FENCES.lock().map(|f| f.len() - 1).unwrap_or(0);
    show(h, i);
    save();
}

fn show(h: HWND, i: usize) {
    register_class();
    let (fx, fy, fw, fh, title) = FENCES.lock().map(|f| {
        let f = &f[i];
        (f.x, f.y, f.w, f.h, format!("fence {i}"))
    }).unwrap_or((0, 0, 0, 0, String::new()));
    let inst = unsafe { GetModuleHandleW(ptr::null()) };
    // an owned popup, not a child: the owner contract keeps the fence above the desktop (whose own reloads raise the
    // full-screen icon list and would fight a sibling) and below every normal application window, like Fences does.
    // Layered: the body's alpha follows the bar's opacity. Activatable: the inline rename box needs the keyboard,
    // and a WS_EX_NOACTIVATE host loses the focus the moment the box takes it.
    let hwnd = unsafe {
        CreateWindowExW(WS_EX_LAYERED, w("WinRustFence").as_ptr(), w(&title).as_ptr(), WS_POPUP | WS_VISIBLE,
            fx, fy, fw, fh, h, ptr::null_mut(), inst, ptr::null())
    };
    if !hwnd.is_null() {
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, i as isize) };
        lower_fence(hwnd);
        register_drop(hwnd as isize, i);
        if let Ok(f) = FENCES.lock() { if let Some(f) = f.get(i) { f.hwnd.set(hwnd as isize); } }
        apply_opacity(hwnd);
    }
}

/// The bar's opacity reaches the fence through its own paint (the body's alpha), so a change just repaints it.
pub(super) fn apply_opacity(hwnd: HWND) {
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}

/// Every fence takes the bar's current opacity and colour: the desktop's 2 s tick calls it.
pub(super) fn refresh_look() {
    refresh_folder_sheets(); // mapped folders also pick up added/removed files on this periodic refresh
    prune_missing_item_members(); // Shell delete/cut/rename from an item menu removes or renames the real desktop file
    let hwnds: Vec<isize> = FENCES.lock().map(|f| f.iter().map(|f| f.hwnd.get()).collect()).unwrap_or_default();
    for hwnd in hwnds { if hwnd != 0 { lower_fence(hwnd as *mut _); apply_opacity(hwnd as *mut _); unsafe { InvalidateRect(hwnd as *mut _, ptr::null(), 0) }; } }
}

// (the former self-probe on the 2 s timer is gone: the UI thread probing itself proved nothing; the independent
// watchdog thread below is the real hang detector)

fn register_class() {
    if CLASS.swap(true, Relaxed) { return; }
    let cls = w("WinRustFence"); // the wide name must outlive the class registration
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_DBLCLKS, // without it a second click within the double-click time never becomes WM_LBUTTONDBLCLK
        lpfnWndProc: Some(fence_proc),
        hInstance: unsafe { GetModuleHandleW(ptr::null()) },
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        lpszClassName: cls.as_ptr(),
        ..unsafe { std::mem::zeroed() }
    };
    unsafe { RegisterClassExW(&wc) };
}

/// Tells the desktop to relist its rows (a fence took or gave back names). The fence is an owned popup: the
/// message goes to its owner, the desktop window.
fn reload_desktop(h: HWND) { unsafe { let owner = GetWindow(h, GW_OWNER); if !owner.is_null() { let _ = PostMessageW(owner, WM_DESKCHANGED, 0, 0); } } }

// ---------- layout ----------

/// The place of item `i` of the sheet shown at `w` wide, icons view: (x, y, cell_w, cell_h) of its cell.
/// The place of item `i` of the sheet shown at `w` wide, icons view: (x, y, cell_w, cell_h) of its cell. The cell
/// is the desktop's own for the sheet's preset (icon + the room its label needs), so a fence spaces its icons
/// exactly like the desktop does.
fn icon_slot(i: usize, w: i32, scale: u32) -> (i32, i32, i32, i32) {
    let (_, cw, ch) = crate::desk_metrics::desktop_metrics(scale);
    let (cw, ch) = (sc(cw).max(1), sc(ch).max(1));
    let cols = ((w - PAD * 2) / cw).max(1);
    ((i as i32 % cols) * cw + PAD, (i as i32 / cols) * ch + PAD + title_h(), cw, ch)
}

/// The row of item `i` of the sheet, list view: its y and height.
fn list_slot(i: usize) -> (i32, i32) { (PAD + title_h() + i as i32 * sc(ROW), sc(ROW)) }

/// The width of a sheet tab in the title bar (the same rule for painting and for hit testing).
fn tab_width(_k: usize) -> i32 { sc(64).min(ui::sc(64) + 24) }

/// The left edge of the "+" button after `sheets` tabs, in client pixels.
fn plus_left(sheets: usize) -> i32 {
    sc(TITLE_INSET) + (0..sheets).map(|k| tab_width(k) + sc(TAB_GAP)).sum::<i32>()
}

/// The narrowest fence that shows every tab and the "+" button plus a blank drag handle after "+", one more "+"-width
/// of title bar. The right inset is at least one grip wide, so neither "+" nor the trailing move space falls into the
/// right-edge resize zone when the fence is at its minimum width.
fn min_fence_width(sheets: usize) -> i32 {
    plus_left(sheets) + sc(PLUS_W) + sc(PLUS_TRAILING_GAP) + sc(EDGE).max(6).max(sc(TITLE_INSET))
}

/// The non-client code for a borderless fence: each side resizes only along its own axis, only a corner is diagonal,
/// and everything else (the tabs' blank title-bar area included) stays client area for the fence's own handling.
/// `screen` is the cursor position from WM_NCHITTEST and `origin` the client area's screen origin.
fn fence_hit_test(screen: POINT, origin: POINT, w: i32, h: i32, edge: i32) -> u32 {
    let x = screen.x - origin.x;
    let y = screen.y - origin.y;
    let (left, right) = (x < edge, x >= w - edge);
    let (top, bottom) = (y < edge, y >= h - edge);
    match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => HTCLIENT,
    }
}

/// Widens a fence whose tabs no longer fit (a new sheet, a merged sheet or a narrow saved width). The stored width
/// follows the window at once, so saving and the live layout agree.
fn fit_min_width(h: HWND, i: usize) {
    let grown = FENCES.lock().ok().and_then(|mut f| {
        let f = f.get_mut(i)?;
        let w = min_fence_width(f.sheets.len());
        if f.w >= w { return None; }
        f.w = w;
        Some((w, f.h))
    });
    let Some((w, ht)) = grown else { return };
    unsafe { SetWindowPos(h, ptr::null_mut(), 0, 0, w, ht, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

/// The insertion slot for a title-bar pointer position: before the first tab whose centre lies to its right.
fn tab_insert_slot(x: i32, sheets: usize) -> usize {
    let gap = sc(TAB_GAP);
    (0..sheets).take_while(|&k| x > sc(TITLE_INSET) + k as i32 * (tab_width(k) + gap) + tab_width(k) / 2).count()
}

/// The centre line of the gap before tab `slot` (0 = before the first, `sheets` = after the last, before "+").
fn tab_marker_x(slot: usize) -> i32 {
    sc(TITLE_INSET) + slot as i32 * (tab_width(0) + sc(TAB_GAP)) - sc(TAB_GAP) / 2
}

/// A tab click becomes a drag only after the system's drag threshold; smaller jitter stays a click.
fn drag_passed(dx: i32, dy: i32, threshold_x: i32, threshold_y: i32) -> bool {
    dx.abs() > threshold_x || dy.abs() > threshold_y
}

/// The final index of a reorder from `from` when the pointer showed insertion slot `slot` among the original tabs.
/// None means it would land where it already is (a click or a wiggle beside the same tab).
fn reorder_index(from: usize, slot: usize) -> Option<usize> {
    let to = if slot > from { slot - 1 } else { slot };
    (to != from).then_some(to)
}

/// Moves one sheet into `dst_f` at final index `at`, or reorders it when source and destination are the same fence.
/// Cross-fence moves follow the active tab to the dropped sheet; the source activates its neighbour at the gap, and
/// an emptied source fence is removed (its window handle is returned for the caller to destroy). None = no-op.
fn move_sheet(fences: &mut Vec<Fence>, src_f: usize, src_s: usize, dst_f: usize, at: usize) -> Option<SheetMove> {
    if src_f >= fences.len() || dst_f >= fences.len() || src_s >= fences[src_f].sheets.len() { return None; }
    if src_f == dst_f {
        let n = fences[src_f].sheets.len();
        if at >= n || at == src_s { return None; }
        let sheet = fences[src_f].sheets.remove(src_s);
        let f = &mut fences[src_f];
        f.sheets.insert(at, sheet);
        f.active = at;
        f.sel.borrow_mut().clear();
        return Some(SheetMove { target: src_f, at, removed_hwnd: 0 });
    }
    if fences[dst_f].sheets.len() >= MAX_SHEETS { return None; }
    let at = at.min(fences[dst_f].sheets.len());
    let sheet = fences[src_f].sheets.remove(src_s);
    if fences[src_f].sheets.is_empty() {
        let removed = fences.remove(src_f);
        let target = if dst_f > src_f { dst_f - 1 } else { dst_f };
        let f = &mut fences[target];
        f.sheets.insert(at, sheet);
        f.active = at;
        f.sel.borrow_mut().clear();
        Some(SheetMove { target, at, removed_hwnd: removed.hwnd.get() })
    } else {
        let src = &mut fences[src_f];
        src.active = src_s.min(src.sheets.len() - 1);
        src.sel.borrow_mut().clear();
        let dst = &mut fences[dst_f];
        dst.sheets.insert(at, sheet);
        dst.active = at;
        dst.sel.borrow_mut().clear();
        Some(SheetMove { target: dst_f, at, removed_hwnd: 0 })
    }
}

/// Appends every sheet of `src_f` to `dst_f` for a whole-fence merge. The capacity check happens before anything is
/// taken: if the combined fence would exceed `MAX_SHEETS`, both fences stay byte-for-byte unchanged and false is
/// returned. On success the source is left without sheets for the caller to destroy; the target activates the last
/// appended sheet.
fn merge_all_sheets(fences: &mut [Fence], src_f: usize, dst_f: usize) -> bool {
    if src_f == dst_f || src_f >= fences.len() || dst_f >= fences.len() { return false; }
    let (Some(total), false) = (fences[src_f].sheets.len().checked_add(fences[dst_f].sheets.len()), fences[src_f].sheets.is_empty()) else { return false; };
    if total > MAX_SHEETS { return false; }
    let moved = {
        let src = &mut fences[src_f];
        src.active = 0;
        src.sel.borrow_mut().clear();
        std::mem::take(&mut src.sheets)
    };
    let dst = &mut fences[dst_f];
    dst.sheets.extend(moved);
    dst.active = dst.sheets.len() - 1;
    dst.sel.borrow_mut().clear();
    true
}

/// Takes sheet `src_s` out of `src_f` into a new one-sheet fence at the given rectangle (the last entry of `fences`).
/// The source stays on the neighbour that took the gap; a single-sheet fence cannot be torn further. None = unchanged.
fn detach_sheet_at(fences: &mut Vec<Fence>, src_f: usize, src_s: usize, x: i32, y: i32, w: i32, h: i32) -> Option<usize> {
    let src = fences.get_mut(src_f)?;
    if src.sheets.len() <= 1 || src_s >= src.sheets.len() { return None; }
    let sheet = src.sheets.remove(src_s);
    src.active = src_s.min(src.sheets.len() - 1);
    src.sel.borrow_mut().clear();
    fences.push(Fence { sheets: vec![sheet], active: 0, x, y, w, h, hwnd: std::cell::Cell::new(0), sel: std::cell::RefCell::new(Selection::default()) });
    Some(fences.len() - 1)
}

/// Places a fence torn off at the pointer fully inside the desktop rectangle, keeping the grabbed tab under it.
fn detached_position(want_x: i32, want_y: i32, w: i32, h: i32, left: i32, top: i32, right: i32, bottom: i32) -> (i32, i32) {
    (want_x.clamp(left, (right - w).max(left)), want_y.clamp(top, (bottom - h).max(top)))
}

/// The item under a client point, icons or list view, or None on the background. `n` items are laid out.
fn item_at(pt: POINT, sh: &Sheet, w: i32, n: usize) -> Option<usize> {
    if pt.y < PAD + title_h() { return None; }
    for i in 0..n {
        let (x, y, cw, ch) = match sh.view {
            View::Icons => icon_slot(i, w, sh.scale),
            View::List => (PAD, list_slot(i).0, w - PAD * 2, list_slot(i).1),
        };
        if pt.x >= x && pt.x < x + cw && pt.y >= y && pt.y < y + ch { return Some(i); }
    }
    None
}

/// Items whose laid-out cell intersects the rectangle dragged from `start` to `end` in fence-client pixels. The
/// rectangle is normalized, so dragging in any direction works; an empty or one-dimensional drag selects nothing.
fn marquee_hits(sheet: &Sheet, client_width: i32, start: POINT, end: POINT) -> Vec<usize> {
    let (l, r) = (start.x.min(end.x), start.x.max(end.x));
    let (t, b) = (start.y.min(end.y), start.y.max(end.y));
    if l == r || t == b { return vec![]; }
    let mut hits = vec![];
    for k in 0..sheet.items.len() {
        let (x, y, cw, ch) = match sheet.view {
            View::Icons => icon_slot(k, client_width, sheet.scale),
            View::List => (PAD, list_slot(k).0, client_width - PAD * 2, list_slot(k).1),
        };
        if x < r && x + cw > l && y < b && y + ch > t { hits.push(k); }
    }
    hits
}

/// The final cell index a dragged icon targets at client point `pt` in the active sheet. Icons view maps the floor
/// grid cell (including empty trailing cells, clamped to the last occupied index); list view maps the row. The title
/// strip is not a drop target. None when the sheet is empty or the pointer is above the items.
fn item_drop_index(sheet: &Sheet, client_width: i32, pt: POINT, n: usize) -> Option<usize> {
    if n == 0 || pt.y < PAD + title_h() { return None; }
    let raw = match sheet.view {
        View::Icons => {
            let (_, cw, ch) = crate::desk_metrics::desktop_metrics(sheet.scale);
            let (cw, ch) = (sc(cw).max(1), sc(ch).max(1));
            let cols = ((client_width - PAD * 2) / cw).max(1);
            let col = ((pt.x - PAD).max(0) / cw).min(cols - 1);
            let row = ((pt.y - (PAD + title_h())) / ch).max(0);
            row * cols + col
        }
        View::List => ((pt.y - (PAD + title_h())).max(0) / sc(ROW).max(1)).max(0),
    };
    Some((raw.max(0) as usize).min(n - 1))
}

/// Moves the selected items (kept in their display order) so the first lands at final index `target`. Removing the
/// selection first shortens the list, so `target` is clamped to the remaining list length. `target` must be an
/// unselected item: dropping onto the dragged selection itself is a no-op. Returns the selection's new indices.
fn reorder_selected_items(items: &mut Vec<String>, selected: &[usize], target: usize) -> Option<Vec<usize>> {
    let mut wanted: Vec<usize> = selected.iter().copied().filter(|&k| k < items.len()).collect();
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.is_empty() || target >= items.len() || wanted.contains(&target) { return None; }
    let moved: Vec<String> = wanted.iter().map(|&k| items[k].clone()).collect();
    for &k in wanted.iter().rev() { items.remove(k); }
    let at = target.min(items.len());
    let count = moved.len();
    let tail = items.split_off(at);
    items.extend(moved);
    items.extend(tail);
    Some((at..at + count).collect())
}

/// Generated title of a blank items sheet at 1-based tab position `n`, shared by "+", the New sheet menu item and
/// conversion of a folder mirror back to an ordinary storage sheet.
fn default_sheet_title(n: usize) -> String { format!("{} {}", t!("收纳格", "Fence", tw: "收納格"), n) }

/// Default tab title for a newly mapped folder: its own final path component (e.g. `项目资料`), so the mirror is
/// recognizable without the user renaming the blank sheet first. Drive roots have no file name and keep the title.
fn folder_sheet_title(folder: &Path) -> Option<String> {
    folder.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| !n.is_empty())
}

/// Reads a mirrored folder's direct children for its sheet. `std::fs::read_dir` follows the sync-root / reparse paths
/// used by OneDrive and lists cloud-placeholder names without downloading file contents. Names are sorted
/// case-insensitively so the wall does not reshuffle between enumerations. None on an unavailable folder: the caller
/// keeps its last successfully loaded names.
fn folder_names(folder: &Path) -> Option<Vec<String>> {
    let rd = fs::read_dir(folder).ok()?;
    let mut names: Vec<String> = rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));
    Some(names)
}

/// Reconciles a live folder listing with the sheet's remembered display order: members still present keep their
/// positions (including a manual drag or menu sort), names that disappeared are dropped, and newly created files are
/// appended in the folder's case-insensitive name order.
fn merge_folder_order(existing: &[String], current_alpha: &[String]) -> Vec<String> {
    let known: std::collections::HashSet<&str> = current_alpha.iter().map(String::as_str).collect();
    let mut order: Vec<String> = existing.iter().filter(|n| known.contains(n.as_str())).cloned().collect();
    for name in current_alpha { if !order.contains(name) { order.push(name.clone()); } }
    order
}

/// Refreshes one folder-backed sheet's runtime item list from disk while preserving the remembered relative order.
/// True when the visible membership or order changed.
fn refresh_sheet_folder(sheet: &mut Sheet) -> bool {
    let Some(folder) = sheet.folder.clone() else { return false };
    let Some(current) = folder_names(&folder) else { return false };
    let names = merge_folder_order(&sheet.items, &current);
    if sheet.items == names { return false; }
    sheet.items = names;
    true
}

/// Re-enumerates every mirrored folder on the UI thread. Called before saved fences are shown, right after choosing a
/// folder, and from the desktop's existing periodic look refresh so added/removed files appear without remapping.
fn refresh_folder_sheets() {
    let mut changed = vec![];
    if let Ok(mut fences) = FENCES.lock() {
        for f in fences.iter_mut() {
            let mut dirty = false;
            let mut active_changed = false;
            for (k, sh) in f.sheets.iter_mut().enumerate() {
                if sh.folder.is_none() { continue; }
                if refresh_sheet_folder(sh) {
                    dirty = true;
                    if k == f.active { active_changed = true; }
                }
            }
            if active_changed { f.sel.borrow_mut().clear(); }
            if dirty { changed.push(f.hwnd.get()); }
        }
    }
    invalidate_hwnds(&changed);
}

/// Drops item-sheet members whose real desktop file no longer exists (deleted, cut/moved or renamed through a Shell
/// menu opened from the fence). They were only references, so keeping a ghost icon after a successful Shell verb
/// would misrepresent the filesystem. The timer reconciles shortly after the Shell's asynchronous verb completes.
fn prune_missing_item_members() {
    let dirs: Vec<PathBuf> = sh::desktop_dirs();
    if dirs.is_empty() { return; }
    let mut changed = vec![];
    if let Ok(mut fences) = FENCES.lock() {
        for f in fences.iter_mut() {
            let mut dirty = false;
            let mut active_changed = false;
            for (k, sh) in f.sheets.iter_mut().enumerate() {
                if sh.folder.is_some() { continue; }
                let before = sh.items.len();
                sh.items.retain(|name| dirs.iter().any(|d| d.join(name).exists()));
                if sh.items.len() != before {
                    dirty = true;
                    if k == f.active { active_changed = true; }
                }
            }
            if active_changed { f.sel.borrow_mut().clear(); }
            if dirty { changed.push(f.hwnd.get()); }
        }
    }
    invalidate_hwnds(&changed);
}

/// Sorts a sheet's items in place with the same `listing::sort_rows` rules and real file metadata as the desktop's
/// right-click "Sort icons by …" commands: folders first, ascending, by name / modification time / size. For mirrors
/// this starts from the live folder metadata; for storage sheets from the real desktop files. True when order changed.
fn sort_sheet_items(sheet: &mut Sheet, col: usize) -> bool {
    if sheet.items.len() < 2 { return false; }
    let before = sheet.items.clone();
    let mut rows: Vec<Row> = sheet.items.iter().map(|name| {
        let md = fs::metadata(item_path(sheet, name)).ok();
        let dir = md.as_ref().is_some_and(|m| m.is_dir());
        let size = if dir { SIZE_UNKNOWN } else { md.as_ref().map_or(0, |m| m.len()) };
        let time = md.as_ref().map_or(0, |m| m.last_write_time());
        Row { name: name.clone(), dir, size, time, icon: -1, thumb: -2, hdr: false, grp: -1 }
    }).collect();
    crate::listing::sort_rows(&mut rows, col, true, false);
    sheet.items = rows.into_iter().map(|r| r.name).collect();
    let changed = sheet.items != before;
    // A sort that produced no movement still materializes the chosen order for a mirror whose runtime list had not
    // yet been persisted; the caller saves on any successful invocation below.
    changed
}

/// The real path of an item name: a folder sheet's folder, else the first desktop folder (the user's, then the
/// public one) that holds the name — the listing merges both, so a fence may hold either kind.
fn item_path(sheet: &Sheet, name: &str) -> PathBuf {
    if let Some(d) = sheet.dir() { return d.join(name); }
    let dirs = sh::desktop_dirs();
    for d in &dirs { let p = d.join(name); if p.exists() { return p; } }
    dirs.first().map_or_else(|| PathBuf::from(name), |d| d.join(name))
}

// ---------- painting ----------

/// The fence's colours follow the bar: the bar's background colour and the bar's opacity. The sheet tabs sit on it
/// with a lifted tint (grey on a dark bar, white on a light one) so they read against the body; the text is the
/// theme's own text colour, which is white in dark mode and black in light mode.
struct Colors { body: u32, tab: u32, tab_active: u32, accent: u32, text: u32, dim: u32, line: u32, dark: bool }

fn colors() -> Colors {
    let p = style::pal();
    // luminance of the bar colour: below half is a dark bar
    let dark = luminance(p.bg) < 0.5;
    let lift = if dark { style::mix(p.bg, 0xFFFFFF, 0.10) } else { style::mix(p.bg, 0x000000, 0.08) };
    let lift_active = if dark { style::mix(p.bg, 0xFFFFFF, 0.20) } else { style::mix(p.bg, 0x000000, 0.16) };
    Colors {
        body: p.bg,
        tab: lift,
        tab_active: lift_active,
        accent: p.accent,
        text: p.text,
        dim: p.dim,
        line: if dark { style::mix(p.bg, 0xFFFFFF, 0.16) } else { style::mix(p.bg, 0x000000, 0.14) },
        dark,
    }
}

/// The inline name box reads as a recessed field: the active tab's tint pulled back toward the body, with an accent ring.
fn rename_bg(c: &Colors) -> u32 { style::mix(c.tab_active, c.body, 0.35) }

/// Relative luminance of a COLORREF (0..1), the simple perceived-brightness weight.
fn luminance(c: u32) -> f32 {
    let (r, g, b) = (c & 255, (c >> 8) & 255, (c >> 16) & 255);
    (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0
}

/// The fence's compositor. A layered window shows one premultiplied ARGB surface; everything is composed into a
/// `Vec<u32>` here (straight alpha) and premultiplied at the end, because GDI+ drawing onto a DC loses the alpha
/// channel (it composites against the black behind). Shapes are filled by hand with their alpha; text and icons are
/// drawn by GDI+ onto a scratch surface each, read back, and source-over blended.
struct Surface { w: i32, h: i32, px: Vec<u32> }

impl Surface {
    fn new(w: i32, h: i32) -> Surface { Surface { w, h, px: vec![0; (w.max(1) * h.max(1)) as usize] } }

    /// Source-over of a straight-alpha colour onto the buffer, inside a rounded rect `r` (rad 0 = square).
    fn fill_round(&mut self, r: RECT, argb: u32, rad: i32) {
        let (l, t, rr, b) = (r.left.max(0), r.top.max(0), r.right.min(self.w), r.bottom.min(self.h));
        if rr <= l || b <= t { return; }
        let d = (rad as f32).min((rr - l) as f32).min((b - t) as f32);
        let (sa, sr, sg, sb) = ((argb >> 24) & 255, (argb >> 16) & 255, (argb >> 8) & 255, argb & 255);
        for y in t..b {
            for x in l..rr {
                if d > 0.0 {
                    // the four corner circles
                    let (xf, yf) = ((x as f32) + 0.5, (y as f32) + 0.5);
                    let (lt, rt, tt, bt) = ((l as f32) + d / 2.0, (rr as f32) - d / 2.0, (t as f32) + d / 2.0, (b as f32) - d / 2.0);
                    let (cx, cy) = if xf < lt && yf < tt { (lt, tt) }
                        else if xf > rt && yf < tt { (rt, tt) }
                        else if xf < lt && yf > bt { (lt, bt) }
                        else if xf > rt && yf > bt { (rt, bt) }
                        else { (-1.0, -1.0) };
                    if cx >= 0.0 && (xf - cx).powi(2) + (yf - cy).powi(2) > (d / 2.0).powi(2) { continue; }
                }
                self.blend(x, y, sa, sr, sg, sb);
            }
        }
    }

    #[inline]
    fn blend(&mut self, x: i32, y: i32, sa: u32, sr: u32, sg: u32, sb: u32) {
        let k = (y * self.w + x) as usize;
        let d = self.px[k];
        let da = (d >> 24) & 255;
        let oa = sa + da * (255 - sa) / 255;
        if oa == 0 { self.px[k] = 0; return; }
        let mix = |s: u32, d: u32| if sa == 255 { s } else { (s * sa + d * da * (255 - sa) / 255) / oa };
        self.px[k] = (oa << 24) | (mix(sr, (d >> 16) & 255) << 16) | (mix(sg, (d >> 8) & 255) << 8) | mix(sb, d & 255);
    }

    /// Source-over a straight-alpha scratch surface (read back from a GDI+ bitmap) at (x0, y0).
    fn over(&mut self, scratch: &[u32], sw: i32, sh: i32, x0: i32, y0: i32) {
        for sy in 0..sh {
            let y = y0 + sy;
            if y < 0 || y >= self.h { continue; }
            for sx in 0..sw {
                let x = x0 + sx;
                if x < 0 || x >= self.w { continue; }
                let s = scratch[(sy * sw + sx) as usize];
                let sa = (s >> 24) & 255;
                if sa == 0 { continue; }
                self.blend(x, y, sa, (s >> 16) & 255, (s >> 8) & 255, s & 255);
            }
        }
    }

    /// Premultiplies the buffer in place for UpdateLayeredWindow.
    fn premultiply(&mut self) {
        for p in self.px.iter_mut() {
            let v = *p;
            let a = (v >> 24) & 255;
            if a == 255 || a == 0 { continue; }
            let f = |c: u32| (c * a + 127) / 255;
            *p = (a << 24) | (f((v >> 16) & 255) << 16) | (f((v >> 8) & 255) << 8) | f(v & 255);
        }
    }
}

/// A GDI+ scratch surface: a 32-bit DIB section with a memory DC, read back as straight alpha pixels.
struct Scratch { dc: HDC, bmp: HBITMAP, bits: *mut std::ffi::c_void, w: i32, h: i32, old: HGDIOBJ }

impl Scratch {
    unsafe fn new(w: i32, h: i32) -> Option<Scratch> {
        unsafe {
        let (w, h) = (w.max(1), h.max(1));
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        let bmp = CreateDIBSection(ptr::null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        if bmp.is_null() || bits.is_null() { return None; }
        let screen = GetDC(ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        ReleaseDC(ptr::null_mut(), screen);
        let old = SelectObject(dc, bmp);
        std::ptr::write_bytes(bits as *mut u32, 0, (w * h) as usize);
        Some(Scratch { dc, bmp, bits, w, h, old })
        }
    }

    unsafe fn pixels(&self) -> Vec<u32> {
        unsafe { std::slice::from_raw_parts(self.bits as *const u32, (self.w * self.h) as usize).to_vec() }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        unsafe { SelectObject(self.dc, self.old); DeleteDC(self.dc); DeleteObject(self.bmp); }
    }
}

/// Decodes the signed client x/y packed into a mouse message's lParam. Both halves must be extracted independently.
fn mouse_point(lp: LPARAM) -> POINT { POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 } }

/// Keeps a fence just above its desktop owner but below every ordinary application window. An owned popup can be
/// raised by activation/focus on its own. `HWND_BOTTOM` joins the owner's z-order group, so it must NOT be combined
/// with `SWP_NOOWNERZORDER`: that placed the popup below the desktop and made it disappear. Windows needs a second
/// pass when the popup was previously below its owner; verify the adjacency and retry until the desktop is next below.
fn lower_fence(h: HWND) {
    unsafe {
        let owner = GetWindow(h, GW_OWNER);
        for _ in 0..2 {
            let _ = SetWindowPos(h, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if !owner.is_null() && GetWindow(h, GW_HWNDNEXT) == owner { break; }
        }
    }
}

/// Paints the fence: body and tabs at the bar's opacity, text and icons opaque with a shadow, through the compositor.
unsafe fn paint(h: HWND, i: usize) {
    unsafe {
    let c = colors();
    let drag = SHEET_DRAG.lock().ok().and_then(|d| *d).filter(|d| d.dragging);
    let marquee = MARQUEE.lock().ok().and_then(|m| *m).filter(|m| m.fence == i);
    let Ok(mut f) = FENCES.lock() else { return };
    let Some(f) = f.get_mut(i) else { return };
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(h, &mut rc);
    let (wd, ht) = ((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1));
    let alpha = style::bar_opacity();
    let body_a = ((alpha as u32 * 255) / 100) as u8;
    // a body at zero opacity still must take the mouse: a floor keeps the window hit-testable
    let hit_a = if body_a == 0 { 1 } else { body_a };
    let mut surf = Surface::new(wd, ht);
    let title_h = title_h();
    surf.fill_round(RECT { left: 0, top: 0, right: wd, bottom: ht }, desk_icons::argb(hit_a, c.body), sc(8));
    let a_of = |colorref: u32| desk_icons::argb(body_a, colorref);
    // the title bar: a sheet tab per sheet on a lifted tint, the active one lighter still, "+" for a new sheet
    let mut tab = RECT { left: sc(TITLE_INSET), top: sc(4), right: 0, bottom: title_h - sc(4) };
    for k in 0..f.sheets.len() {
        tab.right = tab.left + tab_width(k);
        // the tab being dragged stays as a faint placeholder at its origin until it is dropped
        let picked = drag.is_some_and(|d| d.fence == i && d.from == k);
        let tint = if k == f.active { c.tab_active } else { c.tab };
        let fill = if picked { desk_icons::argb((body_a / 4).max(1), tint) } else { a_of(tint) };
        surf.fill_round(tab, fill, sc(4));
        tab.left = tab.right + sc(TAB_GAP);
    }
    // while a sheet is dragged over a fence, an accent caret marks the gap where it will be inserted
    if let Some(SheetDrop::Fence { fence, slot }) = drag.and_then(|d| d.target) {
        if fence == i {
            let mw = sc(2).max(2);
            let x = tab_marker_x(slot);
            let marker = RECT { left: x - mw / 2, top: sc(4), right: x - mw / 2 + mw, bottom: title_h - sc(4) };
            surf.fill_round(marker, desk_icons::argb(255, c.accent), mw);
        }
    }
    let line = RECT { left: 0, top: title_h - sc(1), right: wd, bottom: title_h };
    surf.fill_round(line, a_of(c.line), 0);

    // texts and icons: each on a scratch surface, composed opaque with a soft shadow
    let text_at = |surf: &mut Surface, s: &str, r: RECT, colorref: u32, left: bool| {
        let (tw, th) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        if let Some(sc_) = Scratch::new(tw + sc(2), th + sc(2)) {
            draw_text_gp(sc_.dc, s, RECT { left: sc(1), top: sc(1), right: tw + sc(1), bottom: th + sc(1) }, colorref, left);
            let px = sc_.pixels();
            drop(sc_);
            let shadow: Vec<u32> = px.iter().map(|p| { let a = (p >> 24) & 255; (a / 2) << 24 }).collect();
            for (dx, dy) in [(1, 1), (-1, 1), (1, -1), (-1, -1), (0, 1), (0, -1), (1, 0), (-1, 0)] { surf.over(&shadow, tw + sc(2), th + sc(2), r.left - sc(1) + dx, r.top - sc(1) + dy); }
            surf.over(&px, tw + sc(2), th + sc(2), r.left - sc(1), r.top - sc(1));
        }
    };
    let mut tab = RECT { left: sc(TITLE_INSET), top: sc(4), right: 0, bottom: title_h - sc(4) };
    for (k, sh) in f.sheets.iter().enumerate() {
        tab.right = tab.left + tab_width(k);
        let picked = drag.is_some_and(|d| d.fence == i && d.from == k);
        text_at(&mut surf, &sh.title, tab, if picked { c.dim } else { c.text }, false);
        tab.left = tab.right + sc(TAB_GAP);
    }
    tab.right = tab.left + sc(PLUS_W);
    text_at(&mut surf, "+", tab, c.text, false);

    let selected = f.sel.borrow().items.clone();
    let item_drag = ITEM_DRAG.lock().ok().and_then(|d| *d).filter(|d| d.dragging && d.fence == i);
    let releasing = item_drag.is_some();
    let drop_target = item_drag.and_then(|d| d.target);
    let Some(sh) = f.sheets.get_mut(f.active) else { return };
    let big = sh.view == View::Icons;
    let n = sh.items.len();
    let sel_fill = if c.dark { style::mix(c.body, 0xFFFFFF, 0.14) } else { style::mix(c.body, 0x000000, 0.10) };
    for k in 0..n {
        let (x, y, cw, ch) = match sh.view {
            View::Icons => icon_slot(k, rc.right, sh.scale),
            View::List => (PAD, list_slot(k).0, rc.right - PAD * 2, list_slot(k).1),
        };
        if drop_target == Some(k) {
            // destination cell for a manual drag within this sheet: accent wash behind the existing icon
            surf.fill_round(RECT { left: x, top: y, right: x + cw, bottom: y + ch }, desk_icons::argb((body_a / 3).max(36), c.accent), sc(4));
        }
        if selected.contains(&k) {
            // while dragging, dim the selection as feedback that it is picked up (for reorder or desktop release)
            let fill = if releasing { desk_icons::argb((body_a / 4).max(1), sel_fill) } else { a_of(sel_fill) };
            surf.fill_round(RECT { left: x, top: y, right: x + cw, bottom: y + ch }, fill, sc(4));
        }
        let Some(name) = sh.items.get(k) else { continue };
        let path = item_path(sh, name);
        let key = path.to_string_lossy().into_owned();
        let mut idx = ICONS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| *k == key).map(|(_, v)| *v).unwrap_or(-1);
        if idx < 0 {
            let mut fi: SHFILEINFOW = std::mem::zeroed();
            if SHGetFileInfoW(w(&key).as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON) != 0 && fi.iIcon >= 0 {
                let mut m = ICONS.lock().unwrap_or_else(|e| e.into_inner());
                if m.len() > 1024 { m.clear(); }
                m.push((key.clone(), fi.iIcon));
                idx = fi.iIcon;
            }
        }
        let (ix, iy, ipx) = if big { let px = sc(sh.px()); (x + (cw - px) / 2, y + sc(4), px) } else { (x + sc(3), y + (sc(ROW) - sc(16)) / 2, sc(16)) };
        if idx >= 0 {
            // Draw the cached high-DPI GpBitmap directly. The old HICON round-trip (GpBitmap -> GDI HICON -> GpBitmap
            // through GdipCreateBitmapFromHICON) dropped most of a shell-provided RGBA icon's pixels; Notepad--'s
            // blue document icon became only its thin outline. This is the same cached bitmap the desktop paints.
            let gp = desk_icons::ensure_cached(idx, ipx);
            if !gp.is_null() {
                if let Some(sc_) = Scratch::new(ipx, ipx) {
                    draw_cached_icon_gp(sc_.dc, gp, ipx);
                    let px = sc_.pixels();
                    drop(sc_);
                    let shadow: Vec<u32> = px.iter().map(|p| { let a = (p >> 24) & 255; (a / 2) << 24 }).collect();
                    for (dx, dy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] { surf.over(&shadow, ipx, ipx, ix + dx, iy + dy); }
                    surf.over(&px, ipx, ipx, ix, iy);
                }
            }
        }
        let label = crate::shown_name(name, true);
        if big {
            let tr = RECT { left: x, top: y + sc(4) + sc(sh.px()), right: x + cw, bottom: y + ch };
            text_at(&mut surf, &label, tr, c.text, false);
        } else {
            let tr = RECT { left: x + sc(24), top: y, right: x + cw - sc(2), bottom: y + ch };
            text_at(&mut surf, &label, tr, c.text, true);
        }
    }
    if n == 0 {
        let hint = if sh.dir().is_some() {
            t!("Папка пуста или недоступна", "Folder is empty or unavailable", ja: "フォルダーが空か利用できません", pt: "A pasta está vazia ou indisponível", zh: "文件夹为空或无法访问", es: "La carpeta está vacía o no está disponible", de: "Ordner ist leer oder nicht verfügbar", fr: "Dossier vide ou indisponible", tr: "Klasör boş veya kullanılamıyor", tw: "資料夾是空的或無法存取", ko: "폴더가 비어 있거나 사용할 수 없음")
        } else {
            t!("把桌面图标拖进来", "Drop desktop icons here", ja: "デスクトップのアイコンをここへ", pt: "Solte ícones aqui", zh: "把桌面图标拖进来", es: "Arrastra iconos aquí", de: "Symbole hier ablegen", fr: "Déposez des icônes ici", tr: "Simgeleri buraya bırak", tw: "把桌面圖示拖進來", ko: "아이콘을 여기에 끌어놓기")
        };
        let tr = RECT { left: PAD, top: title_h + PAD, right: rc.right - PAD, bottom: rc.bottom - PAD };
        text_at(&mut surf, hint, tr, c.dim, false);
    }
    // Rubber-band outline and translucent accent fill are drawn last, above icons and labels.
    if let Some(m) = marquee {
        let r = RECT { left: m.start.x.min(m.current.x), top: m.start.y.min(m.current.y), right: m.start.x.max(m.current.x), bottom: m.start.y.max(m.current.y) };
        if r.right > r.left && r.bottom > r.top {
            let edge = sc(1).max(1);
            surf.fill_round(r, desk_icons::argb((body_a / 5).max(28), c.accent), 0);
            let stroke = desk_icons::argb(255, c.accent);
            surf.fill_round(RECT { right: r.right, bottom: r.top + edge, ..r }, stroke, 0);
            surf.fill_round(RECT { top: r.bottom - edge, ..r }, stroke, 0);
            surf.fill_round(RECT { right: r.left + edge, ..r }, stroke, 0);
            surf.fill_round(RECT { left: r.right - edge, ..r }, stroke, 0);
        }
    }
    surf.premultiply();
    // the surface goes up through a DIB section the window shows as a whole
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = wd;
    bmi.bmiHeader.biHeight = -ht;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let mut bits: *mut std::ffi::c_void = ptr::null_mut();
    let bmp = CreateDIBSection(ptr::null_mut(), &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
    if bmp.is_null() || bits.is_null() { return; }
    std::ptr::copy_nonoverlapping(surf.px.as_ptr(), bits as *mut u32, surf.px.len());
    let screen = GetDC(ptr::null_mut());
    let mdc = CreateCompatibleDC(screen);
    ReleaseDC(ptr::null_mut(), screen);
    let old_bmp = SelectObject(mdc, bmp);
    let size = SIZE { cx: wd, cy: ht };
    let pt_src = POINT { x: 0, y: 0 };
    GetWindowRect(h, &mut rc);
    let mut pt_dst = POINT { x: rc.left, y: rc.top };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    #[allow(clippy::unnecessary_mut_passed)] // windows-sys declares *mut POINT / *mut SIZE here
    UpdateLayeredWindow(h, ptr::null_mut(), &mut pt_dst, &size, mdc, &pt_src, 0, &blend, ULW_ALPHA);
    SelectObject(mdc, old_bmp);
    DeleteDC(mdc);
    DeleteObject(bmp);
    }
}

/// Draws text with GDI+ onto a scratch DC (opaque), centred or left-aligned in `r`.
unsafe fn draw_text_gp(dc: HDC, s: &str, r: RECT, colorref: u32, left: bool) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
    let Some(t) = gp_text() else { return };
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() { return; }
    GdipSetTextRenderingHint(g, TextRenderingHintClearTypeGridFit);
    let mut br: *mut GpSolidFill = ptr::null_mut();
    GdipCreateSolidFill(0xFF00_0000 | (colorref & 255) << 16 | (colorref & 0xFF00) | (colorref >> 16 & 255), &mut br);
    let rf = RectF { X: r.left as f32, Y: r.top as f32, Width: (r.right - r.left).max(1) as f32, Height: (r.bottom - r.top).max(1) as f32 };
    let wide: Vec<u16> = s.encode_utf16().chain([0]).collect();
    if left { GdipSetStringFormatAlign(t.fmt, StringAlignmentNear); }
    GdipDrawString(g, wide.as_ptr(), -1, t.font, &rf, t.fmt, br as *mut GpBrush);
    if left { GdipSetStringFormatAlign(t.fmt, StringAlignmentCenter); }
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeleteGraphics(g);
    }
}

/// Copies an already-sized premultiplied RGBA icon bitmap from the shared high-DPI cache onto a scratch DC. Drawing
/// the cached GpBitmap directly avoids the lossy GpBitmap -> HICON -> GpBitmap conversion for shell-provided icons.
unsafe fn draw_cached_icon_gp(dc: HDC, bitmap: *mut windows_sys::Win32::Graphics::GdiPlus::GpBitmap, px: i32) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
    if bitmap.is_null() { return; }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() { return; }
    GdipSetInterpolationMode(g, InterpolationModeNearestNeighbor); // cache entry is already rendered at exactly px
    GdipDrawImageRectI(g, bitmap as *mut GpImage, 0, 0, px, px);
    GdipDeleteGraphics(g);
    }
}

/// The GDI+ text tools of the fence, opened once per process: the font family from the UI face and a string
/// format (centred, one line, no wrap, ellipsis on overflow). Text is drawn opaque through GDI+ so it never
/// fades with the body's alpha; GDI text on a 32-bit DIB leaves the alpha byte at 0 and would vanish.
struct GpText { fam: *mut windows_sys::Win32::Graphics::GdiPlus::GpFontFamily, font: *mut windows_sys::Win32::Graphics::GdiPlus::GpFont, fmt: *mut windows_sys::Win32::Graphics::GdiPlus::GpStringFormat }
thread_local! { static GP_TEXT: std::cell::RefCell<Option<GpText>> = const { std::cell::RefCell::new(None) }; } // GDI+ handles are not Send

unsafe fn gp_text() -> Option<GpText> {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
    if let Some(t) = GP_TEXT.with_borrow(|s| s.as_ref().map(|t| GpText { fam: t.fam, font: t.font, fmt: t.fmt })) { return Some(t); }
    let px = desk_alpha::label_font_px().max(9.0);
    let face = ui_face();
    let mut fam: *mut GpFontFamily = ptr::null_mut();
    let mut font: *mut GpFont = ptr::null_mut();
    for cand in [face, "Segoe UI"] {
        if GdipCreateFontFamilyFromName(w(cand).as_ptr(), ptr::null_mut(), &mut fam) == 0 && !fam.is_null() {
            if GdipCreateFont(fam, px, FontStyleRegular, UnitPixel, &mut font) == 0 && !font.is_null() { break; }
            GdipDeleteFontFamily(fam);
            fam = ptr::null_mut();
        }
    }
    if font.is_null() { return None; }
    let mut fmt: *mut GpStringFormat = ptr::null_mut();
    GdipCreateStringFormat(0, 0, &mut fmt);
    if !fmt.is_null() {
        GdipSetStringFormatAlign(fmt, StringAlignmentCenter);
        GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
        GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
        GdipSetStringFormatFlags(fmt, StringFormatFlagsNoWrap);
    }
    let t = GpText { fam, font, fmt };
    GP_TEXT.with_borrow_mut(|s| *s = Some(GpText { fam: t.fam, font: t.font, fmt: t.fmt }));
    Some(t)
    }
}

// ---------- menus ----------

const M_SHEET: usize = 1; // new sheet
const M_DELSHEET: usize = 2;
const M_MAP: usize = 3;
const M_UNMAP: usize = 4;
const M_ICONS: usize = 5;
const M_LIST: usize = 6;
const M_DELETE: usize = 11;
const M_RENAME: usize = 22;
const M_SORT_NAME: usize = 30;
const M_SORT_DATE: usize = 31;
const M_SORT_SIZE: usize = 32;
/// Top entry added to the Shell's own file menu for members of a WinRust item sheet (not a mirrored folder).
const SHELL_RELEASE_ID: u32 = 0x901C;

/// The icon size menu ids in desktop preset order (7..=10).
const SIZES: [(usize, u32); 4] = [(7, 75), (8, 85), (9, 100), (10, 125)];

/// The filesystem paths of the selected fence items, in display order, and whether this is an items sheet whose
/// membership can be released. A folder mirror returns real files under that folder; a pane/namespace row returns none.
fn selected_item_paths(i: usize, selected: &[usize]) -> (Vec<PathBuf>, bool) {
    FENCES.lock().ok().and_then(|f| {
        let f = f.get(i)?;
        let s = f.sheets.get(f.active)?;
        let paths = selected.iter().filter_map(|&k| s.items.get(k).map(|name| item_path(s, name))).collect();
        Some((paths, s.dir().is_none()))
    }).unwrap_or((vec![], false))
}

/// Right-click on one or more fence items opens the real Shell context menu for those exact filesystem paths, so the
/// registered verbs of each file type (7-Zip, Office, Open with, Send to, Properties, …) are available. Multiple
/// selected items are passed together, as Explorer does. The owner desktop window hosts the menu and post-menu
/// work, exactly like the desktop's own item menu. Ordinary item sheets also get one WinRust entry on top to release
/// the selected icons back to the desktop; mirrored files stay in their folder and have no such entry.
unsafe fn item_menu(h: HWND, i: usize, k: usize, at: POINT) {
    unsafe {
    // Right-clicking a member of a multi-selection keeps it, so every command acts on the whole selection.
    let selected = {
        let chosen = selection_indices(i);
        if chosen.is_empty() { vec![k] } else { chosen }
    };
    let (paths, items_sheet) = selected_item_paths(i, &selected);
    if paths.is_empty() { return; }
    let owner = GetWindow(h, GW_OWNER);
    let shell_host = if owner.is_null() { h } else { owner };
    let mut extra: Vec<(u32, &str)> = vec![];
    if items_sheet {
        extra.push((SHELL_RELEASE_ID, t!("移出到桌面", "Move back to the desktop", ja: "デスクトップへ戻す", pt: "Devolver à área de trabalho", zh: "移出到桌面", es: "Devolver al escritorio", de: "Zurück auf den Desktop", fr: "Renvoyer au bureau", tr: "Masaüstüne geri koy", tw: "移出到桌面", ko: "바탕 화면으로 꺼내기")));
    }
    // `undoable = false`: these are real desktop / mirrored-folder files, so the Shell invokes its own verbs directly.
    // A mirrored folder refreshes on the next tick; item-sheet membership is reconciled against the filesystem too.
    if let Ok(sh::MenuChoice::Custom(id)) = sh::show(shell_host, &paths, &extra, Some(at), false) {
        if id == SHELL_RELEASE_ID { release_items(h, i, &selected); }
    }
    }
}

unsafe fn bg_menu(h: HWND, i: usize, at: POINT) {
    unsafe {
    clear_selections(); // any click on the fence's chrome/background cancels item highlights
    let m = CreatePopupMenu();
    let (sheets, is_mirror) = FENCES.lock().map(|f| f.get(i).map(|f| (f.sheets.len(), f.sheets.get(f.active).is_some_and(|s| s.dir().is_some()))).unwrap_or((0, false))).unwrap_or((0, false));
    menu::item(m, M_SHEET, "\u{E710}", t!("新建 sheet", "New sheet", ja: "シートを新規作成", pt: "Nova folha", zh: "新建 sheet", es: "Nueva hoja", de: "Neues Blatt", fr: "Nouvelle feuille", tr: "Yeni sayfa", tw: "新增頁面", ko: "새 시트"), false);
    menu::item(m, M_RENAME, "\u{E8AC}", t!("重命名这个 sheet…", "Rename this sheet…", ja: "このシートの名前を変更…", pt: "Renomear esta folha…", zh: "重命名这个 sheet…", es: "Renombrar esta hoja…", de: "Dieses Blatt umbenennen …", fr: "Renommer cette feuille…", tr: "Bu sayfayı yeniden adlandır…", tw: "重新命名此頁面…", ko: "이 시트 이름 바꾸기…"), false);
    // The last sheet cannot be deleted on its own: with one sheet the only way out is dissolving the whole fence.
    if sheets > 1 { menu::item(m, M_DELSHEET, "\u{E74D}", t!("删除这个 sheet", "Delete this sheet", ja: "このシートを削除", pt: "Excluir esta folha", zh: "删除这个 sheet", es: "Eliminar esta hoja", de: "Dieses Blatt löschen", fr: "Supprimer cette feuille", tr: "Bu sayfayı sil", tw: "刪除此頁面", ko: "이 시트 삭제"), false); }
    menu::sep(m);
    menu::item(m, M_MAP, "\u{E8B7}", t!("映射文件夹…", "Mirror a folder…", ja: "フォルダーを割り当て…", pt: "Espelhar pasta…", zh: "映射文件夹…", es: "Reflejar carpeta…", de: "Ordner spiegeln …", fr: "Refléter un dossier…", tr: "Klasör eşle…", tw: "映射資料夾…", ko: "폴더 미러…"), false);
    // Only a mapped folder can be restored. On an ordinary storage sheet this command would wipe its membership.
    if is_mirror { menu::item(m, M_UNMAP, "\u{E892}", t!("恢复为收纳格", "Back to an items sheet", ja: "収納に戻す", pt: "Voltar a cerca", zh: "恢复为收纳格", es: "Volver a cerca", de: "Zurück zum Fence", fr: "Revenir à la fence", tr: "Çite dön", tw: "恢復為收納格", ko: "펜스로 돌아가기"), false); }
    menu::sep(m);
    menu::item(m, M_ICONS, "\u{E8A9}", t!("图标视图", "Icons", ja: "アイコン", pt: "Ícones", zh: "图标视图", es: "Iconos", de: "Symbole", fr: "Icônes", tr: "Simgeler", tw: "圖示檢視", ko: "아이콘 보기"), FENCES.lock().map(|f| f.get(i).is_some_and(|f| f.sheets.get(f.active).is_some_and(|s| s.view == View::Icons))).unwrap_or(false));
    menu::item(m, M_LIST, "\u{EA37}", t!("列表视图", "List", ja: "リスト", pt: "Lista", zh: "列表视图", es: "Lista", de: "Liste", fr: "Liste", tr: "Liste", tw: "清單檢視", ko: "목록 보기"), FENCES.lock().map(|f| f.get(i).is_some_and(|f| f.sheets.get(f.active).is_some_and(|s| s.view == View::List))).unwrap_or(false));
    // the icon size: the desktop's own presets, so a fence matches the desktop's icons step for step
    let sizes = CreatePopupMenu();
    let cur_scale = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).map(|s| s.scale)).unwrap_or(100);
    for (id, preset) in SIZES {
        let label = match preset {
            75 => t!("小图标", "Small icons", ja: "小アイコン", pt: "Ícones pequenos", zh: "小图标", es: "Iconos pequeños", de: "Kleine Symbole", fr: "Petites icônes", tr: "Küçük simgeler", tw: "小圖示", ko: "작은 아이콘"),
            85 => t!("紧凑", "Compact", ja: "コンパクト", pt: "Compacto", zh: "紧凑", es: "Compacto", de: "Kompakt", fr: "Compact", tr: "Kompakt", tw: "緊密", ko: "컴팩트"),
            125 => t!("大图标", "Large icons", ja: "大きいアイコン", pt: "Ícones grandes", zh: "大图标", es: "Iconos grandes", de: "Große Symbole", fr: "Grandes icônes", tr: "Büyük simgeler", tw: "大圖示", ko: "큰 아이콘"),
            _ => t!("中图标", "Medium icons", ja: "中アイコン", pt: "Ícones médios", zh: "中图标", es: "Iconos medianos", de: "Mittlere Symbole", fr: "Icônes moyennes", tr: "Orta simgeler", tw: "中圖示", ko: "중간 아이콘"),
        };
        menu::item(sizes, id, "\u{E740}", label, preset == cur_scale);
    }
    menu::submenu(m, "\u{E740}", t!("图标大小", "Icon size", ja: "アイコンのサイズ", pt: "Tamanho dos ícones", zh: "图标大小", es: "Tamaño de los iconos", de: "Symbolgröße", fr: "Taille des icônes", tr: "Simge boyutu", tw: "圖示大小", ko: "아이콘 크기"), sizes);
    // The desktop background menu's own three arrange commands, applied to this sheet's item order.
    let sort = CreatePopupMenu();
    menu::item(sort, M_SORT_NAME, "\u{E8D2}", t!("Упорядочить значки по имени", "Sort icons by name", ja: "名前順にアイコンを並べ替え", pt: "Classificar ícones por nome", zh: "按名称排列图标", es: "Ordenar íconos por nombre", de: "Symbole nach Name sortieren", fr: "Trier les icônes par nom", tr: "Simgeleri ada göre sırala", tw: "依名稱排列圖示"), false);
    menu::item(sort, M_SORT_DATE, "\u{E787}", t!("Упорядочить значки по дате", "Sort icons by date", ja: "日付順にアイコンを並べ替え", pt: "Classificar ícones por data", zh: "按日期排列图标", es: "Ordenar íconos por fecha", de: "Symbole nach Datum sortieren", fr: "Trier les icônes par date", tr: "Simgeleri tarihe göre sırala", tw: "依日期排列圖示"), false);
    menu::item(sort, M_SORT_SIZE, "\u{E9D9}", t!("Упорядочить значки по размеру", "Sort icons by size", ja: "サイズ順にアイコンを並べ替え", pt: "Classificar ícones por tamanho", zh: "按大小排列图标", es: "Ordenar íconos por tamaño", de: "Symbole nach Größe sortieren", fr: "Trier les icônes par taille", tr: "Simgeleri boyuta göre sırala", tw: "依大小排列圖示"), false);
    menu::submenu(m, "\u{E8CB}", t!("Сортировка", "Sort by", ja: "並べ替え", pt: "Classificar por", zh: "排序方式", es: "Ordenar por", de: "Sortieren nach", fr: "Trier par", tr: "Sırala", tw: "排序方式"), sort);
    menu::sep(m);
    let dissolve = t!("Расформировать фенс", "Dissolve fence", ja: "フェンスを解散", pt: "Dissolver cerca", zh: "解散格子", es: "Disolver valla", de: "Fence auflösen", fr: "Dissoudre la fence", tr: "Çiti dağıt", tw: "解散收納格", ko: "펜스 해산");
    menu::item(m, M_DELETE, "\u{E74D}", dissolve, false);
    let id = menu::track_at(h, m, Some(at)) as usize;
    let mut changed = false;
    let mut want_delete = false;
    let mut want_map = false;
    let mut want_rename = false;
    // the lock never spans a dialog: the modal folder box pumps messages, and paint would re-enter the lock
    if let Ok(mut f) = FENCES.lock() {
        if let Some(f) = f.get_mut(i) {
            match id {
                M_SHEET if f.sheets.len() < MAX_SHEETS => { let n = f.sheets.len() + 1; f.sheets.push(Sheet::new(&default_sheet_title(n))); f.active = f.sheets.len() - 1; f.sel.borrow_mut().clear(); changed = true; }
                M_DELSHEET if f.sheets.len() > 1 => { f.sheets.remove(f.active); f.active = f.active.saturating_sub(1); f.sel.borrow_mut().clear(); changed = true; }
                M_MAP => want_map = true,
                M_UNMAP => {
                    let position = f.active + 1;
                    if let Some(s) = f.sheets.get_mut(f.active) {
                        if s.folder.take().is_some() {
                            s.items.clear();
                            s.title = default_sheet_title(position); // freshly initialized blank storage sheet name
                            f.sel.borrow_mut().clear();
                            changed = true;
                        }
                    }
                }
                M_ICONS | M_LIST => { if let Some(s) = f.sheets.get_mut(f.active) { s.view = if id == M_ICONS { View::Icons } else { View::List }; changed = true; } }
                M_SORT_NAME | M_SORT_DATE | M_SORT_SIZE => {
                    if let Some(s) = f.sheets.get_mut(f.active) {
                        let col = match id { M_SORT_DATE => 1, M_SORT_SIZE => 3, _ => 0 };
                        if sort_sheet_items(s, col) { f.sel.borrow_mut().clear(); changed = true; }
                    }
                }
                id if SIZES.iter().any(|(sid, _)| *sid == id) => { if let Some((_, preset)) = SIZES.iter().find(|(sid, _)| *sid == id) { if let Some(s) = f.sheets.get_mut(f.active) { s.scale = *preset; changed = true; } } }
                M_DELETE => want_delete = true,
                M_RENAME => want_rename = true,
                _ => {}
            }
        }
    }
    if want_map {
        if let Some(dir) = pick_folder(GetParent(h)) {
            let folder = PathBuf::from(&dir);
            let names = folder_names(&folder).unwrap_or_default();
            let title = folder_sheet_title(&folder);
            trace(&format!("fence{i} map folder {dir:?}: {} entries, title={title:?}", names.len()));
            if let Ok(mut f) = FENCES.lock() {
                if let Some(f) = f.get_mut(i) {
                    if let Some(s) = f.sheets.get_mut(f.active) {
                        s.folder = Some(folder);
                        s.items = names;
                        if let Some(title) = title { s.title = title; }
                        f.sel.borrow_mut().clear();
                        changed = true;
                    }
                }
            }
        }
    }
    if want_rename {
        // the rename box opens after the menu is gone: the menu's own teardown must not race it
        let _ = PostMessageW(h, WM_RENAME_TAB, i, 0);
        return;
    }
    if want_delete { delete(h, i); save(); return; } // delete() re-indexes the rest and tells the desktop
    if changed { fit_min_width(h, i); save(); InvalidateRect(h, ptr::null(), 0); reload_desktop(h); }
    // track_at destroyed the menu already
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MergeAttempt { NoTarget, Merged, Full }

/// A move that ended with the pointer over another fence merges this one into it. The merge is all-or-nothing: if
/// appending every source sheet would exceed `MAX_SHEETS`, the source is put back at its pre-drag screen origin and
/// both fences keep their sheets, active tabs and handles. A successful merge deletes the dragged fence; the target
/// shows its new last sheet. `origin` is the dragged window's screen origin before the move started.
fn merge_if_over(h: HWND, i: usize, origin: (i32, i32)) -> MergeAttempt {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut pt) };
    let target = FENCES.lock().ok().and_then(|f| {
        f.iter().enumerate().filter(|(k, _)| *k != i).find_map(|(k, f)| {
            let hw = f.hwnd.get();
            if hw == 0 { return None; }
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe { GetWindowRect(hw as *mut _, &mut rc); }
            (pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom).then_some(k)
        })
    });
    let Some(t) = target else { return MergeAttempt::NoTarget };
    let mut target_hwnd = 0isize;
    let outcome = FENCES.lock().ok().map(|mut f| {
        if t >= f.len() || i >= f.len() || f[i].hwnd.get() == 0 || f[t].hwnd.get() == 0 { return MergeAttempt::NoTarget; }
        if !merge_all_sheets(&mut f, i, t) { return MergeAttempt::Full; }
        target_hwnd = f[t].hwnd.get();
        MergeAttempt::Merged
    }).unwrap_or(MergeAttempt::NoTarget);
    match outcome {
        MergeAttempt::Merged => {
            delete(h, i);
            // delete() re-indexes the fences behind the removed one: the target's new slot is one lower when it sat after it
            fit_min_width(target_hwnd as *mut _, if i < t { t - 1 } else { t });
            save();
            unsafe { InvalidateRect(target_hwnd as *mut _, ptr::null(), 0); reload_desktop(target_hwnd as *mut _); }
            trace(&format!("fence{i} merged into fence{t}"));
            MergeAttempt::Merged
        }
        MergeAttempt::Full => {
            // Nothing was moved in memory. Put the dragged window and its stored geometry back where the gesture began.
            unsafe { SetWindowPos(h, ptr::null_mut(), origin.0, origin.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
            if let Ok(mut f) = FENCES.lock() {
                if let Some(f) = f.get_mut(i) { f.x = origin.0; f.y = origin.1; }
            }
            unsafe { InvalidateRect(h, ptr::null(), 0); }
            trace(&format!("fence{i} merge into fence{t} rejected: sheet limit {MAX_SHEETS} would be exceeded"));
            MergeAttempt::Full
        }
        MergeAttempt::NoTarget => MergeAttempt::NoTarget,
    }
}

// ---------- the inline sheet-name box ----------

/// Opens the name box over the active sheet's tab with the current name selected.
unsafe fn open_tab_edit(h: HWND, i: usize) {
    unsafe {
    close_tab_edit(true); // one box at a time: confirm whatever is open
    let Some((active, name)) = FENCES.lock().ok().and_then(|f| {
        let f = f.get(i)?;
        let s = f.sheets.get(f.active)?;
        Some((f.active, s.title.clone()))
    }) else { return };
    let left = plus_left(active);
    let (wd, ht) = (tab_width(active), title_h() - sc(4) * 2);
    // a popup, not a child: a layered window never shows its children (UpdateLayeredWindow owns every pixel), so a
    // child edit would take the keyboard and stay invisible. The box replaces the active tab in screen coordinates,
    // with the same height, rounded corners and an accent focus ring; its native EDIT still owns typing and the IME.
    let mut origin = POINT { x: left, y: sc(4) };
    ClientToScreen(h, &mut origin);
    let c = colors();
    let style = WS_POPUP | ES_AUTOHSCROLL as u32 | ES_CENTER as u32;
    let edit = CreateWindowExW(WS_EX_TOOLWINDOW, w("EDIT").as_ptr(), w(&name).as_ptr(), style,
        origin.x, origin.y, wd, ht, h, ptr::null_mut(), GetModuleHandleW(ptr::null()), ptr::null());
    if edit.is_null() { trace(&format!("rename: EDIT create FAILED err={}", GetLastError())); return; }
    EDIT_BRUSH.with(|b| {
        let old = b.replace(CreateSolidBrush(rename_bg(&c)));
        if !old.is_null() { DeleteObject(old); }
    });
    // the tab labels are GDI+ text at the desktop label size; the native edit needs the same face and physical height
    let font = ui::font((desk_alpha::label_font_px() / ui::scale()).round().max(9.0) as i32, 400, ui_face());
    EDIT_FONT.with(|f| {
        let old = f.replace(font);
        if old != 0 { DeleteObject(old as HGDIOBJ); }
    });
    if font != 0 { SendMessageW(edit, WM_SETFONT, font as usize, 1); }
    let pad = sc(RENAME_PAD);
    SendMessageW(edit, EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize, ((pad as isize) << 16) | (pad as isize & 0xFFFF));
    let d = sc(RENAME_RADIUS * 2);
    let rgn = CreateRoundRectRgn(0, 0, wd + 1, ht + 1, d, d);
    if !rgn.is_null() && SetWindowRgn(edit, rgn, 1) == 0 { DeleteObject(rgn as HGDIOBJ); }
    SetWindowLongPtrW(edit, GWLP_USERDATA, c.dark as isize);
    let old = SetWindowLongPtrW(edit, GWLP_WNDPROC, tab_edit_proc as *const () as isize);
    SetPropW(edit, w(PROP_OLD_PROC).as_ptr(), old as *mut _);
    *TAB_EDIT.lock().unwrap_or_else(|e| e.into_inner()) = (edit as isize, old, i as isize);
    put(edit, EM_SETSEL, 0, -1);
    ShowWindow(edit, SW_SHOW);
    let focused = SetFocus(edit);
    trace(&format!("rename: opened edit={edit:p} unicode_class={} old_proc={old} prev_focus={focused:p} now_focus={:p}", IsWindowUnicode(edit), GetFocus()));
    }
}

/// Closes the name box; `commit` keeps the typed name (tabs stripped, blank keeps the old one).
unsafe fn close_tab_edit(commit: bool) {
    unsafe {
    let (edit, old, i) = {
        let mut t = TAB_EDIT.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *t)
    };
    if edit == 0 { return; }
    let edit = edit as HWND;
    let mut text = [0u16; 128];
    let n = GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32) as usize;
    let name = String::from_utf16_lossy(&text[..n]).replace('\t', " ").trim().to_string();
    trace(&format!("rename: close commit={commit} read_len={n} name=[{name}] fence={i}"));
    if old != 0 { SetWindowLongPtrW(edit, GWLP_WNDPROC, old); } // the control's own proc again: no WM_KILLFOCUS re-entry
    RemovePropW(edit, w(PROP_OLD_PROC).as_ptr());
    DestroyWindow(edit);
    let font = EDIT_FONT.with(|f| f.replace(0));
    if font != 0 { DeleteObject(font as HGDIOBJ); }
    let br = EDIT_BRUSH.replace(ptr::null_mut());
    if !br.is_null() { DeleteObject(br); }
    if !commit { return; }
    if name.is_empty() { trace("rename: empty name, kept the old one"); return; }
    let parent = FENCES.lock().ok().and_then(|mut f| {
        let f = f.get_mut(i as usize)?;
        let s = f.sheets.get_mut(f.active)?;
        if s.title == name { return None; }
        s.title = name;
        Some(f.hwnd.get())
    });
    trace(&format!("rename: committed repaint={}", parent.is_some()));
    if let Some(p) = parent.filter(|p| *p != 0) { save(); InvalidateRect(p as *mut _, ptr::null(), 0); }
    }
}

/// Paints the anti-aliased accent focus ring just inside the rounded native EDIT. The background and text come from
/// the control itself (the fence answers its WM_CTLCOLOREDIT), so selection, caret, scrolling and the IME stay native.
unsafe fn paint_rename_outline(h: HWND) {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(h, &mut rc);
    let c = colors();
    let dc = GetDC(h);
    if dc.is_null() { return; }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        let pen = sc(1).max(1) as f32;
        let inset = (pen / 2.0).ceil() as i32;
        let ring = RECT { left: inset, top: inset, right: rc.right - inset, bottom: rc.bottom - inset };
        desk_icons::draw_rounded_rect(g, ring, sc(RENAME_RADIUS) as f32, 0, Some((desk_icons::argb(255, c.accent), pen)));
        GdipDeleteGraphics(g);
    }
    ReleaseDC(h, dc);
    }
}

unsafe extern "system" fn tab_edit_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
    // the original procedure is kept on the window itself: a lock-free read on every keystroke (the mutex was
    // taken twice per message and the WM_CHAR path silently lost the characters)
    let old = GetPropW(h, w(PROP_OLD_PROC).as_ptr()) as isize;
    match m {
        WM_KEYDOWN if wp == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RETURN as usize => { close_tab_edit(true); return 0; }
        WM_KEYDOWN if wp == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE as usize => { close_tab_edit(false); return 0; }
        // the focus leaving commits — but on the next turn of the message loop: a focus change that bounces back
        // (the host taking activation) would otherwise close the box before a single key was typed
        WM_KILLFOCUS => { PostMessageW(h, WM_EDIT_KILL, 0, 0); return 0; }
        WM_EDIT_KILL => { if GetFocus() != h { close_tab_edit(true); } return 0; }
        WM_PAINT => {
            if old != 0 { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(old), h, m, wp, lp); }
            paint_rename_outline(h);
            return 0;
        }
        _ => {}
    }
    if old != 0 { CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(old), h, m, wp, lp) } else { DefWindowProcW(h, m, wp, lp) }
    }
}

/// Removes the fence: its items return to the open desktop (they never left the folder), the window goes away.
/// Every fence behind it moves up one slot, so their windows' stored indices are written again: a stale index
/// made the next menu act on the wrong fence (or on none) until a restart.
fn delete(_h: HWND, i: usize) {
    let hwnd = FENCES.lock().ok().and_then(|f| f.get(i).map(|f| f.hwnd.get())).unwrap_or(0);
    if hwnd != 0 { unsafe { let _ = RevokeDragDrop(windows::Win32::Foundation::HWND(hwnd as *mut _)); DestroyWindow(hwnd as *mut _); } }
    if let Ok(mut f) = FENCES.lock() {
        if i < f.len() { f.remove(i); }
        // the fence that owned the menu is gone: the caller's `h` may be destroyed too, so the owner comes first
        for (k, f) in f.iter().enumerate() {
            let hw = f.hwnd.get();
            if hw != 0 { unsafe { SetWindowLongPtrW(hw as *mut _, GWLP_USERDATA, k as isize) }; }
        }
        let owner = f.first().map(|f| f.hwnd.get()).filter(|hw| *hw != 0);
        if let Some(owner) = owner { reload_desktop(owner as *mut _); }
    }
}

/// The right-click menu of a fence at client point `pt`: the item's menu on an item, the fence's menu elsewhere.
unsafe fn context_menu(h: HWND, i: usize, pt: POINT) {
    unsafe {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    GetClientRect(h, &mut rc);
    let n = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).map(|s| s.items.len())).unwrap_or(0);
    let mut sp = pt; ClientToScreen(h, &mut sp);
    match FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).and_then(|sh| item_at(pt, sh, rc.right, n))) {
        Some(k) => {
            // Explorer's multi-selection rule: right-click an unselected item selects only it; right-click any member
            // of the current selection keeps the whole selection so the menu command applies to every selected item.
            let mut changed = vec![];
            if let Ok(mut fences) = FENCES.lock() {
                let (left, right) = fences.split_at_mut(i);
                for other in left.iter_mut().chain(right.iter_mut().skip(1)) {
                    let mut sel = other.sel.borrow_mut();
                    if !sel.items.is_empty() { sel.clear(); changed.push(other.hwnd.get()); }
                }
                if let Some(f) = fences.get_mut(i) {
                    let mut sel = f.sel.borrow_mut();
                    if !sel.contains(k) { sel.select_only(k); }
                    changed.push(f.hwnd.get());
                }
            }
            invalidate_hwnds(&changed);
            item_menu(h, i, k, sp);
        }
        None => bg_menu(h, i, sp),
    }
    InvalidateRect(h, ptr::null(), 0);
    }
}

// ---------- dragging sheet tabs ----------

fn invalidate_fence(i: usize) {
    let hw = FENCES.lock().ok().and_then(|f| f.get(i).map(|f| f.hwnd.get())).unwrap_or(0);
    if hw != 0 { unsafe { InvalidateRect(hw as *mut _, ptr::null(), 0) }; }
}

/// What lies under a drag at `screen`: a slot in the source fence's tab bar, a slot (or the end) in another fence, or
/// the bare desktop. None = the source fence's own body, where dropping does nothing.
fn sheet_drop_target(src_f: usize, screen: POINT) -> Option<SheetDrop> {
    let fences = FENCES.lock().ok()?;
    for (k, f) in fences.iter().enumerate().rev() {
        let hw = f.hwnd.get();
        if hw == 0 { continue; }
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetWindowRect(hw as *mut _, &mut rc) };
        if screen.x < rc.left || screen.x >= rc.right || screen.y < rc.top || screen.y >= rc.bottom { continue; }
        let mut pt = screen;
        unsafe { ScreenToClient(hw as *mut _, &mut pt) };
        let n = f.sheets.len();
        if k == src_f {
            if pt.y >= title_h() { return None; }
            return Some(SheetDrop::Fence { fence: k, slot: tab_insert_slot(pt.x, n) });
        }
        let slot = if pt.y < title_h() { tab_insert_slot(pt.x, n) } else { n };
        return Some(SheetDrop::Fence { fence: k, slot });
    }
    Some(SheetDrop::Detach)
}

/// Handles a mouse move while a tab press or drag is in progress on this fence. Returns false when there is none.
unsafe fn update_sheet_drag_move(h: HWND, i: usize, lp: LPARAM) -> bool {
    unsafe {
    let pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
    let mut sp = pt;
    ClientToScreen(h, &mut sp);
    let (started, previous) = {
        let mut g = SHEET_DRAG.lock().unwrap_or_else(|e| e.into_inner());
        let Some(d) = g.as_mut() else { return false };
        if d.fence != i { return false; }
        let mut started = false;
        if !d.dragging {
            let (tx, ty) = (GetSystemMetrics(SM_CXDRAG).max(sc(4)), GetSystemMetrics(SM_CYDRAG).max(sc(4)));
            if !drag_passed(sp.x - d.start_x, sp.y - d.start_y, tx, ty) { return true; }
            d.dragging = true;
            started = true;
        }
        (started, d.target)
    };
    let next = sheet_drop_target(i, sp);
    let changed = {
        let mut g = SHEET_DRAG.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(d) = g.as_mut() {
            if d.dragging && d.target != next { d.target = next; true } else { false }
        } else { false }
    };
    if started || changed {
        invalidate_fence(i);
        for t in [previous, next].into_iter().flatten() {
            if let SheetDrop::Fence { fence, .. } = t {
                if fence != i { invalidate_fence(fence); }
            }
        }
    }
    SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEALL));
    true
    }
}

/// Live rubber-band update while the fence holds capture. Replaces the selection with the items touched by the current
/// rectangle (or none while the rectangle has no area), and repaints the fence to move the outline and highlights.
unsafe fn update_marquee_move(h: HWND, i: usize, lp: LPARAM) -> bool {
    let pt = mouse_point(lp);
    let current = {
        let mut g = MARQUEE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(m) = g.as_mut() else { return false };
        if m.fence != i { return false; }
        m.current = pt;
        *m
    };
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetClientRect(h, &mut rc) };
    if let Ok(mut fences) = FENCES.lock() {
        if let Some(f) = fences.get_mut(i) {
            let hits = match f.sheets.get(f.active) {
                Some(sh) => marquee_hits(sh, rc.right, current.start, current.current),
                None => vec![],
            };
            let mut sel = f.sel.borrow_mut();
            sel.items = hits;
            sel.anchor = None;
        }
    }
    // Repaint on every move: the outline follows the pointer even while it is between or outside item cells.
    unsafe { InvalidateRect(h, ptr::null(), 0) };
    true
}

/// The topmost fence under a screen point, or None on the bare desktop.
fn fence_under(screen: POINT) -> Option<usize> {
    let fences = FENCES.lock().ok()?;
    for (k, f) in fences.iter().enumerate().rev() {
        let hw = f.hwnd.get();
        if hw == 0 { continue; }
        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetWindowRect(hw as *mut _, &mut rc); }
        if screen.x >= rc.left && screen.x < rc.right && screen.y >= rc.top && screen.y < rc.bottom { return Some(k); }
    }
    None
}

fn over_any_fence(screen: POINT) -> bool { fence_under(screen).is_some() }

/// Where a dragged selection would land if released at `client` over this same fence, or None when the pointer is
/// outside it, over its title/blank without an item index, or over one of the dragged items (no-op).
fn item_reorder_target(i: usize, client: POINT, screen: POINT) -> Option<usize> {
    if fence_under(screen) != Some(i) { return None; }
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetClientRect(FENCES.lock().ok()?.get(i)?.hwnd.get() as *mut _, &mut rc) };
    let fences = FENCES.lock().ok()?;
    let f = fences.get(i)?;
    let sh = f.sheets.get(f.active)?;
    if rc.right <= 0 || rc.bottom <= 0 { return None; }
    let target = item_drop_index(sh, rc.right, client, sh.items.len())?;
    let selected = f.sel.borrow();
    (!selected.items.is_empty() && !selected.items.contains(&target)).then_some(target)
}

/// Applies a manual drag inside the active sheet: moves the selected icons as a group to unselected destination
/// `target`, keeps those icons selected at their new indices, saves the order, and repaints. True when moved.
fn reorder_items_at(h: HWND, i: usize, target: usize) -> bool {
    let moved = FENCES.lock().ok().and_then(|mut fences| {
        let f = fences.get_mut(i)?;
        let active = f.active;
        let selected = f.sel.borrow().items.clone();
        let sh = f.sheets.get_mut(active)?;
        let new_sel = reorder_selected_items(&mut sh.items, &selected, target)?;
        let mut sel = f.sel.borrow_mut();
        sel.items = new_sel.clone();
        sel.anchor = new_sel.first().copied();
        Some((selected, new_sel))
    });
    let Some((old, new_sel)) = moved else { return false };
    save();
    unsafe { InvalidateRect(h, ptr::null(), 0); }
    trace(&format!("items fence{i} moved {old:?} -> {new_sel:?}"));
    true
}

/// A left-move while an item press is captured: until the system drag threshold it is still a click; after it the
/// whole selection can be dropped on an unselected cell of this sheet to change its order, or dragged to bare desktop
/// to release membership. The target cell gets an accent preview; dragged icons keep their dimmed selected highlight.
unsafe fn update_item_drag_move(h: HWND, i: usize, lp: LPARAM) -> bool {
    let pt = mouse_point(lp);
    let mut sp = pt;
    unsafe { ClientToScreen(h, &mut sp) };
    let (started, dragging) = {
        let mut g = ITEM_DRAG.lock().unwrap_or_else(|e| e.into_inner());
        let Some(d) = g.as_mut() else { return false };
        if d.fence != i { return false; }
        if !d.dragging {
            let (tx, ty) = unsafe { (GetSystemMetrics(SM_CXDRAG).max(sc(4)), GetSystemMetrics(SM_CYDRAG).max(sc(4))) };
            if !drag_passed(sp.x - d.start_x, sp.y - d.start_y, tx, ty) { return true; }
            d.dragging = true;
            (true, true)
        } else { (false, true) }
    };
    let target = if dragging { item_reorder_target(i, pt, sp) } else { None };
    let changed = {
        let mut g = ITEM_DRAG.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(d) = g.as_mut() {
            if d.target != target { d.target = target; true } else { false }
        } else { false }
    };
    if started { trace(&format!("items fence{i} drag started")); }
    if started || changed { invalidate_fence(i); }
    if changed { trace(&format!("items fence{i} reorder target {target:?}")); }
    unsafe { SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEALL)); }
    true
}

/// Whether the top window at this screen point belongs to the open desktop (its icon list or desktop chrome), as
/// opposed to another application covering the wallpaper.
fn over_open_desktop(point: POINT) -> bool {
    let hit = unsafe { WindowFromPoint(point) };
    if hit.is_null() { return false; }
    let list = ST.with_borrow(|st| st.list);
    if list.is_null() { return false; }
    unsafe {
        let root = GetAncestor(hit, GA_ROOT);
        let desktop = GetAncestor(list as HWND, GA_ROOT);
        !root.is_null() && root == desktop
    }
}

/// Ends a dragged selection. Releasing outside every fence and over the open desktop removes those names from the
/// items sheet; their files were never moved, so the desktop icons simply reappear. Anything else cancels the drag.
fn finish_item_drag(h: HWND, i: usize, drop: POINT) -> bool {
    let items_sheet = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).map(|s| s.dir().is_none())).unwrap_or(false);
    if !items_sheet {
        invalidate_fence(i);
        trace(&format!("items fence{i} drag outside ignored for a folder mirror (files stay in their folder)"));
        return false;
    }
    if over_any_fence(drop) || !over_open_desktop(drop) {
        invalidate_fence(i);
        trace(&format!("items fence{i} drag cancelled (not released on bare desktop)"));
        return false;
    }
    let selected = selection_indices(i);
    let released = release_items(h, i, &selected);
    trace(&format!("items fence{i} released {} selected item(s) to the desktop", selected.len()));
    released
}

/// Tears a sheet off into a new fence around the drop point. Its tab lands under the pointer as it was grabbed, and
/// the new fence inherits the source's size (at least the default new-fence size), fitted inside the virtual desktop.
fn detach_sheet(source_h: HWND, d: SheetDrag, drop: POINT) -> bool {
    let (vx, vy, vw, vh) = unsafe {
        (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
    };
    let owner = unsafe { GetWindow(source_h, GW_OWNER) };
    let made = (|| -> Option<(usize, isize, i32, i32, i32, i32)> {
        let mut fences = FENCES.lock().ok()?;
        let src = fences.get_mut(d.fence)?;
        if src.sheets.len() <= 1 { return None; }
        let (w, h) = (src.w.max(sc(320)).min(vw.max(sc(120))), src.h.max(sc(260)).min(vh.max(sc(80))));
        let want_x = drop.x - d.grab_x - sc(TITLE_INSET);
        let want_y = drop.y - d.grab_y - sc(4);
        let (x, y) = detached_position(want_x, want_y, w, h, vx, vy, vx + vw, vy + vh);
        let source_hw = src.hwnd.get();
        let idx = detach_sheet_at(&mut fences, d.fence, d.from, x, y, w, h)?;
        Some((idx, source_hw, x, y, w, h))
    })();
    let Some((idx, source_hw, x, y, w, h)) = made else { return false };
    if !owner.is_null() { show(owner, idx); }
    save();
    if source_hw != 0 { unsafe { InvalidateRect(source_hw as *mut _, ptr::null(), 0) }; }
    trace(&format!("sheet fence{}[{}] detached -> fence{idx} ({x},{y}) {}x{h}", d.fence, d.from, w));
    true
}

/// Completes a drag on release: reorder in the same fence, move into another fence, or detach onto bare desktop.
/// Returns true when the source window destroyed itself because its last sheet moved away.
fn drop_dragged_sheet(h: HWND, i: usize, d: SheetDrag, drop: POINT) -> bool {
    let Some(target) = sheet_drop_target(i, drop) else {
        invalidate_fence(i);
        trace(&format!("sheet fence{i}[{}] dropped on its own body: unchanged", d.from));
        return false;
    };
    match target {
        SheetDrop::Detach => {
            if !detach_sheet(h, d, drop) {
                invalidate_fence(i);
                trace(&format!("sheet fence{i}[{}] drop outside ignored (single sheet or no room)", d.from));
            }
            false
        }
        SheetDrop::Fence { fence: dst, slot } if dst == i => {
            let Some(at) = reorder_index(d.from, slot) else { invalidate_fence(i); return false; };
            let moved = FENCES.lock().ok().and_then(|mut fences| move_sheet(&mut fences, i, d.from, i, at));
            if let Some(mv) = moved {
                save();
                invalidate_fence(mv.target);
                trace(&format!("sheet fence{i}: {} -> slot {at}", d.from));
            } else {
                invalidate_fence(i);
            }
            false
        }
        SheetDrop::Fence { fence: dst, slot } => {
            let result = FENCES.lock().ok().and_then(|mut fences| {
                let mv = move_sheet(&mut fences, i, d.from, dst, slot)?;
                if mv.removed_hwnd != 0 {
                    // the emptied source is gone from the list: the fences behind it move up one slot
                    for (k, f) in fences.iter().enumerate() {
                        let hw = f.hwnd.get();
                        if hw != 0 { unsafe { SetWindowLongPtrW(hw as *mut _, GWLP_USERDATA, k as isize) }; }
                    }
                }
                let target_hw = fences.get(mv.target).map(|f| f.hwnd.get()).unwrap_or(0);
                Some((mv, target_hw))
            });
            let Some((mv, target_hw)) = result else {
                invalidate_fence(i);
                invalidate_fence(dst);
                trace(&format!("sheet fence{i}[{}] refused by fence{dst} (full or gone)", d.from));
                return false;
            };
            if mv.removed_hwnd != 0 {
                unsafe {
                    let _ = RevokeDragDrop(windows::Win32::Foundation::HWND(mv.removed_hwnd as *mut _));
                    DestroyWindow(mv.removed_hwnd as *mut _);
                }
            }
            if target_hw != 0 {
                fit_min_width(target_hw as *mut _, mv.target);
                unsafe { InvalidateRect(target_hw as *mut _, ptr::null(), 0); reload_desktop(target_hw as *mut _); }
            }
            if mv.removed_hwnd == 0 { unsafe { InvalidateRect(h, ptr::null(), 0) }; }
            save();
            trace(&format!("sheet fence{i}[{}] -> fence{dst} slot {} (now fence{} active {})", d.from, slot, mv.target, mv.at));
            mv.removed_hwnd != 0
        }
    }
}

// ---------- the window ----------

unsafe extern "system" fn fence_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
    let i = GetWindowLongPtrW(h, GWLP_USERDATA) as usize;
    match m {
        // the popup menus are owner-drawn: their rows are measured and painted through the host window
        WM_DRAWITEM | WM_MEASUREITEM if menu::message(h, m, lp) => 1,
        // the rename box is a popup owned by the fence: its WM_CTLCOLOREDIT comes here, not to the edit's subclass
        WM_CTLCOLOREDIT => {
            let c = colors();
            let dc = wp as HDC;
            SetTextColor(dc, c.text);
            SetBkColor(dc, rename_bg(&c));
            EDIT_BRUSH.get() as LRESULT
        }
        // resizing goes through the system's own non-client hit test: the edges then answer regardless of what the
        // layered pixels hold there. lParam is in SCREEN coordinates, while the window size is in client pixels.
        // Only the outer grip resizes; the title bar stays client area for the fence's own move tracking (a drag
        // that ends over another fence merges into it), including the blank space after the tabs and "+".
        // Activation from a click or SetFocus may try to raise an owned popup above normal applications. A fence is a
        // wallpaper-level widget: clamp every z-order change back to the bottom of the non-bottommost windows.
        WM_WINDOWPOSCHANGING => {
            if lp != 0 {
                let pos = &mut *(lp as *mut WINDOWPOS);
                if pos.flags & SWP_NOZORDER == 0 { pos.hwndInsertAfter = HWND_BOTTOM; }
            }
            0
        }
        WM_NCHITTEST => {
            let screen = mouse_point(lp);
            let mut origin = POINT { x: 0, y: 0 };
            ClientToScreen(h, &mut origin);
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(h, &mut rc);
            fence_hit_test(screen, origin, rc.right - rc.left, rc.bottom - rc.top, sc(EDGE).max(6)) as LRESULT
        }
        WM_GETMINMAXINFO => {
            if lp != 0 {
                let mm = &mut *(lp as *mut MINMAXINFO);
                let sheets = FENCES.lock().map(|f| f.get(i).map(|f| f.sheets.len()).unwrap_or(1)).unwrap_or(1);
                mm.ptMinTrackSize.x = min_fence_width(sheets);
            }
            0
        }
        // the bar's colour or opacity changed: repaint at once (the broadcast reaches owned popups too)
        m if m == winrust_common::style::msg() => { winrust_common::style::reload(); InvalidateRect(h, ptr::null(), 0); 0 }
        // the system move/resize (WM_NCHITTEST's HTCAPTION / HT edges) has ended: keep the new place and size
        WM_EXITSIZEMOVE => {
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetWindowRect(h, &mut rc);
            if let Ok(mut f) = FENCES.lock() { if let Some(f) = f.get_mut(i) { f.x = rc.left; f.y = rc.top; f.w = rc.right - rc.left; f.h = rc.bottom - rc.top; } }
            save();
            0
        }
        WM_RENAME_TAB => { open_tab_edit(h, wp); 0 }
        WM_PAINT => {
            // a layered window: the paint validates the region and draws the whole surface through UpdateLayeredWindow
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            EndPaint(h, &ps);
            if !dc.is_null() { paint(h, i); }
            0
        }
        WM_LBUTTONDOWN => {
            SetFocus(h);
            lower_fence(h); // focus must not bring a fence over application windows
            let pt = mouse_point(lp);
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(h, &mut rc);
            // the live client size, not the saved one: the two drift apart while a drag is in progress
            let w = rc.right - rc.left;
            let n = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).map(|s| s.items.len())).unwrap_or(0);
            // the edges resize through WM_NCHITTEST (the system), so only the client area arrives here
            if pt.y < title_h() {
                clear_selections(); // pressing a tab, "+" or blank title-bar space cancels item highlights
                // a tab: switch the active sheet; the "+" at its right adds one. The lock is taken and dropped
                // before any repaint: paint re-enters and takes the same lock (a let-chain held it across the call)
                let mut left = sc(TITLE_INSET);
                let nsheets = FENCES.lock().map(|f| f.get(i).map(|f| f.sheets.len()).unwrap_or(0)).unwrap_or(0);
                let mut hit: Option<(usize, i32)> = None;
                for k in 0..nsheets { let start = left; let right = left + tab_width(k); if pt.x >= start && pt.x < right { hit = Some((k, start)); } left = right + sc(TAB_GAP); }
                if let Some((k, tab_left)) = hit {
                    trace(&format!("fence{i} down tab{k}"));
                    // commit an open rename before the active tab changes, else its deferred focus-loss commit would land on tab k
                    close_tab_edit(true);
                    let switched = FENCES.lock().ok().is_some_and(|mut f| f.get_mut(i).is_some_and(|f| {
                        let switched = f.active != k;
                        f.active = k;
                        f.sel.borrow_mut().clear();
                        switched
                    }));
                    if switched { save(); } // remember where each fence was left, beyond this session
                    InvalidateRect(h, ptr::null(), 0);
                    // a plain click switches here; moving past the drag threshold turns the press into a sheet drag
                    let mut sp = pt; ClientToScreen(h, &mut sp);
                    *SHEET_DRAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(SheetDrag {
                        fence: i, from: k, start_x: sp.x, start_y: sp.y,
                        grab_x: pt.x - tab_left, grab_y: pt.y - sc(4), dragging: false, target: None,
                    });
                    SetCapture(h);
                    return 0;
                }
                if pt.x >= left && pt.x < left + sc(PLUS_W) {
                    trace("down plus");
                    let added = FENCES.lock().ok().and_then(|mut f| {
                        let f = f.get_mut(i)?;
                        if f.sheets.len() >= MAX_SHEETS { return None; }
                        let n = f.sheets.len() + 1;
                        f.sheets.push(Sheet::new(&default_sheet_title(n)));
                        f.active = f.sheets.len() - 1;
                        Some(())
                    });
                    if added.is_some() { fit_min_width(h, i); save(); InvalidateRect(h, ptr::null(), 0); }
                    return 0;
                }
                // the title bar: move the fence. The track stores SCREEN coordinates: the window moves under the
                // pointer during the drag, so client coordinates would shift with every step and the fence lagged
                let mut sp = pt; ClientToScreen(h, &mut sp);
                let mut origin = POINT { x: 0, y: 0 }; ClientToScreen(h, &mut origin);
                *TRACK.lock().unwrap_or_else(|e| e.into_inner()) = Some((h as isize, 0, sp.x, sp.y, origin.x, origin.y, 0));
                SetCapture(h);
                return 0;
            }
            let item_hit = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).and_then(|sh| item_at(pt, sh, w, n)));
            if let Some(k) = item_hit {
                trace(&format!("fence{i} down item{k}"));
                let ctrl = GetKeyState(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL as i32) < 0;
                let shift = GetKeyState(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT as i32) < 0;
                if let Some(mut d) = press_item(i, k, ctrl, shift) {
                    let mut sp = pt; ClientToScreen(h, &mut sp);
                    d.start_x = sp.x; d.start_y = sp.y;
                    *ITEM_DRAG.lock().unwrap_or_else(|e| e.into_inner()) = Some(d);
                    SetCapture(h);
                }
                InvalidateRect(h, ptr::null(), 0);
                return 0;
            }
            clear_selections(); // blank body of a fence: same as clicking its chrome
            // Holding the left button on blank space starts a rubber-band selection over the active sheet's items.
            let start = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            *MARQUEE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Marquee { fence: i, start, current: start });
            SetCapture(h);
            trace(&format!("fence{i} down background -> marquee start ({},{})", start.x, start.y));
            InvalidateRect(h, ptr::null(), 0);
            0
        }
        WM_LBUTTONDBLCLK => {
            let pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            // a double click on a tab renames it (the press that made it a double click switched to that tab)
            if pt.y < title_h() { open_tab_edit(h, i); return 0; }
            let (w, n) = FENCES.lock().map(|f| f.get(i).map(|f| (f.w, f.sheets.get(f.active).map(|s| s.items.len()).unwrap_or(0)))).ok().flatten().unwrap_or((0, 0));
            let hit = FENCES.lock().ok().and_then(|f| f.get(i).and_then(|f| f.sheets.get(f.active)).and_then(|sh| item_at(pt, sh, w, n)));
            if let Some(k) = hit {
                let target = (|| {
                    let f = FENCES.lock().ok()?;
                    let f = f.get(i)?;
                    let s = f.sheets.get(f.active)?;
                    let name = s.items.get(k)?.clone();
                    let path = item_path(s, &name);
                    let is_dir = path.is_dir();
                    Some((path, is_dir))
                })();
                if let Some((path, is_dir)) = target { activate(h, path, is_dir); }
            }
            0
        }
        WM_RBUTTONUP => { context_menu(h, i, POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 }); 0 }
        // a right click on the title bar or an edge (non-client after WM_NCHITTEST) opens the same menu
        WM_NCRBUTTONUP => {
            let mut pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            ScreenToClient(h, &mut pt);
            context_menu(h, i, pt);
            0
        }
        WM_SETCURSOR => {
            let sheet_dragging = SHEET_DRAG.lock().map(|d| d.as_ref().is_some_and(|d| d.dragging)).unwrap_or(false);
            let item_dragging = ITEM_DRAG.lock().map(|d| d.as_ref().is_some_and(|d| d.dragging)).unwrap_or(false);
            if sheet_dragging || item_dragging { SetCursor(LoadCursorW(ptr::null_mut(), IDC_SIZEALL)); 1 } else { DefWindowProcW(h, m, wp, lp) }
        }
        WM_MOUSEMOVE => {
            if update_marquee_move(h, i, lp) { return 0; }
            if update_item_drag_move(h, i, lp) { return 0; }
            if update_sheet_drag_move(h, i, lp) { return 0; }
            // re-entrancy guard: SetWindowPos below can dispatch messages back into this proc while the track state
            // is away; the async position change keeps the sync SendMessage path out of the drag entirely
            if IN_MOVE.swap(true, Relaxed) { return 0; }
            let track = TRACK.lock().unwrap_or_else(|e| e.into_inner()).take();
            // only the move is tracked by hand (a drag that ends over another fence merges into it); the resize
            // is the system's (WM_NCHITTEST's HT edges), (x0,y0) = the pointer's screen point at press,
            // (w0,h0) = the window's screen origin then
            if let Some((hwnd, mode, x0, y0, w0, h0, _)) = track {
                let pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                let mut sp = pt; ClientToScreen(h, &mut sp);
                let (nx, ny) = (w0 + (sp.x - x0), h0 + (sp.y - y0));
                trace(&format!("move mode{mode} -> ({nx},{ny})"));
                let _ = SetWindowPos(h, ptr::null_mut(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS);
                if let Ok(mut f) = FENCES.lock() { if let Some(f) = f.get_mut(i) { f.x = nx; f.y = ny; } }
                TRACK.lock().unwrap_or_else(|e| e.into_inner()).replace((hwnd, mode, x0, y0, w0, h0, 0));
                IN_MOVE.store(false, Relaxed);
                return 0;
            }
            IN_MOVE.store(false, Relaxed);
            0
        }
        WM_KEYDOWN => {
            let vk = wp as u16;
            let ctrl = GetKeyState(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL as i32) < 0;
            if vk == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RETURN {
                let selected = selection_indices(i);
                if !selected.is_empty() { open_items(h, i, &selected); return 0; }
            } else if vk == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE {
                clear_selections();
                return 0;
            } else if ctrl && vk == b'A' as u16 {
                select_all_items(i);
                return 0;
            }
            DefWindowProcW(h, m, wp, lp)
        }
        WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => { clear_selections(); DefWindowProcW(h, m, wp, lp) }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            trace(&format!("up/capturechanged msg={m}"));
            // ReleaseCapture() dispatches WM_CAPTURECHANGED synchronously back into this proc: both states are taken
            // and every lock dropped BEFORE releasing, so the re-entrant arm does not deadlock or finish twice.
            let marquee = MARQUEE.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(q) = marquee {
                if q.fence == i {
                    if m == WM_LBUTTONUP { ReleaseCapture(); }
                    return 0;
                }
            }
            let item_drag = ITEM_DRAG.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(d) = item_drag {
                if m == WM_LBUTTONUP {
                    if d.dragging {
                        let pt = mouse_point(lp);
                        let mut drop = pt; ClientToScreen(h, &mut drop);
                        // Over an unselected cell of this same fence: manually reposition the dragged selection.
                        // Over the dragged cells themselves: no-op. Outside all fences on the desktop: release.
                        if let Some(target) = item_reorder_target(i, pt, drop) { reorder_items_at(h, i, target); }
                        else { finish_item_drag(h, i, drop); }
                    } else if d.collapse_on_up {
                        if let Ok(mut fences) = FENCES.lock() {
                            if let Some(f) = fences.get_mut(i) { f.sel.borrow_mut().select_only(d.item); }
                        }
                        InvalidateRect(h, ptr::null(), 0);
                    }
                    ReleaseCapture();
                } else if d.dragging {
                    invalidate_fence(i);
                }
                return 0;
            }
            let sheet = SHEET_DRAG.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(d) = sheet {
                if let Some(SheetDrop::Fence { fence, .. }) = d.target { if fence != i { invalidate_fence(fence); } }
                if m == WM_LBUTTONUP {
                    if d.dragging {
                        let pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                        let mut drop = pt;
                        ClientToScreen(h, &mut drop);
                        let destroyed = drop_dragged_sheet(h, i, d, drop);
                        if !destroyed { ReleaseCapture(); }
                    } else {
                        ReleaseCapture();
                    }
                } else if d.dragging {
                    invalidate_fence(i);
                }
                return 0;
            }
            let track = TRACK.lock().unwrap_or_else(|e| e.into_inner()).take();
            if m == WM_LBUTTONUP {
                if let Some((_, mode, _, _, wx, wy, _)) = track {
                    // a move that ends over another fence merges into it: the sheets go there, this fence goes away.
                    // An over-capacity merge is refused and already restored to (wx, wy); persist that original place.
                    match if mode == 0 { merge_if_over(h, i, (wx, wy)) } else { MergeAttempt::NoTarget } {
                        MergeAttempt::Merged => return 0,
                        MergeAttempt::Full => { save(); ReleaseCapture(); return 0; }
                        MergeAttempt::NoTarget => {}
                    }
                    save();
                    ReleaseCapture();
                }
            }
            0
        }
        WM_DESTROY => { trace("fence destroy"); let _ = RevokeDragDrop(windows::Win32::Foundation::HWND(h)); 0 }
        _ => DefWindowProcW(h, m, wp, lp),
    }
    }
}

// ---------- drops: desktop icons land in the active sheet ----------

use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

#[implement(IDropTarget)]
struct FenceDrop { fence: usize, sheet_items: std::cell::RefCell<Vec<String>> }

/// The paths of an HDROP data object, exactly like sh.rs's own extractor.
fn dropped_paths(o: &IDataObject) -> windows::core::Result<Vec<PathBuf>> {
    unsafe {
        let fmt = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let mut med = o.GetData(&fmt)?;
        let hd = HDROP(med.u.hGlobal.0);
        let mut out = vec![];
        for i in 0..DragQueryFileW(hd, u32::MAX, None) {
            let mut buf = vec![0u16; DragQueryFileW(hd, i, None) as usize + 1];
            let n = DragQueryFileW(hd, i, Some(&mut buf)) as usize;
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..n])));
        }
        ReleaseStgMedium(&mut med);
        Ok(out)
    }
}

/// Names a drop would actually add to a sheet, preserving order and dropping duplicates against the sheet and within
/// the incoming batch.
fn new_names(existing: &[String], incoming: &[String]) -> Vec<String> {
    let mut fresh: Vec<String> = vec![];
    for name in incoming {
        if !existing.contains(name) && !fresh.contains(name) { fresh.push(name.clone()); }
    }
    fresh
}

/// The effect a fence reports for a desktop-item drag. Putting an icon in a fence only records its name in the sheet;
/// the file stays where it is. Report COPY (only if the drag source permits it) so the OLE source never believes its
/// files were moved and never removes them. Anything the fence will not accept is NONE; MOVE is never advertised.
fn fence_drop_effect(allowed: u32, accepted: bool) -> DROPEFFECT {
    if accepted { DROPEFFECT(allowed & DROPEFFECT_COPY.0) } else { DROPEFFECT_NONE }
}

impl FenceDrop {
    /// The names of the dropped paths that live on the desktop: the user's own desktop folder and the public
    /// desktop (the listing merges both), so a public icon like Steam's drops in as well as a private one.
    fn desktop_names(&self, o: &IDataObject) -> Vec<String> {
        let dirs: Vec<PathBuf> = sh::desktop_dirs();
        dropped_paths(o).unwrap_or_default().into_iter()
            .filter(|p| p.parent().is_some_and(|d| dirs.iter().any(|o| o == d)))
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect()
    }

    /// Names cached by DragEnter/DragOver that the active sheet of this fence would newly accept. A folder-mirror
    /// sheet, a missing fence or duplicates return an empty list.
    fn pending_names(&self) -> Vec<String> {
        let incoming = self.sheet_items.borrow();
        let existing = FENCES.lock().ok().and_then(|f| {
            let s = f.get(self.fence)?.sheets.get(f.get(self.fence)?.active)?;
            s.dir().is_none().then(|| s.items.clone())
        });
        existing.map_or_else(Vec::new, |items| new_names(&items, &incoming))
    }
}

impl IDropTarget_Impl for FenceDrop_Impl {
    fn DragEnter(&self, o: windows::core::Ref<'_, IDataObject>, _k: MODIFIERKEYS_FLAGS, _pt: &windows::Win32::Foundation::POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> {
        let allowed = unsafe { (*e).0 };
        unsafe { *e = DROPEFFECT_NONE };
        let names = self.desktop_names(o.ok()?);
        *self.sheet_items.borrow_mut() = names;
        let accepted = !self.pending_names().is_empty();
        unsafe { *e = fence_drop_effect(allowed, accepted) };
        Ok(())
    }
    fn DragOver(&self, _k: MODIFIERKEYS_FLAGS, _pt: &windows::Win32::Foundation::POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> {
        let allowed = unsafe { (*e).0 };
        let accepted = !self.pending_names().is_empty();
        unsafe { *e = fence_drop_effect(allowed, accepted) };
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> { *self.sheet_items.borrow_mut() = vec![]; Ok(()) }
    fn Drop(&self, o: windows::core::Ref<'_, IDataObject>, _k: MODIFIERKEYS_FLAGS, _pt: &windows::Win32::Foundation::POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> {
        let allowed = unsafe { (*e).0 };
        unsafe { *e = DROPEFFECT_NONE };
        let names = self.desktop_names(o.ok()?);
        // Only accept a drop the source offered as COPY. The sheet is an organizational reference: no file is moved,
        // copied or deleted, and an allowed MOVE-only drag is refused rather than accepted under a false effect.
        if names.is_empty() || allowed & DROPEFFECT_COPY.0 == 0 { self.sheet_items.borrow_mut().clear(); return Ok(()); }
        let mut took = false;
        let hwnd = FENCES.lock().ok().and_then(|f| f.get(self.fence).map(|f| f.hwnd.get()));
        if let Ok(mut f) = FENCES.lock() {
            if let Some(s) = f.get_mut(self.fence).and_then(|f| f.sheets.get_mut(f.active)).filter(|s| s.dir().is_none()) {
                for n in names { if !s.items.contains(&n) { s.items.push(n); took = true; } }
                if took { unsafe { *e = fence_drop_effect(allowed, true) }; }
            }
        }
        self.sheet_items.borrow_mut().clear();
        if took {
            save();
            // the fence shows the new items at once and the desktop hides them (the drop itself repaints nothing)
            if let Some(hwnd) = hwnd.filter(|h| *h != 0) {
                unsafe { InvalidateRect(hwnd as *mut _, ptr::null(), 0); reload_desktop(hwnd as *mut _); }
            }
        }
        Ok(())
    }
}

fn register_drop(hwnd: isize, i: usize) {
    let t: IDropTarget = FenceDrop { fence: i, sheet_items: Default::default() }.into();
    unsafe { let _ = RegisterDragDrop(windows::Win32::Foundation::HWND(hwnd as *mut _), &t); }
}

/// Modern Windows folder picker (IFileOpenDialog with FOS_PICKFOLDERS). Unlike SHBrowseForFolder it supports the
/// OneDrive / cloud sync-root namespace and returns the real filesystem path via SIGDN_FILESYSPATH. None = cancelled.
fn pick_folder(owner: HWND) -> Option<String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
        dialog.Show(Some(windows::Win32::Foundation::HWND(owner as *mut _))).ok()?;
        let item = dialog.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        Some(crate::openwith::take(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fence_with(items: &[&str]) -> Fence {
        let mut s = Sheet::new("f");
        s.items = items.iter().map(|s| s.to_string()).collect();
        Fence { sheets: vec![s], active: 0, x: 10, y: 20, w: 300, h: 260, hwnd: std::cell::Cell::new(0), sel: std::cell::RefCell::new(Selection::default()) }
    }

    fn fence_titles(titles: &[&str]) -> Fence {
        let mut f = fence_with(&[]);
        f.sheets = titles.iter().map(|t| Sheet::new(t)).collect();
        f
    }

    fn titles(f: &Fence) -> Vec<String> { f.sheets.iter().map(|s| s.title.clone()).collect() }

    #[test]
    fn each_fence_remembers_its_active_sheet_and_old_files_keep_the_last() {
        ui::set_dpi(96);
        let mut a = fence_titles(&["A", "B", "C"]);
        a.active = 1;
        let mut b = fence_titles(&["X", "Y"]);
        b.active = 0;
        b.w = 400;
        let text = save_text(&[a, b]);
        assert!(text.contains("fence\t10\t20\t300\t260\nactive\t1\nsheet\tA"));
        assert!(text.contains("fence\t10\t20\t400\t260\nactive\t0\nsheet\tX"));
        let back = load_text(&text);
        assert_eq!(back.len(), 2);
        assert_eq!((back[0].active, titles(&back[0])), (1, vec!["A".to_string(), "B".into(), "C".into()]));
        assert_eq!((back[1].active, titles(&back[1])), (0, vec!["X".to_string(), "Y".into()]));
        // a stale index is clamped to a real tab
        assert_eq!(load_text(&text.replacen("active\t1", "active\t99", 1))[0].active, 2);
        // files written before the active line existed keep the old last-sheet behaviour
        let old = "fence\t10\t20\t400\t300\nsheet\tA\titems\ticons\t100\nsheet\tB\titems\ticons\t100\n";
        assert_eq!(load_text(old)[0].active, 1);
    }

    #[test]
    fn tabs_reorder_within_their_own_fence() {
        ui::set_dpi(96);
        let mut f = fence_titles(&["A", "B", "C", "D"]);
        f.active = 0;
        let mut fences = vec![f];
        let moved = move_sheet(&mut fences, 0, 0, 0, 2).unwrap();
        assert_eq!((moved.target, moved.at, moved.removed_hwnd), (0, 2, 0));
        assert_eq!(titles(&fences[0]), ["B", "C", "A", "D"]);
        assert_eq!(fences[0].active, 2); // selection follows the moved sheet
        let moved = move_sheet(&mut fences, 0, 2, 0, 0).unwrap();
        assert_eq!(moved.at, 0);
        assert_eq!(titles(&fences[0]), ["A", "B", "C", "D"]);
        assert_eq!(fences[0].active, 0);
        assert!(move_sheet(&mut fences, 0, 1, 0, 1).is_none());
        assert!(move_sheet(&mut fences, 0, 1, 0, 4).is_none());
        assert_eq!(titles(&fences[0]), ["A", "B", "C", "D"]);
    }

    #[test]
    fn a_dragged_tab_can_join_another_fence_and_takes_the_focus_there() {
        let mut a = fence_titles(&["A", "B", "C"]);
        a.active = 1;
        a.hwnd.set(11);
        let b = Fence { hwnd: std::cell::Cell::new(22), ..fence_titles(&["X", "Y"]) };
        let mut fences = vec![a, b];
        let moved = move_sheet(&mut fences, 0, 1, 1, 1).unwrap();
        assert_eq!((moved.target, moved.at, moved.removed_hwnd), (1, 1, 0));
        assert_eq!(titles(&fences[0]), ["A", "C"]);
        assert_eq!(fences[0].active, 1); // the next sheet takes the gap left behind
        assert_eq!(titles(&fences[1]), ["X", "B", "Y"]);
        assert_eq!(fences[1].active, 1);
        // moving the last sheet back to the end of the first fence
        let moved = move_sheet(&mut fences, 1, 2, 0, 2).unwrap();
        assert_eq!(moved.target, 0);
        assert_eq!(titles(&fences[0]), ["A", "C", "Y"]);
        assert_eq!(fences[0].active, 2);
        assert_eq!(titles(&fences[1]), ["X", "B"]);
        assert_eq!(fences[1].active, 1);
    }

    #[test]
    fn a_single_sheet_fence_moves_as_a_whole_into_another() {
        let a = Fence { hwnd: std::cell::Cell::new(123), ..fence_titles(&["S"]) };
        let b = Fence { hwnd: std::cell::Cell::new(456), ..fence_titles(&["X", "Y"]) };
        let mut fences = vec![a, b];
        let moved = move_sheet(&mut fences, 0, 0, 1, 2).unwrap();
        assert_eq!((moved.target, moved.at, moved.removed_hwnd), (0, 2, 123));
        assert_eq!(fences.len(), 1);
        assert_eq!(titles(&fences[0]), ["X", "Y", "S"]);
        assert_eq!(fences[0].active, 2);
        assert_eq!(fences[0].hwnd.get(), 456);
    }

    #[test]
    fn a_full_fence_refuses_a_dropped_sheet_without_changing_either() {
        let mut src = fence_titles(&["A", "B"]);
        src.active = 1;
        let mut full = fence_with(&[]);
        full.sheets = (0..MAX_SHEETS).map(|k| Sheet::new(&format!("T{k}"))).collect();
        let mut fences = vec![src, full];
        assert!(move_sheet(&mut fences, 0, 1, 1, 0).is_none());
        assert_eq!(titles(&fences[0]), ["A", "B"]);
        assert_eq!(fences[0].active, 1);
        assert_eq!(fences[1].sheets.len(), MAX_SHEETS);
        // reordering inside a full fence still works
        assert!(move_sheet(&mut fences, 1, 0, 1, MAX_SHEETS - 1).is_some());
        assert_eq!(fences[1].active, MAX_SHEETS - 1);
    }

    #[test]
    fn tearing_a_sheet_off_makes_a_new_fence_and_keeps_the_neighbour_active() {
        let mut f = fence_titles(&["A", "B", "C"]);
        f.active = 1;
        f.w = 500;
        f.h = 400;
        let mut fences = vec![f];
        let idx = detach_sheet_at(&mut fences, 0, 1, 100, 200, 500, 400).unwrap();
        assert_eq!(idx, 1);
        assert_eq!(titles(&fences[0]), ["A", "C"]);
        assert_eq!(fences[0].active, 1);
        assert_eq!(titles(&fences[1]), ["B"]);
        assert_eq!(fences[1].active, 0);
        assert_eq!((fences[1].x, fences[1].y, fences[1].w, fences[1].h), (100, 200, 500, 400));
        // tearing the other draggable sheet leaves [A] alone; a one-sheet fence cannot be torn further
        let idx2 = detach_sheet_at(&mut fences, 0, 1, 10, 20, 500, 400).unwrap();
        assert_eq!(titles(&fences[0]), ["A"]);
        assert_eq!(fences[0].active, 0);
        assert_eq!(titles(&fences[idx2]), ["C"]);
        assert!(detach_sheet_at(&mut fences, 0, 0, 0, 0, 500, 400).is_none());
        assert_eq!(fences.len(), 3);
        assert_eq!(titles(&fences[0]), ["A"]);
        let mut single = vec![fence_titles(&["only"])];
        assert!(detach_sheet_at(&mut single, 0, 0, 0, 0, 320, 260).is_none());
        assert_eq!(single.len(), 1);
    }

    #[test]
    fn drop_slots_use_tab_centres_and_tear_off_fences_stay_on_screen() {
        ui::set_dpi(96);
        let centre = |k: usize| sc(TITLE_INSET) + k as i32 * (tab_width(k) + sc(TAB_GAP)) + tab_width(k) / 2;
        assert_eq!(tab_insert_slot(0, 3), 0);
        assert_eq!(tab_insert_slot(centre(0), 3), 0);
        assert_eq!(tab_insert_slot(centre(0) + 1, 3), 1);
        assert_eq!(tab_insert_slot(centre(1) - 1, 3), 1);
        assert_eq!(tab_insert_slot(centre(2) + 1, 3), 3);
        assert_eq!(tab_insert_slot(10_000, 3), 3);
        assert_eq!(reorder_index(0, 0), None);
        assert_eq!(reorder_index(0, 1), None);
        assert_eq!(reorder_index(0, 2), Some(1));
        assert_eq!(reorder_index(2, 0), Some(0));
        assert_eq!(reorder_index(2, 2), None);
        assert_eq!(reorder_index(2, 3), None);
        assert!(tab_marker_x(0) < tab_marker_x(1) && tab_marker_x(1) < tab_marker_x(3));
        assert!(!drag_passed(4, -4, 4, 4));
        assert!(drag_passed(5, 0, 4, 4));
        assert!(drag_passed(0, -5, 4, 4));
        assert_eq!(detached_position(-100, -50, 400, 300, 0, 0, 1920, 1080), (0, 0));
        assert_eq!(detached_position(1800, 1000, 400, 300, 0, 0, 1920, 1080), (1520, 780));
        assert_eq!(detached_position(500, 400, 2500, 1400, 0, 0, 1920, 1080), (0, 0));
    }

    #[test]
    fn only_the_grip_resizes_and_each_side_uses_its_own_axis() {
        ui::set_dpi(96);
        let (w, h, edge) = (400, 300, 6);
        // a real on-screen window origin: WM_NCHITTEST reports screen coordinates, not client ones
        let origin = POINT { x: 820, y: 224 };
        let hit = |x: i32, y: i32| fence_hit_test(POINT { x: origin.x + x, y: origin.y + y }, origin, w, h, edge);
        assert_eq!(hit(200, 150), HTCLIENT);
        assert_eq!(hit(w / 2, h / 2), HTCLIENT);
        assert_eq!(hit(w - edge - 1, h / 2), HTCLIENT);
        assert_eq!(hit(w - edge, h / 2), HTRIGHT);
        assert_eq!(hit(w - 1, h - edge - 1), HTRIGHT);
        assert_eq!(hit(w / 2, h - edge), HTBOTTOM);
        assert_eq!(hit(w - edge - 1, h - 1), HTBOTTOM);
        assert_eq!(hit(w / 2, 0), HTTOP);
        assert_eq!(hit(0, h / 2), HTLEFT);
        assert_eq!(hit(0, 0), HTTOPLEFT);
        assert_eq!(hit(w - 1, 0), HTTOPRIGHT);
        assert_eq!(hit(0, h - 1), HTBOTTOMLEFT);
        assert_eq!(hit(w - 1, h - 1), HTBOTTOMRIGHT);
        assert_eq!(hit(w - edge, h - edge), HTBOTTOMRIGHT);
        // the blank title bar stays client area: it drags the fence and shows the arrow, never a resize pointer
        assert_eq!(hit(w - 90, 15), HTCLIENT);
        assert_eq!(hit(w - edge - 1, 15), HTCLIENT);
        assert_eq!(hit(10, 15), HTCLIENT);
        assert_eq!(hit(w - edge, 15), HTRIGHT);
    }

    #[test]
    fn minimum_width_fits_every_tab_plus_and_a_trailing_drag_gap() {
        ui::set_dpi(96);
        let (tab, gap) = (sc(64), sc(TAB_GAP));
        let control_inset = sc(PLUS_W) + sc(PLUS_TRAILING_GAP) + sc(EDGE).max(6).max(sc(TITLE_INSET));
        assert_eq!(min_fence_width(1), sc(TITLE_INSET) + tab + gap + control_inset);
        assert_eq!(min_fence_width(5), sc(TITLE_INSET) + 5 * (tab + gap) + control_inset);
        assert_eq!(min_fence_width(5) - min_fence_width(4), tab + gap);
        // at the minimum width the "+" is followed by one whole "+"-width of blank, grabbable title bar before the grip
        assert_eq!(PLUS_TRAILING_GAP, PLUS_W);
        assert_eq!(plus_left(5) + sc(PLUS_W) + sc(PLUS_TRAILING_GAP), min_fence_width(5) - sc(EDGE));
        assert!(plus_left(5) + sc(PLUS_W) < min_fence_width(5) - sc(EDGE));
        ui::set_dpi(192);
        assert_eq!(plus_left(5), 672);
        assert_eq!(min_fence_width(5), 772); // old 728 + one 22-DIP "+" width at 200%
    }

    #[test]
    fn a_narrow_saved_fence_widens_to_its_tab_bar() {
        ui::set_dpi(96);
        let mut s = String::from("fence\t10\t20\t40\t20\n");
        for k in 0..5 { s.push_str(&format!("sheet\t{k}\titems\ticons\t100\n")); }
        let fences = load_text(&s);
        assert_eq!(fences.len(), 1);
        assert_eq!(fences[0].w, min_fence_width(5));
        assert_eq!(fences[0].h, sc(80));
    }

    #[test]
    fn fences_survive_a_save_load_round_trip() {
        let mut s = Sheet::new("资料");
        s.folder = Some(PathBuf::from(r"D:\docs"));
        s.view = View::List;
        s.scale = 125;
        let mut f = fence_with(&["微信.lnk", "报告.docx"]);
        f.x = 12; f.y = 34; f.w = 400; f.h = 300;
        f.sheets.push(s);
        let back = load_text(&save_text(&[f]));
        assert_eq!(back.len(), 1);
        let f = &back[0];
        assert_eq!((f.x, f.y, f.w, f.h), (12, 34, 400, 300));
        assert_eq!(f.sheets.len(), 2);
        assert_eq!(f.sheets[0].items, ["微信.lnk", "报告.docx"]);
        assert_eq!(f.sheets[0].scale, desktop::desktop_scale()); // a new sheet starts at the desktop's size
        assert_eq!(f.sheets[1].folder.as_deref(), Some(Path::new(r"D:\docs")));
        assert_eq!(f.sheets[1].view, View::List);
        assert_eq!(f.sheets[1].scale, 125);
    }

    #[test]
    fn an_empty_file_loads_nothing_and_bad_lines_are_skipped() {
        assert!(load_text("").is_empty());
        assert!(load_text("fence\t1\t2\nsheet\nitem\nrubbish").iter().all(|f| f.sheets.is_empty()));
    }

    #[test]
    fn old_pixel_sizes_map_onto_the_desktop_presets() {
        assert_eq!(parse_scale("16"), 75);
        assert_eq!(parse_scale("32"), 100);
        assert_eq!(parse_scale("48"), 125);
        assert_eq!(parse_scale("85"), 85);
        assert_eq!(parse_scale("junk"), 100);
    }

    #[test]
    fn a_bar_colour_is_dark_or_light_by_its_luminance() {
        assert!(luminance(0x101010) < 0.5);
        assert!(luminance(0xF0F0F0) > 0.5);
    }

    #[test]
    fn a_whole_fence_merge_is_atomic_when_the_combined_tab_count_exceeds_the_limit() {
        let mut src = fence_titles(&["A", "B"]);
        src.active = 1;
        src.sel.borrow_mut().select_only(1);
        let mut dst = fence_titles(&[]);
        dst.sheets = (0..MAX_SHEETS - 1).map(|k| Sheet::new(&format!("T{k}"))).collect(); // 31 sheets: one slot left
        dst.active = MAX_SHEETS - 2;
        let before_dst = titles(&dst);
        let mut fences = vec![src, dst];
        // 31 + 2 = 33 > 32: neither side loses or reorders anything.
        assert!(!merge_all_sheets(&mut fences, 0, 1));
        assert_eq!(titles(&fences[0]), ["A", "B"]);
        assert_eq!((fences[0].active, fences[0].sel.borrow().items.clone()), (1, vec![1]));
        assert_eq!(titles(&fences[1]), before_dst);
        assert_eq!(fences[1].active, MAX_SHEETS - 2);
        assert!(!merge_all_sheets(&mut fences, 1, 1)); // a fence never merges into itself
        assert_eq!(titles(&fences[1]), before_dst);
        // With exactly enough room the whole source is appended, in order, and the target activates its last sheet.
        fences[1].sheets.pop(); // 30 + 2 = 32
        assert!(merge_all_sheets(&mut fences, 0, 1));
        assert!(fences[0].sheets.is_empty());
        assert_eq!(fences[0].active, 0);
        let merged = titles(&fences[1]);
        assert_eq!(merged.len(), MAX_SHEETS);
        assert_eq!(&merged[merged.len() - 2..], ["A", "B"]);
        assert_eq!(fences[1].active, MAX_SHEETS - 1);
    }

    #[test]
    fn fence_item_drops_report_only_a_non_destructive_allowed_copy() {
        use windows::Win32::System::Ole::{DROPEFFECT_LINK, DROPEFFECT_MOVE};
        let all = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
        assert_eq!(fence_drop_effect(all.0, true), DROPEFFECT_COPY);
        assert_eq!(fence_drop_effect(DROPEFFECT_COPY.0, true), DROPEFFECT_COPY);
        assert_eq!(fence_drop_effect(DROPEFFECT_MOVE.0, true), DROPEFFECT_NONE); // MOVE-only source: refuse, never claim MOVE
        assert_eq!(fence_drop_effect(DROPEFFECT_LINK.0, true), DROPEFFECT_NONE);
        assert_eq!(fence_drop_effect(all.0, false), DROPEFFECT_NONE); // duplicate, folder-mirror sheet or ineligible target
        let existing = vec!["A".to_string(), "B".to_string()];
        let incoming = vec!["B".to_string(), "C".to_string(), "C".to_string(), "D".to_string()];
        assert_eq!(new_names(&existing, &incoming), ["C", "D"]);
        let only_duplicates = vec!["B".to_string(), "A".to_string()];
        assert!(new_names(&existing, &only_duplicates).is_empty());
    }

    #[test]
    fn item_selection_supports_multiple_toggle_ranges_and_release() {
        let mut s = Selection::default();
        assert!(s.items.is_empty()); // a fresh fence highlights nothing
        s.select_only(2);
        assert_eq!((s.items.as_slice(), s.anchor), (&[2][..], Some(2)));
        s.toggle(4);
        assert_eq!((s.items.as_slice(), s.anchor), (&[2, 4][..], Some(4))); // Ctrl-click adds
        s.toggle(2);
        assert_eq!((s.items.as_slice(), s.anchor), (&[4][..], Some(2))); // Ctrl-click removes again
        s.extend_to(1);
        assert_eq!((s.items.as_slice(), s.anchor), (&[1, 2][..], Some(2))); // Shift replaces the selection with the anchored range
        s.extend_to(3);
        assert_eq!((s.items.as_slice(), s.anchor), (&[2, 3][..], Some(2)));
        s.clear();
        assert!(s.items.is_empty() && s.anchor.is_none());
        s.select_all(4);
        assert_eq!((s.items.as_slice(), s.anchor), (&[0, 1, 2, 3][..], Some(0)));
        s.retain(2);
        assert_eq!((s.items.as_slice(), s.anchor), (&[0, 1][..], Some(0)));

        let mut items: Vec<String> = ["A", "B", "C", "D", "E"].into_iter().map(String::from).collect();
        assert_eq!(release_names(&mut items, &[3, 0, 3, 99]), 2); // unsorted, duplicate and stale indexes are safe
        assert_eq!(items, ["B", "C", "E"]);
        assert_eq!(release_names(&mut items, &[]), 0);
    }

    #[test]
    fn marquee_selects_items_whose_cells_intersect_the_dragged_rectangle() {
        ui::set_dpi(96);
        let mut sh = Sheet::new("range");
        sh.view = View::List;
        sh.items = (0..5).map(|k| format!("item{k}")).collect();
        let w = 400;
        let y0 = list_slot(0).0;
        let start = POINT { x: 100, y: y0 + 2 };
        let end = POINT { x: 150, y: list_slot(2).0 + 2 };
        assert_eq!(marquee_hits(&sh, w, start, end), [0, 1, 2]);
        assert_eq!(marquee_hits(&sh, w, end, start), [0, 1, 2], "dragging up-left selects the same range");
        assert!(marquee_hits(&sh, w, start, start).is_empty(), "a plain click is not a band");
        assert!(marquee_hits(&sh, w, POINT { x: 100, y: y0 + 2 }, POINT { x: 150, y: y0 + 2 }).is_empty());
        assert!(marquee_hits(&sh, w, POINT { x: 100, y: list_slot(4).0 + 30 }, POINT { x: 150, y: list_slot(4).0 + 60 }).is_empty());
    }

    #[test]
    fn mirrored_folder_populates_and_refreshes_its_sheet_from_disk() {
        let base = std::env::temp_dir().join(format!("winrust-fence-mirror-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("子目录")).unwrap();
        fs::write(base.join("Beta.txt"), b"b").unwrap();
        fs::write(base.join("alpha.txt"), b"a").unwrap();
        fs::write(base.join("中文.txt"), b"zh").unwrap();
        let mut sh = Sheet::new("资料");
        sh.folder = Some(base.clone());
        assert!(refresh_sheet_folder(&mut sh));
        assert_eq!(sh.items, ["alpha.txt", "Beta.txt", "中文.txt", "子目录"]);
        assert!(!refresh_sheet_folder(&mut sh), "unchanged folder contents do not churn the sheet or selection");
        fs::write(base.join("new.txt"), b"n").unwrap();
        assert!(refresh_sheet_folder(&mut sh));
        assert!(sh.items.iter().any(|n| n == "new.txt"));
        fs::remove_file(base.join("new.txt")).unwrap();
        assert!(refresh_sheet_folder(&mut sh));
        assert!(!sh.items.iter().any(|n| n == "new.txt"));
        // An unavailable folder keeps the last good listing rather than blanking it on a transient error.
        let before = sh.items.clone();
        sh.folder = Some(base.join("missing"));
        assert!(!refresh_sheet_folder(&mut sh));
        assert_eq!(sh.items, before);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn mouse_packets_decode_signed_x_and_y_independently() {
        let pack = |x: i16, y: i16| (((y as u16 as u32) << 16) | x as u16 as u32) as isize;
        let p = mouse_point(pack(123, 456));
        assert_eq!((p.x, p.y), (123, 456)); // the old marquee bug reused x for y
        let p = mouse_point(pack(-20, -30)); // captured drags outside the window have negative client coordinates
        assert_eq!((p.x, p.y), (-20, -30));
        let p = mouse_point(pack(-20, 456));
        assert_eq!((p.x, p.y), (-20, 456));
    }

    #[test]
    fn cached_rgba_shell_icon_is_copied_to_the_scratch_surface_without_losing_color() {
        crate::ui::gdiplus_start();
        unsafe {
            use windows_sys::Win32::Graphics::GdiPlus::{GdipCreateBitmapFromScan0, GdipDisposeImage, GpBitmap, GpImage};
            let px = 32;
            let mut bits = vec![0xFF09_94DDu32; (px * px) as usize]; // premultiplied opaque Notepad-- blue, like the Shell cache
            let mut bitmap: *mut GpBitmap = ptr::null_mut();
            assert_eq!(GdipCreateBitmapFromScan0(px, px, px * 4, 0x000E_200Bu32 as i32, bits.as_mut_ptr() as *mut u8, &mut bitmap), 0);
            assert!(!bitmap.is_null());
            let scratch = Scratch::new(px, px).unwrap();
            draw_cached_icon_gp(scratch.dc, bitmap, px);
            let out = scratch.pixels();
            drop(scratch);
            assert_eq!(out[(px * px / 2) as usize], 0xFF09_94DD, "direct cached draw keeps the icon's fill and RGBA color");
            GdipDisposeImage(bitmap as *mut GpImage);
        }
    }

    #[test]
    fn a_mapped_sheet_defaults_its_title_to_the_folder_name() {
        assert_eq!(folder_sheet_title(Path::new(r"D:\OneDrive\项目资料")).as_deref(), Some("项目资料"));
        assert_eq!(folder_sheet_title(Path::new(r"D:\OneDrive\项目资料\")).as_deref(), Some("项目资料"));
        assert_eq!(folder_sheet_title(Path::new(r"C:\")), None); // drive roots have no final component
        assert!(looks_auto_sheet_title("Fence 6"));
        assert!(looks_auto_sheet_title("收纳格 12"));
        assert!(!looks_auto_sheet_title("Fence Project"));
        assert!(!looks_auto_sheet_title("我的项目资料"));
        // Mirrors saved before default naming migrate from an auto title; deliberate custom titles survive reload.
        let old = "fence\t10\t20\t400\t300\nsheet\tFence 6\tfolder\tD:\\OneDrive\\项目资料\ticons\t75\n";
        assert_eq!(load_text(old)[0].sheets[0].title, "项目资料");
        let custom = "fence\t10\t20\t400\t300\nsheet\t我的资料\tfolder\tD:\\OneDrive\\项目资料\ticons\t75\n";
        assert_eq!(load_text(custom)[0].sheets[0].title, "我的资料");
    }

    #[test]
    fn manual_item_reorder_moves_single_or_group_and_updates_selection() {
        let base = || ["A", "B", "C", "D", "E"].into_iter().map(String::from).collect::<Vec<_>>();
        let mut items = base();
        assert_eq!(reorder_selected_items(&mut items, &[1], 3), Some(vec![3]));
        assert_eq!(items, ["A", "C", "D", "B", "E"]);
        assert_eq!(reorder_selected_items(&mut items, &[3], 4), Some(vec![4]));
        assert_eq!(items, ["A", "C", "D", "E", "B"]); // empty trailing cell clamps to the last visible position
        let mut items = base();
        assert_eq!(reorder_selected_items(&mut items, &[3, 1], 4), Some(vec![3, 4]));
        assert_eq!(items, ["A", "C", "E", "B", "D"]); // a dragged multi-selection keeps its relative order
        let mut items = base();
        assert_eq!(reorder_selected_items(&mut items, &[1, 3], 3), None); // dropped on itself: no-op
        assert_eq!(items, base());
        assert_eq!(reorder_selected_items(&mut items, &[], 2), None);
        assert_eq!(reorder_selected_items(&mut items, &[1], 99), None);
    }

    #[test]
    fn drop_index_maps_icon_grid_and_list_rows() {
        ui::set_dpi(96);
        let mut sh = Sheet::new("drag");
        sh.view = View::Icons;
        sh.scale = 100;
        sh.items = (0..30).map(|k| format!("I{k}")).collect();
        let w = 800;
        let (_, cw, ch) = crate::desk_metrics::desktop_metrics(sh.scale);
        let (cw, ch) = (sc(cw).max(1), sc(ch).max(1));
        let cols = ((w - PAD * 2) / cw).max(1) as usize;
        let top = PAD + title_h();
        assert!(cols >= 2);
        assert_eq!(item_drop_index(&sh, w, POINT { x: PAD + 1, y: top + 1 }, 30), Some(0));
        assert_eq!(item_drop_index(&sh, w, POINT { x: PAD + cw + 1, y: top + 1 }, 30), Some(1));
        assert_eq!(item_drop_index(&sh, w, POINT { x: PAD + 1, y: top + ch + 1 }, 30), Some(cols));
        assert_eq!(item_drop_index(&sh, w, POINT { x: w + 500, y: top + ch * 50 }, 30), Some(29)); // empty trailing cell -> end
        assert_eq!(item_drop_index(&sh, w, POINT { x: 20, y: top - 1 }, 30), None); // title bar is not a drop target
        sh.view = View::List;
        assert_eq!(item_drop_index(&sh, w, POINT { x: 200, y: top + 2 }, 30), Some(0));
        assert_eq!(item_drop_index(&sh, w, POINT { x: 200, y: top + sc(ROW) * 2 + 2 }, 30), Some(2));
        assert_eq!(item_drop_index(&sh, w, POINT { x: 200, y: top + sc(ROW) * 99 }, 30), Some(29));
    }

    #[test]
    fn sheet_sort_matches_desktop_rules_and_mirror_order_round_trips() {
        let base = std::env::temp_dir().join(format!("winrust-fence-sort-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("zeta_dir")).unwrap();
        fs::create_dir_all(base.join("alpha_dir")).unwrap();
        for (name, size, stamp) in [("Alpha.txt", 1, 300u64), ("beta.txt", 3, 100), ("gamma.txt", 2, 200)] {
            let p = base.join(name);
            fs::write(&p, vec![b'x'; size]).unwrap();
            let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + stamp);
            fs::OpenOptions::new().write(true).open(&p).unwrap().set_modified(t).unwrap();
        }
        let mut sh = Sheet::new("资料");
        sh.folder = Some(base.clone());
        assert!(refresh_sheet_folder(&mut sh));
        assert!(sort_sheet_items(&mut sh, 0));
        assert_eq!(sh.items, ["alpha_dir", "zeta_dir", "Alpha.txt", "beta.txt", "gamma.txt"]);
        assert!(sort_sheet_items(&mut sh, 3));
        assert_eq!(sh.items, ["alpha_dir", "zeta_dir", "Alpha.txt", "gamma.txt", "beta.txt"]);
        assert!(sort_sheet_items(&mut sh, 1));
        assert_eq!(&sh.items[sh.items.len() - 3..], ["beta.txt", "gamma.txt", "Alpha.txt"]);
        let order = sh.items.clone();
        let mut f = fence_titles(&["placeholder"]);
        f.sheets[0] = sh;
        let back = load_text(&save_text(&[f]));
        assert_eq!(back[0].sheets[0].folder.as_deref(), Some(base.as_path()));
        assert_eq!(back[0].sheets[0].items, order, "a mirror's manual/sorted order survives save and load");
        let mut back_sh = back.into_iter().next().unwrap().sheets.into_iter().next().unwrap();
        assert!(!refresh_sheet_folder(&mut back_sh), "folder polling preserves the saved manual order");
        assert_eq!(back_sh.items, order);
        let _ = fs::remove_dir_all(&base);
    }
}
