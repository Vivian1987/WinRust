//! topbar: window cards with live DWM previews: the Alt+Tab grid and the previews above an app button (#92).
//! (split out of main.rs; shares its items through `super::*`)
use super::*;
use std::{collections::HashSet, sync::{OnceLock, mpsc}};
use windows_sys::Win32::{
    Foundation::SIZE,
    Graphics::Dwm::{DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties},
};

/// Card size and spacing before scaling (sc()).
pub(crate) const CARD_W: i32 = 220;
pub(crate) const CARD_H: i32 = 160;
pub(crate) const GAP: i32 = 10;
const TITLE: i32 = 28;
const MEDIA_H: i32 = 34; // bottom transport strip for media-playing apps (#572)
/// The close box glyph: U+E711 (ChromeClose) from the icon font, see `close_glyph`.
const CLOSE_GLYPH: &str = "\u{E711}";
const PV_MEDIA_REFRESH: u32 = WM_APP + 52; // background SMTC read finished while preview is open
pub(crate) const CARD_ICON_READY: u32 = WM_APP + 53; // the icon worker finished one (sent to either popup)
const EXE_CARD_CAP: usize = 128; // more programs than anyone has open; past that they are loaded again

/// `n` cards of `cw` x `ch` in rows that fit `aw` x `ah`: the rows are balanced, a short last row is centered, and the
/// cards shrink (down to a third) when there are too many. Returns the card rects from (0,0) and the total width / height.
pub(crate) fn grid(n: usize, aw: i32, ah: i32, cw: i32, ch: i32, gap: i32) -> (Vec<RECT>, i32, i32) {
    if n == 0 {
        return (vec![], 0, 0);
    }
    let mut s = 1.0f32;
    let (w, h, rows, cols) = loop {
        let (w, h) = ((cw as f32 * s) as i32, (ch as f32 * s) as i32);
        let fit = ((aw + gap) / (w + gap)).max(1) as usize;
        let rows = n.div_ceil(fit);
        if rows as i32 * (h + gap) - gap <= ah || s < 0.35 {
            break (w, h, rows, n.div_ceil(rows));
        }
        s *= 0.9;
    };
    let (tw, th) = (cols as i32 * (w + gap) - gap, rows as i32 * (h + gap) - gap);
    let mut out = Vec::with_capacity(n);
    for r in 0..rows {
        let count = cols.min(n - r * cols);
        let x0 = (tw - (count as i32 * (w + gap) - gap)) / 2;
        for c in 0..count {
            let (x, y) = (x0 + c as i32 * (w + gap), r as i32 * (h + gap));
            out.push(RECT { left: x, top: y, right: x + w, bottom: y + h });
        }
    }
    (out, tw, th)
}

/// The little × in a card's top right corner.
pub(crate) fn close_rect(r: &RECT) -> RECT {
    let s = sc(TITLE) - sc(8);
    RECT { left: r.right - s - sc(4), top: r.top + sc(4), right: r.right - sc(4), bottom: r.top + sc(4) + s }
}

/// The × of a card's close box. It is drawn from the icon font (Segoe Fluent Icons / MDL2), like every other close
/// button in the bar: the UI font does not carry the glyph on every system and then shows a hollow box (#1314).
/// The caller's font is restored before returning.
unsafe fn close_glyph(mem: HDC, x: RECT, color: u32) {
    let f = CreateFontW(-sc(12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
    let old = SelectObject(mem, f);
    text(mem, CLOSE_GLYPH, x, color, DT_CENTER);
    SelectObject(mem, old);
    DeleteObject(f);
}

/// The pointer is on the close box of card `c`.
unsafe fn close_hot(host: HWND, c: &RECT) -> bool {
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    windows_sys::Win32::Graphics::Gdi::ScreenToClient(host, &mut pt);
    let x = close_rect(c);
    pt.x >= x.left && pt.x < x.right && pt.y >= x.top && pt.y < x.bottom
}

/// Where the preview goes inside a card: under the title row (and above the media strip when present).
fn preview_area_with(r: &RECT, media: bool) -> RECT {
    let bottom_pad = sc(8) + if media { sc(MEDIA_H) } else { 0 };
    RECT { left: r.left + sc(8), top: r.top + sc(TITLE), right: r.right - sc(8), bottom: r.bottom - bottom_pad }
}

/// Previous / Play-Pause / Next button rects in the bottom `MEDIA_H` strip of card `r`.
fn media_rects(r: &RECT) -> [RECT; 3] {
    let mh = sc(MEDIA_H);
    let cy = r.bottom - mh / 2;
    let cx = (r.left + r.right) / 2;
    let bh = sc(24);
    let bw = sc(30);
    let mid_w = sc(34);
    let step = sc(40);
    let mk = |x: i32, w: i32| RECT { left: x - w / 2, top: cy - bh / 2, right: x - w / 2 + w, bottom: cy - bh / 2 + bh };
    [mk(cx - step, bw), mk(cx, mid_w), mk(cx + step, bw)]
}

fn media_hit(r: &RECT, x: i32, y: i32) -> Option<u8> {
    media_rects(r).iter().position(|b| x >= b.left && x < b.right && y >= b.top && y < b.bottom).map(|i| i as u8)
}

pub(crate) fn card_at(rects: &[RECT], x: i32, y: i32) -> Option<usize> {
    rects.iter().position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}
mod cards;
mod icons;
mod preview_draw;
mod preview_state;
mod preview_wnd;

pub(crate) use cards::paint;
pub(crate) use icons::{Thumbnail, register, take_exe_icons, unregister};
pub(crate) use preview_state::{PVWND, mouse_down};
pub(crate) use preview_wnd::{hide_preview, preview_of, pv_proc, show_preview, show_preview_pinned};

#[cfg(test)]
#[path = "thumbs_tests.rs"]
mod tests;
