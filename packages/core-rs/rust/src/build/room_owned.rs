// SPDX-License-Identifier: MIT
//! Which parts and surfaces of a room or link are still Drydock's, as it wrote them, and which the user changed
//! (build/room-owned.ts); and the rebuild that replaces the first and leaves the second alone.
//! 
//! Outlines: a part's faces are gathered by plane (within 0.005 ft), joined along shared edges (an edge split by a corner of
//! a neighbor included) and traced into loops; corners on a straight run go; each loop starts at its lowest corner. So the
//! order of the faces, and how they are cut into triangles, don't matter, and a move there and back, or a turn far out,
//! doesn't make a part the user's: the pitfall of calling a part edited because arithmetic moved it a hair. Looks are kept
//! apart: painting a wall changes its looks, never whose its shape is.
//! 
//! Prior art: Debian's check of a settings file against the one it installed (a changed conffile is the admin's, never
//! overwritten without asking).

use crate::build::new_part::{new_part, NewPartOptions, PartGeometry};
use crate::build::hull::faces::same_attr;
use crate::build::rooms::group_units;
use crate::companion::rooms::{canonical_written, link_frame, SAME_OUTLINE_FT};
use crate::companion::{SurfaceMark, Text, Written};
use crate::format::parts::{Part, PartBody};
use crate::geometry::paths::path_segment_ends;
use crate::geometry::rasterise::tri_normal;
use crate::given::TypeOrName;
use crate::interior::surfaces::texture_axes;
use crate::js::json::{parse, stringify, Map};
use crate::js::jsmath::{atan2, hypot2, hypot3};
use crate::js::jsnum::{js_max, js_min, js_round, parse_js_number, to_js_string, to_precision};
use crate::js::jsstr::cmp_utf16;
use crate::mesh::MeshBuilder;
use crate::model::change::ChangeEvent;
use crate::model::index::Box3;
use crate::model::mat4::{apply_point, invert_affine};
use crate::model::settings::read_settings;
use crate::model::transform::transform_faces;
use crate::vec3::{box_of, clamp, cross, dot, length_hypot, newell, sub, unit_div_hypot, unit_div_over, Bounds, Vec2};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use crate::companion::{Companion, OwnedJob, OwnedPart, RoomLink, RoomRecord, RoomsEntry};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::mat4::Mat4;
use crate::model::settings::SettingValue;
use crate::planned::Makers;
use crate::vec3::Vec3;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    pub enum OwnedState {
        Follows = "follows",
        Edited = "edited",
        NotMadeHere = "not-made-here",
        Deleted = "deleted",
    }
}

/// An owner as rebuildOwned takes it: the frame its shapes are kept in, its parts, and the parts every other record owns (never taken).
#[derive(Clone)]
pub struct Owner {
    pub frame: Mat4,
    pub parts: Vec<OwnedPart>,
    pub others: Option<JsSet<PartId>>,
}

#[derive(Clone)]
pub struct OwnedStatesResult {
    pub job: OwnedJob,
    pub key: String,
    pub part: Option<PartId>,
    pub state: OwnedState,
    pub painted: bool,
}

/// A part Drydock wants for a room or link: in the owner's frame (faces, or a path's two ends), with its type, group and settings, for a ladder the way its climber faces, and for a Room part the faces of each surface by index.
#[derive(Clone)]
pub struct WantedPart {
    pub job: OwnedJob,
    pub key: String,
    pub ty: u8,
    pub faces: Option<Arc<Mesh>>,
    pub ends: Option<[Vec3; 2]>,
    /// A ladder's; None is the ship's +y, as new_part has it.
    pub facing: Option<Vec3>,
    pub group: String,
    pub settings: JsMap<String, SettingValue>,
    pub surfaces: Option<JsMap<String, Vec<u32>>>,
}

/// Each part of room or link `key` and what it is now: follows (Drydock's, as it wrote it: it will be rebuilt), edited
/// (changed by hand: the user's, never rebuilt), not made here (a part that was there before the room was taken over),
/// deleted (the user deleted it: never brought back without asking). A Room part with marked surfaces gives a row for
/// each surface, each matching alone; `painted` says its looks changed while its shape still follows. `part` is the part
/// the row is about, found again when its number changed.
pub fn owned_states(d: &Arc<Design>, c: &Arc<Companion>, key: &str) -> Result<Vec<OwnedStatesResult>, SohError> {
    states_of(d, &owner_of(c, key)?)
}

/// The same of an owner, for a record that isn't in the companion.
pub(crate) fn states_of(d: &Arc<Design>, owner: &Owner) -> Result<Vec<OwnedStatesResult>, SohError> {
    let mut out = vec![];
    for r in resolve_owned(d, owner)? {
        let job = r.owned.job;
        match &r.owned.surfaces {
            None => {
                let painted = job == OwnedJob::Lining
                    && r.owned.key == "lining"
                    && r.state == OwnedState::Follows
                    && r.part
                        .and_then(|id| d.parts.held(id))
                        .into_iter()
                        .flat_map(|p| p.meshes())
                        .any(|m| (0..m.faces()).any(|f| m.attr(f) != [0]));
                out.push(OwnedStatesResult { job, key: r.owned.key.to_string(), part: r.part, state: r.state, painted });
            }
            Some(marks) => out.extend(marks.iter().zip(&r.marks).map(|(mark, m)| {
                let state = if r.state == OwnedState::Follows { m.state } else { r.state };
                OwnedStatesResult { job, key: mark.key.to_string(), part: r.part, state, painted: m.painted }
            })),
        }
    }
    Ok(out)
}

type Tri = [Vec3; 3];
/// Some faces of one mesh, by number.
type SomeOf<'a> = (&'a Mesh, &'a [u32]);

/// Two triangles' planes are one when their normals are this close (cos of about 0.08°) and every corner is within
/// SAME_OUTLINE_FT of it.
const SAME_NORMAL: f64 = 1.0 - 1e-6;
/// Corners this close are one corner (welding), in feet.
const WELD_FT: f64 = 1e-6;
/// A corner this close to the line through its neighbors is on a straight run and goes, in feet.
const STRAIGHT_FT: f64 = 1e-4;
/// The match tolerance in thousandths of a foot.
const SAME_MILLI: f64 = SAME_OUTLINE_FT * 1000.0;

fn all_faces(m: &Mesh) -> Vec<u32> {
    (0..m.faces()).collect()
}

/// The triangles of some faces with their corners moved by `m`.
fn moved_tris((mesh, of): SomeOf, m: &Mat4) -> Vec<Tri> {
    let pos = mesh.shape.pos.view();
    of.iter().flat_map(|f| pos.tris_of(mesh.tris(*f))).map(|t| t.map(|p| apply_point(m, p))).collect()
}

/// One flat area: its loops of corners, in feet and in the owner's frame.
type Area = Vec<Vec<Vec3>>;

/// Welds corners within WELD_FT into one index, by a grid of cells of that size and their neighbors.
#[derive(Default)]
struct Welder {
    points: Vec<Vec3>,
    cells: HashMap<[i64; 3], Vec<usize>>,
}

impl Welder {
    fn index(&mut self, p: Vec3) -> usize {
        let c = p.map(|x| (x / WELD_FT).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &i in self.cells.get(&[c[0] + dx, c[1] + dy, c[2] + dz]).into_iter().flatten() {
                        if length_hypot(&sub(&self.points[i], &p)) <= WELD_FT {
                            return i;
                        }
                    }
                }
            }
        }
        let i = self.points.len();
        self.points.push(p);
        self.cells.entry(c).or_default().push(i);
        i
    }
}

/// The flat areas of a set of triangles: grouped by plane, joined along shared edges, traced into loops.
fn areas_of(tris: &[Tri]) -> Vec<Area> {
    let mut groups: Vec<(Vec3, f64, Vec<Tri>)> = vec![];
    for t in tris {
        let nn = cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]));
        let Some(n) = unit_div_over(&nn, length_hypot(&nn), 1e-12) else { continue };
        match groups.iter_mut().find(|g| dot(&g.0, &n) >= SAME_NORMAL && t.iter().all(|p| (dot(&g.0, p) - g.1).abs() <= SAME_OUTLINE_FT)) {
            Some(g) => g.2.push(*t),
            None => groups.push((n, dot(&n, &t[0]), vec![*t])),
        }
    }
    groups.iter().map(|(n, _, tris)| loops_of(tris, n)).filter(|a| !a.is_empty()).collect()
}

