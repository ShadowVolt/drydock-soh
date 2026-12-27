// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs): checks and hints: building with the flat faces alone where the grown ones fail (make), the
//! refusals at corners, and every hint (a width, a segment count, an edge to leave out, fewer edges) found by building.
//! Nothing here is ported from the game. Units are feet.

// `!(a > b)` is as the original has it: true for a NaN.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::hull::bevel::common::{FarEnds, FlatCut};
use crate::build::hull::kernel::NO_GROUP;
use crate::build::hull::bevel::common::{BevelOptions, BevelOptionsResult, DEG, Plan};
use crate::build::hull::bevel::plan::prepare;
use crate::build::hull::bevel::select::bend_deg;
use crate::build::hull::bevel::sound::Skin;
use crate::build::hull::bevel::strips::{Built, build};
use crate::build::hull::fillet::place_in;
use crate::build::hull::frames::point_text as at;
use crate::build::hull::hints::{builds_hint, suggestion};
use crate::build::hull::kernel::{HullMesh, a_figure, edge_uses, snap_text};
use crate::build::hull::push_pull::metres;
use crate::build::hull::refusal::{Caught, Stop, Turned};
use crate::build::hull::surface_walk::key_of;
use crate::build::shapes::MIN_EDGE_FT;
use crate::checks::triangle_budget::{max_shape_triangles, triangles as triangles_text};
use crate::format::errors::SohError;
use crate::js::jsmath::pow;
use crate::js::jsnum::{js_max, js_min, parse_js_number, to_fixed, to_js_string, to_locale_en_us};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{Vec3, dot, length as len, mid, scale, sub};
use crate::wire::Value;
use std::cell::{Cell, OnceCell};
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The most a round strip's segment turns, by default..
const SEGMENT_TURN_DEG: f64 = 20.0;

/// Meters per foot, for lengths shown in messages..
const FT_TO_M: f64 = 0.3048;

/// How much further from a refusal's point than the nearest bevelled edge another may be and still be tried as the edge
/// to leave out (leave_hint): 2 cm, so both edges at a corner the point is on are.
///.
const LEAVE_NEAR_FT: f64 = 0.066;

/// The options as read: width, the segment count asked for (None for the default) and whether the profile is round.
pub type Asked = BevelOptionsResult;

/// Where bevel_with says what it used.
#[derive(Clone, Default)]
pub struct BevelWithInfo {
    pub segments: f64,
    /// The narrowest a strip gets, and where, if that is less than the width asked for.
    pub least: Option<(f64, Vec3)>,
}

#[derive(Clone)]
pub struct MostAddedResult {
    pub tris: f64,
    pub segments: f64,
}

/// A bevel built and counted, for bevel_as's budget hints.
#[derive(Clone)]
pub struct Made {
    pub faces: Arc<Mesh>,
    pub segments: f64,
    pub tris: u32,
    pub least: Option<(f64, Vec3)>,
}

/// A hint's words, and the value they name as data where it is one field's (a width, or a segment count).
#[derive(Clone)]
pub struct Said {
    pub text: String,
    pub suggest: Option<Value>,
}

/// An option of the bevel as a suggestion.
fn option_is(name: &str, value: f64) -> Value {
    suggestion("bevelEdges", &["opts", name], Value::Num(value))
}

/// The bevel's width as a suggestion: `ft` the figure the words show, in feet.
pub(crate) fn width_is(ft: f64) -> Value {
    option_is("width", ft)
}

/// The bevel's segment count as a suggestion.
fn segments_are(n: f64) -> Value {
    option_is("segments", n)
}

/// The segment count a plan is built with: 1 for a chamfer, else the one asked for or the default for its sharpest bend.
fn segments_for(plan: &Plan, o: &Asked) -> usize {
    if !o.round {
        return 1;
    }
    let max_bend = plan.edges.iter().fold(f64::NEG_INFINITY, |a, e| js_max(a, e.bend));
    o.segments.unwrap_or_else(|| js_max(1.0, (max_bend / DEG / SEGMENT_TURN_DEG - 1e-9).ceil())) as usize
}

/// Whether a stop is a refusal, rather than a fault of the code.
fn refused(e: &Stop) -> bool {
    match e {
        Stop::Refused(e) => e.kind == "SohError",
        Stop::Caught(_) => true,
    }
}

/// Whether a width, a thin piece or a fold stopped it.
fn of_the_width(e: &Stop) -> bool {
    matches!(e, Stop::Caught(c) if matches!(**c, Caught::TooWide { .. } | Caught::Thin(_) | Caught::Folded(_)))
}

/// How near a place triangles may go through each other as they did before the bevel, in widths.
pub(crate) const CROSSED_WIDTHS: f64 = 2.0;

/// strips.rs's build, refused where the result is folded (sound.rs). `skin` is the plan's mesh.
fn build_sound(plan: &Plan, skin: &Skin, width: f64, steps: usize, round: bool, what: &str, way: FlatCut) -> Result<Built, Stop> {
    let made = build(plan, width, steps, round, what, way)?;
    match skin.fold(&made.mesh, CROSSED_WIDTHS * width) {
        Some(p) => Err(Caught::Folded(p).into()),
        None => Ok(made),
    }
}

