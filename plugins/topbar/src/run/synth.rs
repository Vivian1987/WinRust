//! Synthetic key worker, stock-Start suppression, and remote-desktop foreground detection.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SynthKey {
    Mask { tag: usize },
    Release { vk: u16, extended: bool },
}

static SYNTH: std::sync::OnceLock<Option<std::sync::mpsc::SyncSender<SynthKey>>> = std::sync::OnceLock::new();

/// Spawns the dedicated worker thread that runs `SendInput` off the `WH_KEYBOARD_LL` thread.
/// Called during startup via `update_remote_fg` before `SetWindowsHookExW` so `kb_hook` never spawns an OS thread
/// or calls `SendInput` synchronously, which deadlocks upstream hooks blocked in `CallNextHookEx` until `LowLevelHooksTimeout` (#1069).
fn init_synth() {
    SYNTH.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<SynthKey>(16);
        std::thread::Builder::new().name("kb-synth".into()).spawn(move || {
            for cmd in rx {
                let ok = unsafe {
                    match cmd {
                        SynthKey::Mask { tag } => tap_e8(tag),
                        SynthKey::Release { vk, extended } => masked_release(vk, extended),
                    }
                };
                if !ok {
                    SENDINPUT_BLOCKED.store(true, Relaxed);
                    if matches!(cmd, SynthKey::Release { .. }) {
                        unsafe { note_suppress(false) };
                    }
                } else if !matches!(cmd, SynthKey::Mask { tag: PROBE_TAG }) {
                    SENDINPUT_BLOCKED.store(false, Relaxed);
                }
            }
        }).ok().map(|_| tx)
    });
}

pub(super) fn send_synth(tx: Option<&std::sync::mpsc::SyncSender<SynthKey>>, blocked: bool, cmd: SynthKey) -> bool {
    if blocked {
        return false;
    }
    tx.is_some_and(|tx| tx.try_send(cmd).is_ok())
}

pub(super) fn queue_mask(tag: usize) -> bool {
    send_synth(SYNTH.get().and_then(Option::as_ref), SENDINPUT_BLOCKED.load(Relaxed), SynthKey::Mask { tag })
}

pub(super) fn queue_release(vk: u16, extended: bool) -> bool {
    send_synth(SYNTH.get().and_then(Option::as_ref), SENDINPUT_BLOCKED.load(Relaxed), SynthKey::Release { vk, extended })
}

