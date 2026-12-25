// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A door between two rooms, or between a room and the hull (build/doors.ts): the opening cut in both walls, the slab that
//! fills it with its motion, the lining, the doorway and hull voids, the walk path and the switches, as one step.

use crate::build::clearances::clearances_ft::{DOORWAY_INSET_FT, DOOR_MIN_HEIGHT_FT, DOOR_MIN_WIDTH_FT, DOOR_THICKNESS_FT, HULL_DOOR_OUTSIDE_FT, PATH_HEIGHT_FT, SWITCH_HEIGHT_FT, SWITCH_REACH_FT, VOID_INSET_FT, VOID_OVERLAP_FT};
use crate::build::door_motion::{default_motion, joined, motion_states};
use crate::build::doorway::{at, f2, floors_apart_error, frame_of, path_end_in, path_up_ft, read_across, s_of, slab_faces, solids_near, u_of, void_tops, voids_too_low_error, AcrossSide, PathEndInR, Reach, SolidsNearF, WallFrame};
use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::rooms::{group_text, list_mesh, room_shell, room_voids_of, settings, InTurnResult};
use crate::build::shapes::{faces_from_polygons, reverse_facing, MIN_EDGE_FT};
use crate::checks::diagnostics_door_motion::door_play_sizes;
use crate::companion::doors::with_door_record;
use crate::companion::{DoorMade, DoorMotion, DoorPreset, DoorRecord, DoorSide, Edge};
use crate::format::build::next_part_id;
use crate::format::design::Design;
use crate::format::geometry::{encode_face_attr, FaceAttr};
use crate::format::header::PALETTE_SIZE;
use crate::format::part_types::{HULL, HULL_VOID, MESH, PATH_WALK, ROOM_VOID};
use crate::format::parts::{Part, StateId, StateMesh};
use crate::geometry::leaf_frame::{leaf_frame, LeafFrame};
use crate::geometry::rasterise::tri_normal;
use crate::geometry::voids::is_inside_faces;
use crate::given::TypeOrName;
use crate::js::jsmath::{acos, asin, atan2, hypot2};
use crate::js::jsnum::{fround, js_max, js_min, js_sign, parse_js_number, to_fixed, to_js_string};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::build::{make_door, DoorOptions};
use crate::model::commands::{ReplaceGeometryOpts, add_part, motions_with_reseats, replace_geometry};
use crate::model::names::{check_names, check_options, like_name};
use crate::model::settings::SettingValue;
use crate::model::state_parts::{decode_door, encode_door, with_state_meshes, DOOR_AUTOMATIC, DOOR_CLOSED, DOOR_HULL, DOOR_OPEN};
use crate::vec3::{add, area_twice, cross, dot, sub, Vec2};
use std::collections::HashSet;
use crate::model::args::FromValue;
use crate::wire::Value;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addDoorBetween", |a, _| {
        let (room_a, room_b) = (a.id(0)?, a.id(1)?);
        let (at, opts) = (a.value(2)?.unwrap_or(Value::Undef), a.value(3)?);
        let hull = matches!(&opts, Some(Value::Obj(m)) if m.get("hull") == Some(&Value::Bool(true)));
        let what = door_what(hull, room_a, room_b);
        // The names of its place, then those of the options, then what the place holds.
        if let Value::Obj(m) = &at {
            check_names(m, &PLACE_NAMES, "its place", &what, PLACE_MEANT, None)?;
            check_door_options(opts.as_ref(), &what)?;
        }
        let at0 = DoorAt::from_value(&at, &what)?;
        let opts = opts.map(|v| DoorBetweenOptions::from_value(&v, &what)).transpose()?.unwrap_or_default();
        Ok(Arc::new(AddDoorBetween { room_a, room_b, at0, opts }))
    });
}

#[derive(Clone)]
pub struct DoorAt {
    /// A point on the shared wall: the door stands on the floor below it, centerd on it along the wall.
    pub center: Vec3,
    /// The opening's width along the wall, in feet: at least CLEARANCES.doorMinWidthFt (38 in); by default the play-tested interior door's 38 in, or a hatch's 40 in for a hull door (DOOR_PLAY_SIZES).
    pub width: Option<f64>,
    /// The opening's height from the floor, in feet: at least CLEARANCES.doorMinHeightFt (2 m); by default 80 in.
    pub height: Option<f64>,
}

#[derive(Clone, Default)]
pub struct DoorBetweenOptions {
    /// A door to the hull: the second part is a Hull.
    pub hull: Option<bool>,
    /// The palette slot the whole door is drawn in, 0 to 14.
    pub tex_index: Option<u8>,
}

/// Adds a door between room A and room B, or between room A and the hull (`hull: true`, with B the Hull part), as one
/// undoable step that leaves crew able to use it: 1. finds the wall of each that `at.center` is on (a face within 2 ×
/// voidInsetFt of it), upright, flat and facing the    other: room B's wall, or the hull's side, behind room A's wall and
/// no more than 2 × voidInsetFt from it; 2. cuts the opening, `width` by `height` (by default the play-tested 38 by 80
/// in, or 40 by 80 in for a hull door;    DOOR_PLAY_SIZES) standing on the floor (the higher of the two rooms' floors at
/// the wall) and    centerd on `center` along the wall, out of every face of each wall it covers. The faces round the
/// hole keep their    facing (built facing out and turned with ReverseFacing, V0 and V2 swapped), attributes and texture
/// mapping; 3. adds the door: its Closed state is a slab filling the opening, CLEARANCES.doorThicknessFt thick (or the
/// walls'    gap, when wider, and then flush with both walls), drawn as the wall on each side of it is, or in `texIndex`
/// (DoorBetweenOptions); between walls nearer than that it stands proud of both, so none of its faces lies in a wall's
/// plane.    It gets all 11 motion states (door-motion.ts: the default motion for its slab in the opening, a swing into
/// the side    with more floor when the lining leaves no pocket) and is stored Closed, shown where it was built, as the
/// door    builder stores a door, and the companion's `doors` record names its motion, preset, sides, doorway void, hull
/// void,    walk path and lining. The hole between the walls is lined facing in: in the hull for a hull door (as the Door
/// Jig gives the lining to the hull), and otherwise in a Mesh part under room B's group (the Door Jig gives it to the
/// second room, but a room here is read back as a prism, which the lining's sill and lintel would spoil). A door
/// between rooms is Automatic, as a new door is; a hull door is Hull access; 4. puts a switch on each wall (for a hull
/// door, on the hull's side), CLEARANCES.switchReachFt / 2 beside the door    (or as far as the wall reaches, half of
/// it), CLEARANCES.switchHeightFt above the door's floor; 5. adds a doorway void tied to the door's Open state,
/// CLEARANCES.doorwayInsetFt in from the jambs, from the floor to    the lower of the room voids' tops, reaching
/// CLEARANCES.voidOverlapFt into each room's void (for a hull door, out    to the hull's side), and, for a hull door, a
/// hull void tied to the Open state from that far inside the hull's side    out past the path's outside end; 6. adds a
/// walk path through the door, tied to its Open state, CLEARANCES.pathHeightFt above the floor: from room A's    void,
/// past the doorway void, to room B's void, or out to CLEARANCES.hullDoorOutsideFt beyond the hull. Task 7    joins its
/// ends to the rooms' paths. Throws SohError, changing nothing, for bad input (a name that the place or the options don't
/// have is refused too), for parts that aren't the rooms (or hull) asked for, for a `center` where they don't share a
/// flat wall (naming why), for a door narrower than 38 in, lower than 2 m or bigger than the wall, and for a door that
/// opens onto no room void of a room.
#[derive(Clone)]
pub struct AddDoorBetween {
    pub room_a: PartId,
    pub room_b: PartId,
    pub at0: DoorAt,
    pub opts: DoorBetweenOptions,
}

