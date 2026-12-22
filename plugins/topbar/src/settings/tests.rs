use super::*;

#[test]
fn the_slide_stays_inside_its_area_and_comes_back() {
    // out to the end of its room at 24 px/s, then back to the start, again and again, never past the span
    assert_eq!(slide_offset(0, 100_000), 0);
    assert_eq!(slide_offset(-5, 0), 0);
    assert_eq!(slide_offset(100, 0), 0);
    assert_eq!(slide_offset(100, 1000), 24);
    assert_eq!(slide_offset(100, 4167), 100); // the end of its room
    assert_eq!(slide_offset(100, 5000), 80); // on the way back
    assert_eq!(slide_offset(100, 8334), 0); // home again: 8334 ms is a full out-and-back
    assert_eq!(slide_offset(100, 20_000), 80); // the second run, still inside
    assert!(slide_offset(37, 123_456) <= 37);
}

#[test]
fn look_names_are_clean_and_unique() {
    let list = vec![i18n::style::Theme { name: "Night".into(), style: i18n::style::Style::Normal, colors: [u32::MAX; 7], opacity: 100 }];
    assert_eq!(clean_name("  a\tb\n "), "a b");
    assert_eq!(clean_name(""), "");
    assert_eq!(unique_look_name(&list, "Day"), "Day");
    assert_eq!(unique_look_name(&list, "night"), "night (2)");
}

#[test]
fn a_look_stays_on_over_another_base_theme() {
    use i18n::style::{Style, Theme};
    let mut colors = [u32::MAX; 7];
    colors[0] = 0x112233;
    let look = Theme { name: "Mine".into(), style: Style::Normal, colors, opacity: 100 };
    let mut other = Theme { style: Style::Mac, ..look.clone() };
    assert!(look_is_on(&look, &look));
    assert!(look_is_on(&look, &other)); // same colors, Oxid base
    other.colors[0] = 0x445566;
    assert!(!look_is_on(&look, &other));
    let theme_only = Theme { name: "Oxid".into(), style: Style::Mac, colors: [u32::MAX; 7], opacity: 100 };
    assert!(!look_is_on(&theme_only, &look.clone()));
    assert!(look_is_on(&theme_only, &Theme { style: Style::Mac, ..theme_only.clone() }));
}

#[test]
fn keys_skip_captions_and_stop_at_the_ends() {
    let live = [false, true, true, false, true];
    assert_eq!(step(&live, None, true), Some(1)); // the caption on top is skipped
    assert_eq!(step(&live, Some(2), true), Some(4));
    assert_eq!(step(&live, Some(4), true), Some(4)); // the last row stays
    assert_eq!(step(&live, Some(1), false), Some(1)); // so does the first
    assert_eq!(step(&live, None, false), Some(4));
    assert_eq!(step(&[false], None, true), None);
}

#[test]
fn scrolling_keeps_the_focused_row_in_view() {
    let tops = row_tops(&[ROW; 20]);
    assert_eq!(max_scroll(tops[3], 600), 0);
    assert_eq!(max_scroll(tops[20], 600), TOP + ROW * 20 + 24 - 600);
    assert_eq!(keep_visible(0, tops[2], tops[3], 600), 0); // already in view
    let s = keep_visible(0, tops[19], tops[20], 600);
    assert!(TOP + ROW * 20 - s <= 600 && s > 0); // scrolled down just enough
    assert_eq!(keep_visible(s, tops[0], tops[1], 600), 0); // and back up for the first row
}

#[test]
fn a_tall_note_pushes_the_rows_after_it_down() {
    let tops = row_tops(&[ROW, 90, ROW]);
    assert_eq!(tops, vec![0, ROW, ROW + 90, 2 * ROW + 90]);
    assert_eq!(max_scroll(tops[3], 100), TOP + 2 * ROW + 90 + 24 - 100); // the whole note can be scrolled into view
    assert_eq!(keep_visible(0, tops[2], tops[3], 200), TOP + 2 * ROW + 90 + 12 - 200);
}

