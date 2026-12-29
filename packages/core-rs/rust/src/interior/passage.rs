// SPDX-License-Identifier: MIT
//! The way through an opening: the void that joins two walked spaces, the hull void outside, and the crew's path, for a door of any
//! outline facing any way. A joint's, a lift stop's and an entrance's all come from here.
//!
//! What build/doorway.ts does for an upright door in level walls, from the outline and the axis instead: the void is the outline
//! itself, a little narrower, reaching into both walked spaces, and its floor runs from one side's floor to the other's.

use super::extent::is_filled;
use super::filled::filled;
use super::openings::{at_z, box2, facets, middle2, solid_between, straightened, Opening, INTO_ROOM_FT};
use super::shape::{long, MIDDLE_FT};
use super::work::Work;
use crate::build::clearances::clearances_ft::{DOORWAY_INSET_FT, DOOR_THICKNESS_FT, HULL_DOOR_OUTSIDE_FT, PATH_HEIGHT_FT, VOID_OVERLAP_FT};
use crate::build::path_frames::col;
use crate::build::doorway::{f2, path_up_ft, void_ahead, Reach, SIDE_REACH_FT};
use crate::build::hull::kernel::inside2;
use crate::build::room_owned::WantedPart;
use crate::build::rooms::{group_text, list_mesh, num_setting};
use crate::build::shapes::faces_from_polygons;
use crate::checks::diagnostics_pathing::up_of;
use crate::companion::{OwnedJob, RoomRecord};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, HULL, HULL_VOID, PATH_WALK, ROOM_VOID};
use crate::format::parts::{Part, PartId};
use crate::geometry::rays::find_nearest_face;
use crate::geometry::voids::is_inside_faces;
use crate::js::jsmath::hypot2;
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::model::mat4::{apply_point, invert_affine, multiply, Mat4};
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::DOOR_OPEN;
use crate::vec3::{add_scaled, area_twice, cross, dot, length, lerp, sub, unit_div_over, Vec2, Vec3};
use std::sync::Arc;

/// An axis this near a room's up (its share of it) makes the opening a hatch.
pub const HATCH: f64 = 0.9;
/// How far from the opening's plane a drawn room's walked space may begin: a side's reach and the most a walked space is set in.
const WALKED_REACH_FT: f64 = SIDE_REACH_FT + 0.5 * crate::format::units::FEET_PER_METER;

/// A frame from its axes and its origin.
pub(super) fn frame_of(x: &Vec3, y: &Vec3, z: &Vec3, at: &Vec3) -> Mat4 {
    [x[0], y[0], z[0], at[0], x[1], y[1], z[1], at[1], x[2], y[2], z[2], at[2], 0.0, 0.0, 0.0, 1.0]
}

/// An opening as people meet it: +z still into the first room, +y up as far as the opening's plane allows.
#[derive(Clone)]
pub(super) struct Place {
    pub frame: Mat4,
    /// Its outline there, straight, counterclockwise.
    pub outline: Vec<Vec2>,
    /// In a floor or a ceiling: nobody walks through it.
    pub level: bool,
    /// It takes the whole end of a hallway (open_ends.rs): people walk through as wide as in the hallway, and are held at its sides.
    pub open: bool,
    /// The way to the outside where the hull is far off or its outline there is another (outer.rs): where the skin is along the axis, and that outline here.
    pub out: Option<(Vec2, Vec<Vec2>)>,
    /// How far from the opening's plane the walked space on each side may begin (`walked_reach`).
    pub reach: Vec2,
}

/// How far behind its walls the walked space of a room may begin. In one from a hull part people may stop farther from the hull than any wall has them (filled.rs).
pub(super) fn walked_reach(w: &Work, r: &RoomRecord) -> Result<f64, SohError> {
    let mut farthest = if is_filled(r) { filled(w, r)?.map_or(0.0, |f| f.farthest_ft) } else { 0.0 };
    if is_filled(r) {
        if let Some(crate::companion::Space::Filled { of, inset_ft }) = super::extent::walked_space(r) {
            let mut void_min = [f64::INFINITY; 3];
            let mut void_max = [f64::NEG_INFINITY; 3];
            let mut any_void = false;
            for op in &r.parts {
                if op.job == OwnedJob::Walked {
                    if let Some(vb) = op.part.and_then(|id| w.design().parts.held(id)).and_then(|p| super::extent::part_bounds(p)) {
                        any_void = true;
                        for k in 0..3 {
                            void_min[k] = void_min[k].min(vb.min[k]);
                            void_max[k] = void_max[k].max(vb.max[k]);
                        }
                    }
                }
            }
            let mut hull_min = [f64::INFINITY; 3];
            let mut hull_max = [f64::NEG_INFINITY; 3];
            let mut any_hull = false;
            for hid in of {
                if let Some(hb) = w.design().parts.held(*hid).and_then(|p| super::extent::part_bounds(p)) {
                    any_hull = true;
                    for k in 0..3 {
                        hull_min[k] = hull_min[k].min(hb.min[k]);
                        hull_max[k] = hull_max[k].max(hb.max[k]);
                    }
                }
            }
            if any_hull && any_void {
                let mut custom_gap = *inset_ft;
                for k in 0..3 {
                    custom_gap = custom_gap.max((void_min[k] - hull_min[k]).max(0.0)).max((hull_max[k] - void_max[k]).max(0.0));
                }
                farthest = farthest.max(custom_gap);
            }
        }
    }
    Ok(WALKED_REACH_FT.max(farthest + 0.5 * crate::format::units::FEET_PER_METER))
}

