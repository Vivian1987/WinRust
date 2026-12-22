//! Hover preview DWM thumbnail management and card/snap-group painting.

use super::*;
use super::icons::{CardIcon, Thumbnail, fit_thumbnail, load_card_icon, resolve_icon};
use super::preview_state::{PreviewCard, PvState, group_canvas, group_pane_rect, group_title};

pub(super) unsafe fn release_pv(state: &mut PvState) {
    for group in state.icons.drain(..) {
        for c in group {
            if !c.own.is_null() {
                DestroyIcon(c.own);
            }
        }
    }
    for group in state.thumbs.drain(..) {
        for thumb in group.into_iter().flatten() {
            DwmUnregisterThumbnail(thumb.id);
        }
    }
}

pub(super) unsafe fn register_one_thumb(host: HWND, w: HWND, area: RECT) -> Option<Thumbnail> {
    let mut affinity = WDA_NONE;
    if GetWindowDisplayAffinity(w, &mut affinity) != 0 && affinity != WDA_NONE {
        return None;
    }
    let mut id = 0isize;
    if DwmRegisterThumbnail(host, w, &mut id) != 0 {
        return None;
    }
    let mut src = SIZE { cx: 0, cy: 0 };
    let destination = (DwmQueryThumbnailSourceSize(id, &mut src) >= 0).then(|| fit_thumbnail(area, src)).flatten();
    let Some(destination) = destination else {
        DwmUnregisterThumbnail(id);
        return None;
    };
    let p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: destination,
        rcSource: zeroed(),
        opacity: 255,
        fVisible: 1,
        fSourceClientAreaOnly: 0,
    };
    if DwmUpdateThumbnailProperties(id, &p) < 0 {
        DwmUnregisterThumbnail(id);
        None
    } else {
        Some(Thumbnail { id, destination })
    }
}

pub(super) unsafe fn register_pv_cards(host: HWND, cards: &[PreviewCard], rects: &[RECT], media: &[bool]) -> (Vec<Vec<Option<Thumbnail>>>, Vec<Vec<CardIcon>>) {
    let mut thumbs = Vec::with_capacity(cards.len());
    let mut icons = Vec::with_capacity(cards.len());
    for (k, (card, r)) in cards.iter().zip(rects).enumerate() {
        match card {
            PreviewCard::Window(w) => {
                icons.push(vec![load_card_icon(host, *w)]);
                thumbs.push(vec![register_one_thumb(host, *w, preview_area_with(r, media.get(k).copied().unwrap_or(false)))]);
            }
            PreviewCard::Group { members, work, .. } => {
                let mut m_icons = Vec::with_capacity(members.len());
                let mut m_thumbs = Vec::with_capacity(members.len());
                let canvas = group_canvas(r, *work);
                let gap = sc(1).max(1);
                for &(mw, mr) in members {
                    m_icons.push(load_card_icon(host, mw));
                    let thumb = canvas
                        .and_then(|cv| group_pane_rect(cv, *work, mr, gap))
                        .and_then(|slot| register_one_thumb(host, mw, slot));
                    m_thumbs.push(thumb);
                }
                icons.push(m_icons);
                thumbs.push(m_thumbs);
            }
        }
    }
    (thumbs, icons)
}

pub(super) unsafe fn draw_snap_icon(dc: HDC, x: i32, y: i32, size: i32, work: RECT, members: &[(HWND, RECT)], col: u32) {
    let canvas = RECT { left: x, top: y, right: x + size, bottom: y + size };
    for &(_, mr) in members {
        if let Some(p) = group_pane_rect(canvas, work, mr, sc(1).max(1)) {
            fill(dc, p, col, sc(1));
        }
    }
}

