//! topbar: Dynamic Island media watcher, notifications, and HUD announcements.

use super::*;

/// Creates the window once (on the bar's thread) and shows or hides it for the setting. Safe to call any time.
pub(crate) unsafe fn update() {
    if ST.with_borrow(|s| s.hwnd.is_null()) {
        if !on() {
            return; // nothing to make until it is switched on
        }
        let hi = GetModuleHandleW(null());
        let class = wide(CLASS);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() });
        // click-through until it is opened: at rest and while it shows a change it must never take a click
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let h = CreateWindowExW(ex, class.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
        if h.is_null() {
            return;
        }
        let start = if winrust_common::motion::enabled() {
            (NUB.0 * 0.5, 2.0) // grows in from a dot
        } else {
            dims(target(false, false, rest_mode(), false, covered(), false), false, false)
        };
        ST.with_borrow_mut(|s| {
            s.hwnd = h;
            HWND_ISL.store(h as isize, Relaxed);
            (s.w, s.h) = start;
        });
    }
    poll_media();
    watch_media();
    let h = ST.with_borrow_mut(|s| {
        s.dirty = true;
        s.hwnd
    });
    SetTimer(h, TIMER, FRAME_MS, None); // step() fades it in or out and slows the timer when it rests
}

/// Reads the media session on a worker thread (WinRT calls wait); one at a time.
pub(super) fn poll_media() {
    if POLLING.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        crate::quick::read_media();
        POLLING.store(false, Relaxed);
    });
}

/// Windows' media events: a new track, play / pause, or another player taking over are read and shown at once
/// (the poll alone showed them up to a second and a half late). The handlers run on WinRT's threads.
pub(super) fn watch_media() {
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if WATCHING.swap(true, Relaxed) {
        return;
    }
    std::thread::spawn(|| {
        use windows::Foundation::TypedEventHandler;
        use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager};
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let Ok(mgr) = Manager::RequestAsync().and_then(|a| a.join()) else {
            WATCHING.store(false, Relaxed);
            return; // the poll still works
        };
        fn refresh() {
            crate::quick::read_media();
            let h = HWND_ISL.load(Relaxed) as HWND;
            if !h.is_null() {
                unsafe { PostMessageW(h, WM_MEDIA, 0, 0) };
            }
        }
        // the session whose events we hear, with its two tokens; swapped when another player becomes current
        static CUR: std::sync::Mutex<Option<(Session, i64, i64)>> = std::sync::Mutex::new(None);
        fn hook(m: &Manager) {
            let mut cur = CUR.lock().unwrap();
            if let Some((old, a, b)) = cur.take() {
                let _ = old.RemoveMediaPropertiesChanged(a);
                let _ = old.RemovePlaybackInfoChanged(b);
            }
            if let Some(s) = crate::quick::preferred_session(m) {
                let a = s.MediaPropertiesChanged(&TypedEventHandler::new(|_, _| {
                    refresh();
                    Ok(())
                }));
                let b = s.PlaybackInfoChanged(&TypedEventHandler::new(|_, _| {
                    refresh();
                    Ok(())
                }));
                *cur = Some((s, a.unwrap_or(0), b.unwrap_or(0)));
            }
        }
        hook(&mgr);
        let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(|m: windows::core::Ref<Manager>, _| {
            if let Some(m) = m.as_ref() {
                hook(m);
            }
            refresh();
            Ok(())
        }));
        loop {
            std::thread::park(); // keeps the manager, and with it the subscription, alive
            let _ = &mgr;
        }
    });
}

/// A maximized window is under the island (on this screen, in front). Our own menus and the bar do not count:
/// the answer stays what it was while one of them has the focus.
pub(super) unsafe fn covered() -> bool {
    thread_local! { static LAST: Cell<bool> = const { Cell::new(false) }; }
    let fg = GetForegroundWindow();
    let mut pid = 0;
    GetWindowThreadProcessId(fg, &mut pid);
    if fg.is_null() || pid == std::process::id() {
        return LAST.get();
    }
    let mut r: RECT = zeroed();
    GetWindowRect(fg, &mut r);
    let cx = crate::barmon::left() + crate::barmon::width() / 2;
    let v = IsZoomed(fg) != 0 && r.left <= cx && r.right > cx && r.top <= top_y() && r.bottom > top_y() + sc(16);
    LAST.set(v);
    v
}

/// A line the island shows for a few seconds. Does nothing while the island, or its showing of changes, is off,
/// and on any thread but the bar's.
pub(super) fn announce(glyph: &'static str, text: &str, ms: u64) {
    if !hud_on() {
        return;
    }
    let h = ST.with_borrow_mut(|s| {
        if !s.hwnd.is_null() {
            s.flash(glyph, text.to_string(), -1, ms);
        }
        s.hwnd
    });
    if !h.is_null() {
        unsafe { SetTimer(h, TIMER, FRAME_MS, None) };
    }
}

/// A reminder fell due.
pub(crate) fn remind(text: &str) {
    announce(G_BELL, text, 6000);
}

/// A notification came in (the bar shows them itself when Explorer is not there to).
pub(crate) fn note(app: &str, text: &str) {
    let line = if text.is_empty() { app.to_string() } else { format!("{app}: {}", text.lines().next().unwrap_or("")) };
    announce(G_BELL, &line, 4000);
}

/// From the keyboard hook's thread: a volume key (0) or a lock key went down.
pub(crate) fn keys(kind: usize) {
    let h = HWND_ISL.load(Relaxed) as HWND;
    if !h.is_null() {
        unsafe { PostMessageW(h, WM_KEYS, kind, 0) };
    }
}

pub(super) fn vol_glyph(pct: i32) -> &'static str {
    match pct {
        0 => "\u{E992}",
        1..=33 => "\u{E993}",
        34..=66 => "\u{E994}",
        _ => "\u{E995}",
    }
}