/// A refusal of make, with the plan it came from where there is one.
struct Failed {
    stop: Stop,
    plan: Option<Box<Plan>>,
}

/// Whether a flat face that couldn't be cut again without a thin triangle stopped it.
fn of_a_cut(e: &Stop) -> bool {
    matches!(e, Stop::Caught(c) if matches!(&**c, Caught::Thin(t) if t.cut))
}

/// Whether a trial build went through: a refusal is no, a fault of the code goes on.
fn went(r: Result<HullMesh, Failed>, fault: &mut Option<Stop>) -> bool {
    match r {
        Ok(_) => true,
        Err(e) => {
            if !refused(&e.stop) {
                fault.get_or_insert(e.stop);
            }
            false
        }
    }
}

/// How a refused plan's flat faces are cut back when a cut again stopped it, in turn.
const OTHER_WAYS: [FlatCut; 2] = [FlatCut::Outlines, FlatCut::ThinPatches];

/// The bevel of `list`: by whole faces, and where that is refused on a mesh that has faces of
/// several triangles, by its triangles alone, so nothing those can build is lost. The refusal given is the first.
///
/// All of that first without ends at corners of four faces or more, and only where it is refused and met one, with them, so
/// what builds without comes out the same. The refusal given is then the first where a width or a thin piece stopped it, as its
/// hint can be followed, else the second.
fn make(m: &Arc<HullMesh>, list: &[[u32; 2]], o: &Asked, what: &str, mut info: Option<&mut BevelWithInfo>) -> Result<HullMesh, Failed> {
    let skin = OnceCell::new();
    let mut with = |allow: bool| {
        let far = FarEnds { more: o.more, allow, met: Cell::new(false) };
        let made = match make_by(m, list, o, what, &skin, info.as_deref_mut(), true, &far) {
            Err(e) if refused(&e.stop) && m.tris.iter().any(|t| t.group != NO_GROUP) => make_by(m, list, o, what, &skin, info.as_deref_mut(), false, &far).map_err(|_| e),
            r => r,
        };
        (made, far.met.get())
    };
    match with(false) {
        (Err(e), true) if refused(&e.stop) => with(true).0.map_err(|e2| if refused(&e2.stop) && e.plan.is_some() { e } else { e2 }),
        (r, _) => r,
    }
}

/// make one way: first with the faces beside the edges grown over the nearly
/// flat triangles next to them (soften), and, where that is refused, with the flat faces alone, so nothing the flat
/// faces can build is lost to the growing. Where both are refused, the refusal given is the grown faces' if a width or
/// a thin piece stopped them (their hint reaches further), else the flat faces'. It carries the plan it came from, for
/// its hint. Before that, where a flat face that couldn't be cut again without a thin triangle stopped either, both are tried
/// again, in that order, the OTHER_WAYS, which let thin triangles through that are no fault by the face they lie in. What comes
/// out folded is refused as any other, so the next way is tried.
#[allow(clippy::too_many_arguments)]
fn make_by(m: &Arc<HullMesh>, list: &[[u32; 2]], o: &Asked, what: &str, skin: &OnceCell<Skin>, info: Option<&mut BevelWithInfo>, by_faces: bool, far: &FarEnds) -> Result<HullMesh, Failed> {
    let skin = || skin.get_or_init(|| Skin::of(m));
    let run = |soft: bool| -> Result<(Built, usize), Failed> {
        let plan = prepare(m, list, what, soft, by_faces, far).map_err(|stop| Failed { stop, plan: None })?;
        let steps = segments_for(&plan, o);
        match build_sound(&plan, skin(), o.width, steps, o.round, what, FlatCut::Faces) {
            Ok(out) => Ok((out, steps)),
            Err(stop) => Err(Failed { stop, plan: Some(Box::new(plan)) }),
        }
    };
    // A refused plan once more, with thin triangles.
    let again = |f: &Failed| -> Option<(Built, usize)> {
        let plan = f.plan.as_ref().filter(|_| of_a_cut(&f.stop))?;
        let steps = segments_for(plan, o);
        OTHER_WAYS.iter().find_map(|way| build_sound(plan, skin(), o.width, steps, o.round, what, *way).ok()).map(|out| (out, steps))
    };
    let (out, steps) = match run(true) {
        Ok(r) => r,
        Err(first) => {
            if !refused(&first.stop) {
                return Err(first);
            }
            let second = if first.plan.as_ref().is_some_and(|p| !p.softened) { None } else { Some(run(false)) };
            match second {
                Some(Ok(r)) => r,
                Some(Err(e)) if !refused(&e.stop) => return Err(e),
                None => match again(&first) {
                    Some(r) => r,
                    None => return Err(first),
                },
                Some(Err(e)) => match again(&first).or_else(|| again(&e)) {
                    Some(r) => r,
                    None if first.plan.is_some() && of_the_width(&first.stop) => return Err(first),
                    None => return Err(e),
                },
            }
        }
    };
    if let Some(info) = info {
        info.segments = steps as f64;
        info.least = out.least;
    }
    Ok(out.mesh)
}

