//! topbar flyouts: the month grid and reminders.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

/// January..December in the UI language; Japanese and Chinese name the month by its number (see `month_title`).
pub(super) fn month_name(m: i32) -> &'static str {
    [
        t!("Январь", "January", ja: "1月", pt: "Janeiro", zh: "1月", es: "Enero", de: "Januar", fr: "Janvier", tr: "Ocak", tw: "1月"),
        t!("Февраль", "February", ja: "2月", pt: "Fevereiro", zh: "2月", es: "Febrero", de: "Februar", fr: "Février", tr: "Şubat", tw: "2月"),
        t!("Март", "March", ja: "3月", pt: "Março", zh: "3月", es: "Marzo", de: "März", fr: "Mars", tr: "Mart", tw: "3月"),
        t!("Апрель", "April", ja: "4月", pt: "Abril", zh: "4月", es: "Abril", fr: "Avril", tr: "Nisan", tw: "4月"),
        t!("Май", "May", ja: "5月", pt: "Maio", zh: "5月", es: "Mayo", de: "Mai", fr: "Mai", tr: "Mayıs", tw: "5月"),
        t!("Июнь", "June", ja: "6月", pt: "Junho", zh: "6月", es: "Junio", de: "Juni", fr: "Juin", tr: "Haziran", tw: "6月"),
        t!("Июль", "July", ja: "7月", pt: "Julho", zh: "7月", es: "Julio", de: "Juli", fr: "Juillet", tr: "Temmuz", tw: "7月"),
        t!("Август", "August", ja: "8月", pt: "Agosto", zh: "8月", es: "Agosto", fr: "Août", tr: "Ağustos", tw: "8月"),
        t!("Сентябрь", "September", ja: "9月", pt: "Setembro", zh: "9月", es: "Septiembre", fr: "Septembre", tr: "Eylül", tw: "9月"),
        t!("Октябрь", "October", ja: "10月", pt: "Outubro", zh: "10月", es: "Octubre", de: "Oktober", fr: "Octobre", tr: "Ekim", tw: "10月"),
        t!("Ноябрь", "November", ja: "11月", pt: "Novembro", zh: "11月", es: "Noviembre", fr: "Novembre", tr: "Kasım", tw: "11月"),
        t!("Декабрь", "December", ja: "12月", pt: "Dezembro", zh: "12月", es: "Diciembre", de: "Dezember", fr: "Décembre", tr: "Aralık", tw: "12月"),
    ][(m.clamp(1, 12) - 1) as usize]
}

/// The calendar header: "Сентябрь 2026", "2026年9月".
pub(super) fn month_title(y: i32, m: i32) -> String {
    match winrust_common::lang!() {
        winrust_common::Lang::Ja | winrust_common::Lang::Zh | winrust_common::Lang::ZhTw => format!("{y}年{m}月"),
        _ => format!("{} {y}", month_name(m)),
    }
}

/// Weekday initials of the calendar's first row, Monday first.
pub(super) fn weekday_initials() -> [&'static str; 7] {
    [
        t!("Пн", "Mo", ja: "月", pt: "seg", zh: "一", es: "Lu", fr: "Lu", tr: "Pt", tw: "一"),
        t!("Вт", "Tu", ja: "火", pt: "ter", zh: "二", es: "Ma", de: "Di", fr: "Ma", tr: "Sa", tw: "二"),
        t!("Ср", "We", ja: "水", pt: "qua", zh: "三", es: "Mi", de: "Mi", fr: "Me", tr: "Ça", tw: "三"),
        t!("Чт", "Th", ja: "木", pt: "qui", zh: "四", es: "Ju", de: "Do", fr: "Je", tr: "Pe", tw: "四"),
        t!("Пт", "Fr", ja: "金", pt: "sex", zh: "五", es: "Vi", fr: "Ve", tr: "Cu", tw: "五"),
        t!("Сб", "Sa", ja: "土", pt: "sáb", zh: "六", es: "Sá", tr: "Ct", tw: "六"),
        t!("Вс", "Su", ja: "日", pt: "dom", zh: "日", es: "Do", de: "So", fr: "Di", tr: "Pz", tw: "日"),
    ]
}

/// The dismiss button of notification row `i`.
pub(super) fn note_x(w: i32, i: i32) -> RECT {
    r(w - 48, NOTE_Y + 48 + 56 * i, w - 20, NOTE_Y + 76 + 56 * i)
}

