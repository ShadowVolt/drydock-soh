// SPDX-License-Identifier: MIT
//! The profiles of a loft as a drawing, before it is made: every section over one another in the plane they are drawn in (u right, v up, feet), each in a color of its own, its points numbered as the
//! loft joins them, with a ruler and a key that gives each section's place.

use crate::build::hull::loft::{section_loft, LoftForm, PathLoft, PathLoftPath, PathLoftProfile, PathLoftScale, PathLoftScalePerPoint, SectionLoftSpec};
use crate::build::hull::loft_jumps::given_point;
use crate::build::hull::loft_round::rounded;
use crate::build::hull::profiles::{match_counts, profile_of, ProfileSpec};
use crate::companion::Axis;
use crate::format::errors::SohError;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::to_fixed;
use crate::render::part_colors::PART_COLORS;
use crate::render::raster::line_pixels;
use crate::render::section::draw::{color, ink, KeyLine, Sheet, GROUND, INK};
use crate::texture::font::{text_width, TEXT_HEIGHT};
use crate::vec3::{Vec2, Vec3};
use std::collections::BTreeMap;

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
            (specs, points.iter().map(|q| Place::Point(*q)).collect(), called, ["u", "v"])
        }
    };
    let profiles = specs.iter().map(|s| profile_of(s, "sectionLoft")).collect::<Result<Vec<_>, _>>()?;
    let mut profiles = match_counts(&profiles)?;
    if let LoftForm::Path(p) = &spec.form {
        for (i, q) in profiles.iter_mut().enumerate() {
            let s = scale_of(p, i);
            q.iter_mut().for_each(|c| *c = [c[0] * s[0], c[1] * s[1]]);
        }
    }
    Ok(Read { profiles, called, places, axes })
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

/// Puts each shown point's number outward from its section's middle, further out where another number is in the way. The same number already there serves both, and is then in the ruler's color, as it is no outline's alone.
fn number(sheet: &mut Sheet, points: &[Vec2], at: impl Fn(usize) -> usize, c: [u8; 3], taken: &mut Vec<([f64; 4], String)>) {
    let k = sheet.k;
    let [lo, hi] = extent(points);
    let middle = sheet.px(&[(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]);
    let side = f64::from(sheet.img.width);
    for j in numbered(points.len()) {
        let p = sheet.px(&points[at(j)]);
        let out = [p[0] - middle[0], p[1] - middle[1]];
        let far = hypot2(out[0], out[1]);
        let way = if far > 1e-9 { [out[0] / far, out[1] / far] } else { [0.0, -1.0] };
        let text = j.to_string();
        let (w, h) = (text_width(&text, k), TEXT_HEIGHT * k);
        for step in 0..12 {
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
                Some((b, there)) if *there == text && step == 0 => {
                    sheet.img.text(&text, b[0] + k, b[1] + k, &ink(INK), Some(k));
                    break;
                }
                Some(_) => {}
            }
        }
    }
}

