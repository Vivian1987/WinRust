//! Bar settings: inline text field editing and saved-look rename/import helpers.

use super::*;

#[derive(Clone, PartialEq)]
pub(super) enum FieldMode {
    Import,
    Rename(usize),
}

/// The one text box open in the settings window, drawn in its row (no pop-up window).
#[derive(Clone)]
pub(super) struct Field {
    mode: FieldMode,
    text: String,
    caret: usize, // byte offset
    all: bool,    // the whole text is selected: typing replaces it
    error: String,
}

thread_local! {
    pub(super) static FIELD: RefCell<Option<Field>> = const { RefCell::new(None) };
    pub(super) static COPIED: Cell<Option<usize>> = const { Cell::new(None) }; // the look whose code was just copied
    pub(super) static ACTIVE_LOOK: RefCell<Option<String>> = const { RefCell::new(None) }; // the saved look clicked last
}

pub(super) fn clean_name(s: &str) -> String {
    let one: String = s.chars().map(|c| if matches!(c, '\t' | '\r' | '\n') { ' ' } else { c }).collect();
    one.trim().chars().take(60).collect::<String>().trim_end().to_string()
}

/// True when saved look `th` is on screen: its colors and opacity match now. The base theme may differ
/// (a look sits on top of any theme); a look that only changes the theme needs that theme.
pub(super) fn look_is_on(th: &i18n::style::Theme, now: &i18n::style::Theme) -> bool {
    let overlay = th.colors.iter().any(|&c| c != u32::MAX) || th.opacity != 100;
    th.colors == now.colors && th.opacity == now.opacity && (th.style == now.style || overlay)
}

/// The saved look that is lit in the list: the one clicked last while its colors are on, else one whose colors
/// match and whose base theme is current, else the first one whose colors match.
pub(super) fn active_look(list: &[i18n::style::Theme], now: &i18n::style::Theme) -> Option<usize> {
    let clicked = ACTIVE_LOOK.with(|a| a.borrow().clone());
    list.iter()
        .position(|t| clicked.as_deref() == Some(t.name.as_str()) && look_is_on(t, now))
        .or_else(|| list.iter().position(|t| look_is_on(t, now) && t.style == now.style))
        .or_else(|| list.iter().position(|t| look_is_on(t, now)))
}

pub(super) fn unique_look_name(list: &[i18n::style::Theme], base: &str) -> String {
    let taken = |n: &str| list.iter().any(|t| t.name.to_lowercase() == n.to_lowercase());
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} ({i})")).find(|n| !taken(n)).unwrap_or_else(|| base.to_string())
}

pub(super) fn open_field(mode: FieldMode, text: String) {
    let caret = text.len();
    FIELD.with(|f| *f.borrow_mut() = Some(Field { mode, text, caret, all: true, error: String::new() }));
    COPIED.set(None);
}

pub(super) fn rename_look(k: usize, s: &str) -> Result<(), String> {
    let name = clean_name(s);
    if name.is_empty() {
        return Err(t!("Имя не может быть пустым", "The name cannot be empty", ja: "名前は空にできません", pt: "O nome não pode ficar vazio", zh: "名称不能为空", tw: "名稱不可為空白", uk: "Ім'я не може бути порожнім").to_string());
    }
    let mut list = i18n::style::themes();
    let Some(old) = list.get(k).map(|t| t.name.clone()) else {
        return Err(t!("Этот вид больше не существует", "This look no longer exists", ja: "この外観はもうありません", pt: "Esta aparência não existe mais", zh: "此外观已不存在", tw: "此外觀已不存在", uk: "Цього вигляду більше не існує").to_string());
    };
    if list.iter().enumerate().any(|(i, t)| i != k && t.name.to_lowercase() == name.to_lowercase()) {
        return Err(t!("Такое имя уже есть", "That name is already used", ja: "その名前はすでに使われています", pt: "Esse nome já está em uso", zh: "该名称已被使用", tw: "此名稱已被使用", uk: "Таке ім'я вже існує").to_string());
    }
    if name == old {
        return Ok(());
    }
    list[k].name = name.clone();
    i18n::style::save_themes(&list);
    let mut wn = i18n::style::windows_looks();
    let mut changed = false;
    if wn.light == old {
        wn.light = name.clone();
        changed = true;
    }
    if wn.dark == old {
        wn.dark = name;
        changed = true;
    }
    if changed {
        let _ = i18n::style::set_windows_looks(&wn);
    }
    Ok(())
}

pub(super) fn import_code(s: &str) -> Result<(), String> {
    let Some(mut th) = i18n::style::Theme::from_share_code(s) else {
        return Err(t!("Это не код вида WinRust", "This is not a WinRust look code", ja: "WinRust の外観コードではありません", pt: "Este não é um código de aparência do WinRust", zh: "这不是 WinRust 外观代码", tw: "這不是 WinRust 外觀代碼", uk: "Це не код вигляду WinRust").to_string());
    };
    let mut list = i18n::style::themes();
    let name = clean_name(&th.name);
    let base = if name.is_empty() { t!("Импортированный вид", "Imported look", ja: "インポートした外観", pt: "Aparência importada", zh: "导入的外观", tw: "匯入的外觀", uk: "Імпортований вигляд").to_string() } else { name };
    th.name = unique_look_name(&list, &base);
    list.push(th);
    i18n::style::save_themes(&list);
    Ok(())
}

pub(super) fn prev_boundary(s: &str, i: usize) -> usize {
    s[..i].char_indices().next_back().map_or(0, |(j, _)| j)
}

pub(super) fn next_boundary(s: &str, i: usize) -> usize {
    s[i..].chars().next().map_or(s.len(), |c| i + c.len_utf8())
}

