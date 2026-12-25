// SPDX-License-Identifier: MIT
//! Bevel (see bevel.rs): choosing the edges: by name, or by how far their faces bend (sharper_than_deg), within a box.
//! Nothing here is ported from the game. Units are feet.

use crate::build::hull::bevel::common::flat_faces_of;
use crate::build::hull::kernel::NO_GROUP;
use crate::build::hull::bevel::common::MIN_BEND_DEG;
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{HullMesh, edge_uses};
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::select::{EdgeRef, check_edge_ref, edge_resolver};
use crate::format::errors::SohError;
use crate::geometry::rasterise::{FUZZ, tri_collapsed, tri_normal};
use crate::js::jsmath::atan2;
use crate::js::jsnum::to_js_string;
use crate::js::json::stringify;
use crate::model::args::{FromValue, quoted};
use crate::model::names::{by_fields, check_names};
use crate::planned::Makers;
use crate::vec3::{Vec3, cross, dot, length as len};
use crate::wire::Value;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The edges a bevel takes: named ({ edges }, each an EdgeRef), or every edge whose two faces bend more than
/// `sharper_than_deg` degrees ({ sharper_than_deg }), only those with both ends inside the box `within` (low corner, then
/// high) where it is given. A box takes every such edge with both ends inside it, short uprights included.
/// export type EdgeSelector = { edges: readonly EdgeRef[] } | { sharper_than_deg: number; within?: readonly [Vec3, Vec3] };
#[derive(Clone)]
pub enum EdgeSelector {
    Edges { edges: Vec<EdgeRef> },
    SharperThanDeg { sharper_than_deg: f64, within: Option<[Vec3; 2]> },
}

/// A point given as [x, y, z], -0 made 0; anything else refused, naming it.
fn point_of(v: Option<&Value>, name: &str, what: &str) -> Result<Vec3, SohError> {
    if let Some(Value::List(l)) = v {
        if let [Value::Num(x), Value::Num(y), Value::Num(z)] = l[..] {
            if x.is_finite() && y.is_finite() && z.is_finite() {
                return Ok([x + 0.0, y + 0.0, z + 0.0]);
            }
        }
    }
    Err(SohError::new(format!("{what}: {name} must be [x, y, z], three numbers, got {}", quoted(v))))
}

/// `sel` read as an EdgeSelector, before any part is: one form, its names, and its values (`within` a box or left out; null is
/// refused).
pub fn read_edge_selector(sel: &Value, what: &str) -> Result<EdgeSelector, SohError> {
    let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
    let forms = |got: String| refuse(format!("give the edges as {{ edges: [...] }} (each {{ a, b }} or {{ near }}) or {{ sharperThanDeg, within? }}, not {got}"));
    let sel = &*by_fields(sel);
    let Value::Obj(o) = sel else { return forms(quoted(Some(sel))) };
    match (o.get("edges"), o.get("sharperThanDeg")) {
        (Some(_), Some(_)) => forms("edges and sharperThanDeg together".into()),
        (None, None) => forms(stringify(&Value::List(o.iter().map(|(k, _)| Value::Str(k.to_string())).collect()), None)),
        (Some(edges), None) => {
            check_names(o, &["edges"], "the edge selector", what, &[], None)?;
            match edges {
                Value::List(l) if !l.is_empty() => Ok(EdgeSelector::Edges { edges: l.iter().map(|e| check_edge_ref(e, what)).collect::<Result<_, _>>()? }),
                _ => refuse(format!("edges must be a list of at least one edge, each {{ a, b }} or {{ near }}, got {}", quoted(Some(edges)))),
            }
        }
        (None, Some(deg)) => {
            check_names(o, &["sharperThanDeg", "within"], "the edge selector", what, &[], None)?;
            let sharper_than_deg = match deg {
                Value::Num(x) if *x >= MIN_BEND_DEG && *x < 180.0 => *x,
                _ => return refuse(format!("sharperThanDeg must be a number of degrees from {MIN_BEND_DEG} up to 180 (not 180), got {}", quoted(Some(deg)))),
            };
            let within = match o.get("within") {
                None | Some(Value::Undef) => None,
                Some(Value::List(l)) if l.len() == 2 => {
                    let lo = point_of(l.first(), "within's low corner", what)?;
                    let hi = point_of(l.get(1), "within's high corner", what)?;
                    if !(lo[0] <= hi[0] && lo[1] <= hi[1] && lo[2] <= hi[2]) {
                        return refuse(format!("within's first corner must be its low one on every axis, got {} and {}", at(&lo), at(&hi)));
                    }
                    Some([lo, hi])
                }
                b => return refuse(format!("within must be [[x, y, z], [x, y, z]], the box's low and high corners, or left out, got {}", quoted(b))),
            };
            Ok(EdgeSelector::SharperThanDeg { sharper_than_deg, within })
        }
    }
}

