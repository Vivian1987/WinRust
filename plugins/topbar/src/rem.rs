//! Reminders of the calendar flyout: added for a day with "HH:MM text", kept in `%APPDATA%\topbar-reminders.txt`
//! (one `yyyy-mm-dd hh:mm|text` per line), shown in the corner of the screen when they fall due.

use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub struct Rem {
    pub at: (i32, i32, i32, i32, i32), // y, m, d, hh, mm
    pub text: String,
}

static LIST: LazyLock<Mutex<Vec<Rem>>> = LazyLock::new(|| Mutex::new(load()));

fn file() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("topbar-reminders.txt")
}

fn load() -> Vec<Rem> {
    let mut v: Vec<Rem> = std::fs::read_to_string(file()).unwrap_or_default().lines().filter_map(line).collect();
    v.sort_by_key(|r| r.at);
    v
}

fn line(l: &str) -> Option<Rem> {
    let (when, text) = l.split_once('|')?;
    let (date, time) = when.split_once(' ')?;
    let mut d = date.split('-').map(|x| x.parse::<i32>());
    let mut t = time.split(':').map(|x| x.parse::<i32>());
    let at = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    Some(Rem { at, text: text.to_string() })
}

fn save(v: &[Rem]) {
    let s: String = v.iter().map(|r| format!("{:04}-{:02}-{:02} {:02}:{:02}|{}\n", r.at.0, r.at.1, r.at.2, r.at.3, r.at.4, r.text)).collect();
    let _ = std::fs::write(file(), s);
}

/// "15:30 call mum" → 15:30 on `day`; without a time: 09:00, or an hour from now when the day is today.
pub fn parse(input: &str, day: (i32, i32, i32), now: (i32, i32, i32, i32, i32)) -> Option<Rem> {
    let s: String = input.chars().map(|c| if c == '|' || c.is_control() { ' ' } else { c }).collect();
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (first, rest) = s.split_once(' ').unwrap_or((s, ""));
    let timed = first.split_once(':').and_then(|(h, m)| Some((h.parse::<i32>().ok()?, m.parse::<i32>().ok()?))).filter(|&(h, m)| (0..24).contains(&h) && (0..60).contains(&m));
    let ((h, m), text) = match timed {
        Some(hm) => (hm, if rest.trim().is_empty() { title() } else { rest.trim() }),
        None => {
            let later = (now.3 * 60 + now.4 + 60).min(23 * 60 + 59);
            (if day == (now.0, now.1, now.2) { (later / 60, later % 60) } else { (9, 0) }, s)
        }
    };
    Some(Rem { at: (day.0, day.1, day.2, h, m), text: text.to_string() })
}

pub fn now() -> (i32, i32, i32, i32, i32) {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    (t.wYear as i32, t.wMonth as i32, t.wDay as i32, t.wHour as i32, t.wMinute as i32)
}

pub fn add(r: Rem) {
    let mut v = LIST.lock().unwrap();
    v.push(r);
    v.sort_by_key(|r| r.at);
    save(&v);
}

pub fn remove(r: &Rem) {
    let mut v = LIST.lock().unwrap();
    if let Some(i) = v.iter().position(|x| x == r) {
        v.remove(i);
        save(&v);
    }
}

/// The reminders of one day, in time order.
pub fn on_day(d: (i32, i32, i32)) -> Vec<Rem> {
    LIST.lock().unwrap().iter().filter(|r| (r.at.0, r.at.1, r.at.2) == d).cloned().collect()
}

/// Called every second on the bar's thread: the ones that fell due are shown and dropped.
pub fn check() {
    let n = now();
    let due: Vec<Rem> = {
        let mut v = LIST.lock().unwrap();
        if !v.iter().any(|r| r.at <= n) {
            return;
        }
        let (due, keep): (Vec<_>, Vec<_>) = v.drain(..).partition(|r| r.at <= n);
        *v = keep;
        save(&v);
        due
    };
    for r in &due {
        crate::island::remind(&r.text); // the island shows it too, without taking the keyboard
    }
    due.into_iter().for_each(notice);
}

