//! topbar: the screenshot settings that are text (topbar-shot.txt), the file name template and the capture hotkey.
//! No window and no network here, so all of it is tested on the host.

/// `%APPDATA%\topbar-shot.txt`: `key = value` lines, `#` comments. Unknown keys are left alone.
#[derive(Default, Clone, PartialEq, Debug)]
pub(crate) struct Cfg {
    pub folder: String, // empty: Pictures\Screenshots
    pub name: String,
}

pub(crate) const DEFAULT_NAME: &str = "Screenshot %Y-%m-%d %H-%M-%S";

pub(crate) fn parse(text: &str) -> Cfg {
    let mut c = Cfg::default();
    for line in text.lines().map(|l| l.trim_start_matches('\u{feff}').trim()).filter(|l| !l.starts_with('#')) {
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim().to_string());
        match k {
            "folder" => c.folder = v,
            "name" => c.name = v,
            _ => {}
        }
    }
    c
}

/// The text with `key = value` in place of the key's line (or added at the end).
pub(crate) fn with_line(text: &str, key: &str, value: &str) -> String {
    let new = format!("{key} = {value}");
    let mut done = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            let hit = !done && l.trim_start_matches('\u{feff}').split_once('=').is_some_and(|(k, _)| k.trim() == key);
            done |= hit;
            if hit { new.clone() } else { l.to_string() }
        })
        .collect();
    if !done {
        out.push(new);
    }
    out.join("\r\n") + "\r\n"
}

/// The file name (no extension) of the template: %Y %m %d %H %M %S, %window (the program in front), %% a percent sign.
/// `t`: year, month, day, hour, minute, second. Characters a file name cannot hold become `_`.
pub(crate) fn file_name(template: &str, t: [u16; 6], window: &str) -> String {
    let template = if template.is_empty() { DEFAULT_NAME } else { template };
    let mut out = String::new();
    let mut rest = template;
    while let Some(at) = rest.find('%') {
        out += &rest[..at];
        rest = &rest[at + 1..];
        if let Some(r) = rest.strip_prefix("window") {
            out += window;
            rest = r;
            continue;
        }
        let Some(c) = rest.chars().next() else {
            out.push('%');
            break;
        };
        rest = &rest[c.len_utf8()..];
        match "YmdHMS".find(c) {
            Some(0) => out += &format!("{:04}", t[0]),
            Some(i) => out += &format!("{:02}", t[i]),
            None if c == '%' => out.push('%'),
            None => out.extend(['%', c]),
        }
    }
    out += rest;
    let out: String = out.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).take(150).collect();
    let out = out.trim().trim_end_matches('.').to_string(); // Windows drops these, and ".." must not remain
    if out.is_empty() { "Screenshot".to_string() } else { out }
}

// ---------- the hotkey ----------

pub(crate) const CTRL: u32 = 0x100;
pub(crate) const SHIFT: u32 = 0x200;
pub(crate) const ALT: u32 = 0x400;
pub(crate) const WIN: u32 = 0x800;
pub(crate) const PRTSC: u32 = 0x2C;

/// Converts `shotcfg`'s packed `vk | modifiers` (0: default `PrtSc`) into a `Shortcut`.
pub(crate) fn to_shortcut(set: u32) -> crate::i18n::shortcuts::Shortcut {
    use crate::i18n::shortcuts::{Action, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut};
    if set == 0 {
        return Action::BarScreenshot.default();
    }
    let mut mods = 0;
    if set & CTRL != 0 { mods |= MOD_CONTROL; }
    if set & SHIFT != 0 { mods |= MOD_SHIFT; }
    if set & ALT != 0 { mods |= MOD_ALT; }
    if set & WIN != 0 { mods |= MOD_WIN; }
    Shortcut::new(mods, set & 0xFF)
}

/// What a key press captures with the hotkey `set` (vk | modifiers, 0: PrtSc): None, not ours; Some(false), the screen;
/// Some(true), the active window (Alt on top of the hotkey).
#[cfg(test)]
pub(crate) fn hotkey(set: u32, vk: u32, mods: u32) -> Option<bool> {
    let set = if set == 0 { PRTSC } else { set };
    if vk != set & 0xFF {
        return None;
    }
    let want = set & !0xFF;
    if mods == want {
        return Some(false);
    }
    (mods == want | ALT).then_some(true)
}

#[cfg(test)]
pub(crate) fn key_label(set: u32) -> String {
    let set = if set == 0 { PRTSC } else { set };
    let mut s = String::new();
    for (bit, name) in [(WIN, "Win+"), (CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
        if set & bit != 0 {
            s += name;
        }
    }
    s + &match set & 0xFF {
        PRTSC => "PrtSc".to_string(),
        0x91 => "ScrollLock".to_string(),
        0x13 => "Pause".to_string(),
        0x2D => "Insert".to_string(),
        v @ 0x70..=0x87 => format!("F{}", v - 0x6F),
        v @ (0x30..=0x39 | 0x41..=0x5A) => char::from(v as u8).to_string(),
        v => format!("0x{v:02X}"),
    }
}

/// A key the user may not take alone: it types or moves, and the bar would swallow it everywhere.
pub(crate) fn hotkey_allowed(set: u32) -> bool {
    let vk = set & 0xFF;
    set & (CTRL | ALT | WIN) != 0 || matches!(vk, PRTSC | 0x13 | 0x91 | 0x70..=0x87)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: [u16; 6] = [2026, 12, 17, 15, 51, 0];

    #[test]
    fn names() {
        assert_eq!(file_name("%Y-%m-%d_%H-%M-%S_%window", T, "Discord"), "2026-12-17_15-51-00_Discord");
        assert_eq!(file_name("", T, "x"), "Screenshot 2026-12-17 15-51-00");
        assert_eq!(file_name(r"..\..\a:b %q %% %", T, ""), ".._.._a_b %q % %");
        assert_eq!(file_name("..", T, ""), "Screenshot");
        assert_eq!(file_name("%window", T, "a/b"), "a_b");
    }

    #[test]
    fn config_round_trip() {
        let text = "\u{feff}# c\nname = %window\nurl = https://old.test/u\nfield.reqtype = fileupload\n";
        assert_eq!(parse(text).name, "%window");
        assert_eq!(parse(text).folder, "");
        assert_eq!(parse(&with_line(text, "name", "n")).name, "n");
        assert_eq!(parse(&with_line(text, "folder", r"D:\s")).folder, r"D:\s");
        assert!(with_line(text, "name", "n").contains("url = https://old.test/u")); // unknown keys stay
    }

    #[test]
    fn hotkeys() {
        assert_eq!(hotkey(0, PRTSC, 0), Some(false));
        assert_eq!(hotkey(0, PRTSC, ALT), Some(true)); // Alt+PrtSc: the window only
        assert_eq!(hotkey(0, PRTSC, WIN), None);
        assert_eq!(hotkey(CTRL | 0x41, 0x41, CTRL), Some(false));
        assert_eq!(hotkey(CTRL | 0x41, 0x41, CTRL | ALT), Some(true));
        assert_eq!(hotkey(CTRL | 0x41, 0x41, 0), None);
        assert_eq!(key_label(CTRL | SHIFT | 0x34), "Ctrl+Shift+4");
        assert!(hotkey_allowed(0x7B) && hotkey_allowed(CTRL | 0x41));
        assert!(!hotkey_allowed(0x41) && !hotkey_allowed(SHIFT | 0x41));
    }

}
