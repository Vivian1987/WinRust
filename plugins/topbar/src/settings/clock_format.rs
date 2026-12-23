use super::*;

#[derive(Clone, Copy, Default, PartialEq)]
struct Format {
    hour: u8,
    date: u8,
    seconds: bool,
    weekday: bool,
    inline: bool,
    date_first: bool,
}

const FILE: &str = "bar-clock.txt";

thread_local! {
    static CURRENT: Cell<Format> = Cell::new(load());
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(FILE))
}

fn load() -> Format {
    let raw = path().and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
    match raw.as_slice() {
        [1, hour @ (0 | 12 | 24), date @ 0..=3, flags @ 0..=15] => Format {
            hour: *hour, date: *date, seconds: flags & 1 != 0, weekday: flags & 2 != 0,
            inline: flags & 4 != 0, date_first: flags & 8 != 0,
        },
        _ => Format::default(),
    }
}

fn save(f: Format) {
    let flags = f.seconds as u8 | (f.weekday as u8) << 1 | (f.inline as u8) << 2 | (f.date_first as u8) << 3;
    let path = path();
    if !path.is_some_and(|p| std::fs::write(p, [1, f.hour, f.date, flags]).is_ok()) {
        unsafe { MessageBoxW(WIN.get(), wide(t!("Не удалось сохранить", "Could not save", tw: "無法儲存", zh: "无法保存", ja: "保存できません", ko: "저장 실패", de: "Speichern fehlgeschlagen", fr: "Échec de l’enregistrement", es: "Error al guardar", pt: "Falha ao salvar", cs: "Nelze uložit", tr: "Kaydedilemedi", uk: "Не вдалося зберегти")).as_ptr(), wide(label()).as_ptr(), MB_ICONERROR); }
        return;
    }
    CURRENT.set(f);
    unsafe { relook(false); second::invalidate(); }
}

pub(super) fn reset() {
    if CURRENT.get() != Format::default() { save(Format::default()); }
}

fn localized(t: &SYSTEMTIME, pattern: &str, date: bool) -> String {
    let mut buf = [0u16; 80];
    let pattern = wide(pattern);
    let n = unsafe {
        let format = if date { GetDateFormatW } else { GetTimeFormatW };
        format(0x0400, 0, t, pattern.as_ptr(), buf.as_mut_ptr(), buf.len() as i32)
    };
    String::from_utf16_lossy(&buf[..n.saturating_sub(1).max(0) as usize])
}

impl Format {
    fn render(self, t: &SYSTEMTIME, (mut time, mut date): (String, String)) -> (String, String) {
        let (y, m, d) = (t.wYear, t.wMonth, t.wDay);
        if self.hour == 12 {
            time = localized(t, if self.seconds { "hh:mm:ss tt" } else { "hh:mm tt" }, false);
        } else if self.hour == 24 {
            time = format!("{:02}:{:02}", t.wHour, t.wMinute);
            if self.seconds { time.push_str(&format!(":{:02}", t.wSecond)); }
        }
        date = match self.date {
            1 => format!("{y:04}-{m:02}-{d:02}"),
            2 => format!("{d:02}/{m:02}/{y:04}"),
            3 => format!("{}/{m:02}/{d:02}", if y > 1911 { y - 1911 } else { y }),
            _ => date,
        };
        if self.weekday { date.push_str(&format!(" {}", localized(t, "ddd", true))); }
        if self.date_first { std::mem::swap(&mut time, &mut date); }
        if self.inline { return (format!("{time}  {date}"), String::new()); }
        (time, date)
    }
}

pub(crate) fn render(t: &SYSTEMTIME, original: (String, String)) -> (String, String) {
    CURRENT.get().render(t, original)
}

pub(crate) fn custom() -> bool { CURRENT.get() != Format::default() }

pub(crate) fn custom_time() -> bool { CURRENT.get().hour != 0 }

pub(crate) fn toggle_seconds() {
    let f = CURRENT.get();
    save(Format { seconds: !f.seconds, ..f });
}

pub(crate) fn seconds() -> bool {
    if custom_time() { CURRENT.get().seconds } else { SHOW_SECONDS.get() }
}

pub(super) fn label() -> &'static str {
    t!("Часы", "Clock", tw: "時鐘", zh: "时钟", ja: "時計", ko: "시계", de: "Uhr", fr: "Horloge", es: "Reloj", pt: "Relógio", cs: "Hodiny", tr: "Saat", uk: "Годинник")
}

