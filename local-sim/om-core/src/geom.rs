//! Axial hex geometry exactly like the game (and omsim): direction 0 = (1,0), directions increase
//! counter-clockwise; x = u + v/2, y = v*sqrt(3)/2 in units of one hex spacing.

pub const DIRS: [(i32, i32); 6] = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];
pub const SQ3_2: f64 = 0.866_025_403_784_438_6;
/// omsim: atom radius 29, arm-base radius 20, hex spacing 82.
pub const ATOM_R: f64 = 29.0 / 82.0;
pub const BASE_R: f64 = 20.0 / 82.0;
pub const PRODUCED_R: f64 = 15.0 / 82.0;

#[inline]
pub fn mod6(k: i32) -> i32 { ((k % 6) + 6) % 6 }

#[inline]
pub fn rot_hex(mut u: i32, mut v: i32, k: i32) -> (i32, i32) {
    for _ in 0..mod6(k) { let t = u; u = -v; v = t + v; }
    (u, v)
}

/// Packs (u, v) in [-2048, 2047] into one integer key (same packing as the JS engine).
#[inline]
pub fn hex_key(u: i32, v: i32) -> u32 { ((u + 2048) as u32) * 4096 + (v + 2048) as u32 }
#[inline]
pub fn key_u(k: u32) -> i32 { (k / 4096) as i32 - 2048 }
#[inline]
pub fn key_v(k: u32) -> i32 { (k % 4096) as i32 - 2048 }

#[inline]
pub fn to_xy(u: i32, v: i32) -> (f64, f64) { (u as f64 + v as f64 / 2.0, v as f64 * SQ3_2) }

pub fn from_xy(x: f64, y: f64) -> (i32, i32) {
    let v = y / SQ3_2;
    let u = x - v / 2.0;
    let w = -u - v;
    let (mut ru, mut rv, rw) = (u.round(), v.round(), w.round());
    let (du, dv, dw) = ((ru - u).abs(), (rv - v).abs(), (rw - w).abs());
    if du > dv && du > dw { ru = -rv - rw; } else if dv > dw { rv = -ru - rw; }
    (ru as i32, rv as i32)
}

#[inline]
pub fn hex_dist(du: i32, dv: i32) -> i32 { (du.abs() + dv.abs() + (du + dv).abs()) / 2 }

#[inline]
pub fn dir_of(du: i32, dv: i32) -> Option<usize> { DIRS.iter().position(|&(a, b)| a == du && b == dv) }

/// Rotate a 6-bit bond mask by k sextants.
#[inline]
pub fn rot_mask(b: u8, k: i32) -> u8 {
    let k = mod6(k) as u32;
    if k == 0 { return b; }
    (((b as u32) << k | (b as u32) >> (6 - k)) & 63) as u8
}

/// Triplex mask: 3 colour bits (R=1, Y=2, K=4) per direction, 18 bits in total.
#[inline]
pub fn rot_tri(t: u32, k: i32) -> u32 {
    let k = mod6(k) as u32;
    if k == 0 || t == 0 { return t; }
    let s = 3 * k;
    ((t << s) | (t >> (18 - s))) & 0x3FFFF
}
#[inline]
pub fn tri_dir(t: u32, d: usize) -> u32 { (t >> (3 * d)) & 7 }
pub const TRI_FULL: u32 = 7;

/// mulberry32, bit-for-bit identical to the JS engine's RNG (so generated puzzle mixes match).
#[derive(Clone, Debug)]
pub struct Rng { a: u32 }
impl Rng {
    pub fn new(seed: u32) -> Self { Rng { a: if seed == 0 { 1 } else { seed } } }
    pub fn next_f64(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6D2B79F5);
        let a = self.a;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
    pub fn int(&mut self, n: usize) -> usize { (self.next_f64() * n as f64).floor() as usize }
    pub fn range(&mut self, a: i32, b: i32) -> i32 { a + self.int((b - a + 1) as usize) as i32 }
    pub fn chance(&mut self, p: f64) -> bool { self.next_f64() < p }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T { &v[self.int(v.len())] }
    pub fn weighted<T: Clone>(&mut self, items: &[(T, f64)]) -> T {
        let s: f64 = items.iter().map(|x| x.1).sum();
        let mut r = self.next_f64() * s;
        for (it, w) in items { r -= w; if r < 0.0 { return it.clone(); } }
        items[items.len() - 1].0.clone()
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        if v.len() < 2 { return; }
        for i in (1..v.len()).rev() { let j = self.int(i + 1); v.swap(i, j); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotations() {
        assert_eq!(rot_hex(1, 0, 1), (0, 1));
        assert_eq!(rot_hex(1, 0, 5), (1, -1));
        assert_eq!(rot_mask(0b000001, 1), 0b000010);
        assert_eq!(rot_mask(0b100000, 1), 0b000001);
        assert_eq!(rot_tri(7, 1), 7 << 3);
        assert_eq!(from_xy(to_xy(3, -2).0, to_xy(3, -2).1), (3, -2));
    }
}
