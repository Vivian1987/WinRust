use super::*;
use super::layouts::{Choice, choices};
use super::worker::{focused_window};

const MENU_PICK_TIMER: usize = 11;
const MENU_PICK_TIMEOUT_MS: u64 = 750;

#[derive(Clone, Copy)]
struct MenuTarget {
    app: HWND,
    thread: u32,
    process: u32,
}

impl MenuTarget {
    unsafe fn capture() -> Self {
        let app = app_window();
        let mut process = 0;
        let thread = GetWindowThreadProcessId(app, &mut process);
        Self { app, thread, process }
    }

    unsafe fn is_live(self) -> bool {
        let mut process = 0;
        self.thread != 0 && GetWindowThreadProcessId(self.app, &mut process) == self.thread && process == self.process
    }
}

#[derive(Clone, Copy)]
struct MenuPick {
    target: MenuTarget,
    layout: Choice,
    popup: HWND,
    start: u64,
}

thread_local! {
    static MENU_PICK: Cell<Option<MenuPick>> = const { Cell::new(None) };
}

unsafe fn stop_menu_pick(bar: HWND) {
    KillTimer(bar, MENU_PICK_TIMER);
    MENU_PICK.set(None);
}

/// The fading picker owns foreground until it is destroyed. An input-language request sent before the
/// original app regains its keyboard focus can briefly change its layout, then be undone on activation.
unsafe fn queue_menu_pick(bar: HWND, target: MenuTarget, layout: Choice) {
    stop_menu_pick(bar);
    let foreground = GetForegroundWindow();
    if !target.is_live() || (foreground != target.app && !own_foreground()) {
        return;
    }
    KillTimer(bar, 7); // an exact selection replaces any older right-click cycle fallback
    MENU_PICK.set(Some(MenuPick { target, layout, popup: foreground, start: now_ms() }));
    if SetTimer(bar, MENU_PICK_TIMER, 15, Some(menu_pick_tick)) == 0 {
        MENU_PICK.set(None);
    }
}

unsafe extern "system" fn menu_pick_tick(bar: HWND, _: u32, _: usize, _: u32) {
    let Some(pick) = MENU_PICK.get() else {
        stop_menu_pick(bar);
        return;
    };
    let fg = GetForegroundWindow();
    if now_ms().saturating_sub(pick.start) >= MENU_PICK_TIMEOUT_MS || !pick.target.is_live()
        || (!fg.is_null() && fg != pick.target.app && fg != pick.popup)
    {
        stop_menu_pick(bar);
        return;
    }
    if fg != pick.target.app {
        return;
    }
    let focus = focused_window(pick.target.thread, null_mut());
    if focus.is_null() || GetAncestor(focus, GA_ROOT) != pick.target.app {
        return; // Windows has not restored the editor's actual focus yet
    }
    stop_menu_pick(bar);
    // Unlike right click, an arbitrary Win+Space fallback would select the wrong row.
    if let Some(tip) = pick.layout.1 {
        tip.activate();
    } else {
        PostMessageW(focus, WM_INPUTLANGCHANGEREQUEST, 0, pick.layout.0 as isize);
    }
    refresh_lang();
}

/// The input language picker above the language button.
pub(crate) unsafe fn lang_menu(bar: HWND) {
    let target = MenuTarget::capture();
    let (list, cur) = choices(false);
    let mut items: Vec<fly::MItem> = list.iter().map(|&k| {
        let (name, short) = k.1.map_or_else(|| layout_names(k.0), |tip| (tip.name(), String::new()));
        fly::MItem::new(name).on(k == cur).hint(short)
    }).collect();
    items.push(fly::MItem::new(t!("Параметры клавиатуры", "Keyboard settings", ja: "キーボード設定", pt: "Configurações do teclado", zh: "键盘设置", es: "Configuración del teclado", fr: "Paramètres du clavier", tw: "鍵盤設定", uk: "Параметри клавіатури")).sep());
    let head = (null_mut(), "\u{E775}", t!("Язык ввода", "Input language", ja: "入力言語", pt: "Idioma de entrada", zh: "输入语言", es: "Idioma de entrada", de: "Eingabesprache", fr: "Langue de saisie", tr: "Giriş dili", tw: "輸入語言", uk: "Мова вводу").to_string(), t!("Win+Пробел — следующий", "Win+Space — next one", ja: "Win+Space — 次の言語", pt: "Win+Espaço — o próximo", zh: "Win+Space — 下一个", es: "Win+Espacio — el siguiente", de: "Win+Leertaste — nächste", fr: "Win+Espace — suivante", tr: "Win+Space - sonraki dil", tw: "Win+Space — 下一個", uk: "Win+Пробіл — наступна").to_string());
    fly::menu(tip_cx(&bar_layout(bar), LANG), Some(head), items, move |i| match list.get(i) {
        Some(&k) => queue_menu_pick(bar, target, k),
        None if winrust_common::settings::explorer_shell() => open(&wide("ms-settings:keyboard-advanced")),
        // without Explorer the page needs the shell borrowed and could open a file window instead (#328): the classic
        // input languages dialog needs no shell
        None => { let _ = Command::new("rundll32.exe").args(["shell32.dll,Control_RunDLL", "input.dll,,{C07337D3-DB2C-4D0B-9A93-B722A6C106E2}"]).spawn(); }
    });
}

/// The window in front is one of the bar's own (Start, a flyout).
pub(crate) unsafe fn own_foreground() -> bool {
    let mut pid = 0u32;
    GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    pid == std::process::id()
}

/// The next layout (or the previous one with `back`, Win+Shift+Space) for the app in front.
pub(crate) unsafe fn next_lang(bar: HWND, back: bool) {
    let own = own_foreground(); // our Start in front: switch this thread (app_window() is the app behind it)
    let (l, cur) = choices(own);
    if l.len() < 2 {
        return; // one layout: nothing to switch to
    }
    let i = l.iter().position(|&k| k == cur);
    let n = l.len();
    let (next, tip) = l[match (i, back) { (Some(i), false) => (i + 1) % n, (Some(i), true) => (i + n - 1) % n, (None, _) => 0 }];
    if let Some(tip) = tip {
        KillTimer(bar, 7);
        tip.activate();
        refresh_lang();
    } else if own {
        ActivateKeyboardLayout(next, 0);
        refresh_lang();
    } else {
        set_lang(bar, next);
    }
}
