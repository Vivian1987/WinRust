use super::*;

pub(super) unsafe fn for_each_wlan(mut f: impl FnMut(HANDLE, &windows_sys::core::GUID)) {
    let (mut h, mut ver) = (null_mut(), 0u32);
    if !winrust_common::wlan_api() || WlanOpenHandle(2, null(), &mut ver, &mut h) != 0 {
        return;
    }
    let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
    if WlanEnumInterfaces(h, null(), &mut list) == 0 {
        let l = &*list;
        for i in 0..l.dwNumberOfItems as usize {
            f(h, &(*l.InterfaceInfo.as_ptr().add(i)).InterfaceGuid);
        }
        WlanFreeMemory(list as *const _);
    }
    WlanCloseHandle(h, null());
}

/// Runs `f` with an open WLAN handle for the adapter `g`.
pub(in crate::fly) unsafe fn with_iface<T>(g: &windows_sys::core::GUID, f: impl FnOnce(HANDLE, &windows_sys::core::GUID) -> T) -> Option<T> {
    let (mut h, mut ver) = (null_mut(), 0u32);
    if !winrust_common::wlan_api() || WlanOpenHandle(2, null(), &mut ver, &mut h) != 0 {
        return None;
    }
    let r = f(h, g);
    WlanCloseHandle(h, null());
    Some(r)
}

/// The visible networks, current connection and location permission of one adapter (#279).
pub(super) unsafe fn read_one(h: HANDLE, g: &windows_sys::core::GUID) -> (Vec<Net>, Option<Conn>, bool) {
    {
        let mut out: Vec<Net> = Vec::new();
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
        let err = WlanGetAvailableNetworkList(h, g, 0, null(), &mut list);
        if err == 0 {
            let l = &*list;
            for i in 0..l.dwNumberOfItems as usize {
                let n = &*l.Network.as_ptr().add(i);
                let raw = n.dot11Ssid.ucSSID[..n.dot11Ssid.uSSIDLength as usize].to_vec();
                let ssid = ssid_label(&raw);
                if ssid.is_empty() {
                    continue;
                }
                let pn = String::from_utf16_lossy(&n.strProfileName[..n.strProfileName.iter().position(|&c| c == 0).unwrap_or(0)]);
                let net = Net { ssid, raw, q: n.wlanSignalQuality as i32, secure: n.bSecurityEnabled != 0, profile: (n.dwFlags & 2 != 0 && !pn.is_empty()).then_some(pn), connected: n.dwFlags & 1 != 0, auth: n.dot11DefaultAuthAlgorithm as i32, g: *g };
                match out.iter_mut().find(|o| o.ssid == net.ssid) {
                    Some(o) if o.q < net.q => *o = net,
                    Some(_) => {}
                    None => out.push(net),
                }
            }
            WlanFreeMemory(list as *const _);
        }
        out.sort_by_key(|n| (!n.connected, -n.q));
        let (mut size, mut data) = (0u32, null_mut());
        let conn = (WlanQueryInterface(h, g, wlan_intf_opcode_current_connection, null(), &mut size, &mut data, null_mut()) == 0).then(|| {
            let at = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
            let a = &at.wlanAssociationAttributes;
            let raw = a.dot11Ssid.ucSSID[..a.dot11Ssid.uSSIDLength as usize].to_vec();
            let ssid = ssid_label(&raw);
            let c = Conn { ssid, raw, auth: at.wlanSecurityAttributes.dot11AuthAlgorithm, q: a.wlanSignalQuality as i32, rx: a.ulRxRate / 1000, tx: a.ulTxRate / 1000, phy: phy_name(a.dot11PhyType) };
            WlanFreeMemory(data);
            c
        });
        // the network we are on can be missing from the scan list (hidden / not rescanned yet): show it anyway
        if let Some(c) = &conn {
            match out.iter().position(|n| n.ssid == c.ssid) {
                Some(i) => {
                    out[i].connected = true;
                    out.swap(0, i);
                }
                None => out.insert(0, Net { ssid: c.ssid.clone(), raw: c.raw.clone(), q: c.q, secure: c.auth != 1, profile: Some(c.ssid.clone()), connected: true, auth: c.auth, g: *g }),
            }
        }
        (out, conn, err == ERROR_ACCESS_DENIED)
    }
}

pub(in crate::fly) unsafe fn read_nets(scan: bool) -> NetworkSnapshot {
    let mut nets: Vec<Net> = vec![];
    let mut conn: Option<Conn> = None;
    let mut denied = false;
    for_each_wlan(|h, g| {
        if scan { WlanScan(h, g, null(), null(), null()); }
        let (o, c, blocked) = read_one(h, g);
        denied |= blocked;
        for n in o {
            // one entry per network: the adapter that is connected to it, else the one with the better signal
            match nets.iter_mut().find(|x| x.ssid == n.ssid) {
                Some(x) if (n.connected && !x.connected) || (!x.connected && x.q < n.q) => *x = n,
                Some(_) => {}
                None => nets.push(n),
            }
        }
        if conn.is_none() {
            conn = c;
        }
    });
    nets.sort_by_key(|n| (!n.connected, -n.q));
    nets.truncate(7);
    NetworkSnapshot { nets, conn, denied }
}

