// SPDX-License-Identifier: MIT
//! The steps that draw shapes: one, some, a grid of them, or many strewn by a seed. A shape is drawn by each pixel's distance
//! from its edge, so its edge is smooth at any size and turn, and can fade.

use super::{chance, Frame, Gray};
use crate::js::jsmath::{cos, sin};
use crate::texture::image::rng;

type P = [f64; 2];

pub enum Form {
    Box { half: P, corner: f64 },
    Ellipse { half: P },
    Polygon(Vec<P>),
    Path { points: Vec<P>, width: f64, closed: bool },
}

pub struct Shapes {
    pub form: Form,
    /// Only a rim this wide, inside the edge.
    pub outline: Option<f64>,
    pub soft: f64,
    pub turn: f64,
    pub place: Place,
    pub seed: u32,
}

pub enum Place {
    At { places: Vec<P>, vary: f64 },
    /// `counts` across and down, `step` apart; `shift`: every second row moved right by so much.
    Grid { counts: [u32; 2], step: P, shift: f64, vary: f64 },
    Strewn { count: u32, grow: [f64; 2], turn: [f64; 2], tone: [f64; 2], standing_on: Option<usize> },
}

impl Place {
    /// The step whose gray says how likely a shape stands somewhere.
    pub fn standing_on(&self) -> Option<usize> {
        if let Place::Strewn { standing_on, .. } = self { *standing_on } else { None }
    }

    /// How many shapes, and the most each is grown.
    pub fn count(&self) -> (f64, f64) {
        match self {
            Place::At { places, .. } => (places.len() as f64, 1.0),
            Place::Grid { counts, .. } => (f64::from(counts[0]) * f64::from(counts[1]), 1.0),
            Place::Strewn { count, grow, .. } => (f64::from(*count), grow[1]),
        }
    }
}

/// How a shape stands: its place, its size, its turn in degrees and its gray.
struct Stand {
    at: P,
    grow: f64,
    turn: f64,
    tone: f32,
}

/// The distance from `p` to the line from `a` to `b`, squared.
fn to_line2(p: P, a: P, b: P) -> f64 {
    let (run, d) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let len2 = run[0] * run[0] + run[1] * run[1];
    let t = if len2 > 0.0 { ((d[0] * run[0] + d[1] * run[1]) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let e = [d[0] - t * run[0], d[1] - t * run[1]];
    e[0] * e[0] + e[1] * e[1]
}

fn sides(points: &[P], closed: bool) -> impl Iterator<Item = (P, P)> + '_ {
    let n = points.len();
    (0..if closed { n } else { n - 1 }).map(move |i| (points[i], points[(i + 1) % n]))
}

impl Form {
    /// How far `p` is outside the edge; below 0 inside.
    fn distance(&self, p: P) -> f64 {
        match self {
            Form::Box { half, corner } => {
                let q = [p[0].abs() - half[0] + corner, p[1].abs() - half[1] + corner];
                let out = [q[0].max(0.0), q[1].max(0.0)];
                (out[0] * out[0] + out[1] * out[1]).sqrt() + q[0].max(q[1]).min(0.0) - corner
            }
            // Near the edge as good as the true distance, which has no short formula.
            Form::Ellipse { half } => {
                let unit = [p[0] / half[0], p[1] / half[1]];
                let k0 = (unit[0] * unit[0] + unit[1] * unit[1]).sqrt();
                let g = [unit[0] / half[0], unit[1] / half[1]];
                let k1 = (g[0] * g[0] + g[1] * g[1]).sqrt();
                if k1 > 0.0 { k0 * (k0 - 1.0) / k1 } else { -half[0].min(half[1]) }
            }
            Form::Polygon(points) => {
                let (mut near, mut inside) = (f64::INFINITY, false);
                for (a, b) in sides(points, true) {
                    near = near.min(to_line2(p, a, b));
                    if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
                        inside = !inside;
                    }
                }
                if inside { -near.sqrt() } else { near.sqrt() }
            }
            Form::Path { points, width, closed } => sides(points, *closed).map(|(a, b)| to_line2(p, a, b)).fold(f64::INFINITY, f64::min).sqrt() - width * 0.5,
        }
    }

    /// The box round it: its least and its largest x and y.
    fn bounds(&self) -> [P; 2] {
        let round = |points: &[P], r: f64| {
            points.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[lo, hi], p| [[0, 1].map(|k| lo[k].min(p[k] - r)), [0, 1].map(|k| hi[k].max(p[k] + r))])
        };
        match self {
            Form::Box { half, .. } | Form::Ellipse { half } => [half.map(|h| -h), *half],
            Form::Polygon(points) => round(points, 0.0),
            Form::Path { points, width, .. } => round(points, width * 0.5),
        }
    }

    /// How thin it is at its thinnest, where that is known without a search.
    fn thin(&self) -> f64 {
        match self {
            Form::Box { half, .. } | Form::Ellipse { half } => 2.0 * half[0].min(half[1]),
            Form::Path { width, .. } => *width,
            Form::Polygon(_) => f64::INFINITY,
        }
    }

    fn lines(&self) -> f64 {
        match self {
            Form::Polygon(points) | Form::Path { points, .. } => points.len() as f64,
            _ => 1.0,
        }
    }
}

