// The macOS style: one slim bar of Liquid Glass (liquid.rs) as wide as what is on it. Left to right: Start, a search
// pill, the apps (a soft tile behind the one in front, a short line under each running one), the tray and status
// icons, and the time and date on one line. No rim, no shadow, nothing that moves under the pointer: hovering only
// lights a tile, so a frame is cheap. App icons are scaled smoothly from hi-res sources by GDI+.
use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{
    ColorAdjustTypeDefault, ColorMatrix, ColorMatrixFlagsDefault, GdipAddPathArc, GdipClosePathFigure, GdipCreateBitmapFromScan0, GdipCreateImageAttributes, GdipCreatePath, GdipDeletePath, GdipDisposeImage,
    GdipDisposeImageAttributes, GdipDrawImageRectRect, GdipDrawLine, GdipFillPath, GdipSetImageAttributesColorMatrix, GdipSetInterpolationMode, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GpBitmap, GpImage,
    GpImageAttributes, InterpolationModeHighQualityBicubic, PixelOffsetModeHighQuality,
};

mod anim;
mod corner;
mod draw;
mod icons;
mod labels;
mod shapes;
mod system;

pub(crate) use anim::*;
pub(crate) use corner::*;
pub(crate) use corner::floats;
pub(crate) use draw::*;
pub(crate) use draw::paint;
pub(crate) use icons::*;
pub(crate) use labels::*;
pub(crate) use shapes::*;
pub(crate) use system::*;

const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

thread_local! {
    static SEEN: RefCell<HashMap<isize, u64>> = RefCell::new(HashMap::new()); // when each dock icon first showed
}

/// 0..1 over 260 ms after an icon first appears on the dock: a new window's icon pops in instead of snapping into place.
/// With Windows' animation effects off it is there at its full size at once.
unsafe fn appear(key: isize) -> f32 {
    let now = now_ms();
    let t0 = SEEN.with_borrow_mut(|m| {
        if m.len() > 512 {
            m.clear(); // closed windows are never pruned one by one; a clear only replays the pop-in
        }
        *m.entry(key).or_insert(now)
    });
    if !winrust_common::motion::enabled() {
        return 1.0;
    }
    let t = now.saturating_sub(t0) as f32 / 260.0;
    if t >= 1.0 {
        return 1.0;
    }
    BUSY.set(true);
    ease(t)
}

thread_local! {
    static BMPS: RefCell<HashMap<isize, (usize, Vec<u8>)>> = RefCell::new(HashMap::new()); // HICON -> GDI+ bitmap and its pixels
    static BOUNCE: RefCell<HashMap<isize, (u64, bool)>> = RefCell::new(HashMap::new()); // button key -> (since, attention)
    static NAMES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new()); // exe -> product name
    static UNDER: Cell<(bool, [i32; 4])> = const { Cell::new((false, [0; 4])) }; // a window lies under the dock, and where
}

fn size_step() -> i32 {
    [-4, 0, 6, -8][i18n::style::bar_size() as usize % 4]
}

/// The app icon and the dock's height in logical px: each has its own setting (Oxid settings, Dock); unset, the icon
/// size setting takes the icon from 30 to 38 px and the dock is 9 px more.
fn sizes() -> (f32, f32) {
    let g = i18n::style::glass_cfg();
    i18n::style::dock_sizes(g.icon, g.dock, (22 + size_step()) as f32 + 16.0 * i18n::style::icon_size() as f32 / 100.0)
}

/// The size of the side text and of the side symbols (1.0: 13 px and 16 px): they follow the dock's height.
pub(crate) fn side() -> (f32, f32) {
    i18n::style::dock_side(sizes().1)
}

/// The dock's status group, px from its left edge: the language's slot, then one pill with the network symbol, the
/// volume and the battery with its percentage. The three symbols are one height, and the air between their ink is
/// the same as at the pill's two ends.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct Status {
    pub lang: i32,      // the language slot's width
    pub pill: i32,      // where the pill starts
    pub wifi: (i32, i32), // the network symbol: its centre and its size (the symbol is 1.25 of it wide, as tall as it)
    pub vol: i32,       // the volume's ink: its left edge
    pub bat: (i32, i32, i32), // the battery: its left edge (-1: none), width and height
    pub pct: i32,       // the percentage's left edge
    pub cuts: (i32, i32), // where the volume's and the battery's parts of the pill start, for the pointer
    pub w: i32,         // the whole group
}

