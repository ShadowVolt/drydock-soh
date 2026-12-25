// SPDX-License-Identifier: MIT
//! Shell (build/hull/shell.ts): an open surface given an even thickness. A copy of its faces is moved behind them (or in
//! front, or half each way) by push-pull's even offset, the side that ends up facing in is reversed, and a rim joins each
//! open edge to its copy, one ring to an open loop, so the result is a closed solid facing out.
//!
//! What such an offset does wrong is looked for by name: it folds where the surface curves tighter than the thickness (a
//! copied triangle turning against its source), and it runs through a far part of the surface (a TriGrid finds that).

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::fresh_look::tiles_round;
use crate::build::hull::arrange::ekey;
use crate::build::hull::frames::point_text;
use crate::build::hull::hints::builds_hint;
use crate::build::hull::kernel::{check_closed_solid, corner_of, faces_from_corners, meeting_points, snap_text, to_mesh, triangles_meet, Corner, EdgeUses, HullMesh, Poly, Tri, TriGrid};
use crate::build::hull::push_pull::{center, grown_box, metres, offset_directions, tri_of, FT_TO_M};
use crate::build::hull::quads::two_faces_per_edge;
use crate::build::hull::slice::json_text;
use crate::build::shapes::is_good_quad;
use crate::build::hull::thin::{faults_by_face, first_noted};
use crate::checks::diagnostics_shape::{is_sliver, SLIVER_ALTITUDE_FT, SLIVER_ASPECT};
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles};
use crate::format::errors::SohError;
use crate::geometry::normals::SMOOTH_CREASE_DEG;
use crate::geometry::rasterise::{tri_collapsed, tri_normal, FUZZ};
use crate::js::jsmath;
use crate::js::jsnum::{fround, js_max, to_fixed};
use crate::js::json::Map;
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{add, cross, dot, length, newell, same_point, sub, unit_recip, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::ops::Range;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// How a surface is given its thickness.
#[derive(Clone)]
pub struct ShellOptions {
    /// Feet, above 0: each face gets this thickness square to itself.
    pub thickness: f64,
    /// 'in' (the default): the copy goes behind the faces; 'out': in front of them; 'both': half each way.
    pub side: Option<ShellOptionsSide>,
    /// 'flat' (the default): each rim face lit as one flat face; 'smooth': lit smooth round the loop.
    pub rim: Option<ShellOptionsRim>,
}

named! {
    /// Where the copy goes.
    pub enum ShellOptionsSide {
        In = "in",
        Out = "out",
        Both = "both",
    }
}

named! {
    /// How the rims are lit.
    pub enum ShellOptionsRim {
        Flat = "flat",
        Smooth = "smooth",
    }
}

/// What shellFaces made: the faces, and how many rims (one ring of faces round each open loop).
#[derive(Clone)]
pub struct Shelled {
    pub faces: Arc<Mesh>,
    pub rims: f64,
}

#[derive(Clone, Copy)]
pub struct ShellOptionsResult {
    pub thickness: f64,
    pub side: ShellOptionsSide,
    pub smooth: bool,
}

/// The thinner shells tried, as shares of the thickness asked for, before a fold or a crossing refusal names one that builds. None goes under the thinnest shell (`floor`): past it, the halfway point and `floor` itself are tried instead..
const THINNER: [f64; 6] = [0.75, 0.5, 0.25, 0.1, 0.05, 0.02];

/// The options as a caller gives them; `what` begins the refusal.
fn read_options(opts: &Value, what: &str) -> Result<ShellOptions, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if matches!(opts, Value::Null | Value::Undef) {
        return refuse("give the options, at least { thickness }".into());
    }
    check_options(Some(opts), &["thickness", "side", "rim"], "the options", what, &[], None)?;
    let (opts, empty) = (&*by_fields(opts), Map::new());
    let o = if let Value::Obj(o) = opts { o } else { &empty };
    let given = |k: &str| o.get(k).filter(|v| !matches!(v, Value::Null | Value::Undef));
    let thickness = checked_thickness(o.get("thickness"), what)?;
    let side = match given("side") {
        None => None,
        Some(Value::Str(s)) if ShellOptionsSide::from_name(s).is_some() => ShellOptionsSide::from_name(s),
        v => return refuse(format!("side must be 'in', 'out' or 'both', got {}", json_text(v))),
    };
    let rim = match given("rim") {
        None => None,
        Some(Value::Str(s)) if ShellOptionsRim::from_name(s).is_some() => ShellOptionsRim::from_name(s),
        v => return refuse(format!("rim must be 'flat' or 'smooth', got {}", json_text(v))),
    };
    Ok(ShellOptions { thickness, side, rim })
}

