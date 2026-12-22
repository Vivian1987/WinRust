//! Glass surface baking (`base`), alpha finishing (`finish`), layered presentation (`present`), and PNG dump.

use super::*;
use super::capture::{Area, CACHE, HOME, SERIAL, cut, flat, grab_for, trace};
use super::fade::{Key, fade_frame};
use super::gpu::{FAILS, Job, PAUSED, READY, STATE, TX};
use super::tilt_fill::{TILT, show_tilted};

/// Fills the frame of a surface (`bits`: `w` x `h` BGRA pixels) with its glass: the whole client area is one shape
/// with corners of `radius` px. `live`: the surface stays on screen (the dock), so its screen copy spans the screen's
/// width (the dock's width changes) and is taken again after `refresh`.
pub(crate) unsafe fn base(hwnd: HWND, bits: *mut u32, w: i32, h: i32, radius: i32, mat: Mat, live: bool) {
    if bits.is_null() || w <= 0 || h <= 0 {
        return;
    }
    let frame = std::slice::from_raw_parts_mut(bits, (w * h) as usize);
    let cfg = winrust_common::style::glass_cfg();
    let light = winrust_common::style::mac_light();
    let gpu = cfg.liquid && mat != Mat::Label;
    if gpu {
        warm();
    }
    let id = hwnd as isize;
    let mut wr: RECT = std::mem::zeroed();
    GetWindowRect(hwnd, &mut wr);
    if let Some((x, y)) = HOME.get() {
        (wr.left, wr.top) = (x, y);
    }
    let m = crate::sc(28); // room around the glass: its blur and bend read the backdrop past its edge
    let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
    let (vr, vb) = (vx + GetSystemMetrics(SM_CXVIRTUALSCREEN), vy + GetSystemMetrics(SM_CYVIRTUALSCREEN));
    let scene = Area { left: wr.left - m, top: wr.top - m, right: wr.left + w + m, bottom: wr.top + h + m };
    let need = Area { left: scene.left.max(vx), top: scene.top.max(vy), right: scene.right.min(vr), bottom: scene.bottom.min(vb) };
    let want = if live { Area { left: vx, right: vr, ..need } } else { need };
    let use_gpu = gpu && ready();
    if use_gpu {
        let (have, shown) = CACHE.with_borrow(|c| {
            c.get(&id).map_or((false, false), |e| {
                let covers = !e.cap_px.is_empty() && e.cap.left <= need.left && e.cap.right >= need.right && e.cap.top <= need.top && e.cap.bottom >= need.bottom;
                (covers && !(live && e.stale), e.shown)
            })
        });
        if !have {
            let t0 = std::time::Instant::now();
            let px = grab_for(hwnd, shown, want);
            trace(if shown { "capture-behind" } else { "capture" }, t0, want.right - want.left, want.bottom - want.top);
            CACHE.with_borrow_mut(|c| {
                if c.len() > 12 {
                    c.retain(|&k, _| k == id || IsWindow(k as HWND) != 0);
                }
                let e = c.entry(id).or_default();
                // the same picture as before (nothing moved behind the glass): the glass made from it stands
                if e.cap != want || e.cap_px != px {
                    e.cap = want;
                    e.cap_px = px;
                    e.serial = SERIAL.fetch_add(1, Relaxed);
                }
                e.stale = false;
            });
        }
    }
    CACHE.with_borrow_mut(|c| {
        let e = c.entry(id).or_default();
        e.live = live;
        let key = Key { serial: if use_gpu { e.serial } else { 0 }, x: scene.left, y: scene.top, w, h, radius, mat: mat as u8, tint: cfg.tint, clarity: cfg.clarity, light, gpu: use_gpu };
        if e.key != key || e.baked.len() != frame.len() {
            let t0 = std::time::Instant::now();
            let (sw, sh) = (w + 2 * m, h + 2 * m);
            // The glass is rendered small and stretched: it is a blur, so nothing is lost, and a panel opens in a
            // fraction of the time (a third of the size is a ninth of the pixels to upload, render and read back).
            // The bar is rendered pixel for pixel: its bend and its rim are fine detail. A panel is a deep blur:
            // rendered at half size and stretched it looks the same and opens in a quarter of the time.
            let f = if mat == Mat::Panel && crate::SCALE.get() >= 2.0 { 2 } else { 1 };
            let (lw, lh) = ((sw + f - 1) / f, (sh + f - 1) / f);
            let mut glass = None;
            if use_gpu {
                // the backdrop of the scene, cut from the copy and averaged down (black where it runs off the screen)
                let (cw, ch) = (e.cap.right - e.cap.left, e.cap.bottom - e.cap.top);
                let (ox, oy) = (scene.left - e.cap.left, scene.top - e.cap.top);
                let mut bg = vec![0u8; (lw * lh * 4) as usize];
                for ly in 0..lh {
                    for lx in 0..lw {
                        let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
                        for dy in 0..f {
                            let sy = oy + ly * f + dy;
                            if sy < 0 || sy >= ch {
                                continue;
                            }
                            for dx in 0..f {
                                let sx = ox + lx * f + dx;
                                if sx < 0 || sx >= cw {
                                    continue;
                                }
                                let p = e.cap_px[(sy * cw + sx) as usize];
                                r += p >> 16 & 255;
                                g += p >> 8 & 255;
                                b += p & 255;
                                n += 1;
                            }
                        }
                        let o = ((ly * lw + lx) * 4) as usize;
                        if n > 0 {
                            bg[o] = (r / n) as u8;
                            bg[o + 1] = (g / n) as u8;
                            bg[o + 2] = (b / n) as u8;
                        }
                        bg[o + 3] = 255;
                    }
                }
                let k = 1.0 / f as f32;
                let (reply, got) = sync_channel(1);
                let job = Job { w: lw as u32, h: lh as u32, ppp: crate::SCALE.get().max(0.5) * k, bg, shape: [m as f32 * k, m as f32 * k, w as f32 * k, h as f32 * k, radius as f32 * k], mat, tint: cfg.tint as f32 / 100.0, clarity: cfg.clarity as f32 / 100.0, light };
                let sent = match TX.get().and_then(|t| t.lock().ok()) {
                    Some(t) => match t.try_send((job, reply)) {
                        Ok(()) => true,
                        Err(TrySendError::Disconnected(_)) => {
                            READY.store(false, Relaxed);
                            STATE.store(3, Relaxed);
                            false
                        }
                        Err(TrySendError::Full(_)) => false,
                    },
                    None => false,
                };
                glass = if sent { got.recv_timeout(Duration::from_millis(400)).ok().filter(|px| px.len() == (lw * lh * 4) as usize) } else { None };
                // a busy GPU (4K, capture overlays) misses a few frames: pause and try again, never give up for good (#928)
                if glass.is_some() {
                    FAILS.store(0, Relaxed);
                } else if FAILS.fetch_add(1, Relaxed) >= 2 {
                    FAILS.store(0, Relaxed);
                    PAUSED.store(unsafe { crate::now_ms() } + 30_000, Relaxed);
                }
            }
            let mut baked = vec![0xFF00_0000 | flat(mat, light); frame.len()];
            if let Some(px) = &glass {
                // stretched back, between the four nearest: 8-bit fixed point
                let at = |v: i32, max: i32| {
                    let u = (((v + m) * 2 + 1) * 256 / (2 * f) - 128).clamp(0, (max - 1) * 256);
                    ((u >> 8) as usize, ((u >> 8) + 1).min(max - 1) as usize, (u & 255) as u32)
                };
                let xs: Vec<(usize, usize, u32)> = (0..w).map(|x| at(x, lw)).collect();
                for y in 0..h {
                    let (y0, y1, wy) = at(y, lh);
                    let (r0, r1) = (&px[y0 * lw as usize * 4..(y0 + 1) * lw as usize * 4], &px[y1 * lw as usize * 4..(y1 + 1) * lw as usize * 4]);
                    let dst = &mut baked[(y * w) as usize..((y + 1) * w) as usize];
                    for (d, &(x0, x1, wx)) in dst.iter_mut().zip(&xs) {
                        let ch = |c: usize| {
                            let top = r0[x0 * 4 + c] as u32 * (256 - wx) + r0[x1 * 4 + c] as u32 * wx;
                            let bot = r1[x0 * 4 + c] as u32 * (256 - wx) + r1[x1 * 4 + c] as u32 * wx;
                            (top * (256 - wy) + bot * wy) >> 16
                        };
                        *d = 0xFF00_0000 | ch(0) << 16 | ch(1) << 8 | ch(2);
                    }
                }
            }
            e.spans = cut(&mut baked, w, h, radius);
            // on screen with glass of this size: the frame goes over to the new glass (see `fade_frame`)
            let old = std::mem::replace(&mut e.baked, baked);
            if e.shown && e.was.is_empty() && old.len() == e.last.len() && old.len() == frame.len() {
                e.was = old;
            }
            // a failed render is tried again on the next frame (until the GPU is given up on)
            e.key = if use_gpu && glass.is_none() { Key::default() } else { key };
            trace(if glass.is_some() { "glass" } else { "plain" }, t0, w, h);
        }
        frame.copy_from_slice(&e.baked);
    });
}

