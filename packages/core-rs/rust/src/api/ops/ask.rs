// SPDX-License-Identifier: MIT
//! The page's questions about parts, in place of reading them: one table of every part, and figures of a pick.
//! Tools ask the same two.
use super::draw::{is_drawn, view_faces, OnAsk};
use super::{ops, On};
use crate::api::plain_out::{plain, plain_names};
use crate::build::crew_spots::own_mesh;
use crate::build::hull::elements::MeshElements;
use crate::build::hull::select::EdgeRef;
use crate::checks::report::count_face_triangles;
use crate::companion::hidden_faces::faces_of_elements;
use crate::format::design::Design;
use crate::format::geometry::decode_face_attr;
use crate::format::header::shown_slot;
use crate::format::part_types::{DOOR, LANDING_GEAR};
use crate::format::parts::{Part, PartBody, PartId, PartKind, StateId, BIT_HIDE, BIT_LOCK};
use crate::js::json::string_value;
use crate::js::jsmath::{acos, hypot3};
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::bodies::{in_ship, kept_at_finalize};
use crate::model::commands::faces_of;
use crate::ops::Ops;
use crate::render::scene::{preview_state, solid_faces, DoorsShown};
use crate::vec3::{Bounds, Vec3};
use crate::wire::{SohError, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops, "ask.partTable" => part_table, "ask.figures" => figures, "ask.corners" => corners);
}

/// `PartTable.flags`, a bit each.
pub mod flags {
    pub const HIDDEN: u8 = 1;
    pub const LOCKED: u8 = 2;
    /// The part its id names: `getPart` gives the last one of an id, so an earlier one of the same id lacks it.
    pub const HELD: u8 = 4;
    /// The view draws it (`draw.list`).
    pub const DRAWN: u8 = 8;
    /// It holds faces of its own: list and quad parts.
    pub const FACES: u8 = 16;
    /// Its shape is kept by state: doors, gear, lifts, turrets.
    pub const STATES: u8 = 32;
}

/// Every part in file order, a column each, all of one length. Names given by the user are the companion's (`names`).
pub struct PartTable {
    pub id: Arc<[u16]>,
    pub ty: Arc<[u8]>,
    pub flags: Arc<[u8]>,
    /// Its place in `groups` and one more; 0 for a part in none.
    pub group: Arc<[u16]>,
    pub groups: Vec<Value>,
    /// As `designTriangleCount` counts: every state's.
    pub triangles: Arc<[u32]>,
    /// The faces the part itself stores (`part.faces`), of every part; 0 for one that keeps none.
    pub faces: Arc<[u32]>,
    /// The triangles stored in those.
    pub stored: Arc<[u32]>,
    /// The palette slots its shown faces show, a bit each.
    pub slots: Arc<[u16]>,
    /// The surface effects its stored faces have, a bit each (effect 1 is bit 1).
    pub effects: Arc<[u32]>,
}

named! {
    pub enum Figure {
        /// The box of every corner.
        Box = "box",
        /// How far it reaches along `along`: the least and the most of each corner's dot product with it.
        Spread = "spread",
        /// The mean of its distinct points.
        Middle = "middle",
        /// The one direction every triangle's drawn side faces, within a degree; none for a pick that isn't flat.
        Normal = "normal",
        /// The sum of cross(t1 - t0, t2 - t0) over its triangles' stored corners (each by its area), at length 1; none when
        /// that sum is 1e-9 long or less. It points away from the drawn side.
        Facing = "facing",
        Triangles = "triangles",
    }
}
plain_names!(Figure);

