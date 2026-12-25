// SPDX-License-Identifier: MIT
//! What an eye sees outside through the windows, and how wide (render/sight.ts).


use crate::companion::types::DesignState;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::WINDOW;
use crate::format::parts::PartId;
use crate::js::jsmath::{cos, hypot3, sin};
use crate::js::jsnum::{js_max, js_round};
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::render::lighting::Look;
use crate::render::scene::{build_scene, preview_state, Scene, SceneOptions, NOT_DRAWN};
use crate::vec3::{cross, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone, Default)]
pub struct SightOptions {
    /// The state doors and gear are in (default: as the Preview shows them).
    pub state: Option<DesignState>,
    /// Only these parts' see-through faces count as windows (default: every part's).
    pub parts: Option<Vec<PartId>>,
    /// Lines tried for each part (default 60).
    pub rays: Option<f64>,
}

#[derive(Clone)]
pub struct SightThrough {
    pub part: PartId,
    /// Whether it is a Window; a see-through Mesh or any other part otherwise.
    pub is_window: bool,
    /// Lines from the eye to points all over it.
    pub rays: f64,
    /// How many see out: they reach it and go on to outside the ship past nothing the eye is shown.
    pub clear: f64,
    /// How many are clear both ways: past no solid face, whichever way it faces, so from outside the eye can be seen too.
    pub both_ways: f64,
    /// The parts that stopped lines from being clear both ways, the one that stopped most first.
    pub blocked_by: Vec<PartId>,
    /// A point of it on a line clear both ways, or else on one that sees out.
    pub at: Option<Vec3>,
}

#[derive(Clone)]
pub struct SightReport {
    /// Whether any line sees out, and whether any is clear both ways.
    pub outside: bool,
    pub both_ways: bool,
    /// Every part with see-through faces, those with the most clear lines first.
    pub through: Vec<SightThrough>,
}

#[derive(Clone, Default)]
pub struct ViewConeOptions {
    /// Which way the eye looks (default forward, [0, 1, 0]), and which way is up to it (default [0, 0, 1]).
    pub aim: Option<Vec3>,
    pub up: Option<Vec3>,
    /// The state doors and gear are in (default: as the Preview shows them).
    pub state: Option<DesignState>,
}

#[derive(Clone)]
pub struct ViewCone {
    /// Whether the eye sees outside straight ahead.
    pub ahead: bool,
    /// How far off the aim the eye sees outside without a break, in whole degrees, 0 to 89 (right is the eye's own right).
    pub left: f64,
    pub right: f64,
    pub up: f64,
    pub down: f64,
    /// The farthest off the aim it sees outside at all each way, past any bars between, in whole degrees.
    pub farthest: ViewConeFarthest,
    /// How much of everything before the eye (the half of the sky about the aim) it sees outside through, 0 to 1.
    pub share: f64,
}

#[derive(Clone)]
pub struct ViewConeFarthest {
    pub left: f64,
    pub right: f64,
    pub up: f64,
    pub down: f64,
}

/// What an eye at `eye` sees out of: straight lines to points spread over every see-through face (a Window's, or any part's with opacity below SEE_THROUGH_MAX), and on past it to outside the ship.
pub fn window_sight(d: &Arc<Design>, eye: &Vec3, opts: &SightOptions) -> Result<SightReport, SohError> {
    if !eye.iter().all(|x| x.is_finite()) {
        return Err(SohError::new(format!("{WHAT}: the eye must be a point [x, y, z] of finite numbers")));
    }
    let n = opts.rays.unwrap_or(60.0);
    if n.fract() != 0.0 || !(1.0..=10_000.0).contains(&n) {
        return Err(SohError::new(format!("{WHAT}: rays must be a whole number from 1 to 10000")));
    }
    let Solids { scene, solid, clear } = solids_of(d, opts.state.as_ref())?;
    let mut through: Vec<SightThrough> = vec![];
    for (part, tris) in clear.iter() {
        let part = PartId(*part as u16);
        if opts.parts.as_ref().is_some_and(|only| !only.contains(&part)) {
            continue;
        }
        let (mut clear, mut both) = (0u32, 0u32);
        let (mut at, mut at_both): (Option<Vec3>, Option<Vec3>) = (None, None);
        let mut blockers: JsMap<i32, u32> = JsMap::new();
        let points = points_on(&scene.pos, tris, n as u32);
        for p in &points {
            let dir = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
            let mut first = f64::INFINITY;
            let mut who = -1;
            let mut front = false;
            for t in &solid {
                let h = hit(&scene.pos, *t, eye, &dir);
                front |= h > 0.0;
                if h != 0.0 && h.abs() < first {
                    first = h.abs();
                    who = scene.part[*t];
                }
            }
            if !front {
                clear += 1;
                at = at.or(Some(*p));
            }
            if first == f64::INFINITY {
                both += 1;
                at_both = at_both.or(Some(*p));
            } else {
                *blockers.get_or_set(who, || 0) += 1;
            }
        }
        let mut blocked: Vec<(i32, u32)> = blockers.into_entries().collect();
        blocked.sort_by_key(|x| std::cmp::Reverse(x.1));
        through.push(SightThrough {
            part,
            is_window: d.parts.held(part).is_some_and(|p| p.ty == WINDOW),
            rays: points.len() as f64,
            clear: f64::from(clear),
            both_ways: f64::from(both),
            blocked_by: blocked.into_iter().map(|x| PartId(x.0 as u16)).collect(),
            at: at_both.or(at),
        });
    }
    let share = |t: &SightThrough| t.clear / js_max(1.0, t.rays);
    through.sort_by(|a, b| share(b).total_cmp(&share(a)).then(a.part.cmp(&b.part)));
    Ok(SightReport { outside: through.iter().any(|t| t.clear > 0.0), both_ways: through.iter().any(|t| t.both_ways > 0.0), through })
}

