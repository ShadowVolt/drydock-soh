// SPDX-License-Identifier: MIT
//! Where a ship's outline leaves its reference's, in feet and in the ship's coordinates: "14.0 ft lower than the reference from x 20 to 60".

use crate::companion::Axis;
use crate::fit::outline::Mask;
use crate::fit::reference::{view_name, FitView};
use crate::js::jsnum::{js_max, js_min, js_round, to_fixed, to_js_string};
use crate::render::cameras::view_basis;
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
    /// The design is a part or a few of the ship: the stretches told are measured against its length alone. Laid by their place, the caller gives the reference
    /// cut to their box, as the score counts it: what lies past it is the rest of the ship.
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
    /// The drawing goes on there in a color too pale to be read as ship (reference.rs `pale_places`).
    pub pale: bool,
}

impl Mismatch {
    /// The ship's edge lies outside the reference's there.
    pub fn ship_outside(&self) -> bool {
        (self.by_ft > 0.0) == self.upper
    }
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

/// The view's right and up, each as the ship's axis it runs along and which way.
fn view_axes(view: FitView) -> [(Axis, f64); 2] {
    let basis = view_basis(view_name(view));
    let axis = |v: &Vec3| {
        let (k, a) = [Axis::X, Axis::Y, Axis::Z].into_iter().enumerate().fold((0, Axis::X), |best, (k, a)| if v[k].abs() > v[best.0].abs() { (k, a) } else { best });
        (a, if v[k] < 0.0 { -1.0 } else { 1.0 })
    };
    [axis(&basis.right), axis(&basis.up)]
}

/// Both outlines read across and along the view: the ship's, then the reference's.
fn profiles(o: &LaidOutlines<'_>) -> [[Profile; 2]; 2] {
    [(o.design, o.design_at), (o.reference, o.reference_at)].map(|(m, at)| [profile(m, at, true), profile(m, at, false)])
}

/// How far the reference is slid from center on center to where most of the edges agree, in feet right and up on the view; nothing by place.
pub fn slid(o: &LaidOutlines<'_>) -> Vec2 {
    let (ft, mut slid) = (o.design.ft_per_px, [0.0, 0.0]);
    if o.by_place || ft.is_nan() || ft <= 0.0 {
        return slid;
    }
    let [design, reference] = profiles(o);
    // The columns settle up and down, the rows left and right; each needs the other to pair its lines, so twice.
    for way in [0, 1, 0, 1] {
        let over = 1 - way;
        let differences = paired(&design[way], &reference[way], slid[way], slid[over], ft).flat_map(|(_, d, r)| [d[0] - r[0], d[1] - r[1]]).collect();
        slid[over] += median(differences);
    }
    slid
}

/// The stretches where an edge is off by `least_ft` or more over at least 2 % of the outline's length, the reference slid by `slid`: the worst first, at most 8. Only the
/// outer edges are compared: the inside of an outline says nothing, so a floor and an opening look alike.
pub fn mismatches(o: &LaidOutlines<'_>, slid: &Vec2, least_ft: f64) -> Vec<Mismatch> {
    let ft = o.design.ft_per_px;
    if !(ft > 0.0 && least_ft > 0.0) {
        return vec![];
    }
    let [design, reference] = profiles(o);
    let axes = view_axes(o.view);
    let mut found = vec![];
    for way in [0, 1] {
        let ((along, along_sign), (off, off_sign)) = (axes[way], axes[1 - way]);
        let length = |p: &Profile| p.lines.len() as f64 * ft;
        let whole = if o.part_only { length(&design[way]) } else { js_max(length(&design[way]), length(&reference[way])) };
        for side in [0, 1] {
            let off_at: Vec<(usize, f64)> = paired(&design[way], &reference[way], slid[way], slid[1 - way], ft)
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
                    pale: false,
                });
            }
        }
    }
    found.sort_by(|a, b| b.by_ft.abs().total_cmp(&a.by_ft.abs()).then((b.to - b.from).total_cmp(&(a.to - a.from))));
    found.truncate(MOST);
    found
}

