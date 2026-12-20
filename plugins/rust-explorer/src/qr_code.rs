//! Pure-Rust ISO/IEC 18004 QR Code encoder (Byte mode, EC Level L, versions 1..=10).

// RS block specs for EC Level L, versions 1..=10: (count1, total1, data1, count2, total2, data2)
const RS_L: [(usize, usize, usize, usize, usize, usize); 10] = [
    (1, 26, 19, 0, 0, 0),    // V1 (21x21)
    (1, 44, 34, 0, 0, 0),    // V2 (25x25)
    (1, 70, 55, 0, 0, 0),    // V3 (29x29)
    (1, 100, 80, 0, 0, 0),   // V4 (33x33)
    (1, 134, 108, 0, 0, 0),  // V5 (37x37)
    (2, 86, 68, 0, 0, 0),    // V6 (41x41)
    (2, 98, 78, 0, 0, 0),    // V7 (45x45)
    (2, 121, 97, 0, 0, 0),   // V8 (49x49)
    (2, 146, 116, 0, 0, 0),  // V9 (53x53)
    (2, 86, 68, 2, 87, 69),  // V10 (57x57)
];

const ALIGN_POS: [&[usize]; 10] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
];

// ISO/IEC 18004 Table C.1 format info bits for EC Level L (01) and masks 0..=7
const FORMAT_L: [u16; 8] = [0x77C4, 0x72F3, 0x7DAA, 0x789D, 0x662F, 0x6318, 0x6C41, 0x6976];
// ISO/IEC 18004 Table D.1 version info bits for versions 7..=10
const VERSION_INFO: [u32; 4] = [0x07C94, 0x085BC, 0x09A99, 0x0A4D3];

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 { r ^= a; }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi { a ^= 0x1D; }
        b >>= 1;
    }
    r
}

fn rs_remainder(data: &[u8], ec_len: usize) -> Vec<u8> {
    let mut poly = vec![0u8; ec_len + 1];
    poly[0] = 1;
    let mut root = 1u8;
    for i in 0..ec_len {
        for j in (1..=i + 1).rev() {
            poly[j] = poly[j - 1] ^ gf_mul(poly[j], root);
        }
        poly[0] = gf_mul(poly[0], root);
        root = gf_mul(root, 2);
    }
    poly.reverse(); // highest degree first
    let mut rem = vec![0u8; ec_len];
    for &b in data {
        let factor = b ^ rem[0];
        rem.copy_within(1.., 0);
        rem[ec_len - 1] = 0;
        for j in 0..ec_len {
            rem[j] ^= gf_mul(poly[j + 1], factor);
        }
    }
    rem
}

fn penalty(m: &[u8], size: usize) -> u32 {
    let mut score = 0u32;
    for pass in 0..2 {
        for a in 0..size {
            let (mut run_col, mut run_len) = (2u8, 0u32);
            let mut bits = 0u32;
            for b in 0..size {
                let v = if pass == 0 { m[a * size + b] } else { m[b * size + a] };
                if v == run_col { run_len += 1; } else {
                    if run_len >= 5 { score += 3 + (run_len - 5); }
                    run_col = v; run_len = 1;
                }
                bits = ((bits << 1) | u32::from(v)) & 0x7FF;
                if b >= 10 && (bits == 0b101_1101_0000 || bits == 0b000_0101_1101) { score += 40; }
            }
            if run_len >= 5 { score += 3 + (run_len - 5); }
        }
    }
    for r in 0..size - 1 {
        for c in 0..size - 1 {
            let v = m[r * size + c];
            if v == m[r * size + c + 1] && v == m[(r + 1) * size + c] && v == m[(r + 1) * size + c + 1] {
                score += 3;
            }
        }
    }
    let dark = m.iter().filter(|&&v| v != 0).count() as i32;
    let pct = (dark * 100) / ((size * size) as i32);
    score += ((pct - 50).unsigned_abs() / 5) * 10;
    score
}

fn write_format(m: &mut [u8], size: usize, mask: usize) {
    let f = FORMAT_L[mask];
    let c1: [(usize, usize); 15] = [
        (8, 0), (8, 1), (8, 2), (8, 3), (8, 4), (8, 5), (8, 7), (8, 8),
        (7, 8), (5, 8), (4, 8), (3, 8), (2, 8), (1, 8), (0, 8),
    ];
    for (i, &(r, c)) in c1.iter().enumerate() {
        m[r * size + c] = ((f >> (14 - i)) & 1) as u8;
    }
    for i in 0..7 { m[(size - 1 - i) * size + 8] = ((f >> (14 - i)) & 1) as u8; }
    for i in 0..8 { m[8 * size + (size - 8 + i)] = ((f >> (7 - i)) & 1) as u8; }
}