/// A pick on one part. With no list, all of it.
pub struct Pick {
    pub part: PartId,
    /// A state's mesh. None for the part's own faces, or for a part with states the one stored.
    pub state: Option<StateId>,
    /// By number in that mesh.
    pub faces: Option<Vec<u32>>,
    /// Points, edges or a face selector, as the hull edits take them (`MeshElements`), in place of `faces`.
    pub elements: Option<Value>,
}
pub struct FiguresAsk {
    pub on: On,
    pub picks: Vec<Pick>,
    /// Of what the view draws (`shownBox`): a hidden part counts for nothing, and one whose stored state is empty counts
    /// all its states. False for the stored faces.
    pub drawn: bool,
    pub want: Vec<Figure>,
    pub along: Option<Vec3>,
}
/// Those asked for, over all the picks together; None as well for a pick with no corner.
pub struct Figures {
    pub box_: Option<Bounds>,
    pub spread: Option<[f64; 2]>,
    pub middle: Option<Vec3>,
    pub normal: Option<Vec3>,
    pub facing: Option<Vec3>,
    pub triangles: Option<f64>,
}
plain! {
    PartTable { id, ty, flags, group, groups, triangles, faces, stored, slots, effects }
    Pick { part, state, faces, elements }
    FiguresAsk { on, picks, drawn, want, along }
    Figures { box_, spread, middle, normal, facing, triangles }
}

/// The corners of part `part`'s stored faces (a state part's: of its stored state; a lift's where its stop has them), by number; none for all of them.
pub struct CornersAsk {
    pub on: On,
    pub part: PartId,
    pub faces: Option<Vec<u32>>,
}
plain! {
    CornersAsk { on, part, faces }
}

pub fn part_table(a: OnAsk) -> Result<PartTable, SohError> {
    let d = a.on.0.design();
    let n = d.parts.len();
    let (mut id, mut ty, mut bits) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    let (mut group, mut triangles, mut faces, mut stored) = (vec![0u16; n], vec![0u32; n], vec![0u32; n], vec![0u32; n]);
    let (mut slots, mut effects) = (vec![0u16; n], vec![0u32; n]);
    let mut groups: Vec<Value> = vec![];
    let mut places: HashMap<&[u16], u16> = HashMap::new();
    for (i, p) in d.parts.iter().enumerate() {
        let held = d.parts.held(p.id).is_some_and(|h| Arc::ptr_eq(h, p));
        let kind = p.kind();
        id.push(p.id.0);
        ty.push(p.ty);
        if let Some(g) = p.header.group.as_deref().filter(|g| !g.is_empty()) {
            group[i] = *places.entry(g).or_insert_with(|| {
                groups.push(string_value(g));
                groups.len() as u16
            });
        }
        (faces[i], stored[i]) = own_mesh(p).map_or((0, 0), |m| (m.faces(), (m.corners_len() / 3) as u32));
        let shown = held && is_drawn(d, p).unwrap_or(false);
        let is = |on: bool, bit: u8| if on { bit } else { 0 };
        bits.push(
            is(p.header.bits & BIT_HIDE != 0, flags::HIDDEN)
                | is(p.header.bits & BIT_LOCK != 0, flags::LOCKED)
                | is(held, flags::HELD)
                | is(shown, flags::DRAWN)
                | is(matches!(kind, PartKind::List | PartKind::Quad), flags::FACES)
                | is(kind == PartKind::State, flags::STATES),
        );
        if !held {
            continue;
        }
        if kept_at_finalize(p) {
            triangles[i] = p.meshes().map(|m| (0..m.faces()).map(|f| count_face_triangles(m, f)).sum::<u32>()).sum();
        }
        slots[i] = shown_slots(p).unwrap_or(0);
        if kind != PartKind::Path {
            effects[i] = stored_effects(d, p.id).unwrap_or(0);
        }
    }
    Ok(PartTable {
        id: id.into(),
        ty: ty.into(),
        flags: bits.into(),
        group: group.into(),
        groups,
        triangles: triangles.into(),
        faces: faces.into(),
        stored: stored.into(),
        slots: slots.into(),
        effects: effects.into(),
    })
}

/// The palette slots the faces a ship in the Preview shows of `p` (`shownFaces`) show, a bit each.
fn shown_slots(p: &Arc<Part>) -> Result<u16, SohError> {
    let Some(m) = solid_faces(p, preview_state(), true, &DoorsShown::new())? else { return Ok(0) };
    (0..m.faces()).try_fold(0, |bits, f| Ok(bits | 1 << shown_slot(decode_face_attr(m.attr(f))?.tex_index)))
}

