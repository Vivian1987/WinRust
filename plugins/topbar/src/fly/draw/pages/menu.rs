#![allow(unsafe_op_in_unsafe_fn)]

use super::*;

pub(in crate::fly::draw) unsafe fn paint_menu(dc: HDC, k: Kind, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT) {
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        // header: the app's icon on an accent-tinted tile, its name, and what is open
        MHEAD.with_borrow(|hd| {
            if let Some((ic, glyph, title, sub)) = hd.as_ref().filter(|_| crate::mac()) {
                if MHEAD_ACT.with_borrow(|a| a.is_some()) {
                    g(Act::MenuHead, menu_head_rect(w), pal().bg, pal().hover, sc(8));
                }
                // the app's icon on the glass, its name and what is open; a hairline under them
                if !ic.is_null() {
                    crate::mac::draw_icon(dc, *ic, sc(14) as f32, sc(9) as f32, sc(32) as f32, 0.0);
                } else {
                    SelectObject(dc, f_glyph);
                    text(dc, glyph, r(14, 9, 46, 41), pal().accent, DT_CENTER);
                }
                SelectObject(dc, f_semi);
                text(dc, title, r(56, 8, w - 14, 27), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, sub, r(56, 26, w - 14, 43), pal().dim, DT_LEFT);
                fill(dc, r(12, mhead_h() + 4, w - 12, mhead_h() + 5), crate::mac::hair(), 0);
            } else if let Some((ic, glyph, title, sub)) = hd {
                if MHEAD_ACT.with_borrow(|a| a.is_some()) {
                    g(Act::MenuHead, menu_head_rect(w), pal().bg, pal().hover, sc(8));
                }
                let tile = r(14, 12, 48, 46);
                fill(dc, tile, mix(pal().bg, pal().accent, 0.16), sc(10));
                if !ic.is_null() {
                    DrawIconEx(dc, tile.left + sc(5), tile.top + sc(5), *ic, sc(24), sc(24), 0, null_mut(), DI_NORMAL);
                } else {
                    SelectObject(dc, f_glyph); // no app icon (Style, Language): the menu's own symbol
                    text(dc, glyph, tile, pal().accent, DT_CENTER);
                }
                SelectObject(dc, f_title);
                text(dc, title, r(60, 10, w - 14, 32), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, sub, r(60, 30, w - 14, 48), pal().dim, DT_LEFT);
                fill(dc, r(12, mhead_h() + 4, w - 12, mhead_h() + 5), pal().line, 0);
            }
        });
        let rs = rects(k);
        if crate::mac() {
            mac_menu_rows(dc, &rs, &hot, [f_txt, f_small, f_gs]);
        } else {
            menu_heads(dc, f_small, pal().line);
        }
        MITEMS.with_borrow(|items| {
            for (rc, a) in rs.iter().filter(|_| !crate::mac()) {
                let Act::Menu(i) = *a else { continue };
                let it = &items[i as usize];
                if it.sep {
                    fill(dc, RECT { left: rc.left + sc(6), top: rc.top - sc(5), right: rc.right - sc(6), bottom: rc.top - sc(5) + 1 }, pal().line, 0);
                }
                let col = if it.danger { BAD } else { pal().text };
                // the row stays lit while the pointer is on its ×
                let lit = hot(*a) || hot(Act::MenuClose(i));
                glow(dc, rc.top * 4096 + rc.left + 1_000_000, lit, *rc, pal().bg, if it.danger { mix(pal().bg, BAD, 0.22) } else { pal().hover }, sc(8));
                // plain text rows: a window's own icon is the only picture; the current choice gets an accent dot
                let mut lx = rc.left + sc(14);
                if !it.icon.is_null() {
                    DrawIconEx(dc, lx, (rc.top + rc.bottom) / 2 - sc(8), it.icon, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
                    lx += sc(26);
                }
                let mut rx = rc.right - sc(14);
                if let Some(&(xr, xa)) = rs.iter().find(|(_, b)| *b == Act::MenuClose(i)) {
                    if lit {
                        g(xa, xr, pal().hover, mix(pal().hover, BAD, 0.3), sc(6));
                        SelectObject(dc, f_gs);
                        text(dc, "\u{E711}", xr, if hot(xa) { BAD } else { pal().dim }, DT_CENTER);
                    }
                    rx = xr.left - sc(6);
                }
                if it.on {
                    let (cy, d) = ((rc.top + rc.bottom) / 2, sc(4));
                    fill(dc, RECT { left: rx - 2 * d, top: cy - d, right: rx, bottom: cy + d }, pal().accent, 2 * d);
                    rx -= sc(18);
                }
                SelectObject(dc, f_small);
                if !it.hint.is_empty() {
                    text(dc, &it.hint, RECT { left: lx, right: rx, ..*rc }, mix(pal().dim, pal().bg, 0.25), DT_RIGHT);
                }
                SelectObject(dc, f_txt);
                text(dc, &it.label, RECT { left: lx, right: rx - match it.hint.chars().count() { 0 => 0, 1..=2 => sc(20), _ => sc(96) }, ..*rc }, if it.on { pal().accent } else { col }, DT_LEFT);
            }
        });
}
