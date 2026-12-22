//! topbar: the small flyout popup and the hover tooltips.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(super) static VOL_OSD_PENDING: AtomicBool = AtomicBool::new(false);

thread_local! {
    pub(super) static TIPWND: Cell<HWND> = const { Cell::new(null_mut()) };
    pub(super) static TIP: RefCell<String> = const { RefCell::new(String::new()) };
    pub(super) static TIP_VOL_OSD: Cell<bool> = const { Cell::new(false) };
    pub(super) static TIP_BTNS: RefCell<Vec<(RECT, shot::NoticeBtn)>> = const { RefCell::new(Vec::new()) }; // the notice's buttons and their rects
    pub(super) static TIP_THUMB: RefCell<Option<(String, HBITMAP)>> = const { RefCell::new(None) }; // the notice's picture, loaded once per file
    pub(super) static TRAY_MENU_OWNER: Cell<u32> = const { Cell::new(0) };
    pub(super) static TRAY_MENU_UNTIL: Cell<u64> = const { Cell::new(0) }; // after a right click: whoever comes to the front until then shows the menu
    pub(super) static TF_ANIM: Cell<(u64, i32, i32)> = const { Cell::new((0, 0, 0)) }; // tray flyout: when it opened, its final x, y
    pub(super) static FLY_PRESS: Cell<Option<FlyPress>> = const { Cell::new(None) };
    pub(super) static FLY_SCALE: Cell<f32> = const { Cell::new(1.0) };
    pub(super) static FHOT: Cell<i32> = const { Cell::new(-1) };
}


mod fly_wnd;
mod notice;
mod notice_draw;
mod overflow;
mod tip_wnd;
mod vol_osd;

use notice::thumb_drop;
use notice_draw::notice_geo;
use overflow::FlyPress;
pub(crate) use fly_wnd::*;
pub(crate) use notice::{pointer_on_tip, repaint_tip};
pub(crate) use overflow::{
    choose_shown, dedup_tray_entries, fly_cols, fly_dimensions, fly_hint, fly_pos, fly_px,
    fly_refresh, fly_size, fly_toggle, fly_width, hide_tray_flyout, tf_progress, tf_slide,
    tray_foreground_changed,
};
pub(crate) use tip_wnd::*;
pub(crate) use vol_osd::{request_vol_osd, tip_font, vol_osd_fill_width, vol_osd_glyph, vol_osd_pos};