/// Monday-first column of the 1st, and the days in month `m` of year `y`.
pub(super) fn cal_grid(y: i32, m: i32) -> (i32, i32) {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let yy = if m < 3 { y - 1 } else { y };
    let first = ((yy + yy / 4 - yy / 100 + yy / 400 + t[m as usize - 1] + 1) % 7 + 6) % 7;
    let dim = match m {
        2 => if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (first, dim)
}

/// The days in month `m` of year `y`.
pub(crate) fn month_len(y: i32, m: i32) -> i32 {
    cal_grid(y, m).1
}

/// The day the reminders are for: the one clicked in the month, else today.
pub(super) fn pick_day() -> (i32, i32, i32) {
    let p = SELDAY.get();
    if p.0 == 0 { let n = crate::rem::now(); (n.0, n.1, n.2) } else { p }
}

/// The input pill, its Add button, and the delete button of reminder row `i`.
pub(super) fn rem_input(w: i32) -> RECT { r(16, CAL_H + 38, w - 102, CAL_H + 68) }

pub(super) fn rem_add(w: i32) -> RECT { r(w - 96, CAL_H + 38, w - 16, CAL_H + 68) }

pub(super) fn rem_del(w: i32, i: i32) -> RECT { r(w - 44, CAL_H + 74 + 30 * i, w - 18, CAL_H + 100 + 30 * i) }

/// The longest reminder, characters.
pub(super) const REM_MAX: usize = 80;

/// Keeps the typed reminder to its length.
pub(super) fn rem_trim() {
    QUERY.with_borrow_mut(|q| if let Some((i, _)) = q.char_indices().nth(REM_MAX) { q.truncate(i) });
}

/// The text's place inside the input pill.
pub(super) fn rem_text(w: i32) -> RECT {
    let f = rem_input(w);
    RECT { left: f.left + sc(10), right: f.right - sc(8), ..f }
}

/// Gives the reminder field the caret, at the click's `x` if there was one, and starts its blinking over.
pub(super) unsafe fn rem_focus(hw: HWND, x: Option<i32>) {
    REM_FOCUS.set(true);
    if let Some(x) = x {
        if GetFocus() != hw {
            SetFocus(hw);
        }
        let dc = GetDC(hw);
        let f = rem_font();
        let old = SelectObject(dc, f);
        let t = rem_text(size(Kind::Cal).0);
        ime::caret_to(dc, x, t.left, t.right);
        SelectObject(dc, old);
        DeleteObject(f);
        ReleaseDC(hw, dc);
    }
    reset_caret_timer(hw);
    InvalidateRect(hw, null(), 0);
}

pub(super) unsafe fn rem_font() -> HFONT {
    CreateFontW(-sc(13), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr())
}

/// Shows the month `months` away from the one shown; the weeks glide there.
pub(super) fn cal_turn(months: i32) {
    if months == 0 {
        return;
    }
    let (y, m) = CAL.get();
    let n = (y * 12 + m - 1 + months).clamp(1601 * 12, 9999 * 12 + 11); // the years Windows knows
    CAL.set((n.div_euclid(12), n.rem_euclid(12) + 1));
    // (the tests glide whatever this machine chose)
    if !cfg!(test) && !winrust_common::choices::Choice::CalendarJump.is_on() {
        return cal_rest();
    }
    let now = std::time::Instant::now();
    CAL_WAS.set(((y, m), Some(now)));
    if CAL_AT.get().is_none() {
        CAL_AT.set(Some(now));
    }
}

/// The shown month stands still, where it belongs.
pub(super) fn cal_rest() {
    CAL_POS.set(top_week(CAL.get()) as f64);
    CAL_AT.set(None);
    CAL_WAS.set(((0, 0), None));
    CAL_ASKED.set(false); // one asked of a panel since closed never comes
}

/// Days since 1970-01-01.
fn day_number((y, m, d): (i32, i32, i32)) -> i32 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// The date of a day number.
pub(super) fn day_date(n: i32) -> (i32, i32, i32) {
    let z = n + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i32::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// The week (Monday first, counted from 1970) the month's grid begins with.
pub(super) fn top_week((y, m): (i32, i32)) -> i32 {
    (day_number((y, m, 1)) + 3).div_euclid(7)
}

/// The number of the Monday of `week`.
pub(super) fn week_day(week: i32) -> i32 {
    week * 7 - 3
}

/// One frame's step towards `to`, `dt` seconds after the last: fast at first, then ever softer. More turns of the wheel only
/// move the goal, so nothing jumps or starts over. A far month is not scrolled through whole.
pub(super) fn cal_glide(pos: f64, to: f64, dt: f64) -> f64 {
    let left = (to - pos).clamp(-14.0, 14.0) * (-dt / 0.07).exp();
    if left.abs() < 0.01 { to } else { to - left }
}

/// Moves the weeks on to this moment. Returns how far they still are from their place, in weeks.
pub(super) fn cal_step() -> f64 {
    let to = top_week(CAL.get()) as f64;
    let Some(last) = CAL_AT.get() else { return 0.0 };
    let now = std::time::Instant::now();
    let pos = cal_glide(CAL_POS.get(), to, (now - last).as_secs_f64().min(0.05)); // a hitch must not make it jump
    CAL_POS.set(pos);
    CAL_AT.set((pos != to).then_some(now));
    to - pos
}

/// The box the weeks move in.
pub(super) fn cal_area() -> RECT {
    rm(0, 82, CAL_W, 324)
}

/// Whole wheel notches in `delta`, and what is left for the next message.
pub(super) fn notches(delta: i32) -> (i32, i32) {
    (delta / 120, delta % 120)
}

/// What is under the pointer now, without it having moved.
pub(super) unsafe fn act_at_pointer(hw: HWND, k: Kind) -> Option<Act> {
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    ScreenToClient(hw, &mut p);
    act_at(k, p.x, p.y).map(|a| a.1)
}

/// The box of the month grid's cell `i` (0: the first row's Monday).
pub(super) fn cal_cell(i: i32) -> RECT {
    let (col, row) = (i % 7, i / 7);
    rm(18 + 42 * col, 84 + 40 * row, 60 + 42 * col, 120 + 40 * row)
}

/// The days of the months before and after that fill the grid's six weeks: (cell, -1 or 1, day).
pub(super) fn near_days(y: i32, m: i32) -> Vec<(i32, i32, i32)> {
    let (first, dim) = cal_grid(y, m);
    let before = if m == 1 { 31 } else { cal_grid(y, m - 1).1 };
    (0..first).map(|i| (i, -1, before - first + 1 + i)).chain((first + dim..42).map(|i| (i, 1, i - first - dim + 1))).collect()
}

/// Adds what is typed as a reminder for the picked day (Enter / the Add button).
pub(super) fn rem_commit() {
    let text = QUERY.with_borrow(|q| q.clone());
    let now = crate::rem::now();
    match crate::rem::parse(&text, pick_day(), now) {
        // a time already gone would fire at once and vanish: refuse it and say so
        Some(r) if r.at <= now => REM_PAST.set(true),
        Some(r) => {
            crate::rem::add(r);
            QUERY.set(String::new());
            ime::reset_query_caret();
            SELALL.set(false);
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_turns_months_and_small_steps_add_up() {
        assert_eq!(notches(120), (1, 0));
        assert_eq!(notches(-240), (-2, 0));
        assert_eq!(notches(50), (0, 50));
        assert_eq!(notches(50 + 80), (1, 10));
        CAL.set((2026, 12));
        cal_turn(1);
        assert_eq!(CAL.get(), (2027, 1));
        cal_turn(-13);
        assert_eq!(CAL.get(), (2025, 12));
        assert!(CAL_AT.get().is_some());
        cal_rest();
        assert_eq!((CAL_POS.get(), cal_step()), (top_week((2025, 12)) as f64, 0.0));
    }

    #[test]
    fn weeks_and_dates_agree_with_the_month_grid() {
        assert_eq!((day_number((1970, 1, 1)), day_date(0)), (0, (1970, 1, 1)));
        for (y, m) in [(1601, 1), (1970, 1), (2024, 2), (2026, 12), (2027, 2), (9999, 12)] {
            let (first, dim) = cal_grid(y, m);
            let monday = week_day(top_week((y, m)));
            assert_eq!(day_date(monday + first), (y, m, 1));
            assert_eq!(day_date(monday + first + dim - 1), (y, m, dim));
            assert_eq!(day_number((y, m, dim)), monday + first + dim - 1);
            for (cell, _, d) in near_days(y, m) {
                assert_eq!(day_date(monday + cell).2, d);
            }
        }
    }

    #[test]
    fn the_weeks_glide_without_overshooting_at_any_frame_rate() {
        for hz in [30.0, 60.0, 165.0] {
            let (mut p, mut frames) = (0.0, 0);
            while p != 5.0 {
                let next = cal_glide(p, 5.0, 1.0 / hz);
                assert!(next > p && next <= 5.0);
                (p, frames) = (next, frames + 1);
            }
            let s = frames as f64 / hz;
            assert!((0.35..0.6).contains(&s), "{s} s at {hz} Hz");
        }
        assert!(cal_glide(0.0, 600.0, 0.0) >= 586.0); // ten years on: only the last weeks of the way
    }

    #[test]
    fn six_weeks_are_filled_with_the_neighbours_days() {
        let near = near_days(2026, 12); // the 1st is a Tuesday
        assert_eq!(near.first(), Some(&(0, -1, 30)));
        assert_eq!(near[1], (32, 1, 1));
        assert_eq!(near.last(), Some(&(41, 1, 10)));
        assert_eq!(near_days(2027, 2).iter().filter(|d| d.1 < 0).count(), 0); // starts on a Monday
        assert_eq!(near_days(2027, 1)[0], (0, -1, 28));
    }
}
