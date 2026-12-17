//! Win32 networking helpers for LAN QR transfer: aligned NIC discovery and CSPRNG tokens.
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use windows_sys::Win32::{
    NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
    },
    Networking::WinSock::{AF_INET, SOCKADDR_IN},
};
use winrust_common::t;

const IF_OPER_STATUS_UP: i32 = 1;
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_WIFI: u32 = 71;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn SystemFunction036(buf: *mut u8, len: u32) -> u8;
}

#[derive(Clone, Debug)]
pub struct NicInfo {
    pub priority: u8,
    pub ip: String,
    pub label: String,
}

pub fn random_token() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut raw = [0u8; 12];
    let ok = unsafe { SystemFunction036(raw.as_mut_ptr(), raw.len() as u32) != 0 };
    if !ok {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0u128, |d| d.as_nanos()) as u64;
        for (i, b) in raw.iter_mut().enumerate() { *b = (t.rotate_left((i * 7) as u32) ^ (std::process::id() as u64)) as u8; }
    }
    raw.iter().map(|&b| ALPHABET[(b as usize) % ALPHABET.len()] as char).collect()
}

fn is_ignored_adapter(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    ["wsl", "vethernet", "vmnet", "virtual", "vmware", "vbox", "docker", "loopback",
     "bluetooth", "hyper-v", "tailscale", "zerotier", "wintun", "meta", "clash", "mihomo", "sing-box", "tap", "tun"]
        .iter().any(|k| low.contains(k))
}

fn is_usable_lan_ip(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !ip.is_loopback() && !ip.is_unspecified() && !(a == 169 && b == 254) && !(a == 198 && (b == 18 || b == 19))
}

fn hotspot_word() -> &'static str {
    t!("Точка доступа", "Hotspot", ja: "ホットスポット", pt: "Hotspot", zh: "热点", es: "Punto de acceso", de: "Hotspot", fr: "Partage de connexion", tr: "Erişim noktası", tw: "熱點", ko: "핫스팟")
}

pub fn local_fallback_nic() -> NicInfo {
    let local = t!("Локальный", "Local", ja: "ローカル", pt: "Local", zh: "本地", es: "Local", de: "Lokal", fr: "Local", tr: "Yerel", tw: "本機", ko: "로컬");
    NicInfo { priority: 0, ip: "127.0.0.1".into(), label: format!("127.0.0.1 ({local})") }
}

fn score_nic(ip: Ipv4Addr, if_type: u32, name: &str) -> NicInfo {
    let [a, b, c, _] = ip.octets();
    let ip_s = ip.to_string();
    let low = name.to_ascii_lowercase();
    let (priority, label) = if (a == 192 && b == 168 && c == 43) || (a == 172 && b == 20 && c == 10) {
        (100, format!("{ip_s} ({})", hotspot_word()))
    } else if a == 192 && b == 168 && c == 137 {
        (90, format!("{ip_s} ({})", hotspot_word()))
    } else if if_type == IF_TYPE_WIFI || low.contains("wlan") || low.contains("wi-fi") || low.contains("wifi") || name.contains("无线") {
        (80, format!("{ip_s} (WLAN)"))
    } else if if_type == IF_TYPE_ETHERNET {
        (50, format!("{ip_s} ({name})"))
    } else {
        (20, format!("{ip_s} ({name})"))
    };
    NicInfo { priority, ip: ip_s, label }
}

unsafe fn read_pwstr(p: *const u16) -> String {
    if p.is_null() { return String::new(); }
    let mut n = 0usize;
    while unsafe { *p.add(n) } != 0 { n += 1; }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}

pub fn discover_lan_nics() -> Vec<NicInfo> {
    let mut found: Vec<NicInfo> = Vec::new();
    unsafe {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut sz = 16 * 1024u32;
        // 8-byte aligned storage for IP_ADAPTER_ADDRESSES_LH on x64
        let mut buf = vec![0u64; (sz as usize).div_ceil(8)];
        let mut r = GetAdaptersAddresses(AF_INET as u32, flags, std::ptr::null_mut(), buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(), &mut sz);
        if r == 111 {
            buf.resize((sz as usize).div_ceil(8), 0);
            r = GetAdaptersAddresses(AF_INET as u32, flags, std::ptr::null_mut(), buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(), &mut sz);
        }
        if r == 0 {
            let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            while !cur.is_null() {
                let ad = &*cur;
                if ad.OperStatus == IF_OPER_STATUS_UP {
                    let (friendly, desc) = (read_pwstr(ad.FriendlyName), read_pwstr(ad.Description));
                    if !is_ignored_adapter(&friendly) && !is_ignored_adapter(&desc) {
                        let mut ua = ad.FirstUnicastAddress;
                        while !ua.is_null() {
                            let sa = (*ua).Address.lpSockaddr;
                            if !sa.is_null() && (*sa).sa_family == AF_INET {
                                let sin = &*(sa as *const SOCKADDR_IN);
                                let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                                if is_usable_lan_ip(ip) {
                                    let ip_s = ip.to_string();
                                    if !found.iter().any(|n| n.ip == ip_s) {
                                        found.push(score_nic(ip, ad.IfType, &friendly));
                                    }
                                }
                            }
                            ua = (*ua).Next;
                        }
                    }
                }
                cur = ad.Next;
            }
        }
    }
    found.sort_by(|a, b| b.priority.cmp(&a.priority));
    if !found.is_empty() { return found; }
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(SocketAddr::V4(v4)) = sock.local_addr() {
                if is_usable_lan_ip(*v4.ip()) {
                    let ip = v4.ip().to_string();
                    return vec![NicInfo { priority: 10, label: format!("{ip} (LAN)"), ip }];
                }
            }
        }
    }
    Vec::new()
}
