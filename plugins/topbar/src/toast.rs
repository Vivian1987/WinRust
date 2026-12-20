//! topbar: notices in the corner of the screen, as Windows shows them: a screenshot just taken (its picture, a click opens it
//! for marking up) and a reminder that fell due. They never take the focus.

use super::*;

const W: i32 = 364; // logical px, Windows' own width
const GAP: i32 = 12;
const PAD: i32 = 16;
const HEAD_H: i32 = 40;
const PIC_MAX: i32 = 180;
const PIC_MIN: i32 = 64;
const BTN_H: i32 = 32;
const IN_MS: u64 = 260;
const OUT_MS: u64 = 160;
const TICK: usize = 1;
/// After the pointer left: at least this long until it goes.
const AFTER_HOVER_MS: u64 = 2500;

/// What was clicked. `Open`: the notice itself.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pick {
    Open,
    Button(usize),
    Close,
}

/// A bitmap of its own, deleted with the notice.
pub(crate) struct Picture {
    pub bmp: HBITMAP,
    pub w: i32,
    pub h: i32,
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.bmp) };
    }
}

pub(crate) struct Toast {
    /// One notice of a tag at a time: a new one takes the old one's place ("": any number).
    pub tag: &'static str,
    pub glyph: &'static str,
    pub head: String,
    pub picture: Option<Picture>,
    pub title: String,
    pub text: String,
    pub buttons: Vec<String>,
    /// How long it stays; 0: until it is clicked away.
    pub ms: u64,
    pub done: Box<dyn FnMut(Pick)>,
}

struct Live {
    hw: HWND,
    t: Toast,
    parts: Parts,
    born: u64,
    until: u64,
    leaving: u64, // since when it fades out (0: it does not)
    over: Option<Pick>,
    hover: bool,
}

thread_local! {
    static LIVE: RefCell<Vec<Live>> = const { RefCell::new(Vec::new()) }; // the lowest first
    static WAITING: RefCell<Vec<Toast>> = const { RefCell::new(Vec::new()) }; // a game had the screen to itself
}

/// Where everything is, in the units `lay_out` was given.
#[derive(Clone, PartialEq, Debug, Default)]
struct Parts {
    close: [i32; 4],
    picture: Option<[i32; 4]>,
    title: [i32; 4],
    text: [i32; 4],
    buttons: Vec<[i32; 4]>,
    h: i32,
}

/// `pic`: the picture's own size; `title_h`, `text_h`: the heights of the texts at the notice's inner width (0: none).
/// `s` scales logical px.
fn lay_out(pic: Option<(i32, i32)>, title_h: i32, text_h: i32, buttons: usize, s: impl Fn(i32) -> i32) -> Parts {
    let (l, r) = (s(PAD), s(W - PAD));
    let mut y = s(HEAD_H);
    let picture = pic.map(|(w, h)| {
        let tall = ((r - l) as i64 * h as i64 / w.max(1) as i64) as i32;
        let top = y;
        y += tall.clamp(s(PIC_MIN), s(PIC_MAX)) + s(12);
        [l, top, r, y - s(12)]
    });
    let title = [l, y, r, y + title_h];
    y += title_h;
    if text_h > 0 {
        y += s(2);
    }
    let text = [l, y, r, y + text_h];
    y += text_h + s(PAD);
    let mut row = Vec::new();
    if buttons > 0 {
        let (n, gap) = (buttons as i32, s(8));
        let w = (r - l - gap * (n - 1)) / n;
        row = (0..n).map(|i| [l + (w + gap) * i, y, if i == n - 1 { r } else { l + (w + gap) * i + w }, y + s(BTN_H)]).collect();
        y += s(BTN_H) + s(PAD);
    }
    Parts { close: [s(W - 40), s(6), s(W - 8), s(36)], picture, title, text, buttons: row, h: y }
}

fn hit(p: &Parts, x: i32, y: i32) -> Pick {
    let in_it = |r: &[i32; 4]| x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
    if in_it(&p.close) {
        return Pick::Close;
    }
    p.buttons.iter().position(in_it).map_or(Pick::Open, Pick::Button)
}