/// What to change at a corner the bevel can't do at any width: the first of its edges (in the order given) without
/// which the rest builds with these options, found by building it; else to leave all of them out, where the rest then
/// builds (or nothing is left); else only that it doesn't.
pub fn corner_hint(m: &Arc<HullMesh>, list: &[[u32; 2]], o: &Asked, v: u32, what: &str) -> Result<String, Stop> {
    let mut fault = None;
    // Each edge at the corner left out in turn, then all of them (builds_hint: the first that builds).
    let mut tries: Vec<Option<usize>> = (0..list.len()).filter(|i| list[*i].contains(&v)).map(Some).collect();
    tries.push(None);
    let mut most = tries.len();
    let found = builds_hint(
        &tries,
        &mut |t| {
            let rest: Vec<[u32; 2]> = list.iter().enumerate().filter(|(i, x)| t.map_or(!x.contains(&v), |left| left != *i)).map(|(_, x)| *x).collect();
            if rest.is_empty() {
                return t.is_none();
            }
            fault.is_none() && went(make(m, &rest, o, what, None), &mut fault)
        },
        &mut most,
    );
    if let Some(e) = fault {
        return Err(e);
    }
    Ok(match found {
        Some(Some(i)) => format!("leave out the edge at {}", at(&mid_of(m, list[i]))),
        Some(None) => "leave those edges out of this bevel".into(),
        None => "this bevel doesn't build without those edges either".into(),
    })
}

/// The middle of an edge.
fn mid_of(m: &HullMesh, [a, b]: [u32; 2]) -> Vec3 {
    mid(&m.pos[a as usize], &m.pos[b as usize])
}

/// What to say where no width fits at `p`: to leave out the bevelled edge there, named by its middle, where the rest
/// then builds with these options (found by building it; each edge within LEAVE_NEAR_FT of the nearest to `p` is
/// tried, in the order given); else only that it doesn't. Leaving one edge of a closed rim out gives the bevel two
/// lone ends, which some corners can't take, so the advice is checked before it is given.
fn leave_hint(m: &Arc<HullMesh>, list: &[[u32; 2]], o: &Asked, p: &Vec3, what: &str) -> Result<String, Stop> {
    let far: Vec<f64> = list
        .iter()
        .map(|[a, b]| {
            let a = &m.pos[*a as usize];
            let ab = sub(&m.pos[*b as usize], a);
            let t = js_max(0.0, js_min(1.0, dot(&sub(p, a), &ab) / dot(&ab, &ab)));
            len(&sub(&sub(p, a), &scale(&ab, t)))
        })
        .collect();
    let nearest = far.iter().fold(f64::INFINITY, |a, b| js_min(a, *b));
    // Each near edge left out in turn (builds_hint: the first that builds).
    let tries: Vec<usize> = (0..list.len()).filter(|i| far[*i] <= nearest + LEAVE_NEAR_FT).collect();
    let mut fault = None;
    let mut most = tries.len();
    let found = builds_hint(
        &tries,
        &mut |left| {
            let rest: Vec<[u32; 2]> = list.iter().enumerate().filter(|(i, _)| i != left).map(|(_, x)| *x).collect();
            rest.is_empty() || (fault.is_none() && went(make(m, &rest, o, what, None), &mut fault))
        },
        &mut most,
    );
    if let Some(e) = fault {
        return Err(e);
    }
    Ok(match found {
        Some(i) => format!("found no width that fits there, so leave out the edge at {}", at(&mid_of(m, list[i]))),
        None => "found no width that fits there, and this bevel doesn't build without the edge there either".into(),
    })
}

/// The bevel where it builds, as bevel_with makes it, and None where it is refused: nothing is spent on what to change.
pub(crate) fn bevel_if_it_fits(m: &Arc<HullMesh>, edges: &[[u32; 2]], o: &Asked, what: &str, info: &mut BevelWithInfo) -> Result<Option<HullMesh>, Stop> {
    match make(m, edges, o, what, Some(info)) {
        Ok(out) => Ok(Some(out)),
        Err(e) if refused(&e.stop) => Ok(None),
        Err(e) => Err(e.stop),
    }
}

/// Where a bevel was refused, as near as the refusal tells, and whether its width or a thin piece stopped it.
pub(crate) struct Stopped {
    pub at: Option<Vec3>,
    pub width: bool,
}

/// The bevel where it builds, or the place that stopped it.
pub(crate) fn bevel_or_where(m: &Arc<HullMesh>, edges: &[[u32; 2]], o: &Asked, what: &str, info: &mut BevelWithInfo) -> Result<Result<HullMesh, Stopped>, Stop> {
    let Failed { stop, plan } = match make(m, edges, o, what, Some(info)) {
        Ok(out) => return Ok(Ok(out)),
        Err(e) if refused(&e.stop) => e,
        Err(e) => return Err(e.stop),
    };
    let width = plan.is_some() && of_the_width(&stop);
    let at = match &stop {
        Stop::Refused(e) => place_in(&e.message),
        Stop::Caught(c) => match &**c {
            Caught::TooWide { p: Some(p), .. } | Caught::Folded(p) => Some(*p),
            Caught::TooWide { edge, .. } => plan.map(|x| mid_of(m, [x.edges[*edge as usize].a, x.edges[*edge as usize].b])),
            Caught::Thin(t) => Some(t.p),
            Caught::Corner { v, .. } => Some(m.pos[*v as usize]),
            _ => None,
        },
    };
    Ok(Err(Stopped { at, width }))
}