/// The boundary loops of coplanar triangles, wound as the triangles are, each without corners on a straight run.
fn loops_of(tris: &[Tri], n: &Vec3) -> Area {
    let mut w = Welder::default();
    let idx: Vec<[usize; 3]> = tris.iter().map(|t| t.map(|p| w.index(p))).collect();
    let pts = &w.points;
    // Directed edges, each split where another corner lies on it (a T-junction), so neighbors cut differently still meet.
    let mut edges: Vec<(usize, usize)> = vec![];
    for [a, b, c] in idx {
        for (p, q) in [(a, b), (b, c), (c, a)] {
            if p == q {
                continue;
            }
            let d = sub(&pts[q], &pts[p]);
            let l2 = dot(&d, &d);
            let mut on: Vec<(usize, f64)> = vec![];
            for (i, x) in pts.iter().enumerate() {
                if i == p || i == q {
                    continue;
                }
                let e = sub(x, &pts[p]);
                let t = dot(&e, &d) / l2;
                if t > 0.0 && t < 1.0 && length_hypot(&sub(&e, &[d[0] * t, d[1] * t, d[2] * t])) <= WELD_FT * 10.0 {
                    on.push((i, t));
                }
            }
            on.sort_by(|x, y| x.1.total_cmp(&y.1));
            let mut from = p;
            for (i, _) in on {
                edges.push((from, i));
                from = i;
            }
            edges.push((from, q));
        }
    }
    // An edge and its reverse cancel; what is left is the boundary.
    let mut count: HashMap<(usize, usize), usize> = HashMap::new();
    for e in &edges {
        *count.entry(*e).or_default() += 1;
    }
    let mut seen: HashMap<(usize, usize), usize> = HashMap::new();
    let mut left: Vec<(usize, usize)> = vec![];
    for (p, q) in edges {
        let used = seen.entry((p, q)).or_default();
        // Of this edge's copies, as many cancel as it has reverses.
        if *used >= count.get(&(q, p)).copied().unwrap_or(0) {
            left.push((p, q));
        }
        *used += 1;
    }
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, (p, _)) in left.iter().enumerate() {
        out.entry(*p).or_default().push(i);
    }
    let mut done = vec![false; left.len()];
    let mut loops = vec![];
    for s in 0..left.len() {
        if done[s] {
            continue;
        }
        let mut ring = vec![];
        let mut e = s;
        while !done[e] {
            done[e] = true;
            let (p, q) = left[e];
            ring.push(pts[p]);
            let next: Vec<usize> = out.get(&q).into_iter().flatten().copied().filter(|i| !done[*i]).collect();
            let Some(first) = next.first() else { break };
            e = *first;
            if next.len() > 1 {
                // Several ways on from a corner two loops share: the sharpest turn right keeps each loop to itself.
                let in_dir = sub(&pts[q], &pts[p]);
                let mut best_turn = f64::INFINITY;
                for i in next {
                    let out_dir = sub(&pts[left[i].1], &pts[q]);
                    let turn = atan2(dot(&cross(&in_dir, &out_dir), n), dot(&in_dir, &out_dir));
                    if turn < best_turn {
                        (best_turn, e) = (turn, i);
                    }
                }
            }
        }
        let corners = straightened(ring);
        if corners.len() >= 3 {
            loops.push(corners);
        }
    }
    loops
}

/// A loop without its corners on a straight run (and without a corner given twice in a row).
fn straightened(mut pts: Vec<Vec3>) -> Vec<Vec3> {
    let mut changed = true;
    while changed && pts.len() >= 3 {
        changed = false;
        let mut i = 0;
        while i < pts.len() && pts.len() >= 3 {
            let n = pts.len();
            let (a, b, c) = (&pts[(i + n - 1) % n], &pts[i], &pts[(i + 1) % n]);
            let ac = sub(c, a);
            let l = length_hypot(&ac);
            let ab = sub(b, a);
            let between = if l > 0.0 { dot(&ab, &ac) / (l * l) } else { 0.0 };
            let off = if l > 0.0 { length_hypot(&cross(&ab, &ac)) / l } else { length_hypot(&ab) };
            if length_hypot(&ab) <= WELD_FT || (off <= STRAIGHT_FT && between > 0.0 && between < 1.0) {
                pts.remove(i);
                changed = true;
            } else {
                i += 1;
            }
        }
    }
    pts
}

fn milli(x: f64) -> f64 {
    js_round(x * 1000.0) + 0.0
}

/// Areas as stored: each loop's corners in thousandths, a corner given twice in a row after rounding taken out, in the
/// stored order.
fn stored(areas: &[Area]) -> Written {
    let ring = |l: &Vec<Vec3>| {
        let mut out: Vec<Vec3> = Vec::with_capacity(l.len());
        for p in l {
            let q = p.map(milli);
            if out.last() != Some(&q) {
                out.push(q);
            }
        }
        if out.len() >= 2 && out.first() == out.last() {
            out.pop();
        }
        (out.len() >= 3).then(|| out.concat())
    };
    let areas: Written = areas.iter().map(|a| a.iter().filter_map(ring).collect()).filter(|a: &Vec<_>| !a.is_empty()).collect();
    canonical_written(&areas)
}

/// What a part's faces are, as the record keeps it: the outline of each flat area in the frame `toRoom` takes them to
/// (ship to room), in thousandths of a foot, in the order canonicalWritten gives.
pub fn written_of(faces: &Mesh, to_room: &Mat4) -> Written {
    written_of_some((faces, &all_faces(faces)), to_room)
}

fn written_of_some(faces: SomeOf, to_room: &Mat4) -> Written {
    stored(&areas_of(&moved_tris(faces, to_room)))
}

/// Whether the loop `cur` (feet) is the stored loop `w` (thousandths), corner by corner from some start, each within
/// SAME_OUTLINE_FT.
fn same_loop(cur: &[Vec3], w: &[f64]) -> bool {
    let n = cur.len();
    if n * 3 != w.len() {
        return false;
    }
    (0..n).any(|s| w.as_chunks::<3>().0.iter().enumerate().all(|(i, q)| milli_gap(&cur[(s + i) % n].map(|x| x * 1000.0), q) <= SAME_MILLI))
}

fn milli_gap(p: &Vec3, q: &[f64]) -> f64 {
    hypot3(p[0] - q[0], p[1] - q[1], p[2] - q[2])
}

/// Whether the areas are the stored areas: each stored area matched by a different one, each of its loops by a different loop.
fn same_areas(cur: &[Area], w: &Written) -> bool {
    if cur.len() != w.len() {
        return false;
    }
    let mut used = vec![false; cur.len()];
    w.iter().all(|area| {
        let fits = |a: &Area| {
            let mut taken = vec![false; a.len()];
            a.len() == area.len()
                && area.iter().all(|l| {
                    let j = (0..a.len()).find(|k| !taken[*k] && same_loop(&a[*k], l));
                    if let Some(j) = j {
                        taken[j] = true;
                    }
                    j.is_some()
                })
        };
        let at = (0..cur.len()).find(|i| !used[*i] && fits(&cur[*i]));
        if let Some(i) = at {
            used[i] = true;
        }
        at.is_some()
    })
}

/// Whether `faces`, taken to the room's frame by `toRoom`, are what `w` says was written: every corner within 0.005 ft.
pub fn matches_written(faces: &Mesh, to_room: &Mat4, w: &Written) -> bool {
    some_match((faces, &all_faces(faces)), to_room, w)
}

fn some_match(faces: SomeOf, to_room: &Mat4, w: &Written) -> bool {
    same_areas(&areas_of(&moved_tris(faces, to_room)), w)
}

// ------------------------------------------------------------------ parts, settings and looks

/// A path's ends in the room's frame, as one two-corner loop in thousandths: from, then to.
fn written_of_ends(ends: &[Vec3; 2], to_room: &Mat4) -> Vec<f64> {
    ends.iter().flat_map(|e| apply_point(to_room, e)).map(milli).collect()
}

/// The triangles of all of a part's faces: its own, or for a door, gear, lift or turret every state's.
fn part_tris(p: &Part, to_room: &Mat4) -> Vec<Tri> {
    p.meshes().flat_map(|m| moved_tris((m, &all_faces(m)), to_room)).collect()
}

/// What a part is, as the record keeps it: a path's two ends, or its faces' outlines. None when it can't be read.
fn written_of_part(p: &Arc<Part>, to_room: &Mat4) -> Result<Option<Written>, SohError> {
    if matches!(p.body, PartBody::Path(_)) {
        return Ok(path_segment_ends(p)?.map(|e| vec![vec![written_of_ends(&e, to_room)]]));
    }
    Ok(Some(stored(&areas_of(&part_tris(p, to_room)))))
}