pub(in crate::fly) unsafe fn apply_networks(n: NetworkSnapshot) {
    NETS.set(n.nets);
    CONN.set(n.conn);
    NO_ACCESS.set(n.denied);
    NET_READY.set(true);
    // the joining animation ends when the network shows up as connected, or gives up after 25 s
    let on = NETS.with_borrow(|n| n.iter().find(|n| n.connected).map(|n| n.ssid.clone()));
    if let Some((ssid, t0)) = CONNECTING.with_borrow(|c| c.clone()) {
        if on.as_deref() == Some(ssid.as_str()) {
            CONNECTING.set(None);
            NOTE.set(String::new());
        } else if now_ms().saturating_sub(t0) > 25_000 {
            CONNECTING.set(None);
            NOTE.set(tf!("Не удалось подключиться к «{ssid}»", "Could not connect to “{ssid}”", ja: "「{ssid}」に接続できませんでした", pt: "Não foi possível conectar a “{ssid}”", zh: "无法连接到“{ssid}”", es: "No se pudo conectar a «{ssid}»", de: "Verbindung mit „{ssid}“ nicht möglich", fr: "Impossible de se connecter à « {ssid} »", tr: "\"{ssid}\" ağına bağlanılamadı", tw: "無法連線至「{ssid}」", uk: "Не вдалося підключитися до «{ssid}»"));
        }
    }
}

pub(in crate::fly) unsafe fn start_connecting(ssid: &str) {
    CONNECTING.set(Some((ssid.to_string(), now_ms())));
    NOTE.set(String::new());
    networks_changed();
}

/// Deletes the saved profile of `ssid` (Windows drops the connection if it is the current one).
pub(in crate::fly) unsafe fn forget(ssid: &str) {
    let Some(p) = NETS.with_borrow(|n| n.iter().find(|n| n.ssid == ssid).and_then(|n| n.profile.clone())) else { return };
    let w = wide(&p);
    let mut ok = false;
    for_each_wlan(|h, g| ok |= WlanDeleteProfile(h, g, w.as_ptr(), null()) == 0);
    NOTE.set(if ok { tf!("Сеть «{ssid}» забыта", "Forgot “{ssid}”", ja: "「{ssid}」を削除しました", pt: "“{ssid}” esquecida", zh: "已忘记“{ssid}”", es: "Se olvidó «{ssid}»", de: "„{ssid}“ vergessen", fr: "Réseau « {ssid} » oublié", tr: "\"{ssid}\" unutuldu", tw: "已忘記「{ssid}」", uk: "Мережу «{ssid}» забуто") } else { tf!("Не удалось забыть «{ssid}»", "Could not forget “{ssid}”", ja: "「{ssid}」を削除できませんでした", pt: "Não foi possível esquecer “{ssid}”", zh: "无法忘记“{ssid}”", es: "No se pudo olvidar «{ssid}»", de: "„{ssid}“ konnte nicht vergessen werden", fr: "Impossible d’oublier le réseau « {ssid} »", tr: "\"{ssid}\" unutulamadı", tw: "無法忘記「{ssid}」", uk: "Не вдалося забути «{ssid}»") });
    networks_changed();
}

pub(in crate::fly) unsafe fn wifi_connect(profile: &str, g: &windows_sys::core::GUID) {
    let p = wide(profile);
    with_iface(g, |h, g| {
        let params = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: p.as_ptr(), pDot11Ssid: null_mut(), pDesiredBssidList: null_mut(), dot11BssType: dot11_BSS_type_any, dwFlags: 0 };
        WlanConnect(h, g, &params, null());
    });
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The security a Wi-Fi profile can be made for from just a password, as the XML authentication name. None for
/// enterprise networks (WPA/WPA2/WPA3-Enterprise, the 192-bit one included) and anything unknown: those need a
/// username, a certificate or a server check that only Windows' own Wi-Fi settings ask for (#1339).
pub(super) fn join_auth(auth: i32) -> Option<&'static str> {
    match auth {
        1 => Some("open"),
        4 => Some("WPAPSK"),
        7 => Some("WPA2PSK"),
        9 => Some("WPA3SAE"),
        _ => None,
    }
}