fn checked_thickness(v: Option<&Value>, what: &str) -> Result<f64, SohError> {
    let t = match v {
        Some(Value::Num(t)) if t.is_finite() && *t > 0.0 => *t,
        v => return Err(SohError::new(format!("{what}: thickness must be a number of feet above 0, got {}", json_text(v)))),
    };
    // The thickness as measured, to a tenth of a millimetre, so it reads under the least beside it ("3.0 mm ... at least 3.1 mm").
    let least = floor();
    if t < least.ft {
        return Err(SohError::new(format!("{what}: a shell {} mm thick is too thin, its rims would be slivers; make it at least {}", to_fixed(t * FT_TO_M * 1000.0, 1), least.text)));
    }
    Ok(t)
}

fn settled(o: &ShellOptions, what: &str) -> Result<ShellOptionsResult, SohError> {
    let thickness = checked_thickness(Some(&Value::Num(o.thickness)), what)?;
    Ok(ShellOptionsResult { thickness, side: o.side.unwrap_or(ShellOptionsSide::In), smooth: o.rim == Some(ShellOptionsRim::Smooth) })
}

/// The checked options: thickness (above 0), side and whether the rims are lit smooth.
pub fn shell_options(opts: &Value, what: &str) -> Result<ShellOptionsResult, SohError> {
    settled(&read_options(opts, what)?, what)
}

/// `place` begins the refusal: "can't shell part 5".
impl FromValue for ShellOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_options(v, place)
    }
}

