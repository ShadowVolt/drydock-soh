// SPDX-License-Identifier: MIT
//! The steps that fill the picture: gradients, noise, lines and threads.

use super::{band, chance, Frame, Gray};
use crate::js::jsmath::hypot2;
use crate::texture::noise::slope;

/// 0 at `from`, 1 at `to`: along the line between them, or, `round`, from the middle out to the rim. A round one in a
/// picture that repeats goes by the nearest of the middles.
pub fn gradient(f: &Frame, from: [f64; 2], to: [f64; 2], round: bool) -> Gray {
    let run = [to[0] - from[0], to[1] - from[1]];
    let len2 = run[0] * run[0] + run[1] * run[1];
    let len = len2.sqrt();
    let near = |k: usize, d: f64| {
        let n = f.side(k) as f64;
        if f.wrap[k] { d - (d / n).round() * n } else { d }
    };
    let mut tone = Vec::with_capacity(f.pixels());
    for y in 0..f.h {
        let dy = y as f64 + 0.5 - from[1];
        for x in 0..f.w {
            let dx = x as f64 + 0.5 - from[0];
            let t = if round {
                let (dx, dy) = (near(0, dx), near(1, dy));
                (dx * dx + dy * dy).sqrt() / len
            } else {
                (dx * run[0] + dy * run[1]) / len2
            };
            tone.push(t.clamp(0.0, 1.0) as f32);
        }
    }
    Gray::whole(tone)
}

// ------------------------------------------------------------------ noise

/// noise.rs's gradient noise on a level of its lattice, a row at a time: the gradients are found once a cell, not once a
/// pixel, which is what a picture of 2,048 px needs.
pub struct Waves {
    octaves: Vec<Octave>,
}

struct Octave {
    seed: u32,
    /// Cells to a pixel, across and down.
    step: [f64; 2],
    per: [u32; 2],
    strength: f32,
    /// For each column: its cell, how far into it the pixel lies, and the same faded.
    columns: Vec<(i64, f32, f32)>,
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn round_cell(at: i64, per: u32) -> u32 {
    if per == 0 { at as u32 } else { at.rem_euclid(i64::from(per)) as u32 }
}

impl Waves {
    /// `step` is cells to a pixel, `per` after how many cells it comes round (0: never). An octave whose blotches would be
    /// under two pixels is left out, since only its aliasing would show.
    pub fn new(f: &Frame, seed: u32, octaves: u32, step: [f64; 2], per: [u32; 2]) -> Waves {
        let shown = (0..octaves).take_while(|k| *k == 0 || step.iter().all(|s| s * f64::from(1u32 << k) <= 0.5));
        let mut all: Vec<Octave> = shown
            .map(|k| {
                let scale = 1u32 << k;
                let step = step.map(|s| s * f64::from(scale));
                let columns = (0..f.w).map(|x| {
                    let at = (x as f64 + 0.5) * step[0];
                    let t = (at - at.floor()) as f32;
                    (at.floor() as i64, t, fade(t))
                });
                Octave { seed: seed.wrapping_add(k.wrapping_mul(0x6d2b_79f5)), step, per: per.map(|n| n.wrapping_mul(scale)), strength: 1.0 / scale as f32, columns: columns.collect() }
            })
            .collect();
        let whole: f32 = all.iter().map(|o| o.strength).sum();
        all.iter_mut().for_each(|o| o.strength /= whole);
        Waves { octaves: all }
    }

