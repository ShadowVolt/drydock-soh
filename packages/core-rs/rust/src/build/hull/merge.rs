// SPDX-License-Identifier: MIT
//! Points of a mesh merged: those named, or every two closer than a distance (build/hull/merge.ts).

use crate::build::hull::elements::{check_elements, resolve_points, MeshElements};
use crate::build::hull::faces::{faces_of, NONE};
use crate::build::hull::fold::fold_moved;
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{mesh_faces, to_mesh, HullMesh};
use crate::build::hull::move_elements::{merge_in_mesh, relight_moved};
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::select::edges_of;
use crate::build::hull::slice::json_text;
use crate::build::hull::welded_view::welded_view;
use crate::build::shapes::MIN_EDGE_FT;
use crate::format::errors::SohError;
use crate::geometry::rasterise::FUZZ;
use crate::js::jsnum::{parse_js_number, to_fixed, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::names::{by_fields, check_options};
use crate::planned::Makers;
use crate::vec3::{distance_hypot, same_point, Moved, Vec3};
use crate::wire::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The largest distance mergeByDistance takes, feet.
pub const MERGE_DISTANCE_MAX_FT: f64 = 1.0;

named! {
    /// Where mergePoints puts the points: their center, the first or last picked, or each connected group at its own center.
    pub enum MergeAt {
        Centre = "centre",
        First = "first",
        Last = "last",
        Collapse = "collapse",
    }
}

#[derive(Clone)]
pub struct MergeOptionsResult {
    pub at: MergeAt,
}

#[derive(Clone)]
pub struct MergeDistanceOptionsResult {
    pub distance_ft: f64,
    pub elements: Option<MeshElements>,
}

/// What a merge did: the faces, `merged` points in `into` groups, `removed` triangles, and where each moved point went.
#[derive(Clone)]
pub struct MergeResult {
    pub faces: Arc<Mesh>,
    pub merged: u32,
    pub into: f64,
    pub removed: f64,
    pub moves: Vec<Moved>,
}

/// `ft` in millimetres.
fn mm(ft: f64) -> String {
    format!("{} mm", to_js_string(parse_js_number(&to_fixed(ft * 304.8, 3))))
}

/// `ft` in millimetres and feet, as the distance refusals and notes give it.
fn mm_ft(ft: f64) -> String {
    format!("{} ({} ft)", mm(ft), to_js_string(ft))
}

/// An option of a caller's bag; nothing for one that isn't an object.
fn option<'a>(opts: &'a Value, name: &str) -> Option<&'a Value> {
    if let Value::Obj(o) = opts { o.get(name) } else { None }
}

/// Checks mergePoints' options for `what`: unknown names and an `at` that isn't one of MergeAt are refused.
pub fn merge_options(opts: &Value, what: &str) -> Result<MergeOptionsResult, SohError> {
    let opts = &*by_fields(opts);
    check_options(Some(opts), &["at"], "the options", what, &[], None)?;
    let at = option(opts, "at");
    match at {
        Some(Value::Str(s)) => MergeAt::from_name(s),
        _ => None,
    }
    .map(|at| MergeOptionsResult { at })
    .ok_or_else(|| SohError::new(format!("{what}: at must be 'centre', 'first', 'last' or 'collapse', got {}", json_text(at))))
}

/// Checks mergeByDistance's options for `what`: distanceFt above FUZZ and at most MERGE_DISTANCE_MAX_FT, and elements as checkElements takes them.
pub fn merge_distance_options(opts: &Value, what: &str) -> Result<MergeDistanceOptionsResult, SohError> {
    if matches!(opts, Value::Null | Value::Undef) {
        return Err(SohError::new(format!("{what}: give the options as {{ distanceFt }}")));
    }
    let opts = &*by_fields(opts);
    check_options(Some(opts), &["distanceFt", "elements"], "the options", what, &[], None)?;
    let distance_ft = match option(opts, "distanceFt") {
        Some(Value::Num(d)) if *d > FUZZ && *d <= MERGE_DISTANCE_MAX_FT => *d,
        d => return Err(SohError::new(format!("{what}: distanceFt must be more than {} and at most {}, got {}", mm_ft(FUZZ), mm_ft(MERGE_DISTANCE_MAX_FT), json_text(d)))),
    };
    let elements = match option(opts, "elements") {
        None | Some(Value::Null | Value::Undef) => None,
        Some(e) => {
            check_elements(e, what)?;
            Some(MeshElements::from_value(e, what)?)
        }
    };
    Ok(MergeDistanceOptionsResult { distance_ft, elements })
}

/// One merge: the points `ids` go into `keep`, which goes to `to`.
struct Group {
    keep: u32,
    ids: Vec<u32>,
    to: Vec3,
}

