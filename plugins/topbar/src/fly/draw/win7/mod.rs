//! Win7-style Start menu and tools dropdown: geometry and painting.
//! Left column: pinned apps + programs (search box at the bottom).
//! Right column: system links, the split shut-down button (power menu on its arrow) and the footer hint.
//! Tools dropdown: a narrow horizontal strip of tool icons above the bar (Search, Task View, Recycle Bin, gear).
//!
//! The geometry functions return physical pixels of the flyout window. Their `w` and `h` arguments are the panel's
//! logical size from `size(Kind::Start)`; each vertical position that depends on the panel height uses `h`, so
//! the search box, the links and the shut-down button stay inside the panel at any height and DPI scale.

use super::*;
use crate::mac::draw_icon;
use winrust_common::style::Pal;

/// The panel's width in logical px: wide enough for two columns plus margins.
pub(crate) const WIN7_W: i32 = 584;
/// The shortest panel height in logical px. `start_h()` does not go under it while the room allows it.
pub(crate) const WIN7_MIN_H: i32 = 320;
/// The tallest panel height in logical px.
pub(crate) const WIN7_MAX_H: i32 = 560;

/// Left column width: pinned + programs.
const LEFT_W: i32 = 300;
/// Gap between the two columns.
const GAP: i32 = 12;
/// Margins around the panel.
const MARGIN: i32 = 24;
/// Top margin inside the columns.
pub(crate) const TOP_MARGIN: i32 = 20;
/// Height of one row in the left column (pinned item or program row).
pub(crate) const ROW_H: i32 = 40;
/// Height of the search box at the bottom of the left column.
const SEARCH_H: i32 = 40;
/// Gap between the list area and the search box.
const SEARCH_GAP: i32 = 8;
/// Footer strip at the bottom of the panel (hint text).
const FOOTER_H: i32 = 30;
const FOOTER_PAD: i32 = 6;
/// Height of one link row in the right column.
const LINK_H: i32 = 34;
/// Top margin for the links column.
const LINK_TOP: i32 = 20;
/// Height of the shut-down split button at bottom right.
const SHUTDOWN_H: i32 = 44;
/// Width of the arrow part of the shut-down button (opens the power menu).
const SHUTDOWN_ARROW_W: i32 = 30;
/// Power menu popup: width, row height and inner padding (logical px).
const POWER_MENU_W: i32 = 184;
const POWER_ROW_H: i32 = 34;
const POWER_MENU_PAD: i32 = 4;
/// Width of the on-screen-keyboard button at the right end of the search box.
const KEYBOARD_W: i32 = 40;
/// Win7 tools dropdown strip: height, cell width and inner padding (logical px).
const TOOLS_H: i32 = 56;
const TOOL_W: i32 = 46;
const TOOL_PAD: i32 = 6;

mod layout;
mod paint;