pub(super) unsafe fn paint_pv(host: HWND, p: &PvState) {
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
    if let Some(sy) = p.sep_y {
        let sep = RECT { left: sc(GAP) + sc(6), top: sy, right: r.right - sc(GAP) - sc(6), bottom: sy + 1 };
        fill(mem, sep, pal().line, 0);
        frame.opaque(sep, 0);
    }
    for (k, (card, c)) in p.cards.iter().zip(&p.rects).enumerate() {
        let on = p.sel == Some(k);
        let inner = RECT { left: c.left + sc(2), top: c.top + sc(2), right: c.right - sc(2), bottom: c.bottom - sc(2) };
        if on {
            fill(mem, *c, pal().accent, sc(12));
        } else {
            frame.opaque(inner, sc(10));
        }
        fill(mem, inner, if on { pal().active } else { pal().hover }, sc(10));
        let t = sc(TITLE);
        let x = close_rect(c);
        match card {
            PreviewCard::Window(w) => {
                let ic = p.icons.get(k).and_then(|v| v.first()).map_or(null_mut(), resolve_icon);
                let ic = if ic.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { ic };
                DrawIconEx(mem, c.left + sc(8), c.top + (t - sc(16)) / 2, ic, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
                text(mem, &win_title(*w), RECT { left: c.left + sc(30), top: c.top, right: x.left - sc(4), bottom: c.top + t }, pal().text, 0);
                if on {
                    let hot = close_hot(host, c);
                    if hot {
                        fill(mem, x, 0x001C_2BC4, sc(4));
                        frame.opaque(x, sc(4));
                    }
                    close_glyph(mem, x, if hot { 0x00FF_FFFF } else { pal().text });
                }
                let a = p.thumbs.get(k).and_then(|v| v.first()).and_then(Option::as_ref).map_or_else(|| preview_area_with(c, p.media.get(k).copied().unwrap_or(false)), |thumb| thumb.destination);
                let s = sc(48).min(a.right - a.left).min(a.bottom - a.top);
                if s > 0 {
                    DrawIconEx(mem, (a.left + a.right - s) / 2, (a.top + a.bottom - s) / 2, ic, s, s, 0, null_mut(), DI_NORMAL);
                }
                if p.media.get(k).copied().unwrap_or(false) {
                    let playing = crate::quick::MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
                    let sep_y = c.bottom - sc(MEDIA_H);
                    fill(mem, RECT { left: c.left + sc(8), top: sep_y, right: c.right - sc(8), bottom: sep_y + 1 }, pal().line, 0);
                    let fg = CreateFontW(-sc(13), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(winrust_common::style::icon_face()).as_ptr());
                    SelectObject(mem, fg);
                    for (j, br) in media_rects(c).into_iter().enumerate() {
                        let hot_btn = p.media_hot == Some((k, j as u8));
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
            PreviewCard::Group { members, work, .. } => {
                let icon_sz = sc(14).max(10);
                draw_snap_icon(mem, c.left + sc(8), c.top + (t - icon_sz) / 2, icon_sz, *work, members, if on { pal().accent } else { pal().dim });
                let title = group_title(members);
                text(mem, &title, RECT { left: c.left + sc(30), top: c.top, right: x.left - sc(4), bottom: c.top + t }, pal().text, 0);
                if on {
                    let hot = close_hot(host, c);
                    if hot {
                        fill(mem, x, 0x001C_2BC4, sc(4));
                        frame.opaque(x, sc(4));
                    }
                    close_glyph(mem, x, if hot { 0x00FF_FFFF } else { pal().text });
                }
                if let Some(canvas) = group_canvas(c, *work) {
                    let recess = mix(pal().bg, pal().line, 0.35);
                    fill(mem, canvas, recess, sc(6));
                    let gap = sc(1).max(1);
                    let pane_bg = mix(pal().hover, pal().bg, 0.35);
                    for (mi, &(_, mr)) in members.iter().enumerate() {
                        let Some(slot) = group_pane_rect(canvas, *work, mr, gap) else { continue };
                        fill(mem, slot, pal().line, sc(3));
                        let inner_slot = RECT { left: slot.left + 1, top: slot.top + 1, right: (slot.right - 1).max(slot.left + 1), bottom: (slot.bottom - 1).max(slot.top + 1) };
                        fill(mem, inner_slot, pane_bg, sc(2));
                        let ic = p.icons.get(k).and_then(|v| v.get(mi)).map_or(null_mut(), resolve_icon);
                        let ic = if ic.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { ic };
                        let a = p.thumbs.get(k).and_then(|v| v.get(mi)).and_then(Option::as_ref).map_or(slot, |thumb| thumb.destination);
                        let s = sc(28).min(a.right - a.left).min(a.bottom - a.top);
                        if s > 0 {
                            DrawIconEx(mem, (a.left + a.right - s) / 2, (a.top + a.bottom - s) / 2, ic, s, s, 0, null_mut(), DI_NORMAL);
                        }
                    }
                }
            }
        }
    }
    SelectObject(mem, of);
    DeleteObject(f);
    frame.present(dc);
    EndPaint(host, &ps);
}