/// The points inside a face, which nobody can name, that go with a group: those of a face whose whole outline is in it.
fn inside_groups(faces: &Arc<Mesh>, groups: &[Group]) -> Vec<(u32, usize)> {
    let of = faces_of(welded_view(faces));
    if of.inside.iter().all(|f| *f == NONE) {
        return vec![];
    }
    let at: HashMap<u32, usize> = groups.iter().enumerate().flat_map(|(k, g)| g.ids.iter().map(move |i| (*i, k))).collect();
    let mut goes: HashMap<u32, Option<usize>> = HashMap::new();
    let whole = |f: u32| {
        let mut l = of.all[f as usize].loops.iter().flatten().map(|p| at.get(p).copied());
        let first = l.next()??;
        l.all(|g| g == Some(first)).then_some(first)
    };
    let inside = of.inside.iter().enumerate().filter(|(p, f)| **f != NONE && !at.contains_key(&(*p as u32)));
    inside.filter_map(|(p, f)| Some((p as u32, (*goes.entry(*f).or_insert_with(|| whole(*f)))?))).collect()
}

/// `faces` with each group's points merged into its kept point, put at the group's place: corners moved, the triangles the merge collapses or doubles dropped, the rest rebuilt (unchanged faces as they were; a quad that lost a corner a tri face), and every corner round a merged point relit. `name` is the part as the refusal names it.
fn merge_groups(faces: &Arc<Mesh>, mut mesh: HullMesh, groups: &[Group], what: &str, name: &str) -> Result<MergeResult, SohError> {
    let was = mesh.pos.clone();
    let inside = inside_groups(faces, groups);
    let mut into: JsMap<u32, u32> = JsMap::new();
    // The kept point first in each group when it moves, so its own triangles are read back where they were.
    let mut moved: Vec<u32> = vec![];
    for g in groups {
        if !same_point(&was[g.keep as usize], &g.to) {
            moved.push(g.keep);
        }
        mesh.pos[g.keep as usize] = g.to;
        for &i in g.ids.iter().filter(|i| **i != g.keep) {
            into.set(i, g.keep);
            moved.push(i);
        }
    }
    for (p, g) in inside {
        into.set(p, groups[g].keep);
        moved.push(p);
    }
    // A merged point on a point left out of the merge: the move's refusal (an edge too short) would read wrongly here.
    for g in groups {
        let near = mesh.pos.iter().enumerate().find(|(i, p)| *i as u32 != g.keep && !into.has(&(*i as u32)) && distance_hypot(p, &g.to) < MIN_EDGE_FT);
        if let Some((_, p)) = near {
            return Err(SohError::new(format!("{what}: the merged point would land on another point at {}; include it in the merge or select other points", point_text(p))));
        }
    }
    let mut is_moved = vec![false; was.len()];
    moved.iter().for_each(|i| is_moved[*i as usize] = true);
    fold_moved(faces, &mut mesh, &is_moved, &into, what);
    let removed = merge_in_mesh(&mut mesh, &into, true).removed;
    if mesh.tris.is_empty() {
        return Err(SohError::new(format!("{what}: merging these points would leave {name} with no faces; delete the part instead")));
    }
    let out = mesh_faces(&mesh, Some(faces), Some(what))?;
    let faces = relight_moved(faces, &out, &was, &mesh.pos, &moved, &into)?;
    let moves = moved.iter().map(|i| Moved { from: was[*i as usize], to: mesh.pos[*into.get(i).unwrap_or(i) as usize] }).collect();
    Ok(MergeResult { faces, merged: groups.iter().map(|g| g.ids.len() as u32).sum(), into: groups.len() as f64, removed, moves })
}

/// The mean of the points `ids` of `pos`.
fn mean_of(pos: &[Vec3], ids: &[u32]) -> Vec3 {
    let s = ids.iter().fold([0.0; 3], |s, i| crate::vec3::add(&s, &pos[*i as usize]));
    s.map(|x| x / ids.len() as f64)
}