/// Why one try of the shell doesn't build.
enum Refused {
    Plain(SohError),
    /// A thinner shell may get past it. It names its cause; `fix` is what to change on the surface when none does.
    Thinner { said: String, fix: &'static str },
}

impl From<SohError> for Refused {
    fn from(e: SohError) -> Refused {
        Refused::Plain(e)
    }
}

/// a + b with every sign of zero cleared.
fn plus(a: &Vec3, b: &Vec3) -> Vec3 {
    [a[0] + b[0] + 0.0, a[1] + b[1] + 0.0, a[2] + b[2] + 0.0]
}

fn negated(a: &Vec3) -> Vec3 {
    [-a[0] + 0.0, -a[1] + 0.0, -a[2] + 0.0]
}

/// No move.
const NO_MOVE: Vec3 = [0.0; 3];

/// A length as a message shows it (metres), and that length in feet.
#[derive(Clone)]
struct Shown {
    ft: f64,
    text: String,
}

/// metres() shows whole centimetres from 10 cm up (and two places of a metre from 1 m), tenths of a centimetre from 1 cm, tenths of a millimetre below.
fn step_shown(m: f64) -> f64 {
    if m >= 0.1 {
        0.01
    } else if m >= 0.01 {
        0.001
    } else {
        0.0001
    }
}

fn shown(m: f64) -> Shown {
    let ft = m / FT_TO_M;
    Shown { ft, text: metres(ft, None) }
}

/// A length rounded down to the figures shown.
fn shown_below(ft: f64) -> Shown {
    let m = ft * FT_TO_M;
    let step = step_shown(m);
    shown((m / step + 1e-9).floor() * step)
}

/// The thinnest shell (3.1 mm): SLIVER_ALTITUDE_FT (3.048 mm) rounded up to the figures a message shows. Any thinner and a rim along an edge ten times its thickness is a sliver, its triangles under SLIVER_ALTITUDE_FT high (at exactly SLIVER_ALTITUDE_FT a rim's diagonal leaves them a hair under)..
fn floor() -> Shown {
    let m = SLIVER_ALTITUDE_FT * FT_TO_M;
    let step = step_shown(m);
    shown((m / step - 1e-9).ceil() * step)
}

/// The thinner shells tried after a refusal at `t` feet that one may get past: THINNER's shares down to the floor, as shown.
fn thinner_tries(t: f64) -> Vec<Shown> {
    let least = floor();
    let mut tries: Vec<Shown> = vec![];
    let push = |tries: &mut Vec<Shown>, s: Shown| {
        if s.ft >= least.ft && s.ft < t && !tries.iter().any(|x| x.text == s.text) {
            tries.push(s);
        }
    };
    for k in THINNER {
        let s = shown_below(k * t);
        if s.ft < least.ft {
            let half = (tries.last().map_or(t, |x| x.ft) + least.ft) / 2.0;
            push(&mut tries, shown_below(half));
            push(&mut tries, least.clone());
            break;
        }
        push(&mut tries, s);
    }
    tries
}

/// The shell's thickness as a suggestion.
fn thickness_is(ft: f64) -> Value {
    let mut o = Map::new();
    o.insert("op".into(), Value::Str("shellPart".into()));
    o.insert("path".into(), Value::List(vec![Value::Str("opts".into()), Value::Str("thickness".into())]));
    o.insert("value".into(), Value::Num(ft));
    Value::Obj(o)
}

/// `faces`, an open surface, given `opts.thickness` feet of thickness: a closed solid facing out. `name` names the faces in refusals ("part 5"; 'the surface' when left out); `others` is how many triangles the rest of the design holds (0 when left out), so the shell is counted against the design's total before it is built.
///
/// Every triangle's corners move by offset_directions, so each face moves the thickness square to itself (a crease corner further, at most MAX_CREASE_STRETCH times, refused past it). With side 'in' (the default) the faces stay as they are and a copy goes behind them, reversed; with 'out' the copy goes in front, facing as the faces did, and the faces themselves are reversed in place; with 'both' each side moves half the thickness, the back one reversed. A reversed side is built as polygons with its corners in the other order, each corner's normal negated and its UV and trailer kept: a quad face whose corners still make a good quad stays one quad, any other face goes triangle by triangle. A rim joins each open edge to its copy: a quad when its corners are flat and convex, else two triangles, one ring per open loop. Rims are lit flat, or smooth round the loop with `rim: 'smooth'` (across turns under SMOOTH_CREASE_DEG); their UVs run u along the loop (0 to 1) and v across, at the same scale (the loop's length is 1), so a texture isn't stretched across them; each rim face takes the attributes of the face beside its edge, and each corner its trailer.
///
/// Refused, with `what` first and naming the place: a shell under 3.1 mm (its rims would be slivers); no faces; an edge on three faces or more; faces wound opposite ways across an edge; a closed solid; past the triangle budget; a surface that already crosses itself; a crease too sharp to offset; then, each naming its cause and a thinner shell that builds where one does (found by building it): a copied triangle turning against its source, a copied face narrowed to a sliver, and the copy or a rim running into another part of the surface; and a result that isn't a closed solid facing out with no fault.
pub fn shell_faces(faces: &Arc<Mesh>, opts: &ShellOptions, what: &str, name: Option<&str>, others: Option<f64>) -> Result<Shelled, SohError> {
    let name = name.unwrap_or("the surface");
    let o = settled(opts, what)?;
    let surface = surface_of(faces, what, name, others.unwrap_or(0.0))?;
    let once = |thickness: f64| shell_once(faces, &surface, &ShellOptionsResult { thickness, ..o }, what, name);
    let (said, fix) = match once(o.thickness) {
        Ok(made) => return Ok(made),
        Err(Refused::Plain(e)) => return Err(e),
        Err(Refused::Thinner { said, fix }) => (said, fix),
    };
    let tries = thinner_tries(o.thickness);
    if let Some(fits) = builds_hint(&tries, &mut |s| once(s.ft).is_ok(), &mut (THINNER.len() + 2)) {
        return Err(SohError::with_suggest(format!("{said}; try a thinner shell: {} builds", fits.text), thickness_is(fits.ft)));
    }
    let least = tries.last().map_or(String::new(), |s| format!(", and a shell {} thick doesn't fit there either", s.text));
    Err(SohError::new(format!("{said}{least}; {fix}")))
}

/// The surface as a mesh, checked once whatever the thickness, and its edge uses.
struct Surface {
    m: HullMesh,
    uses: EdgeUses,
}

/// The checks that don't depend on the thickness: faces, edges on three faces, winding, closed, the budget, and the surface crossing itself (two triangles meeting that share no corner).
fn surface_of(faces: &Arc<Mesh>, what: &str, name: &str, others: f64) -> Result<Surface, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    if faces.faces() == 0 {
        return refuse(format!("{name} has no faces; give it at least one"));
    }
    let m = to_mesh(faces);
    let uses = two_faces_per_edge(&m, name, what)?;
    // Across each edge two triangles must run it opposite ways, or one of them faces the other way.
    let runs = |ti: u32, a: u32, b: u32| {
        let v = m.tris[ti as usize].v;
        (0..3).any(|k| v[k] == a && v[(k + 1) % 3] == b)
    };
    let mut open = 0usize;
    for (&(a, b), users) in uses.iter() {
        if users.len() == 1 {
            open += 1;
        } else if runs(users[0], a, b) == runs(users[1], a, b) {
            return refuse(format!("the faces at {} face opposite ways; turn them to match first", point_text(&center(&[m.pos[a as usize], m.pos[b as usize]]))));
        }
    }
    if open == 0 {
        return refuse(format!("{name} is already a closed solid; shell gives an open surface its thickness"));
    }