impl Op for AddDoorBetween {
    fn label(&self) -> String {
        if self.opts.hull == Some(true) {
            format!("Add hull door to room {}", self.room_a)
        } else {
            format!("Add door between rooms {} and {}", self.room_a, self.room_b)
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let r = add_door_between(before.design(), self.room_a, self.room_b, &self.at0, &self.opts)?;
        let motions = motions_with_reseats(before.design(), &r.design, vec![]);
        Ok(Made::new(r.design, r.change).moving(motions).recording(move |c, _| with_door_record(&c, r.id, Some(&r.record))))
    }
}

impl FromValue for DoorAt {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let what = place;
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{what}: the door's place must be {{ center, width?, height? }}"))) };
        check_names(m, &PLACE_NAMES, "its place", what, PLACE_MEANT, None)?;
        let center = m.get("center").and_then(|c| crate::api::plain::point(c, "").ok());
        let size = |k: &str| match m.get(k) {
            None | Some(Value::Undef | Value::Null) => Ok(None),
            Some(Value::Num(x)) if x.is_finite() => Ok(Some(*x)),
            _ => Err(SohError::new(format!("{what}: width and height must be finite numbers of feet"))),
        };
        let center = center.ok_or_else(|| SohError::new(format!("{what}: center must be a point [x, y, z] of finite numbers")))?;
        Ok(DoorAt { center, width: size("width")?, height: size("height")? })
    }
}

impl FromValue for DoorBetweenOptions {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let what = place;
        check_door_options(Some(v), what)?;
        let Value::Obj(m) = v else { return Ok(DoorBetweenOptions::default()) };
        let tex_index = match m.get("texIndex") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(Value::Num(x)) if x.fract() == 0.0 && *x >= 0.0 && *x < PALETTE_SIZE as f64 => Some(*x as u8),
            _ => return Err(bad_slot(what)),
        };
        Ok(DoorBetweenOptions { hull: Some(m.get("hull") == Some(&Value::Bool(true))), tex_index })
    }
}

fn check_door_options(v: Option<&Value>, what: &str) -> Result<(), SohError> {
    let in_place = |k: &str| like_name(k, &PLACE_NAMES, PLACE_MEANT).map(|_| "it in the door's place, { center, width?, height? }".to_owned());
    check_options(v, &["hull", "texIndex"], "a door", what, OPTION_MEANT, Some(&in_place))
}

/// How a refusal of addDoorBetween begins.
fn door_what(hull: bool, room_a: PartId, room_b: PartId) -> String {
    if hull { format!("can't add a hull door to room {room_a}") } else { format!("can't add a door between rooms {room_a} and {room_b}") }
}

const PLACE_NAMES: [&str; 3] = ["center", "width", "height"];
/// What people may call them.
const PLACE_MEANT: &[(&str, &str)] = &[("centre", "center"), ("at", "center"), ("w", "width"), ("h", "height")];
const OPTION_MEANT: &[(&str, &str)] = &[("slot", "texIndex"), ("texture", "texIndex"), ("hullDoor", "hull")];

fn bad_slot(what: &str) -> SohError {
    SohError::new(format!("{what}: texIndex must be a palette slot, a whole number from 0 to {}", PALETTE_SIZE - 1))
}

/// How far a vertex may stray from a wall's plane and still be on it, in feet: ten times the game's FUZZ.
const PLANE_TOL: f64 = 1e-4;
/// A face is upright when its normal's z is within this of 0, as room_shell reads walls (rooms.rs WALL_Z).
const UPRIGHT_Z: f64 = 1e-9;
/// Two walls face each other when their normals are this near opposite.
const PARALLEL: f64 = 1.0 - 1e-6;
/// Corners nearer than this are one, and a piece of a cut face with no more area than its square is dropped.
const TIDY_FT: f64 = 10.0 * MIN_EDGE_FT;
/// A jamb, lintel or sill this near a wall's end, top or bottom snaps to it, so the cut leaves neither a sliver of wall
/// (a strip a few thousandths of a foot wide) nor a crack where tidy drops one narrower than TIDY_FT: 0.05 ft (1.5 cm).
/// The door grows by at most this much. Unsourced: a judgement call, not a game or archive number. The game's Door Jig
/// cuts exactly where the jig is and snaps nothing; the value is picked to sit far below anything a player sees (a 1.5 cm
/// strip of wall) and far above TIDY_FT (0.001 ft), the narrowest strip this code would otherwise keep.
const SNAP_FT: f64 = 0.05;

fn at3(p: &Vec3) -> String {
    format!("({}, {}, {})", f2(p[0]), f2(p[1]), f2(p[2]))
}

// ------------------------------------------------------------------ 2D polygons in the wall's (u, v)

fn area_in_wall(p: &[Vec2]) -> f64 {
    area_twice(p) / 2.0
}

/// The part of convex `poly` where a·u + b·v ≤ c (Sutherland and Hodgman), its winding kept.
fn clip(poly: &[Vec2], a: f64, b: f64, c: f64) -> Vec<Vec2> {
    let mut out = vec![];
    for (i, p) in poly.iter().enumerate() {
        let q = &poly[(i + 1) % poly.len()];
        let sp = c - (a * p[0] + b * p[1]);
        let sq = c - (a * q[0] + b * q[1]);
        if sp >= 0.0 {
            out.push(*p);
        }
        if (sp >= 0.0) != (sq >= 0.0) {
            let k = sp / (sp - sq);
            out.push([p[0] + k * (q[0] - p[0]), p[1] + k * (q[1] - p[1])]);
        }
    }
    out
}