    /// Row `y`, about -1 to 1 with 0 in the middle; `ridges`, 0 to 1, each octave lightest where it crosses its middle.
    pub fn row(&self, y: usize, ridges: bool, out: &mut [f32]) {
        out.fill(0.0);
        for o in &self.octaves {
            let at = (y as f64 + 0.5) * o.step[1];
            let j = at.floor() as i64;
            let fy = (at - at.floor()) as f32;
            let v = fade(fy);
            let rows = [round_cell(j, o.per[1]), round_cell(j + 1, o.per[1])];
            // The gradients at a column of the lattice, on the row above and the one below.
            let gradients = |i: i64| {
                let c = round_cell(i, o.per[0]);
                rows.map(|r| [slope(o.seed, [c, r, 0], [1.0, 0.0, 0.0]) as f32, slope(o.seed, [c, r, 0], [0.0, 1.0, 0.0]) as f32])
            };
            let mut cell = o.columns[0].0;
            let (mut left, mut right) = (gradients(cell), gradients(cell + 1));
            for (to, (i, fx, u)) in out.iter_mut().zip(&o.columns) {
                if *i != cell {
                    left = if *i == cell + 1 { right } else { gradients(*i) };
                    right = gradients(*i + 1);
                    cell = *i;
                }
                let dot = |g: [f32; 2], x: f32, y: f32| g[0] * x + g[1] * y;
                let top = dot(left[0], *fx, fy) + (dot(right[0], fx - 1.0, fy) - dot(left[0], *fx, fy)) * u;
                let low = dot(left[1], *fx, fy - 1.0) + (dot(right[1], fx - 1.0, fy - 1.0) - dot(left[1], *fx, fy - 1.0)) * u;
                let n = top + (low - top) * v;
                *to += o.strength * if ridges { 1.0 - n.abs() } else { n };
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Form {
    Soft,
    Ridges,
    /// Each cell one gray of its own.
    Cells,
    /// Dark at the borders between cells.
    Edges,
}

pub struct NoiseField {
    pub form: Form,
    pub step: [f64; 2],
    pub per: [u32; 2],
    pub octaves: u32,
    pub seed: u32,
}

impl NoiseField {
    pub fn draw(&self, f: &Frame) -> Gray {
        let mut tone = vec![0.0; f.pixels()];
        match self.form {
            Form::Soft | Form::Ridges => {
                let waves = Waves::new(f, self.seed, self.octaves, self.step, self.per);
                tone.chunks_exact_mut(f.w).enumerate().for_each(|(y, row)| waves.row(y, self.form == Form::Ridges, row));
            }
            Form::Cells | Form::Edges => self.cells(f, &mut tone),
        }
        if self.form != Form::Cells {
            stretch(&mut tone);
        }
        Gray::whole(tone)
    }

    /// Cellular noise (S. Worley, "A Cellular Texture Basis Function", 1996): a point in each cell of the lattice, and each
    /// pixel by the nearest of them.
    fn cells(&self, f: &Frame, tone: &mut [f32]) {
        let columns: Vec<(usize, f32)> = (0..f.w)
            .map(|x| {
                let at = (x as f64 + 0.5) * self.step[0];
                (at.floor() as usize, (at - at.floor()) as f32)
            })
            .collect();
        let across = columns[f.w - 1].0 + 3;
        // The points of a row of cells, from the column before the first: their place in the cell, and their gray.
        let points = |j: i64| -> Vec<[f32; 3]> {
            let r = round_cell(j, self.per[1]);
            (0..across as i64)
                .map(|i| {
                    let c = round_cell(i - 1, self.per[0]);
                    [0u32, 1, 2].map(|k| chance(self.seed.wrapping_add(k.wrapping_mul(0x6d2b_79f5)), c, r))
                })
                .collect()
        };
        let mut row = i64::MIN;
        let mut near: [Vec<[f32; 3]>; 3] = Default::default();
        for (y, out) in tone.chunks_exact_mut(f.w).enumerate() {
            let at = (y as f64 + 0.5) * self.step[1];
            let (j, fy) = (at.floor() as i64, (at - at.floor()) as f32);
            if j != row {
                near = [points(j - 1), points(j), points(j + 1)];
                row = j;
            }
            for (to, (i, fx)) in out.iter_mut().zip(&columns) {
                let (mut first, mut second, mut gray) = (f32::INFINITY, f32::INFINITY, 0.0);
                for (r, points) in near.iter().enumerate() {
                    for (c, p) in points[*i..*i + 3].iter().enumerate() {
                        let (dx, dy) = (c as f32 - 1.0 + p[0] - fx, r as f32 - 1.0 + p[1] - fy);
                        let d = dx * dx + dy * dy;
                        if d < first {
                            second = first;
                            first = d;
                            gray = p[2];
                        } else if d < second {
                            second = d;
                        }
                    }
                }
                *to = if self.form == Form::Cells { gray } else { second.sqrt() - first.sqrt() };
            }
        }
    }
}

/// Spreads a gray so that its darkest is 0 and its lightest 1; one gray all over is the middle.
fn stretch(tone: &mut [f32]) {
    let (lo, hi) = tone.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    if hi <= lo {
        tone.fill(0.5);
        return;
    }
    let scale = 1.0 / (hi - lo);
    tone.iter_mut().for_each(|v| *v = (*v - lo) * scale);
}

// ------------------------------------------------------------------ lines and threads

#[derive(Clone, Copy, PartialEq)]
pub enum Profile {
    Flat,
    Round,
    Ramp,
}

pub struct Lines {
    /// How many lines are crossed in going a pixel right, and a pixel down.
    pub per_px: [f64; 2],
    pub width: f32,
    /// In lines.
    pub shift: f64,
    pub profile: Profile,
    pub soft: f32,
    pub vary: f32,
    pub seed: u32,
    /// Line n and line n + this are one line that came round a border; 0 for none.
    pub same: u32,
}

/// A band and its neighbors, `spacing` apart.
#[inline]
fn bands(d: f32, spacing: f32, width: f32, soft: f32) -> f32 {
    (band(d, width, soft) + band(d - spacing, width, soft) + band(d + spacing, width, soft)).min(1.0)
}

/// How far a pixel is into its line's place, from its middle in pixels, and which line that is.
#[inline]
fn place(at: f64, spacing: f64) -> (f32, i64) {
    (((at - at.floor() - 0.5) * spacing) as f32, at.floor() as i64)
}

impl Lines {
    pub fn spacing(&self) -> f64 {
        1.0 / hypot2(self.per_px[0], self.per_px[1])
    }

    pub fn draw(&self, f: &Frame) -> Gray {
        let spacing = self.spacing();
        let (mut tone, mut cover) = (Vec::with_capacity(f.pixels()), Vec::with_capacity(f.pixels()));
        let half = self.width * 0.5;
        for y in 0..f.h {
            let down = (y as f64 + 0.5) * self.per_px[1] - self.shift;
            for x in 0..f.w {
                let (d, n) = place(down + (x as f64 + 0.5) * self.per_px[0], spacing);
                let over = (d / half).clamp(-1.0, 1.0);
                let profile = match self.profile {
                    Profile::Flat => 1.0,
                    Profile::Round => (1.0 - over * over) * (1.0 - over * over),
                    Profile::Ramp => (over + 1.0) * 0.5,
                };
                let own = if self.vary > 0.0 { 1.0 - self.vary * chance(self.seed, round_cell(n, self.same), 0) } else { 1.0 };
                tone.push(profile * own);
                cover.push(bands(d, spacing as f32, self.width, self.soft));
            }
        }
        Gray { tone, cover: Some(cover) }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Show {
    Both,
    Down,
    Across,
}

/// Two sets of threads that cross. Of a pair, the first is of those that run down, the second of those that run across.
pub struct Threads {
    pub spacing: [f64; 2],
    pub width: [f32; 2],
    pub over: u32,
    pub under: u32,
    pub shift: u32,
    pub show: Show,
    pub soft: f32,
    pub vary: f32,
    pub seed: u32,
}

impl Threads {
    pub fn draw(&self, f: &Frame) -> Gray {
        let one = |n: usize, k: usize| {
            let (d, i) = place((n as f64 + 0.5) / self.spacing[k], self.spacing[k]);
            let own = 1.0 - self.vary * chance(self.seed, i as u32, k as u32 + 1);
            (i as u32, bands(d, self.spacing[k] as f32, self.width[k], self.soft), own)
        };
        let columns: Vec<_> = (0..f.w).map(|x| one(x, 0)).collect();
        let whole = self.over + self.under;
        let (mut tone, mut cover) = (Vec::with_capacity(f.pixels()), Vec::with_capacity(f.pixels()));
        for y in 0..f.h {
            let (j, across, own_across) = one(y, 1);
            let moved = (j % whole) * (self.shift % whole);
            for (i, down, own_down) in &columns {
                let down_on_top = (i + moved) % whole < self.over;
                let (d, a) = if down_on_top { (*down, across * (1.0 - down)) } else { (down * (1.0 - across), across) };
                let (c, t) = match self.show {
                    Show::Down => (d, *own_down),
                    Show::Across => (a, own_across),
                    Show::Both if d + a > 0.0 => (d + a, (d * own_down + a * own_across) / (d + a)),
                    Show::Both => (0.0, 1.0),
                };
                tone.push(t);
                cover.push(c);
            }
        }
        Gray { tone, cover: Some(cover) }
    }
}