/// Draws the profiles of `spec`. Its sections are read as the loft reads them (`profile_of`, `match_counts`), and what the loft refuses is refused in the same words, by lofting it. A point's
/// number is the one it has in the list that was given, as in what the loft tells of a jump (`given_point`). Where
/// more than 40 points stand in a section every fifth has its number, and the first always.
/// `size`: pixels a side, 256 to 2048.
pub fn draw_profiles(spec: &SectionLoftSpec, size: u32) -> Result<ProfilesDrawn, SohError> {
    section_loft(spec)?;
    let r = read(spec)?;
    // Sections alike are one outline, wherever they stand.
    let mut alike: Vec<Vec<usize>> = vec![];
    for (i, p) in r.profiles.iter().enumerate() {
        match alike.iter_mut().find(|l| r.profiles[l[0]] == *p) {
            Some(l) => l.push(i),
            None => alike.push(vec![i]),
        }
    }
    let called = r.called;
    let mut lines = vec![];
    let mut key: Vec<KeyLine> = vec![];
    for (g, l) in alike.iter().enumerate() {
        // Runs of neighbors, first and last.
        let runs: Vec<&[usize]> = l.chunk_by(|a, b| a + 1 == *b).collect();
        let said = |one: &dyn Fn(usize) -> String| listed(runs.iter().map(|q| if q.len() == 1 { one(q[0]) } else { format!("{} to {}", one(q[0]), one(q[q.len() - 1])) }).collect());
        let name = format!("{called}{} {}, at {}", if l.len() == 1 { "" } else { "s" }, said(&|i| i.to_string()), said(&|i| r.places[i].told()));
        let [lo, hi] = extent(&r.profiles[l[0]]);
        lines.push(format!("{name}: {} points, {} x {} ft", r.profiles[l[0]].len(), to_fixed(hi[0] - lo[0], 1), to_fixed(hi[1] - lo[1], 1)));
        key.push((name, Some(shade(g))));
    }
    let round = spec.common.round.unwrap_or_default();
    let ends: Vec<String> = [("start", round.start), ("end", round.end)].iter().filter_map(|(n, by)| by.map(|x| format!("the {n} by {} ft", to_fixed(x, if x < 1.0 { 2 } else { 1 })))).collect();
    // The caps that the rounding leaves.
    let mut caps = vec![];
    if !ends.is_empty() {
        lines.push(format!("Rounded: {}.", listed(ends.clone())));
        key.push((format!("thin: rounded, {}", listed(ends)), Some(INK)));
        let made = rounded(spec)?;
        let own = if matches!(made.form, LoftForm::Axis { .. } | LoftForm::Frames(_)) { read(&made)?.profiles } else { vec![] };
        caps.extend(own.first().filter(|_| round.start.is_some()).cloned());
        caps.extend(own.last().filter(|_| round.end.is_some()).cloned());
    }
    let (far, point, at) = largest_move(&r.profiles);
    let point = given_point(spec, at, point, r.profiles.get(at).map_or(0, Vec::len)).unwrap_or(point);
    if far < 0.005 {
        let none = "No point moves between neighbors.".to_owned();
        key.push((none.clone(), None));
        lines.push(none);
    } else {
        // Two in the key, so that each is written as large as the rest.
        let ft = to_fixed(far, 1);
        key.push((format!("largest move: {ft} ft,"), None));
        key.push((format!("point {point}, {called} {at} to {}", at + 1), None));
        lines.push(format!("Largest sideways move between neighbors: {ft} ft, point {point} from {called} {at} to {called} {}.", at + 1));
    }

    let all: Vec<Vec2> = r.profiles.iter().flatten().copied().collect();
    let mut sheet = Sheet::new(size, extent(&all), &key, r.axes)?;
    let k = sheet.k;
    for p in &caps {
        ring(p).for_each(|(a, b)| sheet.line(&a, &b, INK, 0.5 * k));
    }
    // The outlines on each pixel: where several lie on one another, each shows in turn.
    let (w, h) = (sheet.img.width as u32, sheet.img.height as u32);
    let mut on: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (g, l) in alike.iter().enumerate() {
        for (a, b) in ring(&r.profiles[l[0]]) {
            let [a, b] = [a, b].map(|q| sheet.px(&q)).map(|q| [q[0], q[1], 0.0]);
            line_pixels(w, h, &a, &b, k, |p, _| {
                let of = on.entry(p).or_default();
                if of.last() != Some(&g) {
                    of.push(g);
                }
            });
        }
    }
    for (p, of) in &on {
        let (x, y) = (p % w as usize, p / w as usize);
        // Along the line, whichever way it runs but one of the two slants.
        let turn = (2 * x + y) / (8 * k as usize);
        sheet.img.rect(x as f64, y as f64, 1.0, 1.0, &ink(shade(of[turn % of.len()])));
    }
    for (g, l) in alike.iter().enumerate().rev() {
        for (j, a) in r.profiles[l[0]].iter().enumerate() {
            let [x, y] = sheet.px(a);
            // The first point is the larger one; of several on one spot the later is larger, round the earlier.
            let half = if j == 0 { 3.0 * k } else { 1.5 * k } + k * alike[..g].iter().filter(|e| r.profiles[e[0]].iter().any(|q| near(&sheet.px(q), &[x, y]))).count().min(3) as f64;
            sheet.img.rect(x - half, y - half, 2.0 * half, 2.0 * half, &ink(shade(g)));
        }
    }
    let mut taken = vec![];
    for (g, l) in alike.iter().enumerate() {
        let n = r.profiles[l[0]].len();
        number(&mut sheet, &r.profiles[l[0]], |j| given_point(spec, l[0], j, n).unwrap_or(j), shade(g), &mut taken);
    }
    Ok(ProfilesDrawn { png: sheet.png()?, lines })
}

/// "a, b and c".
fn listed(mut l: Vec<String>) -> String {
    let last = l.pop().unwrap_or_default();
    if l.is_empty() { last } else { format!("{} and {last}", l.join(", ")) }
}

fn near(a: &Vec2, b: &Vec2) -> bool {
    hypot2(a[0] - b[0], a[1] - b[1]) < 2.0
}

fn ring(p: &[Vec2]) -> impl Iterator<Item = (Vec2, Vec2)> + '_ {
    (0..p.len()).map(|j| (p[j], p[(j + 1) % p.len()]))
}

/// The color of the outline `g`: the part colors, then those lighter, then those darker, 24 in all.
fn shade(g: usize) -> [u8; 3] {
    let to = |c: u8, end: f64| (f64::from(c) * 0.5 + end * 0.5) as u8;
    match g / PART_COLORS % 3 {
        0 => color(g),
        1 => color(g).map(|c| to(c, 255.0)),
        _ => color(g).map(|c| to(c, 60.0)),
    }
}
