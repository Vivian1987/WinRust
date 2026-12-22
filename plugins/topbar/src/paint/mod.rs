//! topbar: drawing the bar.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

mod bar;
mod icons;
mod logo;
mod surface;
mod vertical;
#[cfg(test)]
mod paint_tests;

thread_local! {
    // the running-app mark's own colour per app, by exe path (lower case): "path\tRRGGBB" lines
    pub(super) static MARK_COLORS: RefCell<Option<HashMap<String, u32>>> = const { RefCell::new(None) };
    pub(super) static BG: Cell<(HDC, HBITMAP, u64)> = const { Cell::new((null_mut(), null_mut(), 0)) }; // cached background layer and its key
    static FRAME: Cell<surface::FrameBuf> = const { Cell::new(surface::FrameBuf::EMPTY) }; // reusable offscreen back buffer
}

pub(super) use bar::paint;
pub(crate) use icons::app_mark;
pub(super) use icons::{
    CHARGING, SAVER, battery_color, battery_level, bolt, charge_bars, count_badge, fill, icon_of, mark_color, mark_colors, parse_mark_colors, set_mark_color, task_icon, text, tray_attention,
};
pub(super) use logo::{navigation_px, start_logo};
pub(crate) use surface::{back_buffer, background, bar_alpha, bar_btn_inset, bar_btn_rad, bar_compact_icon, bar_label_pad, bar_mark_gap, present};
pub(super) use surface::{aero_layer, bar_fonts, bar_fonts_key, bg_layer, composite_pixel, key_of, layer};
pub(super) use vertical::paint_vert;
