//! topbar: lang (split out of main.rs; shares its items through `super::*`).
use super::*;
mod profile;
pub(crate) use profile::{current_name, has_icon, paint_language};


mod layouts;
mod menu;
mod worker;

pub(crate) use layouts::{layouts, layout_names, LANG_TRY};
#[cfg(test)]
use layouts::{KlidHint, klid_hint, layout_short};
pub(crate) use menu::{lang_menu, own_foreground, next_lang};
pub(crate) use worker::{lang_target, LangRetry, lang_retry, set_lang, init, stop, refresh_lang, lang_ready, LANG_LABEL, SIG};
#[cfg(test)]
use worker::{IMC_GETCONVERSIONMODE, IMC_GETOPENSTATUS, LANG_MISS_LIMIT, LANG_SOURCE, chinese_mode, update_language_label};

#[cfg(test)]
mod tests {
    use super::{KlidHint, klid_hint, layout_short};

    #[test]
    fn klid_hint_uses_layout_half_not_only_language() {
        assert_eq!(klid_hint(0x0409_0409), KlidHint::Direct(0x0409));
        assert_eq!(klid_hint(0x0000_0410), KlidHint::Direct(0x0410));
        // US-International style: device id in the high word carries a Layout Id
        assert_eq!(klid_hint(0xf001_0409), KlidHint::LayoutId(0x0001));
        assert_eq!(klid_hint(0xf00a_0410), KlidHint::LayoutId(0x000a));
        // substituted layout id in HIWORD (e.g. another keyboard under Italian)
        assert_eq!(klid_hint(0x0418_0410), KlidHint::Direct(0x0418));
    }

    #[test]
    fn layout_short_uses_rop_for_romanian_programmers() {
        // primary layout keeps the language tag; variant layouts use the KBD* DLL stem (KBDROPR → ROP)
        assert_eq!(layout_short("00000418", "ROM"), "ROM");
        assert_eq!(layout_short("00020418", "ROM"), "ROP");
        assert_eq!(layout_short("00010418", "ROM"), "ROS");
        assert_eq!(layout_short("00000410", "ITA"), "ITA");
    }
}

#[test]
fn chinese_ime_mode_follows_conversion() {
    let label = |open, conversion| chinese_mode(|command| match command {
        IMC_GETOPENSTATUS => Some(open),
        IMC_GETCONVERSIONMODE => conversion,
        _ => unreachable!(),
    });
    assert_eq!(label(1, Some(0x401)), Some("中"));
    assert_eq!(label(1, Some(0x400)), Some("英"));
    assert_eq!(label(1, Some(0)), Some("英"));
    assert_eq!(label(0, None), Some("英"));
    assert_eq!(label(1, None), None);
}

#[test]
fn language_label_expires_after_repeated_misses() {
    assert!(update_language_label(&(7, 42, Some("中".into()))));
    for _ in 1..LANG_MISS_LIMIT {
        assert!(!update_language_label(&(7, 42, None)), "a few misses keep the old label");
        assert_eq!(LANG_LABEL.with_borrow(|shown| shown.clone()), "中");
    }
    assert!(update_language_label(&(7, 42, None)), "the last miss expires it");
    assert_eq!(LANG_LABEL.with_borrow(|shown| shown.clone()), "—");
    assert!(update_language_label(&(7, 42, Some("英".into()))), "the next good query restores a label");
    assert_eq!(LANG_LABEL.with_borrow(|shown| shown.clone()), "英");
}

#[test]
fn language_label_keeps_only_its_source_on_timeout() {
    assert!(update_language_label(&(1, 42, Some("中".into()))));
    assert_eq!(LANG_SOURCE.get(), Some((1, 42)));
    assert!(!update_language_label(&(1, 42, None)));
    assert_eq!(LANG_LABEL.with_borrow(|shown| shown.clone()), "中");
    assert!(update_language_label(&(2, 42, None)));
    assert_eq!(LANG_LABEL.with_borrow(|shown| shown.clone()), "—");
    assert_eq!(LANG_SOURCE.get(), None);
    assert!(!update_language_label(&(2, 42, None)));
    assert!(update_language_label(&(1, 43, Some("英".into()))));
    assert!(update_language_label(&(1, 42, None)));
    assert_eq!(LANG_LABEL.with_borrow(|shown| shown.clone()), "—");
}

#[test]
fn a_layout_retry_is_cancelled_when_the_editor_changed() {
    use LangRetry::*;
    assert_eq!(lang_retry(10, 20, 5, 5), Done, "the layout changed: nothing to retry");
    assert_eq!(lang_retry(10, 10, 5, 9), Cancel, "another window is in front: do not retry into it");
    assert_eq!(lang_retry(10, 10, 5, 5), Retry, "same window, same layout: retry");
}
