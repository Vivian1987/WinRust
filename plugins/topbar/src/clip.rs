//! Win+Shift+S: interactive snipping overlay (Region / Window / Full) with inline annotations
//! (Pen, Box, Arrow, Blur, conditional Undo), resizable floating Pin preview, external Edit, Save, and Copy.
//! Switched to Video (or opened so by Win+Shift+R) the selection is recorded instead: `rec.rs` takes over from there.
//! Runs on its own thread and message loop so a busy bar cannot stall it.
mod text;
mod ui;
pub(crate) mod pin;
mod lens;
pub(crate) mod hint;
mod actions;
mod capture;
mod draw;
mod input;
mod paint_view;
mod wnd;

pub(crate) use actions::text_notice;
pub(crate) use capture::run;
use draw::{current_sel_bar, current_top_bar, draw_rrect};
use self::ui::{DragKind, Handle, Mode, Rect, RectF, SelAction, SelBarLayout, Stroke, Tool, TopAction, TopBarLayout};
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Dwm::{DwmFlush, DwmGetWindowAttribute},
        Gdi::*,
        GdiPlus::{
            FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath,
            GdipDeletePen, GdipDrawLine, GdipDrawPath, GdipFillEllipse, GdipFillPath, GdipSetPenEndCap, GdipSetPenStartCap, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GpBrush, GpGraphics,
            GpPath, GpPen, GpSolidFill, LineCapRound, PixelOffsetModeHalf, SmoothingModeAntiAlias, UnitPixel,
        },
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use winrust_common::style::{icon_face, on_accent, pal, rgb, ui_face};

/// The file of the last saved region ("": clipboard only), for the bar's notice (taken by `clip_notice`).
pub static DONE: Mutex<Option<String>> = Mutex::new(None);
pub(in crate::clip) static BUSY: AtomicBool = AtomicBool::new(false);

pub(in crate::clip) const STROKE_COLOR: u32 = rgb(255, 69, 58);
pub(in crate::clip) const ANIM_TIMER: usize = 1;
pub(in crate::clip) const ANIM_TICK_MS: u32 = 8;
pub(in crate::clip) const TOP_ANIM_MS: f32 = 160.0;
pub(in crate::clip) const SEL_ANIM_MS: f32 = 140.0;
pub(in crate::clip) const MODE_ANIM_MS: f32 = 180.0;
pub(in crate::clip) const PRESS_ANIM_MS: f32 = 110.0;

pub(in crate::clip) struct St {
    pub(in crate::clip) orig: HBITMAP,
    pub(in crate::clip) dim: HBITMAP,
    pub(in crate::clip) dim_sel: HBITMAP,
    pub(in crate::clip) vx: i32,
    pub(in crate::clip) vy: i32,
    pub(in crate::clip) w: i32,
    pub(in crate::clip) h: i32,
    pub(in crate::clip) scale: f32,
    pub(in crate::clip) mode: Mode,
    pub(in crate::clip) video: bool, // record the selection instead of taking a picture of it
    pub(in crate::clip) mon: Rect,   // the monitor the pointer was on: what Full records (all of them at once would be too much for a video)
    pub(in crate::clip) film: Option<(Rect, isize)>, // record this once the overlay is gone, with this window (0: none) brought forward
    pub(in crate::clip) sel: Option<Rect>,
    pub(in crate::clip) drag: Option<DragKind>,
    pub(in crate::clip) tool: Option<Tool>,
    pub(in crate::clip) strokes: Vec<Stroke>,
    pub(in crate::clip) active_stroke: Option<Stroke>,
    pub(in crate::clip) windows: Vec<Rect>,
    pub(in crate::clip) handles: Vec<isize>, // of `windows`, in the same order
    pub(in crate::clip) hover_win: Option<Rect>,
    pub(in crate::clip) hover_top: Option<TopAction>,
    pub(in crate::clip) hover_sel: Option<SelAction>,
    pub(in crate::clip) top_bar: TopBarLayout,
    pub(in crate::clip) open_at: Instant,
    pub(in crate::clip) sel_bar_at: Option<Instant>,
    pub(in crate::clip) mode_anim: Option<(Mode, Instant)>,
    pub(in crate::clip) video_anim: Option<Instant>, // Photo | Video was switched
    pub(in crate::clip) tool_anim: Option<(Option<Tool>, Instant)>,
    pub(in crate::clip) top_pressed: bool,
    pub(in crate::clip) top_press_anim: Option<(f32, f32, Instant)>,
    pub(in crate::clip) sel_pressed: bool,
    pub(in crate::clip) sel_press_anim: Option<(f32, f32, Instant)>,
    pub(in crate::clip) cursor: *const u16,
    pub(in crate::clip) app: String, // foreground program when the overlay opened, for %window
    pub(in crate::clip) f_ui: HFONT,
    pub(in crate::clip) f_ico: HFONT,
    pub(in crate::clip) f_dim: HFONT,
}

thread_local! {
    pub(in crate::clip) static ST: RefCell<Option<St>> = const { RefCell::new(None) };
}

/// The dimmed screen is up and a region is being picked.
pub fn running() -> bool {
    BUSY.load(Relaxed)
}