/// Tooltip text of a bar element ("" = none).
pub(super) unsafe fn tip_text(h: i32) -> String {
    match h {
        TOOLS => t!("Инструменты", "Tools", tw: "工具", uk: "Інструменти").into(),
        SEARCH => t!("Search", "Search", tw: "搜尋", zh: "搜索", uk: "Пошук").into(),
        TRASH => t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站", es: "Papelera", de: "Papierkorb", fr: "Corbeille", tr: "Geri Dönüşüm Kutusu", tw: "資源回收筒", ko: "휴지통", uk: "Кошик").into(),
        TASKVIEW => t!("Представление задач", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas", es: "Vista de tareas", de: "Aufgabenansicht", fr: "Affichage des tâches", tr: "Görev Görünümü", tw: "工作檢視", ko: "작업 보기", zh: "任务视图", uk: "Подання завдань").into(),
        BELL => t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", tw: "通知", uk: "Сповіщення").into(),
        POW_R | POW_S | POW_H => crate::power_name(h).into(),
        KEYB => t!("Сенсорная клавиатура", "Touch keyboard", ja: "タッチ キーボード", pt: "Teclado virtual", zh: "触摸键盘", es: "Teclado táctil", de: "Touchtastatur", fr: "Clavier tactile", tr: "Dokunmatik klavye", tw: "觸控式鍵盤", ko: "터치 키보드", uk: "Сенсорна клавіатура").into(),
        0 => t!("Start", "Start", tw: "開始", zh: "开始", uk: "Пуск").into(),
        TAPP => t!("Hidden icons", "Hidden icons", tw: "隱藏的圖示", zh: "隐藏的图标", uk: "Приховані значки").into(),
        GEAR if crate::winrust_settings().is_some() => t!("Настройки WinRust", "WinRust Settings", ja: "WinRust の設定", pt: "Configurações do WinRust", zh: "WinRust 设置", es: "Configuración de WinRust", de: "WinRust-Einstellungen", fr: "Paramètres de WinRust", tr: "WinRust ayarları", tw: "WinRust 設定", ko: "WinRust 설정", uk: "Налаштування WinRust").into(),
        GEAR => t!("Настройки панели", "Bar settings", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置", es: "Configuración de la barra", de: "Leisteneinstellungen", fr: "Paramètres de la barre", tr: "Çubuk ayarları", tw: "工作列設定", ko: "작업 표시줄 설정", uk: "Налаштування панелі").into(),
        SHOWDESK => t!("Показать рабочий стол", "Show desktop", ja: "デスクトップを表示", pt: "Mostrar a área de trabalho", zh: "显示桌面", es: "Mostrar escritorio", de: "Desktop anzeigen", fr: "Afficher le bureau", tr: "Masaüstünü göster", tw: "顯示桌面", uk: "Показати робочий стіл").into(),
        CLOCK => {
            let mut t: SYSTEMTIME = zeroed();
            GetLocalTime(&mut t);
            let mut b = [0u16; 80];
            let n = GetDateFormatW(0x0400, 2, &t, null(), b.as_mut_ptr(), 80).max(1) as usize - 1; // DATE_LONGDATE
            String::from_utf16_lossy(&b[..n])
        }
        LANG => tf!("Язык ввода: {}", "Input language: {}", ja: "入力言語: {}", pt: "Idioma de entrada: {}", zh: "输入语言：{}", es: "Idioma de entrada: {}", de: "Eingabesprache: {}", fr: "Langue de saisie\u{00A0}: {}", tr: "Giriş dili: {}", tw: "輸入語言：{}", uk: "Мова вводу: {}", current_name()),
        WIFI_I => match net() {
            Link::Wifi(q) => tf!("Wi‑Fi · сигнал {q}%", "Wi‑Fi · signal {q}%", ja: "Wi‑Fi · 信号 {q}%", pt: "Wi‑Fi · sinal {q}%", zh: "Wi‑Fi · 信号 {q}%", es: "Wi‑Fi · señal {q}%", de: "Wi‑Fi · Signal {q} %", fr: "Wi‑Fi · signal {q}\u{00A0}%", tr: "Wi-Fi · sinyal %{q}", tw: "Wi‑Fi · 訊號 {q}%", uk: "Wi‑Fi · сигнал {q}%"),
            Link::NoInternet(_) => t!("Wi‑Fi подключён, но интернета нет", "Wi‑Fi connected, no internet", ja: "Wi‑Fi 接続済み、インターネットなし", pt: "Wi‑Fi conectado, sem internet", zh: "Wi‑Fi 已连接，无 Internet", es: "Wi‑Fi conectado, sin internet", de: "Wi‑Fi verbunden, kein Internet", fr: "Wi‑Fi connecté, sans accès à Internet", tr: "Wi-Fi bağlı, internet yok", tw: "Wi‑Fi 已連線，沒有網際網路", uk: "Wi‑Fi підключено, але інтернету немає").into(),
            Link::Cable => t!("Интернет по кабелю", "Internet over a cable", ja: "有線のインターネット", pt: "Internet por cabo", zh: "有线网络", es: "Internet por cable", de: "Internet über Kabel", fr: "Internet par câble", tr: "Kablolu internet", tw: "有線網路", uk: "Інтернет через кабель").into(),
            Link::Offline => t!("Нет подключения к сети", "Not connected", ja: "未接続", pt: "Não conectado", zh: "未连接", es: "No conectado", de: "Nicht verbunden", fr: "Non connecté", tr: "Bağlı değil", tw: "未連線", uk: "Немає підключення до мережі").into(),
        },
        CPU_METER => widgets::cpu_tip(),
        VOL_I => vol_tip(),
        DEV_I => crate::devbat::list().iter().map(|d| format!("{} {}%", d.name, d.pct)).collect::<Vec<_>>().join("  ·  "),
        BAT_I => match BAT.get() {
            (p, ac) if p >= 0 => tf!("Battery {p}%{}", "Battery {p}%{}", tw: "電量 {p}%{}", uk: "Батарея {p}%{}", if ac { t!(" · plugged in", " · plugged in", tw: " · 已接上電源", uk: " · від мережі") } else { "" }),
            _ => String::new(),
        },
        t if t > TAPP && t < TAPP + 100 => bar_idx().get((t - TAPP - 1) as usize).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|i| i.tip.clone()))).unwrap_or_default(),
        i if i >= 1 => {
            let (wins, pin) = BTNS.with_borrow(|b| b.get(i as usize).map(|b| (b.wins.clone(), b.pin))).unwrap_or_default();
            match wins.first() {
                Some(&w) if wins.len() > 1 => format!("{}  (+{})", win_title(w), wins.len() - 1),
                Some(&w) => win_title(w),
                None => PINS.with_borrow(|pins| pin.and_then(|i| pins.get(i)).map(|p| {
                    if p.file_manager { file_manager::NAME.into() } else {
                        std::path::Path::new(&wstr_of(&p.lnk)).file_stem().unwrap_or_default().to_string_lossy().into()
                    }
                }).unwrap_or_default()),
            }
        }
        _ => String::new(),
    }
}

