//! topbar: files dropped on the bar as an OLE drop target.
//!
//! The bar took WM_DROPFILES only: a legacy path that carries no hint of what the pointer is over while the drag
//! is still in the air, so nothing lit up, and a drop did the same everywhere — it pinned *every* file onto the
//! bar. What a taskbar owes (Explorer's does it): a file dropped on an app's button opens with that app, a
//! program or a shortcut pins, the Start button adds to Start. Registering an `IDropTarget` (rust-explorer's
//! pattern) gets the real thing: Arke's and Explorer's drags query the bar on the way, the hovered button lights
//! up like on a hover, and a drop lands where it was aimed at. `DragAcceptFiles` and `WM_DROPFILES` stay for
//! sources without OLE (pins.rs::on_drop keeps their behavior: everything pins, as before).

use super::*;
use windows::{
    Win32::{
        Foundation::{POINT, POINTL, HWND},
        Graphics::Gdi::ScreenToClient,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL},
            Ole::{CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop},
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{CLSID_DragDropHelper, DragQueryFileW, HDROP, IDropTargetHelper},
    },
    core::{Ref, implement},
};

thread_local! {
    static DRAG_HAS_FILES: Cell<bool> = const { Cell::new(false) }; // what the drag offers, asked once on the way in
    static DRAG_HIT: Cell<i32> = const { Cell::new(NONE) }; // the element the drag is over: this target's DragOver keeps it fresh
    static CANCEL_FRESH: Cell<bool> = const { Cell::new(true) }; // false once the cancel was sent, until the button comes back up
    // Top-level foreground windows, oldest first. The button order can differ, particularly after minimizing,
    // and a drag onto a group whose first window is already in front must bring another one of the group.
    static RECENT: RefCell<Vec<windows_sys::Win32::Foundation::HWND>> = const { RefCell::new(Vec::new()) };
}

/// The bar notes each window as it takes the foreground (and forgets it when it goes away), so a drag's bring
/// can pick the window the user had in hand last — the choice the 1 s poll made, kept for the drop target.
pub(crate) fn note_window(w: windows_sys::Win32::Foundation::HWND, active: bool) {
    RECENT.with_borrow_mut(|v| {
        v.retain(|&x| x != w);
        if active {
            v.push(w);
            if v.len() > 64 {
                v.remove(0);
            }
        }
    });
}

/// What a drag at rest on a group brings forward: the last window of the group the user had in front, else the
/// button's order — never the window that is already in front, which would bring nothing up.
fn recent_pick<T: Copy + PartialEq>(wins: &[T], front: T, recent: &[T]) -> Option<T> {
    recent.iter().rev().copied().find(|&w| w != front && wins.contains(&w))
        .or_else(|| wins.iter().copied().find(|&w| w != front))
}

/// How long a drag rests on one app button before its app comes forward: one drag tick, just enough to keep the hit
/// test from flickering between neighbouring buttons. Even the 150 ms this used to wait read as the bar taking
/// forever (#265), so the app now comes up the moment the drag settles on its button — and moving the file on to
/// the next button brings that app up just as instantly, its window covering the screen as it arrives.
const BRING_REST_MS: u32 = 30;

/// The tick of timer 46 while a drag is over the bar: the jobs that must keep running while the pointer holds
/// still, because DragOver only answers while it moves.
const DRAG_TICK_MS: u32 = 30;


mod com;
mod dwell;

pub(crate) use dwell::{install, uninstall, bar_press, poll, bring_rest, drag_tick};
