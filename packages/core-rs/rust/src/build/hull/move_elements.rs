// SPDX-License-Identifier: MIT
//! The edit-mode move: points, edges or faces of one Hull or Mesh part moved by an affine transform, as Blender's
//! edit-mode Grab, Rotate and Resize move the selection's vertices. Nothing here is ported from the game. Units are
//! feet.
//!
//! Prior art and its pitfalls, as this file meets them: the matrix already holds the pivot (the app builds it about the
//! pivot), so nothing here applies one again; a scale of 0 along an axis is Blender's flatten and is allowed; Blender's
//! Mirror modifier Clipping keeps points on a symmetry plane on it (clip); Blender's Auto Merge Vertices is always on
//! here, since the next edit's weld would join two points in one place anyway; a quad bent out of flat is stored as two
//! triangles (mesh_faces), since the game draws a bent quad wrong; and every corner round a moved point is relit, not
//! only the moved corners (relightAround).

use crate::build::hull::correct_uv::correct_uvs;
use crate::build::hull::elements::{MeshElements, points_inside, resolve_points};
use crate::build::hull::falloff::{distances, falloff, weight, Falloff, Partly};
use crate::build::hull::faces::{faces_of, NONE};
use crate::build::hull::fold::fold_moved;
use crate::build::hull::kernel::{HullMesh, NEW_FACE, NO_GROUP, SNAP_FT, mesh_faces, new_group, to_mesh};
use crate::build::hull::on_edges::{kept_on_edges, Kept};
use crate::build::hull::slice::given_back;
use crate::build::hull::symmetry::{Symmetry, SymmetrySpec, check_symmetry};
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::geometry::normals::Welder;
use crate::geometry::relight::relight_around;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::{FromValue, quoted};
use crate::model::mat4::{Mat4, apply_point};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{Moved, Vec3, cross, dot, length as len, sub};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone, Default)]
pub struct MoveElementsOptions {
    /// Symmetry planes whose points stay on them: a point within SNAP_FT of one keeps its coordinate across it (Blender's mirror Clipping).
    pub clip: Option<Vec<SymmetrySpec>>,
    /// 'keep' (the default): each corner keeps its UV, so the texture stretches with the move. 'correct': the moved corners take the UV the old surface had where they land, so the texture stays put and the points slide over it (Blender's Correct Face Attributes).
    pub uv: Option<MoveElementsOptionsUv>,
    /// Proportional editing: the points around those named take a share of the move.
    pub falloff: Option<Falloff>,
}

named! {
    pub enum MoveElementsOptionsUv {
        Keep = "keep",
        Correct = "correct",
    }
}

/// MoveElementsOptions checked: the clip planes, the UV rule and the falloff.
#[derive(Clone)]
pub struct MoveOptions {
    pub clip: Vec<Symmetry>,
    pub uv: MoveElementsOptionsUv,
    pub falloff: Option<Falloff>,
}

#[derive(Clone)]
pub struct MoveElementsFacesResult {
    pub faces: Arc<Mesh>,
    /// Points named.
    pub moved: f64,
    /// Points around them that a falloff moved.
    pub reached: f64,
    pub merged: u32,
    pub bent_quads: f64,
    pub turned: f64,
    pub off_surface: f64,
    pub creased: f64,
    pub moves: Vec<Moved>,
    /// Corners that lay on a neighbor's edge without being joined to it: those that went along with it, and those it was joined to first (on_edges.rs).
    pub along: u32,
    pub joined: u32,
}

#[derive(Clone)]
pub struct MergeInMeshResult {
    pub removed: f64,
    pub losing: JsSet<u32>,
}

/// Checks a MoveElementsOptions bag for `what`: unknown names, a clip that isn't a list of planes, a twin in one, and a uv other than 'keep' or 'correct' are refused. Null counts as left out.
pub fn move_options(opts: &Value, what: &str) -> Result<MoveOptions, SohError> {
    check_options(Some(opts), &["clip", "uv", "falloff"], "the options", what, &[], None)?;
    let given = |name: &str| if let Value::Obj(o) = opts { o.get(name).filter(|v| !matches!(v, Value::Null | Value::Undef)) } else { None };
    let clip = clip_planes(given("clip"), what)?;
    let uv = match given("uv") {
        None => MoveElementsOptionsUv::Keep,
        Some(v) => match if let Value::Str(s) = v { MoveElementsOptionsUv::from_name(s) } else { None } {
            Some(uv) => uv,
            None => return Err(SohError::new(format!("{what}: uv must be 'keep' or 'correct', got {}", quoted(Some(v))))),
        },
    };
    let falloff = given("falloff").map(|v| falloff(v, what)).transpose()?;
    Ok(MoveOptions { clip, uv, falloff })
}