/// The polygon without corners nearer the one before than TIDY_FT or on a straight run; None when it has next to no area.
fn tidy(poly: &[Vec2]) -> Option<Vec<Vec2>> {
    let apart = |a: &Vec2, b: &Vec2| hypot2(a[0] - b[0], a[1] - b[1]);
    let mut q: Vec<Vec2> = vec![];
    for p in poly {
        if q.last().is_none_or(|l| apart(p, l) >= TIDY_FT) {
            q.push(*p);
        }
    }
    while q.len() > 1 && apart(&q[0], &q[q.len() - 1]) < TIDY_FT {
        q.pop();
    }
    let n = q.len();
    let turn = |o: &Vec2, a: &Vec2, b: &Vec2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let q: Vec<Vec2> = (0..n).filter(|i| turn(&q[(i + n - 1) % n], &q[*i], &q[(i + 1) % n]).abs() > 1e-9 * TIDY_FT).map(|i| q[i]).collect();
    (q.len() >= 3 && area_in_wall(&q).abs() > TIDY_FT * TIDY_FT).then_some(q)
}

/// The rectangle [u0, u1] × [v0, v1].
#[derive(Clone, Copy)]
struct Rect {
    u0: f64,
    u1: f64,
    v0: f64,
    v1: f64,
}

/// Convex `poly` cut by the rectangle: the piece inside it and the pieces round it (left, right, below, above).
fn cut_by_rect(poly: &[Vec2], r: &Rect) -> (Option<Vec<Vec2>>, Vec<Vec<Vec2>>) {
    let mid = clip(&clip(poly, -1.0, 0.0, -r.u0), 1.0, 0.0, r.u1);
    let round = [clip(poly, 1.0, 0.0, r.u0), clip(poly, -1.0, 0.0, -r.u1), clip(&mid, 0.0, 1.0, r.v0), clip(&mid, 0.0, -1.0, -r.v1)];
    (tidy(&clip(&clip(&mid, 0.0, -1.0, -r.v0), 0.0, 1.0, r.v1)), round.iter().filter_map(|p| tidy(p)).collect())
}

// ------------------------------------------------------------------ faces on a wall

/// The triangle a patch's UVs are read from: its corners in (u, v) and their UVs.
#[derive(Clone, Copy)]
struct Source {
    at: [Vec2; 3],
    uv: [Vec2; 3],
}

/// A face's corners in (u, v), as a convex polygon.
struct Patch {
    poly: Vec<Vec2>,
    src: Source,
}

/// One face of a part on the wall's plane.
struct WallFace {
    index: u32,
    patches: Vec<Patch>,
}

/// A flat face's patches: the whole face when its corners make a convex polygon covering just its triangles (a wall
/// quad), else each triangle, each counter-clockwise in (u, v).
fn patches_of(f: &WallFrame, m: &Mesh, face: u32) -> Vec<Patch> {
    let pos = m.shape.pos.view();
    let tri = |t: u32| Source { at: pos.tri(t).map(|p| [u_of(f, p), p[2]]), uv: [0, 1, 2].map(|k| m.uv.at(t * 3 + k)) };
    let tris: Vec<Source> = m.tris(face).map(tri).collect();
    let mut pts: Vec<Vec2> = vec![];
    for p in tris.iter().flat_map(|t| t.at) {
        if !pts.iter().any(|q| hypot2(q[0] - p[0], q[1] - p[1]) < 1e-9) {
            pts.push(p);
        }
    }
    let tri_area = tris.iter().fold(0.0, |s, t| s + area_in_wall(&t.at).abs());
    if pts.len() >= 3 && tris.len() > 1 {
        let n = pts.len();
        let mean = |k: usize| pts.iter().fold(0.0, |s, p| s + p[k]) / n as f64;
        let c = [mean(0), mean(1)];
        let turn = |p: &Vec2| atan2(p[1] - c[1], p[0] - c[0]);
        let mut hull = pts.clone();
        hull.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
        let convex = (0..n).all(|i| {
            let (a, p, b) = (&hull[(i + n - 1) % n], &hull[i], &hull[(i + 1) % n]);
            (p[0] - a[0]) * (b[1] - p[1]) - (p[1] - a[1]) * (b[0] - p[0]) > -1e-9
        });
        if convex && (area_in_wall(&hull).abs() - tri_area).abs() <= 1e-9 * js_max(1.0, tri_area) {
            return vec![Patch { poly: hull, src: tris[0] }];
        }
    }
    let ccw = |t: &Source| {
        let mut p = t.at.to_vec();
        if area_in_wall(&p) < 0.0 {
            p.reverse();
        }
        p
    };
    tris.iter().map(|t| Patch { poly: ccw(t), src: *t }).collect()
}

/// The faces of a part on the plane s = `s`, every triangle's visible side facing `side` (±n).
fn wall_faces(f: &WallFrame, m: &Mesh, s: f64, side: &Vec3) -> Vec<WallFace> {
    let pos = m.shape.pos.view();
    (0..m.faces())
        .filter(|face| {
            !m.tris(*face).is_empty()
                && pos.iter_of(m.corners(*face)).all(|p| (s_of(f, p) - s).abs() <= PLANE_TOL)
                && pos.tris_of(m.tris(*face)).all(|[a, b, c]| dot(&tri_normal(&[*a, *b, *c]), side) >= PARALLEL)
        })
        .map(|index| WallFace { index, patches: patches_of(f, m, index) })
        .collect()
}

/// The UV at (u, v) on the source triangle's plane, by its barycentric coordinates there.
fn uv_at(src: &Source, p: Vec2) -> Vec2 {
    let [a, b, c] = src.at;
    let den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
    if den.abs() < 1e-12 {
        return src.uv[0];
    }
    let l1 = ((b[1] - c[1]) * (p[0] - c[0]) + (c[0] - b[0]) * (p[1] - c[1])) / den;
    let l2 = ((c[1] - a[1]) * (p[0] - c[0]) + (a[0] - c[0]) * (p[1] - c[1])) / den;
    let l3 = 1.0 - l1 - l2;
    [0, 1].map(|i| fround(l1 * src.uv[0][i] + l2 * src.uv[1][i] + l3 * src.uv[2][i]))
}

/// A polygon as corners on the wall, wound for `faces_from_polygons`.
type Corners = Vec<Vec3>;

