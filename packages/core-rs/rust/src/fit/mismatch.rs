// SPDX-License-Identifier: MIT
//! Where a ship's outline leaves its reference's, in feet and in the ship's coordinates: "14.0 ft lower than the reference from x 20 to 60".

use crate::companion::Axis;
use crate::fit::outline::Mask;
use crate::fit::reference::FitView;
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_js_string};
use crate::render::cameras::{view_basis, ViewName};
use crate::vec3::{Vec2, Vec3};

/// Two outlines at one scale laid over each other, and what their pixels are in the ship.
pub struct LaidOutlines<'a> {
    /// The reference's and the ship's, at the same `ft_per_px`.
    pub reference: &'a Mask,
    pub design: &'a Mask,
    /// The top left corner of each, in feet right and up on the view, from the ship's origin: [p·right, p·up] (`cameras::view_basis`). Laid center on center, the
    /// reference's follows from the ship's.
    pub reference_at: Vec2,
    pub design_at: Vec2,
    pub view: FitView,
    /// The two places are the pictures' own. When not, they are center on center, and the reference is first slid to where most of the edges agree: one deep belly moves
    /// the centers, and would otherwise read as half as deep, with the whole back too high.
    pub by_place: bool,
    /// The design is a part or a few of the ship: an edge of theirs is judged where it sticks out past the reference's, or comes near it (see `meant`).
    pub part_only: bool,
}

/// A stretch along which one edge of the ship's outline is off.
#[derive(Clone, Debug)]
pub struct Mismatch {
    /// The ship's axis the stretch runs along, and from where to where, the smaller first.
    pub along: Axis,
    pub from: f64,
    pub to: f64,
    /// The ship's axis it is off by, and the most it is off there: above 0, the ship's edge lies further that way than the reference's (higher, further forward, further to starboard).
    pub off: Axis,
    pub by_ft: f64,
    /// Which edge of the outline: the one toward the greater end of `off`, or toward the lesser.
    pub upper: bool,
}

/// The share of the outline's length a stretch has to run to be told.
const LEAST_RUN: f64 = 0.02;
/// The most stretches told.
const MOST: usize = 8;

/// The sentence that goes with every fit in feet.
pub const INSIDE_NOT_COMPARED: &str = "Only the outer edge of each outline is compared: what lies inside it isn't, so a floor and an opening score alike.";

/// An outline read line by line across one of the view's two directions: each line's lesser and greater edge, in feet on the view.
struct Profile {
    /// Where line 0 begins along the view, and the lines follow it toward greater values.
    start: f64,
    lines: Vec<Option<[f64; 2]>>,
}

/// The columns of a mask (`across` true), measured up and down; or its rows from the bottom, measured left and right. `at` is its top left corner.
fn profile(m: &Mask, at: Vec2, across: bool) -> Profile {
    let (w, h, ft) = (m.outline.width as usize, m.outline.height as usize, m.ft_per_px);
    // The first and last solid pixel of each line.
    let mut ends: Vec<Option<[usize; 2]>> = vec![None; if across { w } else { h }];
    for (p, _) in m.outline.bits.iter().enumerate().filter(|(_, b)| **b != 0) {
        let (x, y) = (p % w, p / w);
        let (line, v) = if across { (x, h - 1 - y) } else { (h - 1 - y, x) };
        if let Some(e) = ends.get_mut(line) {
            *e = Some(e.map_or([v, v], |[lo, hi]| [lo.min(v), hi.max(v)]));
        }
    }
    let bottom = at[1] - h as f64 * ft;
    let (start, from) = if across { (at[0], bottom) } else { (bottom, at[0]) };
    Profile { start, lines: ends.into_iter().map(|e| e.map(|[lo, hi]| [from + lo as f64 * ft, from + (hi + 1) as f64 * ft])).collect() }
}

/// The design's lines beside the reference's, the reference slid by `along` and `over` feet: each design line's number, and the two edges of both.
fn paired<'a>(design: &'a Profile, reference: &'a Profile, along: f64, over: f64, ft: f64) -> impl Iterator<Item = (usize, [f64; 2], [f64; 2])> + 'a {
    let k = js_round((design.start - reference.start - along) / ft) as i64;
    design.lines.iter().enumerate().filter_map(move |(i, d)| {
        let j = usize::try_from(i as i64 + k).ok()?;
        let r = (*reference.lines.get(j)?)?;
        Some((i, (*d)?, [r[0] + over, r[1] + over]))
    })
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.0
}