/// The alpha of a frame painted over `base` put right (see `present`, which also shows it): for a window that shows
/// its frame itself (the dock's notch, which adds its feet and fades).
pub(crate) unsafe fn finish(hwnd: HWND, bits: *mut u32, w: i32, h: i32) {
    if bits.is_null() || w <= 0 || h <= 0 {
        return;
    }
    GdiFlush();
    let frame = std::slice::from_raw_parts_mut(bits, (w * h) as usize);
    CACHE.with_borrow_mut(|c| {
        let e = c.entry(hwnd as isize).or_default();
        if e.baked.len() == frame.len() && e.spans.len() == h as usize {
            for y in 0..h as usize {
                let (a, b) = e.spans[y];
                let row = &mut frame[y * w as usize..(y + 1) * w as usize];
                let cut = &e.baked[y * w as usize..(y + 1) * w as usize];
                row[..a as usize].copy_from_slice(&cut[..a as usize]);
                row[b as usize..].copy_from_slice(&cut[b as usize..]);
                for p in &mut row[a as usize..b as usize] {
                    *p |= 0xFF00_0000;
                }
            }
        } else {
            frame.iter_mut().for_each(|p| *p |= 0xFF00_0000);
        }
        e.shown = true;
    });
}

/// Shows the frame painted over `base`: GDI leaves alpha at 0 where it drew, so the solid part of each row is made
/// opaque again and the soft corners are put back as they were cut.
pub(crate) unsafe fn present(hwnd: HWND, dc: HDC, bits: *mut u32, w: i32, h: i32) {
    if bits.is_null() || w <= 0 || h <= 0 {
        return;
    }
    let t0 = std::time::Instant::now();
    finish(hwnd, bits, w, h);
    let frame = std::slice::from_raw_parts_mut(bits, (w * h) as usize);
    if let Some(file) = PICTURE.get() {
        picture(file, frame, w, h);
        return; // never handed to Windows: the panel stays unseen and clicks pass through where it would be
    }
    // the dock that lies down and stands up keeps its frame, to lean it without painting again
    let lean = TILT.with_borrow_mut(|t| {
        if t.hwnd != hwnd as isize {
            return 0.0;
        }
        t.frame.clear();
        t.frame.extend_from_slice(frame);
        (t.w, t.h) = (w, h);
        t.k
    });
    fade_frame(hwnd, frame, w, h, lean > 0.0);
    if lean > 0.0 {
        show_tilted(hwnd);
        trace("present", t0, w, h);
        return;
    }
    let mut wr: RECT = std::mem::zeroed();
    GetWindowRect(hwnd, &mut wr);
    let size = SIZE { cx: w, cy: h };
    let src = POINT { x: 0, y: 0 };
    let dst = POINT { x: wr.left, y: wr.top };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(hwnd, null_mut(), &dst, &size, dc, &src, 0, &blend, ULW_ALPHA);
    trace("present", t0, w, h);
}

/// `topbar --preview <panel>` with OXID_PREVIEW_SHOT=<file.bmp>: every frame is written to that file instead of
/// A frame as a 32-bit BMP, top row first (the alpha is the glass's own).
pub(super) fn picture(file: &std::path::Path, frame: &[u32], w: i32, h: i32) {
    let bytes = frame.len() as u32 * 4;
    let mut out = Vec::with_capacity(54 + bytes as usize);
    out.extend_from_slice(b"BM");
    for v in [54 + bytes, 0, 54, 40, w as u32, (-h) as u32] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&[1, 0, 32, 0]); // one plane, 32 bits
    for v in [0u32, bytes, 2835, 2835, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend(frame.iter().flat_map(|p| p.to_le_bytes()));
    let _ = std::fs::write(file, out);
}

