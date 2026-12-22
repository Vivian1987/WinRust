//! Backdrop screen capture, surface cache tracking, tracing, and rounded-corner masking.

use super::*;
use super::fade::{Cache, FADE_TIMER};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Area {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) right: i32,
    pub(super) bottom: i32,
}

thread_local! {
    pub(super) static CACHE: RefCell<HashMap<isize, Cache>> = RefCell::new(HashMap::new());
}
pub(super) static SERIAL: AtomicU64 = AtomicU64::new(1);

/// The screen behind `hwnd` changed: its next frame copies it again.
pub(crate) fn refresh(hwnd: HWND) {
    CACHE.with_borrow_mut(|c| {
        if let Some(e) = c.get_mut(&(hwnd as isize)) {
            e.stale = true;
        }
    });
}

thread_local! { pub(super) static HOME: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) }; }

/// Where the window stands when it is not sliding in or out: the next `base` makes its glass for that place
/// instead of where the window is right now.
pub(crate) fn home(at: Option<(i32, i32)>) {
    HOME.set(at);
}

/// Forgets a window that closed.
pub(crate) fn forget(hwnd: HWND) {
    CACHE.with_borrow_mut(|c| c.remove(&(hwnd as isize)));
    unsafe {
        if IsWindow(hwnd) != 0 {
            KillTimer(hwnd, FADE_TIMER);
        }
    }
}

unsafe fn grab(r: Area) -> Vec<u32> {
    let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
    let sdc = GetDC(null_mut());
    if sdc.is_null() {
        return vec![0; (w * h) as usize];
    }
    let dc = CreateCompatibleDC(sdc);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() };
    let mut bits = null_mut();
    let bmp = CreateDIBSection(sdc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let px = if !dc.is_null() && !bmp.is_null() && !bits.is_null() {
        let old = SelectObject(dc, bmp);
        BitBlt(dc, 0, 0, w, h, sdc, r.left, r.top, SRCCOPY);
        GdiFlush();
        let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
        SelectObject(dc, old);
        px
    } else {
        vec![0; (w * h) as usize]
    };
    if !bmp.is_null() {
        DeleteObject(bmp);
    }
    if !dc.is_null() {
        DeleteDC(dc);
    }
    ReleaseDC(null_mut(), sdc);
    px
}

static ASIDE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// A window no glass sees behind itself (the dock's notch: the dock stands up over it, and would keep its icons as
/// smudges in its glass).
pub(crate) fn aside(hwnd: HWND) {
    ASIDE.store(hwnd as isize, Relaxed);
}

/// Copies the screen for the glass of `hwnd` (`shown`: it is on screen, and is left out), without the window set aside.
pub(super) unsafe fn grab_for(hwnd: HWND, shown: bool, r: Area) -> Vec<u32> {
    let aside = ASIDE.load(Relaxed) as HWND;
    let out = !aside.is_null() && aside != hwnd && IsWindowVisible(aside) != 0;
    if out {
        SetWindowDisplayAffinity(aside, 0x11);
        if !shown {
            windows_sys::Win32::Graphics::Dwm::DwmFlush();
        }
    }
    let px = if shown { grab_behind(hwnd, r) } else { grab(r) };
    if out {
        SetWindowDisplayAffinity(aside, 0);
    }
    px
}

/// Copies the screen behind a window that is on screen: the window is left out of screen copies
/// (WDA_EXCLUDEFROMCAPTURE) for just this copy, so screenshots and screen sharing still show it.
unsafe fn grab_behind(hwnd: HWND, r: Area) -> Vec<u32> {
    SetWindowDisplayAffinity(hwnd, 0x11);
    windows_sys::Win32::Graphics::Dwm::DwmFlush();
    let px = grab(r);
    SetWindowDisplayAffinity(hwnd, 0);
    px
}

/// Timings for tuning: set WINRUST_GLASS_TRACE to a file name and every capture and render is written there.
pub(super) fn trace(what: &str, t0: std::time::Instant, w: i32, h: i32) {
    static F: OnceLock<Option<String>> = OnceLock::new();
    if let Some(f) = F.get_or_init(|| std::env::var("WINRUST_GLASS_TRACE").ok()) {
        use std::io::Write;
        if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            let _ = writeln!(o, "[{:>7.1}] {what} {w}x{h} {:.1} ms", since_start(), t0.elapsed().as_secs_f32() * 1000.0);
        }
    }
}

/// Milliseconds since the first trace line: where the time between two steps went.
fn since_start() -> f32 {
    static T0: OnceLock<std::time::Instant> = OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f32() * 1000.0
}

/// A line in the trace (see `trace`).
pub(crate) fn note(what: &str) {
    static F: OnceLock<Option<String>> = OnceLock::new();
    if let Some(f) = F.get_or_init(|| std::env::var("WINRUST_GLASS_TRACE").ok()) {
        use std::io::Write;
        if let Ok(mut o) = std::fs::OpenOptions::new().create(true).append(true).open(f) {
            let _ = writeln!(o, "[{:>7.1}] {what}", since_start());
        }
    }
}

/// The plain colour of a surface without glass, 0x00RRGGBB.
pub(super) fn flat(mat: Mat, light: bool) -> u32 {
    match (mat, light) {
        (Mat::Bar, true) => 0xECEEF2,
        (Mat::Bar, false) => 0x1E1E22,
        (Mat::Panel, true) => 0xF2F3F6,
        (Mat::Panel, false) => 0x1C1C1F,
        (Mat::Label, true) => 0xFBFBFC,
        (Mat::Label, false) => 0x2C2C30,
    }
}

/// Cuts the rounded corners into an opaque picture: soft edges, alpha premultiplied. Returns the solid span of each row.
pub(super) fn cut(px: &mut [u32], w: i32, h: i32, radius: i32) -> Vec<(i32, i32)> {
    let r = radius.clamp(0, w.min(h) / 2);
    let mut spans = vec![(0, w); h as usize];
    if r == 0 {
        return spans;
    }
    let rf = r as f32;
    for y in 0..h {
        let cy = if y < r { rf } else if y >= h - r { h as f32 - rf } else { continue };
        let py = y as f32 + 0.5;
        let mut first = r;
        for x in 0..r {
            // the same on both sides: the left corner's pixel x mirrors to w - 1 - x
            let fx = x as f32 + 0.5;
            let d = ((fx - rf).powi(2) + (py - cy).powi(2)).sqrt() - rf;
            let a = (0.5 - d).clamp(0.0, 1.0);
            if a >= 1.0 {
                first = first.min(x);
                continue;
            }
            for i in [(y * w + x) as usize, (y * w + w - 1 - x) as usize] {
                let p = px[i];
                let k = |c: u32| ((c & 255) as f32 * a) as u32;
                px[i] = ((a * 255.0) as u32) << 24 | k(p >> 16) << 16 | k(p >> 8) << 8 | k(p);
            }
        }
        spans[y as usize] = (first, w - first);
    }
    spans
}

