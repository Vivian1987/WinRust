use super::*;

use super::com::BarDropT;
pub(super) unsafe fn open_as(exe: &[u16], params: &[u16]) {
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    unsafe {
        ShellExecuteW(None, windows::core::PCWSTR::null(), windows::core::PCWSTR(exe.as_ptr()), windows::core::PCWSTR(params.as_ptr()), windows::core::PCWSTR::null(), SW_SHOWNORMAL);
    }
}

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// Puts the drop target on the bar. OLE drag-and-drop needs the thread's COM to carry the OLE layer:
/// `RegisterDragDrop` answers E_OUTOFMEMORY when only `CoInitializeEx` ran (the bar's own start), so
/// `OleInitialize` is called here first — S_FALSE (COM was already an STA) is fine, and a failure leaves
/// the WM_DROPFILES path, which is kept alive below either way.
pub(crate) unsafe fn install(bar: *mut std::ffi::c_void) {
    let _ = OleInitialize(None);
    let helper: Option<IDropTargetHelper> = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
    let t: IDropTarget = BarDropT { bar: bar as isize, helper }.into();
    if RegisterDragDrop(HWND(bar), &t).is_ok() {
        INSTALLED.set(true);
    }
    // The fallback stays on no matter how the registration went: drops that carry no OLE (an elevated bar
    // refuses OLE drags from normal-rights apps) still arrive as WM_DROPFILES, and an elevated bar hears
    // them at all only once the messages are allowed through the integrity filter — as dnd::register did.
    windows_sys::Win32::UI::Shell::DragAcceptFiles(bar, 1);
    for msg in [windows_sys::Win32::UI::WindowsAndMessaging::WM_DROPFILES, 0x49 /* WM_COPYGLOBALDATA */] {
        windows_sys::Win32::UI::WindowsAndMessaging::ChangeWindowMessageFilterEx(bar as _, msg, windows_sys::Win32::UI::WindowsAndMessaging::MSGFLT_ALLOW, null_mut());
    }
}

pub(crate) unsafe fn uninstall(bar: *mut std::ffi::c_void) {
    if INSTALLED.take() {
        let _ = RevokeDragDrop(HWND(bar));
    }
}

thread_local! {
    // The drag hover of a bar that is no drop target (an elevated bar refuses OLE drags from normal-rights
    // apps): the bar and button the held mouse is over and since when; 0 = already brought forward (once per rest)
    static HOVER: Cell<(isize, i32, u64)> = const { Cell::new((0, NONE, 0)) };
    static OWN_PRESS: Cell<bool> = const { Cell::new(false) }; // a held click of our own on a bar is no drag
}

/// A held click of our own on a bar (a button drag, a pill press) is no file drag: the poll ignores it.
pub(crate) fn bar_press(down: bool) {
    OWN_PRESS.set(down);
    if down {
        HOVER.set((0, NONE, 0));
    }
}

/// A drag at rest on the button `h` of the bar `bar` (watched by the poll only: a drop target is asked by OLE
/// itself): its app comes forward, once per rest.
unsafe fn dwell(bar: isize, h: i32) {
    let now = GetTickCount64();
    let (was_bar, was, since) = HOVER.get();
    if was_bar != bar || h != was {
        HOVER.set((bar, h, now));
    } else if since != 0 && now.saturating_sub(since) >= BRING_REST_MS as u64 {
        HOVER.set((bar, h, 0));
        if h >= 1 {
            // The foreground window may be the source of a drag onto its own group. Skip it once, never cycle
            // while the drag stays put: the last window of the group the user had in front comes up, else the
            // button order.
            let front = GetForegroundWindow();
            let w = BTNS.with_borrow(|b| b.get(h as usize).and_then(|b| RECENT.with_borrow(|v| recent_pick(&b.wins, front, v))));
            if let Some(w) = w.filter(|&w| IsWindow(w) != 0 && GetForegroundWindow() != w) {
                bring_fast(w); // no restore confirmation on this thread: the tick that runs this must not stall
            }
        }
    }
}

