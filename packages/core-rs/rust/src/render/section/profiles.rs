// SPDX-License-Identifier: MIT
//! The profiles of a loft as a drawing, before it is made: every section over one another in the plane they are drawn in (u right, v up, feet), each in a color of its own, its points numbered as the
//! loft joins them, with a ruler and a key that gives each section's place.

use crate::build::hull::loft::{section_loft, LoftCommonMatch, LoftForm, PathLoft, PathLoftPath, PathLoftProfile, PathLoftScale, PathLoftScalePerPoint, SectionLoftSpec};
use crate::build::hull::profiles::{match_counts, profile_of, ProfileSpec};
use crate::build::shapes::{signed_area, MAX_LOFT_POINTS};
use crate::companion::Axis;
use crate::format::errors::SohError;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::to_fixed;
use crate::render::section::draw::{color, ink, KeyLine, Sheet, GROUND};
use crate::texture::font::{text_width, TEXT_HEIGHT};
use crate::vec3::{Vec2, Vec3};

pub struct ProfilesDrawn {
    pub png: Vec<u8>,
    /// A line for each section: "section 0, at 12.0: 16 points, 8.0 x 6.5 ft". Those alike are told as one: "sections 2 to 5".
    pub lines: Vec<String>,
}

/// Every section's points as the loft joins them, and what each is called and where it is.
struct Read {
    profiles: Vec<Vec<Vec2>>,
    /// "section", "path point" or "control point".
    called: &'static str,
    places: Vec<Place>,
    axes: [&'static str; 2],
    /// Whether the given sections differ in how many points they have, and the loft wasn't told to add them.
    uneven: bool,
}

#[derive(Clone, Copy)]
enum Place {
    At(f64),
    Point(Vec3),
}

impl Place {
    fn told(self) -> String {
        match self {
            Place::At(x) => to_fixed(x, 1),
            Place::Point(p) => format!("({})", p.map(|x| to_fixed(x, 1)).join(", ")),
        }
    }
}

/// What the loft says of a spec it refuses, in its own words.
fn refused_as_loft(spec: &SectionLoftSpec) -> Result<(), SohError> {
    section_loft(spec).map(drop)
}

/// The scale of the path point `i`, along u and v.
fn scale_of(p: &PathLoft, i: usize) -> Vec2 {
    let one = |s: &PathLoftScalePerPoint| match s {
        PathLoftScalePerPoint::Number(x) => [*x; 2],
        PathLoftScalePerPoint::Pair(q) => *q,
    };
    match &p.scale {
        None => [1.0; 2],
        Some(PathLoftScale::Number(x)) => [*x; 2],
        Some(PathLoftScale::Pair(q)) => *q,
        Some(PathLoftScale::PerPoint { per_point }) => per_point.get(i).map_or([1.0; 2], one),
    }
}

fn read(spec: &SectionLoftSpec) -> Result<Read, SohError> {
    let how = spec.common.match_.unwrap_or(LoftCommonMatch::Exact);
    let (specs, places, called, axes): (Vec<&ProfileSpec>, Vec<Place>, _, _) = match &spec.form {
        LoftForm::Axis { axis, sections } => {
            let axes = match axis {
                Axis::X => ["u (y)", "v (z)"],
                Axis::Y => ["u (z)", "v (x)"],
                Axis::Z => ["u (x)", "v (y)"],
            };
            (sections.iter().map(|s| &s.profile).collect(), sections.iter().map(|s| Place::At(s.at)).collect(), "section", axes)
        }
        LoftForm::Frames(l) => (l.iter().map(|s| &s.profile).collect(), l.iter().map(|s| Place::Point(s.frame.origin)).collect(), "section", ["u", "v"]),
        LoftForm::Path(p) => {
            let (points, called) = match &p.path {
                PathLoftPath::Vec3s(l) => (l, "path point"),
                PathLoftPath::ThroughPoints { through, .. } => (through, "control point"),
            };
            let specs: Vec<&ProfileSpec> = match &p.profile {
                PathLoftProfile::ProfileSpec(one) => points.iter().map(|_| one).collect(),
                PathLoftProfile::PerPoint { per_point } => per_point.iter().collect(),
            };
            let scales_off = matches!(&p.scale, Some(PathLoftScale::PerPoint { per_point }) if per_point.len() != points.len());
            if specs.len() != points.len() || scales_off {
                refused_as_loft(spec)?;
            }
            (specs, points.iter().map(|q| Place::Point(*q)).collect(), called, ["u", "v"])
        }
    };
    // A loft past its size is refused before its profiles are checked, which takes long for large ones.
    if specs.len() < 2 || specs.len() != places.len() || specs.len() as f64 > MAX_LOFT_POINTS / 3.0 {
        refused_as_loft(spec)?;
    }
    let what = |i: usize| match &spec.form {
        LoftForm::Path(p) if matches!(p.profile, PathLoftProfile::ProfileSpec(_)) => "sectionLoft".to_owned(),
        LoftForm::Path(_) => format!("sectionLoft ({called} {i})"),
        _ => format!("sectionLoft (section {i})"),
    };
    let mut profiles = Vec::with_capacity(specs.len());
    for (i, s) in specs.iter().enumerate() {
        profiles.push(profile_of(s, &what(i))?);
    }
    let ccw: Vec<bool> = specs.iter().map(|p| if let ProfileSpec::Vec2s(l) = p { signed_area(l) > 0.0 } else { true }).collect();
    if ccw.iter().any(|c| Some(c) != ccw.first()) {
        refused_as_loft(spec)?;
    }
    let most = profiles.iter().map(Vec::len).max().unwrap_or(0);
    if (profiles.len() * most) as f64 > MAX_LOFT_POINTS {
        refused_as_loft(spec)?;
    }
    let uneven = how == LoftCommonMatch::Exact && profiles.iter().any(|p| p.len() != most);
    let mut profiles = match_counts(&profiles)?;
    if let LoftForm::Path(p) = &spec.form {
        for (i, q) in profiles.iter_mut().enumerate() {
            let s = scale_of(p, i);
            q.iter_mut().for_each(|c| *c = [c[0] * s[0], c[1] * s[1]]);
        }
    }
    Ok(Read { profiles, called, places, axes, uneven })
}

/// The largest move of a point between two neighboring sections, seen in their plane: how far, the point, and the first of the two.
fn largest_move(profiles: &[Vec<Vec2>]) -> (f64, usize, usize) {
    let mut most = (0.0, 0, 0);
    for (i, pair) in profiles.windows(2).enumerate() {
        for (j, (a, b)) in pair[0].iter().zip(&pair[1]).enumerate() {
            let d = hypot2(b[0] - a[0], b[1] - a[1]);
            if d > most.0 {
                most = (d, j, i);
            }
        }
    }
    most
}

fn extent(p: &[Vec2]) -> [Vec2; 2] {
    p.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |[lo, hi], q| [[lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]])
}

