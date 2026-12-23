//! rust-explorer: a small QR code encoder for short texts (byte mode, error correction M, versions 1 to 3: up to 42 bytes, one
//! block of codewords). Used for the recovery key address in the BitLocker box. Pure, tested. The steps follow ISO/IEC 18004:
//! codewords, Reed-Solomon check bytes over GF(256), function patterns, zigzag placement, the mask with the lowest penalty.
/// A finished code: `size` x `size` modules, `dark(x, y)` tells whether one is dark (the quiet zone is the caller's).
pub struct Qr { pub size: usize, cells: Vec<bool> }
impl Qr {
    pub fn dark(&self, x: usize, y: usize) -> bool { x < self.size && y < self.size && self.cells[y * self.size + x] }
}
/// (data codewords, check codewords) of versions 1, 2, 3 at level M.
const VERSIONS: [(usize, usize); 3] = [(16, 10), (28, 16), (44, 26)];
/// Product in GF(256) with the QR polynomial x^8 + x^4 + x^3 + x^2 + 1.
fn gf_mul(x: u8, y: u8) -> u8 {
    let mut z = 0u32;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= ((y as u32 >> i) & 1) * x as u32;
    }
    z as u8
}
/// The `deg` Reed-Solomon check bytes of `data`.
fn check_bytes(data: &[u8], deg: usize) -> Vec<u8> {
    let mut div = vec![0u8; deg - 1];
    div.push(1);
    let mut root = 1u8;
    for _ in 0..deg {
        for j in 0..div.len() {
            div[j] = gf_mul(div[j], root);
            if j + 1 < div.len() { div[j] ^= div[j + 1]; }
        }
        root = gf_mul(root, 2);
    }
    let mut rem = vec![0u8; deg];
    for &b in data {
        let f = b ^ rem.remove(0);
        rem.push(0);
        for (r, &c) in rem.iter_mut().zip(&div) { *r ^= gf_mul(c, f); }
    }
    rem
}
/// The 15 format bits for level M and `mask`.
fn format_bits(mask: u32) -> u32 {
    let data = mask; // level M is 0b00 in the two bits above the mask
    let mut rem = data;
    for _ in 0..10 { rem = (rem << 1) ^ ((rem >> 9) * 0x537); }
    ((data << 10) | rem) ^ 0x5412
}
struct Grid { n: usize, dark: Vec<bool>, func: Vec<bool> }
impl Grid {
    fn set(&mut self, x: usize, y: usize, v: bool) { self.dark[y * self.n + x] = v; self.func[y * self.n + x] = true; }
    fn finder(&mut self, cx: i32, cy: i32) { // centre (cx, cy), 7x7 plus the light border
        for dy in -4..=4i32 {
            for dx in -4..=4i32 {
                let (x, y) = (cx + dx, cy + dy);
                if x < 0 || y < 0 || x >= self.n as i32 || y >= self.n as i32 { continue; }
                let d = dx.abs().max(dy.abs());
                self.set(x as usize, y as usize, d != 2 && d != 4);
            }
        }
    }
    fn align(&mut self, cx: usize, cy: usize) {
        for dy in -2..=2i32 {
            for dx in -2..=2i32 {
                self.set((cx as i32 + dx) as usize, (cy as i32 + dy) as usize, dx.abs().max(dy.abs()) != 1);
            }
        }
    }
    fn format(&mut self, mask: u32) {
        let (n, bits) = (self.n, format_bits(mask));
        let bit = |i: u32| (bits >> i) & 1 != 0;
        for i in 0..6 { self.set(8, i as usize, bit(i)); }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 { self.set(14 - i as usize, 8, bit(i)); }
        for i in 0..8 { self.set(n - 1 - i as usize, 8, bit(i)); }
        for i in 8..15 { self.set(8, n - 15 + i as usize, bit(i)); }
        self.set(8, n - 8, true); // the always-dark module
    }
}
fn masked(mask: u32, x: usize, y: usize) -> bool {
    let (x, y) = (x as u32, y as u32);
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (x / 3 + y / 2) % 2 == 0,
        5 => x * y % 2 + x * y % 3 == 0,
        6 => (x * y % 2 + x * y % 3) % 2 == 0,
        _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
    }
}
/// How badly a pattern of modules would scan: long runs, 2x2 blocks, finder-like strips, unbalanced colours (lower is better).
fn penalty(g: &[bool], n: usize) -> u32 {
    let at = |x: usize, y: usize| g[y * n + x];
    let mut p = 0u32;
    for horizontal in [true, false] {
        for a in 0..n {
            let line: Vec<bool> = (0..n).map(|b| if horizontal { at(b, a) } else { at(a, b) }).collect();
            let mut run = 1;
            for i in 1..n {
                if line[i] == line[i - 1] { run += 1; if run == 5 { p += 3 } else if run > 5 { p += 1 } } else { run = 1 }
            }
            let (pat, rev) = ([true, false, true, true, true, false, true, false, false, false, false], [false, false, false, false, true, false, true, true, true, false, true]);
            for w in line.windows(11) { if w == pat || w == rev { p += 40; } }
        }
    }
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let c = at(x, y);
            if c == at(x + 1, y) && c == at(x, y + 1) && c == at(x + 1, y + 1) { p += 3; }
        }
    }
    let dark = g.iter().filter(|&&d| d).count() as i64;
    let total = (n * n) as i64;
    let k = ((dark * 20 - total * 10).abs() + total - 1) / total - 1; // steps of 5% away from half dark
    p + 10 * k.max(0) as u32
}
fn push_bits(bits: &mut Vec<bool>, value: u32, count: u32) { for i in (0..count).rev() { bits.push((value >> i) & 1 != 0); } }
/// Encodes `text` (at most 42 bytes); None when it is longer.
pub fn encode(text: &str) -> Option<Qr> {
    let bytes = text.as_bytes();
    let v = VERSIONS.iter().position(|&(d, _)| bytes.len() <= (8 * d - 12) / 8)?;
    let (dcw, ecc) = VERSIONS[v];
    let mut bits: Vec<bool> = Vec::new();
    push_bits(&mut bits, 0b0100, 4); // byte mode
    push_bits(&mut bits, bytes.len() as u32, 8);
    for &b in bytes { push_bits(&mut bits, b as u32, 8); }
    let room = 8 * dcw - bits.len();
    push_bits(&mut bits, 0, room.min(4) as u32);
    while bits.len() & 7 != 0 { bits.push(false); }
    let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().fold(0u8, |a, &b| a << 1 | b as u8)).collect();
    for pad in [0xECu8, 0x11].into_iter().cycle() { if data.len() >= dcw { break; } data.push(pad); }
    let mut words = data.clone();
    words.extend(check_bytes(&data, ecc));
    let n = 17 + 4 * (v + 1);
    let mut g = Grid { n, dark: vec![false; n * n], func: vec![false; n * n] };
    for i in 0..n { // timing patterns first: the finders overwrite their ends
        g.set(6, i, i % 2 == 0);
        g.set(i, 6, i % 2 == 0);
    }
    g.finder(3, 3);
    g.finder(n as i32 - 4, 3);
    g.finder(3, n as i32 - 4);
    if v >= 1 { g.align(n - 7, n - 7); }
    g.format(0); // marks the format areas as function modules
    let stream: Vec<bool> = words.iter().flat_map(|&w| (0..8).rev().map(move |i| (w >> i) & 1 != 0)).collect();
    let mut k = 0;
    let mut right = n as i32 - 1;
    while right >= 1 {
        if right == 6 { right = 5; } // the timing column is skipped
        let up = ((right + 1) & 2) == 0; // the first pair of columns runs upwards, then they alternate
        for vert in 0..n {
            for j in 0..2 {
                let x = (right - j) as usize;
                let y = if up { n - 1 - vert } else { vert };
                if !g.func[y * n + x] {
                    g.dark[y * n + x] = stream.get(k).copied().unwrap_or(false); // the few remainder bits are light
                    k += 1;
                }
            }
        }
        right -= 2;
    }
    let (mut best, mut best_mask) = (u32::MAX, 0);
    for mask in 0..8 {
        let mut trial = Grid { n, dark: g.dark.clone(), func: g.func.clone() };
        trial.format(mask);
        for y in 0..n { for x in 0..n { if !g.func[y * n + x] && masked(mask, x, y) { trial.dark[y * n + x] ^= true; } } }
        let p = penalty(&trial.dark, n);
        if p < best { best = p; best_mask = mask; }
    }
    for y in 0..n { for x in 0..n { if !g.func[y * n + x] && masked(best_mask, x, y) { g.dark[y * n + x] ^= true; } } }
    g.format(best_mask);
    Some(Qr { size: n, cells: g.dark })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn check_bytes_match_the_published_example() { // "HELLO WORLD", version 1-M
        let data = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
        assert_eq!(check_bytes(&data, 10), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
    }
    #[test]
    fn format_bits_match_the_table() {
        assert_eq!(format_bits(0), 0b101010000010010); // level M, mask 0
        assert_eq!(format_bits(1), 0b101000100100101);
        assert_eq!(format_bits(2), 0b101111001111100);
    }
    #[test]
    fn the_recovery_address_fits_version_two() {
        let q = encode("https://aka.ms/recoverykey").unwrap();
        assert_eq!(q.size, 25);
        assert!(q.dark(0, 0) && q.dark(6, 6) && !q.dark(1, 1) && q.dark(2, 2)); // finder at the top left
        assert!(q.dark(24, 0) && q.dark(0, 24) && !q.dark(17, 7)); // the other two finders and a separator
        assert!(q.dark(8, 17)); // the always-dark module
        assert!((8..17).all(|i| q.dark(6, i) == (i % 2 == 0) && q.dark(i, 6) == (i % 2 == 0))); // timing
        assert!(q.dark(18, 18) && !q.dark(17, 17) && q.dark(16, 16)); // alignment pattern
    }
    #[test]
    fn the_longest_text_is_42_bytes() {
        assert_eq!(encode("a").unwrap().size, 21); // short text: version 1
        assert!(encode(&"x".repeat(42)).is_some() && encode(&"x".repeat(43)).is_none());
    }
}