/// The largest box of `w`:`h` inside `r`, centred; never larger than the picture itself.
fn fitted(r: [i32; 4], w: i32, h: i32) -> [i32; 4] {
    let (bw, bh) = (r[2] - r[0], r[3] - r[1]);
    let k = (bw as f32 / w.max(1) as f32).min(bh as f32 / h.max(1) as f32).min(1.0);
    let (pw, ph) = (((w as f32 * k).round() as i32).max(1), ((h as f32 * k).round() as i32).max(1));
    let (x, y) = (r[0] + (bw - pw) / 2, r[1] + (bh - ph) / 2);
    [x, y, x + pw, y + ph]
}

/// How far in a notice is, 0 to 1: it slides in from the screen's side.
fn slid(age: u64) -> f32 {
    1.0 - (1.0 - (age as f32 / IN_MS as f32).min(1.0)).powi(3)
}

/// A game has the screen to itself: a window over it would throw it out of full screen, so the notice waits.
unsafe fn busy() -> bool {
    let mut q = 0;
    windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut q) >= 0 && q == 3 // QUNS_RUNNING_D3D_FULL_SCREEN
}

/// Once a second: what had to wait for a game comes now.
pub(crate) unsafe fn tick() {
    if WAITING.with_borrow(|w| !w.is_empty()) && !busy() {
        for t in WAITING.take() {
            put(t);
        }
    }
}

/// Shows `t` (on the bar's thread).
pub(crate) unsafe fn show(t: Toast) {
    if busy() {
        WAITING.with_borrow_mut(|w| {
            w.retain(|o| t.tag.is_empty() || o.tag != t.tag);
            w.push(t);
        });
    } else {
        put(t);
    }
}

/// Takes the notices of `tag` off the screen at once: the next screenshot must not show the last one's.
pub(crate) unsafe fn clear(tag: &str) {
    let gone: Vec<Live> = LIVE.with_borrow_mut(|l| {
        let (gone, keep) = l.drain(..).partition(|t| t.t.tag == tag);
        *l = keep;
        gone
    });
    if !gone.is_empty() {
        gone.iter().for_each(|t| _ = DestroyWindow(t.hw));
        for _ in 0..2 {
            windows_sys::Win32::Graphics::Dwm::DwmFlush(); // off the screen before anything is copied from it: the frame without it may be the next but one
        }
        place_all();
    }
}

unsafe fn fonts() -> [HFONT; 4] {
    let font = |px: i32, weight: i32, face: &str| CreateFontW(-sc(px), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    [font(12, 400, ui_face()), font(14, 600, ui_face()), font(14, 400, ui_face()), font(12, 400, i18n::style::icon_face())]
}

unsafe fn put(t: Toast) {
    if !t.tag.is_empty() {
        clear(t.tag);
    }
    let dc = GetDC(null_mut());
    let f = fonts();
    let old = SelectObject(dc, f[1]);
    let tall = |s: &str, lines: i32| if s.is_empty() { 0 } else { i18n::dwrite::measure_text(dc, s, sc(W - 2 * PAD), DT_NOPREFIX | DT_WORDBREAK).1.min(sc(20) * lines) };
    let title_h = tall(&t.title, 3);
    SelectObject(dc, f[2]);
    let text_h = tall(&t.text, 4);
    SelectObject(dc, old);
    f.iter().for_each(|&f| _ = DeleteObject(f));
    ReleaseDC(null_mut(), dc);
    let parts = lay_out(t.picture.as_ref().map(|p| (p.w, p.h)), title_h, text_h, t.buttons.len(), sc);

    let (class, hi) = (wide("topbar_toast"), GetModuleHandleW(null()));
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() }); // 0 the second time: it is there
    let name = wide(&t.title); // what a screen reader says
    let (w, h) = (sc(W), parts.h);
    let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, w, h, null_mut(), null_mut(), hi, null());
    if hw.is_null() {
        return;
    }
    SetLayeredWindowAttributes(hw, 0, 0, LWA_ALPHA);
    SetWindowRgn(hw, CreateRoundRectRgn(0, 0, w + 1, h + 1, rr(16), rr(16)), 0);
    let now = now_ms();
    let until = if t.ms == 0 { u64::MAX } else { now + t.ms };
    LIVE.with_borrow_mut(|l| l.push(Live { hw, t, parts, born: now, until, leaving: 0, over: None, hover: false }));
    place_all();
    ShowWindow(hw, SW_SHOWNOACTIVATE);
    SetTimer(hw, TICK, 15, None);
}

