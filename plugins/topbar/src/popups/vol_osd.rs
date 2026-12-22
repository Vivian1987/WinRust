//! Tooltip fonts and volume OSD pill layout and painting.

use crate::*;
use super::*;

pub(crate) unsafe fn tip_font() -> HFONT {
    hint_font(sc(12))
}

pub(super) unsafe fn hint_font(height: i32) -> HFONT {
    CreateFontW(-height, 0, 0, 0, if mac() { 500 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr())
}

pub(crate) fn request_vol_osd() {
    VOL_OSD_PENDING.store(true, Relaxed);
}

/// Speaker glyph for the volume OSD pill.
pub(crate) fn vol_osd_glyph(vol: i32, muted: bool) -> &'static str {
    if muted || vol <= 0 {
        "\u{E74F}"
    } else if vol < 34 {
        "\u{E993}"
    } else if vol < 67 {
        "\u{E994}"
    } else {
        "\u{E995}"
    }
}

/// Filled track width in pixels: 0 when muted or at 0%, otherwise at least a full rounded cap (`track_h`).
pub(crate) fn vol_osd_fill_width(track_w: i32, track_h: i32, vol: i32, muted: bool) -> i32 {
    if muted || vol <= 0 || track_w <= 0 {
        return 0;
    }
    let frac = vol.clamp(0, 100) as f32 / 100.0;
    let raw = (track_w as f32 * frac).round() as i32;
    let min_cap = track_h.max(1).min(track_w);
    raw.clamp(min_cap, track_w)
}

/// Bottom-center `(x, y)` for the volume OSD pill: `gap` above a visible bottom bar, or `bottom_margin` above the screen edge.
#[allow(clippy::too_many_arguments)]
pub(crate) fn vol_osd_pos(
    screen_w: i32,
    screen_h: i32,
    osd_w: i32,
    osd_h: i32,
    at_bottom_bar: bool,
    bar_visible: bool,
    bar_top_y: i32,
    gap: i32,
    bottom_margin: i32,
) -> (i32, i32) {
    let x = ((screen_w - osd_w) / 2).max(0);
    let max_y = (screen_h - osd_h - gap).max(0);
    let y = if at_bottom_bar && bar_visible {
        (bar_top_y - osd_h - gap).clamp(gap.min(max_y), max_y)
    } else {
        (screen_h - osd_h - bottom_margin).max(0)
    };
    (x, y)
}

unsafe fn paint_vol_osd_content(dc: HDC, w: i32, h: i32) {
    let (vol, muted) = VOL.get();
    let vol = vol.max(0);
    let f_glyph = CreateFontW(
        -sc(18), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0,
        wide(winrust_common::style::icon_face()).as_ptr(),
    );
    let of = SelectObject(dc, f_glyph);
    SetBkMode(dc, TRANSPARENT as i32);
    let icon_rc = RECT { left: sc(14), top: 0, right: sc(42), bottom: h };
    text(dc, vol_osd_glyph(vol, muted), icon_rc, if muted { pal().dim } else { pal().text }, DT_CENTER);
    SelectObject(dc, of);
    DeleteObject(f_glyph);

    let (left, right, mid) = (sc(52), w - sc(22), h / 2);
    let th = sc(2).max(1);
    let track_h = 2 * th;
    let track_rc = RECT { left, top: mid - th, right, bottom: mid + th };
    let track_bg = mix(pal().bg, pal().text, if style().light() { 0.20 } else { 0.22 });
    fill(dc, track_rc, track_bg, track_h);

    let fw = vol_osd_fill_width(right - left, track_h, vol, muted);
    if fw > 0 {
        fill(dc, RECT { right: left + fw, ..track_rc }, pal().accent, track_h);
    }
}

pub(super) unsafe fn paint_vol_osd(hwnd: HWND, wdc: HDC, r: RECT) {
    if r.right <= 0 || r.bottom <= 0 {
        return;
    }
    if mac() {
        let (bmp, bits) = mac::dib(wdc, r.right, r.bottom);
        let dc = CreateCompatibleDC(wdc);
        if dc.is_null() || bmp.is_null() || bits.is_null() {
            if !bmp.is_null() { DeleteObject(bmp); }
            if !dc.is_null() { DeleteDC(dc); }
            return;
        }
        let old = SelectObject(dc, bmp);
        let _frame = liquid::frame(dc, bits, r.right, r.bottom);
        liquid::base(hwnd, bits, r.right, r.bottom, sc(16), liquid::Mat::Panel, false);
        paint_vol_osd_content(dc, r.right, r.bottom);
        drop(_frame);
        liquid::present(hwnd, dc, bits, r.right, r.bottom);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        return;
    }
    let bmp = CreateCompatibleBitmap(wdc, r.right, r.bottom);
    let dc = CreateCompatibleDC(wdc);
    if dc.is_null() || bmp.is_null() {
        if !bmp.is_null() { DeleteObject(bmp); }
        if !dc.is_null() { DeleteDC(dc); }
        return;
    }
    let old = SelectObject(dc, bmp);
    let border = if style().light() { mix(pal().bg, pal().dim, 0.28) } else { mix(pal().bg, pal().text, 0.14) };
    let rad = rr(16);
    fill(dc, r, border, rad);
    fill(dc, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, pal().bg, (rad - 2).max(0));
    paint_vol_osd_content(dc, r.right, r.bottom);
    BitBlt(wdc, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
}