/// An opening in the ship, with the up of the room its +z points into.
pub(super) fn place_of(o: &Opening, up: &Vec3) -> Result<Place, SohError> {
    let z = col(&o.at, 2);
    let along = dot(up, &z);
    let level = along.abs() > HATCH;
    let across = sub(up, &z.map(|x| x * along));
    let y = if level { col(&o.at, 1) } else { unit_div_over(&across, length(&across), 1e-9).unwrap_or_else(|| col(&o.at, 1)) };
    let frame = frame_of(&cross(&y, &z), &y, &z, &col(&o.at, 3));
    let turn = multiply(&invert_affine(&frame)?, &o.at);
    let outline = o.straight().iter().map(|p| apply_point(&turn, &[p[0], p[1], 0.0])).map(|p| [p[0], p[1]]).collect();
    Ok(Place { frame, outline, level, open: false, out: None, reach: [WALKED_REACH_FT; 2] })
}

/// What is on one side of an opening.
#[derive(Clone)]
pub(super) enum Beyond {
    /// A room's walked parts.
    Walked(Vec<Arc<Part>>),
    /// A lift's car, whose wall is the opening's own plane: its floor's middle.
    Car(Vec3),
    Outside,
}

pub(super) struct PassageSpec<'a> {
    pub place: &'a Place,
    pub sides: [Beyond; 2],
    /// The door it is tied to, in its Open state.
    pub door: Option<PartId>,
    /// Before each part's key: "" or a stop's, "s1.".
    pub prefix: &'a str,
    /// Whether crew walk through it, and how far their path runs into the first side (INTO_ROOM_FT when None). With a distance it is a hangar's,
    /// whose path a landed ship's remote asks for, in a floor or a ceiling too.
    pub path: bool,
    pub path_into_ft: Option<f64>,
    /// The ship in the owner's frame.
    pub to_owner: Mat4,
}

/// Why an opening isn't the way through that it looks. Each reaches whoever made or changed the opening (links.rs `passage_notes`, lifts.rs `lift_notes`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Amiss {
    /// The walked spaces on its two sides don't lie before it.
    Apart,
    /// Nothing of a hull before it.
    NoHull,
    /// Hardly any of it is over the floor.
    Small,
    /// Its two floors, by how much.
    Step(f64),
    /// Crew's height isn't in the walked space beside it.
    CrewOut,
}

impl Amiss {
    /// `at`: the middle of the opening, in the ship.
    pub fn words(&self, at: &Vec3) -> String {
        let at = format!("at ({}, {}, {}) ft", f2(at[0]), f2(at[1]), f2(at[2]));
        match self {
            Amiss::Apart => format!("Nobody can walk through the opening {at}: the spaces people walk in on its two sides don't face each other there. Move it to where people can walk on both sides."),
            Amiss::NoHull => format!("There is no hull in front of the opening {at}, so none was cut."),
            Amiss::Small => format!("Nobody can walk through the opening {at}: too little of it is over the floor beside it. Make it larger, or move it up."),
            Amiss::Step(by) => format!("The floors on the two sides of the opening {at} are {} apart, more than a step. Add steps or a slope there.", long(*by)),
            Amiss::CrewOut => format!("Crew can't use the opening {at}: the space people walk in beside it doesn't reach {} over the floor, the height crew walk at. Make the room higher there, or move the opening.", long(PATH_HEIGHT_FT)),
        }
    }
}

#[derive(Default)]
pub(super) struct Passage {
    pub wanted: Vec<WantedPart>,
    pub amiss: Vec<Amiss>,
    /// The first side's floor, up the place's y.
    pub floor: Option<f64>,
    /// Where the hull's skin is along the axis, its nearest and its furthest, for an outside.
    pub skin: Option<Vec2>,
}

/// A part tied to a door's Open state.
pub(super) fn tied(door: Option<PartId>) -> JsMap<String, SettingValue> {
    let Some(id) = door else { return JsMap::new() };
    crate::build::rooms::settings([("assoc_part", SettingValue::Num(f64::from(id.0))), ("assoc_state", SettingValue::Num(f64::from(DOOR_OPEN.0)))])
}

pub(super) fn with_gravity(mut set: JsMap<String, SettingValue>, like: &Part) -> JsMap<String, SettingValue> {
    for name in ["gravity", "gravity_up", "access"] {
        if let Some(v) = setting_of(like, name) {
            set.set(name.to_owned(), v.clone());
        }
    }
    set
}

pub(super) fn group_name(p: &Part) -> String {
    if p.header.group.is_some() { group_text(p) } else { String::new() }
}