/// `u`: px per unit (a symbol's box is 16 units); `vol_w`: the volume glyph's ink; `pct_w`: the percentage's text,
/// None without a battery.
pub(crate) fn status_layout(u: f32, vol_w: i32, pct_w: Option<i32>) -> Status {
    let r = |v: f32| (v * u).round() as i32;
    let (pad, gap) = (r(9.0), r(9.0));
    let (lang, size) = (r(36.0), r(13.5)); // as tall as the volume glyph's ink
    let wifi_w = (size as f32 * 1.25).round() as i32;
    let pill = lang + r(2.0);
    let x0 = pill + pad;
    let vol = x0 + wifi_w + gap;
    let mut st = Status { lang, pill, wifi: (x0 + wifi_w / 2, size), vol, bat: (-1, r(22.0), r(11.0)), cuts: (vol - gap / 2, i32::MAX), ..Default::default() };
    let mut end = vol + vol_w;
    if let Some(pw) = pct_w {
        st.bat.0 = end + gap;
        st.cuts.1 = st.bat.0 - gap / 2;
        st.pct = st.bat.0 + st.bat.1 + r(2.5) + r(5.5); // after the battery's nub
        end = st.pct + pw;
    }
    st.w = end + pad;
    st
}

thread_local! {
    static STATUS: Cell<(u64, Status, [i32; 4])> = const { Cell::new((0, Status { lang: 0, pill: 0, wifi: (0, 0), vol: 0, bat: (0, 0, 0), pct: 0, cuts: (0, 0), w: 0 }, [0; 4])) };
}

/// The status group as it stands now, and the volume glyph's ink in its font: where it starts in the glyph's cell
/// (x, then y from the cell's top) and its size. Measured again only when the fonts or the percentage change.
pub(crate) unsafe fn status() -> (Status, [i32; 4]) {
    let [_, f_small, f_glyph, _] = bar_fonts();
    let pct = BAT.get().0;
    let u = side().1 * crate::SCALE.get();
    let key = crate::FONTS.get()[0].1 ^ key_of((pct, u.to_bits())) | 1;
    let (k, st, ink) = STATUS.get();
    if k == key {
        return (st, ink);
    }
    use windows_sys::Win32::Graphics::Gdi::{GetGlyphOutlineW, GetTextMetricsW, FIXED, GGO_METRICS, GLYPHMETRICS, MAT2, TEXTMETRICW};
    let dc = CreateCompatibleDC(null_mut());
    let old = SelectObject(dc, f_glyph);
    let (mut gm, mut tm): (GLYPHMETRICS, TEXTMETRICW) = (zeroed(), zeroed());
    let one = FIXED { fract: 0, value: 1 };
    let m = MAT2 { eM11: one, eM12: FIXED { fract: 0, value: 0 }, eM21: FIXED { fract: 0, value: 0 }, eM22: one };
    GetTextMetricsW(dc, &mut tm);
    let em = (16.0 * u).round() as i32;
    // the loudest glyph: the others are the same speaker with fewer waves, so they all start where it starts
    let ink = if GetGlyphOutlineW(dc, 0xE995, GGO_METRICS, &mut gm, 0, null_mut(), &m) != u32::MAX && gm.gmBlackBoxX > 0 {
        [gm.gmptGlyphOrigin.x, gm.gmBlackBoxX as i32, tm.tmAscent - gm.gmptGlyphOrigin.y, gm.gmBlackBoxY as i32]
    } else {
        [0, em, em / 8, em * 3 / 4]
    };
    let pw = (pct >= 0).then(|| text_size(dc, f_small, &format!("{pct}%")).0);
    SelectObject(dc, old);
    DeleteDC(dc);
    let st = status_layout(u, ink[1], pw);
    STATUS.set((key, st, ink));
    (st, ink)
}

/// An app icon, px.
pub(crate) fn icon_rest() -> f32 {
    sizes().0 * crate::display_scale()
}

/// The bar's height: the icon and a little air, room for the line under a running app.
pub(crate) fn bar_height() -> i32 {
    (sizes().1 * crate::display_scale()).round() as i32
}

/// One app's cell.
pub(crate) fn cell() -> i32 {
    icon_rest().round() as i32 + sc(18)
}

/// The size app icons are loaded at.
pub(crate) fn icon_load_px() -> i32 {
    icon_rest().round() as i32 // drawn at this size: no scaling
}

/// The air a divider stands in.
pub(crate) fn divider_room() -> i32 {
    sc(29)
}

/// The air between the pieces of the right group (tray, status, clock).
pub(crate) fn group_gap() -> i32 {
    sc(10)
}

pub(crate) fn pad() -> i32 {
    sc(12)
}

/// A small button of the bar (search as an icon, Task View).
fn small() -> i32 {
    sc(40)
}

