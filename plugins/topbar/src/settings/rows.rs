//! Bar settings: section row dispatch and policy lock banner.

use super::*;

pub(super) unsafe fn rows(s: usize) -> Vec<Row> {
    let mut v = match s {
        0 => rows_look::theme_rows(),
        1 => rows_look::saved_looks_rows(),
        2 => rows_bar::position_rows(),
        3 => rows_bar::buttons_rows(),
        4 => rows_extra::windows_rows(),
        5 => rows_extra::island_rows(),
        6 => shot_rows(),
        7 => rows_extra::language_rows(),
        9 => rows_extra::barmenu_rows(),
        _ => rows_extra::reset_rows(),
    };
    if bar_settings_locked() && s != 7 {
        v.insert(0, Row::new(t!("Настройки панели заблокированы политикой (NoSetTaskbar)", "Bar settings are locked by policy (NoSetTaskbar)", ja: "ポリシー (NoSetTaskbar) によりバー設定はロックされています", pt: "Configurações da barra bloqueadas pela política (NoSetTaskbar)", zh: "任务栏设置已被策略 (NoSetTaskbar) 锁定", tw: "工作列設定已由原則 (NoSetTaskbar) 鎖定", uk: "Налаштування панелі заблоковано політикою (NoSetTaskbar)"), Kind::Note, |_| {}));
    }
    v
}
