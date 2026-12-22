//! Dock tilt/lean animation via DirectComposition, timing spans, and fast rounded-rect software fills.

use super::*;
use super::capture::{CACHE, trace};

pub(super) struct Tilt {
    pub(super) hwnd: isize,
    pub(super) k: f32, // 0 = it stands, 1 = it lies flat
    pub(super) frame: Vec<u32>,
    pub(super) w: i32,
    pub(super) h: i32,
}

thread_local! {
    pub(super) static TILT: RefCell<Tilt> = const { RefCell::new(Tilt { hwnd: 0, k: 0.0, frame: Vec::new(), w: 0, h: 0 }) };
}

/// The dock lies down (`k` towards 1) or stands up (towards 0), turning on its lower edge. The frame on screen is
/// shown again leaning that far, without a paint; frames painted meanwhile lean as well. One window at a time.
pub(crate) unsafe fn tilt(hwnd: HWND, k: f32) {
    let on = winrust_common::motion::enabled();
    let again = TILT.with_borrow_mut(|t| {
        let k = k.clamp(0.0, 1.0);
        let changed = if on { t.hwnd == hwnd as isize && (t.k - k).abs() > 0.0005 } else { t.hwnd == hwnd as isize && t.k != k };
        if t.hwnd != hwnd as isize {
            t.frame.clear();
        }
        (t.hwnd, t.k) = (hwnd as isize, k);
        changed && !t.frame.is_empty()
    });
    if again {
        show_tilted(hwnd);
    }
}

/// The kept frame as it looks turned back on its lower edge: shorter, its far (upper) edge a little narrower, and
/// fading as it comes to lie flat. Two rows of the frame go into one where it is squeezed, so icons do not flicker.
pub(super) unsafe fn show_tilted(hwnd: HWND) {
    TILT.with_borrow(|t| {
        let (w, h) = (t.w, t.h);
        if w <= 0 || h <= 0 || t.frame.len() != (w * h) as usize {
            return;
        }
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let mut bits: *mut std::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bmp);
            let out = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
            out.fill(0);
            // flat it is as tall as the notch that takes its place; the height goes evenly, so it moves from the start
            let hk = ((h as f32 * (1.0 - 0.62 * t.k)).round() as i32).clamp(1, h);
            let narrow = 0.06 * t.k;
            let fade = ((1.0 - crate::smooth(0.3, 1.0, t.k)) * 256.0) as u32;
            let (cx, step) = (w as f32 / 2.0, h as f32 / hk as f32);
            for oy in 0..hk {
                let far = 1.0 - (oy as f32 + 0.5) / hk as f32; // 1 at the upper edge
                let sy = ((oy as f32 * step) as i32).clamp(0, h - 1);
                let sy2 = ((oy as f32 * step + step / 2.0) as i32).clamp(0, h - 1);
                let (a, b) = (&t.frame[(sy * w) as usize..][..w as usize], &t.frame[(sy2 * w) as usize..][..w as usize]);
                let scale = 1.0 - narrow * far;
                let (x0, x1) = ((cx - cx * scale).ceil() as i32, (cx + cx * scale).floor() as i32);
                let row = &mut out[((h - hk + oy) * w) as usize..][..w as usize];
                let mut fx = cx + (x0 as f32 + 0.5 - cx) / scale;
                for o in &mut row[x0.max(0) as usize..x1.min(w) as usize] {
                    let i = (fx as i32).clamp(0, w - 1) as usize;
                    fx += 1.0 / scale;
                    let p = ((a[i] >> 1) & 0x7F7F_7F7F) + ((b[i] >> 1) & 0x7F7F_7F7F);
                    *o = ((((p & 0x00FF_00FF) * fade) >> 8) & 0x00FF_00FF) | (((p >> 8 & 0x00FF_00FF) * fade) & 0xFF00_FF00);
                }
            }
            let mut wr: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut wr);
            let (size, src, dst) = (SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 }, POINT { x: wr.left, y: wr.top });
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, null_mut(), &dst, &size, dc, &src, 0, &blend, ULW_ALPHA);
            SelectObject(dc, old);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
    });
}

/// Makes a window ready for `present`: layered (reset, so an earlier SetLayeredWindowAttributes does not block
/// UpdateLayeredWindow), without DWM's blur, border or rounding.
pub(crate) unsafe fn adopt(hwnd: HWND) {
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let tagged = !GetPropW(hwnd, crate::wide("liquid").as_ptr()).is_null();
    if !tagged || ex & WS_EX_LAYERED as isize == 0 {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        SetPropW(hwnd, crate::wide("liquid").as_ptr(), 1 as _);
        CACHE.with_borrow_mut(|c| {
            if let Some(e) = c.get_mut(&(hwnd as isize)) {
                e.shown = false;
            }
        });
    }
}

/// Undoes `adopt` for the other styles.
pub(crate) unsafe fn release(hwnd: HWND) {
    if !GetPropW(hwnd, crate::wide("liquid").as_ptr()).is_null() {
        RemovePropW(hwnd, crate::wide("liquid").as_ptr());
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        forget(hwnd);
    }
}

