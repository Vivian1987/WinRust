use super::*;
/// Logical y of the bottom of the columns' content (above the footer).
pub(super) fn content_bottom(h: i32) -> i32 { h - FOOTER_H - FOOTER_PAD }

/// Logical y of the bottom of the list area (the search box sits below it).
pub(super) fn rows_bottom(h: i32) -> i32 { content_bottom(h) - if show_start_search() { SEARCH_H + SEARCH_GAP } else { 0 } }

/// Logical height of the list area: the rows the left column shows at once.
pub(crate) fn rows_avail(h: i32) -> i32 { (rows_bottom(h) - TOP_MARGIN).max(0) }

/// Largest scroll offset in logical px for `rows` rows at the panel height `h`.
pub(crate) fn max_scroll(h: i32, rows: usize) -> i32 { (rows as i32 * ROW_H - rows_avail(h)).max(0) }

/// The right column's x (physical px).
fn right_x() -> i32 { sc(MARGIN + LEFT_W + GAP) }

/// The right column's right edge (physical px).
fn right_edge(w: i32) -> i32 { sc(w - MARGIN) }

/// The row rect for the `i`th item in the left column (scrolled by `sy` logical px).
pub(crate) fn left_row(i: usize, sy: i32) -> RECT {
    let top = sc(TOP_MARGIN) + i as i32 * sc(ROW_H) - sc(sy);
    RECT { left: sc(MARGIN), top, right: sc(MARGIN + LEFT_W), bottom: top + sc(ROW_H) }
}

/// The visible part of a row rect inside the list area, or None when the row is scrolled fully out of view.
pub(crate) fn row_clip(rc: RECT, h: i32) -> Option<RECT> {
    let top = rc.top.max(sc(TOP_MARGIN));
    let bottom = rc.bottom.min(sc(rows_bottom(h)));
    (bottom > top).then_some(RECT { top, bottom, ..rc })
}

/// The x of the divider between the columns (physical px).
pub(super) fn divider_x() -> i32 { sc(MARGIN + LEFT_W + GAP / 2) }

/// The search box rect at the bottom of the left column, above the footer.
pub(super) fn search_rect(h: i32) -> RECT {
    let bottom = sc(content_bottom(h));
    RECT { left: sc(MARGIN), top: bottom - sc(SEARCH_H), right: sc(MARGIN + LEFT_W), bottom }
}

/// The on-screen-keyboard glyph button at the right end of the search box.
pub(crate) fn keyboard_rect(h: i32) -> RECT {
    let sr = search_rect(h);
    RECT { left: sr.right - sc(KEYBOARD_W), top: sr.top, right: sr.right, bottom: sr.bottom }
}

/// Size of the Win7 tools dropdown strip (logical px): one cell per enabled tool.
pub(crate) fn tools_size() -> (i32, i32) {
    let n = crate::tools_keys().len().max(1) as i32;
    (TOOL_PAD * 2 + n * TOOL_W, TOOLS_H)
}

/// The rect of tool `i` in the Win7 tools dropdown strip.
pub(crate) fn tool_rect(i: usize) -> RECT {
    let top = sc(TOOL_PAD);
    let left = sc(TOOL_PAD) + i as i32 * sc(TOOL_W);
    RECT { left, top, right: left + sc(TOOL_W), bottom: sc(TOOLS_H - TOOL_PAD) }
}

/// The rect for link `j` in the right column.
pub(crate) fn link_rect(j: usize, w: i32) -> RECT {
    let top = sc(LINK_TOP) + j as i32 * sc(LINK_H);
    RECT { left: right_x(), top, right: right_edge(w), bottom: top + sc(LINK_H) }
}

/// How many links fit in the right column above the shut-down button.
pub(crate) fn link_count(h: i32, total: usize) -> usize {
    let avail = shutdown_rect(WIN7_W, h).top - sc(8) - sc(LINK_TOP);
    ((avail / sc(LINK_H).max(1)).max(0) as usize).min(total)
}

/// The shut-down split button rect at bottom right, above the footer.
pub(super) fn shutdown_rect(w: i32, h: i32) -> RECT {
    let bottom = sc(content_bottom(h));
    RECT { left: right_x(), top: bottom - sc(SHUTDOWN_H), right: right_edge(w), bottom }
}

/// The main part of the shut-down button (asks before it shuts down).
pub(crate) fn shutdown_main_rect(w: i32, h: i32) -> RECT {
    let rc = shutdown_rect(w, h);
    RECT { right: rc.right - sc(SHUTDOWN_ARROW_W), ..rc }
}

/// The arrow part of the shut-down button (opens the power menu).
pub(crate) fn shutdown_arrow_rect(w: i32, h: i32) -> RECT {
    let rc = shutdown_rect(w, h);
    RECT { left: rc.right - sc(SHUTDOWN_ARROW_W), ..rc }
}

/// The two buttons of the power confirmation: (Cancel, action). They take the shut-down button's place.
pub(crate) fn confirm_rects(w: i32, h: i32) -> (RECT, RECT) {
    let rc = shutdown_rect(w, h);
    let mid = (rc.left + rc.right) / 2;
    let gap = sc(2);
    (RECT { left: rc.left, right: mid - gap, ..rc }, RECT { left: mid + gap, right: rc.right, ..rc })
}

/// The power menu popup rect, right-aligned above the shut-down button, for `n` entries.
pub(crate) fn power_menu_rect(w: i32, h: i32, n: usize) -> RECT {
    let right = right_edge(w);
    let bottom = shutdown_rect(w, h).top - sc(6);
    let height = n as i32 * sc(POWER_ROW_H) + 2 * sc(POWER_MENU_PAD);
    RECT { left: right - sc(POWER_MENU_W), top: bottom - height, right, bottom }
}

/// The rect of entry `i` of the power menu.
pub(crate) fn power_menu_row(menu: RECT, i: usize) -> RECT {
    let left = menu.left + sc(POWER_MENU_PAD);
    let right = menu.right - sc(POWER_MENU_PAD);
    let top = menu.top + sc(POWER_MENU_PAD) + i as i32 * sc(POWER_ROW_H);
    RECT { left, top, right, bottom: top + sc(POWER_ROW_H) }
}

/// How many power-menu entries fit above the shut-down button at height h.
pub(crate) fn power_menu_rows(w: i32, h: i32, total: usize) -> usize {
    let avail = shutdown_rect(w, h).top - sc(6) - sc(TOP_MARGIN) - 2 * sc(POWER_MENU_PAD);
    ((avail / sc(POWER_ROW_H).max(1)).max(0) as usize).min(total)
}

/// The footer strip rect at the bottom of the panel.
pub(super) fn footer_rect(w: i32, h: i32) -> RECT {
    RECT { left: sc(MARGIN), top: sc(h - FOOTER_H), right: sc(w - MARGIN), bottom: sc(h - FOOTER_PAD) }
}