/// The hull's outer skin round an opening, as places along its axis (below 0 is out): the nearest and the furthest. None with no
/// hull there.
pub(super) fn hull_skin(d: &Design, place: &Place) -> Result<Option<Vec2>, SohError> {
    let inv = invert_affine(&place.frame)?;
    let [lo, hi] = box2(&place.outline);
    let wide = [[lo[0] - 0.5, lo[1] - 0.5], [hi[0] + 0.5, lo[1] - 0.5], [hi[0] + 0.5, hi[1] + 0.5], [lo[0] - 0.5, hi[1] + 0.5]];
    let mut out: Option<Vec2> = None;
    for id in d.parts.index().of_type(HULL) {
        let Some(m) = d.parts.iter().nth(*id as usize).and_then(|p| list_mesh(p)) else { continue };
        for f in facets(m, &inv, &wide, &[-SIDE_REACH_FT, SIDE_REACH_FT]).iter().filter(|f| f.up < 0.0) {
            let z = [f.z[1], f.z[0]];
            out = Some(out.map_or(z, |o| [o[0].max(z[0]), o[1].min(z[1])]));
        }
    }
    Ok(out)
}

fn along(p: &Place, x: f64, y: f64, z: f64) -> Vec3 {
    apply_point(&p.frame, &[x, y, z])
}

/// How a side is met: the void, how far into it the doorway and the path go along the axis, and its floor there.
struct Met {
    reach: Option<Reach>,
    /// Where the doorway ends, and where the path does.
    end: f64,
    path_end: f64,
    floor: Option<f64>,
}

/// The floor under a place in a walked space: that of the space under it where one goes on into another.
fn floor_under(voids: &[Arc<Part>], faces: &Arc<Mesh>, from: &Vec3, up: &Vec3) -> Option<Vec3> {
    let down = up.map(|x| -x);
    let mut floor = find_nearest_face(faces, from, &down)?.loc;
    for _ in 0..voids.len() {
        let under = add_scaled(&floor, up, -0.01);
        let Some(m) = voids.iter().filter_map(|v| list_mesh(v)).find(|m| is_inside_faces(m, &under)) else { break };
        let Some(next) = find_nearest_face(m, &under, &down) else { break };
        floor = next.loc;
    }
    Some(floor)
}

/// The walked space ahead, no farther than `most`. A ray along the seam between two flats of a round wall may go through between them: what it meets next is where the space ends at something that is
/// cut out of it, as a platform is, and no way into it.
fn space_ahead(voids: &[Arc<Part>], from: &Vec3, way: &Vec3, most: f64) -> Option<Reach> {
    // Asked at several places: one of them may lie on a seam itself, where the game's test goes wrong, and at a wall that slants the way out may be told right behind the way in.
    let in_it = |r: &Reach| [0.05, 0.31, (r.exit - r.entry) * 0.5, (r.exit - r.entry) * 0.73].iter().any(|ft| is_inside_faces(&r.faces, &add_scaled(from, way, r.entry + ft)));
    void_ahead(voids, from, way).filter(|r| r.entry <= most && in_it(r))
}

