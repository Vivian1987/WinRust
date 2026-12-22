use super::*;
use super::favorites::favorites_lead;
use super::layout::search_visible;

#[test]
fn hidden_search_returns_for_typing_and_ime() {
    assert!(search_visible(false, true, false));
    assert!(!search_visible(true, true, false));
    assert!(search_visible(true, false, false));
    assert!(search_visible(true, true, true));
}
/// The mod store's row: WinRust's styles show it unless it is switched off, the macOS style only when asked to.

#[cfg(test)]
mod windows_recent_tests {
    use super::*;
    use super::filter::{push_windows_recent, select_windows_recent, windows_recent_candidate};

    #[test]
    fn explicit_launches_are_case_folded_most_recent_first_and_bounded() {
        let mut history = vec![];
        for i in 0..40 {
            push_windows_recent(&mut history, &format!("App{i}.exe"));
        }
        push_windows_recent(&mut history, "APP20.EXE");
        assert_eq!(&history[..3], &["app20.exe", "app39.exe", "app38.exe"]);
        assert_eq!(history.len(), 32);
        assert_eq!(history.iter().filter(|p| *p == "app20.exe").count(), 1);
        history.clear();
        assert!(select_windows_recent(&history, |_| Some(1)).is_empty());
    }

    #[test]
    fn recent_limits_to_six_eligible_entries_and_keeps_all_unchanged() {
        let history = (0..12).map(|i| i.to_string()).collect::<Vec<_>>();
        let recent = select_windows_recent(&history, |p| {
            p.parse::<usize>().ok().filter(|n| ![0, 2, 4].contains(n))
        });
        assert_eq!(recent, [1, 3, 5, 6, 7, 8]); // stale/grouped/pinned exclusions don't consume a slot
        let all = (0..12).collect::<Vec<_>>();
        let prefix_len = recent.len();
        let combined = recent.into_iter().chain(all.iter().copied()).collect::<Vec<_>>();
        assert_eq!(combined[prefix_len..], all);
    }
}


#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn first_down_selects_first_row() {
        assert_eq!(arrow_row(None, true, 1, 5), 0);
    }

    #[test]
    fn first_up_selects_last_grid_row() {
        assert_eq!(arrow_row(None, false, 2, 5), 4);
    }

    #[test]
    fn arrows_move_by_step_and_clamp() {
        assert_eq!(arrow_row(Some(0), true, 2, 5), 2);
        assert_eq!(arrow_row(Some(4), true, 2, 5), 4);
        assert_eq!(arrow_row(Some(1), false, 2, 5), 0);
    }

    #[test]
    fn favourites_lead_only_until_selection_or_search() {
        assert!(favorites_lead(true, true, false));
        assert!(!favorites_lead(true, true, true));
        assert!(!favorites_lead(false, true, false));
        assert!(!favorites_lead(true, false, false));
    }

    #[test]
    fn enter_prefers_hover_over_default_or_keyboard_selection() {
        assert_eq!(enter_choice(true, Some(EnterHover::App(3)), false, 0, Some(8)), EnterTarget::Row(3));
        assert_eq!(enter_choice(true, Some(EnterHover::Favorite(4)), true, 2, None), EnterTarget::Favorite(4));
        assert_eq!(enter_choice(false, Some(EnterHover::App(3)), false, 2, Some(8)), EnterTarget::Favorite(8));
    }

    #[test]
    fn enter_uses_keyboard_selection_before_default_favorite() {
        assert_eq!(enter_choice(false, None, true, 2, Some(8)), EnterTarget::Row(2));
        assert_eq!(enter_choice(false, None, false, 0, Some(8)), EnterTarget::Favorite(8));
        assert_eq!(enter_choice(false, None, false, 0, None), EnterTarget::Row(0));
    }
}

#[cfg(test)]
mod pinyin_tests {
    use super::*;

    fn has(name: &str, full: &str, ini: &str) -> bool {
        pinyin_keys(name).iter().any(|(f, i)| f == full && i == ini)
    }

    #[test]
    fn han_names_get_full_pinyin_and_initials() {
        let keys = pinyin_keys("微信");
        assert_eq!(keys[0], ("weixin".to_string(), "wx".to_string())); // the common reading comes first
        assert!(keys.contains(&("weixin".to_string(), "wx".to_string())));
        assert!(has("音乐", "yinyue", "yy"));
        assert!(has("音乐", "yinle", "yl"));
        assert!(has("重庆", "chongqing", "cq"));
        assert!(has("银行", "yinhang", "yh"));
        assert!(has("QQ音乐", "qqyinyue", "qqyy"));
        assert!(has("WPS 文字", "wpswenzi", "wpswz"));
    }

    #[test]
    fn names_without_han_get_no_pinyin_keys() {
        assert!(pinyin_keys("Visual Studio Code").is_empty());
        assert!(pinyin_keys("7-Zip").is_empty());
    }

    #[test]
    fn pinyin_matches_by_score_pre() {
        let (full, ini) = &pinyin_keys("微信")[0];
        assert_eq!(score_pre(full, ini, "weixin", 6), Some(0));
        assert_eq!(score_pre(full, ini, "wx", 2), Some(2));
        assert_eq!(score_pre(full, ini, "xin", 3), Some(3));
    }
}
