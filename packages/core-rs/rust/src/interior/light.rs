// SPDX-License-Identifier: MIT
//! Light areas: some of a room's pieces with a group, a Room part and a walked part of their own, since a
//! person takes the light of the walked part they stand in.

use super::costs::PATCH_OVERLAP_FT;
use super::extent::walked_space;
use super::gravity::Together;
use super::shape::{pieces_of, straight_outline, Shell, ROUND_WALL_FT};
use super::solid::{inside, Build, Solid};
use super::surfaces::plain_surfaces;
use crate::build::room_owned::WantedPart;
use crate::build::new_part::void_faces;
use crate::build::rooms::{group_text, settings};
use crate::build::shapes::faces_from_polygons;
use crate::companion::{Ceiling, Companion, FixBox, InteriorLight, LightArea, LightFixKind, OwnedJob, Piece, RoomRecord, RoomSurfaces, Space, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{ROOM, ROOM_VOID};
use crate::format::units::FEET_PER_METER;
use crate::js::jsmath::hypot2;
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, multiply};
use crate::model::settings::SettingValue;
use crate::model::state_parts::G_ARTIFICIAL;
use crate::vec3::{area_twice, dot, scale, Vec2, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

/// How far one light area's walked part reaches into its neighbor's.
pub const LIGHT_OVERLAP_FT: f64 = 0.3 * FEET_PER_METER;

/// How far below its floor and over its ceiling a named piece reaches, where another area's piece is over or under it.
const STORY_FT: f64 = 0.1;
/// The longest way a border goes round a seat and its last path joint.
const MOST_DETOUR_FT: f64 = 12.0;

/// The shells of each light area, by its place in the room's `light`: the first has what the others don't name. One entry when
/// the room has one light. Borders give way to `together` as patches' do.
pub fn cut_to_lights(r: &Arc<RoomRecord>, shells: &[Shell], together: &[Together]) -> Result<Vec<(usize, Vec<Shell>)>, SohError> {
    let boxes: Vec<&[FixBox]> = r.light.iter().map(|l| l.fix.as_ref().filter(|f| f.kind == LightFixKind::Seat).map_or(&[][..], |f| &f.boxes)).collect();
    share_out(r, shells, &r.light.iter().map(|l| l.pieces.as_deref()).collect::<Vec<_>>(), &boxes, LIGHT_OVERLAP_FT / 2.0, together)
}

/// The same by the room's `gravity`.
pub(super) fn cut_to_areas(r: &Arc<RoomRecord>, shells: &[Shell], together: &[Together]) -> Result<Vec<(usize, Vec<Shell>)>, SohError> {
    share_out(r, shells, &r.gravity.iter().map(|g| g.pieces.as_deref()).collect::<Vec<_>>(), &[], PATCH_OVERLAP_FT, together)
}

/// Some floor of a named area, from above: its outline, grown or drawn in, and between which heights when that matters.
struct Plot {
    outline: Vec<Vec2>,
    /// The planes under and over it, normals outward, each with its distance.
    low_high: Option<[(Vec3, f64); 2]>,
    /// In place of an outline: the planes a box of a fix lies between, normals outward.
    planes: Vec<(Vec3, f64)>,
}

impl Plot {
    fn holds(&self, p: &Vec3) -> bool {
        if !self.planes.is_empty() {
            return self.planes.iter().all(|(n, d)| dot(p, n) <= *d);
        }
        let n = self.outline.len() as u32;
        let sides: Vec<[u32; 2]> = (0..n).map(|i| [i, (i + 1) % n]).collect();
        inside(&[p[0], p[1]], &self.outline, &sides) && self.low_high.iter().flatten().all(|(n, d)| dot(p, n) <= *d)
    }
}

/// An outline with every side moved out by `by` feet, in when it is less than 0; counterclockwise.
fn moved_out(outline: &[Vec2], by: f64) -> Vec<Vec2> {
    let mut p: Vec<Vec2> = vec![];
    for q in outline {
        if p.last().is_none_or(|l| hypot2(l[0] - q[0], l[1] - q[1]) > 1e-6) {
            p.push(*q);
        }
    }
    if area_twice(&p) < 0.0 {
        p.reverse();
    }
    let n = p.len();
    let out = |i: usize| -> Vec2 {
        let d = [p[(i + 1) % n][0] - p[i][0], p[(i + 1) % n][1] - p[i][1]];
        let l = hypot2(d[0], d[1]).max(1e-9);
        [d[1] / l, -d[0] / l]
    };
    (0..n)
        .map(|i| {
            let (a, b) = (out((i + n - 1) % n), out(i));
            // The corner's share: both sides stand `by` out from it.
            let k = by / (1.0 + a[0] * b[0] + a[1] * b[1]).max(0.2);
            [p[i][0] + (a[0] + b[0]) * k, p[i][1] + (a[1] + b[1]) * k]
        })
        .collect()
}

fn plot(p: &Piece, by: f64, stacked: bool, lap: f64) -> Plot {
    let up = |z: f64, x: f64, y: f64, s: f64, out: f64| (scale(&[-x, -y, 1.0], s), s * z + out);
    let c = match p.ceiling {
        Ceiling::Slope(s) => up(s.z, s.x, s.y, 1.0, STORY_FT + lap),
        Ceiling::Dome { z, rise } => up(z + rise, 0.0, 0.0, 1.0, STORY_FT + lap),
    };
    let f = up(p.floor.z, p.floor.x, p.floor.y, -1.0, STORY_FT + lap);
    Plot { outline: moved_out(&straight_outline(&p.outline, ROUND_WALL_FT).0, by), low_high: stacked.then_some([f, c]), planes: vec![] }
}

/// A fix's box: its four sides out by `by`, its top and bottom by `lap`.
fn plot_of_box(b: &FixBox, by: f64, lap: f64) -> Plot {
    let at = [b.at[3], b.at[7], b.at[11]];
    let side = |k: usize, s: f64| -> (Vec3, f64) {
        let n = scale(&[b.at[k], b.at[4 + k], b.at[8 + k]], s);
        (n, dot(&n, &at) + b.size[k] / 2.0 + if k == 2 { lap } else { by })
    };
    Plot { outline: vec![], low_high: None, planes: (0..3).flat_map(|k| [side(k, 1.0), side(k, -1.0)]).collect() }
}

/// What some named pieces take of the room, or what they leave: cut along their borders, and put together again on each side.
fn share_out(r: &Arc<RoomRecord>, shells: &[Shell], areas: &[Option<&[Text]>], fixes: &[&[FixBox]], by: f64, together: &[Together]) -> Result<Vec<(usize, Vec<Shell>)>, SohError> {
    let pieces = walked_space(r).map_or(&[][..], pieces_of);
    let named = |i: usize| -> Vec<&Piece> { areas[i].iter().flat_map(|a| a.iter()).filter_map(|id| pieces.iter().find(|p| p.id == *id)).collect() };
    if areas.len() <= 1 || (pieces.is_empty() && fixes.iter().all(|b| b.is_empty())) {
        return Ok(vec![(0, shells.to_vec())]);
    }
    let boxes = |p: &Piece| straight_outline(&p.outline, 1.0).0.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |b, q| [[b[0][0].min(q[0]), b[0][1].min(q[1])], [b[1][0].max(q[0]), b[1][1].max(q[1])]]);
    let of: Vec<Vec<&Piece>> = (0..areas.len()).map(|i| if i == 0 { vec![] } else { named(i) }).collect();
    // Whether a piece of another area is over or under this one.
    let stacked = |p: &Piece, area: usize| {
        let a = boxes(p);
        pieces.iter().filter(|q| q.id != p.id && !of[area].iter().any(|o| o.id == q.id)).any(|q| {
            let b = boxes(q);
            (0..2).all(|k| a[0][k] < b[1][k] - 0.1 && b[0][k] < a[1][k] - 0.1)
        })
    };
    let plots = |area: usize, by: f64, lap: f64| -> Vec<Plot> { of[area].iter().map(|p| plot(p, by, stacked(p, area), lap)).chain(fixes.get(area).into_iter().flat_map(|b| b.iter()).map(|b| plot_of_box(b, by, lap))).collect() };
    let area_of = |p: &Vec3| (1..areas.len()).find(|i| plots(*i, 0.0, 0.0).iter().any(|q| q.holds(p))).unwrap_or(0);
    // Where a border runs between two places that belong together, the first one's area takes in the second.
    let mut detours: Vec<(usize, [Vec2; 4])> = vec![];
    for t in together {
        let a = area_of(&t.at);
        let d = [t.with[0] - t.at[0], t.with[1] - t.at[1]];
        let l = hypot2(d[0], d[1]);
        if a == area_of(&t.with) || !(1e-6..=MOST_DETOUR_FT).contains(&l) {
            continue;
        }
        let u = [d[0] / l * 1.5, d[1] / l * 1.5];
        let (p, q) = (t.at, t.with);
        detours.push((a, [[p[0] - u[0] + u[1], p[1] - u[1] - u[0]], [q[0] + u[0] + u[1], q[1] + u[1] - u[0]], [q[0] + u[0] - u[1], q[1] + u[1] + u[0]], [p[0] - u[0] - u[1], p[1] - u[1] + u[0]]]));
    }
    let detour = |area: usize, own: bool| -> Vec<Plot> {
        let some = detours.iter().filter(|d| (d.0 == area) == own);
        some.map(|d| Plot { outline: moved_out(&d.1, if own { by } else { -by }), low_high: None, planes: vec![] }).collect()
    };

    let mut out = vec![];
    for area in 0..areas.len() {
        // What it takes, grown; what the others take of it, drawn in. A piece named twice is the first area's.
        let takes: Vec<Plot> = plots(area, by, 0.0);
        let gives: Vec<Plot> = (1..if area == 0 { areas.len() } else { area }).flat_map(|i| plots(i, -by, -PATCH_OVERLAP_FT)).collect();
        let (more, less) = (detour(area, true), detour(area, false));
        if area > 0 && takes.is_empty() && more.is_empty() {
            out.push((area, vec![]));
            continue;
        }
        let here = |p: &Vec3| (more.iter().any(|q| q.holds(p)) || area == 0 || takes.iter().any(|q| q.holds(p))) && !less.iter().any(|q| q.holds(p)) && (!gives.iter().any(|q| q.holds(p)) || more.iter().any(|q| q.holds(p)));
        let planes = borders(&[&takes, &gives, &more, &less], &here);
        let mut mine: Vec<Shell> = vec![];
        for s in shells {
            let whole = Solid::of_mesh(&s.faces);
            let some: Vec<Solid> = glued(&whole, &planes, &here)?.separate().into_iter().filter(|x| x.volume() > 0.5).collect();
            for (i, x) in some.iter().enumerate() {
                let key = if i == 0 { s.key.clone() } else { format!("{}.{}", s.key, i + 1) };
                mine.push(Shell { key, faces: x.mesh("the walkable space")? });
            }
        }
        out.push((area, mine));
    }
    Ok(out)
}