pub(super) fn vol_tip() -> String {
    match VOL.get() {
        (v, false) if v >= 0 => tf!("Volume {v}%", "Volume {v}%", tw: "音量 {v}%", zh: "音量 {v}%", uk: "Гучність {v}%"),
        (_, true) => t!("Muted", "Muted", tw: "已靜音", zh: "已静音", uk: "Без звуку").into(),
        _ => t!("Volume", "Volume", tw: "音量", zh: "音量", uk: "Гучність").into(),
    }
}

/// Where a readout's top goes while the dock is down: right above the notch, or above the screen's bottom edge when
/// there is no notch either. None while the dock is up: the readout stands over its own symbol.
pub(crate) fn tip_resting_y(dock_up: bool, notch_top: Option<i32>, screen_h: i32, h: i32, gap: i32) -> Option<i32> {
    (!dock_up).then(|| notch_top.unwrap_or(screen_h) - h - gap)
}

/// Fullscreen / presentation states where raising a desktop-band TOPMOST tooltip would knock an exclusive-fullscreen game out (#723).
unsafe fn tip_suppressed() -> bool {
    if FULLSCREEN.load(Relaxed) {
        return true;
    }
    let bar = BAR.load(Relaxed) as HWND;
    (!bar.is_null() && fullscreen_now(bar)) || quns_fullscreen()
}

/// Shows `s` in a small rounded popup above the bar, centered on screen x `cx`. `buttons`: the screenshot
/// notice's bar instead — the picture, its time and size, and Copy / Edit / folder / ×. Returns false when
/// suppressed or empty.
pub(super) unsafe fn show_tip(s: String, cx: i32, buttons: bool) -> bool {
    show_tip_at(s, cx, buttons, None)
}

