use super::*;

static WAS_MAX: Mutex<Vec<usize>> = Mutex::new(Vec::new());
// the thread that switches to other programs' windows
static SWITCH: Mutex<Option<std::sync::mpsc::Sender<(usize, bool)>>> = Mutex::new(None);

/// SetForegroundWindow that also works when the request comes from a keyboard hook (we have not "received input" then).
pub(crate) unsafe fn force_fg(hw: HWND) {
    winrust_common::fg::force(hw);
}

/// Restores a minimized window without injecting a keystroke into whatever was in front: see `fg::force_restore`.
pub(super) unsafe fn force_fg_restore(hw: HWND) {
    winrust_common::fg::force_restore(hw);
}

/// Restores a minimized window without waiting on this thread for the activation: see `fg::force_restore_async`.
pub(super) unsafe fn force_fg_restore_async(hw: HWND) {
    winrust_common::fg::force_restore_async(hw);
}

// The bar is one HWND for many buttons. Use the pressed slot and its final window, not the cursor distance.
#[derive(Clone, Copy, Default)]
pub(crate) struct TogglePress { button: (usize, i32), down: u32, previous: usize }

thread_local! { static LAST_TOGGLE: Cell<Option<(TogglePress, usize)>> = const { Cell::new(None) }; }

impl TogglePress {
    pub(crate) unsafe fn begin(bar: HWND, slot: i32) -> Self {
        Self::at((bar as usize, slot), GetMessageTime() as u32, GetDoubleClickTime())
    }

    pub(super) fn at(button: (usize, i32), down: u32, interval: u32) -> Self {
        // Only a completed single-window action below rearms the sequence. A drag, Shift+click or group breaks it.
        let previous = LAST_TOGGLE.take().filter(|(p, _)| p.button == button && down.wrapping_sub(p.down) <= interval);
        Self { button, down, previous: previous.map_or(0, |(_, w)| w) }
    }

    pub(crate) fn repeats(self, window: usize) -> bool {
        LAST_TOGGLE.set(Some((self, window)));
        self.previous == window
    }

    pub(crate) fn cancel() { LAST_TOGGLE.take(); }
}

/// Records that `w` is being minimized from a maximized state, so `bring` returns it maximized.
pub(crate) unsafe fn note_minimize(w: HWND) {
    let mut v = WAS_MAX.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|&x| x != w as usize && IsWindow(x as HWND) != 0);
    if IsZoomed(w) != 0 {
        v.push(w as usize);
    }
}

/// Switches to a window (Alt+Tab, its button, a preview, a menu). A maximized one comes back maximized in a single step; any
/// other minimized one goes through SwitchToThisWindow, the call Windows' own Alt+Tab makes: it activates and restores in one
/// step. Restoring first and activating after made a fullscreen game get the foreground, lose it to the previous window and
/// get it again; it then gave up on fullscreen (stayed black).
/// Restoring, placing and activating another program's window wait until that program answers, and one that was busy
/// (RustCord drawing, an app stuck for seconds) held the whole bar until then: those windows are switched to on a
/// thread of their own. Only the newest request waits there, so clicks made meanwhile do not replay one after another.
pub(crate) unsafe fn bring(w: HWND) {
    switch_to(w, false);
}

/// The drag resting on an app button (#265): its app comes up the moment the drag settles there, and moving the file
/// on to the next button switches just as fast. The same paths as `bring`, but `fast`: the restore of a minimized
/// window is not confirmed on the bar's thread, because the confirmation spends up to ~120 ms asleep and the tick
/// that runs the bring would stall the bar's own messages — the drag's too — for that long on every app.
pub(crate) unsafe fn bring_fast(w: HWND) {
    switch_to(w, true);
}