    // Budget, from the counts, before any face is built: both sides, and at most two triangles a rim face.
    let total = others + (2 * (faces.corners_len() / 3) + 2 * open) as f64;
    if total > max_shape_triangles() {
        let whose = if others != 0.0 { "the design" } else { "the faces" };
        return Err(over_budget(what, &format!("the shell would leave {whose} with {}", triangles(total)), None, None));
    }

    // The surface crossing itself: a shell of it can't be sound whatever its thickness, so that is named first.
    let src: Vec<Tri> = m.tris.iter().map(|t| tri_of(&m.pos, t.v)).collect();
    let grid = TriGrid::new(&src);
    for (i, x) in src.iter().enumerate() {
        let [lo, hi] = grown_box(x);
        for j in grid.near(&lo, &hi) {
            let j = j as usize;
            if j <= i || m.tris[i].v.iter().any(|v| m.tris[j].v.contains(v)) {
                continue;
            }
            let y = &src[j];
            if !triangles_meet(x, y) {
                continue;
            }
            let place = point_text(&meeting_points(x, y).first().copied().unwrap_or_else(|| center(x)));
            if one_side(x, y) || one_side(y, x) {
                return refuse(format!("{name} touches itself at {place}: a corner or an edge of one face lies on another face that shares no corner with it; join the faces there properly first (a loop cut through that point does it)"));
            }
            return refuse(format!("{name} crosses itself at {place}; fix that first"));
        }
    }
    Ok(Surface { m, uses })
}

/// Of two faces that meet, whether every corner of `x` is on one side of `y`'s plane, or in it: a corner or an edge lying on another face, not a crossing.
fn one_side(x: &Tri, y: &Tri) -> bool {
    let n = cross(&sub(&y[1], &y[0]), &sub(&y[2], &y[0]));
    let l = length(&n);
    let d = x.map(|p| if l > 0.0 { dot(&sub(&p, &y[0]), &n) / l } else { 0.0 });
    d.iter().all(|v| *v >= -FUZZ) || d.iter().all(|v| *v <= FUZZ)
}

/// One side of the shell: where its corners move (None: they stay), and whether it is reversed.
struct Side {
    moves: Option<JsMap<u32, Vec3>>,
    reversed: bool,
}

impl Side {
    fn move_of(&self, v: u32) -> Vec3 {
        self.moves.as_ref().and_then(|m| m.get(&v)).copied().unwrap_or(NO_MOVE)
    }

    /// The triangle of welded ids `v` in `m` where this side has it; None on a side that stays.
    fn tri(&self, m: &HullMesh, v: [u32; 3]) -> Option<Tri> {
        self.moves.as_ref().map(|to| v.map(|v| plus(&m.pos[v as usize], &to.get(&v).copied().unwrap_or(NO_MOVE))))
    }
}

