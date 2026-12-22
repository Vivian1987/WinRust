use super::*;
use super::layout::*;
use super::store::*;

fn fake_dib(w: i32, h: i32, fill: u8) -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[0..4].copy_from_slice(&40u32.to_le_bytes());
    b[4..8].copy_from_slice(&w.to_le_bytes());
    b[8..12].copy_from_slice(&h.to_le_bytes());
    b[14..16].copy_from_slice(&32u16.to_le_bytes());
    b[40..].fill(fill);
    b
}

#[test]
fn history_keeps_newest_first_without_repeats() {
    let mut v = vec![];
    for s in ["a", "b", "a", " ", "c"] {
        push(&mut v, Content::Text(s.to_string()));
    }
    let texts: Vec<&str> = v.iter().map(|e| match &e.content { Content::Text(s) => s.as_str(), _ => "" }).collect();
    assert_eq!(texts, ["c", "a", "b"]);
    for i in 0..40 {
        push(&mut v, Content::Text(i.to_string()));
    }
    assert_eq!(v.len(), 25);
    assert_eq!(v[0].content, Content::Text("39".into()));
    assert_eq!(preview_text("x\n  y\tz"), "x\ny z");
    assert!(preview_text(&"й".repeat(300)).ends_with('…'));
}

#[test]
fn dib_must_hold_the_pixels_it_claims() {
    assert!(dib_complete(&fake_dib(2, -3, 1))); // 24 bytes of pixels after the header
    assert!(!dib_complete(&fake_dib(10000, 10000, 1)));
    assert!(!dib_complete(&fake_dib(2, 4, 1)));
    assert!(!dib_complete(&[0u8; 10]));
}

#[test]
fn images_are_stored_deduplicated_and_parsed() {
    let mut v = vec![];
    let d1 = fake_dib(1920, -1080, 1);
    let d2 = fake_dib(800, 600, 2);
    assert_eq!(dib_dims(&d1), Some((1920, 1080)));
    assert_eq!(dib_dims(&d2), Some((800, 600)));
    assert_eq!(dib_dims(&[0u8; 10]), None);
    assert_eq!(dib_pixel_offset(&d1), Some(40));
    assert_eq!(fit_image(1920, 1080, 200, 100), (178, 100));

    push(&mut v, Content::Image { dib: d1.clone(), w: 1920, h: 1080 });
    push(&mut v, Content::Text("hello".into()));
    push(&mut v, Content::Image { dib: d1.clone(), w: 1920, h: 1080 });
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].content, Content::Image { dib: d1, w: 1920, h: 1080 });
}

#[test]
fn pin_stays_in_place_and_clear_never_wipes_pinned_items() {
    let mut v = vec![];
    push(&mut v, Content::Text("one".into()));
    push(&mut v, Content::Text("two".into()));
    push(&mut v, Content::Text("three".into()));
    // Order: three (0), two (1), one (2) -> pin "one" stays at index 2
    toggle_pin(&mut v, 2);
    assert!(v[2].pinned);
    assert_eq!(v[0].content, Content::Text("three".into()));
    assert_eq!(v[2].content, Content::Text("one".into()));

    // New copy goes to index 0; pinned "one" shifts down naturally and stays pinned
    push(&mut v, Content::Text("four".into()));
    assert_eq!(v[0].content, Content::Text("four".into()));
    assert_eq!(v[3].content, Content::Text("one".into()));
    assert!(v[3].pinned);

    // Remove "four"
    remove(&mut v, 0);
    assert_eq!(v[0].content, Content::Text("three".into()));

    // Clear removes unpinned items and NEVER wipes pinned items even if clicked again
    clear(&mut v);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].content, Content::Text("one".into()));
    clear(&mut v);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].content, Content::Text("one".into()));
}

#[test]
fn can_include_in_clipboard_history_respects_dword_value() {
    assert!(!allows_history(Some(&0u32.to_le_bytes())));
    assert!(allows_history(Some(&1u32.to_le_bytes())));
    assert!(allows_history(None));
    assert!(allows_history(Some(&[0, 0])));
}

#[test]
fn clamp_to_work_keeps_panel_on_cursor_monitor() {
    // Secondary monitor to the right: x = 1920..3840, y = 0..1040
    let work = RECT { left: 1920, top: 0, right: 3840, bottom: 1040 };
    assert_eq!(clamp_to_work(2500, 400, 356, 300, work), (2500, 400));
    assert_eq!(clamp_to_work(3700, 900, 356, 300, work), (3476, 732));
    assert_eq!(clamp_to_work(1900, -20, 356, 300, work), (1928, 8));
}

#[test]
fn empty_hint_follows_snip_shortcut() {
    use winrust_common::shortcuts::{Action, MOD_ALT, MOD_SHIFT, NONE, Shortcut};
    assert!(empty_hint(Action::BarSnip.default()).contains("Win+Shift+S"));
    assert!(empty_hint(Shortcut::new(MOD_ALT | MOD_SHIFT, b'A' as u32)).contains("Alt+Shift+A"));
    let off = empty_hint(NONE);
    assert!(!off.contains("Win+Shift+S") && !off.contains("none"), "{off}");
}