fn part_matches(p: &Arc<Part>, to_room: &Mat4, w: &Written) -> Result<bool, SohError> {
    if !matches!(p.body, PartBody::Path(_)) {
        return Ok(same_areas(&areas_of(&part_tris(p, to_room)), w));
    }
    let Some(ends) = path_segment_ends(p)? else { return Ok(false) };
    let want = match &w[..] {
        [area] => match &area[..] {
            [l] if l.len() == 6 => l,
            _ => return Ok(false),
        },
        _ => return Ok(false),
    };
    let got = written_of_ends(&ends, to_room);
    Ok([0, 3].iter().all(|j| milli_gap(&[got[*j], got[j + 1], got[j + 2]], &want[*j..]) <= SAME_MILLI + 1.0))
}

/// A setting's value in the room's frame: a direction (gravity_up) turned into it; numbers as read.
fn setting_in(v: &SettingValue, m: &Mat4) -> Value {
    let SettingValue::Vec3(v) = v else { return v.to_value() };
    let d = [m[0] * v[0] + m[1] * v[1] + m[2] * v[2], m[4] * v[0] + m[5] * v[1] + m[6] * v[2], m[8] * v[0] + m[9] * v[1] + m[10] * v[2]];
    let l = length_hypot(&d);
    // Kept as worked out, not rounded: a rounding edge would flip for a hair; same_settings compares with a tolerance.
    Value::List(d.iter().map(|x| Value::Num(if l > 0.0 { x / l } else { *x } + 0.0)).collect())
}

/// The part's settings as the record keeps them: its type, group and settings (readSettings, by name in sorted order),
/// directions turned into the room's frame. Compared with a tolerance (sameSettings), never as exact text.
pub fn settings_text(p: &Part, to_room: &Mat4) -> String {
    let mut values: Vec<_> = read_settings(p).iter().map(|(s, v)| (s.name, v)).collect();
    values.sort_by(|a, b| cmp_utf16(a.0, b.0));
    let mut settings = Map::new();
    for (k, v) in values {
        settings.insert(k.to_owned(), setting_in(v, to_room));
    }
    let mut out = Map::new();
    out.insert("type".to_owned(), Value::Num(f64::from(p.ty)));
    let group = if p.header.group.is_none() { Value::Null } else { crate::js::json::string_value(group_units(p)) };
    out.insert("group".to_owned(), group);
    out.insert("settings".to_owned(), Value::Obj(settings));
    stringify(&Value::Obj(out), None)
}

/// Whether two settings texts say the same, numbers within 1e-5 (a direction stored as floats after a turn moves a hair).
pub fn same_settings(a: &str, b: &str) -> bool {
    fn same(p: &Value, q: &Value) -> bool {
        match (p, q) {
            (Value::Num(p), Value::Num(q)) => (p - q).abs() <= 1e-5 * js_max(1.0, p.abs()),
            (Value::List(p), Value::List(q)) => p.len() == q.len() && p.iter().zip(q).all(|(p, q)| same(p, q)),
            (Value::Obj(p), Value::Obj(q)) => p.len() == q.len() && p.iter().all(|(k, v)| q.get_key(k).is_some_and(|w| same(v, w))),
            (p, q) => p == q,
        }
    }
    match (parse(a), parse(b)) {
        (Ok(x), Ok(y)) => same(&x, &y),
        _ => a == b,
    }
}

/// FNV-1a over a text of plain letters, two seeds, as 16 hex digits: a short, stable hash for looks.
fn short_hash(text: &str) -> String {
    const PRIME: u32 = 0x0100_0193;
    let (mut a, mut b): (u32, u32) = (0x811c_9dc5, PRIME ^ 0x5bd1_e995);
    for c in text.bytes().map(u32::from) {
        a = (a ^ c).wrapping_mul(PRIME);
        b = (b ^ c).wrapping_mul(PRIME ^ 0x2f);
    }
    format!("{a:08x}{b:08x}")
}

/// A face's texture scales: texture units per foot along two of its first triangle's edges.
fn texture_scales(m: &Mesh, face: u32) -> [f64; 2] {
    let c = m.corners(face);
    if c.is_empty() {
        return [0.0, 0.0];
    }
    let pos = m.shape.pos.view();
    let uv = m.uv.at(c.start);
    [1, 2].map(|i| {
        let dp = length_hypot(&sub(pos.at(c.start + i), pos.at(c.start)));
        let u = m.uv.at(c.start + i);
        if dp > 0.0 { hypot2(u[0] - uv[0], u[1] - uv[1]) / dp } else { 0.0 }
    })
}

/// A surface's looks: a hash of its faces' attributes and texture scales, whatever their order, then '@' and the largest
/// texture scale, so a scale of the whole ship can change it (looksScaled) without the faces. The scales in the hash are
/// shares of that largest one, to 1e-4. Never decides whose a shape is.
pub fn looks_of(faces: &Mesh) -> String {
    looks_of_some((faces, &all_faces(faces)))
}

fn looks_of_some((m, of): SomeOf) -> String {
    use std::fmt::Write;
    let scales: Vec<[f64; 2]> = of.iter().map(|f| texture_scales(m, *f)).collect();
    let most = scales.iter().flatten().fold(0.0, |a, b| js_max(a, *b));
    let share = |x: f64| if most > 0.0 { to_js_string(js_round((x / most) * 1e4) / 1e4) } else { "0".to_owned() };
    let mut each: Vec<String> = of
        .iter()
        .zip(&scales)
        .map(|(f, s)| {
            let mut t = String::new();
            for b in m.attr(*f) {
                let _ = write!(t, "{b:02x}");
            }
            let _ = write!(t, ":{}/{}", share(s[0]), share(s[1]));
            t
        })
        .collect();
    each.sort_unstable();
    format!("{}@{}", short_hash(&each.join(";")), to_precision(most, 9))
}

/// Whether two looks are the same: the same hash, and largest texture scales within a millionth of each other.
pub fn same_looks(a: &str, b: &str) -> bool {
    let ((ha, ra), (hb, rb)) = (cut_at(a), cut_at(b));
    if ha != hb {
        return false;
    }
    let (Some(ra), Some(rb)) = (ra, rb) else { return ra == rb };
    let (x, y) = (parse_js_number(ra), parse_js_number(rb));
    (x - y).abs() <= 1e-6 * js_max(x.abs(), y.abs())
}

/// The parts of a text before its first '@' and between that and the next.
fn cut_at(s: &str) -> (&str, Option<&str>) {
    let mut parts = s.split('@');
    (parts.next().unwrap_or(""), parts.next())
}

// ------------------------------------------------------------------ states

/// The box round a part's corners in the ship.
fn box_of_part(p: &Arc<Part>) -> Result<Option<Bounds>, SohError> {
    if matches!(p.body, PartBody::Path(_)) {
        return Ok(path_segment_ends(p)?.and_then(|e| box_of(&e)));
    }
    Ok(*p.memo.get_or_init(Box::default).owned_box.get_or_init(|| box_of(p.meshes().flat_map(|m| m.shape.pos.view().iter()))))
}

fn feet(q: &[f64]) -> Vec3 {
    [q[0] / 1000.0, q[1] / 1000.0, q[2] / 1000.0]
}

/// The box round what was written, in the ship.
fn box_of_written(w: &Written, frame: &Mat4) -> Option<Bounds> {
    let pts: Vec<Vec3> = w.iter().flatten().flat_map(|l| l.as_chunks::<3>().0).map(|q| apply_point(frame, &feet(q))).collect();
    box_of(&pts)
}

fn near_boxes(a: &Bounds, b: &Bounds) -> bool {
    (0..3).all(|i| (a.min[i] - b.min[i]).abs() <= 0.02 && (a.max[i] - b.max[i]).abs() <= 0.02)
}

/// What an owned part's faces in one Room part are, for one of its surfaces.
struct MarkState {
    state: OwnedState,
    painted: bool,
    faces: Vec<u32>,
}

impl MarkState {
    fn edited() -> MarkState {
        MarkState { state: OwnedState::Edited, painted: false, faces: vec![] }
    }
}

/// An owned part's state, the part it is now (found again when its number changed), and its surfaces' states, in their order.
struct Resolved<'a> {
    owned: &'a OwnedPart,
    part: Option<PartId>,
    state: OwnedState,
    marks: Vec<MarkState>,
}

/// One of a mark's areas in its own plane.
struct Sheet {
    p0: Vec3,
    n: Vec3,
    u: Vec3,
    v: Vec3,
    flat: Vec<Vec<Vec2>>,
}