/// Whether a part's edge is meant to be the ship's edge there, the lesser one (`side` 0) or the greater (1): it sticks out past the reference's, or falls short of it by no
/// more than half of how far it lies from the middle of the reference. Deeper inside, it is as likely where the part meets the rest of the ship.
fn meant(d: [f64; 2], r: [f64; 2], side: usize) -> bool {
    let out = if side == 1 { 1.0 } else { -1.0 };
    let short = (r[side] - d[side]) * out;
    short <= 0.0 || short <= (d[side] - (r[0] + r[1]) / 2.0) * out / 2.0
}

/// The view's right and up, each as the ship's axis it runs along and which way.
fn view_axes(view: FitView) -> [(Axis, f64); 2] {
    let name = match view {
        FitView::Front => ViewName::Front,
        FitView::Back => ViewName::Back,
        FitView::Left => ViewName::Left,
        FitView::Right => ViewName::Right,
        FitView::Top => ViewName::Top,
    };
    let basis = view_basis(name);
    let axis = |v: &Vec3| {
        let (k, a) = [Axis::X, Axis::Y, Axis::Z].into_iter().enumerate().fold((0, Axis::X), |best, (k, a)| if v[k].abs() > v[best.0].abs() { (k, a) } else { best });
        (a, if v[k] < 0.0 { -1.0 } else { 1.0 })
    };
    [axis(&basis.right), axis(&basis.up)]
}

/// The stretches where an edge is off by `least_ft` or more over at least 2 % of the outline's length, the worst first, at most 8. Only the outer edges are compared: the
/// inside of an outline says nothing, so a floor and an opening look alike.
pub fn mismatches(o: &LaidOutlines<'_>, least_ft: f64) -> Vec<Mismatch> {
    let ft = o.design.ft_per_px;
    if !(ft > 0.0 && least_ft > 0.0) {
        return vec![];
    }
    let design = [profile(o.design, o.design_at, true), profile(o.design, o.design_at, false)];
    let reference = [profile(o.reference, o.reference_at, true), profile(o.reference, o.reference_at, false)];
    // How far the reference is slid, right and up.
    let mut slid = [0.0, 0.0];
    if !o.by_place {
        // The columns settle up and down, the rows left and right; each needs the other to pair its lines, so twice.
        for way in [0, 1, 0, 1] {
            let over = 1 - way;
            let differences = paired(&design[way], &reference[way], slid[way], slid[over], ft).flat_map(|(_, d, r)| [d[0] - r[0], d[1] - r[1]]).collect();
            slid[over] += median(differences);
        }
    }
    let axes = view_axes(o.view);
    let mut found = vec![];
    for way in [0, 1] {
        let ((along, along_sign), (off, off_sign)) = (axes[way], axes[1 - way]);
        let length = |p: &Profile| p.lines.len() as f64 * ft;
        let whole = if o.part_only { length(&design[way]) } else { js_max(length(&design[way]), length(&reference[way])) };
        for side in [0, 1] {
            let off_at: Vec<(usize, f64)> = paired(&design[way], &reference[way], slid[way], slid[1 - way], ft)
                .filter(|(_, d, r)| !o.part_only || meant(*d, *r, side))
                .map(|(i, d, r)| (i, d[side] - r[side]))
                .filter(|(_, by)| by.abs() >= least_ft)
                .collect();
            // Lines off the same way with little between them are one stretch.
            let gap = (LEAST_RUN * whole / 2.0 / ft).floor() as usize + 1;
            for run in off_at.chunk_by(|a, b| b.0 - a.0 <= gap && (a.1 > 0.0) == (b.1 > 0.0)) {
                let (Some(first), Some(last)) = (run.first(), run.last()) else { continue };
                if (run.len() as f64) * ft < LEAST_RUN * whole || run.len() < 2 {
                    continue;
                }
                let by = run.iter().fold(0.0, |most: f64, (_, b)| if b.abs() > most.abs() { *b } else { most });
                let ends = [first.0, last.0 + 1].map(|line| along_sign * (design[way].start + line as f64 * ft));
                found.push(Mismatch {
                    along,
                    from: js_min(ends[0], ends[1]),
                    to: js_max(ends[0], ends[1]),
                    off,
                    by_ft: by * off_sign,
                    upper: (side == 1) == (off_sign > 0.0),
                });
            }
        }
    }
    found.sort_by(|a, b| b.by_ft.abs().total_cmp(&a.by_ft.abs()).then((b.to - b.from).total_cmp(&(a.to - a.from))));
    found.truncate(MOST);
    found
}

