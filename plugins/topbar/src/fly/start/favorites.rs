//! Start menu favorites / pinned-row computation.

use super::*;
use super::layout::row_h;
use super::layout::{CAP_H, born_of};

pub(in crate::fly) const FAV_H: i32 = 104; // the first row, with the room for the hairline under the tiles
pub(in crate::fly) const FAV_ROW: i32 = 96; // every further row
pub(in crate::fly) const FAV_N: usize = 6; // tiles in a row
pub(super) const FAV_ROWS: usize = 4;
pub(in crate::fly) fn fav_on() -> bool {
    QUERY.with_borrow(|q| q.is_empty()) && fav_show()
}
/// The favourites are part of this Start, whether a search hides them right now or not.
pub(super) fn fav_show() -> bool {
    crate::mac() && i18n::style::glass_cfg().favorites && !favorites().is_empty()
}

/// Whether favourites lead: the query is empty and no list row was explicitly chosen.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn favorites_lead(query_empty: bool, favorites_visible: bool, chosen: bool) -> bool {
    query_empty && favorites_visible && !chosen
}

/// Whether the macOS-style favourites lead: only until the user chooses a list row explicitly.
pub(in crate::fly) fn favs_lead() -> bool {
    favorites_lead(QUERY.with_borrow(|q| q.is_empty()), fav_on(), CHOSEN.get())
}
/// Start's quick access in the macOS style: the apps pinned to Start, then the ones opened most. As many rows of
/// six as the settings ask for (two unless changed); more pins than those hold open further rows, up to four
/// (indices into APPS; folders are left out).
pub(in crate::fly) fn favorites() -> Vec<usize> {
    // asked for on every layout and every pointer move: worked out a few times a second at most
    thread_local! { static LAST: RefCell<(u64, usize, Vec<usize>)> = const { RefCell::new((0, 0, Vec::new())) }; }
    let n = APPS.lock().unwrap().len();
    let now = unsafe { now_ms() };
    if let Some(v) = LAST.with_borrow(|l| (now.saturating_sub(l.0) < 400 && l.1 == n).then(|| l.2.clone())) {
        return v;
    }
    let v = favorites_now();
    LAST.set((now, n, v.clone()));
    v
}

/// What a pinned file is called: a program by the name it goes by (its Start menu name, else what the file says of
/// itself), anything else by its file name.
pub(super) fn pin_name(p: &str) -> String {
    let stem = std::path::Path::new(p).file_stem().unwrap_or_default().to_string_lossy().to_string();
    let plain: String = stem.chars().take(1).flat_map(char::to_uppercase).chain(stem.chars().skip(1)).collect();
    if !p.to_lowercase().ends_with(".exe") {
        return winrust_common::tables::start_name(&plain).to_owned();
    }
    let exe = p.to_lowercase();
    let known = unsafe { crate::mac::real_name(&exe, null_mut(), "") };
    let known = if known.is_empty() { unsafe { crate::mac::app_name(&exe) } } else { known };
    // a file that only says its own name as it is spelled on disk ("chatgpt") reads better with a capital
    if known.is_empty() || known == stem { plain } else { known }
}

/// A pin that still leads somewhere: a store app, or a file that is there. A shortcut pinned from the dock is gone
/// once it is unpinned there, and its tile would be a name without an icon that opens nothing.
pub(super) fn pin_alive(p: &str) -> bool {
    p.starts_with("shell:") || std::path::Path::new(p).exists()
}

pub(super) fn favorites_now() -> Vec<usize> {
    let pinned: Vec<String> = lock_pins().all_paths().into_iter().filter(|p| pin_alive(p)).map(str::to_string).collect();
    // names first: looking one up reads the Start menu's name table, which is not to be held together with APPS
    let named: Vec<(Vec<u16>, String)> = pinned.iter().map(|p| (wide(p), pin_name(p))).collect();
    let mut apps = APPS.lock().unwrap();
    // A pin is a Start menu shortcut or any program pinned from the dock ("Add to Start"), which the app list does
    // not hold: those join it here, as they do in the list below. Left out, they never became tiles.
    let mut v: Vec<usize> = named
        .into_iter()
        .map(|(w, name)| {
            apps.iter().position(|a| a.path == w).unwrap_or_else(|| {
                apps.push(AppEntry::new(name, w, false));
                apps.len() - 1
            })
        })
        .collect();
    let stem = |a: &AppEntry| {
        if a.is_store { a.lower.clone() } else { std::path::Path::new(&a.path_str).file_stem().unwrap_or_default().to_string_lossy().to_lowercase() }
    };
    let mut used: Vec<(u32, usize)> = apps
        .iter()
        .enumerate()
        .filter(|(i, a)| i18n::style::glass_cfg().mostused && !a.is_group && !v.contains(i))
        .map(|(i, a)| (crate::uses(&stem(a)), i))
        .filter(|(n, _)| *n > 0)
        .collect();
    used.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let pins = v.len();
    v.extend(used.into_iter().map(|(_, i)| i));
    // one tile per app: a pin and a Start menu shortcut of the same name are the same app here
    let mut seen: Vec<String> = vec![];
    let (mut at, mut kept_pins) = (0, 0usize);
    v.retain(|&i| {
        let pin = at < pins;
        at += 1;
        let n = apps[i].lower.clone();
        let keep = !seen.contains(&n) && { seen.push(n); true };
        kept_pins += (keep && pin) as usize;
        keep
    });
    // the rows the settings ask for, more when the pins need them; the most opened apps fill up what the pins leave.
    // Never so many that the list under them has no room for three apps.
    let px = match BAR_ROOM.get() { 0 => unsafe { pop_room() }, other => other };
    let room = (px as f32 / SCALE.get()) as i32;
    let fit = ((room - fav_y() - FAV_H - CAP_H - row_h() * 3 - foot()) / FAV_ROW + 1).max(1) as usize;
    let want = (i18n::style::glass_cfg().rows as usize).max(kept_pins.div_ceil(FAV_N));
    v.truncate(want.clamp(1, FAV_ROWS.min(fit)) * FAV_N);
    v
}