/// A bevel made where the one asked for doesn't fit: its width, and its segments where they are fewer.
pub(crate) struct Eased {
    pub mesh: HullMesh,
    pub width: f64,
    pub segments: Option<f64>,
    pub info: BevelWithInfo,
}

/// For edges refused for their width: where pieces would be too thin, a round in as many fewer segments as it takes, down to two;
/// else the widest that builds, down to `least` feet.
pub(crate) fn eased(m: &Arc<HullMesh>, edges: &[[u32; 2]], o: &Asked, what: &str, least: f64) -> Option<Eased> {
    let Err(Failed { stop, plan: Some(plan) }) = make(m, edges, o, what, None) else { return None };
    if !of_the_width(&stop) {
        return None;
    }
    let thin = matches!(&stop, Stop::Caught(c) if matches!(**c, Caught::Thin(_)));
    let segments = segments_for(&plan, o);
    let mut tries = Tries { plan: &plan, skin: Skin::of(m), round: o.round, what, fault: None };
    let fewer = if thin && o.round { (2..segments).rev().find(|n| tries.ok(o.width, *n)) } else { None };
    let width = match fewer {
        Some(_) => o.width,
        None => {
            let first = if thin { Outcome::Thin } else { Outcome::Wide };
            let found = bracket_below(o.width, &mut |w| if w < least { Outcome::Wide } else { tries.attempt(w, segments) }, first)?;
            widest_below(found, &mut |w| w >= least && tries.ok(w, segments))?.ft
        }
    };
    let mut info = BevelWithInfo::default();
    let of = Asked { width, segments: if o.round { Some(fewer.unwrap_or(segments) as f64) } else { o.segments }, ..o.clone() };
    let mesh = make(m, edges, &of, what, Some(&mut info)).ok()?;
    Some(Eased { mesh, width, segments: fewer.map(|n| n as f64), info })
}

/// The most triangles a part has for `widest_even` to be looked for.
pub(crate) const EVEN_UP_TO: usize = 2000;

/// For edges refused for their width, the widest that builds with flat faces beside them, in feet; None where there is none, and on
/// a part so large that it would take long to find.
pub(crate) fn widest_even(m: &Arc<HullMesh>, edges: &[[u32; 2]], o: &Asked, what: &str) -> Option<f64> {
    if m.tris.len() > EVEN_UP_TO {
        return None;
    }
    let Err(Failed { stop, plan: Some(plan) }) = make(m, edges, o, what, None) else { return None };
    if !of_the_width(&stop) {
        return None;
    }
    let segments = segments_for(&plan, o);
    let mut tries = Tries { plan: &plan, skin: Skin::of(m), round: o.round, what, fault: None };
    let found = bracket_below(o.width, &mut |w| tries.attempt(w, segments), Outcome::Wide)?;
    widest_below(found, &mut |w| tries.ok(w, segments)).map(|x| x.ft)
}

/// bevel_mesh with its options read: a refusal for the width or segment count gets its hint here.
pub fn bevel_with(m: &Arc<HullMesh>, edges: &[[u32; 2]], o: &Asked, what: &str, info: Option<&mut BevelWithInfo>) -> Result<HullMesh, Stop> {
    let Failed { stop, plan } = match make(m, edges, o, what, info) {
        Ok(out) => return Ok(out),
        Err(e) => e,
    };
    let Some(plan) = plan else { return Err(stop) };
    let Stop::Caught(caught) = stop else { return Err(stop) };
    let segments = segments_for(&plan, o);
    let wide = a_figure(&metres(o.width, None));
    let kind = if o.round { format!("round in {}", plural(segments)) } else { "chamfer".into() };
    let (head, p, thin) = match *caught {
        Caught::TooWide { p: Some(p), hole: Some(hole), .. } => {
            let rim = if hole { "the edge of the hole" } else { "the outer edge of the face" };
            (format!("{what}: {wide} bevel would run into {rim} at {}", at(&p)), p, false)
        }
        Caught::TooWide { edge, p, .. } => {
            let ed = &plan.edges[edge as usize];
            let p = p.unwrap_or_else(|| mid_of(m, [ed.a, ed.b]));
            (format!("{what}: {wide} bevel is wider than the face next to the edge at {}", at(&p)), p, false)
        }
        Caught::Folded(p) => (format!("{what}: {wide} {kind} would fold the surface over at {}", at(&p)), p, false),
        Caught::Thin(t) => {
            // A triangle turned over is named as that; nothing there need be under 3 mm.
            let why = match t.turned {
                Some(Turned::Strip) => "would turn part of a strip over at".to_string(),
                Some(Turned::Patch | Turned::Under) => "would turn part of the patch at a corner over at".to_string(),
                None => format!("leaves pieces under {} across at", snap_text()),
            };
            (format!("{what}: {wide} {kind} {why} {}", at(&t.p)), t.p, true)
        }
        c => return Err(c.into()),
    };
    Err(match hint(&plan, o.width, segments, o.round, thin, what)? {
        Some(said) => SohError { suggest: said.suggest, ..SohError::new(format!("{head}; {}", said.text)) },
        None => SohError::new(format!("{head}; {}", leave_hint(m, edges, o, &p, what)?)),
    }
    .into())
}

