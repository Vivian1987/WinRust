//! A precision touchpad's HID reports, turned into frames of touching contacts in millimetres. Pure (host-tested); touchpad.rs
//! reads the reports through Raw Input and the HID parser.

/// One axis of a finger: logical values to millimetres from the left / top edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Axis {
    pub min: i32,
    pub mm: f32, // per logical unit
}

impl Axis {
    pub(crate) fn at(self, v: u32) -> f32 {
        (v as i64 - self.min as i64) as f32 * self.mm
    }
}

/// Millimetres per logical unit from a value's HID caps: its logical and physical ranges and unit (HID 1.11, 6.2.2.7).
/// None when the pad gives no physical size (physical range missing or zero, no length unit).
pub(crate) fn mm_per_unit(logical: (i32, i32), physical: (i32, i32), units: u32, units_exp: u32) -> Option<f32> {
    // the low nibble is the system, the next the length exponent: 0x11 = SI linear cm, 0x13 = English linear inch
    let unit_mm = match units & 0xFF {
        0x11 => 10.0,
        0x13 => 25.4,
        _ => return None,
    };
    let exp = (units_exp & 0xF) as i32;
    let exp = if exp >= 8 { exp - 16 } else { exp }; // a 4-bit two's complement
    let (lspan, pspan) = (logical.1 as i64 - logical.0 as i64, physical.1 as i64 - physical.0 as i64);
    (lspan > 0 && pspan > 0).then(|| pspan as f32 * 10f32.powi(exp) * unit_mm / lspan as f32)
}

/// The frame being put together from the pad's reports. A hybrid-mode pad sends one finger (or a few) per report and the contact
/// count only in the first report of a frame; a parallel-mode pad sends a whole frame in one report.
#[derive(Debug, Default)]
pub(crate) struct Frames {
    expected: usize,
    seen: usize,
    pts: Vec<(f32, f32)>,
}

impl Frames {
    /// One report: its contact count (None or 0 when it continues a frame) and the fingers read from it as (touching, point).
    /// Calls `done` with each complete frame's touching points; an unfinished frame is given as it is when the next one starts.
    pub(crate) fn report(&mut self, count: Option<u32>, fingers: impl IntoIterator<Item = (bool, (f32, f32))>, mut done: impl FnMut(&[(f32, f32)])) {
        if let Some(c) = count.filter(|&c| c > 0) {
            if self.seen > 0 {
                done(&self.pts);
            }
            self.expected = c as usize;
            self.seen = 0;
            self.pts.clear();
        }
        for (tip, p) in fingers {
            if self.seen >= self.expected {
                break; // the rest of a parallel report's slots are unused
            }
            self.seen += 1;
            if tip {
                self.pts.push(p);
            }
        }
        if self.expected > 0 && self.seen >= self.expected {
            done(&self.pts);
            self.pts.clear();
            self.seen = 0;
            self.expected = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(f: &mut Frames, count: Option<u32>, fingers: &[(bool, (f32, f32))]) -> Vec<Vec<(f32, f32)>> {
        let mut out = vec![];
        f.report(count, fingers.iter().copied(), |p| out.push(p.to_vec()));
        out
    }

    #[test]
    fn physical_size_in_millimetres() {
        // 0..1216 logical over 0..1216 hundredths of a cm (the usual PTP report): 0.1 mm per unit
        assert!((mm_per_unit((0, 1216), (0, 1216), 0x11, 0x0E).unwrap() - 0.1).abs() < 1e-6);
        // inches, exponent -2: 0..400 hundredths of an inch (101.6 mm) over 0..4000 = 0.0254 mm per unit
        assert!((mm_per_unit((0, 4000), (0, 400), 0x13, 0x0E).unwrap() - 0.0254).abs() < 1e-6);
        assert_eq!(mm_per_unit((0, 1000), (0, 0), 0x11, 0x0E), None); // no physical range
        assert_eq!(mm_per_unit((0, 1000), (0, 1000), 0, 0), None); // no unit
        assert_eq!(mm_per_unit((5, 5), (0, 100), 0x11, 0), None);
        assert_eq!(Axis { min: 100, mm: 0.5 }.at(300), 100.0);
    }

    #[test]
    fn hybrid_mode_frames_are_put_together_from_one_finger_reports() {
        let mut f = Frames::default();
        assert!(run(&mut f, Some(3), &[(true, (1.0, 1.0))]).is_empty());
        assert!(run(&mut f, None, &[(true, (2.0, 1.0))]).is_empty());
        assert_eq!(run(&mut f, Some(0), &[(false, (3.0, 1.0))]), vec![vec![(1.0, 1.0), (2.0, 1.0)]]); // a lifted finger is not in it
        // the next frame starts clean
        assert_eq!(run(&mut f, Some(1), &[(true, (9.0, 9.0))]), vec![vec![(9.0, 9.0)]]);
    }

    #[test]
    fn parallel_mode_frames_come_in_one_report_and_unused_slots_are_skipped() {
        let mut f = Frames::default();
        let slots = [(true, (1.0, 0.0)), (true, (2.0, 0.0)), (true, (7.0, 7.0)), (true, (8.0, 8.0))];
        assert_eq!(run(&mut f, Some(2), &slots), vec![vec![(1.0, 0.0), (2.0, 0.0)]]);
        // all fingers lifted: an empty frame (the tracker's "lifted")
        assert_eq!(run(&mut f, Some(2), &[(false, (1.0, 0.0)), (false, (2.0, 0.0))]), vec![Vec::<(f32, f32)>::new()]);
    }

    #[test]
    fn a_lost_report_gives_the_unfinished_frame_when_the_next_starts() {
        let mut f = Frames::default();
        run(&mut f, Some(3), &[(true, (1.0, 1.0))]);
        run(&mut f, None, &[(true, (2.0, 1.0))]); // the third finger's report is lost
        let out = run(&mut f, Some(1), &[(true, (5.0, 5.0))]);
        assert_eq!(out, vec![vec![(1.0, 1.0), (2.0, 1.0)], vec![(5.0, 5.0)]]);
        // reports with no frame started are ignored
        assert!(run(&mut f, None, &[(true, (1.0, 1.0))]).is_empty());
    }
}