/// The way through an opening. Nothing where a side has no walked space near: a look-only room is joined by its hole alone.
pub(super) fn passage(d: &Arc<Design>, s: &PassageSpec) -> Result<Passage, SohError> {
    let p = s.place;
    let mut out = Passage::default();
    let [lo, hi] = box2(&p.outline);
    let (mid, wide) = (middle2(&p.outline), hi[0] - lo[0]);
    // A hallway that comes at a slant has the wall far off its end.
    let most_off = p.reach.map(|x| if p.open { x + 3.0 * wide } else { x });
    // Where along the opening both walked spaces lie ahead: its middle at path height, then its middle, then nearer its sides.
    let ways = [1.0, -1.0].map(|k| col(&p.frame, 2).map(|x| x * k));
    let reach = |i: usize, at: &Vec2| match &s.sides[i] {
        Beyond::Walked(voids) => space_ahead(voids, &along(p, at[0], at[1], 0.0), &ways[i], most_off[i]).map(Some),
        _ => Some(None),
    };
    let low = (lo[1] + path_up_ft()).min(mid[1]);
    let tries = [0.0, -0.25, 0.25, -0.4, 0.4].into_iter().flat_map(|k| [[mid[0] + k * wide, low], [mid[0] + k * wide, mid[1]]]);
    let Some((at, reaches)) = tries.filter(|q| inside2(q, &p.outline)).find_map(|q| Some((q, [reach(0, &q)?, reach(1, &q)?]))) else {
        out.amiss.push(Amiss::Apart);
        return Ok(out);
    };
    let skin = if s.sides.iter().any(|x| matches!(x, Beyond::Outside)) {
        let found = match &p.out {
            Some((skin, _)) => Some(*skin),
            None => hull_skin(d, p)?,
        };
        if found.is_none() {
            // Where the ship ends there is taken from the opening itself.
            out.amiss.push(Amiss::NoHull);
        }
        Some(found.unwrap_or([0.0, 0.0]))
    } else {
        None
    };
    out.skin = skin;
    let up = col(&p.frame, 1);
    let met: Vec<Met> = reaches
        .into_iter()
        .enumerate()
        .map(|(i, r)| {
            let k = [1.0, -1.0][i];
            match (&s.sides[i], r) {
                (Beyond::Walked(_), Some(r)) => {
                    let most = (r.entry + r.exit) / 2.0;
                    // Where the wall leans in, the walked space begins farther off higher up: the doorway goes as deep as at any height somebody passes it. What begins much farther off is no wall's doing.
                    let leans = |y: f64| reach(i, &[at[0], y]).flatten().map(|x| x.entry).filter(|e| *e > r.entry + 1e-6 && e - r.entry < 0.5 + 2.0 * (y - at[1]).abs());
                    let deepest = if p.level || p.open { r.entry } else { (1..10).map(|n| lo[1] + (hi[1] - lo[1]) * f64::from(n) / 10.0).filter_map(leans).fold(r.entry, f64::max) };
                    let end = k * (deepest + INTO_ROOM_FT).min(most);
                    let into = if i == 0 { s.path_into_ft.unwrap_or(2.0 * INTO_ROOM_FT) } else { 2.0 * INTO_ROOM_FT };
                    // Asked in the very plane of a level face, that face is found right there, however far aside it lies, as the underside of a platform farther in: then from a hair lower.
                    let voids = if let Beyond::Walked(voids) = &s.sides[i] { &voids[..] } else { &[] };
                    let floor_from = |y: f64| { let from = along(p, at[0], y, end); floor_under(voids, &r.faces, &from, &up).map(|q| (dot(&sub(&from, &q), &up), q)) };
                    let down = floor_from(at[1]).filter(|h| h.0 > 1e-3).or_else(|| floor_from(at[1] - 0.01)).map(|h| h.1);
                    let floor = down.filter(|_| !p.level).map(|q| dot(&sub(&q, &col(&p.frame, 3)), &up));
                    Met { end, path_end: k * (r.entry + into).min(most), floor, reach: Some(r) }
                }
                (Beyond::Car(m), _) => {
                    let m = sub(m, &col(&p.frame, 3));
                    Met { end: 0.0, path_end: dot(&m, &col(&p.frame, 2)), floor: Some(dot(&m, &up)), reach: None }
                }
                _ => {
                    let far = skin.map_or(0.0, |s| s[1]);
                    Met { end: far, path_end: far - HULL_DOOR_OUTSIDE_FT, floor: None, reach: None }
                }
            }
        })
        .collect();
    let floors = [met[0].floor.or(met[1].floor), met[1].floor.or(met[0].floor)];
    out.floor = floors[0];
    // The outline at one end of the doorway: narrower by the inset, and down (or up) to that side's floor.
    let least = p.outline.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
    let on_edge = p.outline.iter().filter(|q| q[1] - least < 0.02).count() > 1;
    let on_floor = |floor: Option<f64>, x: f64, y: f64, was: f64| match floor {
        Some(f) if on_edge && was - least < 0.02 && (least - f).abs() <= MIDDLE_FT => [x, f],
        // Corners under it one a hair over the other, as they were: two in one place have no face between them.
        Some(f) if f > least => [x, y.max(f + 0.01 * (was.min(f) - least).max(0.0))],
        _ => [x, y],
    };
    let end_of = |inset: bool, floor: Option<f64>, z: f64| -> Vec<Vec3> {
        let k = |w: f64| if inset { 1.0 - 2.0 * DOORWAY_INSET_FT.min(w / 8.0) / w } else { 1.0 };
        let (kx, ky) = (k(wide), if p.level { k(hi[1] - lo[1]) } else { 1.0 });
        let flat = p.outline.iter().map(|q| {
            let (x, y) = (mid[0] + (q[0] - mid[0]) * kx, mid[1] + (q[1] - mid[1]) * ky);
            on_floor(floor, x, y, q[1])
        });
        at_z(&flat.collect::<Vec<_>>(), z)
    };
    let to = multiply(&s.to_owner, &p.frame);
    let solid = |a: Vec<Vec3>, b: Vec<Vec3>| -> Result<Option<Arc<Mesh>>, SohError> {
        let area = |e: &[Vec3]| area_twice(&e.iter().map(|q| [q[0], q[1]]).collect::<Vec<_>>());
        if area(&a) < 0.1 || area(&b) < 0.1 {
            return Ok(None);
        }
        solid_between(&a, &b, &to, "can't make the doorway").map(Some)
    };
    let like = met.iter().find_map(|m| m.reach.as_ref()).map(|r| r.part.clone());
    let set = |ty: u8| match &like {
        Some(v) if ty == ROOM_VOID => with_gravity(tied(s.door), v),
        _ => tied(s.door),
    };
    let group = like.as_deref().map(group_name).unwrap_or_default();
    let part = |job: OwnedJob, key: &str, ty: u8, faces: Option<Arc<Mesh>>, ends: Option<[Vec3; 2]>, group: String| WantedPart { job, key: format!("{}{key}", s.prefix), ty, faces, ends, facing: None, group, settings: set(ty), surfaces: None };
    let through = if p.open && !p.level { open_way(p, &met, &at, &most_off, &s.sides, &floors) } else { None };
    let doorway = match &through {
        Some(w) => {
            let end = |i: usize| w.iter().map(|q| { let [x, y] = on_floor(floors[i], q.at[0], q.at[1], q.at[1]); [x, y, q.end[i]] }).collect::<Vec<_>>();
            // Bent so far that no solid comes of it, it goes straight through, as far in as any corner of it has to: a wall that leans begins farther in over people's middle than at it. No step
            // in Model is refused for it.
            let farthest = |i: usize| w.iter().map(|q| q.end[i]).fold(met[i].end, |a, b| if i == 0 { a.max(b) } else { a.min(b) });
            match solid(end(0), end(1)) {
                Ok(x) => x,
                Err(_) => solid(end_of(true, floors[0], farthest(0)), end_of(true, floors[1], farthest(1))).unwrap_or(None),
            }
        }
        // To another outline at the hull.
        None if p.out.is_some() => {
            let near = end_of(true, floors[0], met[0].end);
            let line: Vec<Vec2> = near.iter().map(|q| [q[0], q[1]]).collect();
            let there = out_line(p, true);
            let pairs = super::outer::lofted(&near, &line, &at_z(&there, met[1].end), &there);
            let across = |z: f64| pairs.iter().map(|[a, b]| lerp(a, b, (met[0].end - z) / (met[0].end - met[1].end))).collect::<Vec<_>>();
            // A door in the hull: its switch is out of reach from the room (SWITCH_REACH_FT), so people walk up to it while it is shut. Not down to one in a
            // floor, where they would fall in.
            let leaf = skin.filter(|_| s.door.is_some() && !p.level).map(|z| z[0] + DOOR_THICKNESS_FT).filter(|z| met[0].end - z > 2.0 * VOID_OVERLAP_FT);
            if let Some(z) = leaf {
                if let Some(faces) = solid(across(met[0].end), across(z))? {
                    let settings = like.as_deref().map_or_else(JsMap::new, |v| with_gravity(JsMap::new(), v));
                    out.wanted.push(WantedPart { settings, ..part(OwnedJob::Doorway, "shaft", ROOM_VOID, Some(faces), None, group.clone()) });
                }
            }
            match leaf {
                Some(z) => solid(across(z + VOID_OVERLAP_FT), across(met[1].end))?,
                None => solid(pairs.iter().map(|x| x[0]).collect(), pairs.iter().map(|x| x[1]).collect())?,
            }
        }
        None => solid(end_of(true, floors[0], met[0].end), end_of(true, floors[1], met[1].end))?,
    };
    match doorway {
        Some(faces) => out.wanted.push(part(OwnedJob::Doorway, "doorway", ROOM_VOID, Some(faces), None, group)),
        None => {
            out.amiss.push(Amiss::Small);
            return Ok(out);
        }
    }
    if let Some(w) = &through {
        // What holds people at the hallway's sides goes on to the room's wall.
        let foot = |q: &Through, i: usize| { let [x, y] = on_floor(floors[i], q.at[0], q.at[1], q.at[1]); [x, y, q.entry[i]] };
        let mut polys: Vec<Vec<Vec3>> = vec![];
        for (k, a) in w.iter().enumerate() {
            let b = &w[(k + 1) % w.len()];
            if !is_side(&a.at, &b.at) {
                continue;
            }
            let (low, top) = if a.at[1] < b.at[1] { (a, b) } else { (b, a) };
            let [l0, l1, mut t0, mut t1] = [foot(low, 0), foot(low, 1), foot(top, 0), foot(top, 1)];
            for (l, t) in [(&l0, &mut t0), (&l1, &mut t1)] {
                let tall = t[1] - l[1];
                if tall > super::edges::EDGE_BARRIER_FT {
                    *t = crate::vec3::lerp(l, t, super::edges::EDGE_BARRIER_FT / tall);
                }
            }
            for t in [[l0, l1, t1], [l0, t1, t0]] {
                if length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) > 0.02 {
                    polys.push(t.map(|q| apply_point(&to, &q)).to_vec());
                }
            }
        }
        if !polys.is_empty() {
            let faces = faces_from_polygons(&polys, Some("the barriers beside the opening"))?;
            out.wanted.push(part(OwnedJob::Edge, "sides", BARRIER, Some(faces), None, like.as_deref().map(group_name).unwrap_or_default()));
        }
    }
    if let Some([_, far]) = skin {
        let out_to = |z: f64| if p.out.is_some() { at_z(&out_line(p, false), z) } else { end_of(false, floors[0], z) };
        // Whoever stands in a hull void isn't aboard, whatever room is there too (AuScParts::IsInsideHull, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5125-5143). So it begins at the
        // skin's farthest place, where the doorway ends: from the nearest one it would reach into the room wherever the wall slants or is round.
        let from = out_to(far + VOID_OVERLAP_FT);
        let to = out_to(far - HULL_DOOR_OUTSIDE_FT - VOID_OVERLAP_FT);
        if let Some(faces) = solid(from, to)? {
            out.wanted.push(part(OwnedJob::Doorway, "outside", HULL_VOID, Some(faces), None, String::new()));
        }
    }
    if p.level && s.path && s.path_into_ft.is_some() {
        if let Some(r) = &met[0].reach {
            if let Some(ends) = beside_hatch(p, r, &at, met[0].end)? {
                out.wanted.push(part(OwnedJob::Path, "path", PATH_WALK, None, Some(ends.map(|e| apply_point(&s.to_owner, &e))), String::new()));
            }
        }
    }
    if p.level || !s.path {
        return Ok(out);
    }
    if let (Some(a), Some(b)) = (met[0].floor, met[1].floor) {
        // Who comes out of a room that floats, or goes into one, needs no floor there.
        let floats = met.iter().filter_map(|m| m.reach.as_ref()).any(|r| num_setting(&r.part, "gravity") != Some(1.0));
        if (a - b).abs() > PATH_HEIGHT_FT && !floats {
            out.amiss.push(Amiss::Step((a - b).abs()));
        }
    }
    // The path: over each side's floor, through the outline; through its middle where that height misses it.
    let height = |i: usize| floors[i].unwrap_or(least) + path_up_ft();
    let (z0, z1) = (met[0].path_end, met[1].path_end);
    let t = if z0 == z1 { 0.0 } else { z0 / (z0 - z1) };
    let crossing = [at[0], height(0) + t * (height(1) - height(0))];
    let ends = if inside2(&crossing, &p.outline) { [[at[0], height(0), z0], [at[0], height(1), z1]] } else { [[mid[0], mid[1], z0], [mid[0], mid[1], z1]] };
    let ends = ends.map(|e| along(p, e[0], e[1], e[2]));
    for (m, e) in met.iter().zip(&ends) {
        if m.reach.as_ref().is_some_and(|r| !is_inside_faces(&r.faces, e)) {
            if !out.amiss.contains(&Amiss::CrewOut) {
                out.amiss.push(Amiss::CrewOut);
            }
        }
    }
    out.wanted.push(part(OwnedJob::Path, "path", PATH_WALK, None, Some(ends.map(|e| apply_point(&s.to_owner, &e))), String::new()));
    Ok(out)
}

