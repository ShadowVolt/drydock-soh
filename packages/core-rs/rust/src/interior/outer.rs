// SPDX-License-Identifier: MIT
//! What goes through the hull stays with it: a window, an opening, a door or an entrance to the outside, with the shaft lofted to the skin and the glass or the door in it. When a step
//! changed the shape of a hull they go through, they are made again at its end, and the old hole is healed.
//!
//! The opening's outline at the hull (`outer`) is kept among the link's fields that a version may not know (`RoomLink.extra`), so an older Drydock writes it back. Left out, it is
//! the same as at the room.
//!
//! **Older joints stay as they were.** Only one made, moved or given an outline since this is there keeps to the hull; it says so of itself (`keepsToHull`, kept the same way). One from
//! before may lie far behind a hull that nobody meant to be cut. Nor does a way go through another room: with one between, the hull is left alone.
//!
//! **A door stands in the skin,** and goes there again when the wall or the hull moved. Where Drydock put it along the axis is kept too (`leafAt`): one that somebody moved from there
//! stays where they want it.

use super::cuts::{close, whole_kept};
use super::extent::{grown, meets, part_bounds, room_bounds};
use super::given::Outline;
use super::keep::made_of;
use super::links::{as_cut, change_made, joint_of, rooms_of, wanted_of_link, Joint};
use super::make::{remake, Remake};
use super::leaf::held_at;
use super::openings::{at_z, cut_sheet, facets, middle2, skin_of, straight_corners, wall_is_whole, Facet, Opening, Sheet};
use super::passage::{out_line, Place};
use super::theirs::is_theirs;
use super::work::Work;
use crate::build::doorway::SIDE_REACH_FT;
use crate::build::hull::kernel::check_closed_solid;
use crate::build::rooms::list_mesh;
use crate::build::shapes::{faces_from_polygons, reverse_facing, MIN_EDGE_FT};
use crate::companion::room_look::with_key;
use crate::companion::rooms::{link_frame, read_corners};
use crate::companion::rooms_write::corners_value;
use crate::companion::{Companion, Corner, Extra, Gap, GapReason, LinkEnd, OwnedJob, RoomLink, RoomLinkKind, RoomRecord, RoomsEntry, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::{Part, PartBody, PartId};
use crate::geometry::voids::is_inside_faces;
use crate::js::jsmath::hypot2;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::change::merge_changes;
use crate::model::edit::{run, Cx, Done, Edit, Made, Op, State};
use crate::model::mat4::{apply_point, invert_affine, multiply, translation, Mat4};
use crate::model::state_parts::DOOR_CLOSED;
use crate::vec3::{box_of, dot, lerp, Bounds, Vec2, Vec3};
use crate::wire::Value;
use std::sync::Arc;

/// How far a joint to the outside looks for the hull along its axis.
pub const OUTER_REACH_FT: f64 = 120.0;

const OUTER: &str = "outer";
const KEEPS: &str = "keepsToHull";
const LEAF: &str = "leafAt";

/// The outline at the hull that somebody set, in the plane of the link's own; None where it is the same as at the room.
pub fn outer_set(l: &RoomLink) -> Option<Outline> {
    read_corners(l.extra.as_ref()?.get(OUTER), "a link's outer outline", 3).ok().map(Outline)
}

/// The link's fields with another outline at the hull; None: the same as at the room.
pub fn with_outer(extra: Extra, outer: Option<&Outline>) -> Extra {
    with_key(extra, OUTER, outer.map(|o| corners_value(&o.0)))
}

/// A link's fields with its outline at the hull as `corners` makes it: after a scale or a mirror, as its own outline.
pub(super) fn outer_by(l: RoomLink, corners: &dyn Fn(&[Corner]) -> Vec<Corner>) -> RoomLink {
    let l = with_fresh_leaf(l);
    match outer_set(&l) {
        Some(o) => RoomLink { extra: with_outer(l.extra.clone(), Some(&Outline(corners(&o.0)))), ..l },
        None => l,
    }
}

/// Whether a link is a way or a window to the outside that keeps to the hull: one made or set since there is such a thing.
pub(super) fn keeps_to_hull(l: &RoomLink) -> bool {
    could_keep(l) && !l.planned && (outer_set(l).is_some() || l.extra.as_ref().and_then(|x| x.get(KEEPS)) == Some(&Value::Bool(true)))
}

fn could_keep(l: &RoomLink) -> bool {
    matches!(l.kind, RoomLinkKind::Window | RoomLinkKind::Opening | RoomLinkKind::Door | RoomLinkKind::Entrance) && matches!(l.ends.get(1), Some(LinkEnd::Outside { .. })) && !is_theirs(l)
}

/// Has a link keep to the hull from now on, if it is one that can.
pub(super) fn with_keeping(mut l: RoomLink) -> RoomLink {
    if could_keep(&l) {
        l.extra = with_key(l.extra.take(), KEEPS, Some(Value::Bool(true)));
    }
    l
}

/// A link's outline at the hull, straight and counterclockwise.
fn outline_there(l: &RoomLink) -> Vec<Vec2> {
    let outline = outer_set(l).map_or_else(|| l.outline.clone(), |o| o.0);
    Opening { at: crate::model::mat4::identity(), outline }.straight()
}

// ------------------------------------------------------------------ the skin

/// The hulls a way to the outside may meet, whole: as they are without the holes Drydock keeps in them.
fn hulls_ahead(w: &Work, at: &Mat4, outline: &[Vec2]) -> Result<Vec<Arc<Mesh>>, SohError> {
    let ends: Vec<Vec3> = [at_z(outline, 0.5), at_z(outline, -OUTER_REACH_FT)].concat().iter().map(|p| apply_point(at, p)).collect();
    let Some(b) = box_of(&ends).map(|b| grown(&b, 1.0)) else { return Ok(vec![]) };
    let mut out = vec![];
    for p in w.design().parts.iter().filter(|p| p.ty == HULL) {
        let Some(p) = w.design().parts.held(p.id).filter(|h| h.rev == p.rev) else { continue };
        if part_bounds(p).is_some_and(|x| meets(&b, &x)) {
            out.extend(whole_kept(w, p.id)?);
        }
    }
    Ok(out)
}

/// A stretch of hull under an outline: its faces, in the ship, and the same as a sheet whose places along the axis are counted from `off`.
struct Skin {
    faces: Arc<Mesh>,
    sheet: Sheet,
    off: f64,
}

impl Skin {
    fn z(&self, p: &Vec2) -> f64 {
        self.sheet.at(p).map_or(0.0, |x| x.2) + self.off
    }
}

/// Where an axis through the middle of an outline goes through hull faces, from the room outward: how far, whether the face is seen from the room, and of which hull.
fn hits(hulls: &[Arc<Mesh>], inv: &Mat4, mid: &Vec2) -> Vec<(f64, bool, usize)> {
    // A small square: a face it covers less than a sliver of doesn't count (openings.rs `facets`).
    let small = [[mid[0] - 2e-3, mid[1] - 2e-3], [mid[0] + 2e-3, mid[1] - 2e-3], [mid[0] + 2e-3, mid[1] + 2e-3], [mid[0] - 2e-3, mid[1] + 2e-3]];
    let of = |(i, m): (usize, &Arc<Mesh>)| facets(m, inv, &small, &[-OUTER_REACH_FT, 0.25]).into_iter().map(move |f| ((f.z[0] + f.z[1]) / 2.0, f.up > 0.0, i)).collect::<Vec<_>>();
    let mut all: Vec<(f64, bool, usize)> = hulls.iter().enumerate().flat_map(of).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all
}

/// The stretch of hull round one of those places that hangs together under the outline, of the faces seen from that side.
fn stretch(hulls: &[Arc<Mesh>], inv: &Mat4, outline: &[Vec2], z: f64, inward: bool) -> Result<Option<Skin>, SohError> {
    let [lo, hi] = super::openings::box2(outline);
    let wide = [[lo[0] - 0.3, lo[1] - 0.3], [hi[0] + 0.3, lo[1] - 0.3], [hi[0] + 0.3, hi[1] + 0.3], [lo[0] - 0.3, hi[1] + 0.3]];
    // As steep as a face can be and still be cut.
    let deep = 5.0 * hypot2(hi[0] - lo[0], hi[1] - lo[1]);
    let from = crate::model::mat4::multiply(&crate::model::mat4::translation(&[0.0, 0.0, -z]), inv);
    let mut b = MeshBuilder::new(0, 0);
    let mut tris = vec![];
    for m in hulls {
        for f in facets(m, inv, &wide, &[z - deep, z + deep]).into_iter().filter(|f| (f.up > 0.0) == inward) {
            let n = b.copy_face(m, f.face);
            let pos = m.shape.pos.view();
            tris.extend(m.corners(f.face).step_by(3).map(|c| (n, [0, 1, 2].map(|k| apply_point(&from, pos.at(c + k))))));
        }
    }
    let Some(sheet) = Sheet::of(tris).and_then(|s| s.joined_at(&middle2(outline))) else { return Ok(None) };
    // The piece alone, or the glass would have what lies behind it as well.
    let all = b.finish(None);
    let mut b = MeshBuilder::new(0, 0);
    let mine: std::collections::BTreeSet<u32> = sheet.faces().collect();
    for f in &mine {
        b.copy_face(&all, *f);
    }
    Ok(Some(Skin { faces: b.finish(None), sheet, off: z }))
}

/// The hull's outer skin along the axis of an outline: the first face one comes out of with no other hull round it.
fn skin_ahead(hulls: &[Arc<Mesh>], at: &Mat4, outline: &[Vec2]) -> Result<Option<Skin>, SohError> {
    let inv = invert_affine(at)?;
    let mid = middle2(outline);
    for (z, inward, _) in hits(hulls, &inv, &mid) {
        if inward {
            continue;
        }
        let past = apply_point(at, &[mid[0], mid[1], z - 0.05]);
        let closed = |m: &Arc<Mesh>| check_closed_solid("the hull", m, "it").is_ok();
        if !hulls.iter().any(|m| is_inside_faces(m, &past) && closed(m)) {
            return stretch(hulls, &inv, outline, z, false);
        }
    }
    Ok(None)
}

/// Whether the first hull ahead stands off by itself, with open space before it, and isn't the hull that the room is in: the way out ends in that space, and doesn't go on through what else lies in
/// its line. A room may stand in a hull made of plates, a few feet behind them or many; then there are others beside it.
fn is_across_space(w: &Work, hulls: &[Arc<Mesh>], at: &Mat4, mid: &Vec2) -> Result<bool, SohError> {
    let inv = invert_affine(at)?;
    let all = hits(hulls, &inv, mid);
    let (into, out) = (all.iter().filter(|h| h.1).count(), all.iter().filter(|h| !h.1).count());
    if out > into || all.first().is_none_or(|h| h.0 > -SIDE_REACH_FT) {
        return Ok(false);
    }
    let every: Vec<Arc<Mesh>> = w.design().parts.iter().filter(|p| p.ty == HULL).filter_map(|p| list_mesh(p).cloned()).collect();
    // To both sides, up, down and back.
    let ways: [[Vec3; 3]; 5] = [
        [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
        [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
        [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
    ];
    let beside = ways.iter().filter(|[x, y, z]| {
        // Rows of the turn that takes the way to look along to -z: the place itself goes to the middle.
        let turn: Mat4 = [x[0], x[1], x[2], -dot(x, &[mid[0], mid[1], 0.0]), y[0], y[1], y[2], -dot(y, &[mid[0], mid[1], 0.0]), z[0], z[1], z[2], -dot(z, &[mid[0], mid[1], 0.0]), 0.0, 0.0, 0.0, 1.0];
        !hits(&every, &multiply(&turn, &inv), &[0.0, 0.0]).is_empty()
    });
    Ok(beside.count() < 3)
}

/// What a joint to the outside has before it.
struct Ahead {
    hulls: Vec<Arc<Mesh>>,
    /// The hull's skin, where the way to it is free.
    skin: Option<Skin>,
    /// Another room that stands between.
    room: Option<Text>,
}

fn ahead(w: &Work, l: &RoomLink, at: &Mat4) -> Result<Ahead, SohError> {
    let outline = outline_there(l);
    let hulls = hulls_ahead(w, at, &outline)?;
    let mut skin = skin_ahead(&hulls, at, &outline)?;
    // One that goes through a hull already stays as it is until it is moved.
    if skin.is_some() && made_of(l).cuts.is_empty() && is_across_space(w, &hulls, at, &middle2(&outline))? {
        skin = None;
    }
    let room = match &skin {
        Some(s) => room_between(w, l, at, s.z(&middle2(&outline)))?,
        None => None,
    };
    Ok(Ahead { hulls, skin: skin.filter(|_| room.is_none()), room })
}

/// The first other room whose walls, floor or ceiling a way out goes through before it comes to `far` along its axis.
fn room_between(w: &Work, l: &RoomLink, at: &Mat4, far: f64) -> Result<Option<Text>, SohError> {
    // What touches the wall from behind isn't in the way by that alone.
    const BEHIND_FT: f64 = 0.3;
    if far > -BEHIND_FT {
        return Ok(None);
    }
    let own = rooms_of(l);
    let lines = [outline_there(l), Opening { at: *at, outline: l.outline.clone() }.straight()];
    let ends: Vec<Vec3> = lines.iter().flat_map(|p| [at_z(p, -BEHIND_FT), at_z(p, far)].concat()).map(|p| apply_point(at, &p)).collect();
    let Some(b) = box_of(&ends) else { return Ok(None) };
    let inv = invert_affine(at)?;
    for (k, r) in w.rooms().rooms.iter().filter(|(k, _)| !own.contains(k)) {
        if !room_bounds(Some(w.design()), r).is_some_and(|x| meets(&b, &x)) {
            continue;
        }
        let walls = skin_of(w, r)?.faces;
        let here = crate::model::mat4::multiply(&inv, &r.frame);
        for line in &lines {
            if !facets(&walls, &here, line, &[far + 0.01, -BEHIND_FT]).is_empty() {
                return Ok(Some(k.clone()));
            }
        }
    }
    Ok(None)
}

/// Whether there is a hull out there for a joint that keeps to it, and no other room before it.
pub(super) fn has_skin(w: &Work, l: &RoomLink, at: &Mat4) -> Result<bool, SohError> {
    Ok(ahead(w, l, at)?.skin.is_some())
}

/// The room that keeps a joint from the hull it would go to.
pub(super) fn room_in_the_way(w: &Work, l: &RoomLink, at: &Mat4) -> Result<Option<Text>, SohError> {
    if keeps_to_hull(l) { Ok(ahead(w, l, at)?.room) } else { Ok(None) }
}

/// The way of a joint out through the hull, in the joint's own frame.
#[derive(Clone)]
pub(super) struct WayOut {
    /// Its outline at the hull: straight, counterclockwise.
    pub outline: Vec<Vec2>,
    /// The hull's skin along the axis, its nearest and its furthest.
    pub skin: Vec2,
    /// What the shaft ends at: the outline on the skin, or on the inner side of a hull with a thickness of its own, whose cut lines itself.
    pub rim: Vec<Vec3>,
}

/// The way out of a joint whose hull is far off, or whose outline there is another one than at the room. None for every other: a hull right behind the wall is lined as a wall is.
pub(super) fn way_out(w: &Work, l: &RoomLink, at: &Mat4, near: bool) -> Result<Option<WayOut>, SohError> {
    if !keeps_to_hull(l) || (near && outer_set(l).is_none()) {
        return Ok(None);
    }
    let outline = outline_there(l);
    let Ahead { hulls, skin: Some(skin), .. } = ahead(w, l, at)? else { return Ok(None) };
    let line = skin.sheet.bent(&outline);
    let z: Vec<f64> = line.iter().map(|p| skin.z(p)).chain([skin.z(&middle2(&outline))]).collect();
    let ends = z.iter().fold([f64::NEG_INFINITY, f64::INFINITY], |m, z| [m[0].max(*z), m[1].min(*z)]);
    // A closed hull that is entered on the way is cut as a solid.
    let inv = invert_affine(at)?;
    let entered = hits(&hulls, &inv, &middle2(&outline)).into_iter().find(|(z, inward, i)| *inward && *z > ends[1] && check_closed_solid("the hull", &hulls[*i], "it").is_ok());
    let inner = match entered {
        Some((z, ..)) => stretch(&hulls, &inv, &outline, z, true)?,
        None => None,
    };
    let to = inner.as_ref().unwrap_or(&skin);
    let rim = to.sheet.bent(&outline).iter().map(|p| [p[0], p[1], to.z(p)]).collect();
    Ok(Some(WayOut { outline, skin: ends, rim }))
}

// ------------------------------------------------------------------ the shaft

/// Where each corner of a line is on the outline it was drawn from, in sides of it (`by_side`) or as a share of its length.
fn along(base: &[Vec2], line: &[Vec2], by_side: bool) -> Vec<f64> {
    let n = base.len();
    let long: Vec<f64> = (0..n).map(|i| hypot2(base[(i + 1) % n][0] - base[i][0], base[(i + 1) % n][1] - base[i][1])).collect();
    let whole: f64 = long.iter().sum();
    let one = |p: &Vec2| {
        let mut best = (f64::INFINITY, 0.0);
        let mut before = 0.0;
        for i in 0..n {
            let (a, b) = (&base[i], &base[(i + 1) % n]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (long[i] * long[i]).max(1e-12)).clamp(0.0, 1.0);
            let far = hypot2(p[0] - a[0] - d[0] * t, p[1] - a[1] - d[1] * t);
            if far < best.0 - 1e-9 {
                best = (far, if by_side { (i as f64 + t) / n as f64 } else { (before + t * long[i]) / whole });
            }
            before += long[i];
        }
        if best.1 > 1.0 - 1e-9 { 0.0 } else { best.1 }
    };
    line.iter().map(one).collect()
}

/// The two ends of a shaft, corner for corner: `a` on the outline `of_a`, `b` on `of_b`. Outlines with as many corners go corner to corner, others by equal shares of their
/// length, from the two corners that lie the same way from their middles.
pub(super) fn lofted(a: &[Vec3], of_a: &[Vec2], b: &[Vec3], of_b: &[Vec2]) -> Vec<[Vec3; 2]> {
    let (n, m) = (of_a.len(), of_b.len());
    let from = |l: &[Vec2]| {
        let c = middle2(l);
        let r = l.iter().map(|p| hypot2(p[0] - c[0], p[1] - c[1])).fold(1e-9, f64::max);
        l.iter().map(|p| [(p[0] - c[0]) / r, (p[1] - c[1]) / r]).collect::<Vec<Vec2>>()
    };
    let (p, q) = (from(of_a), from(of_b));
    let apart = |k: usize| {
        let pairs = if n == m { n } else { 1 };
        (0..pairs).map(|i| hypot2(p[i][0] - q[(i + k) % m][0], p[i][1] - q[(i + k) % m][1])).sum::<f64>()
    };
    let turn = (1..m).fold(0, |x, k| if apart(k) < apart(x) - 1e-9 { k } else { x });
    let of_b: Vec<Vec2> = (0..m).map(|i| of_b[(i + turn) % m]).collect();
    let ring = |l: &[Vec3], base: &[Vec2]| -> Vec<(f64, Vec3)> {
        let at = along(base, &l.iter().map(|p| [p[0], p[1]]).collect::<Vec<_>>(), n == m);
        let mut out: Vec<(f64, Vec3)> = at.into_iter().zip(l.iter().copied()).collect();
        out.sort_by(|x, y| x.0.total_cmp(&y.0));
        out
    };
    let (a, b) = (ring(a, of_a), ring(b, &of_b));
    let on = |l: &[(f64, Vec3)], u: f64| -> Vec3 {
        let k = l.partition_point(|x| x.0 <= u + 1e-7);
        let (before, after) = (l[(k + l.len() - 1) % l.len()], l[k % l.len()]);
        let (from, to) = (if k == 0 { before.0 - 1.0 } else { before.0 }, if k == l.len() { after.0 + 1.0 } else { after.0 });
        if (u - from).abs() <= 1e-7 { before.1 } else { lerp(&before.1, &after.1, (u - from) / (to - from).max(1e-12)) }
    };
    let mut all: Vec<f64> = a.iter().chain(&b).map(|x| x.0).collect();
    all.sort_by(f64::total_cmp);
    all.dedup_by(|x, y| *x - *y < 1e-6);
    all.into_iter().map(|u| [on(&a, u), on(&b, u)]).collect()
}

/// The shaft from a room's wall to the hull, seen from inside it, in the joint's frame. None where the two touch.
pub(super) fn shaft(rim: &[Vec3], outline: &[Vec2], out: &WayOut) -> Result<Option<Arc<Mesh>>, SohError> {
    let pairs = lofted(rim, outline, &out.rim, &out.outline);
    let deep = |p: &[Vec3; 2]| p[0][2] - p[1][2] >= MIN_EDGE_FT;
    let far = |p: &Vec3, q: &Vec3| crate::vec3::distance(p, q) >= MIN_EDGE_FT;
    let mut polys = vec![];
    for (i, p) in pairs.iter().enumerate() {
        let q = &pairs[(i + 1) % pairs.len()];
        if deep(q) && far(&p[1], &q[1]) {
            polys.push(vec![p[1], q[1], q[0]]);
        }
        if deep(p) && far(&p[0], &q[0]) {
            polys.push(vec![p[1], if deep(q) { q[0] } else { q[1] }, p[0]]);
        }
    }
    if polys.is_empty() { Ok(None) } else { faces_from_polygons(&polys, Some("can't line the way to the hull")).map(|m| Some(reverse_facing(&m))) }
}

/// The outline of the way at a place along its axis: the hull's from the skin inward to where a hull of some thickness begins, and evenly from there to the room's.
pub(super) fn outline_at(j: &Joint, outline: &[Corner], out: &WayOut, z: f64) -> Vec<Corner> {
    let line = Opening { at: j.at, outline: outline.to_vec() }.straight();
    let near = j.rims[0].as_ref().map_or(0.0, |r| r.iter().map(|p| p[2]).sum::<f64>() / r.len() as f64);
    let far = out.rim.iter().map(|p| p[2]).sum::<f64>() / out.rim.len() as f64;
    if z <= far + 0.5 {
        return straight_corners(&out.outline);
    }
    if z >= near - 0.5 {
        return outline.to_vec();
    }
    let t = (near - z) / (near - far);
    straight_corners(&lofted(&at_z(&line, 0.0), &line, &at_z(&out.outline, 0.0), &out.outline).iter().map(|[a, b]| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]).collect::<Vec<_>>())
}

/// The glass of a window in the hull's skin, in the ship: what its outline cuts out of it, with a side to the room as well. None where there is no hull.
pub(super) fn glass_in_skin(w: &Work, l: &RoomLink, at: &Mat4) -> Result<Option<Arc<Mesh>>, SohError> {
    const THICK_FT: f64 = 0.02;
    let outline = outline_there(l);
    let Some(skin) = ahead(w, l, at)?.skin else { return Ok(None) };
    let inv = invert_affine(at)?;
    let found: Vec<Facet> = facets(&skin.faces, &inv, &outline, &[f64::NEG_INFINITY, f64::INFINITY]);
    let Some(cut) = cut_sheet(&skin.faces, at, &outline, &found)? else { return Ok(None) };
    let way = [at[2], at[6], at[10]].map(|x| x * THICK_FT);
    let inner = crate::model::transform::transform_faces(&reverse_facing(&cut.piece), &crate::model::mat4::translation(&way))?;
    let mut b = MeshBuilder::new(0, 0);
    b.copy_faces(&cut.piece, 0..cut.piece.faces());
    b.copy_faces(&inner, 0..inner.faces());
    Ok(Some(b.finish(None)))
}

// ------------------------------------------------------------------ the door

/// A place as the door in it has it: with the outline that is at the hull.
pub(super) fn at_hull(p: &Place) -> Place {
    Place { outline: out_line(p, false), ..p.clone() }
}

/// A link whose door was shaped just now: where it stands is noted when the link is made again.
pub(super) fn with_fresh_leaf(l: RoomLink) -> RoomLink {
    if l.extra.as_ref().is_some_and(|x| x.get(LEAF).is_some()) { RoomLink { extra: with_key(l.extra.clone(), LEAF, None), ..l } } else { l }
}

/// Has the door Drydock made for a way out stand in the hull as the wall and the hull are now. It rode with its room so far, which may have gone nearer the hull or farther from it.
pub(super) fn door_to_hull(w: &mut Work, key: &Text) -> Result<(), SohError> {
    const MOVED_FT: f64 = 0.01;
    const SAME_FT: f64 = 1e-6;
    let l = w.link(key)?;
    if !keeps_to_hull(&l) || l.gap.is_some() {
        return Ok(());
    }
    let Some(h) = made_of(&l).held.into_iter().find(|h| h.stop.is_none() && h.shaped) else { return Ok(()) };
    let j = joint_of(w, &l)?;
    let to = invert_affine(&j.at)?;
    let shut = w.design().parts.held(h.part).and_then(|p| if let PartBody::State(b) = &p.body { b.meshes.iter().find(|m| m.state == DOOR_CLOSED).map(|m| m.mesh.clone()) } else { None });
    let Some(shut) = shut else { return Ok(()) };
    let [back, front] = shut.shape.pos.view().iter().map(|p| apply_point(&to, p)[2]).fold([f64::INFINITY, f64::NEG_INFINITY], |m, z| [m[0].min(z), m[1].max(z)]);
    let is = (back + front) / 2.0;
    let was = l.extra.as_ref().and_then(|x| x.get(LEAF)).and_then(|v| if let Value::Num(x) = v { Some(*x) } else { None });
    if !is.is_finite() || was.is_some_and(|z| (z - is).abs() > MOVED_FT) {
        return Ok(());
    }
    let goes = super::leaf::middle_for(&j.walls, true, front - back);
    if (goes - is).abs() > SAME_FT {
        let way = [j.at[2], j.at[6], j.at[10]].map(|x| x * (goes - is));
        w.move_parts(&[h.part], &translation(&way))?;
        let now = held_at(w, h.part, &h.at, None, true).map(|x| super::keep::Held { more: h.more.clone(), ..x });
        change_made(w, key, |m| m.held.iter_mut().filter(|x| x.part == h.part && x.stop.is_none()).zip(now).for_each(|(x, now)| *x = now))?;
    }
    if was.is_none_or(|z| (z - goes).abs() > SAME_FT) {
        let l = w.link(key)?;
        w.set_link(key, RoomLink { extra: with_key(l.extra.clone(), LEAF, Some(Value::Num(goes))), ..(*l).clone() });
    }
    Ok(())
}

// ------------------------------------------------------------------ after the hull changed

/// The box round all the way a joint looks for the hull along.
fn way_box(e: &Arc<RoomsEntry>, l: &Arc<RoomLink>) -> Option<Bounds> {
    let at = link_frame(e, l)?;
    let line = outline_there(l);
    box_of(&[at_z(&line, 0.5), at_z(&line, -OUTER_REACH_FT)].concat().iter().map(|p| apply_point(&at, p)).collect::<Vec<Vec3>>())
}

/// The joints whose way goes through any of these parts: made again after the parts changed shape.
pub fn joints_through(c: &Companion, d: &Design, parts: &[PartId]) -> Vec<Text> {
    let Some(e) = &c.rooms else { return vec![] };
    let boxes: Vec<_> = parts.iter().filter_map(|id| part_bounds(d.parts.held(*id)?)).collect();
    let through = |l: &Arc<RoomLink>| {
        if made_of(l).cuts.iter().any(|x| parts.contains(&x.part)) {
            return true;
        }
        way_box(e, l).is_some_and(|b| boxes.iter().any(|x| meets(&b, x)))
    };
    e.links.iter().filter(|(_, l)| keeps_to_hull(l) && through(l)).map(|(k, _)| k.clone()).collect()
}

/// The skin as a joint meets it: how far off it is at places along its outline and in its middle, and whether its hole is there. None without a hull or without the joint.
fn met(w: &Work, key: &Text) -> Result<Option<Vec<f64>>, SohError> {
    let e = w.rooms();
    let Some(l) = e.links.get(key) else { return Ok(None) };
    let Some(at) = link_frame(&e, l) else { return Ok(None) };
    let line = outline_there(l);
    let Some(skin) = ahead(w, l, &at)?.skin else { return Ok(None) };
    let n = line.len();
    let mut out: Vec<f64> = (0..n).flat_map(|i| (0..4).map(move |k| (i, f64::from(k) / 4.0))).map(|(i, t)| [0, 1].map(|k| line[i][k] + (line[(i + 1) % n][k] - line[i][k]) * t)).map(|p| skin.z(&p)).collect();
    out.push(skin.z(&middle2(&line)));
    Ok(Some(out))
}

/// Whether a hull still has the hole of a joint in it: nothing of it is before the middle of the way.
fn is_open(w: &Work, key: &Text) -> Result<bool, SohError> {
    let l = w.link(key)?;
    let Some(at) = link_frame(&w.rooms(), &l) else { return Ok(true) };
    let line = outline_there(&l);
    let hulls: Vec<Arc<Mesh>> = made_of(&l).cuts.iter().filter_map(|c| w.design().parts.held(c.part)).filter(|p| p.ty == HULL).filter_map(|p| list_mesh(p).cloned()).collect();
    let far = ahead(w, &l, &at)?.skin.map_or(0.0, |s| s.z(&middle2(&line)));
    Ok(!hits(&hulls, &invert_affine(&at)?, &middle2(&line)).iter().any(|x| x.0 >= far - 0.01))
}

/// The end of a step: the joints through the hulls whose faces it changed are made again, as part of it (model/document.rs `with_followers`), and so are those that went elsewhere with
/// their room. `done` as it was where there are none.
pub fn follow_hull(before: &State, mut done: Done) -> Result<Done, SohError> {
    let (was, now) = (before.design(), done.state.design());
    let Some(e) = done.state.companion().rooms.clone().filter(|e| e.links.values().any(|l| keeps_to_hull(l))) else { return Ok(done) };
    if was.parts.same(&now.parts) || super::work::rooms_locked(done.state.companion()).is_some() {
        return Ok(done);
    }
    // Paint and settings are no change of shape.
    let same = |a: &Part, b: &Part| a.meshes().count() == b.meshes().count() && a.meshes().zip(b.meshes()).all(|(x, y)| Arc::ptr_eq(x, y) || x.shape.pos.view().iter().eq(y.shape.pos.view().iter()));
    let other = |id: PartId| match (was.parts.held(id), now.parts.held(id)) {
        (Some(a), Some(b)) => !Arc::ptr_eq(a, b) && !same(a, b),
        _ => true,
    };
    let mut parts: Vec<PartId> = now.parts.iter().filter(|p| p.ty == HULL && other(p.id)).map(|p| p.id).collect();
    parts.extend(was.parts.iter().filter(|p| p.ty == HULL && now.parts.held(p.id).is_none()).map(|p| p.id));
    let old = before.companion().rooms.clone().unwrap_or_default();
    let mut joints = if parts.is_empty() { vec![] } else { joints_through(done.state.companion(), now, &parts) };
    // A hull that is gone, or drew back, has no box there any more.
    let left = if parts.is_empty() { vec![] } else { joints_through(before.companion(), was, &parts) };
    for (k, l) in e.links.iter().filter(|(_, l)| keeps_to_hull(l)) {
        let Some(m) = old.links.get(k).filter(|_| !joints.contains(k)) else { continue };
        if left.contains(k) || link_frame(&old, m) != link_frame(&e, l) {
            joints.push(k.clone());
        }
    }
    // A room that came into the way, moved in it or left it.
    let mut stood: Vec<Bounds> = vec![];
    for (k, r) in e.rooms.iter().chain(old.rooms.iter()) {
        let shape = |x: &Arc<RoomRecord>, y: &Arc<RoomRecord>| Arc::ptr_eq(x, y) || (x.frame == y.frame && x.seen == y.seen);
        if !matches!((old.rooms.get(k), e.rooms.get(k)), (Some(x), Some(y)) if shape(x, y)) {
            stood.extend(room_bounds(Some(if e.rooms.get(k).is_some_and(|x| Arc::ptr_eq(x, r)) { now } else { was }), r));
        }
    }
    for (k, l) in e.links.iter().filter(|(k, l)| !stood.is_empty() && keeps_to_hull(l) && !joints.contains(k)).map(|(k, l)| (k.clone(), l)).collect::<Vec<_>>() {
        if way_box(&e, l).is_some_and(|b| stood.iter().any(|x| meets(&b, x))) {
            joints.push(k);
        }
    }
    joints.retain(|k| old.links.get(k).is_some());
    if joints.is_empty() {
        return Ok(done);
    }
    let (a, b) = (Work::reading(before)?, Work::reading(&done.state)?);
    // One whose hole went along with its wall, away from before it (holes_follow.rs).
    let astray = |k: &Text, l: &Arc<RoomLink>| {
        let had = old.links.get(k).map_or_else(Vec::new, |l| made_of(l).cuts);
        let at = link_frame(&b.rooms(), l);
        made_of(l).cuts.iter().any(|c| had.iter().any(|h| h.part == c.part && !as_cut(&h.at, &c.at)) && at.is_some_and(|at| !as_cut(&at, &c.at)))
    };
    let mut changed = vec![];
    for k in joints {
        const SAME_FT: f64 = 1e-5;
        let l = b.link(&k)?;
        let alike = match (met(&a, &k)?, met(&b, &k)?) {
            (Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(&y).all(|(p, q)| (p - q).abs() < SAME_FT) && l.gap.is_none() && is_open(&b, &k)?,
            // None before and none now: it never had a hull, or is a gap for it already.
            (None, None) => true,
            _ => false,
        };
        if !alike || astray(&k, &l) {
            changed.push(k);
        }
    }
    if changed.is_empty() {
        return Ok(done);
    }
    match run(&Edit::internal(Arc::new(KeepToHull { links: changed })), &done.state, &mut Cx::default()) {
        Ok(x) => {
            done.told = merge_changes(&done.told, &x.told);
            done.state = x.state;
            done.removed_here.extend(x.removed_here);
            done.motions.extend(x.motions);
        }
        Err(why) => done.told.notes.push(format!("What goes through the hull there couldn't be made again: {}", why.message.trim_end_matches(" Nothing was changed."))),
    }
    Ok(done)
}

/// Makes joints to the outside again on the hull as it is now: the hole, the shaft and the glass.
struct KeepToHull {
    links: Vec<Text>,
}

impl Op for KeepToHull {
    fn label(&self) -> String {
        "Keep to the hull".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let mut rooms: Vec<Text> = vec![];
        let mut apart: Vec<(&Text, String)> = vec![];
        for key in &self.links {
            for c in made_of(&*w.link(key)?).cuts {
                let p = w.design().parts.held(c.part).and_then(|p| list_mesh(p)).cloned();
                // A tool that made the hull anew has closed it already.
                if !close(&mut w, key, c.part)? && p.is_some_and(|m| !wall_is_whole(&m, &c.at, &c.rim, &c.range).unwrap_or(true)) {
                    w.note(format!("The hole in part {} was changed since it was cut, so it stays as it is.", c.part));
                }
            }
            change_made(&mut w, key, |m| m.cuts.clear())?;
            let l = w.link(key)?;
            let Some(at) = link_frame(&w.rooms(), &l) else { continue };
            if l.gap.is_none() && !has_skin(&w, &l, &at)? {
                let room = room_in_the_way(&w, &l, &at)?;
                let why = if room.is_some() { GapReason::ThroughRoom } else { GapReason::NoWall };
                w.set_link(key, RoomLink { gap: Some(Gap { why, at: Opening { at, outline: l.outline.clone() }.middle() }), ..(*l).clone() });
                let what = match l.kind {
                    RoomLinkKind::Window => "window",
                    RoomLinkKind::Door => "door",
                    RoomLinkKind::Entrance => "entrance",
                    _ => "opening",
                };
                let of = rooms_of(&l).first().map_or_else(|| key.to_string(), |r| super::links::room_name(&w, r));
                apart.push((key, match room {
                    Some(r) => format!("The {what} of {of} to the outside is a gap now: {} is in the way. It is joined again once the way is free.", super::links::room_name(&w, &r)),
                    None => format!("The {what} of {of} to the outside is a gap now: {NO_HULL}. It is joined again once there is."),
                }));
            }
            rooms_of(&l).into_iter().filter(|r| w.room(r).is_ok()).for_each(|r| if !rooms.contains(&r) { rooms.push(r) });
        }
        remake(&mut w, &Remake { quiet: rooms.clone(), rooms, links: self.links.clone(), ..Remake::default() })?;
        for key in &self.links {
            fresh_glass(&mut w, key)?;
        }
        // Said of what is still apart: a wall that only came nearer has its door in it again by now.
        for (key, note) in apart {
            if w.link(key)?.gap.is_some() {
                w.note(note);
            }
        }
        Ok(w.finish(before))
    }
}

/// Why a joint to the outside is a gap.
pub(super) const NO_HULL: &str = "there is no hull out there any more";

/// A window's glass laid in the skin again. Glass that somebody changed stays theirs.
fn fresh_glass(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let l = w.link(key)?;
    if l.kind != RoomLinkKind::Window || l.gap.is_some() {
        return Ok(());
    }
    let j = joint_of(w, &l)?;
    let Some(glass) = super::links::glass_anew(w, &l, &j)? else { return Ok(()) };
    let mut all = wanted_of_link(w, key)?;
    all.retain(|x| x.job == OwnedJob::Lining);
    all.iter_mut().filter(|x| x.key == "glass").for_each(|x| x.faces = Some(glass.clone()));
    w.rebuild_jobs(key, &[OwnedJob::Lining], &all, &[])?;
    Ok(())
}