/// The faces made so far. Each of their triangles keeps where on the surface it came from, for a refusal where no meeting point is found, whether it is the surface left where it was, and the points it was made from: a welded id on the front side (id) or the back (id + count), so the meet check skips only triangles that share a point by construction.
struct Making {
    out: MeshBuilder,
    built: Vec<Built>,
    from: Vec<u32>,
}

struct Built {
    tri: Tri,
    place: Vec3,
    stays: bool,
    from: Range<usize>,
}

impl Making {
    /// The points some triangles were made from.
    fn points(&mut self, from: impl IntoIterator<Item = u32>) -> Range<usize> {
        let start = self.from.len();
        for v in from {
            if !self.from[start..].contains(&v) {
                self.from.push(v);
            }
        }
        start..self.from.len()
    }

    fn keep(&mut self, made: &Mesh, f: u32, place: Vec3, stays: bool, from: &Range<usize>) {
        self.out.copy_face(made, f);
        for t in made.shape.pos.view().tris_of(made.tris(f)) {
            self.built.push(Built { tri: t.map(|p| *p), place, stays, from: from.clone() });
        }
    }

    /// The faces of `polys`, each kept with its place and points. A polygon of three or four corners makes one face, or two when it is no good quad. Gives each polygon's faces in `out`.
    fn keep_polys(&mut self, polys: &[Poly], of: &[(Vec3, Range<usize>)], stays: bool, what: &str) -> Result<Vec<Range<u32>>, SohError> {
        let made = faces_from_corners(polys, what)?;
        let mut f = 0;
        let mut out = Vec::with_capacity(polys.len());
        for (p, (place, from)) in polys.iter().zip(of) {
            let faces = if p.corners.len() == 3 || made.kind(f) == 2 { 1 } else { 2 };
            let first = self.out.faces();
            for _ in 0..faces {
                self.keep(&made, f, *place, stays, from);
                f += 1;
            }
            out.push(first..self.out.faces());
        }
        Ok(out)
    }
}

/// One open edge of the surface: where it goes, its triangle and that one's corners at both ends.
struct OpenEdge {
    to: u32,
    ti: usize,
    ka: usize,
    kb: usize,
}

/// One rim face: its edge's welded ids, its triangle's corners there, and its corners (back a, back b, front b, front a), counter-clockwise seen from outside, facing away from the surface across the edge.
struct Rim<'a> {
    a: u32,
    b: u32,
    ca: &'a Corner,
    cb: &'a Corner,
    ps: [Vec3; 4],
    attr: &'a [u8],
}

