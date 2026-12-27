// SPDX-License-Identifier: MIT
//! A loft's end rounded by a radius: the sections that make the rounding, put in before the loft is made, so that all that follows (the loft, the drawing it keeps, its cuts) sees plain sections.
//!
//! - **A quarter circle in ROUND_POINTS sections**, as many as a round corner of a form has points. The first stands the radius before the end, on the loft's own sides; each of the others is the
//!   outline that the loft has at its place, drawn in square to its edges (`offset_profile`) by what the circle has there. The last is the cap, drawn in by the radius.
//! - **Every point goes in by its edges' own distance, and none stays.** Scaling a section moves the points far from its middle more than those near it, and the sides between points that move and
//!   points that don't are splinters.
//! - The sections lie parallel to the end, which may lean: each point goes back along its own side of the loft.
//! - A radius fits as long as no edge is drawn in to nothing or to a splinter, no two edges come that near to each other, and the loft has that much length beside the end.

use crate::build::hull::frames::{normalize_frames, on_frame, Frame};
use crate::build::hull::loft::{laid, refused, Laid, LoftCaps, LoftForm, LoftFrame, LoftSection, SectionLoftSpec, WHAT};
use crate::build::hull::profiles::{offset_profile, ProfileSpec};
use crate::build::shapes::MIN_EDGE_FT;
use crate::checks::diagnostics_shape::SLIVER_ALTITUDE_FT;
use crate::companion::outline::ROUND_POINTS;
use crate::format::errors::SohError;
use crate::js::jsmath::{cos, hypot2, sin};
use crate::js::jsnum::{js_max, js_min, to_js_string};
use crate::vec3::{add_scaled, cross, dot, scale, sub, Vec2, Vec3};
use std::borrow::Cow;
use std::f64::consts::FRAC_PI_2;

/// How far each end of a loft is rounded, in feet; None leaves it square.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoftRound {
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// An edge or a stretch shorter than this makes splinters.
const THIN_FT: f64 = 2.0 * SLIVER_ALTITUDE_FT;
/// The least radius: the strips between its sections are about THIN_FT wide.
const LEAST_FT: f64 = 0.05;

/// The spec with its rounding made into sections, and `round` taken out; the same spec when it has none. The rounding is a quarter circle: the loft keeps its length, and its last section shrinks
/// inward by the radius (`offset_profile`). Refused where the radius is more than the end's stretch or its section leaves room for ("the end can be rounded by 3.2 ft at the most"), and on an end
/// that isn't capped. One along a path comes back as the same sections on their frames.
pub fn rounded(spec: &SectionLoftSpec) -> Result<Cow<'_, SectionLoftSpec>, SohError> {
    let Some(round) = spec.common.round.filter(|r| *r != LoftRound::default()) else { return Ok(Cow::Borrowed(spec)) };
    for (name, radius, own) in [("start", round.start, LoftCaps::Start), ("end", round.end, LoftCaps::End)] {
        let caps = spec.common.caps.unwrap_or(LoftCaps::Both);
        let Some(r) = radius else { continue };
        if caps != LoftCaps::Both && caps != own {
            return refused(format!("the loft is open at its {name}, and only a closed end can be rounded; leave round.{name} out, or close it with caps"));
        }
        if !(r.is_finite() && r >= LEAST_FT) {
            return refused(format!("round.{name} must be a radius in feet of at least {}, got {}", to_js_string(LEAST_FT), to_js_string(r)));
        }
    }
    let Laid { mut frames, mut profiles, reversed, steps } = laid(spec)?;
    if steps.is_empty() {
        frames = normalize_frames(WHAT, &frames, &profiles)?;
    }
    // Both in the order the loft runs, whose first section is the given last when it runs the other way.
    let mut ends = [("start", round.start), ("end", round.end)];
    if reversed {
        ends.reverse();
    }
    for (i, (name, radius)) in ends.into_iter().enumerate() {
        let Some(radius) = radius else { continue };
        let (at, beside) = if i == 0 { (0, 1) } else { (profiles.len() - 1, profiles.len() - 2) };
        let end = End::new(&frames[at], &profiles[at], &frames[beside], &profiles[beside], if i == 0 { 1.0 } else { -1.0 });
        let Some(rings) = end.rings(radius) else { return refused(end.too_large(name, radius)) };
        let mut new: Vec<(Frame, Vec<Vec2>)> = rings.into_iter().map(|(deep, outline)| (Frame { origin: add_scaled(&end.frame.origin, &end.inward, deep).map(|x| x + 0.0), ..end.frame.clone() }, outline)).collect();
        if i == 0 {
            new.reverse();
        }
        let (new_frames, outlines): (Vec<Frame>, Vec<Vec<Vec2>>) = new.into_iter().unzip();
        frames.splice(at..=at, new_frames);
        profiles.splice(at..=at, outlines);
    }
    if reversed {
        frames.reverse();
        profiles.reverse();
    }
    let sections = frames.into_iter().zip(profiles.into_iter().map(ProfileSpec::Vec2s));
    let form = match &spec.form {
        LoftForm::Axis { axis, .. } => LoftForm::Axis { axis: *axis, sections: sections.map(|(f, profile)| LoftSection { profile, at: f.origin[*axis as usize] }).collect() },
        LoftForm::Frames(_) | LoftForm::Path(_) => LoftForm::Frames(sections.map(|(frame, profile)| LoftFrame { frame, profile }).collect()),
    };
    let mut common = spec.common.clone();
    common.round = None;
    Ok(Cow::Owned(SectionLoftSpec { common, form }))
}

