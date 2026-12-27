// SPDX-License-Identifier: MIT
//! What a loft tells of a point that jumps: one that moves far sideways between two sections close together, which leaves a spike or a fold in the skin.
//!
//! - **Sideways** is across the section, less the way that most of its points go: a loft that leans or is offset has no jump.
//! - **A point jumps by itself.** What spreading or shrinking the outline along its two axes would do is taken off, by what all the other points do: a flare, a taper and a nose that closes have
//!   nothing left. And a stretch in which every edge keeps its direction is no jump at all: an outline drawn in or let out, as for a shoulder or for an end rounded by hand.
//! - **The limit is three times as far sideways as the sections are apart** (`LIMIT`). Measured on the lofts in this repository on 2026-12-26: the sample shuttle's and the showcase's hulls, pods,
//!   nacelles and scoop, and the guide's example, have 0.2 at the most; a cabin roof that drops 5 ft within 1 ft has 1.4, and a 20 by 12 ft rounded box that becomes a 6 ft circle within 1 ft 2.0.
//!   A corner out of place by 6 ft within 1 ft has 6, one by 30 ft within 2 ft 15. So the limit lies between what is drawn on purpose and what isn't.

use crate::build::hull::frames::{on_frame, point_text};
use crate::build::hull::loft::{laid, Laid, LoftForm, PathLoftProfile, SectionLoftSpec};
use crate::build::hull::profiles::{profile_of, ProfileSpec};
use crate::build::shapes::{signed_area, MIN_EDGE_FT};
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min, to_fixed};
use crate::vec3::{cross, dot, sub, Vec2, Vec3};

/// A point jumps when it moves more than this many times as far sideways as its two sections are apart.
const LIMIT: f64 = 3.0;
/// Less than this share of the loft's widest section shows in no skin.
const SEEN: f64 = 0.01;
/// The sine of the turn, 2 degrees, up to which an edge keeps its direction.
const STRAIGHT: f64 = 0.035;
/// So many are told.
const MOST: usize = 3;

/// The worst point between two sections.
struct Jump {
    /// How many times as far sideways as the sections are apart.
    steep: f64,
    point: usize,
    /// How many more jump there.
    more: usize,
    sideways: f64,
    apart: f64,
    /// The first of the two sections, in the order the loft runs.
    section: usize,
}

/// For `ChangeEvent::told`, the worst first, at most 3, each the worst point between two sections: "Point 7 moves 30.0 ft sideways between sections 2 and 3, which are 3.0 ft apart, from (x, y, z) to
/// (x, y, z)." Points and sections are numbered from 0 as the spec has them. A step (two sections in one place) is meant and isn't told, nor a loft whose every point goes along, as a flare does.
/// `spec` is as it was given, before `rounded`. Nothing for one that the loft refuses.
pub fn loft_jumps(spec: &SectionLoftSpec) -> Vec<String> {
    let Ok(loft) = laid(spec) else { return vec![] };
    let wide = loft.profiles.iter().map(|p| extent(p)).fold(0.0, js_max);
    let mut all: Vec<Jump> = (1..loft.frames.len()).filter_map(|k| jump_between(&loft, k - 1, wide)).collect();
    all.sort_by(|a, b| b.steep.total_cmp(&a.steep));
    all.iter().take(MOST).map(|j| told(spec, &loft, j)).collect()
}

/// The larger side of a profile's box.
fn extent(p: &[Vec2]) -> f64 {
    let side = |k: usize| p.iter().fold(f64::NEG_INFINITY, |a, q| js_max(a, q[k])) - p.iter().fold(f64::INFINITY, |a, q| js_min(a, q[k]));
    js_max(side(0), side(1))
}

fn middle_of(mut l: Vec<f64>) -> f64 {
    l.sort_by(f64::total_cmp);
    (l[(l.len() - 1) / 2] + l[l.len() / 2]) / 2.0
}

