// SPDX-License-Identifier: MIT
//! What Drydock knows to belong to a part, so that a click takes them together: a hull's panel lines, and the set of a station, console or
//! turret (build/station_sets.rs). Nothing is guessed beyond these two. The TypeScript core never had it. Units are feet.
//!
//! **Panel lines** are the parts that follow a hull in every edit that moves it (hull/overlay_follow.rs), by the same rule: a Decal part or
//! one marked to follow, wherever it lies over a hull, and an unmarked Mesh part when all of it does. One marked never to follow belongs to
//! nothing. They stay parts of their own, as that is what lets them have another color depth. One part of lines may lie over several
//! hulls: it belongs to none of them alone, and `lines_on` says which of its faces are on which.
//!
//! A part is in one place only: what stands in a station's set isn't looked at as lines.

use crate::build::hull::overlay_follow::{attach_overlays, overlays_among, AttachOverlaysO, BoxArea};
use crate::build::station_sets::station_sets;
use crate::checks::report::box_of_faces;
use crate::companion::drop::solid_object;
use crate::companion::{Companion, OverlayMode};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DECAL, HULL, MESH};
use crate::format::parts::{Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::part_faces as own_mesh;
use crate::interior::kept::MeshKept;
use crate::mesh::Mesh;
use crate::model::index::Quick;
use crate::texture::uv::OVERLAY_GAP_FT;
use crate::vec3::{Bounds, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hasher;
use std::sync::Arc;

/// A part with parts that belong to it.
#[derive(Clone, PartialEq, Debug)]
pub struct Belonging {
    /// The hull, or the station, console or turret.
    pub part: PartId,
    /// The panel lines that lie on this hull alone, ascending.
    pub lines: Vec<PartId>,
    /// The rest of the station's set, ascending.
    pub set: Vec<PartId>,
}

/// Panel lines over more than one hull, and those hulls, ascending.
#[derive(Clone, PartialEq, Debug)]
pub struct SharedLines {
    pub part: PartId,
    pub hulls: Vec<PartId>,
}

/// By the part each belongs to, ascending; a part with nothing isn't listed.
#[derive(Clone, PartialEq, Debug)]
pub struct Belongings {
    pub of: Vec<Belonging>,
    pub shared: Vec<SharedLines>,
}

/// Faces of a part of panel lines: those that lie on the hulls asked about.
#[derive(Clone, PartialEq, Debug)]
pub struct LineFaces {
    pub part: PartId,
    pub faces: Vec<u32>,
    /// They are all it has.
    pub all: bool,
}

/// A part that goes along with another whenever that one is moved.
#[derive(Clone, PartialEq, Debug)]
pub struct CarriedBy {
    pub part: PartId,
    pub by: PartId,
}

/// The hull each face of a part of lines lies on; None for a face on none.
type Lying = Arc<Vec<Option<PartId>>>;

/// By the part's faces, the mark on it and the hulls near it: an edit elsewhere asks for nothing anew. More than a design has of lines.
static LYING: MeshKept<Option<Lying>> = MeshKept::new(20_000);

fn mark(c: &Companion, id: PartId) -> Option<OverlayMode> {
    c.surface.as_ref()?.overlays.as_ref()?.get(&id).copied()
}

/// The hulls that can have lines: every Hull part but one that is itself marked to follow another.
fn hulls_of(d: &Design, c: &Companion) -> Vec<Arc<Part>> {
    d.parts.iter().filter(|p| p.ty == HULL && mark(c, p.id) != Some(OverlayMode::Follow) && own_mesh(p).is_some_and(|m| m.faces() > 0)).cloned().collect()
}

/// The hulls part `p` lies on as panel lines, face by face; None when it is none.
fn lying(d: &Arc<Design>, c: &Arc<Companion>, p: &Part, hulls: &[Arc<Part>]) -> Result<Option<Lying>, SohError> {
    let mark = mark(c, p.id);
    let always = mark == Some(OverlayMode::Follow) || p.ty == DECAL;
    if mark == Some(OverlayMode::Never) || !always && p.ty != MESH {
        return Ok(None);
    }
    let Some((m, own)) = own_mesh(p).and_then(|m| Some((m, box_of_faces(m)?))) else { return Ok(None) };
    let near = |h: &&Arc<Part>| {
        let b = own_mesh(h).and_then(|m| box_of_faces(m));
        h.id != p.id && b.is_some_and(|b| (0..3).all(|k| b.min[k] - OVERLAY_GAP_FT <= own.max[k] && own.min[k] <= b.max[k] + OVERLAY_GAP_FT))
    };
    let near: Vec<&Arc<Part>> = hulls.iter().filter(near).collect();
    if near.is_empty() {
        return Ok(None);
    }
    let mut asked = Quick::default();
    asked.write_u64(u64::from(always));
    for h in &near {
        asked.write_u64(u64::from(h.id.0));
        asked.write_u64(h.rev.0);
    }
    LYING.get_or(m, asked.finish(), || {
        let ids: Vec<PartId> = near.iter().map(|h| h.id).collect();
        let within = BoxArea { lo: own.min, hi: own.max };
        let bound = attach_overlays(d, c, &ids, Some(&within), &AttachOverlaysO { only: Some(p.id), shown_only: true, ..Default::default() });
        Ok(by_face(m, always, bound.iter().map(|a| (m.corners(a.face).start + a.corner, a.host))))
    })
}

/// Each face's hull, by its corners': `bound` has one corner of each point that lies on a hull. None when none does, or, unless `always`,
/// when some point doesn't.
fn by_face(m: &Mesh, always: bool, bound: impl Iterator<Item = (u32, PartId)>) -> Option<Lying> {
    let pos = m.shape.pos.view();
    let mut points = Welder::new();
    let at: Vec<u32> = pos.iter().map(|v| points.id(v)).collect();
    let mut on: BTreeMap<u32, PartId> = BTreeMap::new();
    for (corner, hull) in bound {
        on.entry(at[corner as usize]).or_insert(hull);
    }
    if on.is_empty() || !always && on.len() < points.count() {
        return None;
    }
    let face = |f: u32| {
        let mut votes: BTreeMap<PartId, u32> = BTreeMap::new();
        m.corners(f).filter_map(|k| on.get(&at[k as usize])).for_each(|h| *votes.entry(*h).or_default() += 1);
        // Of as many corners on each, the lower number, so that the answer is always the same.
        votes.into_iter().max_by_key(|(h, n)| (*n, std::cmp::Reverse(*h))).map(|(h, _)| h)
    };
    Some(Arc::new((0..m.faces()).map(face).collect()))
}

/// What belongs to what in a design.
pub fn belongings(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Belongings, SohError> {
    let mut of: BTreeMap<PartId, Belonging> = BTreeMap::new();
    let mut taken: HashSet<PartId> = HashSet::new();
    let bare = |part| Belonging { part, lines: vec![], set: vec![] };
    for s in station_sets(d, Some(c))?.sets {
        let set: BTreeSet<PartId> = s.members.iter().copied().filter(|id| *id != s.station).collect();
        taken.extend(&set);
        if !set.is_empty() {
            of.entry(s.station).or_insert_with(|| bare(s.station)).set = set.into_iter().collect();
        }
    }
    let hulls = hulls_of(d, c);
    let mut shared = vec![];
    for p in d.parts.iter().filter(|p| !taken.contains(&p.id)) {
        let Some(faces) = lying(d, c, p, &hulls)? else { continue };
        let on: BTreeSet<PartId> = faces.iter().flatten().copied().collect();
        match (on.len(), on.first()) {
            (1, Some(hull)) => of.entry(*hull).or_insert_with(|| bare(*hull)).lines.push(p.id),
            (0, _) => {}
            _ => shared.push(SharedLines { part: p.id, hulls: on.into_iter().collect() }),
        }
    }
    let mut of: Vec<Belonging> = of.into_values().collect();
    of.iter_mut().for_each(|b| b.lines.sort_unstable());
    shared.sort_by_key(|s| s.part);
    Ok(Belongings { of, shared })
}

/// The panel lines on parts `ids`: of each part of lines, the faces that lie on one of them. For an edit that takes hulls away or copies
/// them. A part of lines that is among `ids` itself isn't listed.
pub fn lines_on(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<Vec<LineFaces>, SohError> {
    let hulls = hulls_of(d, c);
    let asked: HashSet<PartId> = ids.iter().copied().collect();
    if !hulls.iter().any(|h| asked.contains(&h.id)) {
        return Ok(vec![]);
    }
    let sets: HashSet<PartId> = station_sets(d, Some(c))?.sets.iter().flat_map(|s| s.members.clone()).collect();
    let mut out = vec![];
    for p in d.parts.iter().filter(|p| !asked.contains(&p.id) && !sets.contains(&p.id)) {
        let Some(on) = lying(d, c, p, &hulls)? else { continue };
        let faces: Vec<u32> = on.iter().enumerate().filter(|(_, h)| h.is_some_and(|h| asked.contains(&h))).map(|(f, _)| f as u32).collect();
        if faces.is_empty() {
            continue;
        }
        // A face on no hull goes with the last of the others.
        let all = on.iter().flatten().all(|h| asked.contains(h));
        out.push(LineFaces { part: p.id, faces, all });
    }
    out.sort_by_key(|x| x.part);
    Ok(out)
}

/// Panel lines on parts that are picked to be made into another: each part of lines some face of which lies on one of `ids`, with what
/// each of its faces lies on, ascending. A picked Mesh part has lines here by the rule a Hull part has them by.
///
/// Everywhere else hulls alone have lines, and that is on purpose: there every part of the ship would have to be held against every
/// other, and in a room a click on a wall panel would take the posters and signs on it along. Here the user has said which parts are meant.
pub fn lines_of_picked(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<Vec<(PartId, Vec<Option<PartId>>)>, SohError> {
    let picked: Vec<&Arc<Part>> = ids.iter().filter_map(|id| d.parts.held(*id)).collect();
    let mut hosts = hulls_of(d, c);
    let touch = |a: &Part, b: &Part| {
        let near = |a: &Bounds, b: &Bounds| (0..3).all(|k| a.min[k] - OVERLAY_GAP_FT <= b.max[k] && b.min[k] - OVERLAY_GAP_FT <= a.max[k]);
        let of = |p: &Part| own_mesh(p).and_then(|m| box_of_faces(m));
        of(a).zip(of(b)).is_some_and(|(a, b)| near(&a, &b))
    };
    let sets: HashSet<PartId> = station_sets(d, Some(c))?.sets.iter().flat_map(|s| s.members.clone()).collect();
    let can = |p: &&Arc<Part>| !ids.contains(&p.id) && !sets.contains(&p.id) && picked.iter().any(|q| touch(p, q));
    let lines: Vec<&Arc<Part>> = d.parts.iter().filter(can).collect();
    if picked.iter().any(|p| p.ty == MESH) {
        // Every Mesh part these may lie on, picked or not, or a decal over two of them would go whole with the picked one. None that lies on
        // something itself: lines hold no lines, and a decal over them is on what they are on.
        let mesh = |p: &&Arc<Part>| p.ty == MESH && mark(c, p.id) != Some(OverlayMode::Follow) && own_mesh(p).is_some_and(|m| m.faces() > 0);
        let near: Vec<Arc<Part>> = d.parts.iter().filter(mesh).filter(|p| ids.contains(&p.id) || lines.iter().any(|l| touch(l, p))).cloned().collect();
        let all: Vec<Arc<Part>> = hosts.iter().chain(&near).cloned().collect();
        for p in near {
            if lying(d, c, &p, &all)?.is_none() {
                hosts.push(p);
            }
        }
    }
    let mut out = vec![];
    for p in lines {
        let Some(on) = lying(d, c, p, &hosts)? else { continue };
        if on.iter().flatten().any(|h| ids.contains(h)) {
            out.push((p.id, on.to_vec()));
        }
    }
    out.sort_by_key(|x| x.0);
    Ok(out)
}

/// Of parts `ids`, those that an edit of another of them takes along by itself, each with the one at the end of that line: what lies on it
/// (hull/overlay_follow.rs), what is attached to it, what stops people at it, and the inner side of a window. For a step that turns each part
/// about a middle of its own: these go with that one, about its middle, or they would be turned twice.
pub fn carried_by(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<Vec<CarriedBy>, SohError> {
    let picked: HashSet<PartId> = ids.iter().copied().collect();
    let rooms = || c.rooms.iter().flat_map(|e| e.rooms.values());
    let attached = rooms().flat_map(|r| &r.uses).map(|u| (u.part, u.to));
    let stops = rooms().flat_map(|r| &r.parts).filter_map(|p| Some((p.part?, solid_object(p)?)));
    let panes = crate::interior::dim_fixes::panes(c).map(|(window, inner)| (inner, window));
    let mut by: HashMap<PartId, PartId> = HashMap::new();
    for (part, host) in attached.chain(stops).chain(panes).chain(overlays_among(d, c, ids)) {
        if part != host && picked.contains(&part) && picked.contains(&host) {
            by.entry(part).or_insert(host);
        }
    }
    let end = |id: PartId| {
        let mut way = vec![id];
        while let Some(next) = by.get(&way[way.len() - 1]) {
            // Two that lie on each other: the lower number, for both.
            if let Some(i) = way.iter().position(|x| x == next) {
                return way[i..].iter().copied().min().unwrap_or(id);
            }
            way.push(*next);
        }
        way[way.len() - 1]
    };
    let mut out: Vec<CarriedBy> = by.keys().map(|part| CarriedBy { part: *part, by: end(*part) }).filter(|x| x.part != x.by).collect();
    out.sort_by_key(|x| x.part);
    Ok(out)
}

// ------------------------------------------------------------------ parts that are there for volume alone

/// The boxes that an earlier Finalize added for hull volume, ascending: final copies written then are still read, and these are
/// hidden in them. The file has no place to say so, and a group name would be the game's to read, so they are known by how
/// they were made: a Hull part of six quads square to the axes, each side of it BOX_FACE_PAST_M past a whole meter. One that
/// somebody moved or reshaped is theirs from then on.
pub fn volume_parts(d: &Design) -> Vec<PartId> {
    let mut out: Vec<PartId> = d.parts.iter().filter(|p| p.ty == HULL && own_mesh(p).is_some_and(|m| is_volume_box(m))).map(|p| p.id).collect();
    out.sort_unstable();
    out
}

/// How far a box's faces stood past its outermost grid corners, in meters.
const BOX_FACE_PAST_M: f64 = 0.35;

/// How far off a whole meter a side may be: a file keeps its corners in 32 bits.
const OFF_GRID_M: f64 = 5e-4;

fn is_volume_box(m: &Mesh) -> bool {
    if m.faces() != 6 || m.shape.pos.view().iter().count() != 36 {
        return false;
    }
    let Some(b) = box_of_faces(m) else { return false };
    let whole = |v: f64| (v - v.round()).abs() <= OFF_GRID_M;
    let sides = (0..3).all(|k| b.max[k] - b.min[k] > FEET_PER_METER && whole(b.min[k] / FEET_PER_METER + BOX_FACE_PAST_M) && whole(b.max[k] / FEET_PER_METER - BOX_FACE_PAST_M));
    let at_a_corner = |v: &Vec3| (0..3).all(|k| (v[k] - b.min[k]).abs() < 1e-3 || (v[k] - b.max[k]).abs() < 1e-3);
    sides && m.shape.pos.view().iter().all(at_a_corner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::SurfaceEntry;
    use crate::format::build::box_faces;
    use crate::format::parts::PartBody;
    use crate::model::commands::transform_parts;
    use crate::model::mat4::translation;
    use crate::model::testing::{design, plain};

    fn boxed(id: u16, ty: u8, lo: Vec3, hi: Vec3) -> Arc<Part> {
        Arc::new(plain(id, ty, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }))
    }
    /// Two hulls side by side; a plate that hugs the first as a shell round its corner would, so that every point lies on it; one over both.
    fn marked(mode: OverlayMode, ids: &[u16]) -> Arc<Companion> {
        let marks = ids.iter().map(|id| (PartId(*id), mode)).collect();
        Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry { overlays: Some(Arc::new(marks)), ..SurfaceEntry::default() })), ..Companion::default() })
    }

    #[test]
    fn lines_belong_to_the_hull_they_lie_on_and_to_none_of_two() {
        let d = design(vec![
            boxed(1, HULL, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
            boxed(2, HULL, [10.0, 0.0, 0.0], [20.0, 10.0, 10.0]),
            boxed(3, MESH, [2.0, 2.0, 10.02], [4.0, 4.0, 10.05]),
            boxed(4, MESH, [8.0, 2.0, 10.02], [12.0, 4.0, 10.05]),
            boxed(5, MESH, [2.0, 2.0, 12.0], [4.0, 4.0, 13.0]),
        ]);
        let b = belongings(&d, &marked(OverlayMode::Follow, &[3, 4])).unwrap();
        assert_eq!(b.of, [Belonging { part: PartId(1), lines: vec![PartId(3)], set: vec![] }]);
        assert_eq!(b.shared, [SharedLines { part: PartId(4), hulls: vec![PartId(1), PartId(2)] }]);
        let on = lines_on(&d, &marked(OverlayMode::Follow, &[3, 4]), &[PartId(1), PartId(2)]).unwrap();
        assert_eq!(on.iter().map(|x| (x.part.0, x.all)).collect::<Vec<_>>(), [(3, true), (4, true)]);
        // "Never follow" takes them off the hull.
        let never = belongings(&d, &marked(OverlayMode::Never, &[3, 4])).unwrap();
        assert!(never.of.is_empty() && never.shared.is_empty());
    }

    #[test]
    fn what_lies_on_a_picked_part_goes_with_the_one_at_the_bottom() {
        let d = design(vec![
            boxed(1, HULL, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
            boxed(2, MESH, [2.0, 2.0, 10.0], [6.0, 6.0, 10.03]),
            boxed(3, MESH, [3.0, 3.0, 10.03], [4.0, 4.0, 10.06]),
            boxed(4, MESH, [2.0, 2.0, 12.0], [4.0, 4.0, 13.0]),
        ]);
        let c = marked(OverlayMode::Follow, &[2, 3]);
        let of = |ids: &[u16]| carried_by(&d, &c, &ids.iter().map(|x| PartId(*x)).collect::<Vec<_>>()).unwrap().iter().map(|x| (x.part.0, x.by.0)).collect::<Vec<_>>();
        assert_eq!(of(&[4, 3, 2, 1]), [(2, 1), (3, 1)]);
        // What it lies on isn't picked, so it goes by itself.
        assert_eq!(of(&[2, 4]), []);
    }

    #[test]
    fn a_box_made_for_volume_is_known_until_it_is_moved() {
        let d = design(vec![boxed(1, HULL, [0.0, 0.0, 0.0], [10.0, 10.0, 10.0])]);
        let at = |p: Vec3, past: f64| p.map(|v| (v + past) * FEET_PER_METER);
        let id = PartId(2);
        let made = boxed(id.0, HULL, at([-3.0, 2.0, 0.0], -BOX_FACE_PAST_M), at([4.0, 6.0, 2.0], BOX_FACE_PAST_M));
        let d = crate::model::commands::add_part(&d, &made).unwrap().0;
        assert_eq!(volume_parts(&d), [id]);
        let moved = transform_parts(&d, &[id], &translation(&[0.5, 0.0, 0.0])).unwrap().0;
        assert!(volume_parts(&moved).is_empty());
    }
}