impl Sheet {
    fn of(a: &[Vec<f64>]) -> Option<Sheet> {
        let loops: Vec<Vec<Vec3>> = a.iter().map(|l| l.as_chunks::<3>().0.iter().map(|q| feet(q)).collect()).collect();
        let outer = loops.first()?;
        let p0 = *outer.first()?;
        // Newell's normal of the outer loop: its plane, whatever corner it starts at.
        let n = newell(outer);
        let n = unit_div_over(&n, length_hypot(&n), 0.0).unwrap_or([0.0, 0.0, 1.0]);
        let u = unit_div_hypot(&cross(&n, &if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let v = cross(&n, &u);
        let flat = loops.iter().map(|l| l.iter().map(|p| [dot(&sub(p, &p0), &u), dot(&sub(p, &p0), &v)]).collect()).collect();
        Some(Sheet { p0, n, u, v, flat })
    }

    fn holds(&self, q: &Vec3) -> bool {
        let e = sub(q, &self.p0);
        if dot(&e, &self.n).abs() > SAME_OUTLINE_FT {
            return false;
        }
        let (x, y) = (dot(&e, &self.u), dot(&e, &self.v));
        let mut odd = false;
        for l in &self.flat {
            for (i, [xi, yi]) in l.iter().enumerate() {
                let [xj, yj] = l[(i + l.len() - 1) % l.len()];
                if (*yi > y) != (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi {
                    odd = !odd;
                }
            }
        }
        odd
    }
}

/// The middles of a part's triangles in the room's frame, face by face, in order along x: a room may have a thousand faces and as many
/// surfaces, and each of these asks only the faces in its own box.
struct Middles {
    /// Each face with its first middle's x, in that order.
    order: Vec<(f64, u32)>,
    of: Vec<Vec<Vec3>>,
}

impl Middles {
    fn of(m: &Mesh, to_room: &Mat4) -> Middles {
        let middle = |t: &Tri| std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        let of: Vec<Vec<Vec3>> = (0..m.faces()).map(|f| moved_tris((m, &[f]), to_room).iter().map(middle).collect()).collect();
        let mut order: Vec<(f64, u32)> = of.iter().zip(0..).filter_map(|(l, f)| Some((l.first()?[0], f))).filter(|x| !x.0.is_nan()).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        Middles { order, of }
    }

    /// The faces (by index) whose triangles all lie inside one of a mark's areas.
    fn inside(&self, w: &Written) -> Vec<u32> {
        let sheets: Vec<Sheet> = w.iter().filter_map(|a| Sheet::of(a)).collect();
        let around = |k: usize| w.iter().flatten().flat_map(|l| l.iter().skip(k).step_by(3)).fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], x| [a.min(x / 1000.0), b.max(x / 1000.0)]);
        let lies: [Vec2; 3] = std::array::from_fn(|k| around(k)).map(|[a, b]| [a - SAME_OUTLINE_FT, b + SAME_OUTLINE_FT]);
        let from = self.order.partition_point(|x| x.0 < lies[0][0]);
        let near = self.order[from..].iter().take_while(|x| x.0 <= lies[0][1]).map(|x| x.1);
        let holds = |f: &u32| self.of[*f as usize].iter().all(|q| (0..3).all(|k| q[k] >= lies[k][0] && q[k] <= lies[k][1]) && sheets.iter().any(|s| s.holds(q)));
        let mut out: Vec<u32> = near.filter(holds).collect();
        out.sort_unstable();
        out
    }
}

/// A part's own faces (none for a door, gear, lift or turret).
fn own_faces(p: &Part) -> Option<&Arc<Mesh>> {
    crate::build::crew_spots::own_mesh(p)
}

/// Each surface of a Room part: whether its faces still are what was written (alone), and painted when their looks changed, their texture lies
/// elsewhere than Drydock lays it, or they glow.
fn mark_states(p: &Arc<Part>, to_room: &Mat4, marks: &[SurfaceMark]) -> Vec<MarkState> {
    let mut taken: HashSet<u32> = HashSet::new();
    let middles = own_faces(p).filter(|_| marks.iter().any(|m| !m.users)).map(|m| Middles::of(m, to_room));
    let one = |mark: &SurfaceMark| {
        let Some((m, middles)) = own_faces(p).zip(middles.as_ref()).filter(|_| !mark.users) else { return MarkState::edited() };
        let mut faces = middles.inside(&mark.written);
        faces.retain(|i| !taken.contains(i));
        if faces.is_empty() || !some_match((m, &faces), to_room, &mark.written) {
            return MarkState::edited();
        }
        taken.extend(&faces);
        let painted = !same_looks(&looks_of_some((m, &faces)), &mark.looks.to_string()) || glows(m, &faces) || !lies_as_made((m, &faces), to_room, &mark.key.to_string());
        MarkState { state: OwnedState::Follows, painted, faces }
    };
    marks.iter().map(one).collect()
}

/// How far off its place a texture still counts as lying there, in texture units: two texels of a 2048 image.
const SAME_PLACE_UV: f64 = 1.0 / 1024.0;

/// Whether a surface of this key is a corridor's: those are numbered by its legs.
pub(crate) fn is_run_surface(key: &str) -> bool {
    key.split(' ').nth(1).is_some_and(|k| k.starts_with('l'))
}

/// The corners of the one picture that a corridor's face has, in their order.
pub(crate) const PICTURE: [Vec2; 6] = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

/// Whether a face of two triangles shows one picture from corner to corner; `mirrored`, in a mesh whose triangles a mirror turned round.
pub(crate) fn one_picture(m: &Mesh, f: u32, mirrored: bool) -> bool {
    let c = m.corners(f);
    let uv = |k: usize| m.uv.at(c.start + if mirrored { k / 3 * 3 + 2 - k % 3 } else { k } as u32);
    m.kind(f) == 2 && c.len() == 6 && PICTURE.iter().enumerate().all(|(k, q)| (uv(k)[0] - q[0]).abs().max((uv(k)[1] - q[1]).abs()) <= SAME_PLACE_UV)
}

/// Whether the texture of a room's surface lies where Drydock lays it: by the room's own feet (interior/surfaces.rs `texture_axes`), at whatever
/// size, since a ship scaled whole keeps its UVs. Its attributes and its size say nothing of one that was only slid, turned or flipped. A
/// corridor's faces have one picture each: there a face cut since, by a door, can't be told, and counts as lying as made.
fn lies_as_made((m, of): SomeOf, to_room: &Mat4, key: &str) -> bool {
    let turned = |v: &Vec3| -> Vec3 { std::array::from_fn(|i| to_room[4 * i] * v[0] + to_room[4 * i + 1] * v[1] + to_room[4 * i + 2] * v[2]) };
    let laid: Vec<(Laid, Vec3, f64)> = of
        .iter()
        .flat_map(|f| laid_of(m, *f))
        .map(|l| {
            let area = length_hypot(&cross(&sub(&l.tri[1], &l.tri[0]), &sub(&l.tri[2], &l.tri[0])));
            // As it is seen, the game's triangles being clockwise.
            let n = turned(&tri_normal(&l.tri));
            (l, n, area)
        })
        .collect();
    let by_feet = |(l, n, _): &(Laid, Vec3, f64)| {
        // The largest that looks the same way says how a sliver lies.
        let Some((big, n, area)) = laid.iter().filter(|x| dot(&x.1, n) >= SAME_NORMAL).max_by(|a, b| a.2.total_cmp(&b.2)) else { return true };
        let [right, up] = texture_axes(n);
        let k = length_hypot(&big.gu);
        l.tri.iter().all(|p| {
            let e = sub(p, &l.tri[0]);
            let uv = [l.uv0[0] + dot(&e, &l.gu), l.uv0[1] + dot(&e, &l.gv)];
            let at = apply_point(to_room, p);
            // Points are stored to a ten-thousandth of a foot or so, and a turn of the plane by that grows with the way to the room's origin.
            let most = SAME_PLACE_UV + 1e-4 * k * length_hypot(&at) / area.sqrt();
            (uv[0] - k * dot(&at, &right)).abs() <= most && (uv[1] - k * dot(&at, &up)).abs() <= most
        })
    };
    if !is_run_surface(key) {
        return laid.iter().all(by_feet);
    }
    let picture = |f: u32| m.kind(f) != 2 || m.corners(f).len() != 6 || one_picture(m, f, false);
    of.iter().all(|f| picture(*f) || laid.iter().filter(|l| l.0.face == *f).all(by_feet))
}

/// Drydock's own faces have no glow: a corner's is the brush's, or light baked into it.
fn glows(m: &Mesh, faces: &[u32]) -> bool {
    faces.iter().flat_map(|f| m.corners(*f)).any(|c| m.trailer(c).first().is_some_and(|has| has & 0x10 != 0))
}

/// `c` with the looks of the surfaces that an edit only cut into other triangles written anew. Looks are kept face by face, so
/// a wall cut again (its faces joined, a point taken out of it) would read as painted, and Drydock would keep a texture the user
/// never put there. A surface counts when it was as Drydock made it before, still has its outline, and shows the same at every
/// corner. One the user painted, all or part, stays painted.
pub(crate) fn looks_after_cut(c: &Arc<Companion>, before: &Arc<Design>, after: &Arc<Design>) -> Result<Arc<Companion>, SohError> {
    let Some(e) = &c.rooms else { return Ok(c.clone()) };
    // The marks of one owned part, None when none changes.
    let marks = |o: &OwnedPart, frame: &Mat4| -> Result<Option<OwnedPart>, SohError> {
        let (Some(marks), Some(id)) = (o.surfaces.as_ref().filter(|_| !o.users), o.part) else { return Ok(None) };
        let (Some(p), Some(q)) = (before.parts.held(id), after.parts.held(id)) else { return Ok(None) };
        let (Some(m), Some(n)) = (own_faces(p).filter(|_| p.rev != q.rev), own_faces(q)) else { return Ok(None) };
        if Arc::ptr_eq(&m.shape, &n.shape) {
            return Ok(None);
        }
        let to_room = invert_affine(frame)?;
        let now = mark_states(q, &to_room, marks);
        // Read as painted, all of a sudden.
        if !now.iter().any(|s| s.painted) {
            return Ok(None);
        }
        let was = mark_states(p, &to_room, marks);
        let mut out: Option<Vec<SurfaceMark>> = None;
        for (i, (a, b)) in was.iter().zip(&now).enumerate() {
            let as_made = a.state == OwnedState::Follows && !a.painted;
            if as_made && b.state == OwnedState::Follows && b.painted && !glows(n, &b.faces) && shows_the_same((m, &a.faces), (n, &b.faces)) {
                out.get_or_insert_with(|| marks.to_vec())[i].looks = Text::from(looks_of_some((n, &b.faces)));
            }
        }
        Ok(out.map(|l| OwnedPart { surfaces: Some(Arc::new(l)), ..o.clone() }))
    };
    let parts = |l: &[OwnedPart], frame: &Mat4| -> Result<Option<Vec<OwnedPart>>, SohError> {
        let mut out: Option<Vec<OwnedPart>> = None;
        for (i, o) in l.iter().enumerate() {
            if let Some(new) = marks(o, frame)? {
                out.get_or_insert_with(|| l.to_vec())[i] = new;
            }
        }
        Ok(out)
    };
    let mut next: Option<RoomsEntry> = None;
    for (k, r) in e.rooms.iter() {
        if let Some(parts) = parts(&r.parts, &r.frame)? {
            next.get_or_insert_with(|| (**e).clone()).rooms.insert(k.clone(), Arc::new(RoomRecord { parts, ..(**r).clone() }));
        }
    }
    for (k, l) in e.links.iter().filter(|(_, l)| l.parts.iter().any(|o| o.surfaces.is_some())) {
        let Some(frame) = link_frame(e, l) else { continue };
        if let Some(parts) = parts(&l.parts, &frame)? {
            next.get_or_insert_with(|| (**e).clone()).links.insert(k.clone(), Arc::new(RoomLink { parts, ..(**l).clone() }));
        }
    }
    Ok(next.map_or_else(|| c.clone(), |e| Arc::new(Companion { rooms: Some(Arc::new(e)), ..(**c).clone() })))
}

/// Whether the faces `b` show what the faces `a` of the same outline did: the attributes of the triangle that was there, and its
/// texture at each corner to an eighth of a texel of a 2048 image.
fn shows_the_same((m, a): SomeOf, (n, b): SomeOf) -> bool {
    let laid: Vec<Laid> = a.iter().flat_map(|f| laid_of(m, *f)).collect();
    let same = |t: &Laid| {
        let mid: Vec3 = std::array::from_fn(|k| (t.tri[0][k] + t.tri[1][k] + t.tri[2][k]) / 3.0);
        let near = |l: &&Laid| dot(&l.n, &t.n) > 0.9 && dot(&sub(&mid, &l.tri[0]), &l.n).abs() <= SAME_OUTLINE_FT;
        let under = laid.iter().filter(near).map(|l| (beside_tri(&mid, l), l)).min_by(|x, y| x.0.total_cmp(&y.0));
        under.filter(|x| x.0 <= SAME_OUTLINE_FT).is_some_and(|(_, l)| {
            // Along the new triangle's sides, as the old one's texture runs there.
            let at = |p: &Vec3, l: &Laid| -> Vec2 {
                let e = sub(p, &l.tri[0]);
                [l.uv0[0] + dot(&e, &l.gu), l.uv0[1] + dot(&e, &l.gv)]
            };
            let close = |x: f64, y: f64| (x - y).abs() <= js_max(1.0 / 16384.0, 1e-6 * x.abs());
            same_attr(m.attr(l.face), n.attr(t.face)) && t.tri.iter().all(|p| {
                let (x, y) = (at(p, l), at(p, t));
                close(x[0], y[0]) && close(x[1], y[1])
            })
        })
    };
    b.iter().flat_map(|f| laid_of(n, *f)).all(|t| same(&t))
}

/// What Drydock would have written of a part as it is now: with this in the record, the part is Drydock's again and is made
/// again under its own number.
pub(crate) fn as_it_is(p: &Arc<Part>, frame: &Mat4, o: &OwnedPart) -> Result<OwnedPart, SohError> {
    let to_room = invert_affine(frame)?;
    let written = written_of_part(p, &to_room)?.map(Arc::new);
    Ok(OwnedPart { part: Some(p.id), users: false, written, settings: Text::from(settings_text(p, &to_room)), surfaces: None, ..o.clone() })
}

/// What was written of an owner's parts, for a frame that `m` takes the old one's places to: a room given another frame keeps what it
/// has where it is.
pub(crate) fn in_other_frame(parts: &[OwnedPart], m: &Mat4) -> Vec<OwnedPart> {
    let written = |w: &Arc<Written>| {
        let one = |l: &Vec<f64>| l.as_chunks::<3>().0.iter().flat_map(|q| apply_point(m, &feet(q)).map(milli)).collect::<Vec<f64>>();
        Arc::new(canonical_written(&w.iter().map(|a| a.iter().map(one).collect()).collect::<Vec<Vec<Vec<f64>>>>()))
    };
    // A void's up is the one direction among settings, turned as `settings_text` turns it.
    let settings = |t: &Text| -> Option<Text> {
        let Ok(Value::Obj(mut all)) = parse(t.as_str()?) else { return None };
        let Some(Value::Obj(mut s)) = all.get("settings").cloned() else { return None };
        let Some(Value::List(up)) = s.get("gravity_up") else { return None };
        let up: Vec<f64> = up.iter().filter_map(|x| if let Value::Num(x) = x { Some(*x) } else { None }).collect();
        let up = setting_in(&SettingValue::Vec3(up.try_into().ok()?), m);
        s.insert("gravity_up".to_owned(), up);
        all.insert("settings".to_owned(), Value::Obj(s));
        Some(Text::from(stringify(&Value::Obj(all), None)))
    };
    let marks = |l: &Arc<Vec<SurfaceMark>>| Arc::new(l.iter().map(|x| SurfaceMark { written: written(&x.written), ..x.clone() }).collect::<Vec<_>>());
    let one = |p: &OwnedPart| OwnedPart { written: p.written.as_ref().map(written), settings: settings(&p.settings).unwrap_or_else(|| p.settings.clone()), surfaces: p.surfaces.as_ref().map(marks), ..p.clone() };
    parts.iter().map(one).collect()
}

/// One surface of a Room part that Drydock keeps: its key, its faces in the part, and whether it is painted.
pub(crate) struct HeldSurface {
    pub(crate) part: PartId,
    pub(crate) key: Text,
    pub(crate) faces: Vec<u32>,
    pub(crate) painted: bool,
    /// Still as Drydock shaped it.
    pub(crate) follows: bool,
}

/// The surfaces of an owner's Room parts as they are now.
pub(crate) fn held_surfaces(d: &Arc<Design>, owner: &Owner) -> Result<Vec<HeldSurface>, SohError> {
    let mut out = vec![];
    for r in resolve_owned(d, owner)? {
        let (Some(part), Some(marks)) = (r.part, &r.owned.surfaces) else { continue };
        out.extend(marks.iter().zip(r.marks).map(|(m, s)| HeldSurface { part, key: m.key.clone(), follows: s.state == OwnedState::Follows, painted: s.painted, faces: s.faces }));
    }
    Ok(out)
}

/// A Room part of Drydock's that has nothing but the user's own faces left, of surfaces they changed by hand: the room no longer wants any of
/// its own there. It is still kept up (its light, its name), and takes Drydock's surfaces again when they are wanted. In the record: no surface
/// that is Drydock's, and `written` there but empty, which a part with surfaces never has otherwise.
fn is_leftover(o: &OwnedPart) -> bool {
    !o.users && o.surfaces.as_ref().is_some_and(|s| s.iter().all(|m| m.users)) && o.written.as_ref().is_some_and(|w| w.is_empty())
}

/// A Room part of an owner as it is now, surface by surface.
pub(crate) struct RoomPart {
    /// Its place in the owner's list.
    pub(crate) at: usize,
    pub(crate) part: PartId,
    /// Drydock's still. False for one that is all the user's: other settings, or no surface as it was made.
    pub(crate) follows: bool,
    pub(crate) surfaces: Vec<HeldSurface>,
    /// The faces that are no surface of Drydock's: changed by hand, or added.
    pub(crate) users: Vec<u32>,
}

pub(crate) fn room_parts(d: &Arc<Design>, owner: &Owner) -> Result<Vec<RoomPart>, SohError> {
    let mut out = vec![];
    for (at, r) in resolve_owned(d, owner)?.into_iter().enumerate() {
        let (Some(part), Some(marks)) = (r.part, &r.owned.surfaces) else { continue };
        let Some(mesh) = d.parts.held(part).and_then(|p| own_faces(p)) else { continue };
        let mine: HashSet<u32> = r.marks.iter().filter(|m| m.state == OwnedState::Follows).flat_map(|m| m.faces.iter().copied()).collect();
        let users = (0..mesh.faces()).filter(|f| !mine.contains(f)).collect();
        let surfaces = marks.iter().zip(r.marks).map(|(m, s)| HeldSurface { part, key: m.key.clone(), follows: s.state == OwnedState::Follows, painted: s.painted, faces: s.faces }).collect();
        out.push(RoomPart { at, part, follows: r.state == OwnedState::Follows, surfaces, users });
    }
    Ok(out)
}

/// Whether part `p` is what the owned entry says Drydock wrote: settings, and its outline or its surfaces.
fn is_written(p: &Arc<Part>, to_room: &Mat4, o: &OwnedPart) -> Result<bool, SohError> {
    // Asked of every part of the ship: most are of another type, which the text begins with (settings_text).
    let text = o.settings.to_string();
    let ty = text.strip_prefix("{\"type\":").and_then(|s| s.split_once(','));
    if ty.is_some_and(|(n, _)| n.parse::<u8>().is_ok_and(|n| n != p.ty)) {
        return Ok(false);
    }
    if !same_settings(&settings_text(p, to_room), &text) {
        return Ok(false);
    }
    if is_leftover(o) {
        return Ok(true);
    }
    if let Some(marks) = &o.surfaces {
        return Ok(marks.iter().any(|m| !m.users) && mark_states(p, to_room, marks).iter().any(|m| m.state == OwnedState::Follows));
    }
    match &o.written {
        Some(w) => part_matches(p, to_room, w),
        None => Ok(false),
    }
}

/// The state of each of an owner's parts. Others' parts (every part another record names) are never taken. A part whose
/// number changed is found again by job and outline when exactly one part fits; a part with a twin that fits as well is
/// the user's (two parts that could both be it).
fn resolve_owned<'a>(d: &Arc<Design>, owner: &'a Owner) -> Result<Vec<Resolved<'a>>, SohError> {
    let to_room = invert_affine(&owner.frame)?;
    let mut confirmed: HashSet<PartId> = HashSet::new();
    let mut first = vec![];
    for o in &owner.parts {
        let ok = match o.part.filter(|_| !o.users).and_then(|id| d.parts.held(id)) {
            Some(p) => is_written(p, &to_room, o)?,
            None => false,
        };
        confirmed.extend(o.part.filter(|_| ok));
        first.push(ok);
    }
    let mine: HashSet<PartId> = owner.parts.iter().filter_map(|o| o.part).collect();
    let others = |id: &PartId| owner.others.as_ref().is_some_and(|o| o.has(id));
    let free = |id: &PartId| !confirmed.contains(id) && (!others(id) || mine.contains(id));
    let candidates = |o: &OwnedPart, except: Option<PartId>| -> Result<Vec<PartId>, SohError> {
        let w = o.written.as_ref().or_else(|| o.surfaces.iter().flat_map(|s| s.iter()).find(|m| !m.users).map(|m| &m.written));
        let around = w.and_then(|w| box_of_written(w, &owner.frame));
        let mut out = vec![];
        // With no shape of Drydock's in it, it can't be told by one.
        if is_leftover(o) {
            return Ok(out);
        }
        // A part with faces is asked for by the box they were in; a path has no box in the index, and a Room part may have grown.
        let near: Option<Vec<&Arc<Part>>> = around.filter(|_| o.surfaces.is_none() && w.is_some_and(|w| w.iter().flatten().all(|l| l.len() > 6)) && !d.parts.index().has_doubles()).map(|b| {
            let mut found = vec![];
            let wide = Bounds { min: b.min.map(|x| x - 0.03), max: b.max.map(|x| x + 0.03) };
            d.parts.index().parts(&d.parts).meeting(&Box3::around(&wide), &mut found);
            found.iter().filter_map(|i| d.parts.get(*i as usize)).collect()
        });
        let all = || d.parts.iter().collect::<Vec<_>>();
        for p in near.unwrap_or_else(all).into_iter().filter(|p| Some(p.id) != except && free(&p.id) && d.parts.held(p.id).is_some_and(|h| h.rev == p.rev)) {
            let near = o.surfaces.is_some() || box_of_part(p)?.zip(around).is_some_and(|(a, b)| near_boxes(&a, &b));
            if near && is_written(p, &to_room, o)? {
                out.push(p.id);
            }
        }
        Ok(out)
    };
    let mut taken: HashSet<PartId> = HashSet::new();
    let mut out = vec![];
    for (o, first) in owner.parts.iter().zip(first) {
        let edited = || o.surfaces.iter().flat_map(|s| s.iter()).map(|_| MarkState::edited()).collect();
        let Some(id) = o.part else {
            out.push(Resolved { owned: o, part: None, state: OwnedState::Deleted, marks: vec![] });
            continue;
        };
        if o.users {
            let state = if o.written.is_none() && o.surfaces.is_none() { OwnedState::NotMadeHere } else { OwnedState::Edited };
            out.push(Resolved { owned: o, part: Some(id), state, marks: edited() });
            continue;
        }
        let mut part = id;
        // Two parts that are what was written: which one is Drydock's can't be told.
        let mut ok = first && (o.surfaces.is_some() || candidates(o, Some(id))?.is_empty());
        if !first {
            let mut found = candidates(o, None)?;
            found.retain(|id| !taken.contains(id));
            if let [one] = found[..] {
                part = one;
                taken.insert(one);
                ok = true;
            }
        }
        let marks = match (&o.surfaces, d.parts.held(part)) {
            (Some(marks), Some(p)) if ok => mark_states(p, &to_room, marks),
            _ => edited(),
        };
        out.push(Resolved { owned: o, part: Some(part), state: if ok { OwnedState::Follows } else { OwnedState::Edited }, marks });
    }
    Ok(out)
}