pub(super) fn rows() -> Vec<Row> {
    let f = CURRENT.get();
    let system = t!("По умолчанию", "Default", tw: "預設", zh: "默认", ja: "既定", ko: "기본값", de: "Standard", fr: "Par défaut", es: "Predeterminado", pt: "Padrão", cs: "Výchozí", tr: "Varsayılan", uk: "Типово");
    let (a, b) = unsafe { clock_texts() };
    let mut rows = vec![
        head(t!("Пример", "Preview", tw: "預覽", zh: "预览", ja: "プレビュー", ko: "미리 보기", de: "Vorschau", fr: "Aperçu", es: "Vista previa", pt: "Prévia", cs: "Náhled", tr: "Önizleme", uk: "Перегляд")),
        Row::new(if b.is_empty() { a } else { format!("{a}\n{b}") }, Kind::Note, |_| {}),
        choice(t!("Время", "Time", tw: "時間", zh: "时间", ja: "時刻", ko: "시간", de: "Zeit", fr: "Heure", es: "Hora", pt: "Hora", cs: "Čas", tr: "Zaman", uk: "Час"), &[(0, system.into()), (12, "12 h".into()), (24, "24 h".into())], f.hour,
            move |hour| save(Format { hour, ..f })),
        choice(t!("Дата", "Date", tw: "日期", zh: "日期", ja: "日付", ko: "날짜", de: "Datum", fr: "Date", es: "Fecha", pt: "Data", cs: "Datum", tr: "Tarih", uk: "Дата"), &[(0, system.into()), (1, "Y-M-D".into()), (2, "D/M/Y".into()), (3, t!("ROC", "ROC", tw: "民國", zh: "民国", ja: "民国", ko: "ROC", de: "ROC", fr: "ROC", es: "ROC", pt: "ROC", cs: "ROC", tr: "ROC", uk: "ROC").into())], f.date,
            move |date| save(Format { date, ..f })),
    ];
    if f.hour != 0 {
        rows.push(toggle(t!("Секунды", "Seconds", tw: "顯示秒數", zh: "显示秒数", ja: "秒を表示", ko: "초 표시", de: "Sekunden", fr: "Secondes", es: "Segundos", pt: "Segundos", cs: "Sekundy", tr: "Saniye", uk: "Секунди"), f.seconds, move || save(Format { seconds: !f.seconds, ..f })));
    }
    rows.extend([
        toggle(t!("День недели", "Weekday", tw: "顯示星期", zh: "显示星期", ja: "曜日", ko: "요일", de: "Wochentag", fr: "Jour de la semaine", es: "Día de la semana", pt: "Dia da semana", cs: "Den v týdnu", tr: "Haftanın günü", uk: "День тижня"), f.weekday, move || save(Format { weekday: !f.weekday, ..f })),
        toggle(t!("Сначала дата", "Date first", tw: "日期在前", zh: "日期在前", ja: "日付を先に表示", ko: "날짜 먼저", de: "Datum zuerst", fr: "Date en premier", es: "Fecha primero", pt: "Data primeiro", cs: "Nejdříve datum", tr: "Önce tarih", uk: "Спочатку дата"), f.date_first, move || save(Format { date_first: !f.date_first, ..f })),
        toggle(t!("В одну строку", "Single line", tw: "合併成一行", zh: "合并为一行", ja: "1 行で表示", ko: "한 줄", de: "Eine Zeile", fr: "Une ligne", es: "Una línea", pt: "Uma linha", cs: "Jeden řádek", tr: "Tek satır", uk: "Один рядок"), f.inline, move || save(Format { inline: !f.inline, ..f })),
    ]);
    rows
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn midnight_leap_day_and_era() {
        let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
        t.wYear = 2024;
        t.wMonth = 2;
        t.wDay = 29;
        let f = Format { hour: 12, date: 3, seconds: true, ..Format::default() };
        let (time, date) = f.render(&t, ("old".into(), "old".into()));
        assert!(time.contains("12:00:00"));
        assert_eq!(date, "113/02/29");
        t.wYear = 1911;
        assert_eq!(f.render(&t, Default::default()).1, "1911/02/29");
    }
    #[test]
    fn default_and_compact() {
        let t = unsafe { std::mem::zeroed() };
        let old = ("08:12".into(), "date".into());
        assert_eq!(Format::default().render(&t, old.clone()), old);
        let f = Format { inline: true, ..Format::default() };
        assert_eq!(f.render(&t, old), ("08:12  date".into(), String::new()));
    }
}
