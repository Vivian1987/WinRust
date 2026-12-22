use super::*;
use super::capture::CACHE;
use super::fade::fade_frame_with;

/// The dock's frame over new glass: shown once more as it was, then on its way, then the new frame.
#[test]
fn a_frame_over_new_glass_is_blended_in() {
    let hwnd = 0x7777usize as HWND; // no such window: nothing is shown, the frames are what is looked at
    let (w, h) = (4, 2);
    let (old, new) = (vec![0xFF20_2020u32; 8], vec![0xFF60_6060u32; 8]);
    CACHE.with_borrow_mut(|c| {
        let e = c.entry(hwnd as isize).or_default();
        (e.live, e.shown, e.baked, e.last, e.was) = (true, true, new.clone(), old.clone(), old.clone());
    });
    let mut frame = new.clone();
    unsafe {
        assert!(fade_frame_with(hwnd, &mut frame, w, h, false, true));
        assert_eq!(frame, old, "no jump: the way starts at what is on screen");
        // half a second later the dock is painted again (the same picture)
        let back = |ms| CACHE.with_borrow_mut(|c| {
            let f = c.get_mut(&(hwnd as isize)).unwrap().fade.as_mut().unwrap();
            f.t0 -= Duration::from_millis(ms);
        });
        back(500);
        frame.copy_from_slice(&new);
        assert!(fade_frame_with(hwnd, &mut frame, w, h, false, true));
        let grey = frame[0] & 255;
        assert!((0x38..=0x48).contains(&grey), "half way after half the time: {grey:#x}");
        back(600);
        frame.copy_from_slice(&new);
        fade_frame_with(hwnd, &mut frame, w, h, false, true);
        assert_eq!(frame, new, "there after a second");
        // the same glass again: nothing to go over to
        CACHE.with_borrow_mut(|c| {
            let e = c.get_mut(&(hwnd as isize)).unwrap();
            (e.fade, e.was) = (None, new.clone());
        });
        assert!(!fade_frame_with(hwnd, &mut frame, w, h, false, true));
        // a dock that lies down is shown as it is
        CACHE.with_borrow_mut(|c| c.get_mut(&(hwnd as isize)).unwrap().was = old.clone());
        assert!(!fade_frame_with(hwnd, &mut frame, w, h, true, true));
        assert_eq!(frame, new);
        // with Windows' animation effects off the new glass is there at once, nothing kept for a way
        CACHE.with_borrow_mut(|c| {
            let e = c.get_mut(&(hwnd as isize)).unwrap();
            (e.fade, e.was) = (None, old.clone());
        });
        frame.copy_from_slice(&new);
        assert!(!fade_frame_with(hwnd, &mut frame, w, h, false, false));
        assert_eq!(frame, new);
        assert!(CACHE.with_borrow(|c| c.get(&(hwnd as isize)).is_some_and(|e| e.fade.is_none() && e.was.is_empty())));
    }
    forget(hwnd);
}