/// The owner `key` (a room's or a link's): the frame its shapes are kept in, its parts, and the parts the companion's
/// other records own. ownedStates reads it, and rebuildOwned(d, ownerOf(c, key), ...) then takes the same parts as its
/// own. Throws SohError when the record holds neither.
pub fn owner_of(c: &Companion, key: &str) -> Result<Owner, SohError> {
    let k = Text::from(key);
    let made = c.rooms.as_ref().and_then(|e| {
        if let Some(r) = e.rooms.get(&k) {
            return Some((r.frame, r.parts.clone()));
        }
        let l = e.links.get(&k)?;
        Some((link_frame(e, l)?, l.parts.clone()))
    });
    let Some((frame, parts)) = made else {
        return Err(SohError::new(format!("there is no room or link {} in the rooms record. Nothing was changed.", stringify(&Value::Str(key.to_owned()), None))));
    };
    // The part ids every other record of the companion names as owned.
    let named = c.rooms.iter().flat_map(|e| e.rooms.iter().map(|(k, r)| (k, &r.parts)).chain(e.links.iter().map(|(k, l)| (k, &l.parts))));
    let others = named.filter(|(n, _)| **n != k).flat_map(|(_, parts)| parts.iter().filter_map(|p| p.part)).collect();
    Ok(Owner { frame, parts, others: Some(others) })
}