/// The surface effects the stored faces of part `id` have, a bit each.
fn stored_effects(d: &Arc<Design>, id: PartId) -> Result<u32, SohError> {
    let m = faces_of(d, id, None)?;
    (0..m.faces()).try_fold(0u32, |bits, f| {
        let e = decode_face_attr(m.attr(f))?.surface_effect.unwrap_or(0);
        Ok(if e == 0 { bits } else { bits | 1u32.wrapping_shl(u32::from(e)) })
    })
}

/// What the picks add up to, as their corners and triangles go by.
struct Tally {
    spread_along: Option<Vec3>,
    want_middle: bool,
    want_sides: bool,
    min: Vec3,
    max: Vec3,
    lo: f64,
    hi: f64,
    seen: HashSet<[u64; 3]>,
    sum: Vec3,
    first: Option<Vec3>,
    flat: bool,
    facing: Vec3,
    triangles: u64,
}

impl Tally {
    fn corner(&mut self, c: &Vec3) {
        for i in 0..3 {
            self.min[i] = jsmath_min(self.min[i], c[i]);
            self.max[i] = jsmath_max(self.max[i], c[i]);
        }
        if let Some(k) = self.spread_along.map(|a| c[0] * a[0] + c[1] * a[1] + c[2] * a[2]) {
            self.lo = jsmath_min(self.lo, k);
            self.hi = jsmath_max(self.hi, k);
        }
        // -0 and 0 are one point.
        if self.want_middle && self.seen.insert(c.map(|x| (x + 0.0).to_bits())) {
            for i in 0..3 {
                self.sum[i] += c[i];
            }
        }
    }

    /// The faces `faces` of `m`; with `corners`, their corners count too.
    fn faces(&mut self, m: &Mesh, faces: impl Iterator<Item = u32>, corners: bool) {
        let pos = m.shape.pos.view();
        for f in faces {
            for t in m.tris(f) {
                self.triangles += 1;
                let [a, b, c] = pos.tri(t).map(|p| *p);
                if corners {
                    [a, b, c].iter().for_each(|p| self.corner(p));
                }
                if !self.want_sides {
                    continue;
                }
                let u = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let v = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let twice = hypot3(cross[0], cross[1], cross[2]);
                // The drawn side's, at length 1. A triangle with no area draws nothing.
                let n = if twice > 0.0 { cross.map(|x| x / twice) } else { cross };
                if !n.iter().all(|x| x.is_finite()) || hypot3(n[0], n[1], n[2]) == 0.0 {
                    continue;
                }
                for i in 0..3 {
                    self.facing[i] -= n[i] * twice;
                }
                match self.first {
                    None => self.first = Some(n),
                    Some(k) => {
                        if acos(jsmath_min(1.0, n[0] * k[0] + n[1] * k[1] + n[2] * k[2])) * (180.0 / std::f64::consts::PI) > 1.0 {
                            self.flat = false;
                        }
                    }
                }
            }
        }
    }
}

/// Math.min and Math.max: a NaN stays.
fn jsmath_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}
fn jsmath_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

/// The meshes a whole pick, or one by face numbers, is read from.
fn picked(d: &Arc<Design>, p: &Arc<Part>, pick: &Pick, drawn: bool) -> Result<Vec<Arc<Mesh>>, SohError> {
    if drawn && p.header.bits & BIT_HIDE != 0 {
        return Ok(vec![]);
    }
    let of_state = |st| match &p.body {
        PartBody::State(s) => s.meshes.iter().find(|m| m.state == st).map(|m| m.mesh.clone()),
        _ => None,
    };
    Ok(match pick.state {
        Some(st) => of_state(st).into_iter().collect(),
        None if drawn => match view_faces(d, p)?.map(|s| s.faces).filter(|m| m.faces() > 0) {
            Some(m) => vec![m],
            // A door or landing gear stored in a state with no faces counts the faces of all its states.
            None if matches!(p.ty, DOOR | LANDING_GEAR) => match &p.body {
                // By state, not as the file has them: the order the corners are added in shows in the last bits of `middle`.
                PartBody::State(s) => {
                    let mut all: Vec<_> = s.meshes.iter().collect();
                    all.sort_by_key(|m| m.state);
                    all.into_iter().map(|m| m.mesh.clone()).collect()
                }
                _ => vec![],
            },
            None => vec![],
        },
        None if p.kind() == PartKind::Path => vec![],
        None => vec![in_ship(p, &faces_of(d, p.id, None)?)],
    })
}

