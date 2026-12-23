//! Custom runtime diagnostics for rust-explorer: panic and native-crash breadcrumbs, and a resilient message pump.
//! Kept apart from upstream `main.rs`; the upstream entry point only calls `install()` and `next_message()`.

use super::*;

static NATIVE_CRASH_LOG_PATH: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();

/// Writes the exception code/address without touching the (possibly corrupted) heap beyond one open+write.
fn push_utf16(buf: &mut [u16], n: &mut usize, s: &str) {
    for c in s.encode_utf16() { if *n < buf.len() { buf[*n] = c; *n += 1; } }
}

fn push_hex(buf: &mut [u16], n: &mut usize, v: usize) {
    let mut started = false;
    for shift in (0..64).step_by(4).rev() {
        let d = ((v >> shift) & 0xF) as u16;
        if d != 0 || started || shift == 0 { if *n < buf.len() { buf[*n] = b"0123456789ABCDEF"[d as usize] as u16; *n += 1; } started = true; }
    }
}

unsafe extern "system" fn native_crash_log(ei: *const windows::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
    unsafe {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, WriteFile, FILE_APPEND_DATA, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_ALWAYS};
    let Some(path) = NATIVE_CRASH_LOG_PATH.get() else { return 1 };
    let (mut code, mut addr) = (0usize, 0usize);
    if !ei.is_null() {
        let er = (*ei).ExceptionRecord;
        if !er.is_null() { code = (*er).ExceptionCode.0 as usize; addr = (*er).ExceptionAddress as usize; }
    }
    let base = GetModuleHandleW(std::ptr::null()) as usize;
    let mut buf = [0u16; 160]; let mut n = 0usize;
    push_utf16(&mut buf, &mut n, "NATIVE CRASH code=0x");
    push_hex(&mut buf, &mut n, code);
    push_utf16(&mut buf, &mut n, " addr=0x");
    push_hex(&mut buf, &mut n, addr);
    push_utf16(&mut buf, &mut n, " exe_offset=0x");
    push_hex(&mut buf, &mut n, addr.wrapping_sub(base));
    push_utf16(&mut buf, &mut n, "\r\n");
    let f = CreateFileW(windows::core::PCWSTR(path.as_ptr()), FILE_APPEND_DATA.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_ALWAYS, windows::Win32::Storage::FileSystem::FILE_FLAG_WRITE_THROUGH, None).unwrap_or_else(|_| HANDLE::default());
    if !f.is_invalid() {
        let bytes = std::slice::from_raw_parts(buf.as_ptr() as *const u8, n * 2);
        let mut written = 0u32;
        let _ = WriteFile(f, Some(bytes), Some(&mut written), None);
        let _ = CloseHandle(f);
    }
    windows::Win32::System::Diagnostics::Debug::EXCEPTION_CONTINUE_SEARCH
    }
}

/// Guarantees the log directory exists before any hook is installed: a crash handler cannot create a directory tree
/// safely on a corrupted or exhausted heap, so the eager setup happens here, on the normal startup path.
fn ensure_log_dir(dir: &Path) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    Some(dir.to_path_buf())
}

fn prepare_log_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    ensure_log_dir(&PathBuf::from(appdata).join("WinRust"))
}

/// Installs the panic and native-crash breadcrumb hooks. Call once at the start of `main`.
pub(super) fn install() {
    // Prepare `%APPDATA%\WinRust` first, including on a fresh profile where the application directory does not exist
    // yet. If it cannot be prepared, the panic hook stays a no-op for the file and the native filter is not registered.
    let log_dir = prepare_log_dir();
    let panic_log = log_dir.as_ref().map(|dir| dir.join("panic.log"));
    // panic = abort in this workspace: without a hook the message dies with the process and a crash in a window proc
    // would be undiagnosable (WER is disabled by the debloat plugin)
    std::panic::set_hook(Box::new(move |info| {
        let Some(path) = panic_log.as_ref() else { return };
        let msg = if let Some(s) = info.payload().downcast_ref::<&str>() { s.to_string() }
            else if let Some(s) = info.payload().downcast_ref::<String>() { s.clone() } else { "panic".into() };
        let bt = std::backtrace::Backtrace::capture().to_string();
        let line = format!("{} panic at {}: {}\nbacktrace:\n{}\n----\n", std::env::var("RX_PANIC_TAG").unwrap_or_default(), info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default(), msg, bt);
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) { let _ = f.write_all(line.as_bytes()); }
    }));
    // native crashes (access violations in unsafe code) skip the Rust panic hook: record code + address relative to
    // this exe, then keep the normal crash flow
    if let Some(dir) = log_dir {
        let mut path: Vec<u16> = dir.join("native-crash.log").to_string_lossy().encode_utf16().collect();
        path.push(0); // CreateFileW expects a NUL-terminated path
        let _ = NATIVE_CRASH_LOG_PATH.set(path);
        unsafe {
            windows::Win32::System::Diagnostics::Debug::SetUnhandledExceptionFilter(Some(native_crash_log));
        }
    }
}

/// Waits for the next message. `GetMessageW` returns -1 on ERROR (e.g. while owned windows are created/destroyed
/// around a drag): ending the loop on it silently killed the whole desktop. Only WM_QUIT (0) ends the program;
/// errors back off briefly so a persistent failure cannot spin the CPU.
pub(super) fn next_message(msg: &mut MSG) -> bool {
    loop {
        let got = unsafe { GetMessageW(msg, 0 as _, 0, 0) };
        if got > 0 { return true; }
        if got == 0 { return false; }
        unsafe { windows_sys::Win32::System::Threading::Sleep(16) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_log_directory_is_created_before_a_crash_can_need_it() {
        let base = std::env::temp_dir().join(format!("winrust-runtime-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("WinRust");
        assert!(!dir.exists());
        assert_eq!(ensure_log_dir(&dir), Some(dir.clone()));
        assert!(dir.is_dir());
        // An existing directory is accepted, so repeated startup and an existing profile keep working.
        assert_eq!(ensure_log_dir(&dir), Some(dir.clone()));
        // The directory can now accept the actual log file opened by the hooks.
        assert!(std::fs::File::create(dir.join("panic.log")).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }
}