pub(super) unsafe fn show_tip_at(s: String, cx: i32, buttons: bool, anchor: Option<POINT>) -> bool {
    let osd = anchor.is_none() && VOL_OSD_PENDING.load(Relaxed) && s == vol_tip() && !buttons;
    if osd {
        VOL_OSD_PENDING.store(false, Relaxed);
    }
    let tw = TIPWND.get();
    if tw.is_null() || (anchor.is_none() && tip_suppressed()) || (anchor.is_some() && shot::notice_on()) {
        return false;
    }
    if buttons {
        return show_notice_bar(tw, cx);
    }
    if s.is_empty() {
        return false;
    }
    if osd {
        if opt(Opt::Island) != 0 && opt(Opt::IslandQuiet) == 0 {
            return false; // Dynamic Island HUD already shows volume changes
        }
        shot::forget_notice();
        liquid::forget(tw);
        TIP_VOL_OSD.set(true);
        let (w, h) = (sc(204), sc(52));
        if mac() {
            SetWindowRgn(tw, null_mut(), 1);
        } else {
            SetWindowRgn(tw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(16), rr(16)), 1);
        }
        mac_glass(tw);
        let bar = BAR.load(Relaxed) as HWND;
        let at_bottom_bar = !vert() && !at_top();
        let bar_visible = !bar.is_null()
            && IsWindowVisible(bar) != 0
            && (!mac_dock() || BAR_P.get() > 0.0)
            && bar_off() < bar_h();
        let (x, y) = vol_osd_pos(
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
            w,
            h,
            at_bottom_bar,
            bar_visible,
            bar_top() + bar_off(),
            sc(12),
            sc(48),
        );
        SetWindowPos(tw, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(tw, null(), 0);
        return true;
    }
    liquid::forget(tw);
    TIP_VOL_OSD.set(false);
    shot::forget_notice(); // whatever is said now takes a screenshot's notice's place
    thumb_drop();
    let (dc, f) = (GetDC(tw), tip_font());
    let of = SelectObject(dc, f);
    let (tw_px, th_px) = winrust_common::dwrite::measure_text(dc, &s, sc(280), DT_NOPREFIX | DT_WORDBREAK);
    SelectObject(dc, of);
    DeleteObject(f);
    ReleaseDC(tw, dc);
    let (w, h) = (tw_px + sc(16), th_px + sc(10));
    TIP.set(s);
    TIP_BTNS.set(Vec::new());
    if let Some(pt) = anchor {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as _;
        GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
        let (x, y) = tray::hover::position(mi.rcMonitor, pt, w, h, sc(22));
        SetWindowRgn(tw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(8), rr(8)), 1);
        SetWindowPos(tw, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    } else { place_tip(tw, w, h, cx, 8); }
    InvalidateRect(tw, null(), 1);
    true
}

/// The notice's bar laid out and set in place over the bar, one horizontal line for what it shows now.
unsafe fn show_notice_bar(tw: HWND, cx: i32) -> bool {
    if !shot::notice_on() {
        return false;
    }
    let (dc, f) = (GetDC(tw), tip_font());
    let of = SelectObject(dc, f);
    let geo = notice_geo(dc);
    SelectObject(dc, of);
    DeleteObject(f);
    ReleaseDC(tw, dc);
    TIP.set(String::new());
    TIP_BTNS.set(geo.btns);
    place_tip(tw, geo.w, geo.h, cx, 14);
    InvalidateRect(tw, null(), 1);
    true
}

