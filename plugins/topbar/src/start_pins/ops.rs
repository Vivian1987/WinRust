use super::*;

pub(super) fn sanitize_group_name(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !matches!(c, '\r' | '\n' | '[' | ']'))
        .collect::<String>()
        .trim()
        .to_string()
}

pub(super) fn sanitize_group_name_or_default(raw: &str, default_group_name: &str) -> String {
    let clean = sanitize_group_name(raw);
    if !clean.is_empty() {
        return clean;
    }
    let fallback = sanitize_group_name(default_group_name);
    if fallback.is_empty() { DEFAULT_GROUP_NAME.to_string() } else { fallback }
}

pub(super) fn flush_group(items: &mut Vec<StartItem>, pending: &mut Option<(String, Vec<String>)>) {
    if let Some((name, mut apps)) = pending.take() {
        match apps.len() {
            0 => {}
            1 => items.push(StartItem::App(apps.remove(0))),
            _ => items.push(StartItem::Group { name, apps }),
        }
    }
}

pub const fn reorder_index(from: usize, target: usize, rel_x: i32, cell_w: i32) -> usize {
    if from == target || cell_w <= 0 {
        return target;
    }
    if rel_x < cell_w / 2 {
        if from < target { target - 1 } else { target }
    } else if from <= target {
        target
    } else {
        target + 1
    }
}

pub const fn classify_drop(dragged_is_group: bool, from: usize, target: usize, rel_x: i32, cell_w: i32) -> DropAction {
    if from == target || cell_w <= 0 {
        return DropAction::Reorder(target);
    }
    if !dragged_is_group {
        let lo = cell_w * 7 / 25;
        let hi = cell_w * 18 / 25;
        if rel_x >= lo && rel_x <= hi {
            return DropAction::StackOn(target);
        }
    }
    DropAction::Reorder(reorder_index(from, target, rel_x, cell_w))
}