/// `faces` (one part's mesh, `name` the part as the refusals name it) with the points `sel` names merged as `at` says: 'centre', all of them at their mean; 'first' or 'last', all of them at the first or last point given (`sel` must be { points }, in the order picked); 'collapse', each group joined by edges of the part whose both ends are named at its own mean, a group of one left as it is. Refused with `what` first: the elements, 'first' or 'last' without { points }, fewer than two points (or, for 'collapse', no group of two), a merged point that would land on a point left out of the merge, a merge that leaves no faces, and a triangle left with no area.
pub fn merge_points_faces(faces: &Arc<Mesh>, sel: &MeshElements, at: MergeAt, what: &str, name: &str) -> Result<MergeResult, SohError> {
    let nothing = || SohError::new(format!("{what}: there is nothing to merge: name at least two points"));
    let mesh = to_mesh(faces);
    let groups = if let MergeAt::First | MergeAt::Last = at {
        let MeshElements::Points { points } = sel else {
            return Err(SohError::new(format!("{what}: first and last need the points in the order they were selected; give them as {{ points }}")));
        };
        // Each point found on its own, so the order given is kept; a point given twice counts at its first place.
        let mut ids: Vec<u32> = vec![];
        for p in points {
            let found = resolve_points(&mesh, faces, &MeshElements::Points { points: vec![*p] }, what)?;
            ids.extend(found.first().filter(|i| !ids.contains(i)).copied());
        }
        if ids.len() < 2 {
            return Err(nothing());
        }
        let keep = if at == MergeAt::First { ids[0] } else { ids[ids.len() - 1] };
        vec![Group { keep, ids, to: mesh.pos[keep as usize] }]
    } else {
        let ids = resolve_points(&mesh, faces, sel, what)?;
        if ids.len() < 2 {
            return Err(nothing());
        }
        let group = |ids: Vec<u32>| Group { keep: ids[0], to: mean_of(&mesh.pos, &ids), ids };
        if at == MergeAt::Centre {
            vec![group(ids)]
        } else {
            // The part's edges with both ends named join their points; each group is known by its lowest.
            let mut up: HashMap<u32, u32> = ids.iter().map(|i| (*i, *i)).collect();
            fn root(up: &HashMap<u32, u32>, mut i: u32) -> u32 {
                while up[&i] != i {
                    i = up[&i];
                }
                i
            }
            for [a, b] in edges_of(&mesh, Some(&quad_pairs(&mesh))) {
                if up.contains_key(&a) && up.contains_key(&b) {
                    let (ra, rb) = (root(&up, a), root(&up, b));
                    up.insert(ra.max(rb), ra.min(rb));
                    up.insert(a, ra.min(rb));
                    up.insert(b, ra.min(rb));
                }
            }
            let mut by_root: JsMap<u32, Vec<u32>> = JsMap::new();
            for i in ids {
                by_root.get_or_set(root(&up, i), Vec::new).push(i);
            }
            let groups: Vec<Group> = by_root.into_entries().map(|e| e.1).filter(|g| g.len() > 1).map(group).collect();
            if groups.is_empty() {
                return Err(nothing());
            }
            groups
        }
    };
    merge_groups(faces, mesh, &groups, what, name)
}

/// `faces` with every point (or every point `elements` names) closer than `distance_ft` to a lower-numbered one merged into it, as Blender's Merge by Distance: the points are taken in order (to_mesh's), each not yet merged keeps its place and takes in every later one not yet merged that lies closer than the distance to it, so clusters don't chain. None when no two points are that close.
pub fn merge_by_distance_faces(faces: &Arc<Mesh>, distance_ft: f64, elements: Option<&MeshElements>, what: &str, name: &str) -> Result<Option<MergeResult>, SohError> {
    let mesh = to_mesh(faces);
    let ids: Vec<u32> = match elements {
        Some(e) => resolve_points(&mesh, faces, e, what)?,
        None => (0..mesh.pos.len() as u32).collect(),
    };
    // The points in cells the distance wide.
    let cell = |p: &Vec3| p.map(|x| (x / distance_ft).floor() as i64);
    let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    for &i in &ids {
        cells.entry(cell(&mesh.pos[i as usize])).or_default().push(i);
    }
    let mut taken = vec![false; mesh.pos.len()];
    let mut groups: Vec<Group> = vec![];
    for i in ids {
        if taken[i as usize] {
            continue;
        }
        let p = mesh.pos[i as usize];
        let c = cell(&p);
        let mut g = vec![i];
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    let near = cells.get(&[c[0] + x, c[1] + y, c[2] + z]).into_iter().flatten();
                    g.extend(near.filter(|j| **j > i && !taken[**j as usize] && distance_hypot(&mesh.pos[**j as usize], &p) < distance_ft));
                }
            }
        }
        if g.len() < 2 {
            continue;
        }
        g.sort();
        for j in &g {
            taken[*j as usize] = true;
        }
        groups.push(Group { keep: i, ids: g, to: p });
    }
    if groups.is_empty() {
        return Ok(None);
    }
    merge_groups(faces, mesh, &groups, what, name).map(Some)
}

/// The note for a distance no two points were closer than.
pub fn none_closer_text(distance_ft: f64) -> String {
    format!("no points were closer than {}", mm_ft(distance_ft))
}

/// none_closer_text's short form, for a status bar.
pub fn none_closer_short(distance_ft: f64) -> String {
    format!("nothing within {}", mm(distance_ft))
}