pub(super) fn field_insert(fl: &mut Field, s: &str) {
    if fl.all {
        fl.text.clear();
        fl.caret = 0;
        fl.all = false;
    }
    let limit = if fl.mode == FieldMode::Import { 1024 } else { 60 };
    for c in s.chars() {
        if fl.text.chars().count() >= limit {
            break;
        }
        fl.text.insert(fl.caret, c);
        fl.caret += c.len_utf8();
    }
    fl.error.clear();
}

pub(super) unsafe fn field_edit(h: HWND, f: impl FnOnce(&mut Field)) {
    FIELD.with(|cell| {
        if let Some(fl) = cell.borrow_mut().as_mut() {
            f(fl);
            fl.error.clear();
        }
    });
    InvalidateRect(h, null(), 0);
}

pub(super) unsafe fn field_commit(h: HWND) {
    let Some(fl) = FIELD.with(|f| f.borrow().clone()) else { return };
    let res = match fl.mode {
        FieldMode::Import => import_code(&fl.text),
        FieldMode::Rename(k) => rename_look(k, &fl.text),
    };
    match res {
        Ok(()) => FIELD.with(|f| *f.borrow_mut() = None),
        Err(e) => FIELD.with(|f| {
            if let Some(fl) = f.borrow_mut().as_mut() {
                fl.error = e;
                fl.all = false;
            }
        }),
    }
    InvalidateRect(h, null(), 0);
}

/// A key press while a text field is open: Enter saves, Esc cancels, Ctrl+V pastes.
pub(super) unsafe fn field_key(h: HWND, vk: u16) {
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    match vk {
        VK_RETURN => field_commit(h),
        VK_ESCAPE => {
            FIELD.with(|f| *f.borrow_mut() = None);
            InvalidateRect(h, null(), 0);
        }
        VK_BACK => field_edit(h, |fl| {
            if fl.all {
                fl.text.clear();
                fl.caret = 0;
                fl.all = false;
            } else if fl.caret > 0 {
                let to = prev_boundary(&fl.text, fl.caret);
                fl.text.drain(to..fl.caret);
                fl.caret = to;
            }
        }),
        VK_DELETE => field_edit(h, |fl| {
            if fl.all {
                fl.text.clear();
                fl.caret = 0;
                fl.all = false;
            } else if fl.caret < fl.text.len() {
                let to = next_boundary(&fl.text, fl.caret);
                fl.text.drain(fl.caret..to);
            }
        }),
        VK_LEFT | VK_RIGHT | VK_HOME | VK_END => field_edit(h, |fl| {
            fl.all = false;
            fl.caret = match vk {
                VK_LEFT => prev_boundary(&fl.text, fl.caret),
                VK_RIGHT => next_boundary(&fl.text, fl.caret),
                VK_HOME => 0,
                _ => fl.text.len(),
            };
        }),
        _ if ctrl && vk == b'A' as u16 => field_edit(h, |fl| fl.all = true),
        _ if ctrl && vk == b'V' as u16 => {
            if let Some(pasted) = super::hist::get_text_capped(h, 2048) {
                let add = match FIELD.with(|f| f.borrow().as_ref().map(|fl| fl.mode.clone())) {
                    Some(FieldMode::Rename(_)) => pasted.replace(['\t', '\r', '\n'], " "),
                    _ => pasted.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect(),
                };
                field_edit(h, |fl| field_insert(fl, &add));
            }
        }
        _ => {}
    }
}

pub(super) unsafe fn field_char(h: HWND, ch: u32) {
    let Some(c) = char::from_u32(ch).filter(|c| !c.is_control()) else { return };
    let s = c.to_string();
    field_edit(h, |fl| field_insert(fl, &s));

}

thread_local! {
    static WIN: Cell<HWND> = const { Cell::new(null_mut()) };
    static SEC: Cell<usize> = const { Cell::new(0) };
    static FOCUS: Cell<Option<usize>> = const { Cell::new(None) }; // the keyboard's row in the content
    static IN_SIDE: Cell<bool> = const { Cell::new(true) }; // the keyboard is in the section list
    static KEYS: Cell<bool> = const { Cell::new(false) }; // the last input was a key: the focus ring shows
    static HOVER: Cell<Option<Hit>> = const { Cell::new(None) };
    static SCROLL: Cell<i32> = const { Cell::new(0) }; // logical px
    static ARMED: Cell<bool> = const { Cell::new(false) }; // a confirm row was clicked once
    static RESET_ARMED: Cell<bool> = const { Cell::new(false) }; // the section reset was clicked once (it asks twice)
    static Q: RefCell<String> = const { RefCell::new(String::new()) }; // what is typed to find a setting
    static SEARCH_F: Cell<bool> = const { Cell::new(false) }; // the search field holds the keyboard (its caret shows)
    static SLIDE: Cell<u32> = const { Cell::new(0) }; // the section names' slide: ms since it began
    static ANIM: Cell<bool> = const { Cell::new(false) }; // the last paint drew a sliding name
    static SLIDE_T: Cell<bool> = const { Cell::new(false) }; // the slide timer is armed
    static MID_ON: Cell<bool> = const { Cell::new(false) }; // the middle button's autoscroll is on
    static MIDS: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; // its anchor (device px)
    static MID_V: Cell<i32> = const { Cell::new(0) }; // the last step it took (logical px a tick)
    static SEEK: Cell<Option<usize>> = const { Cell::new(None) }; // a search result to bring into view on the next paint (its real tops)
    static HITS: RefCell<Vec<(RECT, Hit)>> = const { RefCell::new(Vec::new()) }; // what the last paint drew where
    static TOPS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) }; // the last paint's row tops (logical px from the first row), and the end
}
