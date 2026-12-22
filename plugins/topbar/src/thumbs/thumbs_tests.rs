//! Unit tests for thumbs layout, hold hysteresis, media matching, and snap-group geometry.

use super::*;
use super::icons::{CARD_ICONS, CardIcon, EXE_CARDS, card_icon, fit_thumbnail, keep_exe_icon};
use super::preview_state::{
    HoldInput, HoldStep, PreviewHold, app_label, layout_pv_rects,
    narrow_by_title, step_hold,
};


#[test]
fn native_frame_is_centered_and_can_hide_the_icon_underneath() {
    let area = RECT { left: 10, top: 28, right: 210, bottom: 128 };
    let skinny = fit_thumbnail(area, SIZE { cx: 30, cy: 300 }).unwrap();
    assert_eq!((skinny.left, skinny.top, skinny.right, skinny.bottom), (105, 28, 115, 128));
    assert!(fit_thumbnail(area, SIZE { cx: 0, cy: 0 }).is_none());
    let small = fit_thumbnail(area, SIZE { cx: 20, cy: 20 }).unwrap();
    assert_eq!((small.left, small.top, small.right, small.bottom), (100, 68, 120, 88));
}

#[test]
fn closing_a_popup_releases_its_icon_copies() {
    unsafe {
        use super::*;
        let host = 1usize as HWND;
        let icon = CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION));
        assert!(!icon.is_null());
        CARD_ICONS.with_borrow_mut(|all| { all.insert(host as usize, vec![CardIcon { exe: String::new(), own: icon }]); });
        unregister(host, &mut Vec::new());
        assert!(CARD_ICONS.with_borrow(|all| !all.contains_key(&(host as usize))));
        let mut info: ICONINFO = zeroed();
        assert_eq!(GetIconInfo(icon, &mut info), 0);
    }
}

#[test]
fn a_programs_card_icon_outlives_the_popup_and_wins_over_the_window_icon() {
    unsafe {
        use super::*;
        let host = 2usize as HWND;
        let copy = || CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION));
        let (own, crisp) = (copy(), copy());
        CARD_ICONS.with_borrow_mut(|all| { all.insert(host as usize, vec![CardIcon { exe: r"c:\a.exe".into(), own }]); });
        assert_eq!(card_icon(host, 0), own, "until the worker is done");
        keep_exe_icon((r"c:\a.exe".into(), sc(48)), crisp);
        assert_eq!(card_icon(host, 0), crisp);
        unregister(host, &mut Vec::new());
        assert!(card_icon(host, 0).is_null());
        let mut info: ICONINFO = zeroed();
        assert_eq!(GetIconInfo(own, &mut info), 0);
        assert_eq!(EXE_CARDS.with_borrow(|m| m.get(&(r"c:\a.exe".to_string(), sc(48))).copied()), Some(crisp));
    }
}

#[test]
fn grid_balances_rows_and_centers_the_last_one() {
    // 5 cards of 100 in 350 px: at most 3 fit per row -> 2 rows of 3 + 2, the 2 centered under the 3
    let (r, tw, th) = grid(5, 350, 1000, 100, 50, 10);
    assert_eq!((tw, th), (320, 110));
    assert_eq!(r[0].left, 0);
    assert_eq!(r[3].left, 55);
    assert_eq!(r[4].top, 60);
}

#[test]
fn grid_shrinks_cards_when_they_do_not_fit() {
    let (r, _, th) = grid(40, 500, 200, 100, 50, 10);
    assert_eq!(r.len(), 40);
    assert!(th <= 200, "{th}");
    assert!(r[0].right < 100);
}

#[test]
fn media_strip_sits_below_preview_area_without_overlap() {
    use super::{CARD_H, CARD_W, MEDIA_H, media_hit, media_rects, preview_area_with};
    let card = RECT { left: 10, top: 10, right: 10 + CARD_W, bottom: 10 + CARD_H + MEDIA_H };
    let pv = preview_area_with(&card, true);
    let btns = media_rects(&card);
    assert!(btns[0].right <= btns[1].left && btns[1].right <= btns[2].left);
    for (i, b) in btns.iter().enumerate() {
        assert!(b.top >= pv.bottom, "button {i} overlaps preview area");
        assert!(b.bottom <= card.bottom && b.left >= card.left && b.right <= card.right);
        assert_eq!(media_hit(&card, (b.left + b.right) / 2, (b.top + b.bottom) / 2), Some(i as u8));
    }
    assert_eq!(media_hit(&card, card.left + 2, card.top + 2), None);
}

#[test]
fn grid_of_nothing_is_empty() {
    assert_eq!(grid(0, 100, 100, 10, 10, 1).0.len(), 0);
}

