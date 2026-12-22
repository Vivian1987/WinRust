//! Per-surface glass cache types and animated glass cross-fade timer.

use super::*;
use super::capture::{Area, CACHE};
use super::tilt_fill::TILT;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Key {
    pub(super) serial: u64,
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) radius: i32,
    pub(super) mat: u8,
    pub(super) tint: u8,
    pub(super) clarity: u8,
    pub(super) light: bool,
    pub(super) gpu: bool,
}

/// What a surface remembers between frames.
#[derive(Default)]
pub(super) struct Cache {
    /// The screen copy: its rectangle on screen and its pixels (BGRA), and a number that changes with every copy.
    pub(super) cap: Area,
    pub(super) cap_px: Vec<u32>,
    pub(super) serial: u64,
    /// The copy is out of date (the dock: something moved behind it).
    pub(super) stale: bool,
    /// A frame of this window is on screen (so a new copy has to leave the window out).
    pub(super) shown: bool,
    /// The finished surface: what it was made from, its pixels (premultiplied BGRA, corners cut) and, per row,
    /// where the fully solid pixels start and end.
    pub(super) key: Key,
    pub(super) baked: Vec<u32>,
    pub(super) spans: Vec<(i32, i32)>,
    /// A surface that stays (the dock) goes over to new glass in a moment (see fade.rs). `last`: the frame painted
    /// last, kept only for a surface `present` shows; `was`: the glass that frame was painted over, kept from when
    /// the glass is made anew until the next frame; `fade`: the way under way.
    pub(super) live: bool,
    pub(super) last: Vec<u32>,
    pub(super) was: Vec<u32>,
    pub(super) fade: Option<Fade>,
}

/// A frame on its way to `Cache::last`: where it comes from, since when, and a picture of its own to show the steps
/// with (a paint's picture is gone when the paint is over).
pub(super) struct Fade {
    pub(super) from: Vec<u32>,
    pub(super) t0: std::time::Instant,
    pub(super) ms: u32,
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) dc: HDC,
    pub(super) bmp: HBITMAP,
    pub(super) old: HGDIOBJ,
    pub(super) bits: *mut u32,
}

impl Fade {
    fn k(&self) -> u32 {
        crate::fade::part(self.t0.elapsed().as_millis().min(60_000) as u32, self.ms)
    }
}

impl Drop for Fade {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            DeleteDC(self.dc);
            DeleteObject(self.bmp);
        }
    }
}

pub(super) const FADE_TIMER: usize = 0x4C51; // on the surface's own window, with a procedure of its own
const FADE_STEP_MS: u32 = 30;

/// A step of the way of `hwnd`'s frame to its new glass: the two kept frames mixed and shown, nothing painted.
unsafe extern "system" fn fade_step(hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    let leans = TILT.with_borrow(|t| t.hwnd == hwnd as isize && t.k > 0.0);
    let mut wr: RECT = std::mem::zeroed();
    GetWindowRect(hwnd, &mut wr);
    let step = CACHE.with_borrow_mut(|c| {
        let e = c.get_mut(&(hwnd as isize))?;
        let f = e.fade.as_ref()?;
        // Animation effects turned off mid-fade: jump to the final frame instead of
        // freezing on the half-blended one. `mix(.., 256)` writes exactly `e.last`,
        // which the tail below presents once before ending the way.
        let k = if winrust_common::motion::enabled() { f.k() } else { 256 };
        // lying down, or of another size by now (its next paint shows it as it is): the way ends here
        if leans || (f.w, f.h) != (wr.right - wr.left, wr.bottom - wr.top) || e.last.len() != f.from.len() {
            e.fade = None;
            return None;
        }
        crate::fade::mix(&f.from, &e.last, std::slice::from_raw_parts_mut(f.bits, f.from.len()), k);
        Some((f.dc, f.w, f.h, k >= 256))
    });
    let Some((dc, w, h, done)) = step else {
        KillTimer(hwnd, id);
        return;
    };
    let (size, src) = (SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(hwnd, null_mut(), std::ptr::null(), &size, dc, &src, 0, &blend, ULW_ALPHA);
    if done {
        KillTimer(hwnd, id);
        CACHE.with_borrow_mut(|c| {
            if let Some(e) = c.get_mut(&(hwnd as isize)) {
                e.fade = None;
            }
        });
    }
}

/// The frame `present` is about to show, on its way: when the glass under it was made anew the way starts (and the
/// frame on screen is put into `frame`, to be shown once more); painted again on the way, it is shown as far as the
/// way is. Returns whether a way is under way.
pub(super) unsafe fn fade_frame(hwnd: HWND, frame: &mut [u32], w: i32, h: i32, lean: bool) -> bool {
    fade_frame_with(hwnd, frame, w, h, lean, winrust_common::motion::enabled())
}

pub(super) unsafe fn fade_frame_with(hwnd: HWND, frame: &mut [u32], w: i32, h: i32, lean: bool, animate: bool) -> bool {
    let look = winrust_common::style::glass_cfg().look;
    CACHE.with_borrow_mut(|c| {
        let Some(e) = c.get_mut(&(hwnd as isize)) else { return false };
        if !e.live {
            return false;
        }
        if !animate {
            e.was.clear();
            if e.fade.take().is_some() {
                KillTimer(hwnd, FADE_TIMER);
            }
            e.last.clear();
            e.last.extend_from_slice(frame);
            return false;
        }
        let was = std::mem::take(&mut e.was);
        if lean || e.last.len() != frame.len() || e.fade.as_ref().is_some_and(|f| (f.w, f.h) != (w, h)) {
            e.fade = None;
        } else if was.len() == frame.len() && e.baked.len() == frame.len() {
            // new glass under this frame: from what is on screen now
            let from = match &e.fade {
                Some(f) => {
                    let mut shown = vec![0; frame.len()];
                    crate::fade::mix(&f.from, &e.last, &mut shown, f.k());
                    crate::fade::begin(&shown, &e.last, &was, &e.baked, frame)
                }
                None => crate::fade::begin(&e.last, &e.last, &was, &e.baked, frame),
            };
            if from[..] == frame[..] {
                e.fade = None;
            } else if let Some(f) = &mut e.fade {
                (f.from, f.t0, f.ms) = (from, std::time::Instant::now(), crate::fade::length_ms(look));
            } else {
                let screen = GetDC(null_mut());
                let dc = CreateCompatibleDC(screen);
                let (bmp, bits) = crate::mac::dib(screen, w, h);
                ReleaseDC(null_mut(), screen);
                if dc.is_null() || bmp.is_null() || bits.is_null() {
                    if !bmp.is_null() {
                        DeleteObject(bmp);
                    }
                    if !dc.is_null() {
                        DeleteDC(dc);
                    }
                } else {
                    let old = SelectObject(dc, bmp);
                    e.fade = Some(Fade { from, t0: std::time::Instant::now(), ms: crate::fade::length_ms(look), w, h, dc, bmp, old, bits });
                    SetTimer(hwnd, FADE_TIMER, FADE_STEP_MS, Some(fade_step));
                }
            }
        } else if let Some(f) = &mut e.fade {
            crate::fade::carry(&mut f.from, &e.last, frame);
        }
        e.last.clear();
        e.last.extend_from_slice(frame);
        match &e.fade {
            Some(f) => {
                crate::fade::mix(&f.from, &e.last, frame, f.k());
                true
            }
            None => false,
        }
    })
}