/// A rounded popup `w`×`h` in place above the bar, centered on screen x `cx` (`rad`: the corner's diameter).
unsafe fn place_tip(tw: HWND, w: i32, h: i32, cx: i32, rad: i32) {
    if mac() {
        SetWindowRgn(tw, null_mut(), 1);
    } else {
        SetWindowRgn(tw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(rad), rr(rad)), 1);
    }
    mac_glass(tw);
    let (ml, mw, mt, mh) = (crate::barmon::left(), crate::barmon::width(), crate::barmon::top(), crate::barmon::height());
    if vert() {
        let y = (cx - h / 2).min(mt + mh - h - sc(4)).max(mt + sc(4));
        SetWindowPos(tw, HWND_TOPMOST, side_x(w), y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        return;
    }
    // The dock is down (over an app that fills the screen, or a film): a readout over where its symbol would be hangs
    // in mid-air. It keeps to what is on screen then: the notch, or the screen's edge.
    let bar = BAR.load(Relaxed) as HWND;
    let up = !mac_dock() || (IsWindowVisible(bar) != 0 && BAR_P.get() > 0.0);
    if let Some(y) = tip_resting_y(up, shelf::top(), mt + mh, h, sc(6)) {
        SetWindowPos(tw, HWND_TOPMOST, ml + (mw - w) / 2, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        return;
    }
    let x = (cx - w / 2).min(ml + mw - w - sc(4)).max(ml + sc(4));
    SetWindowPos(tw, HWND_TOPMOST, x, if at_top() { mt + bar_h() - bar_off() + sc(6) } else { bar_top() + bar_off() - h - sc(6) }, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
}

/// The pointer is still about where the switcher found it: a hand resting on the mouse while typing Alt+Tab nudges it a
/// few px, and that must not take the pick away from the keyboard (#389). Only a real move hands it to the pointer.
pub(super) fn nudged(at: (i32, i32), now: (i32, i32), slack: i32) -> bool {
    (at.0 - now.0).abs() <= slack && (at.1 - now.1).abs() <= slack
}

pub(super) unsafe fn cursor() -> (i32, i32) {
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    (p.x, p.y)
}

/// A clip smaller than the whole virtual desktop: a game (or another app) has confined the pointer.
pub(super) unsafe fn clipped(c: &RECT) -> bool {
    c.left > GetSystemMetrics(SM_XVIRTUALSCREEN)
        || c.top > GetSystemMetrics(SM_YVIRTUALSCREEN)
        || c.right < GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN)
        || c.bottom < GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN)
}

pub(super) unsafe fn hide_tip(bar: HWND) {
    KillTimer(bar, 2);
    if shot::notice_on() {
        return; // a screenshot's notice stays its time: the pointer may cross the dock on its way to it
    }
    KillTimer(bar, 6);
    TIP_VOL_OSD.set(false);
    TIP_BTNS.set(Vec::new());
    thumb_drop();
    let tw = TIPWND.get();
    if !tw.is_null() && IsWindowVisible(tw) != 0 {
        liquid::forget(tw);
        ShowWindow(tw, SW_HIDE);
    }
}

#[cfg(test)]
mod vol_osd_tests {
    use super::{vol_osd_fill_width, vol_osd_glyph, vol_osd_pos};

    #[test]
    fn speaker_glyph_matches_level_and_mute() {
        assert_eq!(vol_osd_glyph(50, true), "\u{E74F}");
        assert_eq!(vol_osd_glyph(0, false), "\u{E74F}");
        assert_eq!(vol_osd_glyph(1, false), "\u{E993}");
        assert_eq!(vol_osd_glyph(33, false), "\u{E993}");
        assert_eq!(vol_osd_glyph(34, false), "\u{E994}");
        assert_eq!(vol_osd_glyph(66, false), "\u{E994}");
        assert_eq!(vol_osd_glyph(67, false), "\u{E995}");
        assert_eq!(vol_osd_glyph(100, false), "\u{E995}");
    }

    #[test]
    fn fill_width_clamps_and_handles_mute() {
        assert_eq!(vol_osd_fill_width(130, 4, 50, true), 0);
        assert_eq!(vol_osd_fill_width(130, 4, 0, false), 0);
        assert_eq!(vol_osd_fill_width(130, 4, 1, false), 4);
        assert_eq!(vol_osd_fill_width(130, 4, 50, false), 65);
        assert_eq!(vol_osd_fill_width(130, 4, 100, false), 130);
        assert_eq!(vol_osd_fill_width(130, 4, 140, false), 130);
        assert_eq!(vol_osd_fill_width(0, 4, 50, false), 0);
    }

    #[test]
    fn osd_pos_centers_above_bottom_bar_or_screen_edge() {
        assert_eq!(vol_osd_pos(1920, 1080, 204, 52, true, true, 1032, 12, 48), (858, 968));
        assert_eq!(vol_osd_pos(1920, 1080, 204, 52, false, true, 0, 12, 48), (858, 980));
        assert_eq!(vol_osd_pos(1920, 1080, 204, 52, true, false, 1080, 12, 48), (858, 980));
        assert_eq!(vol_osd_pos(160, 100, 204, 52, false, false, 0, 12, 48), (0, 0));
    }
}
