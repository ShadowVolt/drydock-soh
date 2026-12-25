// SPDX-License-Identifier: MIT
//! Which pixels of a picture of a ship are the ship. The picture's background is whatever its edge is made of: clear,
//! one color, or a color that changes smoothly (a render's light background runs from paler at the top to darker at the
//! foot). It is fitted to the edge, and what is unlike it, pixel by pixel, is ship.

use crate::format::errors::SohError;
use crate::js::jsnum::{js_max, js_min};
use crate::planned::Makers;
use crate::texture::image::Image;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

const TERMS: usize = 6;
type Terms = [f64; TERMS];

/// The smooth shades fitted, in x and y from -1 to 1: a tilt each way, a twist and a curve each way.
fn basis(x: f64, y: f64) -> Terms {
    [1.0, x, y, x * y, x * x, y * y]
}

/// The least a pixel's red, green and blue differ from the background's, added up, to be ship: above a render's
/// rounding (a part of it each), well under the palest hull's.
const LEAST: f64 = 9.0;
const GIVE: &str = "give a picture of the ship on a plain background, such as render(design, { view: 'top', textures: 'flat', labels: false })";

/// Least-squares coefficients of `basis` for samples weighted `w` (normal equations, with a trace of damping so a
/// degenerate edge is solved too).
fn solve(xs: &[Terms], v: impl Fn(usize) -> f64, w: &[f64]) -> Terms {
    let mut m = [[0.0; TERMS + 1]; TERMS];
    for (i, r) in m.iter_mut().enumerate() {
        r[i] = 1e-6;
    }
    for (s, b) in xs.iter().enumerate() {
        if w[s] == 0.0 {
            continue;
        }
        let vs = v(s);
        for i in 0..TERMS {
            for j in 0..TERMS {
                m[i][j] += w[s] * b[i] * b[j];
            }
            m[i][TERMS] += w[s] * b[i] * vs;
        }
    }
    for i in 0..TERMS {
        let mut p = i;
        for r in i + 1..TERMS {
            if m[r][i].abs() > m[p][i].abs() {
                p = r;
            }
        }
        m.swap(i, p);
        for r in 0..TERMS {
            if r == i {
                continue;
            }
            let f = m[r][i] / m[i][i];
            for c in i..=TERMS {
                m[r][c] -= f * m[i][c];
            }
        }
    }
    std::array::from_fn(|i| m[i][TERMS] / m[i][i])
}

fn off(fit: &[Terms; 3], b: &Terms, px: &[u8]) -> f64 {
    let mut d = 0.0;
    for k in 0..3 {
        let mut v = 0.0;
        for t in 0..TERMS {
            v += fit[k][t] * b[t];
        }
        d += (f64::from(px[k]) - v).abs();
    }
    d
}

/// The picture's ship: 1 for each of its pixels, 0 for background, round it and through its holes. A picture with a
/// clear edge is cut by its alpha. Refuses, saying what to give, one that is a single color, or whose edge is no smooth
/// shade.
pub fn silhouette_mask(img: &Image) -> Result<Vec<u8>, SohError> {
    let (w, h, data) = (img.width as usize, img.height as usize, &img.data[..]);
    let mut ship = vec![0u8; w * h];
    let mut edge: Vec<usize> = Vec::with_capacity(2 * (w + h));
    for x in 0..w {
        edge.extend([x, (h - 1) * w + x]);
    }
    for y in 1..h.saturating_sub(1) {
        edge.extend([y * w, y * w + w - 1]);
    }
    let none = || SohError::new(format!("schematic: the silhouette image is one color, with no ship in it; {GIVE}"));
    let clear = edge.iter().filter(|&&i| data[4 * i + 3] < 128).count();
    if clear * 2 > edge.len() {
        let mut any = false;
        for (s, px) in ship.iter_mut().zip(data.as_chunks::<4>().0.iter()) {
            *s = u8::from(px[3] >= 128);
            any |= *s == 1;
        }
        return if any { Ok(ship) } else { Err(none()) };
    }
    let at = |v: usize, n: usize| if n > 1 { (2.0 * v as f64) / (n as f64 - 1.0) - 1.0 } else { 0.0 };
    let xs: Vec<Terms> = edge.iter().map(|&i| basis(at(i % w, w), at(i / w, h))).collect();
    // Fitted again and again, what is far from the fit (a wing tip run off the picture's edge) counting for less each time.
    let mut weight = vec![1.0; edge.len()];
    let mut fit = [[0.0; TERMS]; 3];
    let mut res: Vec<f64> = vec![];
    for _ in 0..12 {
        fit = std::array::from_fn(|k| solve(&xs, |s| f64::from(data[4 * edge[s] + k]), &weight));
        res = edge.iter().zip(&xs).map(|(&i, b)| off(&fit, b, &data[4 * i..])).collect();
        weight = res.iter().map(|r| 1.0 / js_max(1.0, *r)).collect();
    }
    let middle = res.len() / 2;
    res.sort_by(f64::total_cmp);
    let noise = res[middle];
    let least = js_max(LEAST, 6.0 * noise);
    if least > 90.0 {
        return Err(SohError::new(format!("schematic: the silhouette image's edge is no plain background the ship can be told from; {GIVE}")));
    }

    let mut diff = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if data[4 * i + 3] >= 128 {
                diff[i] = off(&fit, &basis(at(x, w), at(y, h)), &data[4 * i..]) as f32;
            }
            ship[i] = u8::from(f64::from(diff[i]) > least);
        }
    }
    // A patch of background inside the ship is a hole if it has the background's own shade to within its noise all over;
    // a pale panel only near it is hull.
    let mut seen = vec![false; w * h];
    let same = js_max(3.5, 3.0 * noise);
    let mut patch: Vec<usize> = vec![];
    for s in 0..w * h {
        if ship[s] == 1 || seen[s] {
            continue;
        }
        patch.clear();
        patch.push(s);
        let (mut open, mut near) = (false, 0usize);
        seen[s] = true;
        let mut q = 0;
        while q < patch.len() {
            let p = patch[q];
            let (x, y) = (p % w, p / w);
            open |= x == 0 || y == 0 || x == w - 1 || y == h - 1;
            if f64::from(diff[p]) <= same {
                near += 1;
            }
            let round = [(x > 0).then(|| p - 1), (x < w - 1).then(|| p + 1), (y > 0).then(|| p - w), (y < h - 1).then(|| p + w)];
            for n in round.into_iter().flatten() {
                if ship[n] == 0 && !seen[n] {
                    seen[n] = true;
                    patch.push(n);
                }
            }
            q += 1;
        }
        if !open && (near as f64) < 0.75 * patch.len() as f64 {
            for &p in &patch {
                ship[p] = 1;
            }
        }
    }
    // A soft edge's palest pixels are background: one beside the background less than a quarter as unlike it as the ship there.
    let mut soft: Vec<usize> = vec![];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if ship[i] == 0 || !((x > 0 && ship[i - 1] == 0) || (x < w - 1 && ship[i + 1] == 0) || (y > 0 && ship[i - w] == 0) || (y < h - 1 && ship[i + w] == 0)) {
                continue;
            }
            let mut most = 0.0;
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    if ship[yy * w + xx] == 1 {
                        most = js_max(most, f64::from(diff[yy * w + xx]));
                    }
                }
            }
            if f64::from(diff[i]) < js_min(60.0, most / 4.0) {
                soft.push(i);
            }
        }
    }
    for i in soft {
        ship[i] = 0;
    }
    if ship.contains(&1) { Ok(ship) } else { Err(none()) }
}