/// One try of shell_faces at `o.thickness`.
fn shell_once(faces: &Arc<Mesh>, surface: &Surface, o: &ShellOptionsResult, what: &str, name: &str) -> Result<Shelled, Refused> {
    let Surface { m, uses } = surface;
    let thinner = |text: String, fix: &'static str| Err(Refused::Thinner { said: format!("{what}: {text}"), fix });
    let refuse = |text: String| Err(Refused::Plain(SohError::new(format!("{what}: {text}"))));

    // Each welded point's move, for the whole thickness ('in', 'out') or half of it ('both'), toward the front.
    let all = (0..m.tris.len() as u32).collect();
    let far = if o.side == ShellOptionsSide::Both { o.thickness / 2.0 } else { o.thickness };
    let forward = offset_directions(m, &all, far, what).map_err(|e| {
        match e.message.strip_suffix("; leave out the faces on one side of the crease, or move them along one direction") {
            Some(said) => SohError::new(format!("{said}; make that crease less sharp first")),
            None => e,
        }
    })?;
    let backward: JsMap<u32, Vec3> = forward.iter().map(|(v, d)| (*v, negated(d))).collect();
    let front = Side { moves: (o.side != ShellOptionsSide::In).then(|| forward.clone()), reversed: false };
    let back = Side { moves: (o.side != ShellOptionsSide::Out).then_some(backward), reversed: true };

    // A copied triangle turning against its source: the offset has folded there. The cause named: a thin triangle (not
    // half of a quad, SLIVER_ASPECT times as long as it is high), else faces beside a crease (a corner moving more than
    // half of SMOOTH_CREASE_DEG off the face's normal), else the surface's curve.
    let cos_half_crease = jsmath::cos((SMOOTH_CREASE_DEG * PI) / 360.0);
    for t in &m.tris {
        let src = tri_of(&m.pos, t.v);
        if tri_collapsed(&src) {
            continue;
        }
        let n0 = tri_normal(&src);
        for s in [&front, &back] {
            let Some(now) = s.tri(m, t.v) else { continue };
            if !tri_collapsed(&now) && dot(&tri_normal(&now), &n0) > 0.0 {
                continue;
            }
            let place = point_text(&center(&src));
            let (altitude, longest) = height_of(&src);
            if t.quad_of.is_none() && altitude * SLIVER_ASPECT <= longest {
                return thinner(format!("the thin triangle at {place} is too narrow for the shell"), "make the thin triangles there wider");
            }
            if t.v.iter().any(|v| forward.get(v).is_some_and(|d| dot(&unit_recip(d), &n0).abs() < cos_half_crease)) {
                return thinner(format!("the faces beside the crease at {place} are too narrow for the shell"), "make the faces there wider or the crease less sharp");
            }
            return thinner(format!("the shell is thicker than the surface's curve at {place} allows"), "make the curve there gentler");
        }
    }
    // A copied triangle narrowed to a sliver that wasn't one: where that is at fault by the flat face it lies in
    // (hull/thin.rs), the faces there are too narrow for this thickness.
    let mut thin: Vec<(Tri, String)> = vec![];
    for t in &m.tris {
        let src = tri_of(&m.pos, t.v);
        let (altitude, longest) = height_of(&src);
        if is_sliver(altitude, longest) {
            continue;
        }
        for now in [&front, &back].into_iter().filter_map(|s| s.tri(m, t.v)) {
            let (altitude, longest) = height_of(&now);
            if is_sliver(altitude, longest) {
                thin.push((now, format!("the shell would narrow the faces at {} to a sliver", point_text(&center(&src)))));
            }
        }
    }

    // The two sides, as polygons through faces_from_corners.
    let count = m.pos.len() as u32;
    let mut making = Making { out: MeshBuilder::new(m.tris.len() * 3, faces.faces() as usize * 3), built: Vec::with_capacity(m.tris.len() * 3), from: vec![] };
    for (s, tag) in [(&front, 0), (&back, count)] {
        let (mut polys, mut of): (Vec<Poly>, Vec<(Vec3, Range<usize>)>) = (vec![], vec![]);
        // The stored face each polygon is of.
        let mut stored: Vec<u32> = vec![];
        for f in 0..faces.faces() {
            let place = center(faces.shape.pos.view().iter_of(faces.corners(f)).copied().collect::<Vec<_>>().as_slice());
            let from = making.points(faces.tris(f).flat_map(|t| m.tris[t as usize].v).map(|v| v + tag));
            if s.moves.is_none() && !s.reversed {
                making.keep(faces, f, place, true, &from);
                continue;
            }
            let first = faces.tris(f).start;
            let corner = |k: u32, j: u32| {
                let c = corner_of(faces, (first + k) * 3 + j);
                let v = m.tris[(first + k) as usize].v[j as usize];
                Corner { pos: plus(&c.pos, &s.move_of(v)), normal: if s.reversed { negated(&c.normal) } else { c.normal }, ..c }
            };
            let attr = faces.attr(f);
            // A quad face stored as the game stores one: Tri1 = (c0, c3, c2), Tri2 = (c2, c1, c0), c0..c3 counter-clockwise
            // seen from outside (quad_face).
            let pos = faces.shape.pos.view();
            let at = |k: u32, j: u32| pos.at((first + k) * 3 + j);
            let as_stored = faces.kind(f) == 2 && faces.tris(f).len() == 2 && same_point(at(1, 0), at(0, 2)) && same_point(at(1, 2), at(0, 0));
            let quad = as_stored.then(|| vec![corner(0, 0), corner(1, 1), corner(0, 2), corner(0, 1)]).filter(|q| {
                let ps = [q[0].pos, q[1].pos, q[2].pos, q[3].pos];
                let nq = newell(&ps);
                length(&nq) > 0.0 && is_good_quad(&ps, &unit_recip(&nq))
            });
            if let Some(mut corners) = quad {
                if s.reversed {
                    corners.reverse();
                }
                polys.push(Poly { corners, attr: attr.to_vec() });
                of.push((place, from));
                stored.push(f);
                continue;
            }
            // Stored clockwise seen from outside: (a, b, c) is (a, c, b) counter-clockwise, and reversed it is (a, b, c).
            for k in 0..faces.tris(f).len() as u32 {
                let order = if s.reversed { [0, 1, 2] } else { [0, 2, 1] };
                polys.push(Poly { corners: order.map(|j| corner(k, j)).to_vec(), attr: attr.to_vec() });
                of.push((place, from.clone()));
                stored.push(f);
            }
        }
        if !polys.is_empty() {
            // Each side has the faces the surface had; one that no longer lies flat is parted by the runner (model/faces_kept.rs).
            let made = making.keep_polys(&polys, &of, s.moves.is_none(), what)?;
            for l in stored.iter().zip(&made).collect::<Vec<_>>().chunk_by(|a, b| a.0 == b.0) {
                making.out.pieces_in(l[0].1.start..l[l.len() - 1].1.end, faces, *l[0].0);
            }
        }
    }

    // The rims. Each open edge runs counter-clockwise seen from outside along its one triangle (stored clockwise, so
    // v[k+1] to v[k]), the surface on its left; the edges are chained into loops, each started at its first edge met.
    let mut edge_at: HashMap<u32, OpenEdge> = HashMap::new();
    let mut order: Vec<u32> = vec![];
    for (ti, t) in m.tris.iter().enumerate() {
        for kb in 0..3 {
            let ka = (kb + 1) % 3;
            let (a, b) = (t.v[ka], t.v[kb]);
            if a == b || uses.get(&ekey(a, b)).is_none_or(|u| u.len() != 1) {
                continue;
            }
            if edge_at.contains_key(&a) {
                return refuse(format!("the open edge of {name} meets itself at {}; add or leave out a face there so it doesn't touch itself", point_text(&m.pos[a as usize])));
            }
            edge_at.insert(a, OpenEdge { to: b, ti, ka, kb });
            order.push(a);
        }
    }
    let mut loops: Vec<Vec<u32>> = vec![];
    let mut used: HashSet<u32> = HashSet::new();
    for a in order {
        let mut ring = vec![];
        let mut v = a;
        while used.insert(v) {
            ring.push(v);
            let Some(e) = edge_at.get(&v) else {
                return refuse(format!("the open edge of {name} doesn't close at {}; check the faces there all face the same way", point_text(&m.pos[v as usize])));
            };
            v = e.to;
        }
        if !ring.is_empty() {
            loops.push(ring);
        }
    }
    let cos_crease = jsmath::cos((SMOOTH_CREASE_DEG * PI) / 180.0);
    let (mut polys, mut of): (Vec<Poly>, Vec<(Vec3, Range<usize>)>) = (vec![], vec![]);
    for ring in &loops {
        let n = ring.len();
        let rims: Vec<Rim> = ring
            .iter()
            .map(|a| {
                let e = &edge_at[a];
                let t = &m.tris[e.ti];
                let (ca, cb, b) = (&t.c[e.ka], &t.c[e.kb], e.to);
                let ps = [plus(&ca.pos, &back.move_of(*a)), plus(&cb.pos, &back.move_of(b)), plus(&cb.pos, &front.move_of(b)), plus(&ca.pos, &front.move_of(*a))];
                Rim { a: *a, b, ca, cb, ps, attr: &t.attr }
            })
            .collect();
        let lengths: Vec<f64> = rims.iter().map(|x| length(&sub(&x.ps[1], &x.ps[0]))).collect();
        let perimeter = lengths.iter().fold(0.0, |s, x| s + x);
        let ns: Vec<Option<Vec3>> = rims
            .iter()
            .map(|x| {
                let nn = newell(&x.ps);
                (length(&nn) > 0.0).then(|| unit_recip(&nn))
            })
            .collect();
        // Whole tiles round the rim, and the same feet across it.
        let tiles = tiles_round(perimeter);
        let mut u = 0.0;
        for (i, x) in rims.iter().enumerate() {
            let smooth_with = |other: Option<Vec3>| match (ns[i], other) {
                (Some(this), Some(other)) if o.smooth && dot(&other, &this) > cos_crease => unit_recip(&add(&other, &this)),
                (this, _) => this.unwrap_or([0.0, 0.0, 1.0]),
            };
            let (na, nb) = (smooth_with(ns[(i + n - 1) % n]), smooth_with(ns[(i + 1) % n]));
            let ua = fround(u / perimeter * tiles);
            u += lengths[i];
            let ub = if i + 1 == n { tiles } else { fround(u / perimeter * tiles) };
            let across = |to: usize, k: usize| fround(length(&sub(&x.ps[to], &x.ps[k])) / perimeter * tiles);
            let c = |k: usize, uv: [f64; 2], normal: &Vec3, from: &Corner| Corner { pos: x.ps[k], uv, normal: plus(normal, &NO_MOVE), extra: from.extra.clone() };
            polys.push(Poly { corners: vec![c(0, [ua, 0.0], &na, x.ca), c(1, [ub, 0.0], &nb, x.cb), c(2, [ub, across(2, 1)], &nb, x.cb), c(3, [ua, across(3, 0)], &na, x.ca)], attr: x.attr.to_vec() });
            of.push((center(&[x.ca.pos, x.cb.pos]), making.points([x.a + count, x.b + count, x.a, x.b])));
        }
    }
    making.keep_polys(&polys, &of, false, what)?;

    // Nothing new may meet the surface or anything else new, except triangles made from a common point. The surface
    // left where it was isn't tested against itself (surface_of did that).
    let Making { out, built, from } = making;
    let grid = TriGrid::new(&built.iter().map(|b| b.tri).collect::<Vec<_>>());
    for (i, x) in built.iter().enumerate().filter(|(_, x)| !x.stays) {
        let [lo, hi] = grown_box(&x.tri);
        for j in grid.near(&lo, &hi) {
            let j = j as usize;
            let y = &built[j];
            if j == i || (!y.stays && j < i) || from[x.from.clone()].iter().any(|v| from[y.from.clone()].contains(v)) {
                continue;
            }
            if triangles_meet(&x.tri, &y.tri) {
                let place = meeting_points(&x.tri, &y.tri).first().copied().unwrap_or(x.place);
                return thinner(format!("the shell would run into another part of the surface at {}", point_text(&place)), "move those parts of the surface further apart");
            }
        }
    }

    let out = out.finish(Some(faces));
    if let Some(said) = first_noted(&out, thin) {
        return thinner(said, "make the faces there wider");
    }
    check_closed_solid(what, &out, "the shell")?;
    let f = faults_by_face(&out);
    let kinds: Vec<String> = [
        (f.slivers, format!("a sliver (a triangle under {} high)", snap_text())),
        (f.degenerate, "a triangle with no area".to_owned()),
        (f.lit_behind, "a corner lit from behind".to_owned()),
        (f.t_junctions, "a T-junction".to_owned()),
    ]
    .into_iter()
    .filter(|(n, _)| *n != 0.0)
    .map(|x| x.1)
    .collect();
    if let Some((last, rest)) = kinds.split_last() {
        let list = if rest.is_empty() { last.clone() } else { format!("{} and {last}", rest.join(", ")) };
        return refuse(format!("the shell would have {list}, the first at {}; fix {name} there first", point_text(&f.points[0])));
    }
    Ok(Shelled { faces: out, rims: loops.len() as f64 })
}

/// A triangle's least height (twice its area over its longest edge) and its longest edge, for is_sliver.
fn height_of(t: &Tri) -> (f64, f64) {
    let longest = js_max(js_max(length(&sub(&t[1], &t[0])), length(&sub(&t[2], &t[1]))), length(&sub(&t[0], &t[2])));
    (if longest > 0.0 { length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / longest } else { 0.0 }, longest)
}
