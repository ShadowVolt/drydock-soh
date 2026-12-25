// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! The two noises the clouds are made of (OpenShoresMain@063e763 src/lib/graphics/auvolclouds.cpp:93-149, :696-781), byte for byte. PLANET.md has what is shared; this is P5's.
//!
//! All sums are of floats in the game's order. What is done otherwise changes no bit: each lattice's points are drawn once (`Points`, `Values`) and not for every texel, and a cell of a lattice that can't hold a nearer point isn't looked into.

use crate::js::jsmath::exp;

/// NOISE_SIZE.
pub const NOISE_SIDE: usize = 96;
pub const BLUE_SIDE: usize = 64;

/// NoiseHash: 0 to 1. Its products wrap as the game's ints do.
fn hash(x: i32, y: i32, z: i32, k: i32) -> f32 {
    let mut h = x.wrapping_mul(73_856_093) as u32 ^ y.wrapping_mul(19_349_663) as u32 ^ z.wrapping_mul(83_492_791) as u32 ^ (k as u32).wrapping_mul(2_654_435_761);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xff_ffff) as f32 / 16_777_216.0
}

/// A lattice that repeats after `freq` cells, x fastest.
fn lattice<T>(freq: i32, of: impl Fn(i32, i32, i32) -> T) -> Vec<T> {
    let of = &of;
    (0..freq).flat_map(|z| (0..freq).flat_map(move |y| (0..freq).map(move |x| of(x, y, z)))).collect()
}
fn cell(freq: i32, x: i32, y: i32, z: i32) -> usize {
    ((z.rem_euclid(freq) * freq + y.rem_euclid(freq)) * freq + x.rem_euclid(freq)) as usize
}

/// NoiseWorley: how near the nearest of the points is that lie one in each cell.
struct Points {
    freq: i32,
    at: Vec<[f32; 3]>,
}
impl Points {
    fn new(freq: i32, seed: i32) -> Points {
        Points { freq, at: lattice(freq, |x, y, z| [hash(x, y, z, seed), hash(x, y, z, seed + 1), hash(x, y, z, seed + 2)]) }
    }
    fn at(&self, p: [f32; 3]) -> f32 {
        let [x, y, z] = p.map(|v| v * self.freq as f32);
        let [ix, iy, iz] = [x, y, z].map(|v| v.floor() as i32);
        // No point of the cells below, in and above is nearer along one axis than this, squared. Rounded sums never fall when a part of them grows, so nothing nearer is ever passed over.
        let least = |v: f32, i: i32| [0.0, v - i as f32, (i + 1) as f32 - v].map(|d: f32| d * d);
        let (lx, ly, lz) = (least(x, ix), least(y, iy), least(z, iz));
        const STEPS: [i32; 3] = [0, -1, 1];
        let mut best = 9.0f32;
        for (dz, lz) in STEPS.into_iter().zip(lz) {
            for (dy, ly) in STEPS.into_iter().zip(ly) {
                for (dx, lx) in STEPS.into_iter().zip(lx) {
                    if lx + ly + lz >= best {
                        continue;
                    }
                    let (cx, cy, cz) = (ix + dx, iy + dy, iz + dz);
                    let h = self.at[cell(self.freq, cx, cy, cz)];
                    let (px, py, pz) = (cx as f32 + h[0], cy as f32 + h[1], cz as f32 + h[2]);
                    let d = (px - x) * (px - x) + (py - y) * (py - y) + (pz - z) * (pz - z);
                    if d < best {
                        best = d;
                    }
                }
            }
        }
        let root = best.sqrt();
        1.0 - if root < 1.0 { root } else { 1.0 }
    }
}

/// NoiseValue: a value at each corner, eased between them.
struct Values {
    freq: i32,
    at: Vec<f32>,
}
impl Values {
    fn new(freq: i32, seed: i32) -> Values {
        Values { freq, at: lattice(freq, |x, y, z| hash(x, y, z, seed)) }
    }
    fn at(&self, p: [f32; 3]) -> f32 {
        let p = p.map(|v| v * self.freq as f32);
        let [ix, iy, iz] = p.map(|v| v.floor() as i32);
        let ease = |v: f32, i: i32| {
            let f = v - i as f32;
            f * f * (3.0 - 2.0 * f)
        };
        let (fx, fy, fz) = (ease(p[0], ix), ease(p[1], iy), ease(p[2], iz));
        let along = |y: i32, z: i32| {
            let (a, b) = (self.at[cell(self.freq, ix, y, z)], self.at[cell(self.freq, ix + 1, y, z)]);
            a + (b - a) * fx
        };
        let (c00, c10, c01, c11) = (along(iy, iz), along(iy + 1, iz), along(iy, iz + 1), along(iy + 1, iz + 1));
        let (a, b) = (c00 + (c10 - c00) * fy, c01 + (c11 - c01) * fy);
        a + (b - a) * fz
    }
}