pub(crate) use layout::{rows_avail, max_scroll, left_row, row_clip, keyboard_rect, tools_size, tool_rect, link_rect, link_count, shutdown_main_rect, shutdown_arrow_rect, confirm_rects, power_menu_rect, power_menu_row, power_menu_rows};
pub(crate) use paint::{paint_start_win7, paint_tools};
#[cfg(test)]
use layout::{rows_bottom, search_rect, shutdown_rect};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_row_is_40_px_and_stacked() {
        let r0 = left_row(0, 0);
        let r1 = left_row(1, 0);
        assert_eq!(r0.top, sc(TOP_MARGIN));
        assert_eq!(r0.bottom - r0.top, sc(ROW_H));
        assert_eq!(r1.top - r0.top, sc(ROW_H));
        assert_eq!(left_row(0, 40).top, r0.top - sc(40));
    }

    #[test]
    fn search_box_sits_above_the_footer_at_every_height() {
        for h in [WIN7_MAX_H, 480, 420, WIN7_MIN_H] {
            let sr = search_rect(h);
            assert_eq!(sr.bottom, sc(h - FOOTER_H - FOOTER_PAD));
            assert_eq!(sr.bottom - sr.top, sc(SEARCH_H));
            assert_eq!(sr.left, sc(MARGIN));
            assert_eq!(sr.right, sc(MARGIN + LEFT_W));
            assert!(sr.bottom <= sc(h), "search box stays inside a {h} px panel");
            let kb = keyboard_rect(h);
            assert_eq!(kb.right, sr.right);
            assert_eq!(kb.left, sr.right - sc(KEYBOARD_W));
        }
    }

    #[test]
    fn link_rows_are_stacked_in_the_right_column() {
        let l0 = link_rect(0, WIN7_W);
        let l1 = link_rect(1, WIN7_W);
        assert_eq!(l0.top, sc(LINK_TOP));
        assert_eq!(l1.top - l0.top, sc(LINK_H));
        assert_eq!(l0.left, sc(MARGIN + LEFT_W + GAP));
        assert_eq!(l0.right, sc(WIN7_W - MARGIN));
    }

    #[test]
    fn only_links_that_clear_the_shut_down_button_are_kept() {
        for h in [WIN7_MAX_H, 480, 420, WIN7_MIN_H] {
            let n = link_count(h, 8);
            let sd = shutdown_rect(WIN7_W, h);
            if n > 0 {
                let last = link_rect(n - 1, WIN7_W);
                assert!(last.bottom <= sd.top - sc(8), "link {n} clears the button at {h} px");
            }
            let next = link_rect(n, WIN7_W);
            assert!(n == 8 || next.bottom > sd.top - sc(8));
        }
    }

    #[test]
    fn shutdown_button_is_at_bottom_right_inside_the_panel() {
        for h in [WIN7_MAX_H, 480, 420, WIN7_MIN_H] {
            let sr = shutdown_rect(WIN7_W, h);
            assert_eq!(sr.bottom, sc(h - FOOTER_H - FOOTER_PAD));
            assert_eq!(sr.bottom - sr.top, sc(SHUTDOWN_H));
            assert_eq!(sr.right, sc(WIN7_W - MARGIN));
            assert_eq!(sr.left, sc(MARGIN + LEFT_W + GAP));
            assert!(sr.top >= sc(TOP_MARGIN) && sr.bottom <= sc(h));
            let main = shutdown_main_rect(WIN7_W, h);
            let arrow = shutdown_arrow_rect(WIN7_W, h);
            assert_eq!(main.left, sr.left);
            assert_eq!(main.right, arrow.left);
            assert_eq!(arrow.right, sr.right);
            let (cancel, go) = confirm_rects(WIN7_W, h);
            assert_eq!(cancel.left, sr.left);
            assert_eq!(go.right, sr.right);
            assert!(cancel.right < go.left && cancel.bottom == sr.bottom && go.top == sr.top);
        }
    }

    #[test]
    fn rows_clip_to_the_list_area_and_scroll_to_the_last_row() {
        let h = 420;
        assert!(row_clip(left_row(0, 40), h).is_none());
        let partial = row_clip(left_row(0, 30), h).expect("half-visible row");
        assert_eq!(partial.top, sc(TOP_MARGIN));
        assert_eq!(partial.bottom, sc(TOP_MARGIN - 30 + ROW_H));
        let rows = 30;
        let max_y = max_scroll(h, rows);
        assert!(max_y > 0);
        assert_eq!(left_row(rows - 1, max_y).bottom, sc(rows_bottom(h)));
        assert_eq!(max_scroll(h, 2), 0);
    }

    #[test]
    fn power_menu_opens_inside_the_panel_above_the_button() {
        for h in [WIN7_MAX_H, 480, 420, WIN7_MIN_H] {
            for n in [4usize, 5] {
                let menu = power_menu_rect(WIN7_W, h, n);
                let sd = shutdown_rect(WIN7_W, h);
                assert!(menu.left >= 0 && menu.top >= 0 && menu.right <= sc(WIN7_W) && menu.bottom <= sc(h));
                assert_eq!(menu.right, sd.right);
                assert!(menu.bottom <= sd.top - sc(6));
                let last = power_menu_row(menu, n - 1);
                assert!(last.bottom <= menu.bottom && last.left >= menu.left && last.right <= menu.right);
                assert_eq!(power_menu_row(menu, 0).top, menu.top + sc(POWER_MENU_PAD));
                assert_eq!(power_menu_rows(WIN7_W, h, n), n, "all power entries fit at {h} px");
            }
        }
    }

    #[test]
    fn a_tiny_panel_cuts_the_power_menu_to_fit() {
        let h = 200;
        let n = power_menu_rows(WIN7_W, h, 5);
        assert!((1..5).contains(&n));
        let menu = power_menu_rect(WIN7_W, h, n);
        assert!(menu.top >= sc(TOP_MARGIN) && menu.bottom <= shutdown_rect(WIN7_W, h).top - sc(6));
    }

    #[test]
    fn tools_dropdown_is_a_single_row_of_cells() {
        let r0 = tool_rect(0);
        let r1 = tool_rect(1);
        assert_eq!(r1.left, r0.right);
        assert_eq!(r1.top, r0.top);
        assert_eq!(r1.bottom, r0.bottom);
        let (w, h) = tools_size();
        assert_eq!(w, TOOL_PAD * 2 + crate::tools_keys().len().max(1) as i32 * TOOL_W);
        assert_eq!(h, TOOLS_H);
    }
}
