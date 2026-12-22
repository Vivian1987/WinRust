use super::*;

/// What sits in slot `i` of the row: `first` = Start before the lead buttons (#226), `corner` = Start is not in the row at all.
pub(crate) fn slot_key(i: i32, lead: &[i32], first: bool, corner: bool) -> i32 {
    let n = lead.len() as i32;
    if corner {
        return if i < n { lead[i as usize] } else { i - n + 1 };
    }
    match i - first as i32 {
        -1 => 0,
        k if k < n => lead[k as usize],
        _ => i - n,
    }
}

pub(crate) fn compute_widths(avail: i32, gap: i32, compact_n: i32, labeled_n: i32, icon_min: i32, icon_max: i32, label_max: i32, fit: bool) -> (i32, i32) {
    if fit {
        return (icon_max, label_max);
    }
    let total = (compact_n + labeled_n).max(1);
    let gaps = (total - 1).max(0) * gap;
    if labeled_n > 0 && avail - gaps - compact_n * icon_max >= labeled_n * icon_max {
        let lw = ((avail - gaps - compact_n * icon_max) / labeled_n).clamp(icon_max, label_max);
        (icon_max, lw)
    } else {
        let bw = ((avail - gaps) / total).clamp(icon_min, icon_max);
        (bw, bw)
    }
}

/// The x to draw `key` at when its slot is at `target`: a step of the glide from where it was; asks for another frame until it arrives.
/// With Windows' animation effects off it sits at the target at once.
pub(crate) fn slide_x(key: &Option<DragButton>, target: i32) -> i32 {
    let Some(key) = key else { return target };
    if !winrust_common::motion::enabled() {
        SLIDE.with_borrow_mut(|v| {
            if let Some(i) = v.iter().position(|(k, _)| k == key) {
                v[i].1 = target as f32;
            } else {
                v.push((key.clone(), target as f32));
            }
        });
        return target;
    }
    SLIDE.with_borrow_mut(|v| {
        let at = match v.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e,
            None => { v.push((key.clone(), target as f32)); v.last_mut().unwrap() }
        };
        let d = target as f32 - at.1;
        at.1 = if d.abs() < 1.0 { target as f32 } else { at.1 + d * 0.3 };
        if at.1 != target as f32 { BUSY.set(true); }
        at.1.round() as i32
    })
}

pub(crate) fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) -> bool {
    if from >= items.len() || to >= items.len() || from == to { return false; }
    let item = items.remove(from);
    items.insert(to, item);
    true
}

pub(crate) fn button_key(index: i32) -> Option<DragButton> {
    if index < 1 { return None; }
    BTNS.with_borrow(|b| b.get(index as usize).and_then(key_for_button))
}

impl ButtonDrag {
    pub(crate) fn track(&mut self, x: i32, y: i32, under: impl FnOnce() -> Option<DragButton>) -> Option<DragButton> {
        self.cur_x = x;
        if !self.moved && ((x - self.start_x).abs() >= sc(4) || (y - self.start_y).abs() >= sc(4)) {
            self.moved = under().as_ref() != Some(&self.button);
        }
        self.moved.then(|| self.button.clone())
    }
}

pub(crate) fn key_for_button(button: &Btn) -> Option<DragButton> {
    match button.pin {
        Some(i) => PINS.with_borrow(|pins| pins.get(i).map(|p| DragButton::Pin(p.lnk.clone()))),
        None => button.wins.first().map(|w| DragButton::Window(*w as isize)),
    }
}

pub(crate) fn save_button_order() {
    BUTTON_ORDER.with_borrow(|order| {
        let pins = order.iter().filter_map(|key| match key { DragButton::Pin(path) => Some(std::path::Path::new(&wstr_of(path)).file_name().unwrap_or_default().to_string_lossy().into_owned()), _ => None }).collect::<Vec<_>>().join("\n");
        let _ = std::fs::write(appdata_file("topbar-pin-order.txt"), pins);
    });
}

pub(crate) fn reorder_buttons(from: DragButton, to: DragButton) {
    let changed = BUTTON_ORDER.with_borrow_mut(|order| {
        if let (Some(from), Some(to)) = (order.iter().position(|x| *x == from), order.iter().position(|x| *x == to)) {
            move_item(order, from, to)
        } else {
            false
        }
    });
    if changed {
        let pins: Vec<Vec<u16>> = BUTTON_ORDER.with_borrow(|order| order.iter().filter_map(|key| match key { DragButton::Pin(path) => Some(path.clone()), _ => None }).collect());
        PINS.with_borrow_mut(|items| items.sort_by_key(|item| pins.iter().position(|p| *p == item.lnk).unwrap_or(usize::MAX)));
        refresh_buttons();
    }
}

pub(crate) unsafe fn drag_target(hwnd: HWND, x: i32, y: i32) -> Option<DragButton> {
    let mut rect: RECT = zeroed();
    GetClientRect(hwnd, &mut rect);
    let (axis, length) = if vert() { (y, rect.bottom) } else { (x, rect.right) };
    let layout = layout(length);
    let count = primary_n() as i32;
    let lead = layout.lead - i32::from(i18n::style::start_left()); // the same slots as Layout::btn_pos
    let limit = if mac_dock() { layout.apps.0 - mac::divider_room() } else { layout.apps.0 };
    let slot = if layout.btn_x.is_empty() {
        drag_slot(axis, layout.x0, layout.bw, layout.gap, count, limit, lead)
    } else if count <= 1 || axis < if mac_dock() { mac::apps_x0() } else { layout.x0 } || axis >= limit {
        None
    } else {
        let n = (count as usize).min(layout.btn_x.len());
        Some((1..n).find(|&i| axis < layout.btn_x[i] + layout.btn_w[i] + layout.gap / 2).unwrap_or(n - 1) as i32)
    };
    slot.and_then(button_key)
}

/// The button under `axis`: button i sits in slot i + `lead` from x0 (Layout::btn_pos); Start (0) is never a target.
pub(crate) fn drag_slot(axis: i32, x0: i32, bw: i32, gap: i32, count: i32, apps_left: i32, lead: i32) -> Option<i32> {
    if count <= 1 || bw <= 0 || gap < 0 || axis < x0 || axis >= apps_left { return None; }
    Some(((axis - x0 + gap / 2) / (bw + gap) - lead).clamp(1, count - 1))
}
