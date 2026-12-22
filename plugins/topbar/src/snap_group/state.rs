use super::*;

use super::geom::{rect_to_arr, arr_to_rect, rects_close};
use super::detect::{detect_groups};
unsafe fn monitor_work_areas() -> HashMap<isize, RECT> {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HMONITOR};
    unsafe extern "system" fn each(mon: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) != 0 {
            (*(lp as *mut HashMap<isize, RECT>)).insert(mon_id(mon), mi.rcWork);
        }
        1
    }
    let mut map: HashMap<isize, RECT> = HashMap::new();
    EnumDisplayMonitors(null_mut(), null(), Some(each), &mut map as *mut _ as LPARAM);
    map
}

/// Refreshes the cached snap groups across all monitors while preserving cached groups that are
/// partially or fully minimized (and whose non-minimized members have not moved out of their slots).
pub(crate) unsafe fn refresh() {
    let mut wins: Vec<HWND> = Vec::new();
    EnumWindows(Some(collect), &mut wins as *mut _ as LPARAM);

    let mon_works = monitor_work_areas();
    let mut by_mon: HashMap<isize, (RECT, Vec<(usize, [i32; 4])>)> = HashMap::new();
    for w in wins {
        if IsWindow(w) == 0 || IsWindowVisible(w) == 0 || IsZoomed(w) != 0 || IsIconic(w) != 0 {
            continue;
        }
        let mon = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        let id = mon_id(mon);
        let Some(&work) = mon_works.get(&id) else { continue };
        let r = rect_to_arr(frame(w));
        by_mon.entry(id).or_insert_with(|| (work, Vec::new())).1.push((w as usize, r));
    }

    let tol = sc(24);
    let mut fresh: Vec<SnapGroup> = Vec::new();
    for (monitor, (work, tiles)) in by_mon {
        for group in detect_groups(rect_to_arr(work), &tiles, tol) {
            let members = group
                .into_iter()
                .map(|(id, r)| SnapMember { hwnd: id as HWND, rect: arr_to_rect(r) })
                .collect();
            fresh.push(SnapGroup { monitor, work, members });
        }
    }

    // Take previous cache before calling Win32 so no RefCell borrow is held across API calls.
    let old = SNAP_GROUPS.take();
    for mut g in old {
        let Some(&work) = mon_works.get(&g.monitor) else { continue };
        if !rects_close(rect_to_arr(work), rect_to_arr(g.work), tol) {
            continue;
        }
        g.members.retain(|m| {
            let w = m.hwnd;
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(w, 14, &mut cloaked as *mut _ as *mut _, 4);
            IsWindow(w) != 0 && IsWindowVisible(w) != 0 && cloaked == 0 && IsZoomed(w) == 0
        });
        if g.members.len() < 2 {
            continue;
        }
        // Reject if any overlapping fresh group contains a member outside `g`.
        // Fresh groups that are strict subsets of `g` (e.g. 2 visible windows of a 3-pane group where the 3rd is minimized)
        // are replaced by the fuller cached group `g`.
        let conflicts = fresh.iter().any(|fg| {
            let shares = fg.members.iter().any(|fm| g.members.iter().any(|gm| gm.hwnd == fm.hwnd));
            let is_strict_subset = fg.members.len() < g.members.len()
                && fg.members.iter().all(|fm| g.members.iter().any(|gm| gm.hwnd == fm.hwnd));
            shares && !is_strict_subset
        });
        if conflicts {
            continue;
        }
        let mut any_minimized = false;
        let mut intact = true;
        for m in &g.members {
            if IsIconic(m.hwnd) != 0 {
                any_minimized = true;
            } else if !rects_close(rect_to_arr(frame(m.hwnd)), rect_to_arr(m.rect), tol) {
                intact = false;
                break;
            }
        }
        if intact && any_minimized {
            fresh.retain(|fg| {
                !(fg.members.len() < g.members.len()
                    && fg.members.iter().all(|fm| g.members.iter().any(|gm| gm.hwnd == fm.hwnd)))
            });
            fresh.push(g);
        }
    }
    SNAP_GROUPS.set(fresh);
}

/// Refreshes snap groups and returns every group that includes at least one window from `wins`, deduplicated.
pub(crate) unsafe fn groups_for_windows(wins: &[HWND]) -> Vec<SnapGroup> {
    refresh();
    SNAP_GROUPS.with_borrow(|all| {
        all.iter()
            .filter(|g| g.members.iter().any(|m| wins.contains(&m.hwnd)))
            .cloned()
            .collect()
    })
}

/// Removes a destroyed or hidden window from cached snap groups, dropping groups with fewer than 2 members.
pub(crate) fn remove_window(w: HWND) {
    SNAP_GROUPS.with_borrow_mut(|all| {
        for g in all.iter_mut() {
            g.members.retain(|m| m.hwnd != w);
        }
        all.retain(|g| g.members.len() >= 2);
    });
}