fn plural(s: usize) -> String {
    format!("{s} segment{}", if s == 1 { "" } else { "s" })
}

/// How a build at one width and segment count went: built, refused as too wide (or another refusal), or as too thin.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Ok,
    Wide,
    Thin,
}

/// The tries of one hint: a plan at some width and segment count. A fault of the code is kept for the hint to give on.
struct Tries<'a> {
    plan: &'a Plan,
    skin: Skin,
    round: bool,
    what: &'a str,
    fault: Option<Stop>,
}

impl Tries<'_> {
    fn attempt(&mut self, width: f64, segments: usize) -> Outcome {
        if self.fault.is_some() {
            return Outcome::Wide;
        }
        match build_sound(self.plan, &self.skin, width, segments, self.round, self.what, FlatCut::Faces) {
            Ok(_) => Outcome::Ok,
            Err(e) if of_a_cut(&e) && OTHER_WAYS.iter().any(|way| build_sound(self.plan, &self.skin, width, segments, self.round, self.what, *way).is_ok()) => Outcome::Ok,
            Err(Stop::Caught(c)) if matches!(*c, Caught::Thin(_)) => Outcome::Thin,
            Err(e) => {
                if !refused(&e) {
                    self.fault = Some(e);
                }
                Outcome::Wide
            }
        }
    }

    /// Whether the bevel builds at this width and segment count.
    fn ok(&mut self, width: f64, segments: usize) -> bool {
        width > 0.0 && self.attempt(width, segments) == Outcome::Ok
    }
}

/// A length as metres() shows it, with the feet it stands for.
#[derive(Clone)]
struct Shown {
    text: String,
    ft: f64,
}

/// A length as metres() shows it, rounded down (or up) to the figure shown, with the feet it stands for.
fn shown_length(ft: f64, up: bool) -> Shown {
    let m = ft * FT_TO_M;
    let r = |x: f64, step: f64| parse_js_number(&to_fixed((if up { (x / step - 1e-9).ceil() } else { (x / step + 1e-9).floor() }) * step, 6));
    if m >= 1.0 {
        let x = r(m, 0.01);
        return Shown { text: format!("{} m", to_js_string(x)), ft: x / FT_TO_M };
    }
    if m >= 0.01 {
        let cm = r(m * 100.0, if m >= 0.1 { 1.0 } else { 0.1 });
        return Shown { text: format!("{} cm", to_js_string(cm)), ft: cm / 100.0 / FT_TO_M };
    }
    let mm = r(m * 1000.0, 0.1);
    Shown { text: format!("{} mm", to_js_string(mm)), ft: mm / 1000.0 / FT_TO_M }
}

/// The step between two lengths as shown_length shows them, near `ft`.
fn shown_step(ft: f64) -> f64 {
    let m = ft * FT_TO_M;
    let step = if m >= 0.1 {
        0.01
    } else if m >= 0.01 {
        0.001
    } else {
        0.0001
    };
    step / FT_TO_M
}

/// How many figures, as shown, a width found is tried at: as found, then four steps on (down, or up with `up`).
///.
const SHOWN_TRIES: usize = 5;

/// `ft` as shown_length shows it (rounded up with `up`), then each next figure a step further that way, SHOWN_TRIES in all.
fn shown_from(ft: f64, up: bool) -> Vec<Shown> {
    let mut out = vec![shown_length(ft, up)];
    while out.len() < SHOWN_TRIES {
        let last = out[out.len() - 1].ft;
        out.push(shown_length(if up { last + shown_step(last) } else { last - shown_step(last) }, up));
    }
    out
}

/// The most segments, from 1 up to under `segments`, that `find` finds something for, and what: `one` is what it found
/// for 1. Fewer segments are never thinner, so the count is found by halving the range.
fn most_segments<T>(one: T, segments: usize, find: &mut dyn FnMut(usize) -> Option<T>) -> (usize, T) {
    let (mut lo, mut hi, mut best) = (1, segments, one);
    while hi - lo > 1 {
        let mid = (lo + hi) >> 1;
        match find(mid) {
            Some(b) => (lo, best) = (mid, b),
            None => hi = mid,
        }
    }
    (lo, best)
}