/// How much of outside an eye sees: degrees left, right, up and down of where it looks, and the share of the half sky before it.
pub fn view_cone(d: &Arc<Design>, eye: &Vec3, opts: &ViewConeOptions) -> Result<ViewCone, SohError> {
    let point = |v: &Vec3, name: &str| if v.iter().all(|x| x.is_finite()) { Ok(*v) } else { Err(SohError::new(format!("{WHAT}: {name} must be [x, y, z], finite numbers"))) };
    let unit = |v: &Vec3, name: &str| {
        let l = hypot3(v[0], v[1], v[2]);
        if l > 1e-9 { Ok(v.map(|x| x / l)) } else { Err(SohError::new(format!("{WHAT}: {name} must have a length"))) }
    };
    let o = point(eye, "the eye")?;
    let a = unit(&point(&opts.aim.unwrap_or([0.0, 1.0, 0.0]), "aim")?, "aim")?;
    let z = unit(&point(&opts.up.unwrap_or([0.0, 0.0, 1.0]), "up")?, "up")?;
    let side = cross(&a, &z);
    if hypot3(side[0], side[1], side[2]) < 1e-6 {
        return Err(SohError::new(format!("{WHAT}: up must not be along the aim")));
    }
    let r = unit(&side, "up")?;
    let u = cross(&r, &a);
    let Solids { scene, solid, .. } = solids_of(d, opts.state.as_ref())?;
    let sees = |dir: &Vec3| !solid.iter().any(|t| hit(&scene.pos, *t, &o, dir) != 0.0);
    // `off` radians from the aim, toward `turn` radians round from the eye's right.
    let line = |off: f64, turn: f64| -> Vec3 {
        let (c, x, y) = (cos(off), sin(off) * cos(turn), sin(off) * sin(turn));
        [0, 1, 2].map(|k| a[k] * c + r[k] * x + u[k] * y)
    };
    let rad = PI / 180.0;
    let ahead = sees(&a);
    let reach = |turn: f64| {
        let mut n = 0.0;
        while ahead && n < 89.0 && sees(&line((n + 1.0) * rad, turn)) {
            n += 1.0;
        }
        n
    };
    let last = |turn: f64| {
        let mut n = 89.0;
        while n > 0.0 && !sees(&line(n * rad, turn)) {
            n -= 1.0;
        }
        n
    };
    let (right, up, left, down) = (0.0, PI / 2.0, PI, -PI / 2.0);
    // Rings of lines 3 degrees apart, each ring weighed by the sky it stands for.
    let (mut seen, mut sky) = (0.0, 0.0);
    for k in 0..30 {
        let off = (3.0 * f64::from(k) + 1.5) * rad;
        let n = js_max(6.0, js_round(120.0 * sin(off)));
        let m = (0..n as u32).filter(|i| sees(&line(off, ((f64::from(*i) + 0.5) / n) * 2.0 * PI))).count();
        seen += sin(off) * (m as f64 / n);
        sky += sin(off);
    }
    let farthest = ViewConeFarthest { left: last(left), right: last(right), up: last(up), down: last(down) };
    Ok(ViewCone { ahead, right: reach(right), up: reach(up), left: reach(left), down: reach(down), farthest, share: seen / sky })
}