/// The outline at the hull of a way out, a little narrower for people when `inset`. One they walk through is as high as it is, or they would walk up off the floor one sees in it.
pub(super) fn out_line(p: &Place, inset: bool) -> Vec<Vec2> {
    let Some((_, line)) = &p.out else { return p.outline.clone() };
    let (mid, [lo, hi]) = (middle2(line), box2(line));
    let k = [0, 1].map(|i| if inset && (i == 0 || p.level) { 1.0 - 2.0 * DOORWAY_INSET_FT.min((hi[i] - lo[i]) / 8.0) / (hi[i] - lo[i]) } else { 1.0 });
    line.iter().map(|q| [mid[0] + (q[0] - mid[0]) * k[0], mid[1] + (q[1] - mid[1]) * k[1]]).collect()
}

/// A corner of the way through an open end: where it is across the axis, and where the walked space on each side begins and the way ends along it.
#[derive(Clone)]
struct Through {
    at: Vec2,
    entry: Vec2,
    end: Vec2,
}

/// Whether a side of an outline stands more than it lies: people are held there.
fn is_side(a: &Vec2, b: &Vec2) -> bool {
    let d = [b[0] - a[0], b[1] - a[1]];
    d[1].abs() > 0.5 * hypot2(d[0], d[1])
}

