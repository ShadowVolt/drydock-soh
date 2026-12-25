// SPDX-License-Identifier: MIT
//! Linked copies: parts that share one shape, each with its placement (companion/links.ts).

use super::given::{has_other_keys, id as id_of, list, number_after, nums, num_list, obj, record, Out};
use crate::geometry::rasterise::part_faces as own_mesh;
use crate::companion::drop::unlink_parts;
use crate::companion::LinkMember;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::Part;
use crate::geometry::rasterise::FUZZ;
use crate::js::json::Map;
use crate::js::jsnum::{js_max, to_js_string};
use crate::mesh::Uvs;
use crate::model::mat4::{determinant3, identity, invert_affine, multiply};
use crate::model::transform::transform_faces;
use crate::companion::{LinkGroup, Rec, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::map::JsSet;
use crate::mesh::Mesh;
use crate::model::edit::Edit;
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What carryLinked does: the faces each other member gets, and a note per group carried.
#[derive(Clone)]
pub struct Carry {
    pub replace: Vec<CarryReplace>,
    pub notes: Vec<String>,
}

#[derive(Clone)]
pub struct CarryReplace {
    pub id: PartId,
    pub faces: Arc<Mesh>,
}

/// Why `v` isn't a linked group (two or more members, no part twice, each { id, matrix }), or null when it is one.
pub fn link_group_problem(v: &Value) -> Option<String> {
    read(v).err()
}

/// `v` as a LinkGroup with fresh arrays, or null when it isn't one.
pub fn read_link_group(v: &Value) -> Option<LinkGroup> {
    read(v).ok()
}

/// The key of the group holding part `id`, or null.
pub fn group_key_of(links: &Arc<Rec<LinkGroup>>, id: PartId) -> Option<Text> {
    links.iter().find(|(_, g)| g.parts.iter().any(|p| p.id == id)).map(|(k, _)| k.clone())
}

/// `links` with the copies `copies` ({ id, m }: each made from part `source` moved by `m`) joined to `source`'s group, or to a new group of `source` and the copies when it has none, each copy taken out of any other group first.
pub fn link_copies(links: &Arc<Rec<LinkGroup>>, source: PartId, copies: &[(PartId, Mat4)]) -> Arc<Rec<LinkGroup>> {
    if copies.is_empty() {
        return links.clone();
    }
    let mut out = (*unlink_parts(links, &copies.iter().map(|c| c.0).collect())).clone();
    let held = out.iter().find(|(_, g)| g.parts.iter().any(|p| p.id == source)).map(|(k, g)| (k.clone(), g.clone()));
    let (key, mut group) = held.unwrap_or_else(|| (new_key(&out), LinkGroup { parts: vec![LinkMember { id: source, matrix: identity() }] }));
    let at = group.parts.iter().find(|p| p.id == source).map_or_else(identity, |p| p.matrix);
    group.parts.extend(copies.iter().map(|(id, m)| LinkMember { id: *id, matrix: multiply(m, &at) }));
    out.insert(key, group);
    Arc::new(out)
}

/// `links` with the members `ids` moved whole by `m`: each placement becomes m·(placement).
pub fn follow_links(links: &Arc<Rec<LinkGroup>>, ids: &[PartId], m: &Mat4) -> Arc<Rec<LinkGroup>> {
    let moved = |p: &LinkMember| ids.contains(&p.id);
    if !links.values().any(|g| g.parts.iter().any(moved)) {
        return links.clone();
    }
    let member = |p: &LinkMember| if moved(p) { LinkMember { id: p.id, matrix: multiply(m, &p.matrix) } } else { p.clone() };
    Arc::new(links.iter().map(|(k, g)| (k.clone(), LinkGroup { parts: g.parts.iter().map(member).collect() })).collect())
}

/// The Hull or Mesh parts linkCopies takes, as live symmetry does.
pub fn linkable(d: &Arc<Design>, id: PartId) -> bool {
    d.parts.held(id).is_some_and(|p| matches!(p.ty, HULL | MESH))
}

/// The faces to give the other members of each group in `groups` after edits took `before` to `after`: for each group a member of which the edits changed (its faces differ, it is held in both designs and was not moved whole), the ...
pub fn carry_linked(before: &Arc<Design>, after: &Arc<Design>, groups: &[LinkGroup], moved_whole: &MovedWhole) -> Result<Carry, SohError> {
    let (mut replace, mut notes) = (vec![], vec![]);
    for g in groups {
        let is_moved = |p: &LinkMember| match moved_whole {
            MovedWhole::All => true,
            MovedWhole::These(ids) => ids.has(&p.id),
        };
        let has_changed = |p: &&LinkMember| {
            let both = before.parts.held(p.id).zip(after.parts.held(p.id));
            !is_moved(p) && both.is_some_and(|(a, b)| a.rev != b.rev && !same_shape(a, b))
        };
        let changed: Vec<PartId> = g.parts.iter().filter(has_changed).map(|p| p.id).collect();
        let Some(src) = g.parts.iter().find(|p| changed.contains(&p.id)) else { continue };
        if let Some(p) = g.parts.iter().find(|p| is_moved(p)) {
            return Err(SohError::new(format!("part {} is a linked copy and this moves it whole while it changes the shape the copies share. Send the move in its own call.", p.id)));
        }
        let inv = invert_affine(&src.matrix)?;
        let Some(faces) = after.parts.held(src.id).and_then(|p| own_mesh(p)) else { continue };
        let (mut others, mut replaced) = (vec![], vec![]);
        for o in g.parts.iter().filter(|p| p.id != src.id) {
            let Some(now) = after.parts.held(o.id) else { continue };
            let carried = transform_faces(faces, &multiply(&o.matrix, &inv))?;
            if changed.contains(&o.id) && !own_mesh(now).is_some_and(|m| near_faces(m, &carried)) {
                replaced.push(o.id);
            }
            others.push(o.id);
            replace.push(CarryReplace { id: o.id, faces: carried });
        }
        if !others.is_empty() {
            notes.push(format!("linked {} {} of part {} changed with it", if others.len() == 1 { "copy" } else { "copies" }, list_ids(&others), src.id));
        }
        notes.extend(replaced.iter().map(|id| format!("part {id}'s own change was replaced by part {}'s: linked copies share one shape, so edit one of them at a time", src.id)));
    }
    Ok(Carry { replace, notes })
}

/// The parts `edits` move whole (WHOLE_MOVE_OPS), inside a withSymmetry too: 'all' for a move of the whole design.
pub fn moved_whole_by(edits: &[Edit]) -> MovedWhole {
    let mut out = JsSet::new();
    for e in edits {
        match e.moves_whole() {
            MovedWhole::All => return MovedWhole::All,
            MovedWhole::These(ids) => ids.iter().for_each(|id| {
                out.add(*id);
            }),
        }
    }
    MovedWhole::These(out)
}

/// The parts an edit moved whole, so their linked copies need no new faces.
#[derive(Clone)]
pub enum MovedWhole {
    All,
    These(JsSet<PartId>),
}

/// How far a matrix's last row may be from 0, 0, 0, 1.
pub(super) const ROW_TOL: f64 = 1e-9;

/// A 4x4 matrix that keeps a shape a shape: sixteen finite numbers ending 0, 0, 0, 1, with a determinant.
pub(super) fn placement(v: Option<&Value>) -> Option<Mat4> {
    let m = nums::<16>(v)?;
    let ends = m[12..].iter().zip([0.0, 0.0, 0.0, 1.0]).all(|(a, b)| (a - b).abs() <= ROW_TOL);
    let det = determinant3(&m);
    (ends && det != 0.0 && det.is_finite()).then_some(m)
}

/// The group, or why it isn't one.
fn read(v: &Value) -> Result<LinkGroup, String> {
    let what = || "linked copies are { parts: [{ id, matrix }, ...] }, two or more different parts".to_owned();
    let m = obj(v).filter(|m| !has_other_keys(m, &["parts"])).ok_or_else(what)?;
    let l = list(m.get("parts")).filter(|l| l.len() >= 2).ok_or_else(what)?;
    let mut parts: Vec<LinkMember> = vec![];
    for p in l {
        let p = obj(p).filter(|p| !has_other_keys(p, &["id", "matrix"])).ok_or_else(what)?;
        let id = id_of(p.get("id")).filter(|id| parts.iter().all(|q| q.id != *id)).ok_or_else(what)?;
        let matrix = placement(p.get("matrix")).ok_or("its matrix must be 16 finite numbers, a 4x4 matrix row by row ending 0, 0, 0, 1, that does not flatten")?;
        parts.push(LinkMember { id, matrix });
    }
    Ok(LinkGroup { parts })
}

pub(crate) fn write_link_group(g: &LinkGroup) -> Value {
    let one = |p: &LinkMember| Out::new().put("id", Value::Num(f64::from(p.id.0))).put("matrix", num_list(&p.matrix)).done();
    Out::new().put("parts", Value::List(g.parts.iter().map(one).collect())).done()
}

/// The groups as the file has them, with those that couldn't be used (`kept`) as they were read. A new group may have been given
/// the key of a kept one, of which the maker of a group knows nothing: the kept one then goes under a free key, as nothing else names it.
pub(super) fn written(links: &Rec<LinkGroup>, kept: Option<&Map>) -> Map {
    let mut out = record(None, links, write_link_group);
    let kept = kept.map(|k| k.iter().collect::<Vec<_>>()).unwrap_or_default();
    let number = |k: &Text| number_after(k.as_str()?, "link-");
    let mut most = out.iter().map(|(k, _)| k).chain(kept.iter().map(|x| x.0)).filter_map(number).fold(0.0, js_max);
    for (k, v) in kept {
        let taken = out.get_key(k).is_some();
        if taken {
            most += 1.0;
        }
        out.insert_key(if taken { format!("link-{}", to_js_string(most)).into() } else { k.clone() }, v.clone());
    }
    out
}

/// The next free key: link- and one more than the highest number.
fn new_key(links: &Rec<LinkGroup>) -> Text {
    let most = links.iter().filter_map(|(k, _)| number_after(k.as_str()?, "link-")).fold(0.0, js_max);
    format!("link-{}", to_js_string(most + 1.0)).into()
}

/// "1, 2 and 3".
pub fn list_ids(ids: &[PartId]) -> String {
    match ids {
        [] => String::new(),
        [one] => one.to_string(),
        [most @ .., last] => format!("{} and {last}", most.iter().map(PartId::to_string).collect::<Vec<_>>().join(", ")),
    }
}

fn same_shape(a: &Part, b: &Part) -> bool {
    match (own_mesh(a), own_mesh(b)) {
        (Some(a), Some(b)) => same_faces(a, b),
        (None, None) => true,
        (Some(m), None) | (None, Some(m)) => m.faces() == 0,
    }
}

/// Two meshes face by face: kinds, triangles, attributes, and what `corner` says of each corner.
fn alike(a: &Mesh, b: &Mesh, corner: impl Fn(u32) -> bool) -> bool {
    let faces = a.shape.topo == b.shape.topo && (0..a.faces()).all(|f| a.attr(f) == b.attr(f));
    faces && (0..a.corners_len() as u32).all(corner)
}

fn uv_at(m: &Mesh, c: u32) -> [f64; 2] {
    match &m.uv {
        Uvs::F32(u) => u.view().at(c).map(f64::from),
        Uvs::F64(u) => *u.view().at(c),
    }
}

/// Whether two meshes have the same faces: every number the same (0 and -0 too, and NaN and NaN), every byte, and which stored
/// faces are joined: a join on one linked copy is a change of the shape they share.
pub fn same_faces(a: &Mesh, b: &Mesh) -> bool {
    let same = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| x == y || x.is_nan() && y.is_nan());
    a.rev == b.rev
        || a.groups == b.groups
            && alike(a, b, |c| same(a.shape.pos.view().at(c), b.shape.pos.view().at(c)) && same(&uv_at(a, c), &uv_at(b, c)) && same(a.nrm.view().at(c), b.nrm.view().at(c)) && a.trailer(c) == b.trailer(c))
            && (0..a.faces()).all(|f| a.face_edges(f) == b.face_edges(f))
}

/// Whether two meshes are the same but for rounding.
fn near_faces(a: &Mesh, b: &Mesh) -> bool {
    let near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= FUZZ);
    a.groups == b.groups && alike(a, b, |c| near(a.shape.pos.view().at(c), b.shape.pos.view().at(c)) && near(&uv_at(a, c), &uv_at(b, c)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::text::{read, write};

    #[test]
    fn a_new_group_never_takes_the_place_of_one_that_is_kept() {
        let text = r#"{"drydock":1,"links":{"link-1":{"parts":"of a newer kind"}}}"#;
        let mut c = (*read(text, &Default::default()).companion).clone();
        c.links = link_copies(&c.links, PartId(3), &[(PartId(4), identity())]);
        let again = write(&c, None);
        assert!(again.contains("of a newer kind"), "{again}");
        let back = read(&again, &Default::default()).companion;
        assert_eq!((back.links.len(), back.unused.as_ref().unwrap().links.as_ref().unwrap().len()), (1, 1));
    }
}