/// The planes a border runs along: each side of the plots across which `here` changes somewhere.
fn borders(all: &[&Vec<Plot>], here: &dyn Fn(&Vec3) -> bool) -> Vec<(Vec3, f64)> {
    let mut out: Vec<(Vec3, f64)> = vec![];
    let mut put = |n: Vec3, d: f64| {
        let same = |o: &(Vec3, f64)| (dot(&o.0, &n).abs() > 1.0 - 1e-12) && (o.1 - d * dot(&o.0, &n).signum()).abs() < 1e-6;
        if !out.iter().any(same) {
            out.push((n, d));
        }
    };
    for p in all.iter().flat_map(|l| l.iter()) {
        p.planes.iter().for_each(|(n, d)| put(*n, *d));
        // A place in every story it has to do with.
        let zs: Vec<f64> = match &p.low_high {
            None => vec![0.0],
            Some([f, c]) => {
                let at = |q: &(Vec3, f64), o: &Vec2| (q.1 - q.0[0] * o[0] - q.0[1] * o[1]) / q.0[2];
                p.outline.first().map_or(vec![], |o| vec![(at(f, o) + at(c, o)) / 2.0])
            }
        };
        let n = p.outline.len();
        for i in 0..n {
            let (a, b) = (&p.outline[i], &p.outline[(i + 1) % n]);
            let l = hypot2(b[0] - a[0], b[1] - a[1]);
            if l < 1e-6 {
                continue;
            }
            let o = [(b[1] - a[1]) / l, -(b[0] - a[0]) / l];
            let steps = l.ceil().clamp(2.0, 200.0);
            let changes = (0..steps as usize).any(|k| {
                let t = (k as f64 + 0.5) / steps;
                let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                zs.iter().any(|z| here(&[q[0] + o[0] * 1e-3, q[1] + o[1] * 1e-3, *z]) != here(&[q[0] - o[0] * 1e-3, q[1] - o[1] * 1e-3, *z]))
            });
            if changes {
                put([o[0], o[1], 0.0], o[0] * a[0] + o[1] * a[1]);
            }
        }
        for (n, d) in p.low_high.iter().flatten() {
            let l = crate::vec3::length(n);
            put(scale(n, 1.0 / l), d / l);
        }
    }
    out
}