/// An end of a loft and the sides that lead to it.
struct End<'a> {
    frame: &'a Frame,
    outline: &'a [Vec2],
    /// Square to the end, into the loft.
    inward: Vec3,
    /// Each point of the section beside it: where it is across the end's plane, and how far in.
    beside: Vec<(Vec2, f64)>,
    /// The least and the most of those distances. They differ where the two sections lean against each other.
    deep: [f64; 2],
}

impl<'a> End<'a> {
    /// `way`: 1 where the loft runs on from this end, -1 where it runs to it.
    fn new(frame: &'a Frame, outline: &'a [Vec2], next: &Frame, profile: &[Vec2], way: f64) -> End<'a> {
        let inward = scale(&cross(&frame.u, &frame.v), way);
        let beside: Vec<(Vec2, f64)> = profile
            .iter()
            .map(|q| {
                let d = sub(&on_frame(next, q), &frame.origin);
                ([dot(&d, &frame.u), dot(&d, &frame.v)], dot(&d, &inward))
            })
            .collect();
        let deep = [beside.iter().fold(f64::INFINITY, |a, b| js_min(a, b.1)), beside.iter().fold(0.0, |a, b| js_max(a, b.1))];
        End { frame, outline, inward, beside, deep }
    }

    /// The loft's own outline `deep` feet in from the end, on a plane along it.
    fn outline_at(&self, deep: f64) -> Vec<Vec2> {
        let on = |(p, (q, far)): (&Vec2, &(Vec2, f64))| [0, 1].map(|k| p[k] + (q[k] - p[k]) * (deep / far));
        self.outline.iter().zip(&self.beside).map(on).collect()
    }

    /// The sections of a rounding, each with how far in it stands, from the innermost to the end; None where the radius doesn't fit. The innermost is left out where the section beside the end stands
    /// there already.
    fn rings(&self, radius: f64) -> Option<Vec<(f64, Vec<Vec2>)>> {
        let [least, most] = self.deep;
        let met = most - radius < THIN_FT && radius <= least + MIN_EDGE_FT;
        if !met && !(least - radius >= THIN_FT) {
            return None;
        }
        let ring = |k: usize| {
            let turn = FRAC_PI_2 * k as f64 / (ROUND_POINTS - 1) as f64;
            let (deep, by) = (radius * (1.0 - sin(turn)), radius * (1.0 - cos(turn)));
            let own = self.outline_at(deep);
            let outline = if k == 0 { own } else { drawn_in(&own, by)? };
            // Two edges that are about to meet leave a sliver of the cap between them.
            if k == ROUND_POINTS - 1 {
                offset_profile(&outline, -SLIVER_ALTITUDE_FT).ok()?;
            }
            Some((deep, outline))
        };
        (usize::from(met)..ROUND_POINTS).map(ring).collect()
    }

    /// The largest radius that fits, to a hundredth of a foot down.
    fn largest(&self, below: f64) -> Option<f64> {
        let fits = |r: f64| r >= LEAST_FT && self.rings(r).is_some();
        if !fits(LEAST_FT) {
            return None;
        }
        let (mut lo, mut hi) = (LEAST_FT, js_min(below, self.deep[1] + 1.0));
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if fits(mid) { lo = mid } else { hi = mid }
        }
        let whole = (lo * 100.0).floor();
        (0..3).map(|k| (whole - f64::from(k)) / 100.0).find(|r| fits(*r))
    }

    fn too_large(&self, name: &str, radius: f64) -> String {
        let Some(most) = self.largest(radius) else {
            return format!("the {name} can't be rounded: its outline or the loft beside it leaves no room for even {} ft", to_js_string(LEAST_FT));
        };
        let why = if self.deep[0] - most < 2.0 * THIN_FT { "the section beside it stands there" } else { "further in its outline closes up" };
        format!("the {name} can be rounded by {} ft at the most, not {}; {why}", to_js_string(most), to_js_string(radius))
    }
}