/// What to change, each found by trying it and checked to build as shown: for a piece too thin (`thin`) on a round,
/// fewer segments at this width first; then the widest width below this one that builds (widest_below; named as a
/// narrower width that fits after a thin piece, as wider ones aren't tried), with this many segments or, on a round,
/// the most fewer that fit at some width; then, for a piece too thin, the narrowest width above this one that builds
/// (rounded up as shown; narrowest_above), with this many segments or, on a round, the most fewer that build at some
/// wider width. Else None (bevel_with then says whether leaving the edge out builds: leave_hint). Each search stops
/// once it is finer than the figure shown, and a try that is refused stops there, most at the strips, which
/// are made first. Worst case about 650 tries at 32 segments and 390 at the default 5 (bracket_below at most 78 each).
/// A hint that changes one field (fewer segments at this width, or a width at this many segments) carries that value as
/// data; one that changes both carries none.
fn hint(plan: &Plan, width: f64, segments: usize, round: bool, thin: bool, what: &str) -> Result<Option<Said>, Stop> {
    let mut tries = Tries { plan, skin: Skin::of(&plan.m), round, what, fault: None };
    let said = find_hint(&mut tries, width, segments, round, thin);
    match tries.fault {
        Some(e) => Err(e),
        None => Ok(said),
    }
}

fn find_hint(tries: &mut Tries<'_>, width: f64, segments: usize, round: bool, thin: bool) -> Option<Said> {
    let asked = if thin { Outcome::Thin } else { Outcome::Wide };
    if thin && round {
        // segments - 1 down to 1 (builds_hint: the first that fits).
        let fewer: Vec<usize> = (1..segments).rev().collect();
        let mut most = fewer.len();
        if let Some(n) = builds_hint(&fewer, &mut |x| tries.ok(width, *x), &mut most) {
            return Some(Said { text: format!("{} {}", plural(n), if n == 1 { "fits" } else { "fit" }), suggest: Some(segments_are(n as f64)) });
        }
    }
    let below = |tries: &mut Tries<'_>, s: usize| bracket_below(width, &mut |w| tries.attempt(w, s), asked);
    let mut s = segments;
    let mut found = below(tries, s);
    if found.is_none() && round && segments > 1 {
        if let Some(one) = below(tries, 1) {
            let (most, b) = most_segments(one, segments, &mut |n| below(tries, n));
            s = most;
            found = Some(b);
        }
    }
    if let Some(found) = found {
        let fewer = if s == segments { String::new() } else { format!(", in {}", plural(s)) };
        // Only narrower widths were tried. Past a too-wide refusal no wider one builds, so this is the widest; past a
        // too-thin one a wider width may build (once the cut passes the corner that left the thin piece), so it is only
        // a narrower one that does.
        if let Some(w) = widest_below(found, &mut |x| tries.ok(x, s)) {
            let head = if thin { "a narrower bevel fits:" } else { "the widest that fits is" };
            return Some(Said { text: format!("{head} {}{fewer}", w.text), suggest: (s == segments).then(|| width_is(w.ft)) });
        }
    }
    if thin {
        let mut above = |n: usize| narrowest_above(width, &mut |w| tries.attempt(w, n));
        if let Some(up) = above(segments) {
            return Some(Said { text: format!("the narrowest that fits is {}", up.text), suggest: Some(width_is(up.ft)) });
        }
        // A round with fewer segments: the most that build at some wider width, at the narrowest width that does.
        if round && segments > 1 {
            if let Some(one) = above(1) {
                let (n, best) = most_segments(one, segments, &mut above);
                return Some(Said { text: format!("the narrowest that fits is {}, in {}", best.text, plural(n)), suggest: None });
            }
        }
    }
    None
}

/// How much wider each step of narrowest_above's scan is: 10 %, so a range of widths that builds, 10 % wide or more, is
/// not stepped over.
///.
const UP_STEP: f64 = 1.1;

/// The most steps it takes: up to about 16,000 times the width asked for, as far as the old scan by half again reached.
///.
const UP_STEPS: usize = 102;

/// The narrowest width above `width` that builds, rounded up as shown and checked to build; None if none is found.
/// Widths are tried 10 % apart (UP_STEP) until one builds or one is too wide (wider ones are too); where a too-wide one
/// follows a too-thin one, the widths between are halved for one that builds, as a fine round may build only in a band
/// between the width where its strip stops being too thin and the one where the cut passes a face's far end. The width
/// found is then halved down to the figure shown.
fn narrowest_above(width: f64, test: &mut dyn FnMut(f64) -> Outcome) -> Option<Shown> {
    let mut hi = 0.0;
    let mut below = width;
    for k in 1..=UP_STEPS {
        let x = width * pow(UP_STEP, k as f64);
        match test(x) {
            Outcome::Ok => {
                hi = x;
                break;
            }
            Outcome::Thin => below = x,
            Outcome::Wide => {
                let mut top = x;
                for _ in 0..16 {
                    if !(top - below > MIN_EDGE_FT) {
                        break;
                    }
                    let y = (below + top) / 2.0;
                    match test(y) {
                        Outcome::Ok => {
                            hi = y;
                            break;
                        }
                        Outcome::Thin => below = y,
                        Outcome::Wide => top = y,
                    }
                }
                break;
            }
        }
    }
    if hi == 0.0 {
        return None;
    }
    let mut ok = |w: f64| w > 0.0 && test(w) == Outcome::Ok;
    for _ in 0..60 {
        if !(hi - below > shown_step(below) / 4.0) {
            break;
        }
        let x = (below + hi) / 2.0;
        if ok(x) {
            hi = x;
        } else {
            below = x;
        }
    }
    builds_hint(&shown_from(hi, true), &mut |x| ok(x.ft), &mut { SHOWN_TRIES })
}