/// The corner the notices stand in: (right edge, lowest bottom edge), beside the bar.
unsafe fn corner() -> (i32, i32) {
    let [_, _, r, b] = crate::barmon::rect();
    let beside = vert() && i18n::style::side() != i18n::style::Side::Left;
    let over = !vert() && !at_top() && BAR_P.get() > 0.0;
    (r - sc(GAP) - if beside { bar_h() } else { 0 }, if over { bar_top() } else { b } - sc(GAP))
}

/// Puts every notice where it belongs now: one above the other, as far in as each has come.
unsafe fn place_all() {
    let now = now_ms();
    let (right, mut bottom) = corner();
    let at: Vec<_> = LIVE.with_borrow(|l| l.iter().map(|t| {
        let p = slid(now.saturating_sub(t.born));
        bottom -= t.parts.h + sc(GAP);
        let alpha = if t.leaving != 0 { 1.0 - (now.saturating_sub(t.leaving) as f32 / OUT_MS as f32).min(1.0) } else { p };
        (t.hw, right - sc(W) + ((1.0 - p) * sc(W / 3) as f32) as i32, bottom + sc(GAP), (alpha * 255.0) as u8)
    }).collect());
    for (hw, x, y, alpha) in at {
        SetLayeredWindowAttributes(hw, 0, alpha, LWA_ALPHA);
        SetWindowPos(hw, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// `hw`'s timer: fast while something moves, slow while it only waits for its time.
unsafe fn step(hw: HWND) {
    let now = now_ms();
    let Some((moving, over)) = LIVE.with_borrow_mut(|l| l.iter_mut().find(|t| t.hw == hw).map(|t| {
        if t.leaving == 0 && !t.hover && now >= t.until {
            t.leaving = now;
        }
        (t.leaving != 0 || now.saturating_sub(t.born) <= IN_MS + 30, t.leaving != 0 && now.saturating_sub(t.leaving) >= OUT_MS)
    })) else { return };
    if over {
        let gone = LIVE.with_borrow_mut(|l| l.iter().position(|t| t.hw == hw).map(|i| l.remove(i)));
        DestroyWindow(hw);
        drop(gone);
    }
    place_all();
    if !over {
        SetTimer(hw, TICK, if moving { 15 } else { 200 }, None);
    }
}

/// Clicked: it goes, then what it is for happens (which may show the next notice).
unsafe fn click(hw: HWND, pick: Pick) {
    let done = LIVE.with_borrow_mut(|l| l.iter_mut().find(|t| t.hw == hw && t.leaving == 0).map(|t| {
        t.leaving = now_ms();
        std::mem::replace(&mut t.t.done, Box::new(|_| {}))
    }));
    if let Some(mut done) = done {
        SetTimer(hw, TICK, 15, None);
        done(pick);
    }
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    let find = |f: &mut dyn FnMut(&mut Live)| LIVE.with_borrow_mut(|l| if let Some(t) = l.iter_mut().find(|t| t.hw == hw) { f(t) });
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_ERASEBKGND => return 1,
        WM_TIMER => step(hw),
        WM_MOUSEMOVE => {
            let mut changed = false;
            find(&mut |t| {
                let over = Some(hit(&t.parts, x, y));
                changed = over != t.over || !t.hover;
                (t.over, t.hover) = (over, true); // it waits while the pointer is on it
            });
            if changed {
                let mut e = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hw, dwHoverTime: 0 };
                TrackMouseEvent(&mut e);
                InvalidateRect(hw, null(), 0);
            }
        }
        0x02A3 => { // WM_MOUSELEAVE
            find(&mut |t| {
                (t.over, t.hover) = (None, false);
                t.until = t.until.max(now_ms() + AFTER_HOVER_MS);
            });
            InvalidateRect(hw, null(), 0);
        }
        WM_LBUTTONUP => {
            let mut pick = None;
            find(&mut |t| pick = Some(hit(&t.parts, x, y)));
            if let Some(p) = pick {
                click(hw, p);
            }
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let wdc = BeginPaint(hw, &mut ps);
            let mut r: RECT = zeroed();
            GetClientRect(hw, &mut r);
            let (dc, bmp) = (CreateCompatibleDC(wdc), CreateCompatibleBitmap(wdc, r.right, r.bottom));
            let old = SelectObject(dc, bmp);
            LIVE.with_borrow(|l| if let Some(t) = l.iter().find(|t| t.hw == hw) { paint(dc, r, t) });
            BitBlt(wdc, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            EndPaint(hw, &ps);
        }
        _ => return DefWindowProcW(hw, msg, wp, lp),
    }
    0
}

unsafe fn paint(dc: HDC, r: RECT, t: &Live) {
    let rect = |b: [i32; 4]| RECT { left: b[0], top: b[1], right: b[2], bottom: b[3] };
    let p = pal();
    let b = CreateSolidBrush(p.bg);
    FillRect(dc, &r, b);
    DeleteObject(b);
    fill(dc, r, mix(p.bg, p.text, 0.14), rr(16));
    fill(dc, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, p.bg, (rr(16) - 2).max(0));
    SetBkMode(dc, TRANSPARENT as i32);
    let f = fonts();
    let old = SelectObject(dc, f[3]);
    text(dc, t.t.glyph, RECT { left: sc(PAD), top: sc(6), right: sc(PAD + 18), bottom: sc(36) }, p.accent, DT_LEFT);
    if t.over == Some(Pick::Close) {
        fill(dc, rect(t.parts.close), mix(p.bg, p.text, 0.1), sc(8));
    }
    text(dc, "\u{E711}", rect(t.parts.close), p.dim, DT_CENTER);
    SelectObject(dc, f[0]);
    text(dc, &t.t.head, RECT { left: sc(PAD + 24), top: sc(6), right: t.parts.close[0] - sc(4), bottom: sc(36) }, p.text, DT_LEFT);
    if let (Some(pic), Some(area)) = (&t.t.picture, t.parts.picture) {
        fill(dc, rect(area), mix(p.bg, p.text, 0.06), sc(8));
        let a = fitted(area, pic.w, pic.h);
        let src = CreateCompatibleDC(dc);
        let o = SelectObject(src, pic.bmp);
        SetStretchBltMode(dc, HALFTONE);
        StretchBlt(dc, a[0], a[1], a[2] - a[0], a[3] - a[1], src, 0, 0, pic.w, pic.h, SRCCOPY);
        SelectObject(src, o);
        DeleteDC(src);
    }
    let para = DT_LEFT | DT_NOPREFIX | DT_WORDBREAK | DT_END_ELLIPSIS;
    SelectObject(dc, f[1]);
    i18n::dwrite::draw_text(dc, &t.t.title, rect(t.parts.title), p.text, para);
    SelectObject(dc, f[2]);
    if !t.t.text.is_empty() {
        i18n::dwrite::draw_text(dc, &t.t.text, rect(t.parts.text), p.dim, para);
    }
    for (i, (s, b)) in t.t.buttons.iter().zip(&t.parts.buttons).enumerate() {
        let lift = if t.over == Some(Pick::Button(i)) { 0.15 } else { 0.09 };
        fill(dc, rect(*b), mix(p.bg, p.text, lift), sc(8));
        text(dc, s, rect(*b), p.text, DT_CENTER);
    }
    SelectObject(dc, old);
    f.iter().for_each(|&f| _ = DeleteObject(f));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_stand_one_under_the_other() {
        let p = lay_out(Some((1920, 1080)), 20, 40, 2, |v| v);
        let pic = p.picture.unwrap();
        assert_eq!(pic, [16, 40, 348, 220]); // a screen is cut to the tallest picture
        assert!(p.title[1] >= pic[3] && p.text[1] >= p.title[3] && p.buttons[0][1] >= p.text[3] && p.h > p.buttons[1][3]);
        assert_eq!((p.buttons[0][0], p.buttons[1][2]), (16, 348));
        assert_eq!(p.buttons[1][0] - p.buttons[0][2], 8);
        let thin = lay_out(Some((2000, 10)), 20, 0, 0, |v| v).picture.unwrap();
        assert_eq!(thin[3] - thin[1], PIC_MIN);
    }

    #[test]
    fn clicks_find_the_cross_the_buttons_and_the_rest() {
        let p = lay_out(None, 20, 20, 2, |v| v);
        let mid = |r: [i32; 4]| ((r[0] + r[2]) / 2, (r[1] + r[3]) / 2);
        let at = |(x, y)| hit(&p, x, y);
        assert_eq!(at(mid(p.close)), Pick::Close);
        assert_eq!(at(mid(p.buttons[1])), Pick::Button(1));
        assert_eq!(at(mid(p.text)), Pick::Open);
    }

    #[test]
    fn a_picture_keeps_its_shape_and_is_not_blown_up() {
        assert_eq!(fitted([0, 0, 332, 180], 1920, 1080), [6, 0, 326, 180]);
        assert_eq!(fitted([0, 0, 332, 180], 32, 20), [150, 80, 182, 100]);
    }

    /// With OXID_SHOTS set: what the notices look like.
    #[test]
    fn pictures_of_the_notices() {
        let Some(dir) = std::env::var_os("OXID_SHOTS") else { return };
        unsafe {
            let scr = GetDC(null_mut());
            let (w, h) = (640, 400);
            let (dc, bmp) = (CreateCompatibleDC(scr), CreateCompatibleBitmap(scr, w, h));
            let old = SelectObject(dc, bmp);
            fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, rgb(30, 90, 160), 0);
            fill(dc, RECT { left: 60, top: 60, right: 400, bottom: 300 }, rgb(240, 180, 60), 0);
            SelectObject(dc, old);
            DeleteDC(dc);
            ReleaseDC(null_mut(), scr);
            DeleteObject(bmp as _);
            crate::rem::notice(crate::rem::Rem { at: (2026, 12, 20, 15, 30), text: "Позвонить маме".into() });
            let all = LIVE.with_borrow(|l| l.iter().map(|t| t.hw).collect::<Vec<_>>());
            assert_eq!(all.len(), 1);
            for (i, hw) in all.into_iter().enumerate() {
                SetLayeredWindowAttributes(hw, 0, 255, LWA_ALPHA);
                crate::shot::snap(hw, &std::path::Path::new(&dir).join(format!("toast-{i}.png")));
            }
            clear("");
        }
    }

    #[test]
    fn the_newest_notice_of_a_tag_replaces_the_last_and_a_click_is_told_once() {
        use std::rc::Rc;
        let told = Rc::new(RefCell::new(Vec::new()));
        let make = |tag| {
            let told = told.clone();
            Toast { tag, glyph: "", head: "h".into(), picture: None, title: "t".into(), text: "x".into(), buttons: vec!["b".into()], ms: 5000, done: Box::new(move |p| told.borrow_mut().push(p)) }
        };
        unsafe {
            put(make("a"));
            put(make("a"));
            put(make(""));
            assert_eq!(LIVE.with_borrow(|l| l.len()), 2);
            let hw = LIVE.with_borrow(|l| l[0].hw);
            click(hw, Pick::Button(0));
            click(hw, Pick::Open); // already on its way out
            assert_eq!(*told.borrow(), [Pick::Button(0)]);
            clear("a");
            clear("");
            assert!(LIVE.with_borrow(|l| l.is_empty()));
        }
    }
}