/// The planes of a `clip` option, checked for `what`; none when it is left out.
pub(crate) fn clip_planes(v: Option<&Value>, what: &str) -> Result<Vec<Symmetry>, SohError> {
    let l = match v {
        None => return Ok(vec![]),
        Some(Value::List(l)) => l,
        v => return Err(SohError::new(format!("{what}: clip must be a list of planes, each {{ axis?, at? }}, got {}", quoted(v)))),
    };
    let mut clip = vec![];
    for c in l {
        let s = check_symmetry(c, what)?;
        if s.twin.is_some() {
            return Err(SohError::new(format!("{what}: a clip plane takes no twin; give its axis and at only")));
        }
        clip.push(s);
    }
    Ok(clip)
}

impl FromValue for MoveElementsOptions {
    /// With the argument's place for the edit's name: an op that names its part calls move_options.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let o = move_options(v, place)?;
        let spec = |s: &Symmetry| SymmetrySpec { axis: Some(s.axis), at: Some(s.at), keep: Some(s.keep), twin: None };
        Ok(MoveElementsOptions { clip: Some(o.clip.iter().map(spec).collect()), uv: Some(o.uv), falloff: o.falloff })
    }
}

/// Refuses, with `what` first, a matrix that isn't 16 finite numbers with a bottom row of 0, 0, 0, 1. A determinant of 0 (a flatten) is allowed.
pub fn check_affine(m: &Value, what: &str) -> Result<Mat4, SohError> {
    let numbers = |l: &Vec<Value>| l.iter().map(|x| if let Value::Num(n) = x { Some(*n).filter(|n| n.is_finite()) } else { None }).collect::<Option<Vec<f64>>>();
    let m: Option<Mat4> = if let Value::List(l) = m { numbers(l).and_then(|l| l.try_into().ok()) } else { None };
    let Some(m) = m else { return Err(SohError::new(format!("{what}: the matrix must be 16 finite numbers, a 4x4 matrix row by row"))) };
    if m[12..] != [0.0, 0.0, 0.0, 1.0] {
        return Err(SohError::new(format!("{what}: the matrix must have a bottom row of 0, 0, 0, 1")));
    }
    Ok(m)
}

/// A triangle's area vector.
fn area([a, b, c]: [&Vec3; 3]) -> Vec3 {
    cross(&sub(b, a), &sub(c, a))
}

/// How many points a triangle is on.
fn distinct([a, b, c]: [u32; 3]) -> usize {
    if a == b && b == c {
        1
    } else if a == b || b == c || c == a {
        2
    } else {
        3
    }
}

/// `faces` (one part's mesh) with the points `sel` names moved by `m`, and what the move did. The faces are welded
/// (to_mesh; a face of five corners or more that a corner leaves the plane of folds, fold_moved), the points resolved (resolvePoints), and each set to applyPoint(m, it); a point that was within SNAP_FT of a
/// clip plane is put back on it after the move, so it keeps its coordinate across the plane and slides in it. A moved
/// point that lands within FUZZ of another point (an unmoved one first, else one moved before it) is merged into it, and
/// triangles left with two corners on one point are dropped. The rest is rebuilt with mesh_faces: unchanged faces come
/// back as the same objects, and a quad bent out of flat becomes two tri faces. With uv: 'correct', correctUVs reads the
/// moved corners' UVs from the old surface. Last, relightAround relights every corner round each moved point (its
/// corners' stored normals are read as they were before the move: mesh_faces and correctUVs copy them).
///
/// Counted: `moved` points named; `merged` points landed on others; `bentQuads`, quads stored as two triangles now;
/// `turned` triangles whose normal's dot with its old one is below 0 (kept); `offSurface` points whose landing place left
/// their surface, and `creased` points whose way there met a sharp edge, so their UVs were kept. `moves` gives where each
/// moved point went (a merged one, to the point it joined), for overlays that follow the part. Refused with `what` first: the selector (resolvePoints' refusals) and a
/// triangle left with no area that a merge didn't drop (mesh_faces names its place).
pub fn move_elements_faces(faces: &Arc<Mesh>, sel: &MeshElements, m: &Mat4, o: &MoveOptions, what: &str) -> Result<MoveElementsFacesResult, SohError> {
    let mesh = to_mesh(faces);
    let mut ids = resolve_points(&mesh, faces, sel, what)?;
    let named = ids.len();
    let Some(f) = o.falloff.as_ref().filter(|f| f.reach > 0.0) else {
        // What lies inside a face whose whole outline moves goes with it, uncounted: nobody could name it.
        ids.extend(points_inside(faces, &ids));
        ids.sort_unstable();
        return points_placed(faces, mesh, &ids, named, &|_, p| apply_point(m, p), &o.clip, o.uv, what);
    };
    // Every point by its own distance, those inside faces too.
    let part = Partly::of(m);
    let shares: Vec<f64> = distances(faces, sel, f.connected, what)?.iter().map(|d| weight(f, *d)).collect();
    let moving: Vec<u32> = (0..shares.len() as u32).filter(|i| shares[*i as usize] > 0.0).collect();
    // Those inside faces go uncounted here too.
    let inside = &faces_of(welded_view(faces)).inside;
    let reached = moving.iter().filter(|i| inside[**i as usize] == NONE && ids.binary_search(i).is_err()).count();
    let r = points_placed(faces, mesh, &moving, named, &|i, p| part.place(p, shares[i as usize]), &o.clip, o.uv, what)?;
    Ok(MoveElementsFacesResult { reached: reached as f64, ..r })
}