/// A place inside an outline before the middle of one of its sides, halfway to what lies across from it.
fn before_side(outline: &[Vec2], a: &Vec2, b: &Vec2, out: &Vec2) -> Vec2 {
    let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let n = outline.len();
    let across = (0..n).filter_map(|i| {
        let (c, d) = (&outline[i], &outline[(i + 1) % n]);
        let e = [d[0] - c[0], d[1] - c[1]];
        // Where m - out·t meets the side c-d.
        let det = -out[0] * -e[1] + e[0] * -out[1];
        if det.abs() < 1e-9 {
            return None;
        }
        let v = [c[0] - m[0], c[1] - m[1]];
        let t = (v[0] * -e[1] + e[0] * v[1]) / det;
        let s = (-out[0] * v[1] + out[1] * v[0]) / det;
        (t > 0.01 && (-1e-9..=1.0 + 1e-9).contains(&s)).then_some(t)
    });
    let t = across.fold(f64::INFINITY, f64::min);
    let t = if t.is_finite() { t / 2.0 } else { 0.5 };
    [m[0] - out[0] * t, m[1] - out[1] * t]
}

/// An outline with its sides in by some feet, and its other corners where they were: those on a straight stretch, where the wall bends, as far as the stretch still goes. None when nothing is left.
fn narrowed(outline: &[Vec2], by: f64) -> Option<Vec<Vec2>> {
    /// A corner so near an end of its stretch says nothing.
    const APART_FT: f64 = 0.05;
    let bare = straightened(outline);
    let n = bare.len();
    let line = super::plan::set_in(&bare, by, &|i| is_side(&bare[i], &bare[(i + 1) % n]))?;
    if line.len() != n {
        return Some(line);
    }
    let mut out = vec![];
    for i in 0..n {
        let (a, b, c, d) = (&bare[i], &bare[(i + 1) % n], &line[i], &line[(i + 1) % n]);
        out.push(*c);
        let (way, long) = (super::plan::way(c, d)?, hypot2(d[0] - c[0], d[1] - c[1]));
        let from = |o: &Vec2, q: &Vec2| (q[0] - o[0]) * way[0] + (q[1] - o[1]) * way[1];
        let mut on: Vec<f64> = outline.iter().filter(|q| super::openings::to_segment(q, a, b).0 < 0.01).map(|q| from(c, q)).filter(|t| *t > APART_FT && *t < long - APART_FT).collect();
        on.sort_by(f64::total_cmp);
        on.dedup_by(|x, y| (*x - *y).abs() < APART_FT);
        out.extend(on.iter().map(|t| [c[0] + way[0] * t, c[1] + way[1] * t]));
    }
    Some(out)
}