/// Drag hover for a bar that is no OLE drop target (an elevated bar refuses OLE drags from normal-rights apps):
/// called on the language timer's tick, it watches the held mouse itself, so the bring still works at any
/// integrity level. A bar with a live drop target does not need this (OLE asks DragOver on every move).
pub(crate) unsafe fn poll() {
    if INSTALLED.get() {
        return;
    }
    let mut under: Option<(windows_sys::Win32::Foundation::HWND, bool)> = None;
    if GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
        OWN_PRESS.set(false); // the release can happen outside our windows
    } else if !OWN_PRESS.get() && BUTTON_DRAG.with_borrow(|d| d.is_none()) {
        // real pixels, whatever the monitor's scale: the second bar is a per-monitor window
        let ctx = windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(-4_isize as _);
        let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        let w = WindowFromPoint(p);
        windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(ctx);
        if w == BAR.load(Relaxed) as windows_sys::Win32::Foundation::HWND {
            under = Some((w, false));
        } else if second::is_bar(w) {
            under = Some((w, true));
        }
    }
    match under {
        Some((w, is_second)) => {
            let h = if is_second {
                second::button_at_cursor(w)
            } else {
                let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
                GetCursorPos(&mut p);
                let _ = windows_sys::Win32::Graphics::Gdi::ScreenToClient(w, &mut p);
                hit(w, p.x, p.y)
            };
            dwell(w as isize, h);
        }
        None => HOVER.set((0, NONE, 0)),
    }
}

/// Timer 45 on the bar (armed by `rest_bring`): the drag has rested on one app button, so its first window comes
/// forward. `DRAG_HIT` is fresh here: DragOver answers until the drag leaves, and DragLeave kills this timer.
pub(crate) unsafe fn bring_rest(bar: *mut std::ffi::c_void) {
    KillTimer(bar, 45);
    let h = DRAG_HIT.get();
    if h < 1 {
        return;
    }
    // The foreground window may be the source of a drag onto its own group. Skip it once, never cycle while
    // the drag stays put: the last window of the group the user had in front comes up, else the button order.
    let front = GetForegroundWindow();
    let w = BTNS.with_borrow(|b| b.get(h as usize).and_then(|b| RECENT.with_borrow(|v| recent_pick(&b.wins, front, v))));
    if let Some(w) = w.filter(|&w| IsWindow(w) != 0 && GetForegroundWindow() != w) {
        bring_fast(w); // no restore confirmation on this thread: the tick that runs this must not stall
    }
}

/// Timer 46 on the bar (armed in DragEnter, killed on DragLeave and Drop): while a drag is over the bar, the
/// shell's picture of it stays above the bar and the cancel button is polled. Runs while the pointer holds
/// still, which DragOver never sees.
pub(crate) unsafe fn drag_tick() {
    raise_drag_picture();
    cancel_check();
}

/// A drag is drawn by the shell on its own window (`SysDragImage`/`SysDragImage32`), and the bar answers every
/// slide and fullscreen transition by re-asserting topmost — among topmost windows the newest raise wins, so
/// the picture sinks under the bar and only the arrow survives. The tick puts the picture back on top; no drag
/// in the air means FindWindow misses the window and nothing happens.
pub(super) unsafe fn raise_drag_picture() {
    for cls in ["SysDragImage32", "SysDragImage"] {
        let w = FindWindowW(wide(cls).as_ptr(), null());
        if !w.is_null() {
            SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            break;
        }
    }
}

/// The cancel button over the bar (`Opt::DragCancel`: the right one by default, the middle one or never as
/// chosen in Bar settings → Windows). The drag loop holds the mouse, so a press never reaches the bar as a
/// message: it is polled here on the tick, and a press ends the drag the way Esc does — the key is sent for it.
unsafe fn cancel_check() {
    let set = opt(Opt::DragCancel);
    if set == 2 {
        return; // the cancel is off
    }
    let vk = if set == 1 { VK_MBUTTON } else { VK_RBUTTON };
    if GetAsyncKeyState(vk as i32) >= 0 {
        CANCEL_FRESH.set(true); // the button is up: its next press is a real one
        return;
    }
    if !CANCEL_FRESH.replace(false) {
        return; // this press already sent its Esc
    }
    keybd_event(VK_ESCAPE as u8, 0, 0, 0);
    keybd_event(VK_ESCAPE as u8, 0, KEYEVENTF_KEYUP, 0);
}
