#![allow(unsafe_op_in_unsafe_fn)]

use super::*;

pub(in crate::fly::draw) unsafe fn cached_icon(wpath: &[u16], px: i32) -> HICON {
    ICONS.with_borrow_mut(|m| {
        if let Some(&ic) = m.get(wpath) {
            if ic.is_null() && ICON_RETRY.with_borrow_mut(|r| r.insert(wpath.to_vec())) {
                enqueue_icon(wpath.to_vec(), px);
            }
            ic
        } else {
            m.insert(wpath.to_vec(), null_mut());
            enqueue_icon(wpath.to_vec(), px);
            null_mut()
        }
    })
}

pub(super) fn lerp_rect(a: RECT, b: RECT, t: f32) -> RECT {
    let lerp = |u: i32, v: i32| u + ((v - u) as f32 * t).round() as i32;
    RECT { left: lerp(a.left, b.left), top: lerp(a.top, b.top), right: lerp(a.right, b.right), bottom: lerp(a.bottom, b.bottom) }
}

pub(super) fn tile_inset(rc: RECT) -> RECT {
    RECT { left: rc.left + sc(4), top: rc.top + sc(3), right: rc.right - sc(4), bottom: rc.bottom - sc(3) }
}

pub(super) fn subtle_hover() -> u32 {
    if style().light() { mix(pal().bg, pal().dim, 0.09) } else { mix(pal().bg, pal().text, 0.06) }
}

pub(super) fn accent_argb(alpha: u32) -> u32 {
    let ac = pal().accent;
    let rgb = (ac & 255) << 16 | (ac & 0xFF00) | (ac >> 16 & 255);
    (alpha << 24) | rgb
}

pub(super) unsafe fn draw_stack_on_outline(dc: HDC, target_rc: RECT) {
    fill_outline_alpha(dc, inset(target_rc, sc(4)), accent_argb(0x26), accent_argb(0xCC), sc(2).max(1) as f32, sc(8));
}