/// `faces` with each of the welded points `ids` (ascending) put where `to` says, given its number and its place, and all that
/// a move brings with it (`move_elements_faces`): what every edit that moves points ends in. A surface that is closed stays so where a corner lies on a
/// neighbor's edge without being joined to it (on_edges.rs). `mesh` is `to_mesh(faces)`; `named` of the points were the user's own.
#[allow(clippy::too_many_arguments)]
pub(crate) fn points_placed(faces: &Arc<Mesh>, mesh: HullMesh, ids: &[u32], named: usize, to: &dyn Fn(u32, &Vec3) -> Vec3, clip: &[Symmetry], uv: MoveElementsOptionsUv, what: &str) -> Result<MoveElementsFacesResult, SohError> {
    let goes = |id: &u32| {
        let was = &mesh.pos[*id as usize];
        (*id, clipped(was, to(*id, was), clip))
    };
    let to = ids.iter().map(goes).collect();
    let Kept { faces, mut mesh, to, along, joined } = kept_on_edges(faces, mesh, to, clip, what)?;
    let (faces, ids): (_, Vec<u32>) = (&faces, to.iter().map(|x| x.0).collect());
    let ids = &ids[..];
    let was = mesh.pos.clone();
    let mut is_moved = vec![false; was.len()];
    for (id, q) in to {
        is_moved[id as usize] = true;
        mesh.pos[id as usize] = q;
    }

    // Merges: each moved point within FUZZ of a point kept before it (the unmoved points first) goes into that point.
    let mut w = Welder::new();
    let mut kept_of: Vec<u32> = vec![];
    for (i, p) in mesh.pos.iter().enumerate().filter(|(i, _)| !is_moved[*i]) {
        if w.id(p) as usize == kept_of.len() {
            kept_of.push(i as u32);
        }
    }
    let mut into: JsMap<u32, u32> = JsMap::new();
    for i in ids {
        let k = w.id(&mesh.pos[*i as usize]) as usize;
        if k == kept_of.len() {
            kept_of.push(*i);
        } else {
            into.set(*i, kept_of[k]);
        }
    }

    let folds = fold_moved(faces, &mut mesh, &is_moved, &into, what);

    // The turned-over count, judged against where the corners were; then the merged points' triangles.
    let mut turned = 0;
    for t in &mesh.tris {
        // One of a face that was cut again took nobody's place.
        if t.face == NEW_FACE || !t.v.iter().any(|x| is_moved[*x as usize]) {
            continue;
        }
        let v = t.v.map(|x| into.get(&x).copied().unwrap_or(x));
        if distinct(v) < 3 && distinct(t.v) == 3 {
            continue;
        }
        let n0 = area(t.v.map(|x| &was[x as usize]));
        let n1 = area(v.map(|x| &mesh.pos[x as usize]));
        if len(&n0) > 0.0 && len(&n1) > 0.0 && dot(&n0, &n1) < 0.0 {
            turned += 1;
        }
    }
    let losing = merge_in_mesh(&mut mesh, &into, false).losing;
    // A quad inside a face that was cut again is no bent quad.
    let recut: HashSet<u32> = folds.recut.into_iter().collect();

    let mut out = mesh_faces(&mesh, Some(faces), Some(what))?;

    // Quads that changed (no longer given back as themselves), kept whole, and are not quads now.
    let back = given_back(&mesh, faces, &out);
    let quads_back = (0..out.faces()).filter(|f| out.kind(*f) == 2 && back[*f as usize]).count();
    let quads_new = (0..out.faces()).filter(|f| out.kind(*f) == 2 && !back[*f as usize]).count();
    let quads_kept = (0..faces.faces()).filter(|f| faces.kind(*f) == 2 && !losing.has(f) && !recut.contains(f)).count();
    let bent_quads = quads_kept.saturating_sub(quads_back).saturating_sub(quads_new);

    // Where each moved point went (a merged one, to the point it joined).
    let moves = moves_of(&was, &mesh.pos, ids, &into);
    let (mut off_surface, mut creased) = (0.0, 0.0);
    if uv == MoveElementsOptionsUv::Correct {
        let c = correct_uvs(faces, &out, &moves)?;
        out = c.faces;
        off_surface = c.off_surface;
        creased = c.creased;
    }
    out = relight_moved(faces, &out, &was, &mesh.pos, ids, &into)?;
    Ok(MoveElementsFacesResult { faces: out, moved: named as f64, reached: 0.0, merged: into.len() as u32, bent_quads: bent_quads as f64, turned: f64::from(turned), off_surface, creased, moves, along, joined })
}

