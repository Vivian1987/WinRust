//! Screenshot notice bar layout geometry and painting.

use crate::*;
use super::*;
use super::notice::*;

/// The notice bar's geometry: one 60-px line — [‹] [picture] [›] · ● title / time · size · Click to edit ·
/// [Copy] [Edit] [folder] [×] — measured from its texts. Callers keep the bar's font selected on `dc`.
pub(super) struct NoticeGeo {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) thumb: RECT,
    pub(super) title: RECT,
    pub(super) count: RECT,
    pub(super) sub: RECT,
    pub(super) btns: Vec<(RECT, shot::NoticeBtn)>,
    pub(super) track: RECT,
}

pub(super) unsafe fn notice_geo(dc: HDC) -> NoticeGeo {
    let (title, sub, _, sel, n) = shot::notice_data();
    let (pad, gap) = (sc(9), sc(10));
    let (bar_h, thumb_w, thumb_h) = (sc(60), sc(72), sc(44));
    let (btn_h, icon_w, xbtn) = (sc(30), sc(30), sc(26));
    let (ar_w, ar_h) = (sc(20), sc(34));
    let copy_w = sc(14) + sc(5) + text_w(dc, &notice_label(shot::NoticeBtn::Copy)) + sc(20);
    let edit_w = sc(14) + sc(5) + text_w(dc, &notice_label(shot::NoticeBtn::Edit)) + sc(20);
    let video = shot::notice_video(); // a recording: nothing to copy, so no Copy button
    let actions = if video { 0 } else { copy_w + sc(6) } + edit_w + sc(6) + icon_w + sc(6) + xbtn;
    let arrows_w = if n > 1 { ar_w * 2 + sc(10) } else { 0 };
    let fixed = pad + arrows_w + thumb_w + gap + actions + pad;
    // the count ("2/2") rides the title's row after its word; both rows keep their insets (the dot's 14 on
    // the left, the sub's 6 on the right) inside the measure, or DrawText's ellipsis would cut the
    // "Click to edit" the bar is all about — the old measure did and the sub always lost its tail
    let count_w = if n > 1 { text_w(dc, &format!("{}/{}", sel, n)) + sc(6) } else { 0 };
    let info_w = (text_w(dc, &title) + count_w + sc(14)).max(text_w(dc, &sub) + sc(20)).max(sc(60)).min((sc(680) - fixed).max(sc(60)));
    let w = fixed + info_w;
    let h = bar_h;
    let mut x = pad;
    let mut btns = Vec::new();
    if n > 1 {
        btns.push((RECT { left: x, top: (h - ar_h) / 2, right: x + ar_w, bottom: (h + ar_h) / 2 }, shot::NoticeBtn::Prev));
        x += ar_w + sc(5);
    }
    let thumb = RECT { left: x, top: (h - thumb_h) / 2, right: x + thumb_w, bottom: (h + thumb_h) / 2 };
    x += thumb_w;
    if n > 1 {
        x += sc(5);
        btns.push((RECT { left: x, top: (h - ar_h) / 2, right: x + ar_w, bottom: (h + ar_h) / 2 }, shot::NoticeBtn::Next));
        x += ar_w;
    }
    x += gap;
    let dot_x = x + sc(6);
    let count = RECT { left: dot_x + sc(8), top: sc(10), right: x + info_w, bottom: sc(28) };
    let title = RECT { left: dot_x + sc(8), top: sc(10), right: x + info_w - count_w, bottom: sc(28) };
    let sub = RECT { left: dot_x + sc(8), top: sc(32), right: x + info_w - sc(6), bottom: sc(50) };
    let mut rx = w - pad;
    let close = RECT { left: rx - xbtn, top: (h - xbtn) / 2, right: rx, bottom: (h + xbtn) / 2 };
    rx -= xbtn + sc(6);
    let folder = RECT { left: rx - icon_w, top: (h - btn_h) / 2, right: rx, bottom: (h + btn_h) / 2 };
    rx -= icon_w + sc(6);
    let edit = RECT { left: rx - edit_w, top: (h - btn_h) / 2, right: rx, bottom: (h + btn_h) / 2 };
    rx -= edit_w + sc(6);
    if !video {
        let copy = RECT { left: rx - copy_w, top: (h - btn_h) / 2, right: rx, bottom: (h + btn_h) / 2 };
        btns.push((copy, shot::NoticeBtn::Copy));
    }
    btns.push((edit, shot::NoticeBtn::Edit));
    btns.push((folder, shot::NoticeBtn::Folder));
    btns.push((close, shot::NoticeBtn::Close));
    let track = RECT { left: 1, top: h - sc(3), right: w - 1, bottom: h };
    NoticeGeo { w, h, thumb, title, count, sub, btns, track }
}

/// A small pill: the bar's line around a slightly hovered inner, the widget pills' own style. `k`: how far
/// the pointer has pushed the inner toward its hover colour.
unsafe fn notice_pill(dc: HDC, r: RECT, hot: bool) {
    fill(dc, r, pal().line, sc(8));
    fill(dc, RECT { left: r.left + 1, top: r.top + 1, right: r.right - 1, bottom: r.bottom - 1 }, mix(pal().bg, pal().hover, if hot { 0.4 } else { 0.8 }), sc(8));
}