// ------------------------------------------------------------------ rebuilding

/// A triangle's texture as a function of place: uv = uv0 + ((p - p0)·gu, (p - p0)·gv), gu and gv in its plane.
pub(crate) struct Laid {
    pub(crate) tri: Tri,
    n: Vec3,
    pub(crate) uv0: Vec2,
    pub(crate) gu: Vec3,
    pub(crate) gv: Vec3,
    pub(crate) face: u32,
    /// Its triangle's number in the mesh.
    pub(crate) at: u32,
}

pub(crate) fn laid_of(m: &Mesh, face: u32) -> impl Iterator<Item = Laid> + '_ {
    let pos = m.shape.pos.view();
    m.tris(face).filter_map(move |t| {
        let [a, b, c] = pos.tri(t);
        let [ua, ub, uc] = [0, 1, 2].map(|k| m.uv.at(t * 3 + k));
        let e1 = sub(b, a);
        let e2 = sub(c, a);
        let n0 = cross(&e1, &e2);
        let area = length_hypot(&n0);
        if area < 1e-12 {
            return None;
        }
        // The gradient in the plane whose steps along e1 and e2 are d1 and d2 (the dual basis of e1, e2).
        let (g11, g12, g22) = (dot(&e1, &e1), dot(&e1, &e2), dot(&e2, &e2));
        let det = g11 * g22 - g12 * g12;
        let grad = |d1: f64, d2: f64| {
            let x = (d1 * g22 - d2 * g12) / det;
            let y = (d2 * g11 - d1 * g12) / det;
            [e1[0] * x + e2[0] * y, e1[1] * x + e2[1] * y, e1[2] * x + e2[2] * y]
        };
        let n = [n0[0] / area, n0[1] / area, n0[2] / area];
        Some(Laid { tri: [*a, *b, *c], n, uv0: ua, gu: grad(ub[0] - ua[0], uc[0] - ua[0]), gv: grad(ub[1] - ua[1], uc[1] - ua[1]), face, at: t })
    })
}