/// The worst point between section `s` and the next.
fn jump_between(loft: &Laid, s: usize, wide: f64) -> Option<Jump> {
    let (f, p, q) = (&loft.frames[s], &loft.profiles[s], &loft.profiles[s + 1]);
    let n = p.len();
    // The next section as the plane of this one has it, and how far ahead of it each point is.
    let along = cross(&f.u, &f.v);
    let ahead: Vec<Vec3> = q
        .iter()
        .map(|q| {
            let d = sub(&on_frame(&loft.frames[s + 1], q), &f.origin);
            [dot(&d, &f.u), dot(&d, &f.v), dot(&d, &along)]
        })
        .collect();
    let apart = middle_of(ahead.iter().map(|a| a[2]).collect());
    if !(apart > MIN_EDGE_FT) || (0..n).all(|i| keeps_its_way([&p[i], &p[(i + 1) % n]], [&ahead[i], &ahead[(i + 1) % n]])) {
        return None;
    }
    let moves: [Vec<f64>; 2] = [0, 1].map(|k| (0..n).map(|i| ahead[i][k] - p[i][k]).collect());
    let common = [0, 1].map(|k| middle_of(moves[k].clone()));
    let own = [0, 1].map(|k| by_itself(&p.iter().map(|q| q[k]).collect::<Vec<_>>(), &moves[k]));
    let sideways = |i: usize| hypot2(moves[0][i] - common[0], moves[1][i] - common[1]);
    let jumps: Vec<(usize, f64)> = (0..n).map(|i| (i, js_min(sideways(i), hypot2(own[0][i], own[1][i])))).filter(|x| x.1 > LIMIT * apart && x.1 > SEEN * wide).collect();
    let worst = jumps.iter().fold(None, |a: Option<&(usize, f64)>, b| if a.is_some_and(|a| a.1 >= b.1) { a } else { Some(b) })?;
    Some(Jump { steep: worst.1 / apart, point: worst.0, more: jumps.len() - 1, sideways: sideways(worst.0), apart, section: s })
}

/// Whether an edge goes the same way in the next section.
fn keeps_its_way([a, b]: [&Vec2; 2], [c, d]: [&Vec3; 2]) -> bool {
    let (e, f) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let turn = e[0] * f[1] - e[1] * f[0];
    e[0] * f[0] + e[1] * f[1] > 0.0 && turn.abs() <= STRAIGHT * hypot2(e[0], e[1]) * hypot2(f[0], f[1])
}

/// How far each value's move is from what the others' moves have for its place, by the straight line through theirs. 0 where they can't tell, as the only one off a line of all the others.
fn by_itself(at: &[f64], moves: &[f64]) -> Vec<f64> {
    let n = at.len() as f64;
    let mean = |l: &[f64]| l.iter().sum::<f64>() / n;
    let (x, y) = (mean(at), mean(moves));
    let spread: f64 = at.iter().map(|a| (a - x) * (a - x)).sum();
    let slope = if spread > 0.0 { at.iter().zip(moves).map(|(a, m)| (a - x) * (m - y)).sum::<f64>() / spread } else { 0.0 };
    let off = |(a, m): (&f64, &f64)| {
        // The share it has in the line itself: what is off that line is off the others' by 1 over the rest.
        let share = 1.0 / n + if spread > 0.0 { (a - x) * (a - x) / spread } else { 0.0 };
        if 1.0 - share > 1e-6 { (m - y - slope * (a - x)) / (1.0 - share) } else { 0.0 }
    };
    at.iter().zip(moves).map(off).collect()
}

fn told(spec: &SectionLoftSpec, loft: &Laid, j: &Jump) -> String {
    let feet = |x: f64| to_fixed(x, if x < 1.0 { 2 } else { 1 });
    let place = |s: usize| point_text(&on_frame(&loft.frames[s], &loft.profiles[s][j.point]));
    let last = loft.frames.len() - 1;
    // As the spec has them.
    let (first, from, to) = if loft.reversed { (last - j.section - 1, j.section + 1, j.section) } else { (j.section, j.section, j.section + 1) };
    let point = given_point(spec, first, j.point, loft.profiles[0].len()).map_or("A point".to_owned(), |i| format!("Point {i}"));
    let more = match j.more {
        0 => String::new(),
        1 => " One more jumps there.".to_owned(),
        n => format!(" {n} more jump there."),
    };
    format!("{point} moves {} ft sideways between sections {first} and {}, which are {} ft apart, from {} to {}.{more}", feet(j.sideways), first + 1, feet(j.apart), place(from), place(to))
}

