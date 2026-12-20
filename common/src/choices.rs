//! Small choices about how WinRust looks and behaves, one number per file in %ProgramData%\WinRust (0 = as it comes).
//! The bar's own settings and Settings (rust-settings) show them from this one table, so both always offer the same; every
//! program reads a file again at most once a second, and at once on `style::broadcast()`.
use crate::style::CachedU8;
use std::{io, sync::atomic::{AtomicU32, Ordering::Relaxed}};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    /// The picture of Rust Explorer, see `icons::explorer_source`.
    ExplorerIcon,
    /// What shows when the volume changes: see `VOL_*`.
    VolumeStyle,
    /// Where it shows: the middle of the lower edge, of the upper edge, or the lower right corner.
    VolumePlace,
    /// 1: the buttons of the snipping overlay have their names on them.
    SnipNames,
    /// 1: no notice with the picture after a screenshot.
    NoShotNotice,
    /// 1: the calendar's months change at once instead of gliding.
    CalendarJump,
    /// 1: a second copy of a pinned program gets a button of its own.
    NoJoinCopies,
    /// 1: Alt+Esc in a full screen game leaves the bar away.
    NoAltEsc,
    /// How much moves in Settings: see `MOTION_*`.
    SettingsMotion,
}
use Choice::*;

pub const ALL: [Choice; 9] = [ExplorerIcon, VolumeStyle, VolumePlace, SnipNames, NoShotNotice, CalendarJump, NoJoinCopies, NoAltEsc, SettingsMotion];

pub const ICON_CLASSIC: u8 = 0;
pub const ICON_WINRUST: u8 = 1;
pub const ICON_WINDOWS: u8 = 2;

pub const VOL_FULL: u8 = 0;
pub const VOL_LEVEL: u8 = 1;
pub const VOL_NUMBER: u8 = 2;
/// A small label over the bar's speaker.
pub const VOL_LABEL: u8 = 3;
pub const VOL_OFF: u8 = 4;

pub const PLACE_BOTTOM: u8 = 0;
pub const PLACE_TOP: u8 = 1;
pub const PLACE_CORNER: u8 = 2;

/// Pages fade in, nothing else.
pub const MOTION_CALM: u8 = 0;
/// The icon of a page breaks apart as it opens and glues back on the way home.
pub const MOTION_PLAYFUL: u8 = 1;
pub const MOTION_OFF: u8 = 2;

static VALUES: [CachedU8; ALL.len()] = [
    CachedU8::new("explorer-icon.txt", 0),
    CachedU8::new("volume-style.txt", 0),
    CachedU8::new("volume-place.txt", 0),
    CachedU8::new("snip-names.txt", 0),
    CachedU8::new("no-shot-notice.txt", 0),
    CachedU8::new("calendar-jump.txt", 0),
    CachedU8::new("no-join-copies.txt", 0),
    CachedU8::new("no-alt-esc.txt", 0),
    CachedU8::new("settings-motion.txt", 0),
];

/// The number in a file of `n` values; anything else counts as untouched.
fn parse(text: Option<String>, n: usize) -> u8 {
    text.and_then(|s| s.trim().parse::<u8>().ok()).filter(|&v| (v as usize) < n).unwrap_or(0)
}

pub(crate) fn invalidate() {
    VALUES.iter().for_each(CachedU8::invalidate);
}

/// Everything as it comes; only files that are there are written.
pub(crate) fn reset() {
    for c in ALL {
        if c.get() != 0 {
            let _ = c.try_set(0);
        }
    }
}

/// Posted to the bar (window class "topbar"): it opens the window with all of its settings.
pub fn open_msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    if M.load(Relaxed) == 0 {
        let n: Vec<u16> = "WinRustBarSettings\0".encode_utf16().collect();
        M.store(unsafe { windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(n.as_ptr()) }, Relaxed);
    }
    M.load(Relaxed)
}

impl Choice {
    /// How many values there are.
    fn count(self) -> usize {
        match self {
            ExplorerIcon | VolumePlace | SettingsMotion => 3,
            VolumeStyle => 5,
            _ => 2,
        }
    }

    pub fn get(self) -> u8 {
        VALUES[self as usize].get(|s| parse(s, self.count()))
    }

    /// The caller announces it with `style::broadcast()`.
    pub fn try_set(self, v: u8) -> io::Result<()> {
        let v = if (v as usize) < self.count() { v } else { 0 };
        VALUES[self as usize].set(v, &v.to_string())
    }

    /// Shown as a switch: on is 0, as it comes, but for `SnipNames`, which comes switched off.
    pub fn is_switch(self) -> bool {
        self.count() == 2
    }

    pub fn is_on(self) -> bool {
        (self.get() != 0) == (self == SnipNames)
    }

