// SPDX-License-Identifier: MIT
//! The steps that change a gray, or the picture so far: blur, levels and warp.

use super::fields::Waves;
use super::Frame;
use crate::js::jsmath::pow;

/// Blurs across and down, `by` pixels each way: about how far an edge spreads to either side. Three box blurs, each with a
/// part of a pixel at its ends, stand for the bell curve (P. Gwosdek et al., "Theoretical Foundations of Gaussian
/// Convolution by Extended Box Filtering", 2011), so the time doesn't grow with the distance.
pub fn blur(f: &Frame, g: &mut Vec<f32>, by: [f64; 2]) {
    for k in 0..2 {
        // `by` is two standard deviations.
        let sigma = by[k] * 0.5;
        if sigma <= 0.0 || (f.wrap[k] && f.side(k) == 1) {
            continue;
        }
        let r = ((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) * 0.5;
        for _ in 0..3 {
            *g = if k == 0 { box_across(f, g, r) } else { box_down(f, g, r) };
        }
    }
}

/// A box `2 r + 1` pixels wide: `whole` pixels to either side, and `part` of the next one. The sums are 64-bit: they run over a
/// whole row, adding and taking away.
fn sizes(r: f64) -> (i64, f64, f64) {
    let whole = r.floor();
    (whole as i64, r - whole, 1.0 / (2.0 * r + 1.0))
}

fn box_across(f: &Frame, g: &[f32], r: f64) -> Vec<f32> {
    let (n, part, scale) = sizes(r);
    let mut out = Vec::with_capacity(g.len());
    for row in g.chunks_exact(f.w) {
        let at = |i: i64| f64::from(row[f.at(0, i)]);
        let mut sum: f64 = (-n..=n).map(at).sum();
        for x in 0..f.w as i64 {
            out.push(((sum + part * (at(x - n - 1) + at(x + n + 1))) * scale) as f32);
            sum += at(x + n + 1) - at(x - n);
        }
    }
    out
}

/// The same a row at a time, so that memory is read in order.
fn box_down(f: &Frame, g: &[f32], r: f64) -> Vec<f32> {
    let (n, part, scale) = sizes(r);
    let row = |y: i64| &g[f.at(1, y) * f.w..][..f.w];
    let mut sums = vec![0f64; f.w];
    for y in -n..=n {
        sums.iter_mut().zip(row(y)).for_each(|(s, v)| *s += f64::from(*v));
    }
    let mut out = Vec::with_capacity(g.len());
    for y in 0..f.h as i64 {
        let (before, after, last) = (row(y - n - 1), row(y + n + 1), row(y - n));
        for (x, sum) in sums.iter_mut().enumerate() {
            let next = f64::from(after[x]);
            out.push(((*sum + part * (f64::from(before[x]) + next)) * scale) as f32);
            *sum += next - f64::from(last[x]);
        }
    }
    out
}

/// `from`'s two grays become `to`'s two, and what lies past them stays at the end it passed.
pub struct Levels {
    from: [f32; 2],
    to: [f32; 2],
    /// The curve between, at 1,025 places; None for a straight one.
    curve: Option<Vec<f32>>,
}

const CURVE: usize = 1024;

impl Levels {
    pub fn new(from: [f64; 2], to: [f64; 2], middle: f64) -> Levels {
        let curve = (middle != 1.0).then(|| (0..=CURVE).map(|i| pow(i as f64 / CURVE as f64, 1.0 / middle) as f32).collect());
        Levels { from: from.map(|v| v as f32), to: to.map(|v| v as f32), curve }
    }

    #[inline]
    pub fn at(&self, v: f32) -> f32 {
        let run = self.from[1] - self.from[0];
        let t = if run > 0.0 {
            ((v - self.from[0]) / run).clamp(0.0, 1.0)
        } else if v >= self.from[0] {
            1.0
        } else {
            0.0
        };
        let t = self.curve.as_ref().map_or(t, |c| {
            let at = t * CURVE as f32;
            let i = (at as usize).min(CURVE - 1);
            c[i] + (c[i + 1] - c[i]) * (at - i as f32)
        });
        self.to[0] + (self.to[1] - self.to[0]) * t
    }
}

pub struct Warp {
    /// The furthest a pixel is moved, across and down.
    pub by: [f32; 2],
    pub step: [f64; 2],
    pub per: [u32; 2],
    pub octaves: u32,
    pub seed: u32,
}

/// Four pixels and what each counts.
pub struct Spot {
    at: [usize; 4],
    weight: [f32; 4],
}

impl Spot {
    #[inline]
    pub fn of(&self, read: impl Fn(usize) -> f32) -> f32 {
        (0..4).map(|k| self.weight[k] * read(self.at[k])).sum()
    }
}

impl Warp {
    /// Tells `put` for each pixel where it is taken from.
    pub fn each(&self, f: &Frame, mut put: impl FnMut(usize, Spot)) {
        let [right, down] = [self.seed, self.seed ^ 0x5bd1_e995].map(|seed| Waves::new(f, seed, self.octaves, self.step, self.per));
        let (mut dx, mut dy) = (vec![0.0; f.w], vec![0.0; f.w]);
        for y in 0..f.h {
            right.row(y, false, &mut dx);
            down.row(y, false, &mut dy);
            for x in 0..f.w {
                // Gradient noise seldom passes two thirds; what does is held at the furthest.
                let moved = |n: f32, by: f32| (n * 1.5).clamp(-1.0, 1.0) * by;
                let (sx, sy) = (x as f32 + moved(dx[x], self.by[0]), y as f32 + moved(dy[x], self.by[1]));
                let (x0, y0) = (sx.floor(), sy.floor());
                let (fx, fy) = (sx - x0, sy - y0);
                let columns = [f.at(0, x0 as i64), f.at(0, x0 as i64 + 1)];
                let rows = [f.at(1, y0 as i64) * f.w, f.at(1, y0 as i64 + 1) * f.w];
                put(
                    y * f.w + x,
                    Spot {
                        at: [rows[0] + columns[0], rows[0] + columns[1], rows[1] + columns[0], rows[1] + columns[1]],
                        weight: [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy],
                    },
                );
            }
        }
    }
}
