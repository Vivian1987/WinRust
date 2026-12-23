//! rust-explorer: BitLocker volumes that are locked. A locked volume has no file system to read (the drive list and opening it fail
//! with FVE_E_LOCKED_VOLUME), so opening one asks for its password or 48-digit recovery key and unlocks it, then opens it.
//! Unlocking needs administrator rights (`Unlock-BitLocker`, `manage-bde`). Without them Windows' own `bdeunlock.exe` is started
//! when it exists. A password never goes on a command line: it travels to PowerShell on stdin, hex-encoded (code page safe),
//! or, where PowerShell is missing (WinPE), is typed into manage-bde's own hidden console.
//! The pure rules (what is a locked volume, what is a recovery key, what is run) are first and tested.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::{io::Write, os::windows::process::CommandExt, process::{Command, Stdio}, sync::atomic::{AtomicBool, AtomicU32}};
use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;
pub(super) const WM_BITLOCKER: u32 = WM_APP + 60; // unlock worker -> window: wp = Box<(PathBuf, Result<(), String>)>
const FVE_E_LOCKED_VOLUME: u32 = 0x8031_0000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
static BUSY: AtomicBool = AtomicBool::new(false); // a dialog or an unlock is under way: one at a time
// ---------- pure parts ----------
/// Whether `code` (GetLastError) says the volume is locked by BitLocker.
pub(super) fn is_locked_code(code: u32) -> bool { code == FVE_E_LOCKED_VOLUME }
/// What the user typed: a recovery key (`123456-123456-...`, eight groups of six digits) or a password.
#[derive(Debug, PartialEq)]
enum Secret { Recovery(String), Password(String) }
fn classify(typed: &str) -> Secret {
    let t = typed.trim();
    let groups: Vec<&str> = t.split('-').collect();
    let key = groups.len() == 8 && groups.iter().all(|g| g.len() == 6 && g.bytes().all(|b| b.is_ascii_digit()));
    if key { Secret::Recovery(t.to_string()) } else { Secret::Password(typed.to_string()) }
}
/// Hex of the UTF-8 bytes: what is written to PowerShell's stdin, so no code page or quote can change a password.
fn hex(s: &str) -> String { s.bytes().map(|b| format!("{b:02x}")).collect() }
/// The PowerShell script of a password unlock. The mount point is a drive letter we checked; the password is read from stdin.
fn password_script(letter: char) -> String {
    format!("$ErrorActionPreference='Stop';try{{$h=[Console]::In.ReadLine();$b=for($i=0;$i -lt $h.Length;$i+=2){{[Convert]::ToByte($h.Substring($i,2),16)}};\
$p=[Text.Encoding]::UTF8.GetString([byte[]]$b);Unlock-BitLocker -MountPoint '{letter}:' -Password (ConvertTo-SecureString $p -AsPlainText -Force)|Out-Null;exit 0}}\
catch{{[Console]::Error.WriteLine($_.Exception.Message);exit 1}}")
}
/// Text for the user from what a failed tool printed: its last non-empty lines, at most ~300 characters.
fn tool_message(out: &str, code: Option<i32>) -> String {
    let lines: Vec<&str> = out.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let mut msg = lines[lines.len().saturating_sub(3)..].join(" ");
    if msg.chars().count() > 300 { msg = msg.chars().take(300).collect::<String>() + "\u{2026}"; }
    if msg.is_empty() { format!("exit code {}", code.unwrap_or(-1)) } else { msg }
}
/// Drives this window unlocked, one bit per letter A..Z. Nothing cheap tells an encrypted volume that is open from a plain one
/// without administrator rights (the shell's BitLocker property is empty for standard users), so only these are marked.
static UNLOCKED: AtomicU32 = AtomicU32::new(0);
fn bit(letter: char) -> u32 { letter.to_ascii_uppercase().try_into().ok().filter(u8::is_ascii_uppercase).map_or(0, |b: u8| 1 << (b - b'A')) }
fn remember_unlocked(letter: char) { UNLOCKED.fetch_or(bit(letter), Relaxed); }
pub(super) fn forget(letter: char) { UNLOCKED.fetch_and(!bit(letter), Relaxed); }
pub(super) fn was_unlocked(letter: char) -> bool { UNLOCKED.load(Relaxed) & bit(letter) != 0 }
// ---------- Windows parts ----------
/// Whether `root` (`X:\`) is a volume BitLocker keeps locked.
pub(super) fn locked(root: &str) -> bool {
    let path = w(root);
    unsafe {
        if GetVolumeInformationW(path.as_ptr(), ptr::null_mut(), 0, ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), 0) != 0 { return false; }
        is_locked_code(GetLastError())
    }
}
pub(super) fn unlocked_kind() -> &'static str {
    t!("Диск, разблокированный BitLocker", "BitLocker unlocked drive", de: "Durch BitLocker entsperrtes Laufwerk", fr: "Lecteur déverrouillé par BitLocker", es: "Unidad desbloqueada por BitLocker", pt: "Unidade desbloqueada pelo BitLocker", ja: "BitLocker でロック解除されたドライブ", zh: "BitLocker 已解锁的驱动器", tw: "BitLocker 已解鎖的磁碟機")
}
pub(super) fn locked_kind() -> &'static str {
    t!("Диск, заблокированный BitLocker", "BitLocker locked drive", de: "Durch BitLocker gesperrtes Laufwerk", fr: "Lecteur verrouillé par BitLocker", es: "Unidad bloqueada por BitLocker", pt: "Unidade bloqueada pelo BitLocker", ja: "BitLocker でロックされたドライブ", zh: "BitLocker 已锁定的驱动器", tw: "BitLocker 已鎖定的磁碟機")
}
fn is_elevated() -> bool { unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 } }
fn bdeunlock() -> Option<PathBuf> {
    let p = PathBuf::from(env::var_os("SystemRoot")?).join(r"System32\bdeunlock.exe");
    p.is_file().then_some(p)
}
/// Called when `dir` could not be read. If it lies on a locked BitLocker volume, starts the unlock flow and returns true.
pub(super) fn offer(h: HWND, dir: &Path) -> bool {
    let Some(letter) = finding::drive_of(dir) else { return false };
    let root = format!("{letter}:\\");
    if !locked(&root) { return false; }
    if BUSY.swap(true, Relaxed) { return true; }
    let target = PathBuf::from(&root);
    let hw = h as usize; // HWND is not Send
    if !(is_elevated() && system32("manage-bde.exe").is_file()) {
        if let Some(exe) = bdeunlock() { // Windows' own box asks (and elevates) itself
            std::thread::spawn(move || {
                let r = Command::new(exe).arg(format!("{letter}:")).status().map(|_| ()).map_err(|e| e.to_string());
                unsafe { PostMessageW(hw as HWND, WM_BITLOCKER, Box::into_raw(Box::new((target, r))) as usize, 0) };
            });
        } else {
            BUSY.store(false, Relaxed);
            warn(h, &tf!("Не удалось разблокировать диск {}: нужны права администратора и manage-bde.exe.", "Can't unlock drive {}: it needs administrator rights and manage-bde.exe.",
                de: "Laufwerk {} kann nicht entsperrt werden: Administratorrechte und manage-bde.exe sind nötig.", fr: "Impossible de déverrouiller le lecteur {} : droits d’administrateur et manage-bde.exe requis.",
                es: "No se puede desbloquear la unidad {}: se necesitan permisos de administrador y manage-bde.exe.", pt: "Não é possível desbloquear a unidade {}: são necessários direitos de administrador e manage-bde.exe.",
                ja: "ドライブ {} のロックを解除できません。管理者権限と manage-bde.exe が必要です。", zh: "无法解锁驱动器 {}：需要管理员权限和 manage-bde.exe。", tw: "無法解鎖磁碟機 {}：需要系統管理員權限和 manage-bde.exe。", letter));
        }
        return true;
    }
    let Some(secret) = ask(h, letter) else { BUSY.store(false, Relaxed); return true };
    std::thread::spawn(move || {
        let r = unlock(letter, secret);
        unsafe { PostMessageW(hw as HWND, WM_BITLOCKER, Box::into_raw(Box::new((target, r))) as usize, 0) };
    });
    true
}
/// The unlock worker finished (WM_BITLOCKER): open the volume, or say why not.
pub(super) fn done(h: HWND, result: (PathBuf, Result<(), String>)) {
    BUSY.store(false, Relaxed);
    let (root, r) = result;
    if !locked(&root.to_string_lossy()) {
        if let Some(letter) = finding::drive_of(&root) { remember_unlocked(letter); }
        ui::nav_refresh(); // the drive list and the pane show the volume as readable now
        if this_pc(&cur_dir()) { reload(h); }
        load(h, root);
    } else if let Err(e) = r {
        warn(h, &tf!("Не удалось разблокировать диск: {}", "Couldn't unlock the drive: {}", de: "Das Laufwerk konnte nicht entsperrt werden: {}", fr: "Impossible de déverrouiller le lecteur : {}",
            es: "No se pudo desbloquear la unidad: {}", pt: "Não foi possível desbloquear a unidade: {}", ja: "ドライブのロックを解除できませんでした: {}", zh: "无法解锁驱动器: {}", tw: "無法解鎖磁碟機: {}", e));
    }
}
fn system32(exe: &str) -> PathBuf { PathBuf::from(env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(exe) }
fn unlock(letter: char, secret: Secret) -> Result<(), String> {
    match secret {
        Secret::Recovery(key) => {
            let mut cmd = Command::new(system32("manage-bde.exe"));
            cmd.args(["-unlock", &format!("{letter}:"), "-RecoveryPassword", &key]);
            run_captured(cmd, None).map_err(|e| format!("manage-bde: {e}"))
        }
        Secret::Password(p) => {
            let ps = system32(r"WindowsPowerShell\v1.0\powershell.exe");
            if ps.is_file() {
                let mut cmd = Command::new(ps);
                cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &password_script(letter)]);
                run_captured(cmd, Some(format!("{}\n", hex(&p))))
            } else {
                unlock_on_console(letter, &p) // WinPE has no PowerShell: manage-bde asks on its console
            }
        }
    }
}
/// Runs `cmd` without a window, feeds `stdin` to it, and returns Err(its last words) when it fails.
fn run_captured(mut cmd: Command, stdin: Option<String>) -> Result<(), String> {
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(line) = stdin {
        if let Some(mut pipe) = child.stdin.take() { let _ = pipe.write_all(line.as_bytes()); }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { return Ok(()); }
    let text = String::from_utf8_lossy(if out.stderr.iter().any(|b| !b.is_ascii_whitespace()) { &out.stderr } else { &out.stdout }).into_owned();
    Err(tool_message(&text, out.status.code()))
}
// ---------- password through manage-bde's own console ----------
// `manage-bde -unlock X: -Password` takes no password argument: it asks on its console, with no echo, and reads the console
// itself, so a pipe does not reach it. The tool runs in a hidden console of its own; once its prompt shows (a line ending in ':'),
// the password is typed into that console's input as key events. Nothing about the password is on a command line.
/// Whether a console line looks like a password prompt: text ending in a colon.
fn is_prompt(line: &str) -> bool { line.trim_end().ends_with([':', '\u{FF1A}']) }
/// The key events that type `text` and press Enter: a key down and a key up for each character.
fn key_events(text: &str) -> Vec<windows_sys::Win32::System::Console::INPUT_RECORD> {
    use windows_sys::Win32::System::Console::{INPUT_RECORD, INPUT_RECORD_0, KEY_EVENT, KEY_EVENT_RECORD, KEY_EVENT_RECORD_0};
    let key = |c: u16, vk: u16, down: bool| INPUT_RECORD { EventType: KEY_EVENT as u16, Event: INPUT_RECORD_0 { KeyEvent: KEY_EVENT_RECORD {
        bKeyDown: down as i32, wRepeatCount: 1, wVirtualKeyCode: vk, wVirtualScanCode: 0, uChar: KEY_EVENT_RECORD_0 { UnicodeChar: c }, dwControlKeyState: 0 } } };
    let mut v = Vec::new();
    for c in text.encode_utf16().map(|c| (c, 0u16)).chain([(0x0D, 0x0D)]) {
        v.push(key(c.0, c.1, true));
        v.push(key(c.0, c.1, false));
    }
    v
}
fn unlock_on_console(letter: char, password: &str) -> Result<(), String> {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
    let mut cmdline = w(&format!("\"{}\" -unlock {letter}: -Password", system32("manage-bde.exe").display()));
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        si.dwFlags = STARTF_USESHOWWINDOW;
        si.wShowWindow = SW_HIDE as u16;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        if CreateProcessW(ptr::null(), cmdline.as_mut_ptr(), ptr::null(), ptr::null(), 0, CREATE_NEW_CONSOLE, ptr::null(), ptr::null(), &si, &mut pi) == 0 {
            return Err(format!("manage-bde: {}", std::io::Error::last_os_error()));
        }
        let text = type_into_console(pi.hProcess, pi.dwProcessId, password);
        if WaitForSingleObject(pi.hProcess, 30_000) != 0 { TerminateProcess(pi.hProcess, 1); } // 0 = WAIT_OBJECT_0: it ended by itself
        let mut code = 1u32;
        GetExitCodeProcess(pi.hProcess, &mut code);
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        if code == 0 { Ok(()) } else { Err(tool_message(&text.unwrap_or_default(), Some(code as i32))) }
    }
}
/// Attaches to the console of process `pid`, waits for its prompt, types `password` and keeps what the screen shows until the
/// process ends. Err(what was seen) is not an error here: the exit code decides, the text only explains it.
unsafe fn type_into_console(proc: HANDLE, pid: u32, password: &str) -> Result<String, String> {
    use windows_sys::Win32::{Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE}, Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING}, System::{Console::*, Threading::WaitForSingleObject}};
    let ended = |ms: u32| WaitForSingleObject(proc, ms) == 0;
    FreeConsole(); // a process has one console; the window has none, this is for safety
    let mut attached = false;
    for _ in 0..50 { // the child creates its console a moment after it starts
        if AttachConsole(pid) != 0 { attached = true; break; }
        if ended(100) { break; }
    }
    if !attached { return Err(String::new()); }
    let open = |name: &str| CreateFileW(w(name).as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut());
    let (conin, conout) = (open("CONIN$"), open("CONOUT$"));
    let invalid = -1isize as HANDLE;
    let mut seen = String::new();
    if conin != invalid && conout != invalid {
        let mut typed = false;
        for _ in 0..400 { // up to ~20 s for the prompt, then until the tool ends
            if let Some(s) = screen(conout) { seen = s; }
            if !typed && seen.lines().last().is_some_and(is_prompt) {
                let mut ev = key_events(password);
                let mut n = 0u32;
                WriteConsoleInputW(conin, ev.as_ptr(), ev.len() as u32, &mut n);
                for e in ev.iter_mut() { *e = std::mem::zeroed(); } // do not leave the password around
                typed = true;
            }
            if ended(50) { break; }
        }
    }
    for hd in [conin, conout] { if hd != invalid { CloseHandle(hd); } }
    FreeConsole();
    Ok(seen)
}
/// The text on the console screen up to the cursor's line, trailing blanks cut; None when it cannot be read.
unsafe fn screen(conout: HANDLE) -> Option<String> {
    use windows_sys::Win32::System::Console::{COORD, GetConsoleScreenBufferInfo, ReadConsoleOutputCharacterW, CONSOLE_SCREEN_BUFFER_INFO};
    let mut info: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
    if GetConsoleScreenBufferInfo(conout, &mut info) == 0 { return None; }
    let (width, last) = (info.dwSize.X.max(1) as usize, info.dwCursorPosition.Y.clamp(0, 300));
    let mut out = String::new();
    for y in 0..=last {
        let mut buf = vec![0u16; width];
        let mut n = 0u32;
        if ReadConsoleOutputCharacterW(conout, buf.as_mut_ptr(), width as u32, COORD { X: 0, Y: y }, &mut n) == 0 { return None; }
        out.push_str(String::from_utf16_lossy(&buf[..n as usize]).trim_end());
        out.push('\n');
    }
    Some(out.trim_end().to_string())
}
// ---------- the recovery key's ID, read from the volume ----------
// A locked volume still holds its BitLocker metadata in the clear: the volume header ("-FVE-FS-") points at three copies, each a
// list of entries, and every key protector is a "volume master key" entry that names its GUID and its kind. The ID of a
// recovery password protector is what the BitLocker recovery screen and the Microsoft account page show next to the key.
const FVE_SIGNATURE: &[u8; 8] = b"-FVE-FS-";
const PROTECTOR_RECOVERY_PASSWORD: u16 = 0x0800;
const PROTECTOR_PASSWORD: u16 = 0x2000;
fn le16(b: &[u8], at: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?)) }
fn le32(b: &[u8], at: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?)) }
fn le64(b: &[u8], at: usize) -> Option<u64> { Some(u64::from_le_bytes(b.get(at..at + 8)?.try_into().ok()?)) }
/// A GUID as stored (the first three fields little-endian) in the usual upper-case text.
fn guid_text(g: &[u8]) -> Option<String> {
    let g: &[u8; 16] = g.get(..16)?.try_into().ok()?;
    Some(format!("{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}", u32::from_le_bytes([g[0], g[1], g[2], g[3]]),
        u16::from_le_bytes([g[4], g[5]]), u16::from_le_bytes([g[6], g[7]]), g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]))
}
/// BitLocker To Go (removable drives) keeps this GUID at 0x1A8 of a FAT-style first sector, not "-FVE-FS-" at 3.
const TO_GO_ID: [u8; 16] = [0x3B, 0xD6, 0x67, 0x49, 0x29, 0x2E, 0xD8, 0x4A, 0x83, 0x99, 0xF6, 0xA3, 0x39, 0xE3, 0xD0, 0x01];
/// Where the metadata copies are, from the first sector of the volume (empty: not a BitLocker volume).
fn metadata_offsets(boot: &[u8]) -> Vec<u64> {
    let table = if boot.get(3..11) == Some(&FVE_SIGNATURE[..]) { 0xB0 } else if boot.get(0x1A8..0x1B8) == Some(&TO_GO_ID[..]) { 0x1B8 } else { return vec![] };
    (0..3).filter_map(|i| le64(boot, table + 8 * i)).filter(|&o| o != 0).collect()
}/// What the key protectors of a volume are, read from its metadata.
#[derive(Debug, Default, PartialEq)]
struct Protectors {
    recovery: Vec<String>, // the IDs of the recovery password protectors
    password: bool,        // there is a password protector
    known: bool,           // the metadata could be read at all
}
impl Protectors {
    /// The box starts on the recovery key when that is the only way in we know of.
    fn starts_with_recovery(&self) -> bool { self.known && !self.password && !self.recovery.is_empty() }
    /// Both ways in exist (or we cannot tell): the box offers a button to change over.
    fn can_switch(&self) -> bool { !self.known || (self.password && !self.recovery.is_empty()) }
}
/// The protectors listed in one metadata block (`block` starts at its "-FVE-FS-" signature); known = false when it is not one.
fn protectors(block: &[u8]) -> Protectors {
    let mut found = Protectors::default();
    if block.get(..8) != Some(&FVE_SIGNATURE[..]) { return found; }
    let (Some(total), Some(head)) = (le32(block, 64), le32(block, 72)) else { return found };
    found.known = true;
    let end = (64 + total as usize).min(block.len());
    let mut at = 64 + head as usize;
    while let (Some(size), Some(kind), Some(value)) = (le16(block, at), le16(block, at + 2), le16(block, at + 4)) {
        let size = size as usize;
        if size < 8 || at + size > end { break; }
        // entry type 2 / value type 8: a volume master key = GUID, date, 2 unknown bytes, the protector kind, then properties
        if kind == 2 && value == 8 && size >= 36 {
            match le16(block, at + 34) {
                Some(PROTECTOR_RECOVERY_PASSWORD) => {
                    if let Some(id) = guid_text(&block[at + 8..]) { if !found.recovery.contains(&id) { found.recovery.push(id); } }
                }
                Some(PROTECTOR_PASSWORD) => found.password = true,
                _ => {}
            }
        }
        at += size;
    }
    found
}/// Reads `len` bytes at byte `offset` of the device `path` (a volume or a physical drive), aligned to 4 KiB underneath as a raw
/// device wants; Err says what failed.
fn read_raw(path: &str, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::{Foundation::{CloseHandle, GENERIC_READ}, Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, SetFilePointerEx}};
    let start = offset & !4095;
    let skip = (offset - start) as usize;
    let want = (skip + len + 4095) & !4095;
    let mut buf = vec![0u8; want];
    unsafe {
        let h = CreateFileW(w(path).as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut());
        if h as isize == -1 { return Err(format!("open {path}: {}", std::io::Error::last_os_error())); }
        let mut got = 0u32;
        let seek = SetFilePointerEx(h, start as i64, ptr::null_mut(), 0) != 0;
        let read = seek && ReadFile(h, buf.as_mut_ptr(), want as u32, &mut got, ptr::null_mut()) != 0;
        let err = std::io::Error::last_os_error();
        CloseHandle(h);
        if !seek || !read { return Err(format!("{} {path} at {start}: {err}", if seek { "read" } else { "seek" })); }
        if (got as usize) < skip { return Err(format!("short read {path} at {start}: {got} bytes")); }
        buf.truncate(got as usize);
    }
    Ok(buf.split_off(skip))
}
/// Which physical drive holds volume `X:` and where on it the volume starts (its first extent).
fn disk_extent(letter: char) -> Result<(u32, u64), String> {
    use windows_sys::Win32::{Foundation::CloseHandle, Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING}, System::IO::DeviceIoControl};
    const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
    unsafe {
        // access 0: asking about the volume is allowed even while BitLocker keeps it locked
        let h = CreateFileW(w(&format!(r"\\.\{letter}:")).as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, ptr::null(), OPEN_EXISTING, 0, ptr::null_mut());
        if h as isize == -1 { return Err(format!("open volume: {}", std::io::Error::last_os_error())); }
        let mut out = [0u8; 256];
        let mut returned = 0u32;
        let ok = DeviceIoControl(h, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, ptr::null(), 0, out.as_mut_ptr() as *mut _, out.len() as u32, &mut returned, ptr::null_mut()) != 0;
        let err = std::io::Error::last_os_error();
        CloseHandle(h);
        if !ok { return Err(format!("disk extents: {err}")); }
        // VOLUME_DISK_EXTENTS: count (4) + padding (4), then DISK_EXTENT { DiskNumber (4) + padding (4), StartingOffset (8), ExtentLength (8) }
        match (le32(&out, 0), le32(&out, 8), le64(&out, 16)) {
            (Some(n), Some(disk), Some(start)) if n >= 1 => Ok((disk, start)),
            _ => Err("disk extents: no extent".into()),
        }
    }
}
/// Reads `len` bytes at `offset` of volume `X:`. The physical drive is read when it can be found: a locked volume refuses raw reads
/// at its own device, while its BitLocker metadata lies in the clear on the disk underneath.
fn read_volume(letter: char, offset: u64, len: usize) -> Result<Vec<u8>, String> {
    match disk_extent(letter) {
        Ok((disk, base)) => match read_raw(&format!(r"\\.\PhysicalDrive{disk}"), base + offset, len) {
            Ok(b) => return Ok(b),
            Err(e) => trace(&format!("{letter}: {e}")),
        },
        Err(e) => trace(&format!("{letter}: {e}")),
    }
    read_raw(&format!(r"\\.\{letter}:"), offset, len)
}/// One line of what the key ID lookup saw, appended to %TEMP%\rust-explorer-bitlocker.log (no secrets: sector bytes of the volume
/// header and error codes only), so a volume whose key ID does not show can be diagnosed.
fn trace(line: &str) {
    let path = env::temp_dir().join("rust-explorer-bitlocker.log");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) { let _ = writeln!(f, "{line}"); }
}
fn hex_bytes(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ") }
/// The protectors of volume `X:` (needs read access to the raw volume, i.e. administrator rights); `known` is false when unreadable.
fn volume_protectors(letter: char) -> Protectors {
    let boot = match read_volume(letter, 0, 4096) {
        Ok(b) => b,
        Err(e) => { trace(&format!("{letter}: first sector: {e}")); return Protectors::default(); }
    };
    let offsets = metadata_offsets(&boot);
    trace(&format!("{letter}: first sector starts {} | at 0x1A8: {} | metadata at {offsets:x?}", hex_bytes(&boot[..16.min(boot.len())]), hex_bytes(boot.get(0x1A8..0x1B8).unwrap_or(&[]))));
    for off in offsets {
        match read_volume(letter, off, 128 * 1024) {
            Ok(b) => {
                let found = protectors(&b);
                trace(&format!("{letter}: metadata at {off:#x}: starts {} -> {found:?}", hex_bytes(&b[..16.min(b.len())])));
                if found.known { return found; }
            }
            Err(e) => trace(&format!("{letter}: metadata at {off:#x}: {e}")),
        }
    }
    Protectors::default()
}/// A recovery key as typed: 48 digits, with or without the dashes and blanks between the groups of six; None when it is not one.
fn normalize_recovery(typed: &str) -> Option<String> {
    let t = typed.trim();
    if !t.chars().all(|c| c.is_ascii_digit() || c == '-' || c.is_whitespace()) { return None; }
    let digits: Vec<char> = t.chars().filter(char::is_ascii_digit).collect();
    (digits.len() == 48).then(|| digits.chunks(6).map(|g| g.iter().collect::<String>()).collect::<Vec<_>>().join("-"))
}/// What the recovery key field shows for `typed`: only the digits (at most 48), a hyphen between groups of six. There is no
/// hyphen after the last digit until another digit follows, so Backspace never has a hyphen to fight with.
fn format_recovery_input(typed: &str) -> String {
    let digits: Vec<char> = typed.chars().filter(char::is_ascii_digit).take(48).collect();
    digits.chunks(6).map(|g| g.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}
/// The caret position (in characters of the ASCII text `shown`) just after its `digits`-th digit; 0 for none.
fn caret_after(shown: &str, digits: usize) -> usize {
    if digits == 0 { return 0; }
    let mut seen = 0;
    for (i, c) in shown.chars().enumerate() {
        if c.is_ascii_digit() { seen += 1; if seen == digits { return i + 1; } }
    }
    shown.len()
}
// ---------- the box that asks ----------
const EN_CHANGE: usize = 0x0300;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
const ID_PROMPT: i32 = 100;
const ID_SECRET: i32 = 101;
const ID_KEYID: i32 = 102;
const ID_HELP: i32 = 103;
const ID_QR: i32 = 104;
const ID_SWITCH: i32 = 105;
const RECOVERY_URL: &str = "https://aka.ms/recoverykey";
const SWITCHED: isize = 3; // EndDialog result: the other kind of box was asked for
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode { Password, Recovery }
struct Ask { letter: char, mode: Mode, prot: Protectors, typed: Option<String> }
/// A modal box for the password, or for the recovery key (with its ID, the address where to find it and a QR code of it).
/// It starts on the recovery key when the volume has no password; a button changes over when both exist.
fn ask(h: HWND, letter: char) -> Option<Secret> {
    let mut st = Ask { letter, mode: Mode::Password, prot: volume_protectors(letter), typed: None };
    if st.prot.starts_with_recovery() { st.mode = Mode::Recovery; }
    loop {
        let tpl = template(st.mode, st.prot.can_switch());
        let r = themed(|| unsafe { DialogBoxIndirectParamW(GetModuleHandleW(ptr::null()), tpl.as_ptr() as *const DLGTEMPLATE, h, Some(dlg_proc), &mut st as *mut Ask as isize) });
        if r == SWITCHED {
            st.mode = if st.mode == Mode::Password { Mode::Recovery } else { Mode::Password };
            continue;
        }
        let typed = st.typed.take().filter(|s| !s.trim().is_empty());
        return if r == 1 { typed.map(|t| match st.mode { Mode::Recovery => Secret::Recovery(t), Mode::Password => classify(&t) }) } else { None };
    }
}
unsafe extern "system" fn dlg_proc(d: HWND, m: u32, wp: usize, lp: isize) -> isize {
    if let Some(r) = colours(m, wp) { return r; }
    match m {
        WM_INITDIALOG => {
            theme_window(d);
            SetWindowLongPtrW(d, GWLP_USERDATA, lp);
            let st = &*(lp as *const Ask);
            let text = match st.mode {
                Mode::Password => tf!("Диск {} заблокирован BitLocker. Введите пароль.", "Drive {} is locked by BitLocker. Enter its password.",
                    de: "Laufwerk {} ist durch BitLocker gesperrt. Kennwort eingeben.", fr: "Le lecteur {} est verrouillé par BitLocker. Saisissez le mot de passe.",
                    es: "La unidad {} está bloqueada por BitLocker. Escriba la contraseña.", pt: "A unidade {} está bloqueada pelo BitLocker. Digite a senha.",
                    ja: "ドライブ {} は BitLocker でロックされています。パスワードを入力してください。", zh: "驱动器 {} 已由 BitLocker 锁定。请输入密码。", tw: "磁碟機 {} 已由 BitLocker 鎖定。請輸入密碼。", st.letter),
                Mode::Recovery => tf!("Диск {} заблокирован BitLocker. Введите 48-значный ключ восстановления.", "Drive {} is locked by BitLocker. Enter the 48-digit recovery key.",
                    de: "Laufwerk {} ist durch BitLocker gesperrt. 48-stelligen Wiederherstellungsschlüssel eingeben.", fr: "Le lecteur {} est verrouillé par BitLocker. Saisissez la clé de récupération à 48 chiffres.",
                    es: "La unidad {} está bloqueada por BitLocker. Escriba la clave de recuperación de 48 dígitos.", pt: "A unidade {} está bloqueada pelo BitLocker. Digite a chave de recuperação de 48 dígitos.",
                    ja: "ドライブ {} は BitLocker でロックされています。48 桁の回復キーを入力してください。", zh: "驱动器 {} 已由 BitLocker 锁定。请输入 48 位恢复密钥。", tw: "磁碟機 {} 已由 BitLocker 鎖定。請輸入 48 位數復原金鑰。", st.letter),
            };
            SetDlgItemTextW(d, ID_PROMPT, w(&text).as_ptr());
            if st.mode == Mode::Recovery && !st.prot.recovery.is_empty() {
                let id = tf!("Идентификатор ключа восстановления: {}", "Recovery key ID: {}", de: "Wiederherstellungsschlüssel-ID: {}", fr: "ID de la clé de récupération : {}", es: "Id. de la clave de recuperación: {}",
                    pt: "ID da chave de recuperação: {}", ja: "回復キー ID: {}", zh: "恢复密钥 ID: {}", tw: "復原金鑰 ID: {}", st.prot.recovery.join(", "));
                SetDlgItemTextW(d, ID_KEYID, w(&id).as_ptr());
            }
            if st.mode == Mode::Recovery { EnableWindow(GetDlgItem(d, 1), 0); } // until all 48 digits are in
            SetFocus(GetDlgItem(d, ID_SECRET));
            0 // focus was set by hand
        }
        WM_COMMAND => {
            match (wp & 0xFFFF) as i32 {
                1 => { // IDOK
                    let st = &mut *(GetWindowLongPtrW(d, GWLP_USERDATA) as *mut Ask);
                    let mut buf = [0u16; 512];
                    let n = GetDlgItemTextW(d, ID_SECRET, buf.as_mut_ptr(), buf.len() as i32) as usize;
                    let typed = String::from_utf16_lossy(&buf[..n]);
                    buf.fill(0);
                    if st.mode == Mode::Recovery {
                        let Some(key) = normalize_recovery(&typed) else { // wrong shape: say so and stay
                            let msg = t!("Ключ восстановления состоит из 48 цифр (восемь групп по шесть).", "A recovery key has 48 digits (eight groups of six).",
                                de: "Ein Wiederherstellungsschlüssel hat 48 Ziffern (acht Gruppen zu sechs).", fr: "Une clé de récupération comporte 48 chiffres (huit groupes de six).",
                                es: "Una clave de recuperación tiene 48 dígitos (ocho grupos de seis).", pt: "Uma chave de recuperação tem 48 dígitos (oito grupos de seis).",
                                ja: "回復キーは 48 桁（6 桁 × 8 グループ）です。", zh: "恢复密钥为 48 位数字（8 组，每组 6 位）。", tw: "復原金鑰為 48 位數字（8 組，每組 6 位）。");
                            MessageBoxW(d, w(msg).as_ptr(), w("BitLocker").as_ptr(), MB_ICONWARNING);
                            SetFocus(GetDlgItem(d, ID_SECRET));
                            return 1;
                        };
                        st.typed = Some(key);
                    } else {
                        st.typed = Some(typed);
                    }
                    EndDialog(d, 1);
                }
                2 => { EndDialog(d, 0); } // IDCANCEL
                ID_SECRET if (wp >> 16) & 0xFFFF == EN_CHANGE => { // typing or pasting into the recovery key field
                    if (*(GetWindowLongPtrW(d, GWLP_USERDATA) as *const Ask)).mode != Mode::Recovery { return 0; }
                    let field = GetDlgItem(d, ID_SECRET);
                    let mut buf = [0u16; 512];
                    let n = GetWindowTextW(field, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                    let typed = String::from_utf16_lossy(&buf[..n]);
                    let shown = format_recovery_input(&typed);
                    if shown != typed { // set only a changed text: setting it fires EN_CHANGE again, which then finds nothing to do
                        let (mut from, mut to) = (0u32, 0u32);
                        SendMessageW(field, EM_GETSEL, &mut from as *mut u32 as usize, &mut to as *mut u32 as isize);
                        let digits = buf[..n].iter().take(to as usize).filter(|&&c| (b'0' as u16..=b'9' as u16).contains(&c)).count();
                        SetWindowTextW(field, w(&shown).as_ptr());
                        let caret = caret_after(&shown, digits);
                        SendMessageW(field, EM_SETSEL, caret, caret as isize);
                    }
                    buf.fill(0);
                    EnableWindow(GetDlgItem(d, 1), normalize_recovery(&shown).is_some() as i32); // Unlock waits for all 48 digits
                }
                ID_SWITCH => { EndDialog(d, SWITCHED); }
                ID_QR => show_qr(d),
                _ => return 0,
            }
            1
        }
        _ => 0,
    }
}
/// The QR code of the recovery key address, in a box of its own, so a phone can open it.
fn show_qr(parent: HWND) {
    let Some(code) = qr::encode(RECOVERY_URL) else { return };
    let tpl = qr_template();
    themed(|| unsafe { DialogBoxIndirectParamW(GetModuleHandleW(ptr::null()), tpl.as_ptr() as *const DLGTEMPLATE, parent, Some(qr_proc), &code as *const qr::Qr as isize) });
}unsafe extern "system" fn qr_proc(d: HWND, m: u32, wp: usize, lp: isize) -> isize {
    use windows_sys::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT};
    if let Some(r) = colours(m, wp) { return r; }
    match m {
        WM_INITDIALOG => { theme_window(d); SetWindowLongPtrW(d, GWLP_USERDATA, lp); 0 }
        WM_PAINT => {
            let code = &*(GetWindowLongPtrW(d, GWLP_USERDATA) as *const qr::Qr);
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(d, &mut ps);
            let mut area = RECT { left: 10, top: 8, right: 140, bottom: 138 }; // dialog units
            MapDialogRect(d, &mut area);
            let (side, quiet) = (area.right - area.left, 4);
            let cell = (side / (code.size as i32 + 2 * quiet)).max(1);
            let full = cell * (code.size as i32 + 2 * quiet);
            let (x0, y0) = (area.left + (side - full) / 2, area.top);
            let (white, black) = (CreateSolidBrush(0x00FF_FFFF), CreateSolidBrush(0));
            FillRect(dc, &RECT { left: x0, top: y0, right: x0 + full, bottom: y0 + full }, white);
            for y in 0..code.size {
                for x in 0..code.size {
                    if !code.dark(x, y) { continue; }
                    let (px, py) = (x0 + (x as i32 + quiet) * cell, y0 + (y as i32 + quiet) * cell);
                    FillRect(dc, &RECT { left: px, top: py, right: px + cell, bottom: py + cell }, black);
                }
            }
            DeleteObject(white);
            DeleteObject(black);
            EndPaint(d, &ps);
            1
        }
        WM_COMMAND if matches!(wp & 0xFFFF, 1 | 2) => { EndDialog(d, 0); 1 }
        _ => 0,
    }
}// ---------- the look: the bar's palette, light or dark ----------
thread_local! { static BRUSHES: std::cell::Cell<(isize, isize)> = const { std::cell::Cell::new((0, 0)) }; } // dialog background, field background
/// Runs a modal box with brushes in the palette of the bar (and gives them back after it); boxes inside boxes each get their own.
fn themed<R>(f: impl FnOnce() -> R) -> R {
    use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject};
    let mine = unsafe { (CreateSolidBrush(ui::pal().bg) as isize, CreateSolidBrush(ui::pill()) as isize) };
    let before = BRUSHES.replace(mine);
    let r = f();
    BRUSHES.set(before);
    unsafe { DeleteObject(mine.0 as _); DeleteObject(mine.1 as _); }
    r
}
/// The reply to the colour messages of a box's controls (None: not one): text and backgrounds of the palette.
unsafe fn colours(m: u32, dc: usize) -> Option<isize> {
    use windows_sys::Win32::Graphics::Gdi::{SetBkColor, SetTextColor};
    let (bg, field) = BRUSHES.get();
    if bg == 0 || !matches!(m, WM_CTLCOLORDLG | WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN) { return None; }
    let edit = m == WM_CTLCOLOREDIT;
    SetTextColor(dc as _, ui::pal().text);
    SetBkColor(dc as _, if edit { ui::pill() } else { ui::pal().bg });
    Some(if edit { field } else { bg })
}
/// The title bar in the bar's colours, and Windows' dark look for the buttons and the field on a dark style.
unsafe fn theme_window(d: HWND) {
    ui::dark_title(d);
    if winrust_common::style::style().light() { return; }
    let mut c = GetWindow(d, GW_CHILD);
    while !c.is_null() {
        windows_sys::Win32::UI::Controls::SetWindowTheme(c, w("DarkMode_Explorer").as_ptr(), ptr::null());
        c = GetWindow(c, GW_HWNDNEXT);
    }
}
/// One control of a dialog template.
struct Item { style: u32, class: u16, caption: String, rect: [u16; 4], id: u16 }
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const BS_DEFPUSHBUTTON: u32 = 1;
const CLASS_BUTTON: u16 = 0x0080;
const CLASS_EDIT: u16 = 0x0081;
const CLASS_STATIC: u16 = 0x0082;
/// A dialog template in memory (DWORD aligned, as DialogBoxIndirectParam wants), centred, in the Segoe UI 9 font.
fn build(title: &str, size: [u16; 2], items: &[Item]) -> Vec<u32> {
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_CAPTION: u32 = 0x00C0_0000;
    const WS_SYSMENU: u32 = 0x0008_0000;
    const DS_MODALFRAME: u32 = 0x80;
    const DS_SETFONT: u32 = 0x40;
    const DS_CENTER: u32 = 0x0800;
    fn u32le(v: &mut Vec<u16>, x: u32) { v.push(x as u16); v.push((x >> 16) as u16); }
    fn text(v: &mut Vec<u16>, s: &str) { v.extend(s.encode_utf16()); v.push(0); }
    fn align(v: &mut Vec<u16>) { if v.len() % 2 == 1 { v.push(0); } }
    let mut v: Vec<u16> = Vec::new();
    u32le(&mut v, WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_SETFONT | DS_CENTER);
    u32le(&mut v, 0);
    v.extend([items.len() as u16, 0, 0, size[0], size[1]]); // items, x, y, cx, cy (dialog units)
    v.extend([0u16, 0]); // no menu, default class
    text(&mut v, title);
    v.push(9); // point size
    text(&mut v, "Segoe UI");
    for it in items {
        align(&mut v);
        u32le(&mut v, it.style | WS_CHILD | WS_VISIBLE);
        u32le(&mut v, 0);
        v.extend(it.rect);
        v.push(it.id);
        v.extend([0xFFFFu16, it.class]);
        text(&mut v, &it.caption);
        v.push(0); // no creation data
    }
    align(&mut v);
    v.chunks(2).map(|c| c[0] as u32 | (c[1] as u32) << 16).collect()
}
fn item(style: u32, class: u16, caption: &str, rect: [u16; 4], id: i32) -> Item { Item { style, class, caption: caption.into(), rect, id: id as u16 } }
/// The unlock box. Password: prompt, field, the change-over button. Recovery key: prompt, key ID, field, the hint with the QR
/// button, the change-over button. Then Unlock and Cancel.
fn template(mode: Mode, switch: bool) -> Vec<u32> {
    const WS_BORDER: u32 = 0x0080_0000;
    const ES_PASSWORD: u32 = 0x20;
    const ES_AUTOHSCROLL: u32 = 0x80;
    let mut items = vec![item(0, CLASS_STATIC, "", [10, 8, 200, 24], ID_PROMPT)];
    let mut y = 36;
    if mode == Mode::Recovery {
        items.push(item(0, CLASS_STATIC, "", [10, 34, 200, 10], ID_KEYID));
        y = 48;
    }
    let style = if mode == Mode::Password { WS_TABSTOP | WS_BORDER | ES_PASSWORD | ES_AUTOHSCROLL } else { WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL };
    items.push(item(style, CLASS_EDIT, "", [10, y, 200, 14], ID_SECRET));
    y += 22;
    if mode == Mode::Recovery {
        let hint = tf!("Ключ восстановления BitLocker можно найти на {} .", "You may find your BitLocker Recovery Key on {} .", de: "Ihren BitLocker-Wiederherstellungsschlüssel finden Sie unter {} .",
            fr: "Vous pouvez trouver votre clé de récupération BitLocker sur {} .", es: "Puede encontrar su clave de recuperación de BitLocker en {} .", pt: "Você pode encontrar sua chave de recuperação do BitLocker em {} .",
            ja: "BitLocker 回復キーは {} で確認できます。", zh: "您可以在 {} 找到 BitLocker 恢复密钥。", tw: "您可以在 {} 找到 BitLocker 復原金鑰。", RECOVERY_URL);
        items.push(item(0, CLASS_STATIC, &hint, [10, y, 150, 20], ID_HELP));
        items.push(item(WS_TABSTOP, CLASS_BUTTON, "QR", [166, y, 44, 14], ID_QR));
        y += 26;
    }
    if switch {
        let label = if mode == Mode::Password {
            t!("Ввести ключ восстановления", "Use recovery key", de: "Wiederherstellungsschlüssel verwenden", fr: "Utiliser la clé de récupération", es: "Usar la clave de recuperación", pt: "Usar a chave de recuperação", ja: "回復キーを使用", zh: "使用恢复密钥", tw: "使用復原金鑰")
        } else {
            t!("Ввести пароль", "Use password", de: "Kennwort verwenden", fr: "Utiliser le mot de passe", es: "Usar la contraseña", pt: "Usar a senha", ja: "パスワードを使用", zh: "使用密码", tw: "使用密碼")
        };
        items.push(item(WS_TABSTOP, CLASS_BUTTON, label, [10, y, 130, 14], ID_SWITCH));
        y += 22;
    }
    items.push(item(WS_TABSTOP | BS_DEFPUSHBUTTON, CLASS_BUTTON, t!("Разблокировать", "Unlock", de: "Entsperren", fr: "Déverrouiller", es: "Desbloquear", pt: "Desbloquear", ja: "ロック解除", zh: "解锁", tw: "解鎖"), [100, y, 52, 16], 1));
    items.push(item(WS_TABSTOP, CLASS_BUTTON, t!("Отмена", "Cancel", de: "Abbrechen", fr: "Annuler", es: "Cancelar", pt: "Cancelar", ja: "キャンセル", zh: "取消", tw: "取消"), [158, y, 52, 16], 2));
    build("BitLocker", [220, y + 24], &items)
}/// The QR box: the code is painted by qr_proc in the upper part, a line of text and OK below.
fn qr_template() -> Vec<u32> {
    let caption = tf!("Наведите камеру телефона, чтобы открыть {}", "Scan with your phone to open {}", de: "Mit dem Handy scannen, um {} zu öffnen", fr: "Scannez avec votre téléphone pour ouvrir {}",
        es: "Escanee con su teléfono para abrir {}", pt: "Escaneie com o telefone para abrir {}", ja: "スマートフォンでスキャンして {} を開く", zh: "用手机扫描以打开 {}", tw: "用手機掃描以開啟 {}", RECOVERY_URL);
    build(t!("Ключ восстановления", "Recovery key", de: "Wiederherstellungsschlüssel", fr: "Clé de récupération", es: "Clave de recuperación", pt: "Chave de recuperação", ja: "回復キー", zh: "恢复密钥", tw: "復原金鑰"), [150, 190], &[
        item(0, CLASS_STATIC, &caption, [10, 142, 130, 24], 105),
        item(WS_TABSTOP | BS_DEFPUSHBUTTON, CLASS_BUTTON, "OK", [49, 170, 52, 14], 1),
    ])
}#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_bitlocker_error_means_locked() {
        assert!(is_locked_code(0x8031_0000));
        assert!(!is_locked_code(5) && !is_locked_code(21) && !is_locked_code(0));
    }
    #[test]
    fn recovery_key_is_eight_groups_of_six_digits() {
        let key = "111111-222222-333333-444444-555555-666666-777777-888888";
        assert_eq!(classify(&format!(" {key}\n")), Secret::Recovery(key.into()));
        assert!(matches!(classify("111111-222222-333333"), Secret::Password(_)));
        assert!(matches!(classify("11111a-222222-333333-444444-555555-666666-777777-888888"), Secret::Password(_)));
        assert_eq!(classify(" pass word "), Secret::Password(" pass word ".into())); // a password is kept as typed
    }
    #[test]
    fn password_is_hex_of_utf8() {
        assert_eq!(hex("aZ9"), "615a39");
        assert_eq!(hex("\u{43f}"), "d0bf");
        assert_eq!(hex(""), "");
    }
    #[test]
    fn script_names_the_drive_and_never_the_password() {
        let s = password_script('E');
        assert!(s.contains("-MountPoint 'E:'") && s.contains("[Console]::In.ReadLine()"));
        assert!(!s.contains('"'), "a double quote would be re-escaped by the command line");
    }
    #[test]
    fn tool_message_keeps_the_last_lines() {
        assert_eq!(tool_message("\n a \n b\n c\n d\n", Some(1)), "b c d");
        assert_eq!(tool_message("  \n", Some(3)), "exit code 3");
        assert!(tool_message(&"x".repeat(400), None).chars().count() <= 301);
    }
    #[test]
    fn unlocked_drives_are_remembered_by_letter() {
        remember_unlocked('e');
        assert!(was_unlocked('E') && !was_unlocked('F') && !was_unlocked('1'));
        forget('E');
        assert!(!was_unlocked('e'));
    }
    #[test]
    fn prompt_is_a_line_ending_in_a_colon() {
        assert!(is_prompt("Type the password to unlock this volume: "));
        assert!(is_prompt("\u{8f93}\u{5165}\u{5bc6}\u{7801}\u{ff1a}"));
        assert!(!is_prompt("Copyright (C) Microsoft Corporation. All rights reserved.") && !is_prompt(""));
    }
    #[test]
    fn typing_is_down_and_up_per_character_then_enter() {
        let ev = key_events("a\u{43f}");
        assert_eq!(ev.len(), 6);
        let (down, up) = unsafe { (ev[0].Event.KeyEvent, ev[1].Event.KeyEvent) };
        assert!(down.bKeyDown != 0 && up.bKeyDown == 0);
        assert_eq!(unsafe { ev[2].Event.KeyEvent.uChar.UnicodeChar }, 0x43f);
        assert_eq!(unsafe { ev[4].Event.KeyEvent.uChar.UnicodeChar }, 0x0D);
    }
    #[test]
    fn templates_count_their_items() {
        let count = |t: Vec<u32>| t[2] & 0xFFFF;
        assert_eq!(count(template(Mode::Password, false)), 4); // prompt, field, Unlock, Cancel
        assert_eq!(count(template(Mode::Password, true)), 5);
        assert_eq!(count(template(Mode::Recovery, true)), 8); // + key ID, hint, QR, change-over
        assert_eq!(count(qr_template()), 2);
    }
    #[test]
    fn the_box_starts_where_a_way_in_exists() {
        let p = |recovery: &[&str], password, known| Protectors { recovery: recovery.iter().map(|s| s.to_string()).collect(), password, known };
        assert!(p(&["id"], false, true).starts_with_recovery() && !p(&["id"], false, true).can_switch());
        assert!(!p(&["id"], true, true).starts_with_recovery() && p(&["id"], true, true).can_switch());
        assert!(!p(&[], true, true).can_switch() && !p(&[], true, true).starts_with_recovery());
        assert!(!p(&[], false, false).starts_with_recovery() && p(&[], false, false).can_switch()); // unreadable: both offered
    }
    #[test]
    fn the_field_groups_digits_by_six_and_drops_the_rest() {
        assert_eq!(format_recovery_input(""), "");
        assert_eq!(format_recovery_input("123456"), "123456"); // no hyphen until a digit follows
        assert_eq!(format_recovery_input("1234567"), "123456-7");
        assert_eq!(format_recovery_input("12a3-4 5b6c7"), "123456-7");
        assert_eq!(format_recovery_input(&"9".repeat(60)), ["999999"; 8].join("-"));
        assert_eq!(format_recovery_input("\u{FF11}\u{0661}x"), ""); // only ASCII digits count
        assert_eq!(caret_after("123456-7", 7), 8);
        assert_eq!(caret_after("123456-7", 6), 6);
        assert_eq!(caret_after("123456-7", 0), 0);
        assert_eq!(caret_after("123456", 9), 6);
    }
    #[test]
    fn a_recovery_key_may_be_typed_without_dashes() {
        let key = "111111-222222-333333-444444-555555-666666-777777-888888";
        assert_eq!(normalize_recovery(key).as_deref(), Some(key));
        assert_eq!(normalize_recovery(" 111111222222333333444444555555666666777777888888 ").as_deref(), Some(key));
        assert_eq!(normalize_recovery("111111 222222 333333 444444 555555 666666 777777 888888").as_deref(), Some(key));
        assert_eq!(normalize_recovery("1111"), None);
        assert_eq!(normalize_recovery(&format!("{key}9")), None);
        assert_eq!(normalize_recovery(&key.replace('1', "x")), None);
    }    /// A metadata block with one recovery password protector (id 01..10), one password protector and a TPM one.
    fn block() -> Vec<u8> {
        let mut b = vec![0u8; 64];
        b[..8].copy_from_slice(FVE_SIGNATURE);
        let mut head = vec![0u8; 48];
        head[8..12].copy_from_slice(&48u32.to_le_bytes());
        let entry = |id: u8, kind: u16| {
            let mut e = vec![0u8; 8 + 28];
            e[..2].copy_from_slice(&36u16.to_le_bytes());
            e[2..4].copy_from_slice(&2u16.to_le_bytes());
            e[4..6].copy_from_slice(&8u16.to_le_bytes());
            for (i, x) in e[8..24].iter_mut().enumerate() { *x = id + i as u8; }
            e[34..36].copy_from_slice(&kind.to_le_bytes());
            e
        };
        let mut body = [entry(0x20, 0x2000), entry(1, PROTECTOR_RECOVERY_PASSWORD), entry(0x30, 0x0100)].concat();
        body.extend([0u8; 8]); // a stray end
        let total = (48 + body.len()) as u32;
        head[..4].copy_from_slice(&total.to_le_bytes());
        b.extend(head);
        b.extend(body);
        b
    }
    #[test]
    fn the_recovery_protector_gives_the_key_id() {
        let found = protectors(&block());
        assert_eq!(found.recovery, ["04030201-0605-0807-090A-0B0C0D0E0F10"]);
        assert!(found.password && found.known);
        assert!(!protectors(&[0u8; 200]).known && protectors(&block()[..100]).recovery.is_empty());
    }
    #[test]
    fn the_volume_header_points_at_the_metadata() {
        let mut boot = vec![0u8; 512];
        assert!(metadata_offsets(&boot).is_empty()); // not BitLocker
        boot[3..11].copy_from_slice(FVE_SIGNATURE);
        boot[0xB0..0xB8].copy_from_slice(&0x4000u64.to_le_bytes());
        boot[0xC0..0xC8].copy_from_slice(&0x9000u64.to_le_bytes());
        assert_eq!(metadata_offsets(&boot), [0x4000, 0x9000]);
    }
}