impl Shapes {
    /// What drawing it takes, in steps of one line's distance at one pixel.
    pub fn work(&self) -> f64 {
        let [lo, hi] = self.form.bounds();
        let (count, grow) = self.place.count();
        // Turned, the box round it is at most this wide and high.
        let side = |k: usize| (hi[k] - lo[k]) * grow + self.soft + 2.0;
        let turned = matches!(self.place, Place::Strewn { turn, .. } if turn[0] != turn[1]) || self.turn % 90.0 != 0.0;
        let area = if turned { (side(0) * side(0) + side(1) * side(1)).min((side(0) + side(1)) * (side(0) + side(1)) * 0.5) } else { side(0) * side(1) };
        count * area * (1.0 + self.form.lines())
    }

    /// `likely` is the gray a strewn shape stands on.
    pub fn draw(&self, f: &Frame, likely: Option<&[f32]>) -> Gray {
        let mut g = (vec![1.0; f.pixels()], vec![0.0; f.pixels()]);
        let own = |vary: f64, i: u32, j: u32| 1.0 - vary as f32 * chance(self.seed, i, j);
        let stand = |at: P, tone: f32| Stand { at, grow: 1.0, turn: self.turn, tone };
        match &self.place {
            Place::At { places, vary } => places.iter().enumerate().for_each(|(i, at)| self.put(f, &stand(*at, own(*vary, i as u32, 0)), &mut g)),
            Place::Grid { counts, step, shift, vary } => {
                for j in 0..counts[1] {
                    for i in 0..counts[0] {
                        let x = (f64::from(i) + 0.5) * step[0] + if j % 2 == 1 { *shift } else { 0.0 };
                        self.put(f, &stand([x, (f64::from(j) + 0.5) * step[1]], own(*vary, i, j)), &mut g);
                    }
                }
            }
            Place::Strewn { count, grow, turn, tone, .. } => {
                let mut next = rng(f64::from(self.seed));
                let mut from = |[lo, hi]: P| lo + (hi - lo) * next();
                for _ in 0..*count {
                    // Every shape takes the same numbers, so that a change of `where` or of a range moves none of them.
                    let at = [from([0.0, f.w as f64]), from([0.0, f.h as f64])];
                    let s = Stand { at, grow: from(*grow), turn: self.turn + from(*turn), tone: from(*tone) as f32 };
                    let luck = from([0.0, 1.0]);
                    let stands = likely.is_none_or(|l| luck < f64::from(l[(at[1] as usize).min(f.h - 1) * f.w + (at[0] as usize).min(f.w - 1)]));
                    if stands {
                        self.put(f, &s, &mut g);
                    }
                }
            }
        }
        Gray { tone: g.0, cover: Some(g.1) }
    }

    /// Draws one, over those there.
    fn put(&self, f: &Frame, s: &Stand, (tone, cover): &mut (Vec<f32>, Vec<f32>)) {
        if s.grow <= 0.0 {
            return;
        }
        let (c, n) = if s.turn == 0.0 { (1.0, 0.0) } else { let a = s.turn.to_radians(); (cos(a), sin(a)) };
        let soft = self.soft.max(1.0);
        let [lo, hi] = self.form.bounds();
        let (mut least, mut most) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for [x, y] in [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]] {
            let p = [(x * c - y * n) * s.grow + s.at[0], (x * n + y * c) * s.grow + s.at[1]];
            least = [0, 1].map(|k| least[k].min(p[k]));
            most = [0, 1].map(|k| most[k].max(p[k]));
        }
        let span = |k: usize| {
            let (a, b) = ((least[k] - soft * 0.5 - 0.5).floor() as i64, (most[k] + soft * 0.5 + 0.5).ceil() as i64);
            if f.wrap[k] { (a, b) } else { (a.max(0), b.min(f.side(k) as i64)) }
        };
        // One thinner than its edge is wide would come out too strong by its distance alone.
        let thin = (self.outline.map_or(self.form.thin(), |o| o.min(self.form.thin())) * s.grow / soft).min(1.0);
        let strength = 2.0 * thin / (1.0 + thin);
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        for y in y0..y1 {
            let row = f.at(1, y) * f.w;
            let dy = (y as f64 + 0.5 - s.at[1]) / s.grow;
            for x in x0..x1 {
                let dx = (x as f64 + 0.5 - s.at[0]) / s.grow;
                let mut d = self.form.distance([dx * c + dy * n, dy * c - dx * n]);
                if let Some(o) = self.outline {
                    d = (d + o * 0.5).abs() - o * 0.5;
                }
                let new = ((0.5 - d * s.grow / soft).clamp(0.0, 1.0) * strength) as f32;
                if new > 0.0 {
                    let p = row + f.at(0, x);
                    let had = cover[p] * (1.0 - new);
                    let all = had + new;
                    tone[p] = (had * tone[p] + new * s.tone) / all;
                    cover[p] = all;
                }
            }
        }
    }
}
