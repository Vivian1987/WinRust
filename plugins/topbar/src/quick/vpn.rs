use super::*;

pub(super) static VPN: AtomicI8 = AtomicI8::new(-2);
pub(super) static VPN_BUSY: AtomicBool = AtomicBool::new(false);

fn program_files(rel: &str) -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from(std::env::var_os("ProgramFiles")?).join(rel);
    p.is_file().then_some(p)
}

/// Mullvad's command line client, there whenever the app is installed.
fn mullvad() -> Option<std::path::PathBuf> {
    program_files(r"Mullvad VPN\resources\mullvad.exe")
}

fn mullvad_window() -> Option<std::path::PathBuf> {
    program_files(r"Mullvad VPN\Mullvad VPN.exe")
}

/// Mullvad's window, for the tile's corner button. Its service is started first when `close_mullvad` had stopped it: the
/// window waits for it by itself.
pub fn vpn_app() -> Option<std::path::PathBuf> {
    let p = mullvad_window()?;
    if !running(MULLVAD_DAEMON) {
        std::thread::spawn(|| quiet(&system32("net.exe"), &["start", MULLVAD_SERVICE]));
    }
    Some(p)
}

const MULLVAD_SERVICE: &str = "MullvadVPN";
const MULLVAD_DAEMON: &str = "mullvad-daemon.exe";
/// Mullvad still runs (its window's processes or its service) while the VPN is off: the tile offers to close it.
static VPN_LEFT: AtomicBool = AtomicBool::new(false);

pub fn vpn_left_open() -> bool {
    VPN_LEFT.load(Relaxed) && VPN.load(Relaxed) == 0 && !VPN_BUSY.load(Relaxed)
}

/// Stopping the service is safe: the tunnel is down for good ("Disconnecting" and "Blocked" are not) and lockdown mode is
/// off. With lockdown on, Mullvad keeps the internet blocked while disconnected, and only its service can lift that.
pub(super) fn may_stop_mullvad(status: &str, lockdown: &str) -> bool {
    let first = status.trim_start().lines().next().unwrap_or("").trim().to_lowercase();
    first == "disconnected" && lockdown.trim_end().to_lowercase().ends_with(": off")
}

/// Ends everything Mullvad runs once the VPN is off: the window and its child processes, then the service (about 450 MB
/// together). The bar is elevated, so it may stop the service; the tile and its corner button start it again.
fn close_mullvad(cli: &std::path::Path) {
    if running(MULLVAD_DAEMON) {
        // `disconnect` returns before the tunnel is down
        let off = (0..20).any(|_| {
            let ok = may_stop_mullvad(&quiet(cli, &["status"]).unwrap_or_default(), &quiet(cli, &["lockdown-mode", "get"]).unwrap_or_default());
            if !ok {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            ok
        });
        if !off {
            return; // still up, blocked or locked down: leave all of it alone
        }
    }
    if let Some(w) = mullvad_window() {
        winrust_common::proc::kill_exe(&w);
    }
    if running(MULLVAD_DAEMON) {
        quiet(&system32("net.exe"), &["stop", MULLVAD_SERVICE]); // returns once it has stopped
    }
}

/// The tile's cross: closes Mullvad when the VPN was switched off elsewhere (in its own window) or never used.
pub fn quit_vpn() {
    let Some(m) = mullvad() else { return };
    if VPN_BUSY.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        close_mullvad(&m);
        read_vpn();
        VPN_BUSY.store(false, Relaxed);
    });
}

fn system32(exe: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join(exe)
}

/// Runs a console program without a window and returns what it printed.
fn quiet(exe: &std::path::Path, args: &[&str]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let o = std::process::Command::new(exe).args(args).creation_flags(0x0800_0000).output().ok()?;
    Some(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// `mullvad status`: "Connected to se-got-wg-001…", "Connecting…", "Disconnected", "Blocked…".
pub fn mullvad_state(out: &str) -> i8 {
    let s = out.trim_start().to_lowercase();
    if s.starts_with("connected") {
        1
    } else if s.starts_with("connecting") || s.starts_with("reconnecting") {
        2
    } else {
        0
    }
}

/// The VPN connections set up in Windows: the [sections] of the user's and the machine's phone books.
fn ras_entries() -> Vec<String> {
    let books = [std::env::var_os("APPDATA"), std::env::var_os("ProgramData")];
    let mut out: Vec<String> = vec![];
    for b in books.into_iter().flatten() {
        let p = std::path::PathBuf::from(b).join(r"Microsoft\Network\Connections\Pbk\rasphone.pbk");
        for l in std::fs::read_to_string(p).unwrap_or_default().lines() {
            if let Some(n) = l.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')).filter(|n| !n.is_empty()) {
                if !out.iter().any(|o| o == n) {
                    out.push(n.to_string());
                }
            }
        }
    }
    out
}

pub(super) fn rasdial() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join(r"System32\rasdial.exe")
}

