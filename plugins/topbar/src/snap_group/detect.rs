
use super::geom::{width, height, area, intersect, clamp_to, union_area, near, overlaps_range};
fn touching_edges(idx: usize, members: &[(usize, [i32; 4])], work: [i32; 4], tol: i32) -> u8 {
    let r = members[idx].1;
    let mut count = 0u8;
    // Left edge touches work.left or another member's right edge with overlapping vertical span.
    if near(r[0], work[0], tol)
        || members.iter().enumerate().any(|(j, (_, o))| j != idx && near(r[0], o[2], tol) && overlaps_range(r[1], r[3], o[1], o[3], tol))
    {
        count += 1;
    }
    // Right edge touches work.right or another member's left edge.
    if near(r[2], work[2], tol)
        || members.iter().enumerate().any(|(j, (_, o))| j != idx && near(r[2], o[0], tol) && overlaps_range(r[1], r[3], o[1], o[3], tol))
    {
        count += 1;
    }
    // Top edge touches work.top or another member's bottom edge with overlapping horizontal span.
    if near(r[1], work[1], tol)
        || members.iter().enumerate().any(|(j, (_, o))| j != idx && near(r[1], o[3], tol) && overlaps_range(r[0], r[2], o[0], o[2], tol))
    {
        count += 1;
    }
    // Bottom edge touches work.bottom or another member's top edge.
    if near(r[3], work[3], tol)
        || members.iter().enumerate().any(|(j, (_, o))| j != idx && near(r[3], o[1], tol) && overlaps_range(r[0], r[2], o[0], o[2], tol))
    {
        count += 1;
    }
    count
}

fn tile_eligible(r: [i32; 4], work: [i32; 4], work_area: i64, tol: i32) -> bool {
    if width(r) <= 0 || height(r) <= 0 {
        return false;
    }
    let tol64 = i64::from(tol);
    if i64::from(r[0]) < i64::from(work[0]) - tol64
        || i64::from(r[1]) < i64::from(work[1]) - tol64
        || i64::from(r[2]) > i64::from(work[2]) + tol64
        || i64::from(r[3]) > i64::from(work[3]) + tol64
    {
        return false;
    }
    let a = area(clamp_to(r, work));
    // Reject tiny dialogs (< 8%) and full-work-area windows (>= 85%).
    a.saturating_mul(100) >= work_area.saturating_mul(8) && a.saturating_mul(100) < work_area.saturating_mul(85)
}

fn compatible(a: [i32; 4], b: [i32; 4], work: [i32; 4], tol: i32) -> bool {
    let ca = clamp_to(a, work);
    let cb = clamp_to(b, work);
    let inter = intersect(ca, cb);
    let iw = width(inter);
    let ih = height(inter);
    if iw == 0 || ih == 0 {
        return true;
    }
    let ia = iw.saturating_mul(ih);
    let min_area = area(ca).min(area(cb));
    if min_area <= 0 {
        return false;
    }
    ia.saturating_mul(100) <= min_area.saturating_mul(4) && iw.min(ih) <= i64::from(tol)
}

fn work_edges_touching(r: [i32; 4], work: [i32; 4], tol: i32) -> u8 {
    u8::from(near(r[0], work[0], tol))
        + u8::from(near(r[1], work[1], tol))
        + u8::from(near(r[2], work[2], tol))
        + u8::from(near(r[3], work[3], tol))
}

fn flush_neighbors(a: [i32; 4], b: [i32; 4], tol: i32) -> bool {
    let min_h = height(a).min(height(b));
    let v_ov = i64::from(a[3].min(b[3])).saturating_sub(i64::from(a[1].max(b[1]))).max(0);
    if (near(a[2], b[0], tol) || near(b[2], a[0], tol)) && min_h > 0 && v_ov.saturating_mul(2) >= min_h {
        return true;
    }
    let min_w = width(a).min(width(b));
    let h_ov = i64::from(a[2].min(b[2])).saturating_sub(i64::from(a[0].max(b[0]))).max(0);
    (near(a[3], b[1], tol) || near(b[3], a[1], tol)) && min_w > 0 && h_ov.saturating_mul(2) >= min_w
}

fn is_connected(members: &[(usize, [i32; 4])], tol: i32) -> bool {
    if members.is_empty() {
        return false;
    }
    let mut seen = vec![false; members.len()];
    let mut stack = vec![0usize];
    seen[0] = true;
    while let Some(i) = stack.pop() {
        for j in 0..members.len() {
            if !seen[j] && flush_neighbors(members[i].1, members[j].1, tol) {
                seen[j] = true;
                stack.push(j);
            }
        }
    }
    seen.into_iter().all(|v| v)
}