/// `video`: opened to record (Win+Shift+R).
pub fn start(video: bool) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        unsafe { run(video) };
        BUSY.store(false, Relaxed);
    });
}

pub(in crate::clip) fn sound_on() -> bool {
    super::opt(super::Opt::RecNoSound) == 0
}

pub(in crate::clip) fn to_win_rect(r: Rect) -> RECT {
    RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

pub(in crate::clip) fn argb(c: u32, alpha: u8) -> u32 {
    ((alpha as u32) << 24) | ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF)
}

pub(in crate::clip) fn top_item_meta(act: TopAction) -> (&'static str, &'static str) {
    match act {
        TopAction::Video(false) => ("\u{E722}", t!("Снимок", "Photo", ja: "静止画", pt: "Foto", zh: "截图", cs: "Snímek", es: "Foto", de: "Foto", fr: "Photo", tr: "Fotoğraf", tw: "截圖", ko: "캡처", uk: "Знімок")),
        TopAction::Video(true) if crate::rec::running() => ("\u{E71A}", crate::rec::stop_text()),
        TopAction::Video(true) => ("\u{E714}", t!("Видео", "Video", ja: "動画", pt: "Vídeo", zh: "视频", cs: "Video", es: "Vídeo", de: "Video", fr: "Vidéo", tr: "Video", tw: "影片", ko: "동영상", uk: "Відео")),
        TopAction::Mode(Mode::Region) => ("\u{E7A8}", t!("Область", "Region", tw: "區域", zh: "区域", uk: "Регіон")),
        TopAction::Mode(Mode::Window) => ("\u{E737}", t!("Окно", "Window", tw: "視窗", zh: "窗口", uk: "Вікно")),
        TopAction::Mode(Mode::Full) => ("\u{E740}", t!("Весь", "Full", tw: "全螢幕", zh: "全屏", uk: "Повний")),
        TopAction::Close => ("\u{E8BB}", ""),
    }
}

pub(in crate::clip) fn sel_item_meta(act: SelAction) -> (&'static str, &'static str) {
    match act {
        SelAction::Tool(Tool::Pen) => ("\u{E76D}", t!("Перо", "Pen", tw: "畫筆", zh: "画笔", uk: "Перо")),
        SelAction::Tool(Tool::Rect) => ("\u{E739}", t!("Рамка", "Box", tw: "方框", zh: "矩形框", uk: "Рамка")),
        SelAction::Tool(Tool::Arrow) => ("\u{E72A}", t!("Стрелка", "Arrow", tw: "箭頭", zh: "箭头", uk: "Стрілка")),
        SelAction::Tool(Tool::Blur) => ("\u{E80A}", t!("Размыть", "Blur", tw: "模糊", zh: "模糊", uk: "Розмити")),
        SelAction::Undo => ("\u{E7A7}", ""),
        SelAction::Pin => ("\u{E718}", t!("Закреп.", "Pin", tw: "釘選", zh: "贴图", uk: "Закріп.")),
        SelAction::Edit => ("\u{E790}", t!("Изм.", "Edit", tw: "編輯", zh: "编辑", uk: "Змін.")),
        SelAction::Save => ("\u{E74E}", t!("Сохр.", "Save", tw: "儲存", zh: "保存", uk: "Збер.")),
        SelAction::Text => ("\u{E8D2}", t!("Текст", "Text", ja: "テキスト", pt: "Texto", zh: "文字", es: "Texto", de: "Text", fr: "Texte", tr: "Metin", tw: "文字", uk: "Текст")),
        SelAction::Copy => ("\u{E8C8}", t!("Копир.", "Copy", tw: "複製", zh: "复制", uk: "Копіюв.")),
        SelAction::Clear => ("\u{E8BB}", ""),
        SelAction::Sound if sound_on() => ("\u{E767}", t!("Со звуком", "Sound on", ja: "音声あり", pt: "Com som", zh: "有声音", cs: "Se zvukem", es: "Con sonido", de: "Mit Ton", fr: "Avec son", tr: "Sesli", tw: "有聲音", ko: "소리 켬", uk: "Зі звуком")),
        SelAction::Sound => ("\u{E74F}", t!("Без звука", "Sound off", ja: "音声なし", pt: "Sem som", zh: "无声音", cs: "Bez zvuku", es: "Sin sonido", de: "Ohne Ton", fr: "Sans son", tr: "Sessiz", tw: "無聲音", ko: "소리 끔", uk: "Звук вимкнено")),
        SelAction::Record => ("\u{E7C8}", t!("Записать", "Record", ja: "録画", pt: "Gravar", zh: "录制", cs: "Nahrát", es: "Grabar", de: "Aufnehmen", fr: "Enregistrer", tr: "Kaydet", tw: "錄製", ko: "녹화", uk: "Записати")),
    }
}

pub(in crate::clip) fn handle_cursor(h: Handle) -> *const u16 {
    match h {
        Handle::NW | Handle::SE => IDC_SIZENWSE,
        Handle::NE | Handle::SW => IDC_SIZENESW,
        Handle::N | Handle::S => IDC_SIZENS,
        Handle::E | Handle::W => IDC_SIZEWE,
    }
}