/// What lies further along an axis, toward its greater end or its lesser.
fn farther(axis: Axis, greater: bool) -> &'static str {
    match (axis, greater) {
        (Axis::X, true) => "farther to starboard",
        (Axis::X, false) => "farther to port",
        (Axis::Y, true) => "farther forward",
        (Axis::Y, false) => "farther aft",
        (Axis::Z, true) => "higher",
        (Axis::Z, false) => "lower",
    }
}

/// How the reference was laid for the edges and the overlay, in words: slid by `slid` from center on center, or left there though the two sizes differ by `least_ft` or
/// more. None when neither is so, and by place.
pub fn laid_words(o: &LaidOutlines<'_>, slid: &Vec2, least_ft: f64) -> Option<String> {
    if o.by_place || o.design.outline.width == 0 {
        return None;
    }
    let axes = view_axes(o.view);
    let ways: Vec<String> = axes.iter().zip(slid).filter(|(_, by)| **by != 0.0).map(|((axis, sign), by)| format!("{} ft {}", to_fixed(by.abs(), 1), farther(*axis, by * sign > 0.0))).collect();
    let mut out = vec![];
    if !ways.is_empty() {
        out.push(format!("The edges and the overlay are laid where most of the edges agree, with the reference {} than center on center; the score is center on center.", ways.join(" and ")));
    }
    let (r, d) = (&o.reference.outline, &o.design.outline);
    for (((axis, _), by), (r, d)) in axes.iter().zip(slid).zip([(r.width, d.width), (r.height, d.height)]) {
        let differ = (f64::from(r) - f64::from(d)).abs() * o.design.ft_per_px;
        if *by == 0.0 && differ >= least_ft {
            let (what, ends) = match axis {
                Axis::X => ("widths", "neither side agrees better, so each side shows half of it"),
                Axis::Y => ("lengths", "neither end agrees better, so each end shows half of it"),
                Axis::Z => ("heights", "neither the top nor the bottom agrees better, so each shows half of it"),
            };
            out.push(format!("The {what} differ by {} ft and {ends}.", to_fixed(differ, 1)));
        }
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// What the fit's text says of them, a sentence each. INSIDE_NOT_COMPARED goes with the whole fit, once. `parts` is how many parts the outline is of, 0 the whole ship.
pub fn mismatch_lines(found: &[Mismatch], parts: usize) -> Vec<String> {
    let (who, reaches) = match parts {
        0 => ("ship", "reaches"),
        1 => ("part", "reaches"),
        _ => ("parts", "reach"),
    };
    let axis = |a: Axis| match a {
        Axis::X => "x",
        Axis::Y => "y",
        Axis::Z => "z",
    };
    let feet = |v: f64| to_js_string(js_round(v));
    found
        .iter()
        .map(|m| {
            let way = farther(m.off, m.upper);
            let by = to_fixed(m.by_ft.abs(), 1);
            let pale = if m.pale { " (the drawing is pale there)" } else { "" };
            let at = format!("from {} {} to {}{pale}", axis(m.along), feet(m.from), feet(m.to));
            if m.ship_outside() {
                format!("The {who} {reaches} {by} ft {way} than the reference {at}.")
            } else {
                format!("The reference reaches {by} ft {way} than the {who} {at}.")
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

    /// A reference and a ship laid center on center, the ship's bottom left corner at the view's [0, 0].
    fn centered<'a>(reference: &'a Mask, design: &'a Mask, view: FitView) -> LaidOutlines<'a> {
        let (dx, dy) = center_offset(reference, design).unwrap();
        let design_at = [0.0, f64::from(design.outline.height)];
        let reference_at = [design_at[0] - dx as f64, design_at[1] + dy as f64];
        LaidOutlines { reference, design, reference_at, design_at, view, by_place: false, part_only: false }
    }

    /// The words for a reference and a ship laid so.
    fn said(reference: &Mask, design: &Mask, view: FitView) -> Vec<String> {
        let o = centered(reference, design, view);
        mismatch_lines(&mismatches(&o, &slid(&o), 2.0), 0)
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
    fn a_reference_longer_at_one_end_is_said_to_be_moved_there() {
        // Nose up: 8 ft more at the tail, over 10 of the 40 ft across and then over all of them.
        let ship = mask(40, 200, &[[0, 40, 0, 200]]);
        let told = |reference: &Mask, view: FitView| {
            let o = centered(reference, &ship, view);
            laid_words(&o, &slid(&o), 2.0)
        };
        let tail = mask(40, 208, &[[0, 40, 8, 208], [15, 25, 0, 8]]);
        let moved = "The edges and the overlay are laid where most of the edges agree, with the reference 4.0 ft farther aft than center on center; the score is center on center.";
        assert_eq!(told(&tail, FitView::Top).as_deref(), Some(moved));
        assert_eq!(told(&tail, FitView::Bottom).as_deref(), Some(moved));
        let longer = mask(40, 208, &[[0, 40, 0, 208]]);
        assert_eq!(told(&longer, FitView::Top).as_deref(), Some("The lengths differ by 8.0 ft and neither end agrees better, so each end shows half of it."));
        assert_eq!(told(&ship, FitView::Top), None);
        // By place nothing is moved.
        let o = LaidOutlines { by_place: true, ..centered(&tail, &ship, FitView::Top) };
        assert_eq!((slid(&o), laid_words(&o, &slid(&o), 2.0)), ([0.0, 0.0], None));
    }

    #[test]
    fn each_view_names_the_ships_axes_and_signs() {
        assert_eq!(view_axes(FitView::Right), [(Axis::Y, 1.0), (Axis::Z, 1.0)]);
        assert_eq!(view_axes(FitView::Left), [(Axis::Y, -1.0), (Axis::Z, 1.0)]);
        assert_eq!(view_axes(FitView::Front), [(Axis::X, -1.0), (Axis::Z, 1.0)]);
        assert_eq!(view_axes(FitView::Back), [(Axis::X, 1.0), (Axis::Z, 1.0)]);
        assert_eq!(view_axes(FitView::Top), [(Axis::X, 1.0), (Axis::Y, 1.0)]);
        assert_eq!(view_axes(FitView::Bottom), [(Axis::X, -1.0), (Axis::Y, 1.0)]);
    }

    #[test]
    fn by_place_a_ship_moved_forward_is_too_far_forward_at_both_ends() {
        let m = mask(100, 20, &[[0, 100, 0, 20]]);
        let at = |design_at: Vec2, by_place: bool| {
            let o = LaidOutlines { reference: &m, design: &m, reference_at: [0.0, 20.0], design_at, view: FitView::Right, by_place, part_only: false };
            mismatches(&o, &slid(&o), 2.0)
        };
        let found = at([5.0, 20.0], true);
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|f| f.off == Axis::Y && f.by_ft == 5.0));
        assert!(at([5.0, 20.0], false).is_empty());
    }

    #[test]
    fn one_part_is_told_only_where_it_and_the_reference_it_is_judged_on_differ() {
        // A part 40 ft long and 10 ft high, and the reference as cut to its box: all of it, then but for the part's aft end.
        let part = mask(40, 10, &[[0, 40, 0, 10]]);
        let told = |reference: &Mask| {
            let found = mismatches(&LaidOutlines { reference, design: &part, reference_at: [20.0, 16.0], design_at: [20.0, 16.0], view: FitView::Right, by_place: true, part_only: true }, &[0.0, 0.0], 2.0);
            mismatch_lines(&found, 1)
        };
        assert!(told(&part).is_empty());
        assert_eq!(told(&mask(40, 10, &[[6, 40, 0, 10]])), ["The part reaches 6.0 ft farther aft than the reference from z 6 to 16."]);
    }
}