fn validate_group(members: &[(usize, [i32; 4])], work: [i32; 4], work_area: i64, tol: i32) -> bool {
    if members.len() < 2 {
        return false;
    }
    let clamped: Vec<[i32; 4]> = members.iter().map(|&(_, r)| clamp_to(r, work)).collect();
    let covered = union_area(&clamped);
    let bbox = clamped.iter().fold(clamped[0], |b, r| [b[0].min(r[0]), b[1].min(r[1]), b[2].max(r[2]), b[3].max(r[3])]);
    let tol64 = i64::from(tol);
    let full_width = i64::from(bbox[0]) <= i64::from(work[0]) + tol64 && i64::from(bbox[2]) >= i64::from(work[2]) - tol64;
    let full_height = i64::from(bbox[1]) <= i64::from(work[1]) + tol64 && i64::from(bbox[3]) >= i64::from(work[3]) - tol64;

    // Full tiling: covers >= 80% of the work area, spans both axes, every member touches >= 2 edges.
    let full_tiling = covered.saturating_mul(100) >= work_area.saturating_mul(80)
        && full_width
        && full_height
        && (0..members.len()).all(|k| touching_edges(k, members, work, tol) >= 2);
    if full_tiling {
        return true;
    }

    // Partial snap group (e.g. 2 of 3 columns on an ultrawide, 2 of 4 quadrants, or 1+1 of a 1+2 split):
    // covers >= 45% of the work area, spans at least one full axis, every member is anchored to >= 2 work edges,
    // and all members form one connected flush cluster.
    covered.saturating_mul(100) >= work_area.saturating_mul(45)
        && (full_width || full_height)
        && members.iter().all(|&(_, r)| work_edges_touching(r, work, tol) >= 2)
        && is_connected(members, tol)
}

fn build_group(anchor: usize, tiles: &[(usize, [i32; 4])], candidates: &[usize], work: [i32; 4], tol: i32) -> (Vec<usize>, Vec<(usize, [i32; 4])>) {
    let mut indices = vec![anchor];
    let mut members = vec![tiles[anchor]];
    for &j in candidates {
        if j == anchor {
            continue;
        }
        let cand = tiles[j];
        if members.iter().all(|&(_, m)| compatible(m, cand.1, work, tol)) {
            indices.push(j);
            members.push(cand);
        }
    }
    (indices, members)
}

/// Detects non-overlapping snapped window groups from top-to-bottom Z-order `tiles` on one monitor.
/// Each returned group is sorted left-to-right, then top-to-bottom.
pub(crate) fn detect_groups(work: [i32; 4], tiles: &[(usize, [i32; 4])], tol: i32) -> Vec<Vec<(usize, [i32; 4])>> {
    let tol = tol.max(0);
    let work_area = area(work);
    if work_area <= 0 || tiles.len() < 2 {
        return Vec::new();
    }
    let eligible: Vec<bool> = tiles.iter().map(|&(_, r)| tile_eligible(r, work, work_area, tol)).collect();
    let mut assigned = vec![false; tiles.len()];
    let mut groups = Vec::new();
    for i in 0..tiles.len() {
        if assigned[i] || !eligible[i] {
            continue;
        }
        // First pass: greedy in Z-order (preserves topmost pairing for stacked snap groups).
        let z_cands: Vec<usize> = ((i + 1)..tiles.len()).filter(|&j| !assigned[j] && eligible[j]).collect();
        let (mut indices, mut members) = build_group(i, tiles, &z_cands, work, tol);
        if !validate_group(&members, work, work_area, tol) {
            // Second pass: prefer work-edge-aligned tiles, largest first, so a floating background window
            // sandwiched in Z-order cannot block a snapped window from pairing with its partner.
            let mut snap_cands: Vec<usize> = ((i + 1)..tiles.len())
                .filter(|&j| !assigned[j] && eligible[j] && work_edges_touching(tiles[j].1, work, tol) >= 2)
                .collect();
            snap_cands.sort_by_key(|&j| (std::cmp::Reverse(area(clamp_to(tiles[j].1, work))), j));
            (indices, members) = build_group(i, tiles, &snap_cands, work, tol);
            if !validate_group(&members, work, work_area, tol) {
                continue;
            }
        }
        for idx in indices {
            assigned[idx] = true;
        }
        members.sort_by_key(|&(_, r)| (r[0], r[1]));
        groups.push(members);
    }
    groups
}

