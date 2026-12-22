//! Window card painting for Alt+Tab switcher and taskbar hover previews.

use super::*;
use super::icons::{Thumbnail, card_icon};

/// Paints the cards (background, title row with icon and close box, big icon where DWM shows no preview) of `host`.
/// `sel` gets the accent ring; a separately hovered Alt+Tab card also shows its close box.
pub(crate) unsafe fn paint(host: HWND, wins: &[HWND], rects: &[RECT], ids: &[Option<Thumbnail>], sel: Option<usize>, hover: Option<usize>) {
    paint_cards(host, wins, rects, ids, sel, hover, &[], None);
}

/// `media` says which cards belong to the playing media session and carry the transport strip (#572).
unsafe fn paint_cards(host: HWND, wins: &[HWND], rects: &[RECT], ids: &[Option<Thumbnail>], sel: Option<usize>, hover: Option<usize>, media: &[bool], media_hot: Option<(usize, u8)>) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(host, &mut ps);
    let mut r: RECT = zeroed();
    GetClientRect(host, &mut r);
    let Some(frame) = preview_material::Frame::new(host, dc, r, opt(Opt::PreviewGlass) != 0) else {
        EndPaint(host, &ps);
        return;
    };
    let mem = frame.dc();
    fill(mem, r, pal().line, sc(18));
    fill(mem, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, pal().bg, sc(18));
    let f = CreateFontW(-sc(12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
    let of = SelectObject(mem, f);
    SetBkMode(mem, TRANSPARENT as i32);
    for (k, (&w, c)) in wins.iter().zip(rects).enumerate() {
        let on = sel == Some(k);
        let pointed = hover == Some(k);
        let media_here = media.get(k).copied().unwrap_or(false);
        let inner = RECT { left: c.left + sc(2), top: c.top + sc(2), right: c.right - sc(2), bottom: c.bottom - sc(2) };
        if on {
            fill(mem, *c, pal().accent, sc(12));
        } else if pointed {
            fill(mem, *c, mix(pal().hover, pal().text, 0.25), sc(12));
            frame.opaque(*c, sc(12));
        } else {
            frame.opaque(inner, sc(10));
        }
        fill(mem, inner, if on { pal().active } else { pal().hover }, sc(10));
        let ic = card_icon(host, k);
        let ic = if ic.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { ic };
        let t = sc(TITLE);
        DrawIconEx(mem, c.left + sc(8), c.top + (t - sc(16)) / 2, ic, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
        let x = close_rect(c);
        text(mem, &win_title(w), RECT { left: c.left + sc(30), top: c.top, right: x.left - sc(4), bottom: c.top + t }, pal().text, 0);
        if on || pointed {
            // red under the pointer, like every Windows close box (#610)
            let hot = close_hot(host, c);
            if hot {
                fill(mem, x, 0x001C_2BC4, sc(4));
                frame.opaque(x, sc(4));
            }
            close_glyph(mem, x, if hot { 0x00FF_FFFF } else { pal().text });
        }
        // Some windows register a thumbnail without supplying pixels. Paint the large icon anyway,
        // entirely under the destination so a frame, when available, covers it without a second icon showing.
        let a = ids.get(k).and_then(Option::as_ref).map_or_else(|| preview_area_with(c, media_here), |thumb| thumb.destination);
        let s = sc(48).min(a.right - a.left).min(a.bottom - a.top);
        if s > 0 {
            DrawIconEx(mem, (a.left + a.right - s) / 2, (a.top + a.bottom - s) / 2, ic, s, s, 0, null_mut(), DI_NORMAL);
        }
        if media_here {
            let playing = crate::quick::MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
            let sep_y = c.bottom - sc(MEDIA_H);
            fill(mem, RECT { left: c.left + sc(8), top: sep_y, right: c.right - sc(8), bottom: sep_y + 1 }, pal().line, 0);
            let fg = CreateFontW(-sc(13), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
            SelectObject(mem, fg);
            for (j, br) in media_rects(c).into_iter().enumerate() {
                let hot_btn = media_hot == Some((k, j as u8));
                let bg = if hot_btn && j == 1 {
                    Some(pal().accent)
                } else if hot_btn {
                    Some(mix(pal().hover, pal().text, 0.14))
                } else if j == 1 {
                    Some(mix(pal().hover, pal().text, 0.07))
                } else {
                    None
                };
                if let Some(bg) = bg {
                    fill(mem, br, bg, sc(6));
                }
                let glyph = match j { 0 => "\u{E892}", 2 => "\u{E893}", _ if playing => "\u{E769}", _ => "\u{E768}" };
                let ink = if hot_btn && j == 1 { on_accent() } else { pal().text };
                text(mem, glyph, br, ink, DT_CENTER);
            }
            SelectObject(mem, f);
            DeleteObject(fg);
        }
    }
    SelectObject(mem, of);
    DeleteObject(f);
    frame.present(dc);
    EndPaint(host, &ps);
}

