//! topbar: detects and caches snapped window groups per monitor from visible DWM frame bounds.
//! Pure geometry functions use `[i32; 4]` (`[left, top, right, bottom]`) so they compile and test without Win32 UI.

use super::*;

#[derive(Clone, Copy)]
pub(crate) struct SnapMember {
    pub hwnd: HWND,
    pub rect: RECT,
}

#[derive(Clone)]
pub(crate) struct SnapGroup {
    pub monitor: isize,
    pub work: RECT,
    pub members: Vec<SnapMember>,
}

thread_local! {
    static SNAP_GROUPS: RefCell<Vec<SnapGroup>> = const { RefCell::new(Vec::new()) };
}

mod geom;
mod detect;
mod state;

pub(crate) use geom::project_pane;
#[cfg(test)]
use geom::arr_to_rect;
#[cfg(test)]
use detect::detect_groups;
pub(crate) use state::{refresh, groups_for_windows, remove_window};

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: [i32; 4] = [0, 0, 1920, 1032];

    #[test]
    fn detects_two_up_split() {
        let tiles = [(1, [0, 0, 960, 1032]), (2, [960, 0, 1920, 1032])];
        let groups = detect_groups(WORK, &tiles, 20);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn detects_three_column_split_sorted_left_to_right() {
        let tiles = [(3, [1280, 0, 1920, 1032]), (1, [0, 0, 640, 1032]), (2, [640, 0, 1280, 1032])];
        let groups = detect_groups(WORK, &tiles, 20);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2, 3]);
    }

    #[test]
    fn detects_one_plus_two_split() {
        let tiles = [
            (1, [0, 0, 960, 1032]),
            (2, [960, 0, 1920, 516]),
            (3, [960, 516, 1920, 1032]),
        ];
        let groups = detect_groups(WORK, &tiles, 20);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2, 3]);
    }

    #[test]
    fn detects_two_by_two_grid() {
        let tiles = [
            (4, [960, 516, 1920, 1032]),
            (2, [960, 0, 1920, 516]),
            (3, [0, 516, 960, 1032]),
            (1, [0, 0, 960, 516]),
        ];
        let groups = detect_groups(WORK, &tiles, 20);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 3, 2, 4]);
    }

    #[test]
    fn rejects_lone_half_snapped_window() {
        let tiles = [(1, [0, 0, 960, 1032])];
        assert!(detect_groups(WORK, &tiles, 20).is_empty());
    }

    #[test]
    fn rejects_overlapping_floating_windows() {
        let tiles = [(1, [100, 100, 1100, 900]), (2, [400, 150, 1400, 950])];
        assert!(detect_groups(WORK, &tiles, 20).is_empty());
    }

    #[test]
    fn floating_dialog_on_top_does_not_block_underlying_group() {
        let tiles = [
            (99, [600, 200, 1320, 800]), // floating window spanning center (~21%)
            (1, [0, 0, 960, 1032]),
            (2, [960, 0, 1920, 1032]),
        ];
        let groups = detect_groups(WORK, &tiles, 20);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn detects_two_stacked_groups_on_same_monitor() {
        let tiles = [
            (1, [0, 0, 960, 1032]),
            (2, [960, 0, 1920, 1032]),
            (3, [0, 0, 960, 1032]),
            (4, [960, 0, 1920, 1032]),
        ];
        let groups = detect_groups(WORK, &tiles, 20);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(groups[1].iter().map(|t| t.0).collect::<Vec<_>>(), vec![3, 4]);
    }

    #[test]
    fn accepts_slight_dpi_gap_tolerance() {
        let tiles = [(1, [0, 0, 954, 1028]), (2, [966, 0, 1920, 1028])];
        let groups = detect_groups(WORK, &tiles, 20);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
    }

    #[test]
    fn detects_on_negative_secondary_monitor_coords() {
        let neg_work = [-1920, -200, 0, 880];
        let tiles = [(1, [-1920, -200, -960, 880]), (2, [-960, -200, 0, 880])];
        let groups = detect_groups(neg_work, &tiles, 20);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn background_floating_window_does_not_steal_snapped_partner() {
        // Left half, then a floating window on the right in Z-order, then the real right half underneath.
        let tiles = [
            (1, [0, 0, 960, 1032]),
            (50, [1050, 120, 1650, 620]),
            (2, [960, 0, 1920, 1032]),
        ];
        let groups = detect_groups(WORK, &tiles, 20);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn project_pane_scales_proportionally_and_handles_edge_cases() {
        let canvas = [10, 30, 210, 130]; // 200x100
        let left = project_pane(canvas, WORK, [0, 0, 960, 1032], 2).unwrap();
        let right = project_pane(canvas, WORK, [960, 0, 1920, 1032], 2).unwrap();
        assert_eq!(left, [10, 30, 108, 130]);
        assert_eq!(right, [112, 30, 210, 130]);
        assert!(project_pane([0, 0, 0, 100], WORK, [0, 0, 960, 1032], 1).is_none());
        assert!(project_pane(canvas, [0, 0, 0, 0], [0, 0, 960, 1032], 1).is_none());
        assert!(project_pane(canvas, WORK, [500, 500, 500, 600], 1).is_none());
    }

    #[test]
    fn detects_partial_two_of_three_columns() {
        let ultrawide_work = [60, 0, 2560, 1080];
        let tiles = [(1, [60, 0, 891, 1080]), (2, [891, 0, 1725, 1080])];
        let groups = detect_groups(ultrawide_work, &tiles, 24);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn detects_partial_two_of_three_columns_with_floating_window_in_third_column() {
        let ultrawide_work = [60, 0, 2560, 1080];
        let tiles = [
            (1, [60, 0, 891, 1080]),
            (99, [1800, 120, 2400, 720]), // floating window inside 3rd column (touches 0 work edges)
            (2, [891, 0, 1725, 1080]),
        ];
        let groups = detect_groups(ultrawide_work, &tiles, 24);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn detects_partial_two_of_four_quadrants() {
        let tiles = [(1, [0, 0, 960, 516]), (2, [0, 516, 960, 1032])];
        let groups = detect_groups(WORK, &tiles, 24);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn detects_partial_left_half_plus_top_right() {
        let tiles = [(1, [0, 0, 960, 1032]), (2, [960, 0, 1920, 516])];
        let groups = detect_groups(WORK, &tiles, 24);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].iter().map(|t| t.0).collect::<Vec<_>>(), vec![1, 2]);
    }

    #[test]
    fn rejects_disconnected_opposite_quadrants() {
        let tiles = [(1, [0, 0, 960, 516]), (2, [960, 516, 1920, 1032])];
        assert!(detect_groups(WORK, &tiles, 24).is_empty());
    }

    #[test]
    fn rejects_floating_window_next_to_snapped_half() {
        let tiles = [(1, [0, 0, 960, 1032]), (2, [960, 100, 1560, 800])];
        assert!(detect_groups(WORK, &tiles, 24).is_empty());
    }

    #[test]
    fn remove_window_drops_groups_below_two_members() {
        let w1 = 0x101usize as HWND;
        let w2 = 0x102usize as HWND;
        let w3 = 0x103usize as HWND;
        let r = arr_to_rect([0, 0, 640, 1032]);
        let work = arr_to_rect(WORK);
        SNAP_GROUPS.set(vec![SnapGroup {
            monitor: 0,
            work,
            members: vec![SnapMember { hwnd: w1, rect: r }, SnapMember { hwnd: w2, rect: r }, SnapMember { hwnd: w3, rect: r }],
        }]);
        remove_window(w1);
        assert_eq!(SNAP_GROUPS.with_borrow(|g| g.len()), 1);
        assert_eq!(SNAP_GROUPS.with_borrow(|g| g[0].members.len()), 2);
        remove_window(w2);
        assert!(SNAP_GROUPS.with_borrow(|g| g.is_empty()));
    }
}