/// The way through an open end, as wide as people walk in the hallway. The wall it leads to may slant or be round, so how far it goes is asked
/// at each corner. None where that leaves no way.
fn open_way(p: &Place, met: &[Met], at: &Vec2, most_off: &Vec2, sides: &[Beyond; 2], floors: &[Option<f64>; 2]) -> Option<Vec<Through>> {
    let n = p.outline.len();
    let mut by = 0.0_f64;
    for m in met {
        let r = m.reach.as_ref()?;
        let from = along(p, at[0], at[1], m.end);
        for (a, b) in (0..n).map(|i| (&p.outline[i], &p.outline[(i + 1) % n])).filter(|(a, b)| is_side(a, b)) {
            let d = super::plan::way(a, b)?;
            // Out of a counterclockwise outline.
            let out = [d[1], -d[0]];
            // Beside a side that leans, the way out from the middle may meet the floor first: it is asked from before that side then.
            let q = if n == 4 { *at } else { before_side(&p.outline, a, b, &out) };
            let from = if n == 4 { from } else { along(p, q[0], q[1], m.end) };
            let edge = (a[0] - q[0]) * out[0] + (a[1] - q[1]) * out[1];
            let way: Vec3 = sub(&along(p, out[0], out[1], 0.0), &along(p, 0.0, 0.0, 0.0));
            if let Some(hit) = find_nearest_face(&r.faces, &from, &way) {
                by = by.max(edge - dot(&sub(&hit.loc, &from), &way));
            }
        }
    }
    let [lo, hi] = box2(&p.outline);
    let by = by.min((hi[0] - lo[0] - 1.0) / 2.0).max(0.0);
    let line = narrowed(&p.outline, by)?;
    let mut out: Vec<Through> = line.iter().map(|q| Through { at: *q, entry: [0.0; 2], end: [0.0; 2] }).collect();
    for (i, m) in met.iter().enumerate() {
        let (k, r) = ([1.0, -1.0][i], m.reach.as_ref()?);
        let Beyond::Walked(voids) = &sides[i] else { return None };
        let way = col(&p.frame, 2).map(|x| x * k);
        let ahead = |q: &Vec2| {
            // A little in from the corner and off the floor, or the ray would run along a face. Under a wall that leans in the room may be lower than the opening: then as near to the corner as
            // there is room before it, or the way would end short of the room at the height people walk at.
            let d = [at[0] - q[0], at[1] - q[1]];
            let least = 0.1 / hypot2(d[0], d[1]).max(0.1);
            let ahead = |s: f64| {
                let y = (q[1] + d[1] * s).max(floors[i].map_or(f64::NEG_INFINITY, |f| f + 0.3));
                space_ahead(voids, &along(p, q[0] + d[0] * s, y, 0.0), &way, most_off[i])
            };
            let nearest = (0..10).map(|k| least + (1.0 - least) * f64::from(k) / 10.0).find_map(ahead);
            nearest.map_or([r.entry, r.exit], |x| [x.entry, x.exit])
        };
        let all: Vec<Vec2> = line.iter().map(ahead).collect();
        // Where the wall bulges toward the hallway, its middle lies deeper than its corners.
        let more = (r.entry - all.iter().map(|x| x[0]).fold(f64::NEG_INFINITY, f64::max)).max(0.0);
        for (t, [entry, exit]) in out.iter_mut().zip(all) {
            t.entry[i] = k * entry;
            t.end[i] = k * (entry + more + INTO_ROOM_FT).min(((entry + exit) / 2.0).max(entry + more));
        }
    }
    let voids = |i: usize| if let Beyond::Walked(voids) = &sides[i] { &voids[..] } else { &[][..] };
    let begins = |i: usize, q: &Vec2| {
        let way = col(&p.frame, 2).map(|x| x * [1.0, -1.0][i]);
        space_ahead(voids(i), &along(p, q[0], q[1], 0.0), &way, most_off[i]).map(|x| [x.entry, x.exit])
    };
    Some(followed(out, at, &begins))
}