/// CreateCloudNoise: `NOISE_SIDE` cubed of RGBA, x fastest: billows, two finer sorts of cells, and a soft one. Each channel is spread to 0 to 255.
pub fn cloud_noise() -> Vec<u8> {
    const N: usize = NOISE_SIDE;
    let soft = [Values::new(4, 11), Values::new(8, 12), Values::new(16, 13)];
    let round = [Points::new(4, 21), Points::new(8, 25), Points::new(16, 29)];
    let small = [Points::new(12, 33), Points::new(24, 37)];
    let fine = [Points::new(24, 41), Points::new(48, 43)];
    let wide = [Values::new(12, 51), Values::new(24, 52)];
    let mid = |i: usize| (i as f32 + 0.5) / N as f32;
    let mut data = Vec::with_capacity(N * N * N * 4);
    for zi in 0..N {
        for yi in 0..N {
            for xi in 0..N {
                let p = [mid(xi), mid(yi), mid(zi)];
                let perlin = soft[0].at(p) * 0.5 + soft[1].at(p) * 0.3 + soft[2].at(p) * 0.2;
                let w = round[0].at(p) * 0.6 + round[1].at(p) * 0.3 + round[2].at(p) * 0.1;
                let pw = (perlin - (1.0 - w)) / (w + 0.001) * 0.5 + w * 0.55 + 0.1;
                let pw = pw.clamp(0.0, 1.0);
                let g = small[0].at(p) * 0.7 + small[1].at(p) * 0.3;
                let b = fine[0].at(p) * 0.7 + fine[1].at(p) * 0.3;
                let a = wide[0].at(p) * 0.6 + wide[1].at(p) * 0.4;
                data.extend([pw, g, b, a].map(|v| (v * 255.0) as u8));
            }
        }
    }
    for c in 0..4 {
        let of = || data.iter().skip(c).step_by(4).copied();
        let (lo, hi) = (i32::from(of().min().unwrap_or(0)), i32::from(of().max().unwrap_or(0)));
        let range = (hi - lo).max(1);
        for v in data.iter_mut().skip(c).step_by(4) {
            *v = ((i32::from(*v) - lo) * 255 / range) as u8;
        }
    }
    data
}

/// CreateBlueNoise: `BLUE_SIDE` squared of one byte: the order in which the texels were chosen, each time the one farthest from those before it.
pub fn blue_noise() -> Vec<u8> {
    const N: usize = BLUE_SIDE;
    // expf of the game's library: the double's, rounded, is the same for these few numbers but for the last bit at the worst.
    let mut kern = [[0.0f32; 9]; 9];
    for (y, row) in kern.iter_mut().enumerate() {
        for (x, k) in row.iter_mut().enumerate() {
            let (x, y) = (x as i32 - 4, y as i32 - 4);
            *k = exp(f64::from(-(x * x + y * y) as f32 / (2.0f32 * 1.9 * 1.9))) as f32;
        }
    }
    let mut energy: Vec<f32> = (0..N * N).map(|i| hash((i % N) as i32, (i / N) as i32, 3, 7) * 0.001).collect();
    let mut used = vec![false; N * N];
    let mut rank = vec![0u8; N * N];
    for i in 0..N * N {
        let mut best = 0;
        let mut low = 1_000_000_000.0f32;
        for k in 0..N * N {
            if !used[k] && energy[k] < low {
                low = energy[k];
                best = k;
            }
        }
        used[best] = true;
        rank[best] = (i * 256 / (N * N)) as u8;
        let (bx, by) = (best % N, best / N);
        for (y, row) in kern.iter().enumerate() {
            for (x, k) in row.iter().enumerate() {
                energy[((by + y + N - 4) % N) * N + (bx + x + N - 4) % N] += k;
            }
        }
    }
    rank
}

#[cfg(test)]
mod recorded;

#[cfg(test)]
mod tests {
    use super::*;

    /// NoiseWorley as the game writes it.
    fn plainly(p: [f32; 3], freq: i32, seed: i32) -> f32 {
        let [x, y, z] = p.map(|v| v * freq as f32);
        let [ix, iy, iz] = [x, y, z].map(|v| v.floor() as i32);
        let mut best = 9.0f32;
        for (dz, dy, dx) in (0..27).map(|i| (i / 9 - 1, i / 3 % 3 - 1, i % 3 - 1)) {
            let (cx, cy, cz) = (ix + dx, iy + dy, iz + dz);
            let w = [cx, cy, cz].map(|c| c.rem_euclid(freq));
            let of = |k: i32| hash(w[0], w[1], w[2], seed + k);
            let (px, py, pz) = (cx as f32 + of(0), cy as f32 + of(1), cz as f32 + of(2));
            best = best.min((px - x) * (px - x) + (py - y) * (py - y) + (pz - z) * (pz - z));
        }
        1.0 - best.sqrt().min(1.0)
    }

    #[test]
    fn the_quick_way_to_the_nearest_point_is_the_plain_one() {
        for (freq, seed) in [(4, 21), (48, 43)] {
            let quick = Points::new(freq, seed);
            for i in 0..4_000usize {
                let p = [i * 7 % 96, i * 31 % 96, i * 53 % 96].map(|k| (k as f32 + 0.5) / 96.0);
                assert_eq!(quick.at(p).to_bits(), plainly(p, freq, seed).to_bits(), "{freq} at {p:?}");
            }
        }
    }

    #[test]
    fn each_blue_value_stands_sixteen_times_and_the_nearest_two_of_a_kind_apart() {
        let b = blue_noise();
        let mut places = vec![vec![]; 256];
        for (i, v) in b.iter().enumerate() {
            places[usize::from(*v)].push(((i % BLUE_SIDE) as i32, (i / BLUE_SIDE) as i32));
        }
        assert!(places.iter().all(|p| p.len() == 16));
        // The first sixteen are far apart, over the edges too.
        let off = |a: i32, b: i32| ((a - b).abs()).min(64 - (a - b).abs());
        for (i, a) in places[0].iter().enumerate() {
            for b in &places[0][..i] {
                assert!(off(a.0, b.0).pow(2) + off(a.1, b.1).pow(2) >= 25, "{a:?} {b:?}");
            }
        }
    }
}