/// An outline drawn in by `by` feet, None where that takes an edge away or leaves one too short: under THIN_FT, or, for one that was hardly longer, under half of what it was.
fn drawn_in(outline: &[Vec2], by: f64) -> Option<Vec<Vec2>> {
    let new = offset_profile(outline, -by).ok()?;
    let long = |l: &[Vec2], i: usize| {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        hypot2(b[0] - a[0], b[1] - a[1])
    };
    (0..new.len()).all(|i| long(&new, i) >= js_min(THIN_FT, long(outline, i) / 2.0)).then_some(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::kernel::{check_closed_solid, signed_volume};
    use crate::build::hull::loft::{section_loft, LoftCommon, LoftCommonUv, PathLoft, PathLoftPath, PathLoftProfile};
    use crate::build::hull::profiles::ProfileSpecEllipse;
    use crate::checks::diagnostics_shape::is_sliver;
    use crate::companion::Axis;
    use crate::mesh::Mesh;
    use crate::vec3::{box_of, distance, length};
    use std::sync::Arc;

    const BAR: [Vec2; 4] = [[-5.0, -5.0], [5.0, -5.0], [5.0, 5.0], [-5.0, 5.0]];

    fn along(axis: Axis, sections: &[(f64, &[Vec2])], start: Option<f64>, end: Option<f64>) -> SectionLoftSpec {
        let sections = sections.iter().map(|(at, p)| LoftSection { profile: ProfileSpec::Vec2s(p.to_vec()), at: *at }).collect();
        SectionLoftSpec { common: LoftCommon { round: Some(LoftRound { start, end }), ..LoftCommon::default() }, form: LoftForm::Axis { axis, sections } }
    }

    /// The faces, closed and outward and without a splinter.
    #[track_caller]
    fn sound(spec: &SectionLoftSpec) -> Arc<Mesh> {
        let m = section_loft(spec).unwrap_or_else(|e| panic!("{}", e.message));
        check_closed_solid("the loft", &m, "it").unwrap_or_else(|e| panic!("{}", e.message));
        for t in m.shape.pos.view().tris() {
            let longest = (0..3).map(|k| distance(t[k], t[(k + 1) % 3])).fold(0.0, f64::max);
            let h = length(&cross(&sub(t[1], t[0]), &sub(t[2], t[0]))) / longest;
            assert!(!is_sliver(h, longest), "a splinter {h} by {longest} at {t:?}");
        }
        m
    }
    #[track_caller]
    fn why(spec: &SectionLoftSpec) -> String {
        section_loft(spec).err().unwrap_or_else(|| panic!("not refused")).message
    }

    /// What a square bar loses at an end that is rounded: between two squares of sides a and b is h (a² + ab + b²) / 3.
    fn lost(side: f64, r: f64) -> f64 {
        let at = |k: usize| (FRAC_PI_2 * k as f64 / 4.0).sin_cos();
        let kept: f64 = (0..4).map(|k| {
            let ((s, c), (t, d)) = (at(k), at(k + 1));
            let (a, b) = (side - 2.0 * r * (1.0 - c), side - 2.0 * r * (1.0 - d));
            r * (t - s) * (a * a + a * b + b * b) / 3.0
        }).sum();
        side * side * r - kept
    }

    #[test]
    fn a_square_bar_keeps_its_length_and_its_cap_is_drawn_in() {
        for (start, end) in [(None, Some(1.0)), (Some(2.0), None), (Some(2.0), Some(1.0))] {
            let m = sound(&along(Axis::Y, &[(0.0, &BAR), (20.0, &BAR)], start, end));
            let want = 2000.0 - [start, end].iter().flatten().map(|r| lost(10.0, *r)).sum::<f64>();
            assert!((signed_volume(&m) - want).abs() < 1e-6, "{} and not {want}", signed_volume(&m));
            for (at, r) in [(0.0, start), (20.0, end)] {
                let cap = box_of(m.shape.pos.view().iter().filter(|p| p[1] == at)).unwrap();
                let half = 5.0 - r.unwrap_or(0.0);
                assert!((0..3).all(|k| k == 1 || (cap.max[k] - half).abs() < 1e-9 && (cap.min[k] + half).abs() < 1e-9), "at {at}: {:?} to {:?}", cap.min, cap.max);
            }
        }
    }

    #[test]
    fn the_given_start_stays_the_start_when_the_sections_go_down() {
        let m = sound(&along(Axis::Z, &[(20.0, &BAR), (0.0, &BAR)], Some(2.0), None));
        let widest = |at: f64| box_of(m.shape.pos.view().iter().filter(|p| p[2] == at)).unwrap().max[0];
        assert!((widest(20.0) - 3.0).abs() < 1e-9 && widest(0.0) == 5.0);
        // The other way of the same loft holds the same.
        assert!((signed_volume(&m) - signed_volume(&sound(&along(Axis::Z, &[(0.0, &BAR), (20.0, &BAR)], None, Some(2.0))))).abs() < 1e-9);
    }

    #[test]
    fn an_outline_with_an_inward_corner_is_drawn_in_along_its_edges() {
        // An L, 4 ft thick.
        let l: [Vec2; 6] = [[0.0, 0.0], [20.0, 0.0], [20.0, 4.0], [4.0, 4.0], [4.0, 16.0], [0.0, 16.0]];
        let spec = along(Axis::X, &[(0.0, &l), (10.0, &l)], None, Some(1.5));
        let m = sound(&spec);
        let mut cap: Vec<[i64; 2]> = m.shape.pos.view().iter().filter(|p| p[0] == 10.0).map(|p| [p[1], p[2]].map(|x| (x * 1e6).round() as i64)).collect();
        cap.sort_unstable();
        cap.dedup();
        let want = [[1.5, 1.5], [1.5, 14.5], [2.5, 2.5], [2.5, 14.5], [18.5, 1.5], [18.5, 2.5]].map(|p: Vec2| p.map(|x| (x * 1e6).round() as i64));
        assert_eq!(cap, want);
        // Its legs close at 2 ft.
        let e = why(&along(Axis::X, &[(0.0, &l), (10.0, &l)], None, Some(3.0)));
        assert!(e.contains("the end can be rounded by 1.9") && e.contains("not 3; further in its outline closes up"), "{e}");
    }

    #[test]
    fn the_largest_radius_named_is_one_that_works() {
        let circle = |w: f64, h: f64| ProfileSpec::Ellipse { ellipse: ProfileSpecEllipse { width: w, height: h, segments: Some(24.0) } };
        let spec = |start: Option<f64>, end: Option<f64>| SectionLoftSpec {
            common: LoftCommon { round: Some(LoftRound { start, end }), ..LoftCommon::default() },
            form: LoftForm::Axis { axis: Axis::Y, sections: vec![LoftSection { profile: circle(12.0, 8.0), at: 0.0 }, LoftSection { profile: circle(16.0, 10.0), at: 6.0 }, LoftSection { profile: circle(12.0, 8.0), at: 30.0 }] },
        };
        sound(&spec(Some(2.0), Some(2.2)));
        for (start, end) in [(None, Some(9.0)), (Some(7.0), None), (Some(1e9), None)] {
            let e = why(&spec(start, end));
            let most: f64 = e.split("rounded by ").nth(1).and_then(|x| x.split(' ').next()).and_then(|x| x.parse().ok()).unwrap_or_else(|| panic!("{e}"));
            assert!(most > 1.0 && most < 4.0, "{e}");
            sound(&spec(start.map(|_| most), end.map(|_| most)));
        }
        // By its length: all of it, but no more, and what the other end leaves of it.
        sound(&along(Axis::Y, &[(0.0, &BAR), (3.0, &BAR)], None, Some(3.0)));
        let e = why(&along(Axis::Y, &[(0.0, &BAR), (3.0, &BAR)], None, Some(4.0)));
        assert!(e.contains("the end can be rounded by 3 ft at the most, not 4; the section beside it stands there"), "{e}");
        let both = along(Axis::Y, &[(0.0, &BAR), (3.0, &BAR)], Some(1.0), Some(2.0));
        sound(&both);
        let e = why(&along(Axis::Y, &[(0.0, &BAR), (3.0, &BAR)], Some(1.0), Some(2.5)));
        assert!(e.contains("the end can be rounded by 2 ft at the most"), "{e}");
    }

    #[test]
    fn an_open_end_and_a_hair_of_a_radius_are_refused() {
        let mut spec = along(Axis::Y, &[(0.0, &BAR), (20.0, &BAR)], None, Some(1.0));
        spec.common.caps = Some(LoftCaps::Start);
        assert!(why(&spec).contains("open at its end"), "{}", why(&spec));
        assert!(why(&along(Axis::Y, &[(0.0, &BAR), (20.0, &BAR)], None, Some(0.01))).contains("at least 0.05"));
        assert!(why(&along(Axis::Y, &[(0.0, &BAR), (20.0, &BAR)], Some(f64::NAN), None)).contains("round.start"));
        // An outline too thin for any.
        let slip: [Vec2; 4] = [[0.0, 0.0], [5.0, 0.0], [5.0, 0.08], [0.0, 0.08]];
        assert!(why(&along(Axis::Y, &[(0.0, &slip), (20.0, &slip)], None, Some(1.0))).contains("the end can't be rounded"));
    }

    #[test]
    fn an_end_that_leans_is_rounded_square_to_itself() {
        // The end turned 30 degrees about the ship's x.
        let (s, c) = (0.5, 0.75_f64.sqrt());
        let frame = |origin: Vec3, v: Vec3| Frame { origin, u: [1.0, 0.0, 0.0], v };
        let bar = || ProfileSpec::Vec2s(BAR.to_vec());
        let frames = vec![LoftFrame { frame: frame([0.0; 3], [0.0, 1.0, 0.0]), profile: bar() }, LoftFrame { frame: frame([0.0, 0.0, 20.0], [0.0, c, s]), profile: bar() }];
        let spec = SectionLoftSpec { common: LoftCommon { round: Some(LoftRound { start: None, end: Some(1.0) }), ..LoftCommon::default() }, form: LoftForm::Frames(frames) };
        let m = sound(&spec);
        // On the end's own plane, 1 ft in on every side; and no point stands out past that plane.
        let n = [0.0, -s, c];
        let far = |p: &Vec3| dot(&sub(p, &[0.0, 0.0, 20.0]), &n);
        let cap: Vec<Vec3> = m.shape.pos.view().iter().filter(|p| far(p).abs() < 1e-9).copied().collect();
        assert!(cap.iter().all(|p| (p[0].abs() - 4.0).abs() < 1e-9 && ((p[1] * c + (p[2] - 20.0) * s).abs() - 4.0).abs() < 1e-9), "{cap:?}");
        assert!(cap.len() >= 4 && m.shape.pos.view().iter().all(|p| far(p) < 1e-9));
        // Where the rounding begins the sides are the loft's own, 1 ft in.
        let begins: Vec<Vec3> = m.shape.pos.view().iter().filter(|p| (far(p) + 1.0).abs() < 1e-9).copied().collect();
        assert!(begins.len() >= 4 && begins.iter().all(|p| (p[0].abs() - 5.0).abs() < 1e-9), "{begins:?}");
    }

    #[test]
    fn a_loft_along_a_path_is_rounded_too() {
        let path = PathLoft { path: PathLoftPath::Vec3s(vec![[0.0; 3], [0.0, 20.0, 0.0], [10.0, 40.0, 0.0]]), profile: PathLoftProfile::ProfileSpec(ProfileSpec::Vec2s(BAR.to_vec())), scale: None, up: None, max_mitre: None, blend: None };
        let mut spec = SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Path(path) };
        let square = signed_volume(&sound(&spec));
        spec.common.round = Some(LoftRound { start: Some(1.0), end: Some(1.0) });
        let round = signed_volume(&sound(&spec));
        assert!((square - round - 2.0 * lost(10.0, 1.0)).abs() < 1e-6, "{square} and {round}");
    }

    #[test]
    fn without_a_radius_the_spec_is_the_one_given() {
        for round in [None, Some(LoftRound::default())] {
            let mut spec = along(Axis::Y, &[(0.0, &BAR), (20.0, &BAR)], None, None);
            spec.common.round = round;
            assert!(matches!(rounded(&spec).unwrap(), Cow::Borrowed(_)));
        }
        // And plain points without UVs along are `loft`'s own faces, rounded too.
        let mut plain = along(Axis::Y, &[(0.0, &BAR), (20.0, &BAR)], None, Some(1.0));
        plain.common.uv = Some(LoftCommonUv::None);
        sound(&plain);
    }
}
