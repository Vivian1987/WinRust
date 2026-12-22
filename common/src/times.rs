//! Times shown to the user follow the system's own short-time format — 12-hour with AM/PM when the
//! user runs one — not a hardcoded 24-hour shape (patch 1: the Event Viewer and the task manager's
//! App history page showed 24-hour times whatever the machine was set to).

use std::ptr::null;
use windows_sys::Win32::Foundation::SYSTEMTIME;

const LOCALE_USER_DEFAULT: u32 = 0x0400;
const TIME_NOSECONDS: u32 = 2;

/// The time of `t` as the user's locale formats its short time (`GetTimeFormatW`, the user default
/// locale): "13:11" on a 24-hour machine, "1:11 PM" on a 12-hour one. `secs` keeps the seconds the
/// locale's format asks for; without it they are dropped (TIME_NOSECONDS). If the locale cannot be
/// asked, the plain 24-hour `HH:mm[:ss]` shape comes back.
pub fn time_text(t: &SYSTEMTIME, secs: bool) -> String {
    let mut a = [0u16; 40];
    let n = unsafe { windows_sys::Win32::Globalization::GetTimeFormatW(LOCALE_USER_DEFAULT, if secs { 0 } else { TIME_NOSECONDS }, t, null(), a.as_mut_ptr(), 40) };
    if n > 1 {
        return String::from_utf16_lossy(&a[..n as usize - 1]);
    }
    if secs {
        format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
    } else {
        format!("{:02}:{:02}", t.wHour, t.wMinute)
    }
}

/// One part of a stored stamp: "2026-12-14 13:11" and "2026-12-14 13:11:45" both parse.
fn stamp_parts(stored: &str) -> Option<(u16, u16, u16, u16, u16, u16)> {
    let mut d = stored.split(['-', ' ', ':']).filter_map(|p| p.parse::<u16>().ok());
    Some((d.next()?, d.next()?, d.next()?, d.next()?, d.next()?, d.next().unwrap_or(0)))
}

/// A history stamp as the user's time format shows it: the stored lines are "2026-12-14 13:11"
/// (24-hour, sortable, the file format), the display is "2026-12-14 1:11 PM" on a 12-hour machine.
/// The date stays ISO. Anything that does not parse comes back as it was written.
pub fn stamp_display(stored: &str) -> String {
    let Some((y, mo, d, h, mi, sec)) = stamp_parts(stored) else { return stored.to_string() };
    if !(1..=9999).contains(&y) || !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 59 {
        return stored.to_string();
    }
    let t = SYSTEMTIME { wYear: y, wMonth: mo, wDayOfWeek: 0, wDay: d, wHour: h, wMinute: mi, wSecond: sec, wMilliseconds: 0 };
    format!("{}-{:02}-{:02} {}", y, mo, d, time_text(&t, sec > 0))
}

#[cfg(test)]
mod tests {
    use super::{stamp_display, stamp_parts};

    #[test]
    fn stored_stamps_parse_with_and_without_seconds() {
        assert_eq!(stamp_parts("2026-12-14 13:11"), Some((2026, 12, 14, 13, 11, 0)));
        assert_eq!(stamp_parts("2026-12-14 13:11:45"), Some((2026, 12, 14, 13, 11, 45)));
        assert_eq!(stamp_parts("not a stamp"), None);
    }

    #[test]
    fn a_broken_stamp_stands_as_it_was_written() {
        assert_eq!(stamp_display("2026-99-99 99:99"), "2026-99-99 99:99");
        assert_eq!(stamp_display("junk"), "junk");
    }
}