/// How far `q` is from the triangle, seen along its normal: 0 inside its outline, else to its nearest edge.
fn beside_tri(q: &Vec3, l: &Laid) -> f64 {
    let up = dot(&sub(q, &l.tri[0]), &l.n);
    let flat = sub(q, &l.n.map(|x| x * up));
    let [a, b, c] = &l.tri;
    let edges = [(a, b), (b, c), (c, a)];
    if edges.iter().all(|(p, r)| dot(&cross(&sub(r, p), &sub(&flat, p)), &l.n) >= -1e-12) {
        return 0.0;
    }
    let to_edge = edges.map(|(p, r)| {
        let d = sub(r, p);
        let t = clamp_share(dot(&sub(&flat, p), &d) / dot(&d, &d));
        length_hypot(&sub(&flat, &[p[0] + d[0] * t, p[1] + d[1] * t, p[2] + d[2] * t]))
    });
    js_min(js_min(to_edge[0], to_edge[1]), to_edge[2])
}

fn clamp_share(t: f64) -> f64 {
    clamp(t, 0.0, 1.0)
}

/// Adds face `f` of `ship` (Drydock's) in the looks of the faces the user painted: the attributes of the old triangle
/// nearest its middle, and that triangle's texture carried on over the new corners.
pub(crate) fn put_with_looks(out: &mut MeshBuilder, ship: &Mesh, f: u32, laid: &[Laid], old: &Mesh) {
    let pos = ship.shape.pos.view();
    let pts = || pos.iter_of(ship.corners(f));
    let n = pts().len() as f64;
    let mid: Vec3 = std::array::from_fn(|i| pts().fold(0.0, |s, p| s + p[i]) / n);
    let mut best: Option<&Laid> = None;
    let mut far = f64::INFINITY;
    for l in laid {
        let x = beside_tri(&mid, l);
        if best.is_none() || x < far {
            (best, far) = (Some(l), if x < far { x } else { far });
        }
    }
    let Some(l) = best else {
        out.copy_face(ship, f);
        return;
    };
    for c in ship.corners(f) {
        let e = sub(pos.at(c), &l.tri[0]);
        out.corner(*pos.at(c), *ship.nrm.view().at(c), [l.uv0[0] + dot(&e, &l.gu), l.uv0[1] + dot(&e, &l.gv)], ship.trailer(c));
    }
    out.face(ship.kind(f), old.attr(l.face), ship.face_edges(f), None);
    out.as_in(ship, f);
}

/// A part or surface left as the user has it.
#[derive(Clone, PartialEq, Debug)]
pub struct KeptOwned {
    pub job: OwnedJob,
    pub key: String,
    pub state: OwnedState,
}

#[derive(Clone)]
pub struct RebuildOwnedResult {
    pub design: Arc<Design>,
    pub change: ChangeEvent,
    pub parts: Vec<OwnedPart>,
    pub kept: Vec<KeptOwned>,
}

fn job_name(j: OwnedJob) -> String {
    format!("{j:?}").to_lowercase()
}

/// What stays of a Room part that is rebuilt surface by surface.
#[derive(Default)]
struct Staying<'a> {
    /// The part as it is, and its faces to keep as they are.
    cur: Option<&'a Arc<Mesh>>,
    keep: Vec<u32>,
    /// The faces of each surface the user painted.
    looks: Vec<(String, &'a [u32])>,
    /// The surfaces the user changed: Drydock's faces for them are left out.
    edited: Vec<String>,
}

/// A part `w` asks for under number `n`, built by new_part in the ship, with its surfaces' marks.
fn make_wanted(d: &Arc<Design>, frame: &Mat4, to_room: &Mat4, w: &WantedPart, n: PartId, stay: &Staying) -> Result<(Arc<Part>, Option<Vec<SurfaceMark>>), SohError> {
    let mut marks = None;
    let geom = if let Some(own) = &w.faces {
        let ship = transform_faces(own, frame)?;
        let left_out: HashSet<u32> = w.surfaces.iter().flat_map(|s| s.iter()).filter(|(k, _)| stay.edited.contains(k)).flat_map(|(_, idx)| idx.iter().copied()).collect();
        let surfaces: Vec<(&String, Vec<u32>)> = w
            .surfaces
            .iter()
            .flat_map(|s| s.iter())
            .filter(|(k, _)| !stay.edited.contains(k))
            .map(|(k, idx)| (k, idx.iter().copied().filter(|i| !left_out.contains(i)).collect()))
            .collect();
        let mut out = MeshBuilder::new(0, 0);
        let mut done: HashSet<&String> = HashSet::new();
        // Each face's surface, the first that names it.
        let mut surface: Vec<Option<usize>> = vec![None; ship.faces() as usize];
        for (n, (_, idx)) in surfaces.iter().enumerate() {
            idx.iter().for_each(|i| if surface[*i as usize].is_none() { surface[*i as usize] = Some(n) });
        }
        for i in (0..ship.faces()).filter(|i| !left_out.contains(i)) {
            let surface = surface[i as usize].map(|n| &surfaces[n]);
            let old_of = |k: &String| stay.looks.iter().find(|(n, _)| n == k).map(|x| x.1);
            let painted = surface.and_then(|(k, idx)| Some((*k, idx, stay.cur?, old_of(k)?)));
            let Some((key, mine, cur, old)) = painted else {
                out.copy_face(&ship, i);
                continue;
            };
            if !done.insert(key) {
                continue;
            }
            // The same shape: the user's faces as they are. A new shape: Drydock's faces in the user's paint and texture.
            if some_match((cur, old), to_room, &written_of_some((&ship, mine), to_room)) {
                for f in old {
                    out.copy_face(cur, *f);
                }
            } else {
                let laid: Vec<Laid> = old.iter().flat_map(|f| laid_of(cur, *f)).collect();
                mine.iter().for_each(|f| put_with_looks(&mut out, &ship, *f, &laid, cur));
            }
        }
        if let Some(cur) = stay.cur {
            for f in &stay.keep {
                out.copy_face(cur, *f);
            }
        }
        if w.surfaces.is_some() {
            // Each mark's looks are Drydock's own (the wanted faces'), so a surface that kept the user's looks still reads as
            // painted.
            let mark = |(k, idx): &(&String, Vec<u32>)| SurfaceMark {
                key: Text::from(k.as_str()),
                users: false,
                written: Arc::new(written_of_some((&ship, idx), to_room)),
                looks: Text::from(looks_of_some((own, idx))),
            };
            marks = Some(surfaces.iter().map(mark).collect());
        }
        PartGeometry::Faces { faces: out.finish(Some(&ship)) }
    } else {
        let [from, to] = w.ends.unwrap_or_default().map(|e| apply_point(frame, &e));
        PartGeometry::FromTo { from, to, facing: w.facing.map(|f| crate::model::mat4::apply_vector(frame, &f)) }
    };
    let opts = NewPartOptions { group: Some(w.group.clone()), ..NewPartOptions::default() };
    let p = new_part(d, &TypeOrName::Type(f64::from(w.ty)), &geom, Some(&w.settings), &opts).map_err(|e| {
        let why = e.message.strip_suffix('.').unwrap_or(&e.message);
        SohError::new(format!("the wanted part {} {}: {why}. Nothing was changed.", job_name(w.job), w.key))
    })?;
    let mut p = p.with_body(p.body.clone());
    p.id = n;
    Ok((Arc::new(p), marks))
}