/// `to`, moved from `was`, back on the clip planes that `was` lay on.
pub(crate) fn clipped(was: &Vec3, mut to: Vec3, clip: &[Symmetry]) -> Vec3 {
    for s in clip.iter().filter(|s| (was[s.k] - s.at).abs() <= SNAP_FT) {
        to[s.k] = s.at;
    }
    to
}

/// Triangles judged together: one, or a quad's two halves.
type Unit = Vec<u32>;

/// The faces as to_mesh read them: each triangle on its own, or the two halves of a quad when `alive` keeps both.
fn units_of(mesh: &HullMesh, alive: &dyn Fn(u32) -> bool) -> Vec<Unit> {
    let mut out = vec![];
    for (i, t) in mesh.tris.iter().enumerate() {
        let i = i as u32;
        if !alive(i) {
            continue;
        }
        match t.quad_of.filter(|j| alive(*j) && mesh.tris[*j as usize].quad_of == Some(i)) {
            Some(j) if j < i => {}
            Some(j) => out.push(vec![i, j]),
            None => out.push(vec![i]),
        }
    }
    out
}

/// A unit's area vector: which way it winds.
fn facing(mesh: &HullMesh, u: &Unit) -> Vec3 {
    let mut s = [0.0; 3];
    for k in u {
        let c = area(mesh.tris[*k as usize].v.map(|x| &mesh.pos[x as usize]));
        s[0] += c[0];
        s[1] += c[1];
        s[2] += c[2];
    }
    s
}

/// The points a unit is on, by its triangles' points, ascending.
fn points_of(u: &Unit, v: &dyn Fn(u32) -> [u32; 3]) -> Vec<u32> {
    let mut l: Vec<u32> = u.iter().flat_map(|k| v(*k)).collect();
    l.sort_unstable();
    l.dedup();
    l
}

/// Units grouped by the points they are on.
fn by_points(mesh: &HullMesh, units: Vec<Unit>) -> Vec<(Vec<u32>, Vec<Unit>)> {
    let mut groups: JsMap<Vec<u32>, Vec<Unit>> = JsMap::new();
    for u in units {
        groups.get_or_set(points_of(&u, &|k| mesh.tris[k as usize].v), Vec::new).push(u);
    }
    groups.into_entries().collect()
}