pub fn figures(a: FiguresAsk) -> Result<Figures, SohError> {
    let d = a.on.0.design();
    let want = |f: Figure| a.want.contains(&f);
    let mut t = Tally {
        spread_along: a.along,
        want_middle: want(Figure::Middle),
        want_sides: want(Figure::Normal) || want(Figure::Facing),
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
        lo: f64::INFINITY,
        hi: f64::NEG_INFINITY,
        seen: HashSet::new(),
        sum: [0.0; 3],
        first: None,
        flat: true,
        facing: [0.0; 3],
        triangles: 0,
    };
    for pick in &a.picks {
        let Some(p) = d.parts.held(pick.part) else { continue };
        let Some(elements) = &pick.elements else {
            for m in picked(d, p, pick, a.drawn)? {
                match &pick.faces {
                    Some(list) => t.faces(&m, list.iter().copied().filter(|f| *f < m.faces()), true),
                    None => t.faces(&m, 0..m.faces(), true),
                }
            }
            continue;
        };
        let what = "facesOfElements(part, elements)";
        let sel = MeshElements::from_value(elements, what)?;
        let Some(m) = own_mesh(p) else { continue };
        let faces = faces_of_elements(m, &sel, what)?;
        match &sel {
            MeshElements::Points { points } => points.iter().for_each(|c| t.corner(c)),
            MeshElements::Edges { edges } => edges.iter().for_each(|e| match e {
                EdgeRef::AB { a, b } => {
                    t.corner(a);
                    t.corner(b);
                }
                EdgeRef::Near { near } => t.corner(near),
            }),
            MeshElements::FaceSelector(_) => {}
        }
        t.faces(m, faces.into_iter(), matches!(sel, MeshElements::FaceSelector(_)));
    }
    let some = t.min[0] <= t.max[0];
    let length = hypot3(t.facing[0], t.facing[1], t.facing[2]);
    Ok(Figures {
        box_: (want(Figure::Box) && some).then_some(Bounds { min: t.min, max: t.max }),
        spread: (want(Figure::Spread) && t.lo <= t.hi).then_some([t.lo, t.hi]),
        middle: (want(Figure::Middle) && !t.seen.is_empty()).then(|| t.sum.map(|x| x / t.seen.len() as f64)),
        normal: t.first.filter(|_| want(Figure::Normal) && t.flat),
        facing: (want(Figure::Facing) && length > 1e-9).then(|| t.facing.map(|x| x / length)),
        triangles: (want(Figure::Triangles) && some).then_some(t.triangles as f64),
    })
}

pub fn corners(a: CornersAsk) -> Result<Arc<[f64]>, SohError> {
    let d = a.on.0.design();
    let Some(p) = d.parts.held(a.part).filter(|p| p.kind() != PartKind::Path) else { return Ok(Vec::new().into()) };
    let m = in_ship(p, &faces_of(d, p.id, None)?);
    let pos = m.shape.pos.view();
    let all: Vec<u32> = match a.faces {
        Some(list) => list.into_iter().filter(|f| *f < m.faces()).collect(),
        None => (0..m.faces()).collect(),
    };
    Ok(all.into_iter().flat_map(|f| m.tris(f)).flat_map(|t| pos.tri(t).map(|p| *p)).flatten().collect::<Vec<_>>().into())
}
