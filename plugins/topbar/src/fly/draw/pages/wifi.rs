#![allow(unsafe_op_in_unsafe_fn)]

use super::*;

pub(in crate::fly::draw) unsafe fn paint_wifi(dc: HDC, k: Kind, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_semi: HFONT, f_gs: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
        let on = NETS.with_borrow(|n| !n.is_empty()) || WIFI.get() >= 0;
        let state = net();
        // header: the title, and a status line only when it says something the list does not
        let note = NOTE.with_borrow(|n| n.clone());
        let sub = if !note.is_empty() {
            Some((note, pal().dim))
        } else if !NET_READY.get() {
            None
        } else if NO_ACCESS.get() {
            Some((t!("Список сетей: включите геолокацию в Windows", "Turn on Windows location to see networks", ja: "一覧には Windows の位置情報が必要です", pt: "Ative a localização para ver as redes", zh: "请开启 Windows 定位以查看网络", es: "Activa la ubicación de Windows para ver las redes", de: "Standort in Windows aktivieren, um Netzwerke zu sehen", fr: "Activez la localisation Windows pour voir les réseaux", tr: "Ağları görmek için Windows konum hizmetini aç", tw: "請開啟 Windows 定位以檢視網路", uk: "Список мереж: увімкніть геолокацію у Windows").into(), pal().dim))
        } else {
            match state {
                Link::Wifi(_) => None,
                Link::NoInternet(_) => Some((t!("Подключено, но интернета нет", "Connected, no internet", ja: "接続済み、インターネットなし", pt: "Conectado, sem internet", zh: "已连接，无 Internet", es: "Conectado, sin internet", de: "Verbunden, kein Internet", fr: "Connecté, sans accès à Internet", tr: "Bağlı, internet yok", tw: "已連線，沒有網際網路", uk: "Підключено, але інтернету немає").to_string(), WARN)),
                Link::Cable => Some((t!("Интернет по кабелю", "Online over a cable", ja: "有線でオンライン", pt: "Online por cabo", zh: "有线联网", es: "En línea por cable", de: "Online über Kabel", fr: "Connecté par câble", tr: "Kablolu bağlantı çevrimiçi", tw: "有線網路連線", uk: "Інтернет через кабель").into(), pal().dim)),
                Link::Offline if on => Some((t!("Не подключено", "Not connected", ja: "未接続", pt: "Não conectado", zh: "未连接", es: "No conectado", de: "Nicht verbunden", fr: "Non connecté", tr: "Bağlı değil", tw: "未連線", uk: "Не підключено").into(), pal().dim)),
                Link::Offline => Some((t!("Выключен", "Turned off", ja: "オフ", pt: "Desligado", zh: "已关闭", es: "Apagado", de: "Ausgeschaltet", fr: "Désactivé", tr: "Kapatıldı", tw: "已關閉", uk: "Вимкнено").into(), pal().dim)),
            }
        };
        SelectObject(dc, f_title);
        match &sub {
            Some((s, c)) => {
                text(dc, "Wi‑Fi", r(18, 13, w - 100, 33), pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                text(dc, s, r(18, 33, w - 100, 51), *c, DT_LEFT);
            }
            None => text(dc, "Wi‑Fi", r(18, 18, w - 100, 42), pal().text, DT_LEFT),
        }
        // refresh: the arrow turns while Windows looks for networks
        if on {
            let b = r(w - 96, 14, w - 64, 46);
            g(Act::WifiScan, b, card, mix(card, pal().text, 0.1), sc(32));
            let since = now_ms().saturating_sub(SCAN_SPIN.get());
            if since < SCAN_MS {
                spinner(dc, b, pal().accent, (since % 900) as f32 * 0.4);
                BUSY.set(true);
            } else {
                SelectObject(dc, f_glyph);
                text(dc, "\u{E72C}", b, pal().text, DT_CENTER);
            }
        }
        // switch: the track fades to the accent, a white knob glides across
        let sw = r(w - 58, 18, w - 16, 42);
        let ts = ease(hv(1_500_000, on));
        let swh = sw.bottom - sw.top;
        fill(dc, sw, mix(mix(card, pal().text, 0.18), pal().accent, ts), swh);
        let kr = swh / 2 - sc(2);
        let kx = sw.left + swh / 2 + ((sw.right - sw.left - swh) as f32 * ts) as i32;
        let ky = (sw.top + sw.bottom) / 2;
        fill(dc, RECT { left: kx - kr, top: ky - kr, right: kx + kr, bottom: ky + kr }, rgb(255, 255, 255), 2 * kr);
        let rs = rects(k);
        let pass = PASS.with_borrow(|p| p.clone());
        if let Some((i, p)) = pass {
            let name = NETS.with_borrow(|n| n.get(i).map(|n| n.ssid.clone()).unwrap_or_default());
            SelectObject(dc, f_txt);
            text(dc, &tf!("Пароль для «{name}»", "Password for “{name}”", ja: "「{name}」のパスワード", pt: "Senha de “{name}”", zh: "“{name}”的密码", es: "Contraseña para «{name}»", de: "Kennwort für „{name}“", fr: "Mot de passe de « {name} »", tr: "\"{name}\" parolası", tw: "「{name}」的密碼", uk: "Пароль для «{name}»"), r(18, 62, w - 18, 84), pal().text, DT_LEFT);
            fill(dc, r(16, 90, w - 16, 128), pal().accent, sc(10));
            fill(dc, r(18, 92, w - 18, 126), card, sc(8));
            let dots = "•".repeat(p.chars().count());
            text(dc, &dots, r(30, 90, w - 30, 128), pal().text, DT_LEFT);
            // a blinking caret after the dots
            if (now_ms() / 530).is_multiple_of(2) {
                let mut tr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                let wd = wide(&dots);
                DrawTextW(dc, wd.as_ptr(), -1, &mut tr, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX);
                let cx = sc(30) + tr.right - tr.left + sc(2);
                fill(dc, RECT { left: cx, top: sc(100), right: cx + sc(2), bottom: sc(118) }, pal().accent, 0);
            }
            BUSY.set(true);
            SelectObject(dc, f_small);
            text(dc, t!("Enter — подключиться · Esc — отмена", "Enter — connect · Esc — cancel", ja: "Enter — 接続 · Esc — キャンセル", pt: "Enter — conectar · Esc — cancelar", zh: "Enter — 连接 · Esc — 取消", es: "Enter — conectar · Esc — cancelar", de: "Enter — verbinden · Esc — abbrechen", fr: "Entrée — connecter · Échap — annuler", tr: "Enter - bağlan · Esc - iptal", tw: "Enter — 連線 · Esc — 取消", uk: "Enter — підключитися · Esc — скасувати"), r(18, 136, w - 18, 156), pal().dim, DT_LEFT);
        } else {
            let (rows, label, _) = wifi_rows();
            let conn = CONN.with_borrow(|c| c.as_ref().map(|c| (c.q, c.phy, c.rx, c.tx)));
            let joining = CONNECTING.with_borrow(|c| c.as_ref().map(|c| c.0.clone()));
            let age = now_ms().saturating_sub(T0.get()) as f32;
            let now = now_ms();
            NETS.with_borrow(|nets| {
                if nets.is_empty() {
                    SelectObject(dc, f_txt);
                    let label = if !NET_READY.get() {
                        t!("Поиск сетей…", "Looking for networks…", ja: "ネットワークを検索中…", pt: "Procurando redes…", zh: "正在查找网络…", tw: "正在尋找網路…", uk: "Пошук мереж…")
                    } else if on {
                        t!("Рядом нет сетей", "No networks nearby", ja: "近くにネットワークがありません", pt: "Nenhuma rede por perto", zh: "附近没有网络", es: "No hay redes cerca", de: "Keine Netzwerke in der Nähe", fr: "Aucun réseau à proximité", tr: "Yakında ağ yok", tw: "附近沒有網路", uk: "Поблизу немає мереж")
                    } else {
                        t!("Включите Wi‑Fi, чтобы увидеть сети", "Turn Wi‑Fi on to see networks", ja: "ネットワークを表示するには Wi‑Fi をオンにしてください", pt: "Ative o Wi‑Fi para ver as redes", zh: "开启 Wi‑Fi 以查看网络", es: "Activa el Wi‑Fi para ver las redes", de: "Wi‑Fi einschalten, um Netzwerke zu sehen", fr: "Activez le Wi‑Fi pour voir les réseaux", tr: "Ağları görmek için Wi-Fi'yi aç", tw: "開啟 Wi‑Fi 以檢視網路", uk: "Увімкніть Wi‑Fi, щоб побачити мережі")
                    };
                    text(dc, label, r(18, 70, w - 18, 110), pal().dim, DT_LEFT);
                }
                if let Some(ly) = label {
                    SelectObject(dc, f_small);
                    text(dc, t!("Другие сети", "Other networks", ja: "その他のネットワーク", pt: "Outras redes", zh: "其他网络", es: "Otras redes", de: "Weitere Netzwerke", fr: "Autres réseaux", tr: "Diğer ağlar", tw: "其他網路", uk: "Інші мережі"), r(20, ly + 2, w - 16, ly + 22), pal().dim, DT_LEFT);
                }
                // the connected network on its own card, the others together on one, split by hairlines
                let others: Vec<usize> = (0..nets.len()).filter(|&i| !nets[i].connected).collect();
                if let (Some(&a), Some(&b)) = (others.first(), others.last()) {
                    surface(dc, r(12, rows[a].0, w - 12, rows[b].1), card, sc(14));
                }
                for (i, n) in nets.iter().enumerate() {
                    let rc = rs[i].0;
                    // rows fade in one after another when the panel opens (all there at once with animation effects off)
                    let t = if winrust_common::motion::enabled() { ease(((age - 40.0 * i as f32) / 220.0).clamp(0.0, 1.0)) } else { 1.0 };
                    if t < 1.0 {
                        BUSY.set(true);
                    }
                    let ink = |c: u32| mix(card, c, t);
                    let busy = joining.as_deref() == Some(n.ssid.as_str());
                    if n.connected {
                        surface(dc, rc, card, sc(14));
                    } else if others.last() != Some(&i) {
                        fill(dc, RECT { left: rc.left + sc(48), top: rc.bottom - 1, right: rc.right - sc(14), bottom: rc.bottom }, mix(card, pal().text, 0.08), 0);
                    }
                    let open = hot(Act::Net(i)) || (n.connected && hot(Act::NetOff(i)));
                    g(Act::Net(i), RECT { left: rc.left + sc(4), top: rc.top + sc(4), right: rc.right - sc(4), bottom: rc.bottom - sc(4) }, card, mix(card, pal().text, 0.045), sc(10));
                    // signal arcs; while joining they sweep up one after another
                    let lit = if busy { BUSY.set(true); (now / 230 % 4) as i32 } else { arcs_lit(n.q) };
                    let online = !matches!(state, Link::NoInternet(_));
                    let cy = (rc.top + rc.bottom) / 2;
                    let arc = if n.connected || busy { pal().accent } else { pal().text };
                    wifi_glyph(dc, rc.left + sc(26), cy - sc(1), sc(16), lit, ink(arc), ink(mix(pal().dim, card, 0.55)), if n.connected && !online { 2 } else { 0 });
                    let saved = n.profile.is_some();
                    let (sub, sub_c) = if busy {
                        (format!("{}{}", t!("Подключение", "Connecting", ja: "接続中", pt: "Conectando", zh: "正在连接", es: "Conectando", de: "Verbindung wird hergestellt", fr: "Connexion en cours", tr: "Bağlanıyor", tw: "正在連線", uk: "Підключення"), &"...."[..(now / 400 % 4) as usize]), pal().accent)
                    } else if n.connected {
                        let q = conn.map(|c| c.0).unwrap_or(n.q);
                        match conn {
                            _ if !online => (t!("Подключено, без интернета", "Connected, no internet", ja: "接続済み、インターネットなし", pt: "Conectado, sem internet", zh: "已连接，无 Internet", es: "Conectado, sin internet", de: "Verbunden, kein Internet", fr: "Connecté, sans accès à Internet", tr: "Bağlı, internet yok", tw: "已連線，沒有網際網路", uk: "Підключено, без інтернету").into(), WARN),
                            // under the pointer the line shows the link details instead
                            Some((_, _, rx, tx)) if open => (format!("↓{rx} ↑{tx} {} · {}", t!("Мбит/с", "Mbps", ja: "Mbps", pt: "Mbps", zh: "Mbps", de: "Mbit/s", fr: "Mbit/s", tw: "Mbps", uk: "Мбіт/с"), auth_name(n.auth)), pal().dim),
                            Some((_, phy, ..)) => (format!("{} · {phy} · {q}%", t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線", uk: "Підключено")), pal().dim),
                            None => (format!("{} · {q}%", t!("Подключено", "Connected", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線", uk: "Підключено")), pal().dim),
                        }
                    } else if !n.secure {
                        (t!("Открытая сеть", "Open network", ja: "オープン ネットワーク", pt: "Rede aberta", zh: "开放网络", es: "Red abierta", de: "Offenes Netzwerk", fr: "Réseau ouvert", tr: "Açık ağ", tw: "開放式網路", uk: "Відкрита мережа").into(), WARN)
                    } else if saved {
                        (t!("Сохранена", "Saved", ja: "保存済み", pt: "Salva", zh: "已保存", es: "Guardada", de: "Gespeichert", fr: "Enregistré", tr: "Kaydedildi", tw: "已儲存", uk: "Збережено").into(), pal().dim)
                    } else {
                        (String::new(), pal().dim)
                    };
                    let right = rc.right - sc(118);
                    SelectObject(dc, if n.connected { f_semi } else { f_txt });
                    if sub.is_empty() {
                        text(dc, &n.ssid, RECT { left: rc.left + sc(48), right, ..rc }, ink(pal().text), DT_LEFT);
                    } else {
                        text(dc, &n.ssid, RECT { left: rc.left + sc(48), top: cy - sc(19), right, bottom: cy + sc(1) }, ink(pal().text), DT_LEFT);
                        SelectObject(dc, f_small);
                        text(dc, &sub, RECT { left: rc.left + sc(48), top: cy, right, bottom: cy + sc(18) }, ink(sub_c), DT_LEFT);
                    }
                    if busy {
                        // an indeterminate bar sliding along the row's bottom edge
                        let (l, rr) = (rc.left + sc(48), rc.right - sc(16));
                        let span = rr - l;
                        let p = (now % 1300) as f32 / 1300.0;
                        let a = l + ((span as f32) * (ease(p) * 1.3 - 0.3)) as i32;
                        let b = a + span * 3 / 10;
                        fill(dc, RECT { left: l, top: rc.bottom - sc(5), right: rr, bottom: rc.bottom - sc(3) }, mix(card, pal().accent, 0.18), sc(2));
                        fill(dc, RECT { left: a.max(l), top: rc.bottom - sc(5), right: b.min(rr), bottom: rc.bottom - sc(3) }, pal().accent, sc(2));
                    }
                    if n.connected {
                        if open {
                            if let Some(&(ob, _)) = rs.iter().find(|(_, a)| matches!(a, Act::NetOff(_))) {
                                g(Act::NetOff(i), ob, card, mix(card, BAD, 0.14), ob.bottom - ob.top);
                                SelectObject(dc, f_semi);
                                text(dc, t!("Отключиться", "Disconnect", ja: "切断", pt: "Desconectar", zh: "断开连接", es: "Desconectar", de: "Trennen", fr: "Déconnecter", tr: "Bağlantıyı kes", tw: "中斷連線", uk: "Відключитися"), ob, if hot(Act::NetOff(i)) { BAD } else { pal().dim }, DT_CENTER);
                            }
                        } else {
                            SelectObject(dc, f_glyph);
                            text(dc, "\u{E73E}", RECT { left: rc.right - sc(44), right: rc.right - sc(14), ..rc }, ink(pal().accent), DT_CENTER); // check mark
                        }
                    } else if open && !busy {
                        SelectObject(dc, f_semi);
                        let action = if saved || !n.secure { t!("Подключить", "Connect", ja: "接続", pt: "Conectar", zh: "连接", es: "Conectar", de: "Verbinden", fr: "Connecter", tr: "Bağlan", tw: "連線", uk: "Підключити") } else { t!("Ввести пароль", "Enter password", ja: "パスワードを入力", pt: "Digite a senha", zh: "输入密码", es: "Escribe la contraseña", de: "Kennwort eingeben", fr: "Saisissez le mot de passe", tr: "Parolayı gir", tw: "輸入密碼", uk: "Ввести пароль") };
                        text(dc, action, RECT { left: rc.right - sc(130), right: rc.right - sc(16), ..rc }, pal().accent, DT_RIGHT);
                    } else if n.secure && !busy {
                        SelectObject(dc, f_gs);
                        text(dc, "\u{E72E}", RECT { left: rc.right - sc(42), right: rc.right - sc(14), ..rc }, ink(mix(pal().dim, card, 0.35)), DT_CENTER); // lock
                    }
                }
            });
        }
        if let Some(&(lr, la)) = rs.iter().find(|(_, a)| matches!(a, Act::Settings(_))) {
            g(la, lr, pal().bg, mix(pal().bg, pal().text, 0.05), sc(10));
            SelectObject(dc, f_txt);
            text(dc, t!("Параметры сети", "Network settings", ja: "ネットワーク設定", pt: "Configurações de rede", zh: "网络设置", es: "Configuración de red", de: "Netzwerkeinstellungen", fr: "Paramètres réseau", tr: "Ağ ayarları", tw: "網路設定", uk: "Параметри мережі"), RECT { left: lr.left + sc(8), ..lr }, pal().accent, DT_LEFT);
            SelectObject(dc, f_gs);
            text(dc, "\u{E76C}", RECT { left: lr.right - sc(34), ..lr }, pal().dim, DT_CENTER); // chevron right
        }
        if let Some(&(vr, va)) = rs.iter().find(|(_, a)| matches!(a, Act::Settings("ms-settings:network-vpn"))) {
            g(va, vr, pal().bg, mix(pal().bg, pal().text, 0.05), sc(10));
            SelectObject(dc, f_txt);
            text(dc, "VPN", vr, pal().accent, DT_CENTER);
        }
        // the right-click menu unfolds downward from where it was opened (drawn whole with animation effects off)
        if let Some((ssid, mx, my, t0)) = CTX.with_borrow(|c| c.clone()) {
            let items = ctx_items(&ssid);
            let t = if winrust_common::motion::enabled() { ease((now_ms().saturating_sub(t0) as f32 / 150.0).min(1.0)) } else { 1.0 };
            if t < 1.0 {
                BUSY.set(true);
            }
            let full = sc(12 + CTX_ROW * items.len() as i32);
            let mr = RECT { left: mx, top: my, right: mx + sc(CTX_W), bottom: my + (full as f32 * (0.4 + 0.6 * t)) as i32 };
            fill(dc, RECT { left: mr.left - 1, top: mr.top + sc(2), right: mr.right + 1, bottom: mr.bottom + sc(4) }, mix(pal().bg, 0, if style().light() { 0.12 } else { 0.5 }), sc(14));
            surface(dc, mr, card, sc(12));
            for ((ir, a), (label, what)) in ctx_rects().iter().zip(&items) {
                if ir.bottom > mr.bottom - sc(4) {
                    break; // still unfolding
                }
                g(*a, *ir, card, if *what == 2 { mix(card, BAD, 0.12) } else { mix(card, pal().text, 0.06) }, sc(8));
                SelectObject(dc, f_txt);
                text(dc, label, RECT { left: ir.left + sc(12), ..*ir }, if *what == 2 { BAD } else { pal().text }, DT_LEFT);
            }
        }
}
