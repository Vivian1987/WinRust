#![allow(unsafe_op_in_unsafe_fn)]

use super::*;

#[allow(clippy::too_many_arguments)]
pub(in crate::fly::draw) unsafe fn paint_cal(dc: HDC, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT, f_label: HFONT, f_tiny: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        let (y, m) = CAL.get();
        SelectObject(dc, f_title);
        // the month is laid out for CAL_W and zoomed by rm()/mz(): larger in the island's month alone
        text(dc, &month_title(y, m), rm(16, 10, CAL_W - 100, 42), pal().text, DT_LEFT);
        if let Some(tw) = lunar_ui() {
            if let Some(lt) = lunar_today(y, m, tw) {
                SelectObject(dc, f_small);
                text(dc, &lt, rm(120, 12, CAL_W - 88, 42), pal().dim, DT_RIGHT);
                SelectObject(dc, f_title);
            }
        }
        SelectObject(dc, f_glyph);
        text(dc, "\u{E70E}", rm(CAL_W - 84, 10, CAL_W - 52, 42), pal().text, DT_CENTER);
        text(dc, "\u{E70D}", rm(CAL_W - 48, 10, CAL_W - 16, 42), pal().text, DT_CENTER);
        SelectObject(dc, f_small);
        for (i, d) in weekday_initials().iter().enumerate() {
            text(dc, d, rm(18 + 42 * i as i32, 54, 60 + 42 * i as i32, 78), pal().dim, DT_CENTER);
        }
        let (first, dim) = cal_grid(y, m);
        let n = crate::rem::now();
        let picked = pick_day();
        let lunar_ui = lunar_ui();
        SelectObject(dc, f_txt);
        for d in 1..=dim {
            let (col, row) = ((first + d - 1) % 7, (first + d - 1) / 7);
            let cell = rm(18 + 42 * col, 84 + 40 * row, 60 + 42 * col, 120 + 40 * row);
            let lunar = lunar_ui.and_then(|tw| lunar_day(y, m, d, tw));
            let has_lunar = lunar.is_some();
            let today = (n.0, n.1, n.2) == (y, m, d);
            let round = sc(mz(18));
            if today {
                fill(dc, cell, pal().accent, round);
            } else if picked == (y, m, d) {
                fill(dc, cell, mix(pal().bg, pal().text, 0.14), round); // the day the reminders below are for
            } else {
                g(Act::CalDay(d), cell, pal().bg, mix(pal().bg, pal().text, 0.07), round);
            }
            if let Some(lab) = lunar {
                // solar day above, lunar day (or month name on its 1st) in small print below
                text(dc, &d.to_string(), rm(18 + 42 * col, 84 + 40 * row, 60 + 42 * col, 102 + 40 * row), if today { pal().bg } else { pal().text }, DT_CENTER);
                SelectObject(dc, f_tiny);
                text(dc, &lab, rm(18 + 42 * col, 101 + 40 * row, 60 + 42 * col, 120 + 40 * row), if today { pal().bg } else { pal().dim }, DT_CENTER);
                SelectObject(dc, f_txt);
            } else {
                text(dc, &d.to_string(), cell, if today { pal().bg } else { pal().text }, DT_CENTER);
            }
            if !crate::rem::on_day((y, m, d)).is_empty() {
                // a dot: something is set for this day; top-right when the lunar line uses the bottom
                let (cx, cy) = if has_lunar {
                    (cell.right - sc(mz(9)), cell.top + sc(mz(9)))
                } else {
                    ((cell.left + cell.right) / 2, cell.bottom - sc(mz(5)))
                };
                let dot = sc(mz(2));
                fill(dc, RECT { left: cx - dot, top: cy - dot, right: cx + dot, bottom: cy + dot }, if today { pal().bg } else { pal().accent }, 2 * dot);
            }
        }
        if CAL_MINI.get() {
            return; // the month alone, from the island's date
        }
        // reminders for the picked day
        fill(dc, r(16, CAL_H - 2, w - 16, CAL_H - 1), pal().line, 0);
        SelectObject(dc, f_semi);
        let rems = crate::rem::on_day(picked);
        text(dc, &format!("{} · {} {}", t!("Напоминания", "Reminders", ja: "リマインダー", pt: "Lembretes", zh: "提醒", tw: "提醒", uk: "Нагадування"), picked.2, month_title(picked.0, picked.1)), r(20, CAL_H + 6, w - 20, CAL_H + 34), pal().text, DT_LEFT);
        let (inp, add) = (rem_input(w), rem_add(w));
        fill(dc, inp, mix(card, pal().text, 0.06), sc(10));
        SelectObject(dc, f_small);
        let typed = REM_TEXT.with_borrow(|t| t.clone());
        let inner = RECT { left: inp.left + sc(10), right: inp.right - sc(8), ..inp };
        if typed.is_empty() {
            text(dc, t!("Напр. 15:30 позвонить — Enter", "e.g. 15:30 call mum, then Enter", ja: "例: 15:30 電話 — Enter", pt: "ex.: 15:30 ligar — Enter", zh: "例如 15:30 打电话，回车", tw: "例如：15:30 打電話，按 Enter", uk: "Напр. 15:30 зателефонувати — Enter"), inner, pal().dim, DT_LEFT);
        } else {
            text(dc, &format!("{typed}|"), inner, pal().text, DT_LEFT);
        }
        fill(dc, add, pal().accent, sc(10)); // g() only paints while hovered, so the button itself is drawn first
        g(Act::RemAdd, add, pal().accent, mix(pal().accent, pal().text, 0.25), sc(10));
        text(dc, t!("Добавить", "Add", ja: "追加", pt: "Add", zh: "添加", tw: "新增", uk: "Додати"), add, pal().bg, DT_CENTER);
        if REM_PAST.get() {
            text(dc, t!("Это время уже прошло: выберите другое", "That time has already passed: pick a later one", ja: "その時刻は過ぎています: 後の時刻を指定してください", pt: "Esse horário já passou: escolha um mais tarde", zh: "该时间已过：请选择之后的时间", tw: "該時間已過：請選擇較晚的時間", uk: "Цей час уже минув: виберіть інший"), r(20, CAL_H + 74, w - 20, CAL_H + 100), WARN, DT_LEFT);
        }
        for (i, rm) in rems.iter().take(REM_ROWS).enumerate() {
            let top = CAL_H + 74 + 30 * i as i32;
            fill(dc, rem_del(w, i as i32), mix(card, pal().text, 0.08), sc(13)); // the delete button, visible without hover
            text(dc, &format!("{:02}:{:02}", rm.at.3, rm.at.4), r(20, top, 64, top + 26), pal().accent, DT_LEFT);
            text(dc, &rm.text, r(66, top, w - 48, top + 26), pal().text, DT_LEFT);
            let x = rem_del(w, i as i32);
            g(Act::RemDel(i), x, pal().bg, mix(pal().bg, pal().text, 0.12), sc(13));
            SelectObject(dc, f_gs);
            text(dc, "\u{E711}", x, pal().dim, DT_CENTER);
            SelectObject(dc, f_small);
        }
        if rems.len() > REM_ROWS {
            text(dc, &format!("+{}", rems.len() - REM_ROWS), r(20, CAL_H + 74 + 30 * REM_ROWS as i32 - 4, w - 20, CAL_H + REM_H), pal().dim, DT_RIGHT);
        }
        // notifications
        fill(dc, r(16, NOTE_Y - 2, w - 16, NOTE_Y - 1), pal().line, 0);
        SelectObject(dc, f_semi);
        text(dc, t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림", uk: "Сповіщення"), r(20, NOTE_Y + 6, w - 120, NOTE_Y + 34), pal().text, DT_LEFT);
        let list = crate::notif::LIST.lock().unwrap().clone();
        match list.as_deref() {
            Some([_, ..]) => {
                let clear = r(w - 110, NOTE_Y + 6, w - 16, NOTE_Y + 34);
                g(Act::NoteClear, clear, pal().bg, pal().hover, sc(8));
                SelectObject(dc, f_small);
                text(dc, t!("Очистить", "Clear all", ja: "すべて消去", pt: "Limpar tudo", zh: "全部清除", es: "Borrar todo", de: "Alle löschen", fr: "Tout effacer", tr: "Hepsini temizle", tw: "全部清除", uk: "Очистити"), clear, pal().dim, DT_CENTER);
                for (i, n) in list.iter().flatten().take(crate::notif::ROWS).enumerate() {
                    let top = NOTE_Y + 40 + 56 * i as i32;
                    g(Act::NoteOpen(n.id), r(14, top, w - 14, top + 50), card, mix(card, pal().text, 0.06), sc(10));
                    SelectObject(dc, f_label);
                    text(dc, &n.app, r(24, top + 6, w - 56, top + 24), pal().text, DT_LEFT);
                    SelectObject(dc, f_small);
                    text(dc, &n.text, r(24, top + 26, w - 56, top + 44), pal().dim, DT_LEFT);
                    let x = note_x(w, i as i32);
                    g(Act::Note(n.id), x, card, mix(card, pal().text, 0.12), sc(14));
                    SelectObject(dc, f_gs);
                    text(dc, "\u{E711}", x, pal().dim, DT_CENTER);
                }
            }
            other => {
                SelectObject(dc, f_small);
                let msg = if other.is_some() { t!("Новых уведомлений нет", "No new notifications", ja: "新しい通知はありません", pt: "Nenhuma notificação nova", zh: "没有新通知", es: "No hay notificaciones nuevas", de: "Keine neuen Benachrichtigungen", fr: "Aucune nouvelle notification", tr: "Yeni bildirim yok", tw: "沒有新通知", uk: "Нових сповіщень немає") } else { t!("Windows не отдаёт уведомления", "Windows does not share notifications", ja: "Windows が通知を共有していません", pt: "O Windows não compartilha as notificações", zh: "Windows 未提供通知", es: "Windows no comparte las notificaciones", de: "Windows gibt keine Benachrichtigungen weiter", fr: "Windows ne partage pas les notifications", tr: "Windows bildirimleri paylaşmıyor", tw: "Windows 未提供通知", uk: "Windows не передає сповіщення") };
                text(dc, msg, r(16, NOTE_Y + 72, w - 16, NOTE_Y + 100), pal().dim, DT_CENTER);
            }
        }
}