    pub fn try_flip(self) -> io::Result<()> {
        self.try_set((self.get() == 0) as u8)
    }

    pub fn title(self) -> &'static str {
        match self {
            ExplorerIcon => crate::t!("Значок Проводника", "File Explorer icon", ja: "エクスプローラーのアイコン", pt: "Ícone do Explorador", zh: "文件资源管理器图标", es: "Icono del Explorador", de: "Explorer-Symbol", fr: "Icône de l’Explorateur", tr: "Dosya Gezgini simgesi", tw: "檔案總管圖示", ko: "파일 탐색기 아이콘"),
            VolumeStyle => crate::t!("Индикатор громкости", "Volume display", ja: "音量の表示", pt: "Indicador de volume", zh: "音量显示", es: "Indicador de volumen", de: "Lautstärke-Anzeige", fr: "Affichage du volume", tr: "Ses göstergesi", tw: "音量顯示", ko: "볼륨 표시"),
            VolumePlace => crate::t!("Где показывать громкость", "Where the volume shows", ja: "音量の表示位置", pt: "Onde mostrar o volume", zh: "音量显示位置", es: "Dónde se muestra el volumen", de: "Ort der Lautstärke-Anzeige", fr: "Emplacement du volume", tr: "Sesin gösterileceği yer", tw: "音量顯示位置", ko: "볼륨 표시 위치"),
            SnipNames => crate::t!("Подписи на кнопках снимка", "Names on the snipping buttons", ja: "切り取りボタンに名前を表示", pt: "Nomes nos botões de captura", zh: "截图按钮显示名称", es: "Nombres en los botones de recorte", de: "Beschriftete Knöpfe beim Ausschneiden", fr: "Noms sur les boutons de capture", tr: "Ekran alıntısı düğmelerinde adlar", tw: "擷取按鈕顯示名稱", ko: "캡처 버튼에 이름 표시"),
            NoShotNotice => crate::t!("Уведомление после снимка", "Notice after a screenshot", ja: "スクリーンショット後の通知", pt: "Aviso após a captura", zh: "截图后显示通知", es: "Aviso tras la captura", de: "Hinweis nach einem Screenshot", fr: "Notification après une capture", tr: "Ekran görüntüsünden sonra bildirim", tw: "擷取後顯示通知", ko: "스크린샷 후 알림"),
            CalendarJump => crate::t!("Плавная прокрутка календаря", "Smooth calendar scrolling", ja: "カレンダーの滑らかなスクロール", pt: "Rolagem suave do calendário", zh: "日历平滑滚动", es: "Desplazamiento suave del calendario", de: "Weiches Blättern im Kalender", fr: "Défilement fluide du calendrier", tr: "Takvimde yumuşak kaydırma", tw: "行事曆平滑捲動", ko: "달력 부드럽게 스크롤"),
            NoJoinCopies => crate::t!("Одна программа — один значок", "One icon per program", ja: "プログラムごとにアイコンは 1 つ", pt: "Um ícone por programa", zh: "每个程序一个图标", es: "Un icono por programa", de: "Jedes Programm nur einmal zeigen", fr: "Une seule icône par programme", tr: "Program başına tek simge", tw: "每個程式一個圖示", ko: "프로그램마다 아이콘 하나"),
            SettingsMotion => crate::t!("Анимация в параметрах", "Motion in Settings", ja: "設定のアニメーション", pt: "Animações nas Configurações", zh: "设置中的动画", es: "Animaciones en Configuración", de: "Animationen in den Einstellungen", fr: "Animations des Paramètres", tr: "Ayarlar'da animasyon", tw: "設定中的動畫", ko: "설정의 애니메이션"),
            NoAltEsc => crate::t!("Alt+Esc показывает панель поверх игры", "Alt+Esc brings the bar up in a game", ja: "ゲーム中に Alt+Esc でバーを表示", pt: "Alt+Esc mostra a barra num jogo", zh: "游戏中按 Alt+Esc 显示任务栏", es: "Alt+Esc muestra la barra en un juego", de: "Alt+Esc holt die Leiste im Spiel hervor", fr: "Alt+Échap affiche la barre dans un jeu", tr: "Oyunda Alt+Esc çubuğu gösterir", tw: "遊戲中按 Alt+Esc 顯示工作列", ko: "게임에서 Alt+Esc로 작업 표시줄 표시"),
        }
    }

    /// The names of the values, in the order of their numbers; none for a switch.
    pub fn values(self) -> Vec<&'static str> {
        match self {
            ExplorerIcon => vec![
                crate::t!("Синяя папка", "Blue folder", ja: "青いフォルダー", pt: "Pasta azul", zh: "蓝色文件夹", es: "Carpeta azul", de: "Blauer Ordner", fr: "Dossier bleu", tr: "Mavi klasör", tw: "藍色資料夾", ko: "파란색 폴더"),
                crate::t!("Как значки WinRust", "Like the WinRust icons", ja: "WinRust のアイコンに合わせる", pt: "Como os ícones WinRust", zh: "与 WinRust 图标一致", es: "Como los iconos de WinRust", de: "Wie die WinRust-Symbole", fr: "Comme les icônes WinRust", tr: "WinRust simgeleri gibi", tw: "與 WinRust 圖示一致", ko: "WinRust 아이콘과 동일"),
                "Windows",
            ],
            VolumeStyle => vec![
                crate::t!("Полоса и проценты", "Level and percent", ja: "バーとパーセント", pt: "Barra e porcentagem", zh: "音量条和百分比", es: "Barra y porcentaje", de: "Balken und Prozent", fr: "Barre et pourcentage", tr: "Çubuk ve yüzde", tw: "音量列與百分比", ko: "막대와 퍼센트"),
                crate::t!("Только полоса", "Level only", ja: "バーのみ", pt: "Só a barra", zh: "仅音量条", es: "Solo la barra", de: "Nur Balken", fr: "Barre seule", tr: "Yalnızca çubuk", tw: "僅音量列", ko: "막대만"),
                crate::t!("Только проценты", "Percent only", ja: "パーセントのみ", pt: "Só a porcentagem", zh: "仅百分比", es: "Solo el porcentaje", de: "Nur Prozent", fr: "Pourcentage seul", tr: "Yalnızca yüzde", tw: "僅百分比", ko: "퍼센트만"),
                crate::t!("Подпись у динамика", "Label at the speaker", ja: "スピーカーの上に表示", pt: "Etiqueta no alto-falante", zh: "扬声器旁的标签", es: "Etiqueta en el altavoz", de: "Klein am Lautsprecher", fr: "Étiquette sur le haut-parleur", tr: "Hoparlörün üstünde etiket", tw: "喇叭旁的標籤", ko: "스피커 옆 레이블"),
                crate::t!("Не показывать", "Off", ja: "表示しない", pt: "Não mostrar", zh: "不显示", es: "No mostrar", de: "Aus", fr: "Ne pas afficher", tr: "Gösterme", tw: "不顯示", ko: "표시 안 함"),
            ],
            VolumePlace => vec![
                crate::t!("Внизу по центру", "Bottom center", ja: "下中央", pt: "Embaixo, no centro", zh: "底部居中", es: "Abajo en el centro", de: "Unten in der Mitte", fr: "En bas au centre", tr: "Altta ortada", tw: "底部置中", ko: "아래 가운데"),
                crate::t!("Вверху по центру", "Top center", ja: "上中央", pt: "Em cima, no centro", zh: "顶部居中", es: "Arriba en el centro", de: "Oben in der Mitte", fr: "En haut au centre", tr: "Üstte ortada", tw: "頂端置中", ko: "위 가운데"),
                crate::t!("Внизу справа", "Bottom right", ja: "右下", pt: "Embaixo à direita", zh: "右下角", es: "Abajo a la derecha", de: "Unten rechts", fr: "En bas à droite", tr: "Sağ altta", tw: "右下角", ko: "오른쪽 아래"),
            ],
            SettingsMotion => vec![
                crate::t!("Спокойно", "Calm", ja: "控えめ", pt: "Discretas", zh: "简洁", es: "Discretas", de: "Ruhig", fr: "Discrètes", tr: "Sakin", tw: "簡潔", ko: "차분하게"),
                crate::t!("Живо", "Playful", ja: "にぎやか", pt: "Animadas", zh: "活泼", es: "Animadas", de: "Verspielt", fr: "Ludiques", tr: "Hareketli", tw: "活潑", ko: "생동감 있게"),
                crate::t!("Выкл.", "Off", ja: "オフ", pt: "Desativadas", zh: "关闭", es: "Desactivadas", de: "Aus", fr: "Désactivées", tr: "Kapalı", tw: "關閉", ko: "끔"),
            ],
            _ => vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_whole_and_only_known_values_count() {
        for (i, c) in ALL.into_iter().enumerate() {
            assert_eq!(c as usize, i, "the order of ALL and VALUES is the enum's");
            assert_eq!(c.values().len(), if c.is_switch() { 0 } else { c.count() });
            assert!(!c.title().is_empty());
            assert!(crate::style::SHARED_FILES.contains(&VALUES[i].file), "{} is not let to the user", VALUES[i].file);
        }
        assert_eq!(parse(None, 5), 0);
        assert_eq!(parse(Some("3\r\n".into()), 5), 3);
        assert_eq!(parse(Some("5".into()), 5), 0);
        assert_eq!(parse(Some("x".into()), 5), 0);
    }
}