fn title() -> &'static str {
    t!("Напоминание", "Reminder", ja: "リマインダー", pt: "Lembrete", zh: "提醒", es: "Recordatorio", de: "Erinnerung", fr: "Rappel", tr: "Anımsatıcı", tw: "提醒", ko: "미리 알림")
}

const SNOOZE_MIN: i32 = 10;

/// The reminder in the corner of the screen, with Windows' reminder sound: it stays until it is put off or closed.
pub(crate) fn notice(r: Rem) {
    use crate::toast::{Pick, Toast};
    unsafe {
        crate::toast::show(Toast {
            tag: "",
            glyph: "\u{EA8F}", // a bell
            head: title().into(),
            picture: None,
            title: r.text.clone(),
            text: format!("{:02}:{:02}", r.at.3, r.at.4),
            buttons: vec![
                tf!("Через {} мин", "In {} minutes", ja: "{} 分後", pt: "Em {} minutos", zh: "{} 分钟后", es: "En {} minutos", de: "In {} Minuten", fr: "Dans {} minutes", tr: "{} dakika sonra", tw: "{} 分鐘後", ko: "{}분 후", SNOOZE_MIN),
                t!("Закрыть", "Dismiss", ja: "閉じる", pt: "Dispensar", zh: "关闭", es: "Descartar", de: "Schließen", fr: "Ignorer", tr: "Kapat", tw: "關閉", ko: "해제").into(),
            ],
            ms: 0,
            done: Box::new(move |pick| if pick == Pick::Button(0) {
                add(Rem { at: later(now(), SNOOZE_MIN), text: r.text.clone() });
            }),
        });
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT, SND_SYSTEM};
        let name: Vec<u16> = "Notification.Reminder\0".encode_utf16().collect();
        let _ = PlaySoundW(windows::core::PCWSTR(name.as_ptr()), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM);
    }
}

/// `min` minutes after `t`, over midnight and the month's end too.
fn later(t: (i32, i32, i32, i32, i32), min: i32) -> (i32, i32, i32, i32, i32) {
    let all = t.3 * 60 + t.4 + min;
    let (mut y, mut m, mut d) = (t.0, t.1, t.2 + all / 1440);
    let dim = crate::fly::month_len(y, m);
    if d > dim {
        (m, d) = (m + 1, d - dim);
    }
    if m > 12 {
        (y, m) = (y + 1, 1);
    }
    (y, m, d, all % 1440 / 60, all % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: (i32, i32, i32, i32, i32) = (2026, 12, 9, 14, 30);

    #[test]
    fn timed_untimed_and_junk() {
        assert_eq!(parse("15:30 call mum", (2026, 12, 10), NOW).unwrap().at, (2026, 12, 10, 15, 30));
        assert_eq!(parse("buy milk", (2026, 12, 10), NOW).unwrap().at, (2026, 12, 10, 9, 0)); // other day: 09:00
        assert_eq!(parse("buy milk", (2026, 12, 9), NOW).unwrap().at, (2026, 12, 9, 15, 30)); // today: in an hour
        assert_eq!(parse("25:00 x", (2026, 12, 10), NOW).unwrap().text, "25:00 x"); // not a time: all text
        assert!(parse("   ", (2026, 12, 10), NOW).is_none());
        assert_eq!(parse("9:05 a|b", (2026, 12, 10), NOW).unwrap().text, "a b");
    }

    #[test]
    fn putting_off_crosses_midnight_and_the_year() {
        assert_eq!(later((2026, 12, 9, 14, 55), 10), (2026, 12, 9, 15, 5));
        assert_eq!(later((2026, 12, 31, 23, 55), 10), (2027, 1, 1, 0, 5));
        assert_eq!(later((2028, 2, 28, 23, 50), 10), (2028, 2, 29, 0, 0));
    }

    #[test]
    fn file_line_round_trip() {
        let r = Rem { at: (2026, 1, 2, 3, 4), text: "x y".into() };
        assert_eq!(line("2026-01-02 03:04|x y"), Some(r));
    }
}