/// Search: its left edge and width (width 0 when it is switched off), and whether it is the pill (else an icon).
pub(crate) fn search() -> (i32, i32, bool) {
    let x = pad() + cell();
    match i18n::style::glass_cfg().search {
        1 => (x + sc(8), sc(190), true),
        2 => (x, small(), false),
        _ => (x, 0, false),
    }
}

/// The Task View button: its left edge and width (0 when it is switched off). It follows search.
pub(crate) fn taskview() -> (i32, i32) {
    let (sx, sw, pill) = search();
    (sx + sw + if pill { sc(6) } else { 0 }, if i18n::style::glass_cfg().taskview { small() } else { 0 })
}

/// Where the first app's cell starts: after Start, search, Task View and a divider.
pub(crate) fn apps_x0() -> i32 {
    let (tx, tw) = taskview();
    tx + tw + divider_room()
}

/// The middle of search or Task View, along the bar (for their labels).
pub(crate) fn lead_cx(h: i32) -> i32 {
    let (x, w) = if h == SEARCH { let s = search(); (s.0, s.1) } else { taskview() };
    x + w / 2
}

thread_local! {
    static NOTES: Cell<usize> = const { Cell::new(0) }; // notifications that wait, as last counted
}

/// The notification bell's width: wider when it shows a number (0 when it is switched off).
pub(crate) fn bell_w() -> i32 {
    if !i18n::style::glass_cfg().bell { 0 } else if NOTES.get() > 0 { sc(50) } else { sc(34) }
}

/// The bell's left edge: it stands left of the clock.
pub(crate) fn bell_x(l: &Layout) -> i32 {
    l.clock.0 - group_gap() - bell_w()
}

/// Where the apps end (`n`: buttons on the bar, Start included).
fn apps_end(n: i32) -> i32 {
    if n > 1 { apps_x0() + (n - 1) * cell() } else { apps_x0() - divider_room() }
}

/// The width the bar wants: everything on it, and no more.
pub(crate) unsafe fn target_w() -> i32 {
    let big = 100_000;
    let l = layout(big);
    let w = apps_end(primary_n() as i32) + divider_room() + (big - l.apps.0);
    w.min(crate::barmon::width() - sc(16))
}

pub(crate) unsafe fn width() -> i32 {
    target_w()
}

/// The bar takes its new width when what is on it changed (asked for after the frame, not inside it).
pub(crate) unsafe fn follow_width(hwnd: HWND) {
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    if cr.right != target_w() {
        SetTimer(hwnd, 41, 1, None);
    }
}

pub(crate) unsafe fn width_step(hwnd: HWND) {
    KillTimer(hwnd, 41);
    let (x, w) = bar_x_w();
    SetWindowPos(hwnd, null_mut(), x, bar_y(), w, bar_h(), SWP_NOZORDER | SWP_NOACTIVATE);
    InvalidateRect(hwnd, null(), 0);
    corner_place(hwnd);
}

// ---------- the corner ----------
//
// The bottom right corner of the screen shows the desktop, as the end of the Windows taskbar does. Nothing is drawn
// there: a window of 1/255 opacity (a fully clear one would not be clicked) in the bar's own strip, right of the bar.

#[cfg(test)]
mod icon_mask_tests {
    use super::apply_legacy_mask;

    #[test]
    fn transparent_icon_with_zero_mask_does_not_become_black_square() {
        let mut px = [0u8; 8];
        let mask = [0u8; 8];
        apply_legacy_mask(&mut px, &mask);
        assert_eq!(px, [0u8; 8]);
    }

    #[test]
    fn legacy_mask_applies_when_rgb_or_mask_is_present() {
        // Black glyph with a real transparency mask: pixel 0 opaque, pixel 1 transparent.
        let mut glyph = [0u8; 8];
        let mask = [0, 0, 0, 0, 255, 255, 255, 0];
        apply_legacy_mask(&mut glyph, &mask);
        assert_eq!([glyph[3], glyph[7]], [255, 0]);

        // Opaque coloured RGB bitmap without alpha and all-zero mask becomes opaque.
        let mut color = [10, 20, 30, 0, 40, 50, 60, 0];
        apply_legacy_mask(&mut color, &[0u8; 8]);
        assert_eq!([color[3], color[7]], [255, 255]);

        // 32-bit ARGB icon with existing alpha is left untouched.
        let mut argb = [10, 20, 30, 128, 0, 0, 0, 0];
        apply_legacy_mask(&mut argb, &[0u8; 8]);
        assert_eq!([argb[3], argb[7]], [128, 0]);
    }
}