/// True when the foreground process rejects our `TOKEN_QUERY` (elevated under UIPI or protected anti-cheat),
/// meaning `SendInput` from this process will be blocked.
unsafe fn fg_blocks_synth(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{ERROR_ACCESS_DENIED, GetLastError},
        Security::TOKEN_QUERY,
        System::Threading::{OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if proc.is_null() {
        return GetLastError() == ERROR_ACCESS_DENIED;
    }
    let mut tok: HANDLE = null_mut();
    let ok = OpenProcessToken(proc, TOKEN_QUERY, &mut tok);
    let err = if ok == 0 { GetLastError() } else { 0 };
    CloseHandle(proc);
    if ok != 0 {
        CloseHandle(tok);
        false
    } else {
        err == ERROR_ACCESS_DENIED
    }
}

pub(super) fn should_probe_win(fullscreen: bool, blocked: bool, already_down: bool) -> bool {
    !already_down && (fullscreen || blocked)
}

pub(super) fn arm_suppress(now: u64, sent: bool, fullscreen: bool) -> u64 {
    if !sent || fullscreen { now.saturating_add(1200) } else { 0 }
}

pub(crate) unsafe fn suppressing_stock_start() -> bool {
    now_ms() <= SUPPRESS_STOCK_START_UNTIL.load(Relaxed)
}

pub(crate) unsafe fn is_stock_start(w: HWND) -> bool {
    !w.is_null() && exe_of(w).to_lowercase().ends_with("\\startmenuexperiencehost.exe")
}

pub(crate) unsafe fn launcher_hwnd() -> HWND {
    let mut h: HWND = null_mut();
    EnumWindows(Some(find_launcher), &mut h as *mut _ as LPARAM);
    h
}

pub(crate) unsafe fn allow_fg(w: HWND) {
    let mut pid = 0;
    GetWindowThreadProcessId(w, &mut pid);
    if pid != 0 {
        AllowSetForegroundWindow(pid);
    }
}

pub(super) unsafe fn note_suppress(sent: bool) {
    let until = arm_suppress(now_ms(), sent, FULLSCREEN.load(Relaxed));
    if until > 0 {
        SUPPRESS_STOCK_START_UNTIL.store(until, Relaxed);
    }
}

/// A key between Win down and up, so Windows does not open its Start on the release. When SendInput is blocked (a protected
/// game in front) the Win release retries it, and a stock Start that opens anyway is pushed back behind ours.
pub(super) unsafe fn suppress_start() {
    WIN_ALONE.store(false, Relaxed);
    let queued = queue_mask(0);
    if !queued {
        CHORD_NEEDS_E8.store(true, Relaxed);
    }
    note_suppress(queued);
}

/// The Win keys Windows still holds down although their release already went by.
pub(super) fn stuck_win(seen: u8, system: u8) -> u8 {
    system & !seen
}

/// Tracks LWin (1) and RWin (2) from events the hook sees; Win+L clears them because the release goes to the Secure Desktop.
pub(super) fn win_down_after(seen: u8, vk: u32, down: bool) -> u8 {
    if vk == b'L' as u32 && down && seen != 0 {
        return 0;
    }
    let bit = match vk as u16 { VK_LWIN => 1, VK_RWIN => 2, _ => return seen };
    if down { seen | bit } else { seen & !bit }
}

/// True when the foreground window is a remote desktop or VM session that owns Win / Alt+Tab keys (#771).
pub(super) fn is_remote_desktop_window(class: &str, exe_file: &str) -> bool {
    if matches!(class, "#32770" | "#32768" | "tooltips_class32") {
        return false; // standard dialogs, menus, tooltips (e.g. mstsc's connection dialog)
    }
    if matches!(class, "TscShellContainerClass" | "TSSHELLWND" | "VMUIFrame" | "VMPlayerFrame") {
        return true;
    }
    let file = exe_file.to_ascii_lowercase();
    matches!(
        file.as_str(),
        "sunloginclient.exe"
            | "orayremote.exe"
            | "todesk.exe"
            | "anydesk.exe"
            | "rustdesk.exe"
            | "teamviewer.exe"
            | "parsecd.exe"
            | "moonlight.exe"
            | "vncviewer.exe"
            | "tvnviewer.exe"
            | "vmware-vmrc.exe"
            | "virtualboxvm.exe"
            | "vmconnect.exe"
            | "nxplayer.exe"
    ) || file.starts_with("qemu-system-")
}

/// A key while a remote desktop client is in front, once the client's own hook has seen it: (is Win still held alone, open
/// Start now). `taken` = the client kept the key for the remote PC. One it leaves (Parsec outside immersive mode, a windowed
/// mstsc) would open Windows' own Start here, so ours opens in its place.
pub(super) fn remote_win(taken: bool, win: bool, down: bool, repeat: bool, alone: bool) -> (bool, bool) {
    match (taken, win, down) {
        (true, ..) => (false, false),
        (_, true, true) => (alone || !repeat, false),
        (_, true, false) => (false, alone),
        _ => (alone && !down, false),
    }
}

/// Updates `REMOTE_FG` and `SENDINPUT_BLOCKED` on the UI thread so `kb_hook` never queries process or window state.
pub(crate) unsafe fn update_remote_fg(fg: HWND) {
    init_synth();
    if fg.is_null() || IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
        REMOTE_FG.store(false, Relaxed);
        SENDINPUT_BLOCKED.store(false, Relaxed);
        return;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(fg, &mut pid);
    if pid == std::process::id() {
        REMOTE_FG.store(false, Relaxed);
        SENDINPUT_BLOCKED.store(false, Relaxed);
        return;
    }
    SENDINPUT_BLOCKED.store(fg_blocks_synth(pid), Relaxed);
    let mut cls = [0u16; 64];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 64).max(0) as usize;
    let class = String::from_utf16_lossy(&cls[..n]);
    let exe = exe_of(fg);
    let file = exe.rsplit('\\').next().unwrap_or("");
    REMOTE_FG.store(is_remote_desktop_window(&class, file), Relaxed);
}