fn build_codewords(bytes: &[u8], ver: usize, total_data: usize) -> Vec<u8> {
    let mut bits = Vec::with_capacity(total_data * 8);
    let push = |bits: &mut Vec<bool>, val: u32, n: usize| {
        for i in (0..n).rev() { bits.push(((val >> i) & 1) != 0); }
    };
    push(&mut bits, 0b0100, 4);
    push(&mut bits, bytes.len() as u32, if ver <= 9 { 8 } else { 16 });
    for &b in bytes { push(&mut bits, b as u32, 8); }
    let term = (total_data * 8 - bits.len()).min(4);
    push(&mut bits, 0, term);
    while !bits.len().is_multiple_of(8) { bits.push(false); }
    let mut cw: Vec<u8> = bits.chunks(8).map(|ch| ch.iter().fold(0u8, |a, &b| (a << 1) | u8::from(b))).collect();
    for i in 0..total_data - cw.len() { cw.push(if i.is_multiple_of(2) { 0xEC } else { 0x11 }); }
    cw
}

fn interleave_blocks(cw: &[u8], spec: (usize, usize, usize, usize, usize, usize)) -> Vec<bool> {
    let (c1, t1, d1, c2, t2, d2) = spec;
    let (mut d_blks, mut e_blks, mut off) = (Vec::new(), Vec::new(), 0usize);
    for (cnt, tot, dat) in [(c1, t1, d1), (c2, t2, d2)] {
        for _ in 0..cnt {
            let sl = cw[off..off + dat].to_vec();
            off += dat;
            e_blks.push(rs_remainder(&sl, tot - dat));
            d_blks.push(sl);
        }
    }
    let max_d = d_blks.iter().map(Vec::len).max().unwrap_or(0);
    let max_e = e_blks.iter().map(Vec::len).max().unwrap_or(0);
    let mut stream = Vec::with_capacity((c1 * t1 + c2 * t2) * 8);
    for i in 0..max_d { for b in &d_blks { if i < b.len() { for k in (0..8).rev() { stream.push(((b[i] >> k) & 1) != 0); } } } }
    for i in 0..max_e { for b in &e_blks { if i < b.len() { for k in (0..8).rev() { stream.push(((b[i] >> k) & 1) != 0); } } } }
    stream
}

fn place_function_patterns(ver: usize, size: usize) -> (Vec<u8>, Vec<bool>) {
    fn set_f(m: &mut [u8], func: &mut [bool], size: usize, r: usize, c: usize, v: bool) {
        m[r * size + c] = u8::from(v);
        func[r * size + c] = true;
    }
    let (mut m, mut func) = (vec![0u8; size * size], vec![false; size * size]);

    // 1. Three finder patterns + 1-module white separators
    for &(fr, fc) in &[(0usize, 0usize), (0, size - 7), (size - 7, 0)] {
        for dr in -1i32..=7 {
            for dc in -1i32..=7 {
                let (rr, cc) = (fr as i32 + dr, fc as i32 + dc);
                if rr >= 0 && cc >= 0 && (rr as usize) < size && (cc as usize) < size {
                    let dark = (0..=6).contains(&dr) && (0..=6).contains(&dc)
                        && (dr == 0 || dr == 6 || dc == 0 || dc == 6 || ((2..=4).contains(&dr) && (2..=4).contains(&dc)));
                    set_f(&mut m, &mut func, size, rr as usize, cc as usize, dark);
                }
            }
        }
    }

    // 2. Alignment patterns BEFORE timing patterns so centers at row/col 6 (V7-V10) are never skipped
    let last = size - 7;
    for &ar in ALIGN_POS[ver - 1] {
        for &ac in ALIGN_POS[ver - 1] {
            if (ar == 6 && ac == 6) || (ar == 6 && ac == last) || (ar == last && ac == 6) { continue; }
            for dr in -2i32..=2 {
                for dc in -2i32..=2 {
                    set_f(&mut m, &mut func, size, (ar as i32 + dr) as usize, (ac as i32 + dc) as usize, dr.abs().max(dc.abs()) != 1);
                }
            }
        }
    }

    // 3. Timing patterns (row 6 and column 6, leaving existing finder/alignment modules untouched)
    for i in 8..size - 8 {
        if !func[6 * size + i] { set_f(&mut m, &mut func, size, 6, i, i.is_multiple_of(2)); }
        if !func[i * size + 6] { set_f(&mut m, &mut func, size, i, 6, i.is_multiple_of(2)); }
    }

    // 4. Dark module + reserve format info areas
    set_f(&mut m, &mut func, size, 4 * ver + 9, 8, true);
    for i in 0..9 {
        func[8 * size + i] = true;
        func[i * size + 8] = true;
    }
    for i in 0..8 {
        func[8 * size + (size - 1 - i)] = true;
        func[(size - 1 - i) * size + 8] = true;
    }

    // 5. Version info blocks (V7-V10)
    if ver >= 7 {
        let vi = VERSION_INFO[ver - 7];
        for i in 0..18 {
            let bit = ((vi >> i) & 1) != 0;
            let (a, b) = (i / 3, size - 11 + (i % 3));
            set_f(&mut m, &mut func, size, a, b, bit);
            set_f(&mut m, &mut func, size, b, a, bit);
        }
    }
    (m, func)
}

