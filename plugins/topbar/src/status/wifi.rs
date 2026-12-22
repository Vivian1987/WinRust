use super::*;

static HAS_WLAN: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1); // -1 unread, 0 no Wi-Fi interface, 1 at least one

thread_local! {
    static WLAN: Cell<usize> = const { Cell::new(0) }; // WLAN client handle, opened once (opening it talks to wlansvc every time)
}

pub(crate) fn wlan_present() -> Option<bool> {
    match HAS_WLAN.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

// ---- the bar's own internet probe ----
// Windows' verdict (the NCSI hint behind its tray icon) can stay "no internet" long after traffic flows
// again: what failed was the probe to msftconnecttest, not the internet (a DNS hiccup, a captive-portal
// check blocked, a proxy). While the hint is dark, a small socket probe asks the internet itself — once
// within a couple of seconds, then with a backoff that settles at one probe every 30 s; its last "yes"
// (younger than 45 s) counts as online too, so the icon follows reality instead of a stale verdict.
static PROBE_YES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0); // unix ms of the last probe that reached the internet
static PROBE_WANTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false); // the hint is dark: go and ask
static PROBE_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Online also when our own probe reached the internet recently: the hint may be wrong, the sockets are not.
fn probe_online() -> bool {
    let yes = PROBE_YES.load(Relaxed);
    yes != 0 && unix_ms().saturating_sub(yes) < 45_000 // outlasts the 30 s probe cadence, and keeps a brief blip from flipping the icon
}

/// One non-blocking TCP connect to a public anycast address: it succeeds wherever any traffic leaves the
/// machine at all, no HTTP, no DNS, nothing for a firewall to mistake. At most two addresses, 0.9 s each.
unsafe fn probe_once() -> bool {
    use windows_sys::Win32::Networking::WinSock::*;
    static STARTED: std::sync::Once = std::sync::Once::new();
    static OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    STARTED.call_once(|| {
        let mut d: WSADATA = zeroed();
        OK.store(unsafe { WSAStartup(0x0202, &mut d) == 0 }, Relaxed);
    });
    if !OK.load(Relaxed) {
        return false;
    }
    for ip in [0x0101_0101u32, 0x0808_0808] {
        // 1.1.1.1 and 8.8.8.8 (already network byte order)
        let s = socket(AF_INET as i32, SOCK_STREAM, IPPROTO_TCP);
        if s == INVALID_SOCKET {
            return false;
        }
        let mut nb: u32 = 1;
        ioctlsocket(s, FIONBIO, &mut nb);
        let mut sin: SOCKADDR_IN = zeroed();
        sin.sin_family = AF_INET; // ADDRESS_FAMILY: already u16
        sin.sin_port = 443u16.to_be();
        sin.sin_addr.S_un.S_addr = ip;
        let r = connect(s, &sin as *const SOCKADDR_IN as *const SOCKADDR, size_of::<SOCKADDR_IN>() as i32);
        let mut ok = r == 0;
        if r == SOCKET_ERROR && WSAGetLastError() == WSAEWOULDBLOCK {
            let (mut w, mut e): (FD_SET, FD_SET) = (zeroed(), zeroed());
            (w.fd_count, e.fd_count) = (1, 1);
            w.fd_array[0] = s;
            e.fd_array[0] = s;
            let tv = TIMEVAL { tv_sec: 0, tv_usec: 900_000 };
            let n = select(0, null_mut(), &mut w, &mut e, &tv);
            ok = n > 0 && w.fd_count > 0 && e.fd_count == 0; // writable and not failed: the connect went through
        }
        closesocket(s);
        if ok {
            return true;
        }
    }
    false
}

/// The probe thread: while the hint is dark, ask the internet itself — the first probe lands within a couple
/// of seconds so a wrong verdict is corrected at once, and while the hint stays dark the probes back off to
/// one every 30 s, so a dark hint costs the network at most two light TCP connects a minute. A "yes" lands
/// in PROBE_YES; the bar's next status read picks it up there, and the icon turns honest at once.
fn start_probe() {
    if PROBE_STARTED.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        let mut wait = 2u64; // seconds until the next probe; grows while the hint stays dark
        loop {
            std::thread::sleep(std::time::Duration::from_secs(wait));
            if !PROBE_WANTED.load(Relaxed) {
                wait = 2; // the hint says online: nothing to ask; the next dark spell probes close again
                continue;
            }
            if unsafe { probe_once() } {
                PROBE_YES.store(unix_ms(), Relaxed);
            }
            wait = match wait {
                2 => 15,  // first verdict is in: settle toward a 30 s cadence
                _ => 30,
            };
        }
    });
}

