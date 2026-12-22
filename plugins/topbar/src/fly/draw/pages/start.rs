#![allow(unsafe_op_in_unsafe_fn)]

use super::*;
use super::start_tiles::{lerp_rect, tile_inset, subtle_hover, accent_argb, draw_stack_on_outline, draw_pin_tile, draw_drag_ghost, draw_start_footer};

#[allow(clippy::too_many_arguments)]
pub(in crate::fly::draw) unsafe fn paint_start(dc: HDC, _k: Kind, w: i32, h: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_semi: HFONT, f_title: HFONT, f_label: HFONT) {
    let card = card();
    let px = icon_px();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
    let q = QUERY.with_borrow(|q| q.clone());

    if show_start_search() {
        // Search bar
        surface(dc, r(20, 20, w - 20, 56), card, sc(36));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E721}", r(28, 20, 56, 56), pal().dim, DT_CENTER);
        SelectObject(dc, f_txt);
        let field = r(64, 20, w - 64, 56);
        if !ime::paint(dc, &q, field) {
            text(dc, t!("Введите для поиска", "Type to search apps", ja: "アプリを検索", pt: "Digite para pesquisar apps", zh: "输入以搜索应用", es: "Escribe para buscar aplicaciones", de: "Zum Suchen nach Apps tippen", fr: "Saisissez du texte pour rechercher des applications", tr: "Uygulama aramak için yaz", tw: "輸入以搜尋應用程式", uk: "Введіть для пошуку програм"), field, pal().dim, DT_LEFT);
        }
        let (kr, ka) = (r(w - 58, 24, w - 26, 52), Act::Keyboard);
        g(ka, kr, card, mix(card, pal().text, 0.1), sc(14));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E765}", kr, if hot(ka) { pal().text } else { pal().dim }, DT_CENTER);
        SelectObject(dc, f_txt);
    }
    // Optional mod store banner
    if store_on() {
        let (sr, sa) = (r(20, start_top(), w - 20, start_top() + 52), Act::Store);
        let tint = mix(card, pal().accent, 0.16);
        g(sa, sr, tint, mix(tint, pal().accent, 0.12), sc(12));
        fill(dc, RECT { left: sr.left, top: sr.top + sc(12), right: sr.left + sc(3), bottom: sr.bottom - sc(12) }, pal().accent, sc(3));
        SelectObject(dc, f_glyph);
        text(dc, "\u{E719}", RECT { left: sr.left + sc(14), right: sr.left + sc(46), ..sr }, pal().accent, DT_CENTER);
        SelectObject(dc, f_txt);
        text(dc, t!("Магазин модов", "Mod store", ja: "MOD ストア", pt: "Loja de mods", zh: "模组商店", es: "Tienda de mods", de: "Mod-Store", fr: "Boutique de mods", tr: "Mod mağazası", tw: "模組商店", uk: "Магазин модів"), RECT { left: sr.left + sc(56), top: sr.top + sc(6), right: sr.right - sc(40), bottom: sr.top + sc(28) }, pal().text, DT_LEFT);
        SelectObject(dc, f_small);
        text(dc, t!("Фишки от сообщества, проверенные модератором", "Features from the community, checked by a moderator", ja: "コミュニティ製の機能、モデレーター確認済み", pt: "Recursos da comunidade, verificados por um moderador", zh: "社区制作的功能，经审核员审核", es: "Funciones de la comunidad, revisadas por un moderador", de: "Funktionen aus der Community, von einem Moderator geprüft", fr: "Fonctionnalités proposées par la communauté et vérifiées par un modérateur", tr: "Topluluk özellikleri, moderatör kontrolünden geçmiş", tw: "社群製作的功能，經審核員審查", uk: "Фішки від спільноти, перевірені модератором"), RECT { left: sr.left + sc(56), top: sr.top + sc(27), right: sr.right - sc(40), bottom: sr.bottom - sc(6) }, pal().dim, DT_LEFT);
        SelectObject(dc, f_txt);
        text(dc, "›", RECT { left: sr.right - sc(36), right: sr.right - sc(12), ..sr }, pal().dim, DT_CENTER);
    }

    let active_drag = PIN_DRAG.get().filter(|d| d.active);
    let drag_on = active_drag.is_some();
    let sy = SCROLL_Y.get();
    let layout = start_layout(w);
    let vp_top = list_y();
    let vp_bot = start_vp_bottom();
    let hov = subtle_hover();
    let f = &layout.filtered;
    let pin_items = lock_pins().items.clone();
    let drop_preview = active_drag.and_then(|d| pin_drop_preview(w, d));
    let apps = lock_apps();

    let saved = SaveDC(dc);
    IntersectClipRect(dc, 0, sc(vp_top), sc(w), sc(vp_bot));

    if layout.pin_count == 0 && layout.app_count == 0 {
        if q.is_empty() {
            text(dc, t!("Здесь пока пусто", "Nothing here yet", ja: "まだ何もありません", pt: "Nada aqui ainda", zh: "这里还什么都没有", es: "Todavía no hay nada aquí", de: "Hier ist noch nichts", fr: "Rien pour le moment", tr: "Şimdilik burada bir şey yok", tw: "這裡還沒有任何項目", uk: "Тут поки порожньо"), r(24, vp_top + START_HEADER_H, w - 24, vp_top + START_HEADER_H + 30), pal().text, DT_LEFT);
            text(dc, t!("Перетащите приложение или файл на кнопку «Пуск», чтобы добавить", "Drag an app or file onto the Start button to add it", ja: "スタート ボタンにアプリやファイルをドラッグして追加します", pt: "Arraste um app ou arquivo para o botão Iniciar para adicionar", zh: "把应用或文件拖到“开始”按钮即可添加", es: "Arrastra una aplicación o un archivo al botón Inicio para agregarlo", de: "Ziehen Sie eine App oder Datei auf die Start-Schaltfläche, um sie hinzuzufügen", fr: "Faites glisser une application ou un fichier sur le bouton Démarrer pour l’ajouter", tr: "Eklemek için bir uygulamayı veya dosyayı Başlat düğmesine sürükle", tw: "將應用程式或檔案拖曳到「開始」按鈕即可新增", uk: "Перетягніть програму або файл на кнопку «Пуск», щоб додати"), r(24, vp_top + START_HEADER_H + 30, w - 24, vp_top + START_HEADER_H + 58), pal().dim, DT_LEFT);
            text(dc, t!("Или найдите приложение и добавьте его из меню по правой кнопке", "Or search an app and right-click it → Add to Start", ja: "またはアプリを検索し、右クリックして「スタートに追加」を選びます", pt: "Ou pesquise um app e use o menu do botão direito → Adicionar ao Iniciar", zh: "或者搜索应用，右键点击 → 添加到开始菜单", es: "O busca una aplicación y haz clic derecho → Agregar a Inicio", de: "Oder suchen Sie eine App und klicken Sie mit der rechten Maustaste darauf → Zu Start hinzufügen", fr: "Ou recherchez une application et faites un clic droit dessus → Ajouter à Démarrer", tr: "Ya da uygulamayı ara ve sağ tıkla → Başlat'a ekle", tw: "或搜尋應用程式並按一下右鍵 → 新增至「開始」", uk: "Або знайдіть програму та клацніть її правою кнопкою → Додати до Пуску"), r(24, vp_top + START_HEADER_H + 58, w - 24, vp_top + START_HEADER_H + 86), pal().dim, DT_LEFT);
        } else {
            text(dc, t!("Приложения не найдены", "No apps found", ja: "アプリが見つかりません", pt: "Nenhum app encontrado", zh: "未找到应用", es: "No se encontraron aplicaciones", de: "Keine Apps gefunden", fr: "Aucune application trouvée", tr: "Uygulama bulunamadı", tw: "找不到應用程式", uk: "Програми не знайдено"), r(24, vp_top, w - 24, vp_top + 40), pal().dim, DT_LEFT);
        }
    }

    let now = std::time::Instant::now();
    for node in &layout.nodes {
        match node {
            StartNode::SectionHeader { text: heading, top, bottom } => {
                let rc = start_node_rect(24, *top + 2, w - 24, *bottom - 6, sy);
                if rc.bottom > sc(vp_top) && rc.top < sc(vp_bot) {
                    SelectObject(dc, f_semi);
                    text(dc, heading, rc, pal().text, DT_LEFT);
                    SelectObject(dc, f_txt);
                }
            }
            StartNode::LetterHeader { label, top, bottom } => {
                let rc = start_node_rect(24, *top, w - 24, *bottom, sy);
                if rc.bottom > sc(vp_top) && rc.top < sc(vp_bot) {
                    SelectObject(dc, f_label);
                    text(dc, label, rc, pal().text, DT_LEFT);
                    SelectObject(dc, f_txt);
                }
            }
            StartNode::PinTile { idx, left, top, right, bottom } => {
                if active_drag.is_some_and(|d| d.src == PinDragSrc::Top(*idx)) {
                    continue;
                }
                let Some(item) = pin_items.get(*idx) else { continue };
                let (gx, gy) = tile_glide_offset(&pin_item_glide_key(item), now);
                let rc = start_node_rect(*left, *top, *right, *bottom, sy);
                let rc = RECT { left: rc.left + gx, top: rc.top + gy, right: rc.right + gx, bottom: rc.bottom + gy };
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) {
                    continue;
                }
                let box_rc = tile_inset(rc);
                let pulse = match item {
                    crate::start_pins::StartItem::App(path) => JUST.with_borrow(|j| {
                        let age = now_ms().saturating_sub(j.1) as f32 / 1200.0;
                        if winrust_common::motion::enabled() && age < 1.0 && !j.0.is_empty() && path.eq_ignore_ascii_case(&j.0) { (1.0 - age) * (1.0 - age) } else { 0.0 }
                    }),
                    _ => 0.0,
                };
                let sel = *idx == SEL.get() && OPEN_PIN_GROUP.get().is_none();
                let base = if sel { mix(pal().bg, pal().accent, 0.12) } else { pal().bg };
                if pulse > 0.0 || sel {
                    BUSY.set(BUSY.get() || pulse > 0.0);
                    fill(dc, box_rc, mix(base, pal().accent, 0.45 * pulse), sc(8));
                }
                let is_hot = !drag_on && over == Some(Act::PinItem(*idx));
                glow(dc, 2_000_000 + *idx as i32, is_hot, box_rc, base, if sel { mix(hov, pal().accent, 0.16) } else { hov }, sc(8));
                draw_pin_tile(dc, rc, item, &apps, card, f_small, f_txt, px);
            }
            StartNode::AppRow { idx, left, top, right, bottom, tile } => {
                let rc = start_node_rect(*left, *top, *right, *bottom, sy);
                if rc.bottom <= sc(vp_top) || rc.top >= sc(vp_bot) {
                    continue;
                }
                let Some(app) = f.get(*idx).and_then(|&ai| apps.get(ai)) else { continue };
                let box_rc = if *tile { tile_inset(rc) } else { rc };
                let pulse = JUST.with_borrow(|j| {
                    let age = now_ms().saturating_sub(j.1) as f32 / 1200.0;
                    if age < 1.0 && !j.0.is_empty() && app.path == wide(&j.0) { (1.0 - age) * (1.0 - age) } else { 0.0 }
                });
                let sel = (layout.pin_count + *idx) == SEL.get() && OPEN_PIN_GROUP.get().is_none();
                let base = if sel { mix(pal().bg, pal().accent, 0.12) } else { pal().bg };
                if pulse > 0.0 || sel {
                    BUSY.set(BUSY.get() || pulse > 0.0);
                    fill(dc, box_rc, mix(base, pal().accent, 0.45 * pulse), sc(8));
                }
                let is_hot = !drag_on && over == Some(Act::App(*idx));
                glow(dc, 3_000_000 + *idx as i32, is_hot, box_rc, base, if sel { mix(hov, pal().accent, 0.16) } else { hov }, sc(8));
                if sel && !*tile {
                    fill(dc, RECT { left: rc.left, top: rc.top + sc(10), right: rc.left + sc(3), bottom: rc.bottom - sc(10) }, pal().accent, sc(3));
                }
                let recent = layout.horizontal_recent && *idx < layout.recent_count;
                let icon_size = if recent { px.min(sc(28)).min((rc.right - rc.left - sc(8)).max(1)) } else { px };
                let folder = app.path_str.strip_prefix(GROUP);
                if folder.is_some() {
                    SelectObject(dc, f_glyph);
                    let at = if *tile { RECT { top: rc.top + sc(8), bottom: rc.top + sc(16) + px, ..rc } } else { RECT { left: rc.left + sc(8), right: rc.left + sc(44), ..rc } };
                    text(dc, if folder == Some(lock_open_group().as_str()) { "\u{E70D}" } else { "\u{E8B7}" }, at, pal().accent, DT_CENTER);
                    SelectObject(dc, f_txt);
                } else {
                    let ic = cached_icon(&app.path, px);
                    if !ic.is_null() {
                        let (ix, iy) = if *tile { ((rc.left + rc.right - icon_size) / 2, rc.top + sc(if recent { 7 } else { 12 })) } else { (rc.left + sc(13), (rc.top + rc.bottom - icon_size) / 2) };
                        crate::mac::draw_icon(dc, ic, ix as f32, iy as f32, icon_size as f32, 0.0);
                    }
                }
                if *tile {
                    SelectObject(dc, f_small);
                    let inset = sc(6).min((rc.right - rc.left) / 4);
                    let label_top = rc.top + sc(if recent { 12 } else { 16 }) + icon_size;
                    text(dc, &app.name, RECT { left: rc.left + inset, top: label_top, right: rc.right - inset, bottom: rc.bottom - sc(6) }, pal().text, DT_CENTER);
                    SelectObject(dc, f_txt);
                    continue;
                }
                text(dc, &app.name, RECT { left: rc.left + sc(52), top: rc.top, right: rc.right - sc(110), bottom: rc.bottom }, pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                let kind = if sel && !q.is_empty() { "Enter ↵" } else if app.is_store { t!("Приложение", "App", ja: "アプリ", pt: "App", zh: "应用", es: "Aplicación", fr: "Application", tr: "Uygulama", tw: "應用程式", uk: "Програма") } else { "" };
                text(dc, kind, RECT { left: rc.right - sc(110), top: rc.top, right: rc.right - sc(14), bottom: rc.bottom }, pal().dim, DT_RIGHT);
                SelectObject(dc, f_txt);
            }
        }
    }

    if let Some((target, crate::start_pins::DropAction::StackOn(_), target_rc)) = drop_preview {
        if active_drag.is_some_and(|d| d.src != PinDragSrc::Top(target)) {
            draw_stack_on_outline(dc, target_rc);
        }
    }

    RestoreDC(dc, saved);
    draw_start_footer(dc, w, h, f_glyph, f_small, over);

    if q.is_empty() {
        paint_open_group(dc, w, h, &apps, card, f_small, f_txt, f_title, px, active_drag);
        if let Some(d) = active_drag {
            draw_drag_ghost(dc, d, &pin_items, &apps, card, f_small, f_txt, px);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::fly::draw) unsafe fn paint_open_group(dc: HDC, w: i32, h: i32, apps: &[AppEntry], card: u32, f_small: HFONT, f_txt: HFONT, f_title: HFONT, px: i32, active_drag: Option<PinDrag>) {
    let Some((og, gname, members)) = open_group_snapshot() else { return };
    let over = OVER.get();
    let drag_on = active_drag.is_some();
    let now = std::time::Instant::now();
    let raw_t = (now.saturating_duration_since(og.t0).as_secs_f32() * 1000.0 / GROUP_ANIM_MS).clamp(0.0, 1.0);
    let p = ease_out_cubic(raw_t);
    if raw_t < 1.0 {
        BUSY.set(true);
    }
    let dim_a = (p * if style().light() { 70.0 } else { 145.0 }) as u32;
    fill_alpha(dc, r(1, 1, w - 1, h - 1), dim_a << 24, sc(16));
    let target = group_card_rect(w, h, members.len());
    let cur = lerp_rect(og.from, target, p);
    surface(dc, cur, card, sc(16));
    if raw_t < 0.25 {
        return;
    }
    let saved = SaveDC(dc);
    let clip = inset(cur, sc(2));
    IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
    let title_rc = group_title_rect(target);
    let rename = GROUP_RENAME.with_borrow(|r| r.clone());
    let renaming = rename.is_some();
    if let Some(ren) = rename {
        fill(dc, title_rc, mix(card, pal().text, 0.06), sc(8));
        let line_h = sc(2).max(2);
        let us = SaveDC(dc);
        IntersectClipRect(dc, title_rc.left, title_rc.bottom - line_h, title_rc.right, title_rc.bottom);
        fill(dc, title_rc, pal().accent, sc(8));
        RestoreDC(dc, us);
        SelectObject(dc, f_title);
        let inner = RECT { left: title_rc.left + sc(10), right: title_rc.right - sc(10), ..title_rc };
        let mut full_rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if !ren.buf.is_empty() {
            DrawTextW(dc, wide(&ren.buf).as_ptr(), -1, &mut full_rc, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
        }
        let tx = ((inner.left + inner.right - full_rc.right) / 2).max(inner.left);
        let (lo, hi) = ren.sel_range();
        if lo < hi {
            let measure = |ci: usize| -> i32 {
                if ci == 0 {
                    return 0;
                }
                let b = char_byte_idx(&ren.buf, ci);
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                DrawTextW(dc, wide(&ren.buf[..b]).as_ptr(), -1, &mut rc, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                rc.right
            };
            let (x0, x1) = ((tx + measure(lo)).max(inner.left), (tx + measure(hi)).min(inner.right));
            fill_alpha(dc, RECT { left: x0 - sc(1), top: title_rc.top + sc(4), right: x1 + sc(1), bottom: title_rc.bottom - sc(5) }, accent_argb(0x48), sc(4));
        }
        text(dc, &ren.buf, RECT { left: tx, right: inner.right, ..title_rc }, pal().text, DT_LEFT);
        if lo == hi && CARET_ON.get() {
            let b = char_byte_idx(&ren.buf, ren.cursor.min(ren.buf.chars().count()));
            let mut pre_rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if b > 0 {
                DrawTextW(dc, wide(&ren.buf[..b]).as_ptr(), -1, &mut pre_rc, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
            }
            let caret_x = (tx + pre_rc.right).min(inner.right - sc(2));
            fill(dc, RECT { left: caret_x, top: title_rc.top + sc(6), right: caret_x + sc(2).max(1), bottom: title_rc.bottom - sc(6) }, pal().accent, 0);
        }
    } else {
        glow(dc, title_rc.top * 4096 + title_rc.left + 1_000_000, !drag_on && over == Some(Act::PinGroupTitle), title_rc, card, mix(card, pal().text, 0.06), sc(8));
        SelectObject(dc, f_title);
        text(dc, &gname, title_rc, pal().text, DT_CENTER);
    }
    fill(dc, RECT { left: target.left + sc(16), top: target.top + sc(45), right: target.right - sc(16), bottom: target.top + sc(46) }, mix(card, pal().text, 0.08), 0);

    let vis_rows = group_visible_rows(h, members.len());
    let total_rows = members.len().div_ceil(GROUP_COLS).max(1);
    for (j, mpath) in members.iter().enumerate() {
        let Some(mrc) = group_member_rect(target, j, og.scroll_row, vis_rows) else { continue };
        if active_drag.is_some_and(|d| d.src == PinDragSrc::Member { group: og.idx, member: j }) {
            continue;
        }
        let (gx, gy) = tile_glide_offset(&group_member_glide_key(mpath), now);
        let mrc = RECT { left: mrc.left + gx, top: mrc.top + gy, right: mrc.right + gx, bottom: mrc.bottom + gy };
        let box_rc = tile_inset(mrc);
        let sel = !renaming && !drag_on && j == og.sel;
        let base = if sel { mix(card, pal().accent, 0.14) } else { card };
        if sel {
            fill(dc, box_rc, base, sc(8));
        }
        glow(dc, 4_000_000 + j as i32, !drag_on && over == Some(Act::PinGroupMember(j)), box_rc, base, if sel { mix(card, pal().accent, 0.22) } else { mix(card, pal().text, 0.06) }, sc(8));
        let item = crate::start_pins::StartItem::App(mpath.clone());
        draw_pin_tile(dc, mrc, &item, apps, card, f_small, f_txt, px);
    }

    // Compact scroll thumb when the group has more rows than fit in the card.
    if total_rows > vis_rows {
        let track_top = target.top + sc(GROUP_TITLE_H + 4);
        let track_bot = target.bottom - sc(12);
        let track_h = (track_bot - track_top).max(sc(16));
        let thumb_h = ((track_h as usize * vis_rows) / total_rows).max(sc(18) as usize) as i32;
        let max_sr = total_rows - vis_rows;
        let thumb_y = track_top + if max_sr > 0 { ((track_h - thumb_h) * og.scroll_row as i32) / max_sr as i32 } else { 0 };
        fill(dc, RECT { left: target.right - sc(8), top: thumb_y, right: target.right - sc(4), bottom: thumb_y + thumb_h }, mix(card, pal().dim, 0.45), sc(4));
    }

    RestoreDC(dc, saved);
}