/// The wall with the opening cut out of it: the faces it meets in pieces (seen from the `front` side, room A's, or from
/// behind), the others as they are.
fn cut_wall(f: &WallFrame, m: &Arc<Mesh>, faces: &[WallFace], s: f64, front: bool, r: &Rect, what: &str) -> Result<Arc<Mesh>, SohError> {
    let mut out = MeshBuilder::new(m.corners_len() / 3 + 8, m.faces() as usize + 8);
    let mut on_wall = faces.iter().peekable();
    for i in 0..m.faces() {
        let Some(x) = on_wall.next_if(|x| x.index == i) else {
            out.copy_face(m, i);
            continue;
        };
        let pieces: Vec<_> = x.patches.iter().map(|p| (p.src, cut_by_rect(&p.poly, r))).collect();
        if pieces.iter().all(|(_, (inside, _))| inside.is_none()) {
            out.copy_face(m, i);
            continue;
        }
        let first = out.faces();
        for (src, poly) in pieces.iter().flat_map(|(src, (_, outside))| outside.iter().map(move |p| (src, p))) {
            // A convex polygon in quads and a last triangle, fanned from its first corner.
            let parts: Vec<Corners> = (1..poly.len() - 1)
                .step_by(2)
                .map(|i| {
                    let mut c: Corners = [0, i, i + 1, i + 2].iter().filter_map(|k| poly.get(*k)).map(|q| at(f, q[0], q[1], s)).collect();
                    if front {
                        c.reverse();
                    }
                    c
                })
                .collect();
            let built = reverse_facing(&faces_from_polygons(&parts, Some(what))?);
            let pos = built.shape.pos.view();
            for nf in 0..built.faces() {
                for c in built.corners(nf) {
                    let p = pos.at(c);
                    out.corner(*p, *built.nrm.view().at(c), uv_at(src, [u_of(f, p), p[2]]), m.trailer(m.corners(i).start));
                }
                out.face(built.kind(nf), m.attr(i), built.face_edges(nf), None);
            }
        }
        out.pieces_in(first..out.faces(), m, i);
    }
    Ok(out.finish(Some(m)))
}

/// A quad's faces seen from `vis` (counter-clockwise about it), by faces_from_polygons; drawn as `attr` says, when given.
fn put_quad(out: &mut MeshBuilder, mut c: Corners, vis: &Vec3, attr: Option<&[u8]>, what: &str) -> Result<(), SohError> {
    // The visible normal of a triangle stored as given, against counter-clockwise.
    if dot(&tri_normal(&[c[0], c[1], c[2]]), vis) > 0.0 {
        c.reverse();
    }
    let m = faces_from_polygons(&[c], Some(what))?;
    let Some(attr) = attr else {
        out.copy_faces(&m, 0..m.faces());
        return Ok(());
    };
    for f in 0..m.faces() {
        for c in m.corners(f) {
            out.corner(*m.shape.pos.view().at(c), *m.nrm.view().at(c), m.uv.at(c), m.trailer(c));
        }
        out.face(m.kind(f), attr, m.face_edges(f), None);
        out.as_in(&m, f);
    }
    Ok(())
}

/// The level intervals of u the patches cover at height v, merged.
fn cover_at<'a>(patches: impl Iterator<Item = &'a [Vec2]>, v: f64) -> Vec<Vec2> {
    let mut iv: Vec<Vec2> = vec![];
    for p in patches {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for (i, a) in p.iter().enumerate() {
            let b = &p[(i + 1) % p.len()];
            let x = if (a[1] - v) * (b[1] - v) <= 0.0 && a[1] != b[1] {
                a[0] + ((v - a[1]) / (b[1] - a[1])) * (b[0] - a[0])
            } else if a[1] == v {
                a[0]
            } else {
                continue;
            };
            (lo, hi) = (js_min(lo, x), js_max(hi, x));
        }
        if lo <= hi {
            iv.push([lo, hi]);
        }
    }
    iv.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<Vec2> = vec![];
    for x in iv {
        match out.last_mut() {
            Some(last) if x[0] <= last[1] + 1e-6 => last[1] = js_max(last[1], x[1]),
            _ => out.push(x),
        }
    }
    out
}

fn polys(faces: &[WallFace]) -> impl Iterator<Item = &[Vec2]> {
    faces.iter().flat_map(|x| x.patches.iter().map(|p| &p.poly[..]))
}

/// The level stretch of wall (as u from, to) holding the rectangle at its middle height, or None.
fn wall_span(faces: &[WallFace], r: &Rect) -> Option<Vec2> {
    cover_at(polys(faces), (r.v0 + r.v1) / 2.0).into_iter().find(|x| x[0] <= r.u0 + 1e-9 && x[1] >= r.u1 - 1e-9)
}

/// The rectangle with each edge within SNAP_FT of the wall's end, top or bottom moved onto it. The wall's extent is read
/// where the rectangle lies: across it at its middle height, and up and down it just inside each jamb and at its middle;
/// the lintel and sill snap only where the wall's top or bottom is level across the opening.
fn snap_to_wall(faces: &[WallFace], r: &Rect) -> Rect {
    let mut out = *r;
    if let Some([from, to]) = wall_span(faces, r) {
        if r.u0 - from < SNAP_FT {
            out.u0 = from;
        }
        if to - r.u1 < SNAP_FT {
            out.u1 = to;
        }
    }
    let upright: Vec<Vec<Vec2>> = polys(faces).map(|p| p.iter().map(|q| [q[1], q[0]]).collect()).collect();
    let column = |u: f64| cover_at(upright.iter().map(|p| &p[..]), u).into_iter().find(|y| y[0] <= r.v0 + 1e-9 && y[1] >= r.v1 - 1e-9);
    if let [Some(a), Some(b), Some(c)] = [out.u0 + TIDY_FT, (out.u0 + out.u1) / 2.0, out.u1 - TIDY_FT].map(column) {
        let level = |k: usize| js_max(js_max(a[k], b[k]), c[k]) - js_min(js_min(a[k], b[k]), c[k]) <= 1e-9;
        if level(1) && a[1] - r.v1 < SNAP_FT {
            out.v1 = a[1];
        }
        if level(0) && r.v0 - a[0] < SNAP_FT {
            out.v0 = a[0];
        }
    }
    out
}

// ------------------------------------------------------------------ finding the wall

struct Found {
    index: u32,
    normal: Vec3,
    /// A point on the face's plane.
    plane: Vec3,
}

/// The face nearest `p` (within `reach`) whose triangle `p` lies over, or None.
fn face_at(m: &Mesh, p: &Vec3, reach: f64) -> Option<Found> {
    let mut best: Option<(f64, Found)> = None;
    for index in 0..m.faces() {
        for [a, b, c] in m.shape.pos.view().tris_of(m.tris(index)) {
            let n = tri_normal(&[*a, *b, *c]);
            let far = dot(&sub(p, a), &n);
            if !n.iter().all(|x| x.is_finite()) || far.is_nan() || far.abs() > reach || best.as_ref().is_some_and(|b| far.abs() >= b.0) {
                continue;
            }
            let q = sub(p, &n.map(|x| x * far));
            // q over the triangle: on the same side of each edge as the triangle's normal says.
            let s = [(a, b), (b, c), (c, a)].map(|(x, y)| dot(&cross(&sub(y, x), &sub(&q, x)), &n));
            let long = |x: &Vec3| dot(&sub(x, a), &sub(x, a));
            let tol = -1e-9 * js_max(js_max(1.0, long(b)), long(c));
            if s.iter().all(|x| *x >= tol) || s.iter().all(|x| *x <= -tol) {
                best = Some((far.abs(), Found { index, normal: n, plane: *a }));
            }
        }
    }
    best.map(|b| b.1)
}