pub(crate) unsafe fn read_wifi() {
    let mut h: HANDLE = WLAN.get() as HANDLE;
    let mut q = -1;
    if h.is_null() {
        let mut ver = 0u32;
        if !winrust_common::wlan_api() || WlanOpenHandle(2, null(), &mut ver, &mut h) != 0 {
            h = null_mut();
            HAS_WLAN.store(0, Relaxed);
        }
        WLAN.set(h as usize);
    }
    if !h.is_null() {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        if WlanEnumInterfaces(h, null(), &mut list) != 0 {
            WlanCloseHandle(h, null()); // stale handle (service restarted): reopen next time
            WLAN.set(0);
        } else {
            let l = &*list;
            HAS_WLAN.store(if l.dwNumberOfItems > 0 { 1 } else { 0 }, Relaxed);
            for i in 0..l.dwNumberOfItems as usize {
                let ifc = &*l.InterfaceInfo.as_ptr().add(i);
                let (mut size, mut data) = (0u32, null_mut());
                if ifc.isState != wlan_interface_state_connected {
                    continue;
                }
                if WlanQueryInterface(h, &ifc.InterfaceGuid, wlan_intf_opcode_current_connection, null(), &mut size, &mut data, null_mut()) == 0 {
                    q = (*(data as *const WLAN_CONNECTION_ATTRIBUTES)).wlanAssociationAttributes.wlanSignalQuality as i32;
                    WlanFreeMemory(data);
                } else {
                    // the details need the location permission (Windows 11 24H2): still Wi-Fi, never "cable" (#174)
                    q = q.max(100);
                }
            }
            WlanFreeMemory(list as *const _);
        }
    }
    WIFI.set(q);
    // Windows' own verdict (the same one its tray icon shows): a connection without internet is not "online"
    use windows_sys::Win32::{Foundation::FARPROC, Networking::WinSock::{NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityLevelHintConstrainedInternetAccess, NetworkConnectivityLevelHintInternetAccess}};
    type Hint = unsafe extern "system" fn(*mut NL_NETWORK_CONNECTIVITY_HINT) -> u32;
    // looked up at run time: before Windows 10 2004 a static import stops the whole bar from loading (#318)
    static HINT: std::sync::OnceLock<FARPROC> = std::sync::OnceLock::new();
    let get = *HINT.get_or_init(|| GetProcAddress(LoadLibraryW(wide("iphlpapi.dll").as_ptr()), c"GetNetworkConnectivityHint".as_ptr().cast()));
    let mut hint: NL_NETWORK_CONNECTIVITY_HINT = zeroed();
    // a failed call (old Windows) counts as online: never show "no internet" on a guess
    let hint_online = get.is_none_or(|f| std::mem::transmute::<_, Hint>(f)(&mut hint) != 0) || {
        let lvl = hint.ConnectivityLevel;
        lvl == NetworkConnectivityLevelHintInternetAccess || lvl == NetworkConnectivityLevelHintConstrainedInternetAccess
    };
    // the hint is Windows' own probe's verdict; while it is dark, our socket probe asks the internet itself,
    // so a verdict that is wrong or late does not hang on the icon (see the probe above)
    PROBE_WANTED.store(!hint_online, Relaxed);
    start_probe();
    INET.set(hint_online || probe_online());
    WIRED.set(wired_in_use());
}

/// What the network icon shows: the connection in use (see `link`).
pub(crate) fn net() -> Link {
    link(WIFI.get(), INET.get(), WIRED.get())
}

/// True when the interface that carries the default route is not Wi-Fi: a plugged-in cable outranks a
/// Wi-Fi adapter that is still connected, like Windows' own tray icon (#555).
fn wired_in_use() -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestInterface, GetIfEntry, IF_TYPE_IEEE80211, MIB_IFROW};
    let mut idx = 0u32;
    // no route at all: keep the Wi-Fi reading rather than claim a cable
    if unsafe { GetBestInterface(0, &mut idx) } != 0 { return false; }
    let mut row = MIB_IFROW { dwIndex: idx, ..Default::default() };
    unsafe { GetIfEntry(&mut row) == 0 && row.dwType != IF_TYPE_IEEE80211 }
}

