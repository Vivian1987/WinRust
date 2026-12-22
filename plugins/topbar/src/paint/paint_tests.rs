use super::icons::battery_color;
use super::surface::{FrameBuf, frame_buffer, replace_dc_bitmap};
use std::cell::Cell;
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetCurrentObject, GetDC, OBJ_BITMAP, ReleaseDC, SelectObject};

#[test]
fn battery_colour_prefers_charging_and_low_over_the_power_saver() {
    let (normal, good, warn, bad) = (0x0011_2233, crate::GOOD, crate::WARN, crate::BAD);
    // plugged in: green, though the saver is on and the level is low
    assert_eq!(battery_color(80, true, true, normal), good);
    assert_eq!(battery_color(15, true, false, normal), good);
    // 15 % or less on battery: red, even with the saver on
    assert_eq!(battery_color(15, false, true, normal), bad);
    assert_eq!(battery_color(15, false, false, normal), bad);
    // the saver turns the battery yellow above the warning level
    assert_eq!(battery_color(16, false, true, normal), warn);
    assert_eq!(battery_color(80, false, true, normal), warn);
    // nothing on: the bar's text colour
    assert_eq!(battery_color(80, false, false, normal), normal);
}

#[test]
fn replacing_cached_bg_bitmap_swaps_safely_and_keeps_old_on_null() {
    unsafe {
        let scr = GetDC(null_mut());
        let dc = CreateCompatibleDC(scr);
        let first = CreateCompatibleBitmap(scr, 16, 16);
        let second = CreateCompatibleBitmap(scr, 32, 16);
        ReleaseDC(null_mut(), scr);
        assert!(!dc.is_null() && !first.is_null() && !second.is_null());

        let stock = SelectObject(dc, first);
        assert_eq!(replace_dc_bitmap(dc, first, null_mut()), first);
        assert_eq!(GetCurrentObject(dc, OBJ_BITMAP as u32), first);

        let active = replace_dc_bitmap(dc, first, second);
        assert_eq!(active, second);
        assert_eq!(GetCurrentObject(dc, OBJ_BITMAP as u32), second);

        SelectObject(dc, stock);
        DeleteObject(second);
        DeleteDC(dc);
    }
}

#[test]
fn frame_buffer_reuses_same_size_and_reallocates_on_change() {
    unsafe {
        let scr = GetDC(null_mut());
        let slot = Cell::new(FrameBuf::EMPTY);

        let (dc1, bits1) = frame_buffer(&slot, scr, 64, 24, false);
        assert!(!dc1.is_null() && bits1.is_null());
        let bmp1 = slot.get().bmp;

        let (dc2, bits2) = frame_buffer(&slot, scr, 64, 24, false);
        assert_eq!(dc2, dc1);
        assert!(bits2.is_null());
        assert_eq!(slot.get().bmp, bmp1);

        let (dc3, bits3) = frame_buffer(&slot, scr, 64, 24, true);
        assert_eq!(dc3, dc1);
        assert!(!bits3.is_null());
        let bmp3 = slot.get().bmp;
        assert_ne!(bmp3, bmp1);

        let (dc4, bits4) = frame_buffer(&slot, scr, 96, 24, true);
        assert_eq!(dc4, dc1);
        assert!(!bits4.is_null());
        assert_ne!(slot.get().bmp, bmp3);

        let final_buf = slot.get();
        DeleteDC(final_buf.dc);
        DeleteObject(final_buf.bmp);
        ReleaseDC(null_mut(), scr);
    }
}