/// Whether every triangle of the face is on one plane, to within PLANE_TOL.
fn is_flat(m: &Mesh, face: u32) -> bool {
    let pos = m.shape.pos.view();
    pos.tris_of(m.tris(face)).next().is_some_and(|[a, b, c]| {
        let n = tri_normal(&[*a, *b, *c]);
        pos.iter_of(m.corners(face)).all(|v| dot(&sub(v, a), &n).abs() <= PLANE_TOL)
    })
}

/// The degrees of an angle by `asin` or `acos`, of a value held to 1.
fn degrees(turn: fn(f64) -> f64, x: f64) -> f64 {
    (turn(js_min(1.0, x)) * 180.0) / std::f64::consts::PI
}

/// The wall of a part at `center`, or the reason there isn't one.
fn wall_at(m: &Mesh, center: &Vec3, name: &str, walls: Option<&HashSet<u32>>) -> Result<Found, String> {
    let reach = 2.0 * VOID_INSET_FT + PLANE_TOL;
    let found = face_at(m, center, reach).ok_or_else(|| format!("{name} has no face within {} ft of it (2 × voidInsetFt)", f2(reach)))?;
    if !is_flat(m, found.index) {
        return Err(format!("{name}'s face {} there is not flat (its triangles are not on one plane)", found.index));
    }
    if !walls.map_or(found.normal[2].abs() <= UPRIGHT_Z, |w| w.contains(&found.index)) {
        let tilt = f2(degrees(asin, found.normal[2].abs()));
        return Err(format!("{name}'s face {} there is sloped ({tilt}° from upright), and a door stands in an upright wall", found.index));
    }
    Ok(found)
}

// ------------------------------------------------------------------ the command

/// Less than this either way is no door.
const LEAST_DOOR_FT: f64 = 0.5;

fn inches(ft: f64) -> String {
    format!("{} in", to_js_string(parse_js_number(&to_fixed(ft * 12.0, 1))))
}

/// Why addDoorBetween refuses a door `w` ft wide: narrower than CLEARANCES.doorMinWidthFt, in inches and feet.
pub fn door_too_narrow(w: f64) -> String {
    let least = DOOR_MIN_WIDTH_FT;
    format!("a door {} ({} ft) wide is narrower than the {} ({} ft) the builders make (doorMinWidthFt)", inches(w), f2(w), inches(least), f2(least))
}

/// Why addDoorBetween refuses a door `h` ft high: lower than CLEARANCES.doorMinHeightFt, 2 m, in inches and feet.
pub fn door_too_low(h: f64) -> String {
    let least = DOOR_MIN_HEIGHT_FT;
    format!("a door {} ({} ft) high is lower than the {} ({} ft, 2 m) the builders make (doorMinHeightFt)", inches(h), f2(h), inches(least), f2(least))
}

pub struct AddDoorBetweenResult {
    pub design: Arc<Design>,
    pub change: crate::model::change::ChangeEvent,
    pub id: PartId,
    /// What the companion records of the door. Its leaf's normal toward its front and its along-direction are in it, so a
    /// rebuild frames the leaf the same way and never works its facing out again.
    pub record: DoorRecord,
}

/// The leaf's frame, facing the way `toward` does.
fn frame_facing(leaf: &Arc<Mesh>, n: &Vec3, toward: &Vec3) -> Result<LeafFrame, SohError> {
    let f = leaf_frame(leaf, None, Some(n), None)?;
    if dot(&f.n, toward) < 0.0 { leaf_frame(leaf, Some(&add(&f.center, toward)), Some(n), None) } else { Ok(f) }
}