/// Saves a profile for a new network and connects. shortcut: only open and WPA/WPA2/WPA3 personal (password) networks; enterprise ones go to Windows settings.
pub(in crate::fly) unsafe fn wifi_join(n: &Net, pass: &str) {
    let Some(auth) = join_auth(n.auth) else { return }; // enterprise: only Windows' own settings can join it
    let key = if auth == "open" { String::new() } else { pass.into() };
    let sec = if auth == "open" {
        "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string()
    } else {
        format!("<authEncryption><authentication>{auth}</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", esc(&key))
    };
    let name = esc(&n.ssid);
    // the profile name is our label; the SSID itself must stay the exact bytes, so a non-UTF-8 one goes as hex
    let ssid_xml = if std::str::from_utf8(&n.raw).is_ok() { format!("<name>{name}</name>") } else { format!("<hex>{}</hex>", ssid_hex(&n.raw)) };
    let xml = format!("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name><SSIDConfig><SSID>{ssid_xml}</SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security>{sec}</security></MSM></WLANProfile>");
    let x = wide(&xml);
    let mut reason = 0u32;
    let ok = with_iface(&n.g, |h, g| WlanSetProfile(h, g, 0, x.as_ptr(), null(), 1, null_mut(), &mut reason) == 0).unwrap_or(false);
    if ok {
        wifi_connect(&n.ssid, &n.g);
        start_connecting(&n.ssid);
        drop_if_never_connects(n.ssid.clone(), n.g);
    } else {
        NOTE.set(t!("Не удалось сохранить сеть (неверный формат пароля?)", "Could not save the network (wrong password format?)", ja: "ネットワークを保存できませんでした (パスワードの形式が違いませんか?)", pt: "Não foi possível salvar a rede (formato de senha errado?)", zh: "无法保存网络（密码格式有误？）", es: "No se pudo guardar la red (¿formato de contraseña incorrecto?)", de: "Das Netzwerk konnte nicht gespeichert werden (falsches Kennwortformat?)", fr: "Impossible d’enregistrer le réseau (format de mot de passe incorrect ?)", tr: "Ağ kaydedilemedi (parola biçimi yanlış olabilir mi?)", tw: "無法儲存網路（密碼格式錯誤？）", uk: "Не вдалося зберегти мережу (неправильний формат пароля?)").into());
    }
}

/// A new profile that has not connected within 25 s (a wrong password, mostly) is deleted: Windows would keep it and
/// the row would never ask for the password again. On its own thread: the flyout may be closed by then.
fn drop_if_never_connects(ssid: String, g: windows_sys::core::GUID) {
    thread::spawn(move || unsafe {
        for _ in 0..25 {
            thread::sleep(std::time::Duration::from_secs(1));
            if connected_to(&g, &ssid) {
                return;
            }
        }
        let w = wide(&ssid);
        with_iface(&g, |h, g| WlanDeleteProfile(h, g, w.as_ptr(), null()));
    });
}

/// Fully connected to `ssid`: still authenticating does not count, a wrong password gets that far.
unsafe fn connected_to(g: &windows_sys::core::GUID, ssid: &str) -> bool {
    with_iface(g, |h, g| {
        let (mut size, mut data) = (0u32, null_mut());
        if WlanQueryInterface(h, g, wlan_intf_opcode_current_connection, null(), &mut size, &mut data, null_mut()) != 0 {
            return false;
        }
        let at = &*(data as *const WLAN_CONNECTION_ATTRIBUTES);
        let a = &at.wlanAssociationAttributes;
        let ok = at.isState == wlan_interface_state_connected && ssid_label(&a.dot11Ssid.ucSSID[..a.dot11Ssid.uSSIDLength as usize]) == ssid;
        WlanFreeMemory(data as *const _);
        ok
    })
    .unwrap_or(false)
}

pub(in crate::fly) fn wifi_rows() -> (Vec<(i32, i32)>, Option<i32>, i32) {
    NETS.with_borrow(|n| {
        let (mut y, mut rows, mut label) = (64, vec![], None);
        for net in n.iter() {
            if net.connected {
                rows.push((y, y + 60));
                y += 74;
            } else {
                if label.is_none() {
                    label = Some(y);
                    y += 26;
                }
                rows.push((y, y + 46));
                y += 46;
            }
        }
        (rows, label, y + if n.is_empty() { 70 } else { 10 } + 44)
    })
}

/// Wi-Fi radio on/off (the Wi-Fi tile), software radio of every adapter (first PHY of each).
pub(in crate::fly) unsafe fn wifi_radio(on: bool) {
    NET_READ.with_borrow_mut(ReadSlot::invalidate);
    crate::quick::set_wifi(on, move || unsafe { wifi_radio_wlan(on) });
}

/// The adapter's own software radio switch (the fallback): it cannot undo what Windows' radio manager switched off.
pub(super) unsafe fn wifi_radio_wlan(on: bool) {
    for_each_wlan(|h, g| {
        let s = WLAN_PHY_RADIO_STATE { dwPhyIndex: 0, dot11SoftwareRadioState: if on { dot11_radio_state_on } else { dot11_radio_state_off }, dot11HardwareRadioState: dot11_radio_state_on };
        WlanSetInterface(h, g, wlan_intf_opcode_radio_state, size_of::<WLAN_PHY_RADIO_STATE>() as u32, &s as *const _ as *const _, null());
    });
}