/// Points of `mesh` merged in place: every corner at a key of `into` put on the point it maps to, and the triangles that
/// leaves with two corners on one point dropped (as Blender's merge deletes the faces it collapses). With `doubles`,
/// triangles the merge brought onto the same three points as another are thinned as Blender's Merge by Distance does:
/// the same winding keeps one (one that didn't change, if there is one); opposite windings (a wall merged to nothing)
/// drop them all. Single triangles are matched first, then the two halves of each quad still whole, so two quads split
/// along different diagonals meet as well. A group whose members were all on those points before is left, and so is a
/// two-sided plate the part already had (a face on the same points as one facing the other way): what lands on it goes
/// and the plate stays. A quad half whose partner went is a triangle on its own. Counted: `removed` triangles;
/// `losing`, the faces (indices of the faces to_mesh read) that lost one. What is left of a face of several triangles that lost
/// one is still one face, by a new number (the runner's net parts what no longer holds together).
pub fn merge_in_mesh(mesh: &mut HullMesh, into: &JsMap<u32, u32>, doubles: bool) -> MergeInMeshResult {
    // Before the merge: the triangles of two-sided plates, faces on the same points as one facing the other way.
    let mut plate = vec![false; mesh.tris.len()];
    if doubles {
        for (_, g) in by_points(mesh, units_of(mesh, &|_| true)).iter().filter(|(_, g)| g.len() > 1) {
            let fs: Vec<Vec3> = g.iter().map(|u| facing(mesh, u)).collect();
            for (a, u) in g.iter().enumerate() {
                if fs.iter().enumerate().any(|(b, f)| b != a && dot(f, &fs[a]) < 0.0) {
                    u.iter().for_each(|k| plate[*k as usize] = true);
                }
            }
        }
    }
    let mut keep: Vec<bool> = Vec::with_capacity(mesh.tris.len());
    let mut was: Vec<[u32; 3]> = Vec::with_capacity(mesh.tris.len());
    for t in &mut mesh.tris {
        let v = t.v.map(|x| into.get(&x).copied().unwrap_or(x));
        keep.push(!(distinct(v) < 3 && distinct(t.v) == 3));
        was.push(t.v);
        t.v = v;
    }
    if doubles {
        // Single triangles first, then the quads both of whose halves are left.
        let single = units_of(mesh, &|i| keep[i as usize]).into_iter().flatten().map(|i| vec![i]).collect();
        for (key, g) in by_points(mesh, single) {
            thin(mesh, &key, &g, &was, &plate, &mut keep);
        }
        let quads = units_of(mesh, &|i| keep[i as usize]).into_iter().filter(|u| u.len() == 2).collect();
        for (key, g) in by_points(mesh, quads) {
            thin(mesh, &key, &g, &was, &plate, &mut keep);
        }
    }
    let mut left: HashMap<u32, u32> = HashMap::new();
    for (t, _) in mesh.tris.iter().zip(&keep).filter(|(t, k)| !**k && t.group != NO_GROUP) {
        left.entry(t.group).or_insert_with(new_group);
    }
    mesh.tris.iter_mut().for_each(|t| t.group = left.get(&t.group).copied().unwrap_or(t.group));
    let mut losing = JsSet::new();
    let mut index: Vec<Option<u32>> = Vec::with_capacity(keep.len());
    let mut n = 0;
    for (t, k) in mesh.tris.iter().zip(&keep) {
        if *k {
            index.push(Some(n));
            n += 1;
        } else {
            losing.add(t.face);
            index.push(None);
        }
    }
    let removed = keep.len() as f64 - f64::from(n);
    let mut i = 0;
    mesh.tris.retain(|_| {
        i += 1;
        keep[i - 1]
    });
    for t in &mut mesh.tris {
        t.quad_of = t.quad_of.and_then(|q| index[q as usize]);
    }
    MergeInMeshResult { removed, losing }
}

/// Thins one group of units on the same points `key`, as merge_in_mesh says: `was` is each triangle's points before the
/// merge.
fn thin(mesh: &HullMesh, key: &[u32], g: &[Unit], was: &[[u32; 3]], plate: &[bool], keep: &mut [bool]) {
    // Whether the unit was on these points before the merge.
    let same = |u: &Unit| points_of(u, &|k| was[k as usize]) == key;
    if g.len() < 2 || g.iter().all(same) {
        return;
    }
    let is_plate = |u: &Unit| u.iter().all(|k| plate[*k as usize]);
    let stays: Vec<bool> = if g.iter().any(is_plate) {
        g.iter().map(is_plate).collect()
    } else {
        let first = facing(mesh, &g[0]);
        let kept = g.iter().all(|u| dot(&facing(mesh, u), &first) > 0.0).then(|| g.iter().position(same).unwrap_or(0));
        (0..g.len()).map(|i| Some(i) == kept).collect()
    };
    for (u, _) in g.iter().zip(stays).filter(|(_, stays)| !stays) {
        u.iter().for_each(|k| keep[*k as usize] = false);
    }
}

/// Where each of the points `ids` went: from its place in `was` to its place in `pos`, or a merged one's to the point it joined.
fn moves_of(was: &[Vec3], pos: &[Vec3], ids: &[u32], into: &JsMap<u32, u32>) -> Vec<Moved> {
    ids.iter().map(|i| Moved { from: was[*i as usize], to: pos[*into.get(i).unwrap_or(i) as usize] }).collect()
}