/// The points that have their number: all of up to 40, else every fifth, the first among them.
fn numbered(n: usize) -> impl Iterator<Item = usize> {
    (0..n).step_by(if n > 40 { 5 } else { 1 })
}

/// Puts each shown point's number outward from its section's middle, further out where another number is in the way. The same number already there serves both.
fn number(sheet: &mut Sheet, points: &[Vec2], c: [u8; 3], taken: &mut Vec<([f64; 4], String)>) {
    let k = sheet.k;
    let [lo, hi] = extent(points);
    let middle = sheet.px(&[(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]);
    let side = f64::from(sheet.img.width);
    for j in numbered(points.len()) {
        let p = sheet.px(&points[j]);
        let out = [p[0] - middle[0], p[1] - middle[1]];
        let far = hypot2(out[0], out[1]);
        let way = if far > 1e-9 { [out[0] / far, out[1] / far] } else { [0.0, -1.0] };
        let text = j.to_string();
        let (w, h) = (text_width(&text, k), TEXT_HEIGHT * k);
        for step in 0..5 {
            let d = (8.0 + 9.0 * f64::from(step)) * k;
            let x = (p[0] + way[0] * d - w / 2.0).round().max(0.0).min(side - w);
            let y = (p[1] + way[1] * d - h / 2.0).round().max(0.0).min(side - h);
            let around = [x - k, y - k, x + w + k, y + h + k];
            let hit = taken.iter().find(|(b, _)| around[0] < b[2] && b[0] < around[2] && around[1] < b[3] && b[1] < around[3]);
            match hit {
                None => {
                    sheet.img.rect(x - k, y - k, w + 2.0 * k, h + 2.0 * k, &ink(GROUND));
                    sheet.img.text(&text, x, y, &ink(c), Some(k));
                    taken.push((around, text.clone()));
                    break;
                }
                Some((_, there)) if *there == text && step == 0 => break,
                Some(_) => {}
            }
        }
    }
}

/// Draws the profiles of `spec`. Its sections are read as the loft reads them (`profile_of`, `match_counts` with 'arc-length'), so a profile the loft refuses is refused in the same words. Where
/// more than 40 points stand in a section every fifth has its number, and the first always.
/// `size`: pixels a side, 256 to 2048.
pub fn draw_profiles(spec: &SectionLoftSpec, size: u32) -> Result<ProfilesDrawn, SohError> {
    let r = read(spec)?;
    // Runs of sections alike: first and last.
    let mut runs: Vec<(usize, usize)> = vec![];
    for i in 0..r.profiles.len() {
        match runs.last_mut() {
            Some((first, last)) if r.profiles[*first] == r.profiles[i] => *last = i,
            _ => runs.push((i, i)),
        }
    }
    let called = r.called;
    let mut lines = vec![];
    let mut key: Vec<KeyLine> = vec![];
    for (g, &(first, last)) in runs.iter().enumerate() {
        let name = if first == last { format!("{called} {first}, at {}", r.places[first].told()) } else { format!("{called}s {first} to {last}, at {} to {}", r.places[first].told(), r.places[last].told()) };
        let [lo, hi] = extent(&r.profiles[first]);
        lines.push(format!("{name}: {} points, {} x {} ft", r.profiles[first].len(), to_fixed(hi[0] - lo[0], 1), to_fixed(hi[1] - lo[1], 1)));
        key.push((name, Some(color(g))));
    }
    let (far, point, at) = largest_move(&r.profiles);
    let moved = if far < 0.005 {
        "No point moves between neighbors.".to_owned()
    } else {
        format!("Largest sideways move between neighbors: {} ft, point {point} from {called} {at} to {called} {}.", to_fixed(far, 1), at + 1)
    };
    key.push((moved.clone(), None));
    lines.push(moved);
    if r.uneven {
        lines.push("The sections differ in points: the loft needs match: 'arc-length'.".to_owned());
    }

    let all: Vec<Vec2> = r.profiles.iter().flatten().copied().collect();
    let mut sheet = Sheet::new(size, extent(&all), &key, r.axes)?;
    let k = sheet.k;
    for (g, &(first, _)) in runs.iter().enumerate() {
        let p = &r.profiles[first];
        for (j, a) in p.iter().enumerate() {
            sheet.line(a, &p[(j + 1) % p.len()], color(g), k);
            let [x, y] = sheet.px(a);
            // The first point is the larger one.
            let half = if j == 0 { 3.0 * k } else { 1.5 * k };
            sheet.img.rect(x - half, y - half, 2.0 * half, 2.0 * half, &ink(color(g)));
        }
    }
    let mut taken = vec![];
    for (g, &(first, _)) in runs.iter().enumerate() {
        number(&mut sheet, &r.profiles[first], color(g), &mut taken);
    }
    Ok(ProfilesDrawn { png: sheet.png()?, lines })
}