/// The notice's bar (the prototype's horizontal line): the shot in a rounded card, a green dot before the
/// title, the time · size · Click to edit line under it, Copy in the accent, Edit and the folder beside it,
/// × at the end, ‹ › when older shots wait behind, and the fade line along the bottom edge. Every word paints
/// on the glass, so the text mode stays transparent — an opaque background would white whole rows out.
pub(super) unsafe fn paint_notice_bar(dc: HDC, r: RECT) {
    let f = tip_font();
    let of = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as i32);
    let (title, sub, thumb_path, sel, n) = shot::notice_data();
    let geo = notice_geo(dc);
    // an icon-only pill draws its glyph in a square this big, centred: the optical size the labeled buttons'
    // 14-px icons have, so the folder and the × do not loom over the words beside them
    let sq = |rc: RECT, side: i32| RECT { left: (rc.left + rc.right - side) / 2, top: (rc.top + rc.bottom - side) / 2, right: (rc.left + rc.right + side) / 2, bottom: (rc.top + rc.bottom + side) / 2 };
    fill(dc, r, pal().line, sc(14));
    fill(dc, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, pal().bg, sc(14));
    draw_thumb(dc, geo.thumb, &thumb_path);
    // the green dot: the save went well
    let (cx, cy) = (geo.title.left - sc(10), (geo.title.top + geo.title.bottom) / 2);
    fill(dc, RECT { left: cx - sc(3), top: cy - sc(3), right: cx + sc(3), bottom: cy + sc(3) }, rgb(16, 185, 148), sc(6));
    text(dc, &title, geo.title, pal().text, DT_LEFT);
    if n > 1 {
        let lbl = format!("{sel}/{n}");
        let cw = text_w(dc, &lbl);
        let x0 = (geo.count.left + text_w(dc, &title) + sc(6)).min(geo.count.right - cw).max(geo.count.left); // after the title's word
        text(dc, &lbl, RECT { left: x0, top: geo.count.top, right: geo.count.right, bottom: geo.count.bottom }, pal().dim, DT_LEFT);
    }
    text(dc, &sub, geo.sub, pal().dim, DT_LEFT);
    let hot = hot_notice_btn();
    for (rc, b) in &geo.btns {
        match *b {
            shot::NoticeBtn::Prev => {
                notice_pill(dc, *rc, hot == Some(*b));
                notice_icon(dc, NoticeIcon::ChevL, sq(*rc, sc(14)), pal().text);
            }
            shot::NoticeBtn::Next => {
                notice_pill(dc, *rc, hot == Some(*b));
                notice_icon(dc, NoticeIcon::ChevR, sq(*rc, sc(14)), pal().text);
            }
            shot::NoticeBtn::Edit => {
                notice_pill(dc, *rc, hot == Some(*b));
                let lbl = notice_label(*b);
                let x0 = rc.left + (rc.right - rc.left - sc(19) - text_w(dc, &lbl)) / 2; // icon + gap + word, centred
                notice_icon(dc, NoticeIcon::Edit, RECT { left: x0, top: rc.top, right: x0 + sc(14), bottom: rc.bottom }, pal().text);
                text(dc, &lbl, RECT { left: x0 + sc(19), top: rc.top, right: rc.right - sc(6), bottom: rc.bottom }, pal().text, DT_LEFT);
            }
            shot::NoticeBtn::Folder => {
                notice_pill(dc, *rc, hot == Some(*b));
                notice_icon(dc, NoticeIcon::Folder, sq(*rc, sc(15)), pal().text);
            }
            shot::NoticeBtn::Copy => {
                fill(dc, *rc, if hot == Some(*b) { mix(pal().accent, pal().text, 0.25) } else { pal().accent }, sc(8));
                let lbl = notice_label(*b);
                let x0 = rc.left + (rc.right - rc.left - sc(19) - text_w(dc, &lbl)) / 2; // icon + gap + word, centred
                notice_icon(dc, NoticeIcon::Copy, RECT { left: x0, top: rc.top, right: x0 + sc(14), bottom: rc.bottom }, on_accent());
                text(dc, &lbl, RECT { left: x0 + sc(19), top: rc.top, right: rc.right - sc(6), bottom: rc.bottom }, on_accent(), DT_LEFT);
            }
            shot::NoticeBtn::Close => {
                if hot == Some(*b) {
                    fill(dc, *rc, mix(pal().bg, rgb(239, 68, 68), 0.82), sc(8));
                    notice_icon(dc, NoticeIcon::Close, sq(*rc, sc(15)), rgb(252, 129, 129));
                } else {
                    notice_icon(dc, NoticeIcon::Close, sq(*rc, sc(15)), mix(pal().text, pal().bg, 0.35));
                }
            }
        }
    }
    // the fade line along the bottom edge: what is left of this shot's time
    fill(dc, geo.track, pal().hover, 0);
    let tw = ((geo.track.right - geo.track.left) as f32 * shot::notice_remaining()) as i32;
    if tw > 0 {
        fill(dc, RECT { left: 1, top: geo.track.top, right: 1 + tw, bottom: geo.track.bottom }, pal().accent, 0);
    }
    SelectObject(dc, of);
    DeleteObject(f);
}