/// Replaces the parts Drydock keeps for an owner (a room's or a link's `{ frame, parts }`; pass ownerOf(c, key), so the
/// parts other records own are never taken, as ownedStates sees them) with `wanted`: a part that follows is rebuilt under
/// its own number; an edited one, or one not made here, is skipped (kept as it is, and marked the user's); a deleted one
/// stays out unless `o.bringBack` names its key. In a Room part each surface is rebuilt alone: an edited surface keeps
/// its faces, so do faces that belong to no surface, and a painted surface's shape follows while its looks stay:
/// unchanged in shape, it keeps the user's faces as they are (every color and texture); changed, its new faces take the
/// user's paint and texture where they lie (looksCarried). Either way it still reads as painted. A wanted part with no
/// entry is added under the lowest free number; a part that follows and is no longer wanted is removed. Returns the
/// design, its change, the owner's new parts list (the companion step writes it), and what was skipped. Throws SohError,
/// changing nothing, for two wanted parts of one job and key, or a part newPart can't build.
pub fn rebuild_owned(d: &Arc<Design>, owner: &Owner, wanted: &[WantedPart], bring_back: &[String]) -> Result<RebuildOwnedResult, SohError> {
    let mut want: HashSet<String> = HashSet::new();
    for w in wanted {
        let name = format!("{} {}", job_name(w.job), w.key);
        if !want.insert(name.clone()) {
            return Err(SohError::new(format!("two wanted parts are both {name}. Nothing was changed.")));
        }
        if w.faces.is_none() == w.ends.is_none() {
            return Err(SohError::new(format!("the wanted part {name} needs faces or two ends, not both. Nothing was changed.")));
        }
    }
    let to_room = invert_affine(&owner.frame)?;
    let resolved = resolve_owned(d, owner)?;
    let mut used: HashSet<PartId> = d.parts.iter().map(|p| p.id).collect();
    let mut next_id = || {
        let n = (1..=u16::MAX).map(PartId).find(|n| !used.contains(n)).ok_or_else(|| SohError::new("the design has no part number left. Nothing was changed."))?;
        used.insert(n);
        Ok::<_, SohError>(n)
    };
    let mut replaced: JsMap<PartId, Arc<Part>> = JsMap::new();
    let mut added: Vec<Arc<Part>> = vec![];
    let mut out: Vec<OwnedPart> = vec![];
    let mut kept: Vec<KeptOwned> = vec![];
    let entry = |w: &WantedPart, part: &Arc<Part>, marks: Option<Vec<SurfaceMark>>, old: Vec<SurfaceMark>| -> Result<OwnedPart, SohError> {
        let written = if marks.is_some() { None } else { written_of_part(part, &to_room)?.map(Arc::new) };
        let surfaces = marks.map(|mut m| {
            let more: Vec<SurfaceMark> = old.into_iter().filter(|o| !m.iter().any(|x| x.key == o.key)).collect();
            m.extend(more);
            Arc::new(m)
        });
        Ok(OwnedPart { part: Some(part.id), job: w.job, key: Text::from(w.key.as_str()), users: false, written, settings: Text::from(settings_text(part, &to_room)), surfaces })
    };
    let as_user = |r: &Resolved| {
        let surfaces = r.owned.surfaces.as_ref().map(|s| Arc::new(s.iter().map(|m| SurfaceMark { users: true, ..m.clone() }).collect()));
        OwnedPart { part: r.part, users: r.owned.users || r.state == OwnedState::Edited, surfaces, ..r.owned.clone() }
    };
    let keeping = |r: &Resolved| KeptOwned { job: r.owned.job, key: r.owned.key.to_string(), state: r.state };
    for w in wanted {
        let r = resolved.iter().rev().find(|r| r.owned.job == w.job && r.owned.key == *w.key.as_str());
        let r = match r {
            Some(r) if !(r.state == OwnedState::Deleted && bring_back.contains(&w.key)) => r,
            _ => {
                let (part, marks) = make_wanted(d, &owner.frame, &to_room, w, next_id()?, &Staying::default())?;
                out.push(entry(w, &part, marks, vec![])?);
                added.push(part);
                continue;
            }
        };
        let cur = match r.part.filter(|_| r.state == OwnedState::Follows).and_then(|id| d.parts.held(id)) {
            Some(p) => p,
            // Also a Room part none of whose surfaces still follows: all of it is the user's now.
            None => {
                out.push(if r.state == OwnedState::Deleted { r.owned.clone() } else { as_user(r) });
                kept.push(keeping(r));
                continue;
            }
        };
        let mut stay = Staying::default();
        let mut old_marks = vec![];
        if let Some(marks) = &r.owned.surfaces {
            // Each surface alone: following ones are rebuilt (their paint carried), edited ones and loose faces stay.
            let following: HashSet<u32> = r.marks.iter().filter(|m| m.state == OwnedState::Follows).flat_map(|m| m.faces.iter().copied()).collect();
            stay.cur = own_faces(cur);
            stay.keep = (0..stay.cur.map_or(0, |m| m.faces())).filter(|f| !following.contains(f)).collect();
            for (mark, m) in marks.iter().zip(&r.marks) {
                if m.state != OwnedState::Follows {
                    stay.edited.push(mark.key.to_string());
                    old_marks.push(SurfaceMark { users: true, ..mark.clone() });
                } else if m.painted && !m.faces.is_empty() {
                    stay.looks.push((mark.key.to_string(), &m.faces));
                }
            }
        }
        let (part, marks) = make_wanted(d, &owner.frame, &to_room, w, cur.id, &stay)?;
        out.push(entry(w, &part, marks.or_else(|| r.owned.surfaces.is_some().then(Vec::new)), old_marks)?);
        kept.extend(stay.edited.into_iter().map(|key| KeptOwned { job: r.owned.job, key, state: OwnedState::Edited }));
        replaced.set(cur.id, part);
    }
    let mut removed: JsSet<PartId> = JsSet::new();
    for r in resolved.iter().filter(|r| !want.contains(&format!("{} {}", job_name(r.owned.job), r.owned.key))) {
        match (r.state, r.part) {
            (OwnedState::Follows, Some(id)) => drop(removed.add(id)),
            (OwnedState::Deleted, _) => {}
            _ => {
                out.push(as_user(r));
                kept.push(keeping(r));
            }
        }
    }
    let changed = replaced.keys().filter(|id| !removed.has(id)).copied().collect();
    let change = ChangeEvent::parts(added.iter().map(|p| p.id).collect(), removed.iter().copied().collect(), changed);
    let design = if replaced.is_empty() && added.is_empty() && removed.is_empty() {
        d.clone()
    } else {
        let parts: Vec<Arc<Part>> = d.parts.iter().filter(|p| !removed.has(&p.id)).map(|p| replaced.get(&p.id).unwrap_or(p).clone()).chain(added).collect();
        d.with_parts(d.parts.after(parts.into()))
    };
    Ok(RebuildOwnedResult { design, change, parts: out, kept })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall 2 ft by 1 cut along either diagonal, its picture running `per_ft` across.
    fn wall(other: bool, attr: u8, per_ft: f64) -> Arc<Mesh> {
        let p: [Vec3; 4] = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 1.0], [0.0, 0.0, 1.0]];
        let mut b = MeshBuilder::new(2, 2);
        for t in if other { [[0, 1, 3], [1, 2, 3]] } else { [[0, 1, 2], [0, 2, 3]] } {
            t.iter().for_each(|k: &usize| b.corner(p[*k], [0.0, -1.0, 0.0], [p[*k][0] * per_ft, p[*k][2] / 4.0], &[0]));
            b.face(1, &[2, attr], &[], None);
        }
        b.finish(None)
    }

    #[test]
    fn a_wall_cut_another_way_isnt_painted_and_a_painted_one_is() {
        let (was, cut) = (wall(false, 1, 0.5), wall(true, 1, 0.5));
        let same = |m: &Arc<Mesh>| shows_the_same((&was, &[0, 1]), (m, &[0, 1]));
        // Its looks are other ones, by the first sides of its triangles, and it shows the same.
        assert!(!same_looks(&looks_of(&was), &looks_of(&cut)) && same(&cut));
        assert!(!same(&wall(true, 2, 0.5)) && !same(&wall(true, 1, 0.25)));
    }
}