/// Times a whole frame for the trace (written when it is dropped).
pub(crate) struct Span(&'static str, std::time::Instant);

impl Span {
    pub(crate) fn new(what: &'static str) -> Span {
        Span(what, std::time::Instant::now())
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        trace(self.0, self.1, 0, 0);
    }
}

// ---------- fast fills ----------
//
// GDI+ fills a rounded rectangle with its software rasteriser: a panel of twenty cards at 300 % scaling spent 50 ms a
// frame there. A glass surface paints into a DIB this program owns, so its rounded fills are written straight into
// the pixels: solid rows as runs, the four corners by distance to the arc.

thread_local! {
    static FRAME: std::cell::Cell<(isize, *mut u32, i32, i32)> = const { std::cell::Cell::new((0, null_mut(), 0, 0)) };
}

/// While it lives, fills on `dc` go straight into `bits` (`w` x `h` BGRA pixels, the DIB selected into `dc`).
pub(crate) struct Frame;

pub(crate) fn frame(dc: HDC, bits: *mut u32, w: i32, h: i32) -> Frame {
    FRAME.set((dc as isize, bits, w, h));
    Frame
}

impl Drop for Frame {
    fn drop(&mut self) {
        FRAME.set((0, null_mut(), 0, 0));
    }
}

#[inline]
fn blend(p: &mut u32, src: [f32; 3], a: f32) {
    if a >= 0.996 {
        *p = 0xFF00_0000 | (src[2] as u32) << 16 | (src[1] as u32) << 8 | src[0] as u32;
    } else if a > 0.003 {
        let d = *p;
        let m = |dc: u32, sc: f32| (dc as f32 + (sc - dc as f32) * a) as u32;
        *p = 0xFF00_0000 | m(d >> 16 & 255, src[2]) << 16 | m(d >> 8 & 255, src[1]) << 8 | m(d & 255, src[0]);
    }
}

/// Fills a rounded rectangle (corner radius `radius`) with COLORREF `c` at opacity `a`, if `dc` draws on a frame of
/// glass. Returns false when it does not: the caller then fills with GDI+.
pub(crate) unsafe fn fill(dc: HDC, x: f32, y: f32, w: f32, h: f32, radius: f32, c: u32, a: f32) -> bool {
    let (fdc, bits, fw, fh) = FRAME.get();
    if fdc != dc as isize || bits.is_null() {
        return false;
    }
    if w <= 0.0 || h <= 0.0 || a <= 0.003 {
        return true;
    }
    GdiFlush();
    let px = std::slice::from_raw_parts_mut(bits, (fw * fh) as usize);
    let (x0, y0, x1, y1) = (x, y, x + w, y + h);
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    let src = [(c >> 16 & 255) as f32, (c >> 8 & 255) as f32, (c & 255) as f32]; // B, G, R
    let (ya, yb) = ((y0.floor() as i32).max(0), (y1.ceil() as i32).min(fh));
    let (xa, xb) = ((x0.floor() as i32).max(0), (x1.ceil() as i32).min(fw));
    if xa >= xb {
        return true;
    }
    for yy in ya..yb {
        let py = yy as f32 + 0.5;
        let cv = ((py + 0.5).min(y1) - (py - 0.5).max(y0)).clamp(0.0, 1.0) * a; // a straight edge through this row
        let dy = if py < y0 + r { y0 + r - py } else if py > y1 - r { py - (y1 - r) } else { 0.0 };
        let row = &mut px[(yy * fw) as usize..((yy + 1) * fw) as usize];
        if dy <= 0.0 || r < 0.5 {
            if cv >= 0.996 {
                row[xa as usize..xb as usize].fill(0xFF00_0000 | (src[2] as u32) << 16 | (src[1] as u32) << 8 | src[0] as u32);
            } else {
                row[xa as usize..xb as usize].iter_mut().for_each(|p| blend(p, src, cv));
            }
            continue;
        }
        // a row through the corners: by distance to the arc at both ends, a run in between
        let (la, rb) = (((x0 + r).ceil() as i32).clamp(xa, xb), ((x1 - r).floor() as i32).clamp(xa, xb));
        for xx in xa..la {
            let dx = x0 + r - (xx as f32 + 0.5);
            let cov = if dx <= 0.0 { 1.0 } else { (0.5 - ((dx * dx + dy * dy).sqrt() - r)).clamp(0.0, 1.0) };
            blend(&mut row[xx as usize], src, cov * a);
        }
        if la < rb {
            if a >= 0.996 {
                row[la as usize..rb as usize].fill(0xFF00_0000 | (src[2] as u32) << 16 | (src[1] as u32) << 8 | src[0] as u32);
            } else {
                row[la as usize..rb as usize].iter_mut().for_each(|p| blend(p, src, a));
            }
        }
        for xx in rb.max(la)..xb {
            let dx = xx as f32 + 0.5 - (x1 - r);
            let cov = if dx <= 0.0 { 1.0 } else { (0.5 - ((dx * dx + dy * dy).sqrt() - r)).clamp(0.0, 1.0) };
            blend(&mut row[xx as usize], src, cov * a);
        }
    }
    true
}