/// What of a solid is `here`: cut by all the planes, the cells that are kept put together again without the cuts between them.
fn glued(s: &Solid, planes: &[(Vec3, f64)], here: &dyn Fn(&Vec3) -> bool) -> Result<Solid, SohError> {
    let mut cells = vec![s.clone()];
    for (n, d) in planes {
        let mut next = Vec::with_capacity(cells.len() + 4);
        for c in cells {
            for part in [c.clip(n, *d)?, c.clip(&scale(n, -1.0), -d)?] {
                if !part.is_empty() {
                    next.push(part);
                }
            }
        }
        cells = next;
    }
    let mut b = Build::default();
    for c in &cells {
        // A place inside: a little in from the middle of a face.
        let Some(mid) = c.faces.iter().map(|f| c.middle_of(f, -1e-3)).find(|p| c.holds(p)) else { continue };
        if !here(&mid) {
            continue;
        }
        for f in &c.faces {
            let ring: Vec<Vec3> = f.ring.iter().map(|i| c.at[*i as usize]).collect();
            let cut = planes.iter().any(|(n, d)| dot(&f.n, n).abs() > 1.0 - 1e-9 && (dot(&ring[0], n) - d).abs() < 1e-5);
            let on = c.middle_of(f, 1e-3);
            // A cut with the same space beyond it isn't a wall.
            if !(cut && here(&on) && s.holds(&on)) {
                b.add(&ring);
            }
        }
    }
    Ok(b.done())
}