#[test]
fn pinned_preview_waits_for_release_then_dismisses_cleanly() {
    let idle = HoldInput { inside: false, on_btn: false, down: false, esc: false, fly_open: false, fg: 42 };
    // while the opening click is still held, wait without hiding even outside the popup
    assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 100, HoldInput { down: true, ..idle }), HoldStep::Keep(PreviewHold::WaitingRelease, 0));
    // released inside hands straight off to normal hover; released outside pins with the current foreground window
    assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 120, HoldInput { inside: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
    assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 120, idle), HoldStep::Keep(PreviewHold::Pinned(42), 0));
    // pinned stays visible well past the 300 ms hover grace period until the pointer enters or the user dismisses it
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_000, idle), HoldStep::Keep(PreviewHold::Pinned(42), 0));
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { down: true, ..idle }), HoldStep::Hide);
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { fg: 99, ..idle }), HoldStep::Hide);
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { esc: true, ..idle }), HoldStep::Hide);
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { fly_open: true, ..idle }), HoldStep::Hide);
    // clicking or hovering inside (or back on the bar button) switches to hover instead of hiding
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { inside: true, down: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { on_btn: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
    // once in hover mode, the 300 ms grace period hides it after leaving, and any open flyout hides it at once
    assert_eq!(step_hold(PreviewHold::Hover, 0, 5_200, idle), HoldStep::Keep(PreviewHold::Hover, 5_200));
    assert_eq!(step_hold(PreviewHold::Hover, 5_200, 5_500, idle), HoldStep::Keep(PreviewHold::Hover, 5_200));
    assert_eq!(step_hold(PreviewHold::Hover, 5_200, 5_501, idle), HoldStep::Hide);
    assert_eq!(step_hold(PreviewHold::Hover, 0, 5_200, HoldInput { inside: true, fly_open: true, ..idle }), HoldStep::Hide);
}

#[test]
fn layout_pv_rects_places_groups_above_windows_with_separator() {
    use layout_pv_rects;
    // 1 group card + 2 window cards: group centered on top row, separator between, 2 windows below.
    let (rects, sep, tw, th) = layout_pv_rects(1, 2, 1000, 600, 220, 160, 160, 10, 10);
    assert_eq!(rects.len(), 3);
    let sep_y = sep.expect("divider expected when both groups and windows exist");
    assert_eq!(tw, 470); // 10 + 220 + 10 + 220 + 10
    assert_eq!(th, 350); // 10 + 160 + 10 + 160 + 10
    assert!(rects[0].bottom <= sep_y && sep_y <= rects[1].top);
    assert_eq!(rects[0].left, 125); // centered over 450px width
    assert_eq!(rects[1].left, 10);
    assert_eq!(rects[2].left, 240);
    // No group cards: no separator.
    let (only_wins, no_sep, _, _) = layout_pv_rects(0, 2, 1000, 600, 220, 160, 160, 10, 10);
    assert_eq!(only_wins.len(), 2);
    assert!(no_sep.is_none());
}

#[test]
fn app_label_uses_window_title_for_generic_hosts() {
    use app_label;
    assert_eq!(app_label(r"c:\windows\system32\applicationframehost.exe", "Calculator"), "Calculator");
    assert_eq!(app_label(r"c:\program files\code\code.exe", "main.rs - VS Code"), "Code");
    assert_eq!(app_label("", "Untitled"), "Untitled");
}

#[test]
fn dwm_allows_two_thumbnails_for_same_host_and_source() {
    unsafe {
        use super::*;
        let hi = GetModuleHandleW(null());
        let host = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP, -28000, -26000, 240, 160, null_mut(), null_mut(), hi, null());
        let src = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), wide("ThumbSrc").as_ptr(), WS_POPUP | WS_VISIBLE, -27000, -26000, 200, 120, null_mut(), null_mut(), hi, null());
        assert!(!host.is_null() && !src.is_null());
        let mut id1 = 0isize;
        let mut id2 = 0isize;
        let hr1 = DwmRegisterThumbnail(host, src, &mut id1);
        let hr2 = DwmRegisterThumbnail(host, src, &mut id2);
        if hr1 == 0 { DwmUnregisterThumbnail(id1); }
        if hr2 == 0 { DwmUnregisterThumbnail(id2); }
        DestroyWindow(src);
        DestroyWindow(host);
        assert_eq!(hr1, 0, "first DwmRegisterThumbnail failed: {hr1:#x}");
        assert_eq!(hr2, 0, "second DwmRegisterThumbnail for same pair failed: {hr2:#x}");
        assert_ne!(id1, id2);
    }
}

#[test]
fn the_track_title_picks_the_window_it_plays_in() {
    use narrow_by_title;
    let matched = [true, true];
    let titles = vec!["Neon River - YouTube — Chrome".to_string(), "Downloads — Chrome".to_string()];
    assert_eq!(narrow_by_title(&matched, &titles, "Neon River"), vec![true, false]);
    // no window carries the track (the player names it differently): the whole app keeps the transport
    assert_eq!(narrow_by_title(&matched, &titles, "Some other song"), matched.to_vec());
    let both = vec!["Neon River".to_string(), "Neon River (live)".to_string()];
    assert_eq!(narrow_by_title(&matched, &both, "Neon River"), matched.to_vec());
    // one window of the app is never narrowed: the session already belongs to that app alone
    assert_eq!(narrow_by_title(&[true], &["Downloads — Chrome".to_string()], "Neon River"), vec![true]);
    assert_eq!(narrow_by_title(&[false, false], &titles, "Neon River"), vec![false, false]);
}