/// bracket_below's place on its way down.
struct Down<'a> {
    test: &'a mut dyn FnMut(f64) -> Outcome,
    looks: usize,
    hi: f64,
    /// How the width above was refused, starting with the width asked for.
    last: Outcome,
}

impl Down<'_> {
    fn between(&mut self, mut lo: f64, mut hi: f64) -> Option<[f64; 2]> {
        self.looks += 1;
        if self.looks > 3 {
            return None;
        }
        for _ in 0..16 {
            if !(hi - lo > MIN_EDGE_FT) {
                break;
            }
            let x = (lo + hi) / 2.0;
            match (self.test)(x) {
                Outcome::Ok => return Some([x, hi]),
                Outcome::Thin => lo = x,
                Outcome::Wide => hi = x,
            }
        }
        None
    }

    fn step(&mut self, x: f64) -> Option<[f64; 2]> {
        let r = (self.test)(x);
        if r == Outcome::Ok {
            return Some([x, self.hi]);
        }
        let b = if r == Outcome::Thin && self.last == Outcome::Wide { self.between(x, self.hi) } else { None };
        self.hi = x;
        self.last = r;
        b
    }
}

/// A width below `width` that builds and the next tried above it that doesn't, or None when none does: sixteen even
/// steps down, then halving on below a sixteenth down to the shortest edge kept (MIN_EDGE_FT), so a width far too wide
/// for a fine polygon's edge still finds the few millimeters that fit. Where a step is refused as too thin after the one
/// above it was refused as too wide, the widths between are halved for one that builds (a fine polygon's edge fits only
/// between the sliver line and its next corner, a narrower range than one halving steps over); at most three such ranges
/// are looked into, 16 tries each, as a face left too thin by a width near its far side looks the same.
fn bracket_below(width: f64, test: &mut dyn FnMut(f64) -> Outcome, asked: Outcome) -> Option<[f64; 2]> {
    let mut down = Down { test, looks: 0, hi: width, last: asked };
    for j in (1..=15).rev() {
        if let Some(b) = down.step((width * f64::from(j)) / 16.0) {
            return Some(b);
        }
    }
    let mut x = width / 32.0;
    while x >= MIN_EDGE_FT {
        if let Some(b) = down.step(x) {
            return Some(b);
        }
        x /= 2.0;
    }
    None
}

/// The widest width in [lo, hi) that builds, halving until finer than the figure shown, then rounded down as shown and
/// checked to build; None if none shown does.
fn widest_below([mut lo, mut hi]: [f64; 2], ok: &mut dyn FnMut(f64) -> bool) -> Option<Shown> {
    for _ in 0..60 {
        if !(hi - lo > shown_step(lo) / 4.0) {
            break;
        }
        let x = (lo + hi) / 2.0;
        if ok(x) {
            lo = x;
        } else {
            hi = x;
        }
    }
    builds_hint(&shown_from(lo, false), &mut |x| x.ft > 0.0 && ok(x.ft), &mut { SHOWN_TRIES })
}

/// The most triangles a bevel of `edges` in `m` could add, counted before anything is built, to keep a call from
/// building far past what a design can hold (bevel_as); what the bevel makes is counted exactly once it is built: for
/// each edge its strip, 2 × segments, and a few for the faces beside it, cut back and made again; at each corner where
/// three bevelled edges meet, the corner patch (segments² for a round, 1 for a chamfer); at each where two meet, a notch
/// or fan patch (2 × segments + 2). Its segment count is the one asked for, or the default for the sharpest bend (each
/// segment turning at most 20 degrees), plus one, as the bevel measures the bend on whole flat faces.
pub fn most_added(m: &HullMesh, edges: &[[u32; 2]], o: &Asked) -> MostAddedResult {
    let uses = edge_uses(m);
    let mut once: JsMap<(u32, u32), [u32; 2]> = JsMap::new();
    for e in edges {
        once.set(key_of(e[0], e[1]), *e);
    }
    let mut sharpest = 0.0;
    let mut at_corner: HashMap<u32, u32> = HashMap::new();
    for (key, e) in once.iter() {
        if let Some([t1, t2]) = uses.get(key).map(|l| &l[..]) {
            if let Some(bend) = bend_deg(m, *t1, *t2) {
                sharpest = js_max(sharpest, bend);
            }
        }
        for v in e {
            *at_corner.entry(*v).or_default() += 1;
        }
    }
    let s = if o.round { o.segments.unwrap_or_else(|| js_max(1.0, (sharpest / SEGMENT_TURN_DEG - 1e-9).ceil()) + 1.0) } else { 1.0 };
    let mut n = (2.0 * s + 6.0) * once.len() as f64;
    // Whole numbers, so the order they are added in changes nothing.
    for k in at_corner.values() {
        n += match k {
            0 | 1 => 0.0,
            2 => 2.0 * s + 2.0,
            _ if o.round => s * s,
            _ => 1.0,
        };
    }
    MostAddedResult { tris: n, segments: s }
}