/// Whether an area of a room has plain surfaces, which carry its light.
fn has_surfaces(r: &RoomRecord, l: &LightArea) -> bool {
    let s = &r.surfaces;
    let shaped = !pieces_of(&r.seen).is_empty() || matches!(r.seen, Space::Run(_) | Space::Body(_));
    shaped && (s.floor || s.walls || s.ceiling) && l.pieces.as_ref().is_none_or(|p| !p.is_empty())
}

/// The Room parts that only carry a light: an area with no pieces (I2's), and an area whose group another room's Room part
/// doesn't carry already. One Room part a group in the whole ship.
pub fn light_carriers(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let Some((e, r)) = c.rooms.as_ref().and_then(|e| Some((e, e.rooms.get(key)?))) else { return Ok(vec![]) };
    // Parts some room's record keeps as nothing but a light: whether they are needed is asked here.
    let ours: HashSet<_> = e.rooms.iter().flat_map(|(_, r)| r.parts.iter()).filter(|p| p.job == OwnedJob::Light).filter_map(|p| p.part).collect();
    let mut out = vec![];
    for (i, l) in r.light.iter().enumerate() {
        if has_surfaces(r, l) {
            continue;
        }
        if let Some(f) = l.fix.as_ref().filter(|f| f.kind == LightFixKind::Window) {
            out.extend(f.boxes.first().map(|b| window_carrier(r, l, b)).transpose()?);
            continue;
        }
        let mut before = r.light[..i].iter().any(|o| o.group == l.group);
        let mut mine = false;
        for (k, o) in e.rooms.iter() {
            mine = mine || k == key;
            // A room with walls carries it; else the first room that has the group.
            before = before || o.light.iter().any(|x| x.group == l.group && (has_surfaces(o, x) || !mine));
        }
        let group = l.group.to_string();
        let others = || d.parts.iter().any(|p| p.ty == ROOM && !ours.contains(&p.id) && group_text(p) == group && !r.parts.iter().any(|o| o.part == Some(p.id)));
        if before || others() {
            continue;
        }
        let light = match l.light {
            InteriorLight::Dark => 0.0,
            InteriorLight::Bright => 1.0,
            InteriorLight::Dim => 2.0,
        };
        let bare = Arc::new(RoomRecord { surfaces: RoomSurfaces { floor: false, walls: false, ceiling: false }, ..(**r).clone() });
        let settings = settings([("light", SettingValue::Num(light)), ("sunlit", SettingValue::Bool(l.sunlit))]);
        out.push(WantedPart { job: OwnedJob::Light, key: format!("light a{}", i + 1), ty: ROOM, faces: Some(plain_surfaces(&bare)?.faces), ends: None, facing: None, group, settings, surfaces: None });
    }
    Ok(out)
}