#[test]
fn a_click_on_a_chip_picks_the_chip_not_its_row() {
    let rc = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
    // the order paint() records them in: the side list, then each chip of a row, then the whole row on top
    let v = [(rc(0, 0, 100, 400), Hit::Side(0)), (rc(300, 10, 350, 30), Hit::Chip(2, 0)), (rc(360, 10, 410, 30), Hit::Chip(2, 1)), (rc(120, 0, 420, 40), Hit::Row(2)), (rc(120, 40, 420, 80), Hit::Row(3))];
    assert!(pick(&v, 380, 20) == Some(Hit::Chip(2, 1)));
    assert!(pick(&v, 310, 20) == Some(Hit::Chip(2, 0)));
    assert!(pick(&v, 200, 20) == Some(Hit::Row(2)), "beside the chips: the row");
    assert!(pick(&v, 355, 20) == Some(Hit::Row(2)), "the gap between two chips: the row");
    assert!(pick(&v, 200, 60) == Some(Hit::Row(3)));
    assert!(pick(&v, 50, 60) == Some(Hit::Side(0)));
    assert!(pick(&v, 500, 500).is_none());
}

#[test]
fn the_search_answers_a_part_of_the_label_or_hint_and_ignores_blank_text() {
    assert!(row_matches("Restart and shut down buttons", "", "shut"));
    assert!(row_matches("Restart and shut down buttons", "", "RESTART"));
    assert!(row_matches("Tile the open windows", "Ctrl+Alt+T", "ctrl"));
    assert!(!row_matches("Tile the open windows", "Ctrl+Alt+T", "restart"));
    assert!(!row_matches("Anything at all", "hint", "   "));
    assert!(!row_matches("Anything at all", "", ""));
}

#[test]
fn every_section_has_a_title_and_rows() {
    assert_eq!(title(), "Настройки панели");
    for s in 0..sections().len() {
        assert!(unsafe { rows(s) }.iter().any(Row::live), "section {s} has nothing to change");
    }
}

#[test]
fn navigation_icons_have_a_separate_size_picker() {
    let page = unsafe { rows(2) };
    let row = page.iter().find(|r| r.label == "Значки кнопок панели").expect("navigation icon size picker");
    let Kind::Choice(values, _) = &row.kind else { panic!("expected size choices") };
    assert_eq!(values, &["Как у значков", "16 px", "20 px", "24 px", "28 px", "32 px"]);
}

#[test]
fn oxid_uses_its_official_name_in_the_theme_picker() {
    assert_eq!(style_name(i18n::style::Style::Mac), "Oxid");
}

#[test]
fn snip_toggle_label_follows_snip_shortcut() {
    use i18n::shortcuts::{Action, MOD_CONTROL, MOD_SHIFT, NONE, Shortcut};
    let shot = Action::BarScreenshot.default();
    let snip = Action::BarSnip.default();
    assert!(snip_toggle_label(snip, shot).contains("Win+Shift+S / PrtSc"));
    assert!(snip_toggle_label(Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'4' as u32), shot).contains("Ctrl+Shift+4 / PrtSc"));
    assert!(snip_toggle_label(snip, Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'P' as u32)).contains("Win+Shift+S / Ctrl+Shift+P"));
    let snip_off = snip_toggle_label(NONE, shot);
    assert!(!snip_off.contains("Win+Shift+S") && !snip_off.contains("none") && snip_off.contains("PrtSc"), "{snip_off}");
    let shot_off = snip_toggle_label(snip, NONE);
    assert!(shot_off.contains("Win+Shift+S") && !shot_off.contains("PrtSc") && !shot_off.contains("none"), "{shot_off}");
    let both_off = snip_toggle_label(NONE, NONE);
    assert!(!both_off.contains("Win+Shift+S") && !both_off.contains("PrtSc") && !both_off.contains("none"), "{both_off}");
}

#[test]
fn screenshot_shortcut_rejects_conflicts() {
    use i18n::shortcuts::{Action, MOD_CONTROL, MOD_SHIFT, Shortcut};
    let mut t = i18n::shortcuts::defaults();
    let f3 = Shortcut::new(0, 0x72);
    t[Action::BarPinClipboard as usize] = f3;
    assert_eq!(check_screenshot_shortcut(Action::BarPinsVisible, f3, &t, false), Err(Action::BarPinClipboard));
    assert_eq!(check_screenshot_shortcut(Action::BarPinClipboard, f3, &t, false), Ok(()));
    assert_eq!(check_screenshot_shortcut(Action::BarScreenshot, Action::BarSnip.default(), &t, false), Err(Action::BarSnip));
    assert_eq!(check_screenshot_shortcut(Action::BarScreenshot, Action::BarTile.default(), &t, false), Err(Action::BarTile));
    assert_eq!(check_screenshot_shortcut(Action::BarScreenshot, Action::BarScreenshot.default(), &t, false), Ok(()));
    assert_eq!(check_screenshot_shortcut(Action::BarScreenshot, Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'P' as u32), &t, false), Ok(()));
    assert!(shot_conflict_msg(Action::BarSnip).contains(Action::BarSnip.label()));
}