/// The number that a point of the loft has in its section's own list: another one in a list that goes round clockwise, and none that is sure where points were added to the section.
pub(crate) fn given_point(spec: &SectionLoftSpec, section: usize, point: usize, count: usize) -> Option<usize> {
    let profile = match &spec.form {
        LoftForm::Axis { sections, .. } => &sections.get(section)?.profile,
        LoftForm::Frames(l) => &l.get(section)?.profile,
        LoftForm::Path(p) => match &p.profile {
            PathLoftProfile::ProfileSpec(x) => x,
            PathLoftProfile::PerPoint { per_point } => per_point.first()?,
        },
    };
    match profile {
        ProfileSpec::Vec2s(l) if l.len() == count => Some(if signed_area(l) < 0.0 { (count - point) % count } else { point }),
        ProfileSpec::Vec2s(_) => None,
        named => (profile_of(named, "").ok()?.len() == count).then_some(point),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::frames::Frame;
    use crate::build::hull::loft::{LoftCommon, LoftCommonMatch, LoftFrame, LoftSection, PathLoft, PathLoftPath};
    use crate::build::hull::profiles::{offset_profile, ProfileSpecEllipse, ProfileSpecRoundedRect};
    use crate::companion::Axis;
    use crate::given::OneOrFour;

    fn ellipse(w: f64, h: f64) -> ProfileSpec {
        ProfileSpec::Ellipse { ellipse: ProfileSpecEllipse { width: w, height: h, segments: Some(16.0) } }
    }
    fn boxed(w: f64, h: f64, r: f64) -> ProfileSpec {
        ProfileSpec::RoundedRect { rounded_rect: ProfileSpecRoundedRect { width: w, height: h, radius: OneOrFour::One(r), segments: Some(4.0) } }
    }
    fn along(sections: Vec<(f64, ProfileSpec)>) -> SectionLoftSpec {
        SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Axis { axis: Axis::Y, sections: sections.into_iter().map(|(at, profile)| LoftSection { profile, at }).collect() } }
    }
    /// The ellipse's points, one of them off by some feet up.
    fn with_one_off(point: usize, by: f64) -> ProfileSpec {
        let mut p = profile_of(&ellipse(14.0, 20.0), "").unwrap();
        p[point][0] += by;
        ProfileSpec::Vec2s(p)
    }
    #[track_caller]
    fn silent(what: &str, spec: &SectionLoftSpec) {
        assert_eq!(loft_jumps(spec), Vec::<String>::new(), "{what}");
    }

    #[test]
    fn a_point_that_jumps_is_told_with_its_place() {
        let spec = along(vec![(0.0, ellipse(14.0, 20.0)), (30.0, ellipse(14.0, 20.0)), (32.0, with_one_off(0, 30.0)), (60.0, with_one_off(0, 30.0))]);
        // Across y a profile's first number is up, its second to starboard.
        assert_eq!(loft_jumps(&spec), ["Point 0 moves 30.0 ft sideways between sections 1 and 2, which are 2.0 ft apart, from (0.0, 30.0, 7.0) to (0.0, 32.0, 37.0)."]);
        // Given from the far end on, the sections keep their numbers.
        let LoftForm::Axis { axis, mut sections } = spec.form else { panic!("an axis") };
        sections.reverse();
        let back = SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Axis { axis, sections } };
        assert_eq!(loft_jumps(&back), ["Point 0 moves 30.0 ft sideways between sections 1 and 2, which are 2.0 ft apart, from (0.0, 32.0, 37.0) to (0.0, 30.0, 7.0)."]);
    }

    #[test]
    fn a_list_that_goes_round_clockwise_keeps_its_numbers() {
        let square = |out: f64| ProfileSpec::Vec2s(vec![[-5.0, -5.0], [-5.0, 5.0], [5.0, 5.0], [5.0 + out, -5.0]]);
        let l = loft_jumps(&along(vec![(0.0, square(0.0)), (2.0, square(20.0))]));
        assert!(l.len() == 1 && l[0].starts_with("Point 3 moves 20.0 ft sideways between sections 0 and 1, which are 2.0 ft apart, from (-5.0, 0.0, 5.0) to (-5.0, 2.0, 25.0)."), "{l:?}");
    }

    #[test]
    fn the_worst_come_first_and_no_more_than_three() {
        let round = || ellipse(14.0, 20.0);
        let spec = along(vec![(0.0, round()), (2.0, with_one_off(1, 12.0)), (4.0, round()), (6.0, with_one_off(1, 30.0)), (8.0, round()), (50.0, round())]);
        let l = loft_jumps(&spec);
        assert!(l.len() == 3 && l[0].contains("30.0 ft") && l[1].contains("30.0 ft") && l[2].contains("12.0 ft"), "{l:?}");
        // Several that go together are one line.
        let mut p = profile_of(&round(), "").unwrap();
        p[1][0] += 30.0;
        p[2][0] += 28.0;
        let l = loft_jumps(&along(vec![(0.0, round()), (3.0, ProfileSpec::Vec2s(p))]));
        assert!(l.len() == 1 && l[0].starts_with("Point 1 moves 30.0 ft") && l[0].ends_with("One more jumps there."), "{l:?}");
    }

    #[test]
    fn what_goes_along_as_a_whole_is_not_told() {
        silent("a flare", &along(vec![(0.0, ellipse(6.0, 8.0)), (1.0, ellipse(36.0, 60.0))]));
        silent("a taper", &along(vec![(0.0, boxed(12.0, 20.0, 2.0)), (40.0, boxed(4.0, 6.0, 0.5))]));
        let sphere = (0..6).map(|k| f64::from(k) * 0.3).map(|a| (10.0 * a.sin(), ellipse(20.0 * a.cos(), 20.0 * a.cos()))).collect();
        silent("a round nose with a small cap", &along(sphere));
        silent("a flat rim", &along(vec![(0.0, ellipse(6.0, 60.0)), (2.0, ellipse(4.0, 56.0)), (3.0, ellipse(1.0, 40.0))]));
        silent("a step", &along(vec![(0.0, ellipse(14.0, 20.0)), (20.0, ellipse(14.0, 20.0)), (20.0, ellipse(6.0, 8.0)), (40.0, ellipse(6.0, 8.0))]));
        silent("a loft that goes over sideways", &along(vec![(0.0, ProfileSpec::Vec2s(vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0]])), (1.0, ProfileSpec::Vec2s(vec![[30.0, 0.0], [35.0, 0.0], [35.0, 5.0], [30.0, 5.0]]))]));
        let roof = |h: f64| ProfileSpec::Vec2s(vec![[0.0, -10.0], [6.0, -10.0], [h, -6.0], [h, 6.0], [6.0, 10.0], [0.0, 10.0]]);
        silent("a cabin's roof that drops", &along(vec![(0.0, roof(7.0)), (2.0, roof(12.0))]));
        let mut morph = along(vec![(0.0, boxed(12.0, 20.0, 2.0)), (1.0, ellipse(6.0, 6.0))]);
        morph.common.match_ = Some(LoftCommonMatch::ArcLength);
        silent("a box that becomes round", &morph);
    }

    #[test]
    fn an_end_rounded_by_hand_is_not_told() {
        // An L drawn in along a quarter circle in eight steps, the last of them 0.03 ft long.
        let l: [Vec2; 6] = [[0.0, 0.0], [20.0, 0.0], [20.0, 4.0], [4.0, 4.0], [4.0, 16.0], [0.0, 16.0]];
        let ring = |k: usize| {
            let a = std::f64::consts::FRAC_PI_2 * k as f64 / 8.0;
            (1.5 * a.sin(), ProfileSpec::Vec2s(if k == 0 { l.to_vec() } else { offset_profile(&l, -1.5 * (1.0 - a.cos())).unwrap() }))
        };
        silent("an L", &along((0..=8).map(ring).collect()));
    }

    #[test]
    fn on_frames_and_along_a_path_and_nothing_for_what_is_refused() {
        let frame = |y: f64| Frame { origin: [0.0, y, 0.0], u: [0.0, 0.0, 1.0], v: [1.0, 0.0, 0.0] };
        let on = |off: ProfileSpec| SectionLoftSpec { common: LoftCommon::default(), form: LoftForm::Frames(vec![LoftFrame { frame: frame(0.0), profile: ellipse(14.0, 20.0) }, LoftFrame { frame: frame(3.0), profile: off }]) };
        assert_eq!(loft_jumps(&on(with_one_off(3, 36.0))).len(), 1);
        silent("on frames", &on(ellipse(12.0, 18.0)));
        let path = |off: ProfileSpec| SectionLoftSpec {
            common: LoftCommon::default(),
            form: LoftForm::Path(PathLoft { path: PathLoftPath::Vec3s(vec![[0.0; 3], [0.0, 20.0, 0.0], [1.0, 23.0, 0.0]]), profile: PathLoftProfile::PerPoint { per_point: vec![ellipse(14.0, 20.0), ellipse(14.0, 20.0), off] }, scale: None, up: None, max_mitre: None, blend: None }),
        };
        let told = loft_jumps(&path(with_one_off(3, 36.0)));
        // A little less than 36 ft, as the path bends there.
        assert!(told.len() == 1 && told[0].starts_with("Point 3 moves 35.") && told[0].contains("between sections 1 and 2"), "{told:?}");
        silent("along a path", &path(ellipse(12.0, 18.0)));
        // What the loft refuses.
        silent("one section", &along(vec![(0.0, ellipse(14.0, 20.0))]));
        silent("no points", &along(vec![(0.0, ProfileSpec::Vec2s(vec![])), (3.0, ProfileSpec::Vec2s(vec![]))]));
        silent("sections that go back", &along(vec![(0.0, ellipse(14.0, 20.0)), (3.0, with_one_off(3, 36.0)), (1.0, ellipse(14.0, 20.0))]));
        silent("no number", &along(vec![(0.0, ellipse(14.0, 20.0)), (f64::NAN, with_one_off(3, 36.0))]));
    }
}