/// The sealed walked space that gives a window's own group a light: a group has one when a room void has its name, and it is Bright when no
/// Room part does (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14103-14112;
/// src/lib/data/designs/auscparts.cpp:6279-6296).
fn window_carrier(r: &RoomRecord, l: &LightArea, b: &FixBox) -> Result<WantedPart, SohError> {
    let up = crate::model::mat4::apply_vector(&multiply(&r.frame, &b.at), &[0.0, 0.0, 1.0]).map(|x| x + 0.0);
    let settings = settings([
        ("gravity", SettingValue::Num(f64::from(G_ARTIFICIAL))),
        ("gravity_up", SettingValue::Vec3(up)),
        ("access", SettingValue::Num(f64::from(r.access))),
    ]);
    let faces = Some(void_faces(&box_faces(b)?)?);
    // By its group, not its place among the areas: another fix taken away must not make it another's.
    Ok(WantedPart { job: OwnedJob::Light, key: format!("carrier {}", l.group), ty: ROOM_VOID, faces, ends: None, facing: None, group: l.group.to_string(), settings, surfaces: None })
}

/// A box's faces, seen from outside.
pub(super) fn box_faces(b: &FixBox) -> Result<Arc<Mesh>, SohError> {
    let c = |i: usize| apply_point(&b.at, &std::array::from_fn(|k| if i >> k & 1 == 1 { b.size[k] / 2.0 } else { -b.size[k] / 2.0 }));
    let sides = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    faces_from_polygons(&sides.map(|s| s.map(c).to_vec()), Some("the light's space"))
}

/// The other rooms whose light goes on and off with this one's, by name, for the answer.
pub fn rooms_on_one_light(c: &Companion, key: &Text) -> Vec<Text> {
    let Some((e, r)) = c.rooms.as_ref().and_then(|e| Some((e, e.rooms.get(key)?))) else { return vec![] };
    let shares = |o: &RoomRecord| o.light.iter().any(|x| r.light.iter().any(|l| l.group == x.group));
    e.rooms.iter().filter(|(k, o)| *k != key && shares(o)).map(|(_, o)| o.name.clone()).collect()
}