/// The names of Windows' VPN connections that are up. Asked of rasapi32, not read from `rasdial`'s text: that comes in
/// the console's code page, so a name with an accent never matched the phone book's (UTF-8). The DLL is loaded on first
/// use only, never at the bar's start: a PC with Mullvad or no VPN set up does not load it at all.
pub(super) fn ras_up() -> Vec<String> {
    use windows_sys::Win32::NetworkManagement::Rras::RASCONNW;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type EnumConnections = unsafe extern "system" fn(*mut RASCONNW, *mut u32, *mut u32) -> u32;
    static ENUM: std::sync::OnceLock<Option<EnumConnections>> = std::sync::OnceLock::new();
    let found = ENUM.get_or_init(|| {
        let dll: Vec<u16> = "rasapi32.dll".encode_utf16().chain([0]).collect();
        // SAFETY: a system DLL by name, from System32 only; the pointer is RasEnumConnectionsW's, whose signature this is.
        unsafe {
            let m = LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if m.is_null() {
                return None;
            }
            GetProcAddress(m, c"RasEnumConnectionsW".as_ptr().cast()).map(|p| std::mem::transmute::<unsafe extern "system" fn() -> isize, EnumConnections>(p))
        }
    });
    let Some(enum_connections) = *found else { return vec![] };
    let size = std::mem::size_of::<RASCONNW>() as u32;
    let mut v = vec![RASCONNW::default(); 2];
    loop {
        v[0].dwSize = size; // the API reads the size from the first entry only
        let (mut bytes, mut n) = (size * v.len() as u32, 0u32);
        // SAFETY: `bytes` is the size of `v` in bytes; the call writes at most that many and `n` entries.
        let r = unsafe { enum_connections(v.as_mut_ptr(), &mut bytes, &mut n) };
        const ERROR_BUFFER_TOO_SMALL: u32 = 603;
        if r == ERROR_BUFFER_TOO_SMALL && (bytes / size) as usize > v.len() {
            v.resize((bytes / size) as usize, RASCONNW::default());
            continue;
        }
        if r != 0 {
            return vec![];
        }
        return v[..(n as usize).min(v.len())].iter().map(|c| String::from_utf16_lossy(&c.szEntryName[..c.szEntryName.iter().position(|&ch| ch == 0).unwrap_or(c.szEntryName.len())])).collect();
    }
}

pub(super) fn read_vpn() {
    let v = match mullvad() {
        Some(m) => {
            let daemon = running(MULLVAD_DAEMON);
            VPN_LEFT.store(daemon || running("Mullvad VPN.exe"), Relaxed);
            // without its service the client has nothing to ask: off
            if daemon { quiet(&m, &["status"]).map_or(-1, |o| mullvad_state(&o)) } else { 0 }
        }
        None => {
            let e = ras_entries();
            if e.is_empty() { -1 } else { ras_up().iter().any(|n| e.contains(n)) as i8 }
        }
    };
    VPN.store(v, Relaxed);
}

/// The VPN is on (or connecting); None when there is none to switch.
pub fn vpn() -> Option<bool> {
    match VPN.load(Relaxed) {
        0 => Some(false),
        1 | 2 => Some(true),
        _ => None,
    }
}

/// A VPN the tile can switch is there (read by `refresh`; hidden until then).
pub fn has_vpn() -> bool {
    VPN.load(Relaxed) >= 0
}

pub fn vpn_connecting() -> bool {
    VPN.load(Relaxed) == 2
}

/// Connects or disconnects in a thread, then follows the state for a while. False: no VPN to switch (open Settings).
pub fn toggle_vpn() -> bool {
    let on = VPN.load(Relaxed) > 0;
    let m = mullvad();
    let entries = ras_entries();
    if m.is_none() && entries.is_empty() {
        return false;
    }
    if VPN_BUSY.swap(true, Relaxed) {
        return true;
    }
    VPN.store(if on { 0 } else { 2 }, Relaxed); // the tile answers at once
    std::thread::spawn(move || {
        match &m {
            Some(m) if on => {
                quiet(m, &["disconnect"]);
                close_mullvad(m); // not needed any more: nothing of it stays in memory
            }
            Some(m) => {
                if !running(MULLVAD_DAEMON) {
                    quiet(&system32("net.exe"), &["start", MULLVAD_SERVICE]);
                    // started is not ready yet: the client fails until the service answers
                    for _ in 0..40 {
                        if quiet(m, &["status"]).is_some_and(|o| !o.trim().is_empty()) {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                }
                quiet(m, &["connect"]);
            }
            None => {
                match ras_up().iter().find(|n| entries.contains(n)) {
                    Some(name) => _ = quiet(&rasdial(), &[name, "/disconnect"]),
                    None => _ = quiet(&rasdial(), &[&entries[0]]), // with the credentials Windows saved for it
                }
            }
        }
        // Mullvad answers before the tunnel is up: watch it settle
        for _ in 0..15 {
            read_vpn();
            if VPN.load(Relaxed) != 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        VPN_BUSY.store(false, Relaxed);
    });
    true
}