unsafe fn switch_to(w: HWND, fast: bool) {
    let mut pid = 0u32;
    GetWindowThreadProcessId(w, &mut pid);
    if pid == windows_sys::Win32::System::Threading::GetCurrentProcessId() {
        return bring_ex(w, fast); // our own windows take the foreground on the bar's thread (fg::force)
    }
    let mut switch = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    if switch.as_ref().is_some_and(|s| s.send((w as usize, fast)).is_ok()) {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel::<(usize, bool)>();
    let started = std::thread::Builder::new().name("switch".into()).spawn(move || {
        while let Ok(mut req) = rx.recv() {
            while let Ok(newer) = rx.try_recv() {
                req = newer;
            }
            unsafe { bring_ex(req.0 as HWND, req.1) };
        }
    });
    if started.is_ok() && tx.send((w as usize, fast)).is_ok() {
        *switch = Some(tx);
    } else {
        bring_ex(w, fast);
    }
}

fn take_maximized(w: HWND) -> bool {
    let mut v = WAS_MAX.lock().unwrap_or_else(|e| e.into_inner());
    let Some(i) = v.iter().position(|&x| x == w as usize) else { return false };
    v.swap_remove(i);
    true
}

pub(crate) unsafe fn restore_card(w: HWND) {
    ShowWindowAsync(w, if take_maximized(w) { SW_SHOWMAXIMIZED } else { SW_RESTORE });
}

unsafe fn bring_ex(w: HWND, fast: bool) {
    // the calls below wait for the window's thread: a hung one would freeze the bar, so only ask and move on
    if IsHungAppWindow(w) != 0 {
        if IsIconic(w) != 0 {
            ShowWindowAsync(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
        return;
    }
    // WPF_RESTORETOMAXIMIZED: the window was maximized before it was minimized, so it must come back maximized.
    const RESTORE_TO_MAX: u32 = 0x0002;
    let mut wp: WINDOWPLACEMENT = zeroed();
    wp.length = size_of::<WINDOWPLACEMENT>() as u32;
    let placed = GetWindowPlacement(w, &mut wp) != 0;
    let was_iconic = IsIconic(w) != 0;
    let remembered = take_maximized(w);
    let was_max = was_iconic && (remembered || (placed && wp.flags & RESTORE_TO_MAX != 0));
    if was_max && placed {
        // show it maximized straight away: SwitchToThisWindow first restores it, and maximizing after visibly flickers
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromRect(&wp.rcNormalPosition, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
            clamp_rect(&mut wp.rcNormalPosition, workspace(mi.rcWork, mi.rcMonitor));
        }
        wp.showCmd = 3; // SW_SHOWMAXIMIZED
        if SetWindowPlacement(w, &wp) == 0 {
            SwitchToThisWindow(w, 1);
        }
        if GetForegroundWindow() != w {
            force_fg(w);
        }
    } else if was_iconic {
        if fast {
            force_fg_restore_async(w); // the activation finishes on its own; nothing here may put this thread to sleep
        } else {
            // `force_restore` confirms the restore before anything else asks for the foreground: `SwitchToThisWindow` returns
            // before the window is actually in front, and following it at once with a foreground call is what left Edge hung
            // (the call itself used to inject an Alt keystroke into whichever window was in front then).
            force_fg_restore(w);
        }
    } else if GetForegroundWindow() != w {
        force_fg(w); // the click that called us owns the foreground, so showing it may not have taken it
    }
}

/// Restores and raises every window in a snap group together, bringing `focus` (if live) to the front last.
pub(crate) unsafe fn bring_group(members: &[HWND], focus: Option<HWND>) {
    let live: Vec<HWND> = members.iter().copied().filter(|&w| IsWindow(w) != 0).collect();
    if live.is_empty() {
        return;
    }
    let last = focus.filter(|w| live.contains(w)).or_else(|| live.last().copied());
    for &w in &live {
        if Some(w) != last {
            bring(w);
        }
    }
    if let Some(w) = last {
        bring(w);
    }
}

/// Most recently active window in `wins`, using a Z-order snapshot with normal windows tiered before topmost overlays.
unsafe fn last_active_in(wins: &[HWND], fg: Option<HWND>) -> Option<HWND> {
    let mut v: Vec<HWND> = Vec::new();
    EnumWindows(Some(collect), &mut v as *mut _ as LPARAM);
    let with_topmost: Vec<(HWND, bool)> = v
        .into_iter()
        .filter(|w| wins.contains(w))
        .map(|w| (w, GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0))
        .collect();
    alt_order::switcher_order(&with_topmost, fg).into_iter().next()
}

/// Handles left-click on a grouped taskbar button when `Opt::GroupClick` is enabled.
/// Returns `true` if handled, or `false` to fall back to the default preview/menu behavior.
pub(crate) unsafe fn click_group(wins: &[HWND]) -> bool {
    let Some(mode) = grouping::GroupClickMode::from_opt(opt(Opt::GroupClick)) else {
        return false;
    };
    let fg = GetForegroundWindow();
    let fg_opt = (!fg.is_null()).then_some(fg);
    let active_fg = fg_opt.filter(|&w| IsIconic(w) == 0);
    let last = last_active_in(wins, fg_opt);
    // Pinned app buttons populate `wins` in EnumWindows Z-order, which shifts after every foreground change;
    // sort a local copy by HWND so Cycle visits every window instead of alternating between the top two.
    let mut ordered: Vec<HWND> = wins.to_vec();
    ordered.sort_unstable_by_key(|&w| w as usize);
    match grouping::group_click_action(mode, &ordered, active_fg, last) {
        None => false,
        Some(grouping::GroupClickAction::Minimize(w)) => {
            note_minimize(w);
            ShowWindowAsync(w, SW_MINIMIZE);
            true
        }
        Some(grouping::GroupClickAction::Focus(w)) => {
            bring(w);
            true
        }
    }
}

pub(crate) fn key_input(vk: u16, flags: u32, tag: usize) -> INPUT {
    let mut i: INPUT = unsafe { zeroed() };
    i.r#type = INPUT_KEYBOARD;
    i.Anonymous.ki.wVk = vk;
    i.Anonymous.ki.dwFlags = flags;
    i.Anonymous.ki.dwExtraInfo = tag;
    i
}

/// Sends an unassigned key tap (`0xE8`) so Windows does not open its own Start menu on `Win` release.
/// Returns `false` when `SendInput` is blocked (e.g. UIPI or kernel anti-cheat while a game is foreground).
pub(crate) unsafe fn tap_e8(tag: usize) -> bool {
    let v = [key_input(0xE8, 0, tag), key_input(0xE8, KEYEVENTF_KEYUP, tag)];
    SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32) == v.len() as u32
}

/// Releases a Win or Alt key with an unassigned 0xE8 tap before it (so no Start menu or window menu bar opens): one
/// SendInput call, so no real key lands in between. false = Windows took nothing or only a part.
pub(crate) unsafe fn masked_release(vk: u16, extended: bool) -> bool {
    let up = KEYEVENTF_KEYUP | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
    let v = [key_input(0xE8, 0, 0), key_input(0xE8, KEYEVENTF_KEYUP, 0), key_input(vk, up, 0)];
    SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32) == v.len() as u32
}