/// `sel` checked as an EdgeSelector. Returns the box, if any.
pub fn check_edge_selector(sel: &Value, what: &str) -> Result<Option<[Vec3; 2]>, SohError> {
    Ok(match read_edge_selector(sel, what)? {
        EdgeSelector::Edges { .. } => None,
        EdgeSelector::SharperThanDeg { within, .. } => within,
    })
}

/// The angle between two triangles' outward normals, in degrees, by atan2; None where either has collapsed.
pub fn bend_deg(m: &HullMesh, t1: u32, t2: u32) -> Option<f64> {
    let [a, b] = [t1, t2].map(|t| m.tris[t as usize].v.map(|v| m.pos[v as usize]));
    if tri_collapsed(&a) || tri_collapsed(&b) {
        return None;
    }
    let (n1, n2) = (tri_normal(&a), tri_normal(&b));
    Some((atan2(len(&cross(&n1, &n2)), dot(&n1, &n2)) * 180.0) / std::f64::consts::PI)
}

/// two triangles pair into a four-sided face (quad_pairs: a stored quad's halves, or two triangles bent by less than
/// SMOOTH_CREASE_DEG, such as a loft side bent across), their shared edge is that face's diagonal and is never taken by
/// angle, however far it bends. Naming it in `edges` bevels it. Refused, with `what` first, for anything check_edge_selector refuses, an edge the part hasn't (naming the
/// nearest it has), and a selection that picks none.
/// export function select_edges(m: HullMesh, sel: EdgeSelector, what: string): [number, number][] {
/// const box = check_edge_selector(sel, what);
/// if ('edges' in sel) {
/// const resolve = edgeResolver(m);
/// return sel.edges.map((ref) => [...resolve(ref, what)] as [number, number]);
/// }
/// const deg = sel.sharper_than_deg;
pub fn select_edges(m: &HullMesh, sel: &EdgeSelector, what: &str) -> Result<Vec<[u32; 2]>, SohError> {
    let (deg, within) = match sel {
        EdgeSelector::Edges { edges } => {
            let resolver = edge_resolver(m, None);
            return edges.iter().map(|e| resolver.edge(e, what)).collect();
        }
        EdgeSelector::SharperThanDeg { sharper_than_deg, within } => (*sharper_than_deg, within),
    };
    let in_box = |v: u32| {
        let p = &m.pos[v as usize];
        within.as_ref().is_none_or(|[lo, hi]| (0..3).all(|k| p[k] >= lo[k] - FUZZ && p[k] <= hi[k] + FUZZ))
    };
    let pairs = quad_pairs(m);
    // An edge between two triangles of one face is none of its edges, and a flat face bends as a whole: a needle in it has no
    // normal to go by.
    let faces = flat_faces_of(m);
    let group = |t: u32| m.tris[t as usize].group;
    let bend_of = |t1: u32, t2: u32| -> Option<f64> {
        let [f1, f2] = [t1, t2].map(|t| faces.get(&group(t)).map(|f| f.n));
        if f1.is_none() && f2.is_none() {
            return bend_deg(m, t1, t2);
        }
        let own = |t: u32| {
            let tri = m.tris[t as usize].v.map(|v| m.pos[v as usize]);
            (!tri_collapsed(&tri)).then(|| tri_normal(&tri))
        };
        let (n1, n2) = (f1.or_else(|| own(t1))?, f2.or_else(|| own(t2))?);
        Some((atan2(len(&cross(&n1, &n2)), dot(&n1, &n2)) * 180.0) / std::f64::consts::PI)
    };
    let mut out = vec![];
    for (&(a, b), users) in edge_uses(m).iter() {
        let [t1, t2] = users[..] else { continue };
        if pairs.get(&t1) == Some(&t2) || (group(t1) != NO_GROUP && group(t1) == group(t2)) || !in_box(a) || !in_box(b) {
            continue;
        }
        if bend_of(t1, t2).is_some_and(|bend| bend > deg) {
            out.push([a, b]);
        }
    }
    if out.is_empty() {
        let place = within.as_ref().map_or(String::new(), |[lo, hi]| format!(" inside the box from {} to {}", at(lo), at(hi)));
        let larger = if within.is_some() { " or make the box larger" } else { "" };
        return Err(SohError::new(format!("{what}: no edge{place} bends more than {} degrees; lower sharperThanDeg{larger}", to_js_string(deg))));
    }
    Ok(out)
}

impl FromValue for EdgeSelector {
    /// With the argument's place for the edit's name: an op that names its part calls read_edge_selector.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_edge_selector(v, place)
    }
}