/// The corners of a way with more of them up its sides, where the walked space beyond is farther off between two corners than a straight line from one to the other goes: a wall that bends, or a space that
/// has a step in it because its floor and what is over it are two parts. A person is a point halfway up, so the way has to reach the space there too. `begins`: how far off that begins and ends.
fn followed(mut corners: Vec<Through>, at: &Vec2, begins: &dyn Fn(usize, &Vec2) -> Option<[f64; 2]>) -> Vec<Through> {
    /// How far apart places up a side are asked, by how much the way has to reach in, and the most corners a side gets.
    const EVERY_FT: f64 = 0.5;
    const IN_FT: f64 = 0.3;
    const MOST: usize = 4;
    // Has the way reach the space at one place up a side, there and in the middle at a height; by how much it was short.
    let reach = |here: &mut Through, y: f64| {
        let mut short = 0.0_f64;
        for (i, k) in [1.0, -1.0].into_iter().enumerate() {
            let near = [here.at[0] + (at[0] - here.at[0]) * 0.03, y];
            let Some([entry, exit]) = [near, [at[0], y]].iter().filter_map(|q| begins(i, q)).max_by(|a, b| a[0].total_cmp(&b[0])) else { continue };
            let by = entry + IN_FT.min((exit - entry) / 2.0) - k * here.end[i];
            if by > 0.0 {
                short = short.max(by);
                here.entry[i] = k * entry;
                here.end[i] = k * (entry + INTO_ROOM_FT).min((entry + exit) / 2.0);
            }
        }
        short
    };
    // Every corner by the same measure, a little off the floor and the ceiling: before a wall at a slant the way would be deep and shallow by turns, with nothing to stand on in between.
    for c in &mut corners {
        let y = c.at[1] + (at[1] - c.at[1]).clamp(-0.1, 0.1);
        reach(c, y);
    }
    let n = corners.len();
    let mut out: Vec<Through> = vec![];
    for (i, c) in corners.iter().enumerate() {
        out.push(c.clone());
        let next = &corners[(i + 1) % n];
        if !is_side(&c.at, &next.at) {
            continue;
        }
        let long = hypot2(next.at[0] - c.at[0], next.at[1] - c.at[1]);
        let asked = (long / EVERY_FT).floor().max(1.0) as u32;
        let mut side = vec![(0.0, c.clone()), (1.0, next.clone())];
        for _ in 0..MOST {
            // The place where the way is the most short.
            let mut worst: Option<(f64, usize, f64, Through)> = None;
            for t in (1..asked).map(|k| f64::from(k) / f64::from(asked)) {
                let j = side.iter().position(|x| x.0 > t).unwrap_or(side.len() - 1);
                let ((t0, a), (t1, b)) = (&side[j - 1], &side[j]);
                if t - t0 < 1e-9 {
                    continue;
                }
                let u = (t - t0) / (t1 - t0);
                let mix = |a: &Vec2, b: &Vec2| [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
                let mut here = Through { at: mix(&a.at, &b.at), entry: mix(&a.entry, &b.entry), end: mix(&a.end, &b.end) };
                let y = here.at[1];
                let short = reach(&mut here, y);
                if short > 0.0 && worst.as_ref().is_none_or(|w| short > w.0) {
                    worst = Some((short, j, t, here));
                }
            }
            let Some((_, j, t, here)) = worst else { break };
            side.insert(j, (t, here));
        }
        out.extend(side.drain(1..side.len() - 1).map(|x| x.1));
    }
    out
}

/// The path a landed ship's remote needs before it opens a hangar door in a floor or a ceiling: tied to the door, with an end in the room
/// (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1178-1240). Nobody walks through such a door, so both ends are in the room, one over the
/// other: people who come aboard go to the path end nearest them outside the hull, whether or not it leads anywhere (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:7823-7864). The lower one is where crew walk, for their paths to join it, and beside a door in the floor where
/// there is room, so that nobody is led over it while it stands open.
fn beside_hatch(p: &Place, r: &Reach, at: &Vec2, in_ft: f64) -> Result<Option<[Vec3; 2]>, SohError> {
    const BESIDE_FT: f64 = 2.0;
    const UP_FT: f64 = 1.0;
    let up = up_of(&r.part)?;
    let mut tries = vec![];
    if dot(&up, &col(&p.frame, 2)) > 0.0 {
        let ([lo, hi], [x, y]) = (box2(&p.outline), middle2(&p.outline));
        tries.extend([[lo[0] - BESIDE_FT, y], [hi[0] + BESIDE_FT, y], [x, lo[1] - BESIDE_FT], [x, hi[1] + BESIDE_FT]]);
    }
    tries.push(*at);
    for q in tries {
        let from = along(p, q[0], q[1], in_ft);
        if !is_inside_faces(&r.faces, &from) {
            continue;
        }
        let Some(floor) = find_nearest_face(&r.faces, &from, &up.map(|x| -x)) else { continue };
        let low = add_scaled(&floor.loc, &up, path_up_ft());
        if is_inside_faces(&r.faces, &low) {
            return Ok(Some([low, add_scaled(&low, &up, UP_FT)]));
        }
    }
    Ok(None)
}