/// `out` (the faces made from `faces` after the points `ids` moved, those in `into` merged into others) relit round every
/// moved point by relightAround. A point that stayed put and took others in is given first, as a move from its place to
/// itself, so its own triangles are read back where they were, and each merged point's as its own; then the moves in
/// the order of `ids`.
pub fn relight_moved(faces: &Arc<Mesh>, out: &Arc<Mesh>, was: &[Vec3], pos: &[Vec3], ids: &[u32], into: &JsMap<u32, u32>) -> Result<Arc<Mesh>, SohError> {
    let mut is_moved = vec![false; was.len()];
    ids.iter().for_each(|i| is_moved[*i as usize] = true);
    let mut stayed: JsSet<u32> = JsSet::new();
    for k in into.values().filter(|k| !is_moved[**k as usize]) {
        stayed.add(*k);
    }
    let mut moves: Vec<Moved> = stayed.iter().map(|k| Moved { from: was[*k as usize], to: pos[*k as usize] }).collect();
    moves.extend(moves_of(was, pos, ids, into));
    relight_around(faces, out, &moves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::falloff::FalloffShape;
    use crate::build::shapes::box_;
    use crate::build::hull::faces::tests::tiles;
    use crate::geometry::normals::{SmoothNormalsOpts, smooth_normals};
    use crate::geometry::relight::stale_normal_corners;
    use crate::model::mat4::translation;

    const WHAT: &str = "test";

    fn moved(m: &Arc<Mesh>, p: Vec3, by: Vec3, falloff: Option<Falloff>, clip: Vec<Symmetry>) -> MoveElementsFacesResult {
        let o = MoveOptions { clip, uv: MoveElementsOptionsUv::Keep, falloff };
        move_elements_faces(m, &MeshElements::Points { points: vec![p] }, &translation(&by), &o, WHAT).unwrap_or_else(|e| panic!("{}", e.message))
    }

    /// Eight by eight tiles about the origin, smooth.
    fn sheet() -> Arc<Mesh> {
        let at: Vec<([f64; 2], u8)> = (0..64).map(|i| ([f64::from(i % 8) - 4.0, f64::from(i / 8) - 4.0], 1)).collect();
        smooth_normals(&tiles(&at), &SmoothNormalsOpts { crease_deg: Some(180.0), ..Default::default() }).unwrap_or_else(|e| panic!("{}", e.message))
    }

    #[test]
    fn a_falloff_lifts_a_hill_and_every_corner_is_lit_again() {
        let m = sheet();
        let linear = Falloff { reach: 3.0, shape: FalloffShape::Linear, connected: true };
        let r = moved(&m, [0.0; 3], [0.0, 0.0, 1.5], Some(linear), vec![]);
        // Within three feet of the middle there are 24 others.
        assert_eq!((r.moved, r.reached), (1.0, 24.0));
        for p in r.faces.shape.pos.view().iter() {
            let up = 1.5 * (1.0 - (p[0] * p[0] + p[1] * p[1]).sqrt() / 3.0).max(0.0);
            assert!((p[2] - up).abs() < 1e-6, "{p:?}");
        }
        assert_eq!(stale_normal_corners(&r.faces).unwrap_or(f64::NAN), 0.0);
    }

    #[test]
    fn reach_zero_is_a_plain_move_and_the_symmetry_plane_holds() {
        let m = box_(&[0.0; 3], &[4.0, 4.0, 4.0]).unwrap_or_else(|e| panic!("{}", e.message));
        let none = Falloff { reach: 0.0, shape: FalloffShape::Constant, connected: false };
        let [a, b] = [None, Some(none)].map(|f| moved(&m, [4.0; 3], [1.0, 0.5, 0.25], f, vec![]).faces);
        assert!(a.shape.pos.view().iter().eq(b.shape.pos.view().iter()) && a.nrm.view().iter().eq(b.nrm.view().iter()) && a.groups == b.groups);
        let plane = clip_planes(Some(&Value::List(vec![Value::Obj(Default::default())])), WHAT).unwrap_or_else(|e| panic!("{}", e.message));
        let k = plane[0].k;
        let all = Falloff { reach: 3.0, shape: FalloffShape::Constant, connected: false };
        let r = moved(&sheet(), [1.0, 1.0, 0.0], [0.5; 3], Some(all), plane);
        assert!(r.moves.iter().all(|x| (x.from[k] != 0.0 || x.to[k] == 0.0) && x.to[2] == 0.5));
    }
}