/// A count as a message writes it.
fn count(x: f64) -> String {
    to_locale_en_us(x, 0, 3)
}

/// `make`'s triangles for the count tried, kept in `fits`, if they fit beside `others`; no where it is refused.
fn fit(made: Result<u32, Stop>, k: usize, others: f64, fits: &mut HashMap<usize, u32>) -> Result<bool, Stop> {
    match made {
        Ok(t) if others + f64::from(t) > max_shape_triangles() => Ok(false),
        Ok(t) => {
            fits.insert(k, t);
            Ok(true)
        }
        // The bevel's own TooWide and Thin don't get out of bevel_with; a corner's refusal is one like any other.
        Err(e) if refused(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// For a bevel of more than one named edge past the budget: a number of entries, taken from the start of `list` (the edges
/// as the user named them, in their order, a repeat counted where it stands), whose bevel with `opts` builds and fits
/// beside the rest of the design, each count tried by building.
/// `unbuilt` (the whole bevel was too large to build): the most whose count at most (most_added) fits the room, tried
/// first, as their bevel can't add more, then halving below it; otherwise halving between all of them and none. Worded
/// as a hint naming that count and what they add, or None where the edges were picked by angle (they have no order a user
/// can name, so there is no first N to follow), where there is one edge, or no smaller set was found that fits.
pub fn fewer_edges(m: &HullMesh, list: &[[u32; 2]], named: bool, o: &Asked, opts: &BevelOptions, made: &mut dyn FnMut(&BevelOptions, &[[u32; 2]]) -> Result<Made, Stop>, now: f64, others: f64, unbuilt: bool) -> Result<Option<String>, Stop> {
    if !named || list.len() < 2 {
        return Ok(None);
    }
    let room = max_shape_triangles() - others - now;
    let mut top = list.len();
    if unbuilt {
        let (mut lo, mut hi) = (0, top);
        while hi - lo > 1 {
            let k = (lo + hi) >> 1;
            if most_added(m, &list[..k], o).tris <= room {
                lo = k;
            } else {
                hi = k;
            }
        }
        top = lo + 1;
    }
    let mut fits = HashMap::new();
    let mut try_first = |k: usize| fit(made(opts, &list[..k]).map(|r| r.tris), k, others, &mut fits);
    let (mut lo, mut hi) = (0, top);
    if unbuilt && top > 1 && try_first(top - 1)? {
        lo = top - 1;
    }
    while hi - lo > 1 {
        let k = (lo + hi) >> 1;
        if try_first(k)? {
            lo = k;
        } else {
            hi = k;
        }
    }
    let Some(t) = fits.get(&lo) else { return Ok(None) };
    let first = if lo == 1 { "edge".to_string() } else { format!("{} edges", count(lo as f64)) };
    Ok(Some(format!("bevel only the first {first} of the {} named (adding {})", count(list.len() as f64), count(f64::from(*t) - now))))
}

/// What to change for a bevel that leaves too many triangles (bevel_as): what it adds and the room there is, then a
/// segment count under the round's own whose bevel fits (by building, halving the range; the count found is built, though
/// where a narrower count is refused for its shape a larger one may also fit), the triangles to take off the rest of the
/// design where it has that many, and fewer edges where `fewer` finds a smaller set that fits. Where the rest of the
/// design and the part are already past the limit, only that they are. The segment count, where one fits, is carried
/// as data too. `r` is the segment count and the triangles of the bevel that was built.
pub fn budget_hint(made: &mut dyn FnMut(&BevelOptions) -> Result<u32, Stop>, opts: &BevelOptions, o: &Asked, r: &Made, now: f64, others: f64, fewer: &mut dyn FnMut() -> Result<Option<String>, Stop>) -> Result<Said, Stop> {
    let room = max_shape_triangles() - others - now;
    if room < 0.0 {
        return Ok(Said { text: format!("the rest of the design and this part already have {} before it; take triangles off them", triangles_text(others + now)), suggest: None });
    }
    let mut ways: Vec<String> = vec![];
    let mut suggest = None;
    if o.round && r.segments > 1.0 {
        let mut fits = HashMap::new();
        let (mut lo, mut hi) = (0, r.segments as usize);
        while hi - lo > 1 {
            let s = (lo + hi) >> 1;
            if fit(made(&BevelOptions { segments: Some(s as f64), ..opts.clone() }), s, others, &mut fits)? {
                lo = s;
            } else {
                hi = s;
            }
        }
        if let Some(t) = fits.get(&lo) {
            ways.push(format!("round it in {} (adding {})", plural(lo), count(f64::from(*t) - now)));
            suggest = Some(segments_are(lo as f64));
        }
    }
    let tris = f64::from(r.tris);
    let over = others + tris - max_shape_triangles();
    if others >= over {
        ways.push(format!("take {} off the rest of the design", triangles_text(over)));
    }
    ways.extend(fewer()?);
    let list = match &ways[..] {
        [] => "no fewer segments or edges were found that fit, and the rest of the design has fewer triangles than it is over by".to_string(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
    };
    Ok(Said { text: format!("it adds {} where there is room for {}: {list}", count(tris - now), count(room)), suggest })
}