/// What the fit's text says of them, a sentence each. INSIDE_NOT_COMPARED goes with the whole fit, once.
pub fn mismatch_lines(found: &[Mismatch]) -> Vec<String> {
    let axis = |a: Axis| match a {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    };
    let feet = |v: f64| to_js_string(js_round(v));
    found
        .iter()
        .map(|m| {
            let way = match (m.off, m.upper) {
                (Axis::X, true) => "farther to starboard",
                (Axis::X, false) => "farther to port",
                (Axis::Y, true) => "farther forward",
                (Axis::Y, false) => "farther aft",
                (Axis::Z, true) => "higher",
                (Axis::Z, false) => "lower",
            };
            let by = to_fixed(m.by_ft.abs(), 1);
            let at = format!("from {} {} to {}", axis(m.along), feet(m.from), feet(m.to));
            // The ship's edge lies outside the reference's, or inside it.
            if (m.by_ft > 0.0) == m.upper {
                format!("The ship reaches {by} ft {way} than the reference {at}.")
            } else {
                format!("The reference reaches {by} ft {way} than the ship {at}.")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit::outline::{center_offset, Outline};

    /// A mask of feet-wide pixels, solid in the boxes [x0, x1, y0, y1] given with y up from the bottom row.
    fn mask(w: u32, h: u32, boxes: &[[u32; 4]]) -> Mask {
        let mut bits = vec![0; (w * h) as usize];
        for [x0, x1, y0, y1] in boxes {
            for y in *y0..*y1 {
                for x in *x0..*x1 {
                    bits[((h - 1 - y) * w + x) as usize] = 1;
                }
            }
        }
        Mask { outline: Outline { width: w, height: h, bits }, ft_per_px: 1.0 }
    }

    /// The words for a reference and a ship laid center on center, the ship's bottom left corner at the view's [0, 0].
    fn said(reference: &Mask, design: &Mask, view: FitView) -> Vec<String> {
        let (dx, dy) = center_offset(reference, design).unwrap();
        let design_at = [0.0, f64::from(design.outline.height)];
        let reference_at = [design_at[0] - dx as f64, design_at[1] + dy as f64];
        mismatch_lines(&mismatches(&LaidOutlines { reference, design, reference_at, design_at, view, by_place: false, part_only: false }, 2.0))
    }

    #[test]
    fn a_ship_like_its_drawing_says_nothing() {
        let m = mask(100, 20, &[[0, 100, 0, 20]]);
        assert!(said(&m, &m, FitView::Right).is_empty());
    }

    #[test]
    fn a_belly_is_told_once_with_its_depth_and_place() {
        let reference = mask(100, 20, &[[0, 100, 0, 20]]);
        let ship = mask(100, 34, &[[0, 100, 14, 34], [20, 60, 0, 14]]);
        assert_eq!(said(&reference, &ship, FitView::Right), ["The ship reaches 14.0 ft lower than the reference from y 20 to 60."]);
        // The other way round, the reference reaches lower.
        assert_eq!(said(&ship, &reference, FitView::Right), ["The reference reaches 14.0 ft lower than the ship from y 20 to 60."]);
    }

    #[test]
    fn each_view_names_the_ships_axes_and_signs() {
        assert_eq!(view_axes(FitView::Right), [(Axis::Y, 1.0), (Axis::Z, 1.0)]);
        assert_eq!(view_axes(FitView::Left), [(Axis::Y, -1.0), (Axis::Z, 1.0)]);
        assert_eq!(view_axes(FitView::Front), [(Axis::X, -1.0), (Axis::Z, 1.0)]);
        assert_eq!(view_axes(FitView::Back), [(Axis::X, 1.0), (Axis::Z, 1.0)]);
        assert_eq!(view_axes(FitView::Top), [(Axis::X, 1.0), (Axis::Y, 1.0)]);
    }

    #[test]
    fn by_place_a_ship_moved_forward_is_too_far_forward_at_both_ends() {
        let m = mask(100, 20, &[[0, 100, 0, 20]]);
        let at = |design_at: Vec2, by_place: bool| mismatches(&LaidOutlines { reference: &m, design: &m, reference_at: [0.0, 20.0], design_at, view: FitView::Right, by_place, part_only: false }, 2.0);
        let found = at([5.0, 20.0], true);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|f| f.off == Axis::Y && f.by_ft == 5.0));
        assert!(at([5.0, 20.0], false).is_empty());
    }

    #[test]
    fn one_part_is_judged_where_its_edge_is_meant_to_be_the_ships() {
        let reference = mask(100, 40, &[[0, 100, 0, 40]]);
        // A belly from y 20 to 60, 6 ft short of the reference's bottom: its top and its ends are inside the ship, and not judged.
        let belly = mask(40, 10, &[[0, 40, 0, 10]]);
        let found = mismatches(&LaidOutlines { reference: &reference, design: &belly, reference_at: [0.0, 40.0], design_at: [20.0, 16.0], view: FitView::Right, by_place: true, part_only: true }, 2.0);
        assert_eq!(mismatch_lines(&found), ["The reference reaches 6.0 ft lower than the ship from y 20 to 60."]);
    }
}