pub(super) unsafe fn draw_pin_tile(dc: HDC, rc: RECT, item: &crate::start_pins::StartItem, apps: &[AppEntry], card: u32, f_small: HFONT, f_txt: HFONT, px: i32) {
    match item {
        crate::start_pins::StartItem::App(path) => {
            let wpath = wide(path);
            let ic = cached_icon(&wpath, px);
            if !ic.is_null() {
                crate::mac::draw_icon(dc, ic, ((rc.left + rc.right - px) / 2) as f32, (rc.top + sc(12)) as f32, px as f32, 0.0);
            }
            SelectObject(dc, f_small);
            text(dc, &app_name_for_path(apps, path), RECT { left: rc.left + sc(6), top: rc.top + sc(16) + px, right: rc.right - sc(6), bottom: rc.bottom - sc(6) }, pal().text, DT_CENTER);
            SelectObject(dc, f_txt);
        }
        crate::start_pins::StartItem::Group { name, apps: members } => {
            let box_sz = (px + sc(8)).clamp(sc(36), sc(46));
            let bx = (rc.left + rc.right - box_sz) / 2;
            let by = rc.top + sc(8);
            let box_rc = RECT { left: bx, top: by, right: bx + box_sz, bottom: by + box_sz };
            surface(dc, box_rc, mix(card, pal().text, 0.04), sc(10));
            let pad = sc(4);
            let gap = sc(2).max(1);
            let mini = ((box_sz - pad * 2 - gap) / 2).max(sc(10));
            for (m, mpath) in members.iter().take(4).enumerate() {
                let wpath = wide(mpath);
                let ic = cached_icon(&wpath, px);
                if !ic.is_null() {
                    let (mc, mr) = ((m % 2) as i32, (m / 2) as i32);
                    let mx = box_rc.left + pad + mc * (mini + gap);
                    let my = box_rc.top + pad + mr * (mini + gap);
                    crate::mac::draw_icon(dc, ic, mx as f32, my as f32, mini as f32, 0.0);
                }
            }
            SelectObject(dc, f_small);
            text(dc, name, RECT { left: rc.left + sc(6), top: box_rc.bottom + sc(4), right: rc.right - sc(6), bottom: rc.bottom - sc(6) }, pal().text, DT_CENTER);
            SelectObject(dc, f_txt);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn draw_drag_ghost(dc: HDC, d: PinDrag, pin_items: &[crate::start_pins::StartItem], apps: &[AppEntry], card: u32, f_small: HFONT, f_txt: HFONT, px: i32) {
    let dragged_item = match d.src {
        PinDragSrc::Top(idx) => pin_items.get(idx).cloned(),
        PinDragSrc::Member { group, member } => pin_items.get(group).and_then(|it| match it {
            crate::start_pins::StartItem::Group { apps, .. } => apps.get(member).map(|p| crate::start_pins::StartItem::App(p.clone())),
            _ => None,
        }),
    };
    let Some(item) = dragged_item else { return };
    // Read live cursor position at paint time so the held icon tracks the pointer without queue lag.
    let mut cur = POINT { x: d.cur.0, y: d.cur.1 };
    if GetCursorPos(&mut cur) == 0 || ScreenToClient(FH.get(), &mut cur) == 0 {
        cur = POINT { x: d.cur.0, y: d.cur.1 };
    }
    let (gw, gh) = (sc(86), sc(PIN_H));
    let ghost = RECT { left: cur.x - gw / 2, top: cur.y - gh / 2, right: cur.x + gw / 2, bottom: cur.y + gh / 2 };
    fill_alpha(dc, RECT { left: ghost.left - sc(2), top: ghost.top + sc(4), right: ghost.right + sc(2), bottom: ghost.bottom + sc(8) }, 0x5500_0000, sc(12));
    surface(dc, ghost, mix(card, pal().accent, 0.14), sc(10));
    draw_pin_tile(dc, ghost, &item, apps, card, f_small, f_txt, px);
}

pub(super) unsafe fn draw_start_footer(dc: HDC, w: i32, h: i32, f_glyph: HFONT, f_small: HFONT, over: Option<Act>) {
    let n = power_order().len() as i32;
    for (rc, a) in power_rects(w, h) {
        let key = rc.top * 4096 + rc.left + 1_000_000;
        match a {
            Act::Power(p) => {
                glow(dc, key, over == Some(a), rc, pal().bg, pal().hover, sc(8));
                SelectObject(dc, f_glyph);
                text(dc, power_face(p).0, rc, pal().text, DT_CENTER);
            }
            // the question after a power button: the red button does it (red even at rest), the other leaves it
            Act::PowerGo(p) => {
                let rest = mix(pal().bg, BAD, 0.45);
                fill(dc, rc, rest, sc(8));
                glow(dc, key, over == Some(a), rc, rest, BAD, sc(8));
                SelectObject(dc, f_small);
                text(dc, crate::power_verb(p), rc, pal().text, DT_CENTER);
            }
            Act::PowerNo => {
                let rest = mix(pal().bg, pal().hover, 0.6);
                fill(dc, rc, rest, sc(8));
                glow(dc, key, over == Some(a), rc, rest, pal().hover, sc(8));
                SelectObject(dc, f_small);
                text(dc, crate::power_cancel(), rc, pal().text, DT_CENTER);
            }
            _ => {}
        }
    }
    SelectObject(dc, f_small);
    let note = NOTE.with_borrow(|n| n.clone());
    let hint = if let Some(Act::Power(p)) = over {
        match p {
            0 => t!("Блокировка", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁屏", es: "Bloquear", de: "Sperren", fr: "Verrouiller", tr: "Kilitle", tw: "鎖定", uk: "Блокування"),
            1 => t!("Сон", "Sleep", ja: "スリープ", pt: "Suspender", zh: "睡眠", es: "Suspender", de: "Energie sparen", fr: "Veille", tr: "Uyku", tw: "睡眠", uk: "Сон"),
            2 => t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启", es: "Reiniciar", de: "Neu starten", fr: "Redémarrer", tr: "Yeniden başlat", tw: "重新啟動", uk: "Перезавантаження"),
            3 => t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机", es: "Apagar", de: "Herunterfahren", fr: "Arrêter", tr: "Kapat", tw: "關機", uk: "Завершити роботу"),
            _ => t!("Гибернация", "Hibernate", ja: "休止状態", pt: "Hibernar", zh: "休眠", es: "Hibernar", de: "Ruhezustand", fr: "Mettre en veille prolongée", tr: "Hazırda beklet", tw: "休眠", uk: "Гібернація"),
        }.to_string()
    } else {
        match CONFIRM.get() {
            p @ 0..=4 => crate::power_question(p as u8).to_string(),
            _ if !note.is_empty() => note,
            _ => std::env::var("USERNAME").unwrap_or_default(),
        }
    };
    let (room, ink) = if asks_power() { (274, pal().text) } else { (16 + 44 * n + 8, pal().dim) }; // what the buttons take
    text(dc, &hint, r(24, h - 52, w - room, h - 12), ink, DT_LEFT);
}
