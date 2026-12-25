// SPDX-License-Identifier: MIT
//! Seeded noise: gradient noise (K. Perlin, "Improving Noise", 2002: gradients at the points of a lattice, faded into one
//! another with 6t^5 - 15t^4 + 10t^3) in octaves, each twice as fine and half as strong as the one before. One lattice
//! serves both uses: `Noise::at` anywhere in space, which a layer's mask reads in feet, so that it runs over a UV seam
//! without a break; and `tile_noise`, a picture whose lattice comes round at its edges, so that it repeats.

use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::json::Map;
use crate::js::jsnum::js_round;
use crate::model::args::{field, is_int};
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most octaves: the eighth is 1/128 as strong as the first, half a step of a byte.
pub const MAX_OCTAVES: f64 = 8.0;
/// The octaves when none are named.
pub const OCTAVES: u32 = 3;
/// The largest seed, a whole number from 0.
pub const MAX_SEED: f64 = 4_294_967_295.0;

/// The gradient at a point of the lattice, as one of Perlin's twelve (four of them twice), times (x, y, z).
#[inline]
pub(crate) fn slope(seed: u32, cell: [u32; 3], [x, y, z]: Vec3) -> f64 {
    let mut h = seed ^ cell[0].wrapping_mul(0x1656_67b1) ^ cell[1].wrapping_mul(0x9e37_79b1) ^ cell[2].wrapping_mul(0x27d4_eb2d);
    h = (h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    let h = h & 15;
    let u = if h < 8 { x } else { y };
    let v = if h < 4 {
        y
    } else if h == 12 || h == 14 {
        x
    } else {
        z
    };
    (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
}

/// One octave at `p`, in cells of the lattice, about -1 to 1; with `per`, the lattice comes round after that many cells
/// (0: never).
fn octave(seed: u32, per: [u32; 3], p: Vec3) -> f64 {
    let base = p.map(f64::floor);
    let f = [0, 1, 2].map(|k| p[k] - base[k]);
    let fade = f.map(|t| t * t * t * (t * (t * 6.0 - 15.0) + 10.0));
    let cell = |k: usize, up: u32| {
        // Past 2^53 cells from the origin there is no place between two of them, so what the cast does there doesn't show.
        let at = base[k] as i64 + i64::from(up);
        if per[k] == 0 { at as u32 } else { at.rem_euclid(i64::from(per[k])) as u32 }
    };
    let cells = [0, 1, 2].map(|k| [cell(k, 0), cell(k, 1)]);
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let level = |z: usize| {
        let corner = |x: usize, y: usize| slope(seed, [cells[0][x], cells[1][y], cells[2][z]], [f[0] - x as f64, f[1] - y as f64, f[2] - z as f64]);
        mix(mix(corner(0, 0), corner(1, 0), fade[0]), mix(corner(0, 1), corner(1, 1), fade[0]), fade[1])
    };
    // On a level of the lattice the next one doesn't count: a picture is such a level.
    if f[2] == 0.0 { level(0) } else { mix(level(0), level(1), fade[2]) }
}

/// Noise in octaves.
#[derive(Clone, Copy)]
pub struct Noise {
    pub seed: u32,
    /// From 1.
    pub octaves: u32,
    /// After how many cells the first octave repeats along x, y and z; 0 for never.
    pub per: [u32; 3],
}

impl Noise {
    /// The noise at `p`, in cells of the first octave: about -1 to 1, 0 in the middle.
    pub fn at(&self, p: Vec3) -> f64 {
        let (mut sum, mut whole, mut strength, mut scale) = (0.0, 0.0, 1.0, 1u32);
        for k in 0..self.octaves.max(1) {
            let seed = self.seed.wrapping_add(k.wrapping_mul(0x6d2b_79f5));
            sum += strength * octave(seed, self.per.map(|n| n.wrapping_mul(scale)), p.map(|x| x * f64::from(scale)));
            whole += strength;
            strength *= 0.5;
            scale = scale.wrapping_mul(2);
        }
        sum / whole
    }
}

#[derive(Clone, Copy, Default)]
pub struct TileNoiseO {
    pub seed: Option<f64>,
    pub octaves: Option<f64>,
}

/// tileNoise(width, height, cells, { seed?, octaves? }): soft noise as gray pixels, a byte each, rows from the top, that
/// repeats without a seam both ways. `cells` is how many blotches lie across and down. The darkest pixel is 0 and the
/// lightest 255 (a picture all of one value is 128). The same arguments give the same pixels. An octave whose blotches
/// would be under two pixels is left out, since only its aliasing would show.
pub fn tile_noise(width: f64, height: f64, cells: [f64; 2], o: &TileNoiseO) -> Result<Vec<u8>, SohError> {
    let refuse = |why: String| Err(SohError::new(format!("tileNoise: {why}")));
    let most = f64::from(IMAGE_WRITE_LIMIT_PX);
    let within = |x: f64, lo: f64, hi: f64| x.fract() == 0.0 && (lo..=hi).contains(&x);
    if !within(width, 1.0, most) || !within(height, 1.0, most) {
        return refuse(format!("the width and the height are whole numbers of pixels from 1 to {IMAGE_WRITE_LIMIT_PX}"));
    }
    if !cells.iter().all(|c| within(*c, 1.0, most)) {
        return refuse(format!("cells is how many blotches lie along the longer side, or [across, down], whole numbers from 1 to {IMAGE_WRITE_LIMIT_PX}"));
    }
    let (seed, octaves) = (o.seed.unwrap_or(1.0), o.octaves.unwrap_or(f64::from(OCTAVES)));
    if !within(seed, 0.0, MAX_SEED) {
        return refuse(format!("the seed is a whole number from 0 to {MAX_SEED}"));
    }
    if !within(octaves, 1.0, MAX_OCTAVES) {
        return refuse(format!("octaves is a whole number from 1 to {MAX_OCTAVES}"));
    }
    let step = [cells[0] / width, cells[1] / height];
    let shown = (1..octaves as u32).take_while(|k| step.iter().all(|s| s * f64::from(1u32 << k) <= 0.5)).count() as u32;
    let noise = Noise { seed: seed as u32, octaves: 1 + shown, per: [cells[0] as u32, cells[1] as u32, 0] };
    let (w, h) = (width as usize, height as usize);
    let mut sums = Vec::with_capacity(w * h);
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for y in 0..h {
        for x in 0..w {
            let v = noise.at([(x as f64 + 0.5) * step[0], (y as f64 + 0.5) * step[1], 0.0]) as f32;
            lo = lo.min(v);
            hi = hi.max(v);
            sums.push(v);
        }
    }
    if hi <= lo {
        return Ok(vec![128; w * h]);
    }
    let scale = 255.0 / f64::from(hi - lo);
    Ok(sums.into_iter().map(|v| js_round(f64::from(v - lo) * scale) as u8).collect())
}

/// tileNoise's `cells` and options as a caller gives them. One number is the blotches along the longer side; the shorter
/// one gets as many as keep them round, one at least.
pub fn read_tile_noise(width: f64, height: f64, cells: &Value, o: &Value) -> Result<([f64; 2], TileNoiseO), SohError> {
    let refuse = |why: &str| SohError::new(format!("tileNoise: {why}"));
    let cells = match cells {
        Value::Num(n) if width > 0.0 && height > 0.0 => {
            let other = |side: f64, long: f64| if side >= long { *n } else { js_round(n * side / long).max(1.0) };
            [other(width, height), other(height, width)]
        }
        Value::Num(n) => [*n, *n],
        Value::List(l) => match &l[..] {
            [Value::Num(a), Value::Num(b)] => [*a, *b],
            _ => return Err(refuse("cells is a number, or [across, down]")),
        },
        _ => return Err(refuse("cells is a number, or [across, down]")),
    };
    let none = Map::new();
    let o = match o {
        Value::Undef | Value::Null => &none,
        Value::Obj(m) => m,
        _ => return Err(refuse("the options are { seed?, octaves? }")),
    };
    if o.iter().any(|(k, _)| *k != "seed" && *k != "octaves") {
        return Err(refuse("the options are { seed?, octaves? }"));
    }
    let whole = |k: &str, lo: f64, hi: f64, why: &str| match field(o, k) {
        None => Ok(None),
        v => is_int(v, lo, hi).map(Some).ok_or_else(|| refuse(&format!("{why} is a whole number from {lo} to {hi}"))),
    };
    Ok((cells, TileNoiseO { seed: whole("seed", 0.0, MAX_SEED, "the seed")?, octaves: whole("octaves", 1.0, MAX_OCTAVES, "octaves")? }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_repeats_at_the_edges_and_only_there() {
        let n = Noise { seed: 7, octaves: 3, per: [4, 3, 0] };
        for [x, y] in [[0.3, 0.9], [2.71, 1.4], [3.99, 2.01]] {
            let here = n.at([x, y, 0.0]);
            assert!((here - n.at([x + 4.0, y, 0.0])).abs() < 1e-9 && (here - n.at([x, y - 3.0, 0.0])).abs() < 1e-9);
            assert!((here - n.at([x + 1.0, y, 0.0])).abs() > 1e-6);
        }
    }

    #[test]
    fn any_size_gives_its_pixels_and_the_same_ones_each_time() {
        let o = TileNoiseO::default();
        for [w, h] in [[1.0, 1.0], [2048.0, 1.0], [3.0, 200.0]] {
            let (cells, _) = read_tile_noise(w, h, &Value::Num(8.0), &Value::Undef).unwrap();
            let a = tile_noise(w, h, cells, &o).unwrap();
            assert_eq!(a.len(), (w * h) as usize);
            assert_eq!(a, tile_noise(w, h, cells, &o).unwrap());
        }
        let a = tile_noise(64.0, 64.0, [8.0, 8.0], &o).unwrap();
        assert!(a.contains(&0) && a.contains(&255));
        assert_ne!(a, tile_noise(64.0, 64.0, [8.0, 8.0], &TileNoiseO { seed: Some(2.0), octaves: None }).unwrap());
    }
}