fn place_data_bits(m: &mut [u8], func: &[bool], size: usize, stream: &[bool]) {
    let (mut bi, mut col, mut up) = (0usize, size as i32 - 1, true);
    while col > 0 {
        if col == 6 { col -= 1; }
        for step in 0..size {
            let r = if up { size - 1 - step } else { step };
            for dx in 0..2 {
                let c = (col - dx) as usize;
                if !func[r * size + c] {
                    m[r * size + c] = u8::from(stream.get(bi).copied().unwrap_or(false));
                    bi += 1;
                }
            }
        }
        col -= 2;
        up = !up;
    }
}

fn apply_best_mask(base: &[u8], func: &[bool], size: usize) -> Vec<u8> {
    let (mut best_m, mut best_s) = (Vec::new(), u32::MAX);
    for mask in 0..8usize {
        let mut cand = base.to_vec();
        for r in 0..size {
            for c in 0..size {
                if func[r * size + c] { continue; }
                let flip = match mask {
                    0 => (r + c).is_multiple_of(2),
                    1 => r.is_multiple_of(2),
                    2 => c.is_multiple_of(3),
                    3 => (r + c).is_multiple_of(3),
                    4 => (r / 2 + c / 3).is_multiple_of(2),
                    5 => (r * c).is_multiple_of(2) && (r * c).is_multiple_of(3),
                    6 => ((r * c) % 2 + (r * c) % 3).is_multiple_of(2),
                    _ => ((r + c) % 2 + (r * c) % 3).is_multiple_of(2),
                };
                if flip { cand[r * size + c] ^= 1; }
            }
        }
        write_format(&mut cand, size, mask);
        let sc = penalty(&cand, size);
        if sc < best_s { best_s = sc; best_m = cand; }
    }
    best_m
}

/// Encodes `text` as a QR matrix `(side, modules)` where each byte is `1` (dark) or `0` (light).
pub fn encode(text: &str) -> Option<(usize, Vec<u8>)> {
    let bytes = text.as_bytes();
    let ver = (1..=10).find(|&v| {
        let (c1, _, d1, c2, _, d2) = RS_L[v - 1];
        let hdr = if v <= 9 { 12 } else { 20 };
        bytes.len() * 8 + hdr <= (c1 * d1 + c2 * d2) * 8
    })?;
    let spec = RS_L[ver - 1];
    let total_data = spec.0 * spec.2 + spec.3 * spec.5;
    let size = 17 + 4 * ver;

    let cw = build_codewords(bytes, ver, total_data);
    let stream = interleave_blocks(&cw, spec);
    let (mut base, func) = place_function_patterns(ver, size);
    place_data_bits(&mut base, &func, size, &stream);
    Some((size, apply_best_mask(&base, &func, size)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_alignment_5x5(m: &[u8], size: usize, cr: usize, cc: usize) {
        for dr in -2i32..=2 {
            for dc in -2i32..=2 {
                let expected = u8::from(dr.abs().max(dc.abs()) != 1);
                let r = (cr as i32 + dr) as usize;
                let c = (cc as i32 + dc) as usize;
                assert_eq!(m[r * size + c], expected, "alignment mismatch at ({r},{c}) for center ({cr},{cc})");
            }
        }
    }

    #[test]
    fn encodes_versions_1_3_7_10_with_valid_finders_and_all_alignment_patterns() {
        assert_eq!(FORMAT_L[0], 0x77C4);
        assert_eq!(VERSION_INFO[0], 0x07C94);

        let (s1, m1) = encode("http://10.0.0.1").unwrap();
        assert_eq!((s1, m1.len()), (21, 441));
        assert_eq!(m1[0], 1);
        assert_eq!(m1[3 * s1 + 3], 1);
        assert_eq!(m1[s1 + 1], 0);

        let (s3, m3) = encode("http://192.168.100.200:54321/s/AbCdEfGhIjKl").unwrap();
        assert_eq!((s3, m3.len()), (29, 841));
        assert_alignment_5x5(&m3, s3, 22, 22);

        // V7 (45x45): verify ALL 6 alignment centers including (6, 22) and (22, 6) on row/col 6!
        let v7_input = "A".repeat(140);
        let (s7, m7) = encode(&v7_input).unwrap();
        assert_eq!((s7, m7.len()), (45, 2025));
        for &(r, c) in &[(6, 22), (22, 6), (22, 22), (22, 38), (38, 22), (38, 38)] {
            assert_alignment_5x5(&m7, s7, r, c);
        }

        // V10 (57x57): verify row/col 6 alignment centers (6, 28) and (28, 6)
        let v10_input = "B".repeat(250);
        let (s10, m10) = encode(&v10_input).unwrap();
        assert_eq!((s10, m10.len()), (57, 3249));
        for &(r, c) in &[(6, 28), (28, 6), (28, 28), (28, 50), (50, 28), (50, 50)] {
            assert_alignment_5x5(&m10, s10, r, c);
        }
    }
}