/// `AddDoorBetween` on a design.
pub fn add_door_between(d: &Arc<Design>, room_a: PartId, room_b: PartId, at0: &DoorAt, opts: &DoorBetweenOptions) -> Result<AddDoorBetweenResult, SohError> {
    let hull = opts.hull == Some(true);
    let what = &door_what(hull, room_a, room_b);
    let no = |s: String| SohError::new(format!("{what}: {s}"));
    let center = &at0.center;
    if !center.iter().all(|x| x.is_finite()) {
        return Err(no("center must be a point [x, y, z] of finite numbers".to_owned()));
    }
    let size = door_play_sizes();
    let (w, h) = if hull { (size.hatch.width_ft, size.hatch.height_ft) } else { (size.interior.width_ft, size.interior.height_ft) };
    let (w, h) = (at0.width.unwrap_or(w), at0.height.unwrap_or(h));
    if !w.is_finite() || !h.is_finite() {
        return Err(no("width and height must be finite numbers of feet".to_owned()));
    }
    // A small door is for small players: the check of the ship says how it compares, and nothing in the game asks for more.
    if w < LEAST_DOOR_FT || h < LEAST_DOOR_FT {
        return Err(no(format!("a door {} wide and {} high is too small to make", inches(w), inches(h))));
    }
    if opts.tex_index.is_some_and(|t| usize::from(t) >= PALETTE_SIZE) {
        return Err(bad_slot(what));
    }
    if room_a == room_b {
        return Err(no("a door joins two different parts".to_owned()));
    }
    let part_of = |id: PartId| d.parts.held(id).ok_or_else(|| no(format!("there is no part {id}")));
    let (a, b) = (part_of(room_a)?, part_of(room_b)?);
    let faces_of = |p: &Part| list_mesh(p).cloned().unwrap_or_else(|| MeshBuilder::new(0, 0).finish(None));
    let (mesh_a, mesh_b) = (faces_of(a), faces_of(b));
    let walls_of = |id: PartId| Ok::<HashSet<u32>, SohError>(room_shell(d, id)?.walls.iter().map(|x| x.face).collect());
    let walls_a = walls_of(room_a)?;
    let walls_b = if hull {
        if b.ty != HULL || list_mesh(b).is_none() {
            return Err(no(format!("part {room_b} is not a Hull (type {})", b.ty)));
        }
        None
    } else {
        if b.ty == HULL {
            return Err(no(format!("part {room_b} is a Hull; a door to the hull needs {{ hull: true }}")));
        }
        Some(walls_of(room_b)?)
    };
    let name_a = format!("room {room_a}");
    let name_b = format!("{} {room_b}", if hull { "hull" } else { "room" });
    let both = if hull { format!("room {room_a} and hull {room_b}") } else { format!("rooms {room_a} and {room_b}") };
    let no_wall = |why: String| SohError::new(format!("{both} don't share a flat wall at {}: {why}", at3(center)));
    // 1. The walls.
    let fa = wall_at(&mesh_a, center, &name_a, Some(&walls_a)).map_err(no_wall)?;
    let fb = wall_at(&mesh_b, center, &name_b, walls_b.as_ref()).map_err(no_wall)?;
    let l = hypot2(fa.normal[0], fa.normal[1]);
    let n = [fa.normal[0] / l, fa.normal[1] / l, 0.0];
    let back = [-n[0], -n[1], 0.0];
    let facing = dot(&fb.normal, &n);
    if facing > -PARALLEL {
        return Err(no_wall(format!("{name_b}'s wall there doesn't face {name_a}'s (their normals are {}° from opposite)", f2(degrees(acos, js_max(-1.0, -facing))))));
    }
    let fr = &frame_of(&fa.plane, &n);
    let sb = s_of(fr, &fb.plane);
    let gap = -sb;
    if gap < -PLANE_TOL {
        return Err(no_wall(format!("{name_b}'s wall is {} ft inside {name_a} (the two overlap there)", f2(-gap))));
    }
    if gap > 2.0 * VOID_INSET_FT + PLANE_TOL {
        return Err(no_wall(format!("the walls are {} ft apart, more than 2 × voidInsetFt ({} ft)", f2(gap), f2(2.0 * VOID_INSET_FT))));
    }
    let hollow = gap >= MIN_EDGE_FT;
    // 2. The opening, on the floor.
    let on_a = wall_faces(fr, &mesh_a, 0.0, &n);
    let on_b = wall_faces(fr, &mesh_b, sb, &back);
    let uc = u_of(fr, center);
    let (u0, u1) = (uc - w / 2.0, uc + w / 2.0);
    let bottom_of = |faces: &[WallFace]| {
        let near = polys(faces).filter(|p| p.iter().any(|q| q[0] > u0) && p.iter().any(|q| q[0] < u1));
        near.flatten().fold(f64::INFINITY, |m, q| js_min(m, q[1]))
    };
    let (floor_a, floor_b) = (bottom_of(&on_a), bottom_of(&on_b));
    // The path's ends are PATH_HEIGHT_FT over their own floors; with the floors further apart than that, the straight path
    // through the door would pass below the sill of the higher one.
    if !hull && (floor_a - floor_b).abs() > PATH_HEIGHT_FT {
        return Err(floors_apart_error(what, (floor_a - floor_b).abs()));
    }
    let v0 = if hull { floor_a } else { js_max(floor_a, floor_b) };
    let rect = Rect { u0, u1, v0, v1: v0 + h };
    // Each wall's opening, its edges snapped to that wall's end, top or bottom when within SNAP_FT of them.
    let (ra, rb) = (snap_to_wall(&on_a, &rect), snap_to_wall(&on_b, &rect));
    // The opening the voids span: the extent covering both walls' (snapped) openings, kept inside both walls.
    let everywhere = [f64::NEG_INFINITY, f64::INFINITY];
    let (span_a, span_b) = (wall_span(&on_a, &rect).unwrap_or(everywhere), wall_span(&on_b, &rect).unwrap_or(everywhere));
    let void_u0 = js_max(js_max(js_min(ra.u0, rb.u0), span_a[0]), span_b[0]);
    let void_u1 = js_min(js_min(js_max(ra.u1, rb.u1), span_a[1]), span_b[1]);
    for (faces, name, r) in [(&on_a, &name_a, &ra), (&on_b, &name_b, &rb)] {
        let area = (r.u1 - r.u0) * (r.v1 - r.v0);
        let covered = polys(faces).fold(0.0, |s, p| s + cut_by_rect(p, r).0.map_or(0.0, |i| area_in_wall(&i).abs()));
        let least = area - 1e-6 * js_max(1.0, area);
        if covered < least || least.is_nan() {
            let (w, h, v0, on, all) = (f2(w), f2(h), f2(v0), f2(covered), f2(area));
            return Err(no_wall(format!("the opening, {w} by {h} ft on the floor at {v0} ft, runs off {name}'s wall (only {on} of its {all} ft² is on it)")));
        }
    }
    let cut_a = cut_wall(fr, &mesh_a, &on_a, 0.0, true, &ra, what)?;
    let cut_b = cut_wall(fr, &mesh_b, &on_b, sb, false, &rb, what)?;
    // 3. The door: the plug's sides between the walls, facing out; the hole lined facing in.
    let c = |u: f64, v: f64, s: f64| at(fr, u, v, s);
    let (left, right) = ([-fr.t[0], -fr.t[1], 0.0], [fr.t[0], fr.t[1], 0.0]);
    let (down, up_z) = ([0.0, 0.0, -1.0], [0.0, 0.0, 1.0]);
    let mut plug = MeshBuilder::new(8, 4);
    if hollow {
        // Each side runs from B's opening to A's (the two may differ by a snap); each stays flat.
        put_quad(&mut plug, vec![c(rb.u0, rb.v0, sb), c(ra.u0, ra.v0, 0.0), c(ra.u0, ra.v1, 0.0), c(rb.u0, rb.v1, sb)], &left, None, what)?;
        put_quad(&mut plug, vec![c(rb.u1, rb.v0, sb), c(ra.u1, ra.v0, 0.0), c(ra.u1, ra.v1, 0.0), c(rb.u1, rb.v1, sb)], &fr.t, None, what)?;
        put_quad(&mut plug, vec![c(rb.u0, rb.v0, sb), c(rb.u1, rb.v0, sb), c(ra.u1, ra.v0, 0.0), c(ra.u0, ra.v0, 0.0)], &down, None, what)?;
        put_quad(&mut plug, vec![c(rb.u0, rb.v1, sb), c(rb.u1, rb.v1, sb), c(ra.u1, ra.v1, 0.0), c(ra.u0, ra.v1, 0.0)], &up_z, None, what)?;
    }
    let lining = reverse_facing(&plug.finish(None));
    // The door itself: a slab DOOR_THICKNESS_FT thick (or the walls' gap, if thicker) filling the opening, drawn as the walls
    // it stands in are, or in the slot asked for. Walls further apart than that hold it flush in their gap; nearer walls (or
    // walls that touch) have it stand proud of both by half the difference, so none of its faces lies in a wall's plane.
    let thick = js_max(gap, DOOR_THICKNESS_FT);
    let (s_lo, s_hi) = if gap >= thick { (sb, 0.0) } else { (sb / 2.0 - thick / 2.0, sb / 2.0 + thick / 2.0) };
    // It covers both walls' openings (they differ only where one snapped to its wall's end), so neither shows a crack.
    let r = Rect { u0: js_min(ra.u0, rb.u0), u1: js_max(ra.u1, rb.u1), v0: js_min(ra.v0, rb.v0), v1: js_max(ra.v1, rb.v1) };
    let asked = opts.tex_index.map(|t| encode_face_attr(&FaceAttr { tex_index: Some(t), color_theme: None, opacity: None, paint: None, reflectivity: None, self_illumination: None, shine: None, surface_effect: None }));
    let attr_a = asked.as_deref().unwrap_or_else(|| mesh_a.attr(fa.index));
    let attr_b = asked.as_deref().unwrap_or_else(|| mesh_b.attr(fb.index));
    let mut slab = MeshBuilder::new(12, 6);
    for (corners, vis, attr) in [
        ([c(r.u0, r.v0, s_hi), c(r.u1, r.v0, s_hi), c(r.u1, r.v1, s_hi), c(r.u0, r.v1, s_hi)], &n, attr_a),
        ([c(r.u0, r.v0, s_lo), c(r.u1, r.v0, s_lo), c(r.u1, r.v1, s_lo), c(r.u0, r.v1, s_lo)], &back, attr_b),
        ([c(r.u0, r.v0, s_lo), c(r.u0, r.v0, s_hi), c(r.u0, r.v1, s_hi), c(r.u0, r.v1, s_lo)], &left, attr_a),
        ([c(r.u1, r.v0, s_lo), c(r.u1, r.v0, s_hi), c(r.u1, r.v1, s_hi), c(r.u1, r.v1, s_lo)], &right, attr_a),
        ([c(r.u0, r.v0, s_lo), c(r.u1, r.v0, s_lo), c(r.u1, r.v0, s_hi), c(r.u0, r.v0, s_hi)], &down, attr_a),
        ([c(r.u0, r.v1, s_lo), c(r.u1, r.v1, s_lo), c(r.u1, r.v1, s_hi), c(r.u0, r.v1, s_hi)], &up_z, attr_a),
    ] {
        put_quad(&mut slab, corners.to_vec(), vis, Some(attr), what)?;
    }
    let slab = slab.finish(None);
    // A swing's leaf: the slab from s0 to s1 across the wall, `front` the s of its face toward the side it opens into, with
    // its back edge drawn in on the free side so it clears the jamb as it turns.
    let swing_leaf = |s0: f64, s1: f64, front: f64, free_at_u1: bool| -> Result<Arc<Mesh>, SohError> {
        let behind = if front == s1 { s0 } else { s1 };
        let wide = r.u1 - r.u0;
        let inset = wide - (wide * wide - (s1 - s0) * (s1 - s0)).sqrt();
        let (b0, b1) = if free_at_u1 { (r.u0, r.u1 - inset) } else { (r.u0 + inset, r.u1) };
        let fq = [c(r.u0, r.v0, front), c(r.u1, r.v0, front), c(r.u1, r.v1, front), c(r.u0, r.v1, front)];
        let bq = [c(b0, r.v0, behind), c(b1, r.v0, behind), c(b1, r.v1, behind), c(b0, r.v1, behind)];
        let (front_attr, back_attr) = if front == s1 { (attr_a, attr_b) } else { (attr_b, attr_a) };
        let out = js_sign(front - behind);
        let mut leaf = MeshBuilder::new(12, 6);
        for (corners, vis, attr) in [
            (fq, &[n[0] * out, n[1] * out, 0.0], front_attr),
            (bq, &[n[0] * -out, n[1] * -out, 0.0], back_attr),
            ([fq[0], bq[0], bq[3], fq[3]], &left, attr_a),
            ([fq[1], bq[1], bq[2], fq[2]], &right, attr_a),
            ([fq[0], fq[1], bq[1], bq[0]], &down, attr_a),
            ([fq[3], fq[2], bq[2], bq[3]], &up_z, attr_a),
        ] {
            put_quad(&mut leaf, corners.to_vec(), vis, Some(attr), what)?;
        }
        Ok(leaf.finish(None))
    };
    // 5 and 6. Where the room voids are in front of the door, and how high.
    let mid = v0 + h / 2.0;
    // Read through the door's middle, or at a wall's end through the doorway void's edges (read_across).
    let mut sides = vec![AcrossSide { voids: room_voids_of(d, room_a)?, s0: 0.0, dir: 1.0, reach: None }];
    if !hull {
        sides.push(AcrossSide { voids: room_voids_of(d, room_b)?, s0: sb, dir: -1.0, reach: None });
    }
    let Some(across) = read_across(fr, uc, w / 2.0, mid, &sides) else {
        for (x, name) in sides.iter().zip([&name_a, &name_b]) {
            if read_across(fr, uc, w / 2.0, mid, std::slice::from_ref(x)).is_none() {
                return Err(no(format!("the door at {} opens onto no room void of {name}; give the room its void (generateRoomVoid) or move the door", at3(&c(uc, v0, x.s0)))));
            }
        }
        return Err(no(format!("the room voids of {name_a} and {name_b} don't face each other across the door at {}; move the door", at3(&c(uc, v0, 0.0)))));
    };
    let up = across.u;
    let mut top = f64::INFINITY;
    for ((r, x), name) in across.reaches.iter().zip(&sides).zip([&name_a, &name_b]) {
        let tops = void_tops(fr, r, up, v0, x.s0, x.dir).ok_or_else(|| no(format!("{name}'s room void has no top in front of the door")))?;
        top = tops.iter().fold(top, |m, t| js_min(m, *t));
    }
    if top.is_nan() || top - v0 < MIN_EDGE_FT {
        return Err(no("the room voids in front of the door are no higher than its floor".to_owned()));
    }
    let (reach_a, reach_b) = (&across.reaches[0], across.reaches.get(1));
    let s_near = reach_a.entry + VOID_OVERLAP_FT;
    let s_far = reach_b.map_or(sb, |r| sb - (r.entry + VOID_OVERLAP_FT));
    let doorway_void = slab_faces(fr, void_u0 + DOORWAY_INSET_FT, void_u1 - DOORWAY_INSET_FT, v0, top, s_far, s_near, what)?;
    let outside = sb - HULL_DOOR_OUTSIDE_FT;
    // The hull void is flush with the jambs, as Scout's hull void 24 is: it carves the hull's collision just where the door's
    // opening is.
    let hull_void = if hull { Some(slab_faces(fr, void_u0, void_u1, v0, top, outside - VOID_OVERLAP_FT, sb + VOID_OVERLAP_FT, what)?) } else { None };
    // The path's ends: in each room's void, VOID_OVERLAP_FT past the doorway void (or half way across the void, if that is
    // nearer), at path height; a hull door's out past the hull.
    let end_in = |r: &Reach| path_end_in(&PathEndInR { entry: r.entry, exit: r.exit });
    let end_a = c(up, floor_a + path_up_ft(), end_in(reach_a));
    let end_b = reach_b.map_or_else(|| c(up, v0 + path_up_ft(), outside), |r| c(up, floor_b + path_up_ft(), sb - end_in(r)));
    if !is_inside_faces(&reach_a.faces, &end_a) || reach_b.is_some_and(|r| !is_inside_faces(&r.faces, &end_b)) {
        return Err(voids_too_low_error(what));
    }
    // 4. The switches: on each wall at switch height, half the reach beside the door, on the side with room for it.
    let reach = SWITCH_REACH_FT / 2.0;
    let vs = v0 + SWITCH_HEIGHT_FT;
    let switch_on = |m: &Mesh, s: f64, side: &Vec3| {
        let faces = wall_faces(fr, m, s, side);
        let iv = cover_at(polys(&faces), vs);
        let to = iv.iter().find(|x| x[0] <= u1 + 1e-6 && x[1] > u1).map_or(u1, |x| x[1]);
        let from = iv.iter().find(|x| x[1] >= u0 - 1e-6 && x[0] < u0).map_or(u0, |x| x[0]);
        let (ar, al) = (to - u1, u0 - from);
        let u = if ar >= reach {
            u1 + reach
        } else if al >= reach {
            u0 - reach
        } else if ar >= al {
            u1 + ar / 2.0
        } else {
            u0 - al / 2.0
        };
        c(u, vs, s)
    };
    let switches = (switch_on(&cut_a, 0.0, &n), switch_on(&cut_b, sb, &back));
    let id = PartId(next_part_id(&d.parts) as u16);
    let tie = settings([("assoc_part", SettingValue::Num(f64::from(id.0))), ("assoc_state", SettingValue::Num(f64::from(DOOR_OPEN.0)))]);
    let group_of = |p: &Part| p.header.group.is_some().then(|| group_text(p));
    // The door's frame, as the door builder reads a leaf: a hull door's front is its room side (into room A), else the side the
    // leaf's provisional normal points to. Its motion is the builder's default for the slab in this opening. Its normal is the
    // wall's: walls a meter or more apart make a slab thicker than it is wide, which the area rule reads the wrong way round.
    let frame = if hull { frame_facing(&slab, &n, &n)? } else { leaf_frame(&slab, None, Some(&n), None)? };
    let other = if hull { DoorSide::Outside } else { DoorSide::Part(room_b) };
    let sides = if dot(&frame.n, &n) > 0.0 { [DoorSide::Part(room_a), other] } else { [other, DoorSide::Part(room_a)] };
    let whole = ReplaceGeometryOpts::default();
    let r1 = InTurnResult::start(d)
        .step(|d| replace_geometry(d, room_a, &cut_a, &whole))?
        .step(|d| replace_geometry(d, room_b, &if hull { joined(&[cut_b.clone(), lining.clone()]) } else { cut_b.clone() }, &whole))?;
    // The solids the motion reads are the design as cut, with the lining that is not in it yet.
    let mut solids = vec![solids_near(&r1.design, &SolidsNearF { center: frame.center }, 20.0 + js_max(frame.width, frame.height) * 3.0)];
    if !hull && hollow {
        solids.push(lining.clone());
    }
    let motion = default_motion(std::slice::from_ref(&slab), &frame, &joined(&solids))?.motion;
    // A swing gets a leaf it can swing: its free back edge drawn in (swing_leaf). A slab thicker than half its width (walls a
    // meter apart) can't swing in its opening even so: it becomes DOOR_THICKNESS_FT thick, flush with the wall of the room it
    // opens into. The frame faces the same way, so the motion found is the same motion.
    let (mut leaf, mut leaf_at) = (slab, frame.clone());
    if let DoorMotion::Swing { hinge, opens_to_front, .. } = motion {
        let opens_to = if opens_to_front { frame.n } else { frame.n.map(|x| -x) };
        let into_a = dot(&opens_to, &n) > 0.0;
        let (s0, s1) = if s_hi - s_lo <= (r.u1 - r.u0) / 2.0 {
            (s_lo, s_hi)
        } else if into_a {
            (-DOOR_THICKNESS_FT, 0.0)
        } else {
            (sb, sb + DOOR_THICKNESS_FT)
        };
        // Hinged on the left of the frame's t, the leaf is free on its right (+t), and the other way round.
        let free_along_t = if hinge == Edge::Left { 1.0 } else { -1.0 };
        leaf = swing_leaf(s0, s1, if into_a { s1 } else { s0 }, free_along_t * dot(&frame.t, &fr.t) > 0.0)?;
        leaf_at = frame_facing(&leaf, &n, &frame.n)?;
    }
    let access = f64::from(if hull { DOOR_HULL } else { DOOR_AUTOMATIC });
    let door = make_door(id, &leaf, &DoorOptions { switch1: Some(switches.0), switch2: Some(switches.1), access: Some(access), ..DoorOptions::default() })?;
    let door = closed_with(&door, motion_states(&[leaf], &leaf_at, &motion)?.into_iter().map(|m| StateMesh { state: m.state, mesh: m.faces }).collect())?;
    let mut made = DoorMade { voids: vec![], paths: vec![], lining: vec![] };
    let new = |d: &Arc<Design>, ty: u8, geom: PartGeometry, set, group: Option<String>, list: &mut Vec<PartId>| {
        let p = new_part(d, &TypeOrName::Type(f64::from(ty)), &geom, set, &NewPartOptions { group, ..NewPartOptions::default() })?;
        list.push(p.id);
        add_part(d, &p)
    };
    let mut out = r1.step(|d| add_part(d, &door))?.step(|d| new(d, ROOM_VOID, PartGeometry::Faces { faces: doorway_void }, Some(&tie), group_of(a), &mut made.voids))?;
    if let Some(faces) = hull_void {
        out = out.step(|d| new(d, HULL_VOID, PartGeometry::Faces { faces }, Some(&tie), None, &mut made.voids))?;
    }
    out = out.step(|d| new(d, PATH_WALK, PartGeometry::FromTo { from: end_a, to: end_b, facing: None }, Some(&tie), None, &mut made.paths))?;
    if !hull && hollow {
        out = out.step(|d| new(d, MESH, PartGeometry::Faces { faces: lining }, None, group_of(b), &mut made.lining))?;
    }
    let preset = if hull { DoorPreset::Hatch } else { DoorPreset::Interior };
    let record = DoorRecord { motion: Some(motion), preset, sides: Some(sides), made, normal: Some(leaf_at.n), along: Some(leaf_at.t) };
    Ok(AddDoorBetweenResult { design: out.design, change: out.change, id, record })
}

/// The door with these state meshes, every state but Closed moved, stored closed.
pub(crate) fn closed_with(door: &Part, meshes: Box<[StateMesh]>) -> Result<Arc<Part>, SohError> {
    let moved: Vec<StateId> = (1..=DOOR_OPEN.0).map(StateId).collect();
    let door = with_state_meshes(door, meshes, &moved)?;
    let crate::format::parts::PartBody::State(s) = &door.body else { return Ok(Arc::new(door)) };
    let b = decode_door(&door)?;
    Ok(Arc::new(encode_door(&door, DOOR_CLOSED, s.meshes.clone(), b)?))
}