const WHAT: &str = "can't look from there";
/// A face this solid or more can't be seen through. A choice: the game blends any opacity below 1 (OpenShoresMain@5972fc2
/// src/lib/math/auscface.cpp:2265-2276), but a face at 0.98, as some community floors are, hides what is behind it. The
/// community's glass runs from 0 to 0.6.
pub const SEE_THROUGH_MAX: f64 = 0.8;
const EPS: f64 = 1e-4;

/// The scene, its solid triangles, and its see-through ones by part.
struct Solids {
    scene: Arc<Scene>,
    solid: Vec<usize>,
    clear: JsMap<i32, Vec<usize>>,
}

fn solids_of(d: &Arc<Design>, s: Option<&DesignState>) -> Result<Solids, SohError> {
    let o = SceneOptions { look: Look::Preview, room_light: false, inside: true, aboard: true, theme: None, empire: None, doors: None, sketch_images: None, sketch_misses: None, icon_parts: None, models: false, screens: None };
    let scene = build_scene(d, s.unwrap_or_else(|| preview_state()), &o)?;
    let mut solid = vec![];
    let mut clear: JsMap<i32, Vec<usize>> = JsMap::new();
    for t in (0..scene.n as usize).filter(|t| f64::from(scene.layer[*t]) != NOT_DRAWN) {
        if f64::from(scene.opacity[t]) >= SEE_THROUGH_MAX {
            solid.push(t);
        } else {
            clear.get_or_set(scene.part[t], Vec::new).push(t);
        }
    }
    Ok(Solids { scene, solid, clear })
}

fn corners(pos: &[f64], t: usize) -> [Vec3; 3] {
    let p = &pos[t * 9..t * 9 + 9];
    [[p[0], p[1], p[2]], [p[3], p[4], p[5]], [p[6], p[7], p[8]]]
}

/// How far along the ray triangle `t` is met, negated when from behind; 0 when it isn't met ahead.
pub fn hit(pos: &[f64], t: usize, o: &Vec3, d: &Vec3) -> f64 {
    let [a, b, c] = corners(pos, t);
    let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let p = cross(d, &e2);
    let det = e1[0] * p[0] + e1[1] * p[1] + e1[2] * p[2];
    // Triangles are stored clockwise seen from their visible side, so a front met head on has a negative determinant.
    if det.abs() < 1e-14 {
        return 0.0;
    }
    let s = [o[0] - a[0], o[1] - a[1], o[2] - a[2]];
    let u = (s[0] * p[0] + s[1] * p[1] + s[2] * p[2]) / det;
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return 0.0;
    }
    let q = cross(&s, &e1);
    let v = (d[0] * q[0] + d[1] * q[1] + d[2] * q[2]) / det;
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return 0.0;
    }
    let k = (e2[0] * q[0] + e2[1] * q[1] + e2[2] * q[2]) / det;
    if k <= EPS {
        0.0
    } else if det < 0.0 {
        k
    } else {
        -k
    }
}

/// Points spread over triangles by area, the same ones each time: a low-discrepancy sequence.
pub fn points_on(pos: &[f64], tris: &[usize], n: u32) -> Vec<Vec3> {
    let area = |t: &usize| {
        let [a, b, c] = corners(pos, *t);
        let w = cross(&[b[0] - a[0], b[1] - a[1], b[2] - a[2]], &[c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        hypot3(w[0], w[1], w[2]) / 2.0
    };
    let areas: Vec<f64> = tris.iter().map(area).collect();
    let total = areas.iter().fold(0.0, |s, a| s + a);
    if total.is_nan() || total <= 0.0 {
        return vec![];
    }
    let mut k = 0;
    let mut sum = areas[0];
    let one = |i: u32| {
        let i = f64::from(i);
        let want = ((i + 0.5) / f64::from(n)) * total;
        while sum < want && k + 1 < tris.len() {
            k += 1;
            sum += areas[k];
        }
        let mut x = (0.5 + i * 0.7548776662466927) % 1.0;
        let mut y = (0.5 + i * 0.5698402909980532) % 1.0;
        if x + y > 1.0 {
            (x, y) = (1.0 - x, 1.0 - y);
        }
        // Off the triangle's very edge, where a frame or jamb stands.
        (x, y) = (0.02 + 0.94 * x, 0.02 + 0.94 * y);
        let [a, b, c] = corners(pos, tris[k]);
        [0, 1, 2].map(|j| a[j] + x * (b[j] - a[j]) + y * (c[j] - a[j]))
    };
    (0..n).map(one).collect()
}
