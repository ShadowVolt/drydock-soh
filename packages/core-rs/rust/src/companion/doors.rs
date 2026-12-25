// SPDX-License-Identifier: MIT
//! What the door builder made each door from (companion/doors.ts).

use super::given::{has_other_keys, id as id_of, ids as ids_of, list, num, num_list, nums, obj, one_of, str_value, word, Out};
use crate::companion::{DoorMade, DoorMotion, DoorPreset, DoorSide, Edge};
use crate::js::json::{stringify, string_value, Map};
use crate::js::jsmath::cos;
use crate::model::args::quoted;
use crate::model::mat4::{apply_direction, apply_vector};
use crate::vec3::{cross, dot, length_hypot, Vec3};
use crate::companion::{Companion, DoorRecord};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::mat4::Mat4;
use crate::planned::Makers;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Null, or why `v` can't be a stored door record (names the field).
pub fn door_record_problem(v: &Value) -> Option<String> {
    read(v).err()
}

/// A fresh copy of the record `v` (which passed doorRecordProblem).
pub fn read_door_record(v: &Value) -> Option<DoorRecord> {
    read(v).ok()
}

/// The record of door `id`, or null when it has none.
pub fn door_record_of(c: &Arc<Companion>, id: PartId) -> Option<DoorRecord> {
    c.doors.get(&id).cloned()
}

/// `c` with door `id`'s record set, or taken away with null.
pub fn with_door_record(c: &Arc<Companion>, id: PartId, r: Option<&DoorRecord>) -> Result<Arc<Companion>, SohError> {
    let mut doors = (*c.doors).clone();
    match r {
        None if !doors.contains_key(&id) => return Ok(c.clone()),
        None => drop(doors.remove(&id)),
        Some(r) => {
            let next = read(&write_door_record(r)).map_err(|why| SohError::new(format!("door {id}'s record can't be stored: {why}")))?;
            if doors.get(&id) == Some(&next) {
                return Ok(c.clone());
            }
            doors.insert(id, next);
        }
    }
    Ok(Arc::new(Companion { doors: Arc::new(doors), ..(**c).clone() }))
}

/// The companion with the records of doors `ids` moved whole by `m` (transformParts, transformDesign, scaleShip): the stored normal turns with the leaf (applyDirection, as the faces' normals do), the stored along-direction moves ...
pub fn follow_door_records(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Result<Arc<Companion>, SohError> {
    let mut doors: Option<crate::companion::IdMap<DoorRecord>> = None;
    let mut seen = std::collections::HashSet::new();
    for id in ids.iter().filter(|id| seen.insert(**id)) {
        let Some(r) = c.doors.get(id) else { continue };
        let next = match r.normal {
            None => {
                let k = r.motion.and_then(|_| uniform_scale(m)).unwrap_or(1.0);
                if k == 1.0 {
                    continue;
                }
                DoorRecord { motion: r.motion.map(|x| stretched(x, k)), ..r.clone() }
            }
            Some(was) => followed(r, &was, m)?,
        };
        doors.get_or_insert_with(|| (*c.doors).clone()).insert(*id, next);
    }
    Ok(doors.map_or_else(|| c.clone(), |d| Arc::new(Companion { doors: Arc::new(d), ..(**c).clone() })))
}

/// The record of `copy`, a copy of door `of` moved by `m` (None: where it was). The parts made with the first door and its sides
/// stay the first one's: a rebuild finds the copy's own.
pub fn copy_door_record(c: &Arc<Companion>, of: PartId, copy: PartId, m: Option<&Mat4>) -> Result<Arc<Companion>, SohError> {
    let Some(r) = door_record_of(c, of) else { return Ok(c.clone()) };
    let c = with_door_record(c, copy, Some(&DoorRecord { sides: None, made: DoorMade { voids: vec![], paths: vec![], lining: vec![] }, ..r }))?;
    m.map_or_else(|| Ok(c.clone()), |m| follow_door_records(&c, &[copy], m))
}

const DIRECTIONS: [(&str, Edge); 4] = [("left", Edge::Left), ("right", Edge::Right), ("up", Edge::Top), ("down", Edge::Bottom)];
const HINGES: [(&str, Edge); 4] = [("left", Edge::Left), ("right", Edge::Right), ("top", Edge::Top), ("bottom", Edge::Bottom)];
const OPENS_TO: [(&str, bool); 2] = [("front", true), ("back", false)];
const PRESETS: [(&str, DoorPreset); 2] = [("hatch", DoorPreset::Hatch), ("interior", DoorPreset::Interior)];

fn words<T>(l: &[(&str, T)]) -> String {
    l.iter().map(|(w, _)| format!("'{w}'")).collect::<Vec<_>>().join(", ")
}

fn shown(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Undef) => "nothing".to_owned(),
        Some(Value::Str(s)) => format!("'{s}'"),
        Some(v) => stringify(v, None),
    }
}

fn read_motion(v: &Value) -> Result<DoorMotion, String> {
    let m = obj(v).ok_or("its motion must be null (the door's own states kept) or an object with a kind ('slide', 'swing' or 'split')")?;
    let over_0 = |k: &str| num(m.get(k)).filter(|x| *x > 0.0);
    match m.get("kind") {
        Some(Value::Str(k)) if k == "slide" => {
            if has_other_keys(m, &["kind", "direction", "distanceFt"]) {
                return Err("its slide motion is { kind, direction, distanceFt }".to_owned());
            }
            let direction = one_of(m.get("direction"), &DIRECTIONS).ok_or_else(|| format!("its motion's slide direction must be {}, got {}", words(&DIRECTIONS), shown(m.get("direction"))))?;
            let distance_ft = over_0("distanceFt").ok_or_else(|| format!("its motion's slide distanceFt must be a number over 0, got {}", shown(m.get("distanceFt"))))?;
            Ok(DoorMotion::Slide { direction, distance_ft })
        }
        Some(Value::Str(k)) if k == "swing" => {
            if has_other_keys(m, &["kind", "hinge", "angleDeg", "opensTo"]) {
                return Err("its swing motion is { kind, hinge, angleDeg, opensTo }".to_owned());
            }
            let hinge = one_of(m.get("hinge"), &HINGES).ok_or_else(|| format!("its motion's swing hinge must be {}, got {}", words(&HINGES), shown(m.get("hinge"))))?;
            let angle_deg = num(m.get("angleDeg")).filter(|a| (1.0..=180.0).contains(a)).ok_or_else(|| format!("its motion's swing angleDeg must be from 1 to 180, got {}", shown(m.get("angleDeg"))))?;
            let opens_to_front = one_of(m.get("opensTo"), &OPENS_TO).ok_or_else(|| format!("its motion's swing opensTo must be {}, got {}", words(&OPENS_TO), shown(m.get("opensTo"))))?;
            Ok(DoorMotion::Swing { hinge, angle_deg, opens_to_front })
        }
        Some(Value::Str(k)) if k == "split" => {
            if has_other_keys(m, &["kind", "distanceFt"]) {
                return Err("its split motion is { kind, distanceFt }, with distanceFt left out for the default".to_owned());
            }
            let distance_ft = over_0("distanceFt");
            match m.get("distanceFt") {
                Some(v) if distance_ft.is_none() && *v != Value::Undef => Err(format!("its motion's split distanceFt, when given, must be a number over 0, got {}", shown(Some(v)))),
                _ => Ok(DoorMotion::Split { distance_ft }),
            }
        }
        k => Err(format!("its motion kind must be 'slide', 'swing' or 'split', got {}", shown(k))),
    }
}

/// The fields every record has but what was made with the door, which a cached prop's has by other names.
pub(super) fn read_but_made(m: &Map) -> Result<DoorRecord, String> {
    let motion = match m.get("motion") {
        Some(Value::Null) => None,
        v => Some(read_motion(v.unwrap_or(&Value::Undef))?),
    };
    let preset = one_of(m.get("preset"), &PRESETS).ok_or_else(|| format!("its preset must be {}, got {}", words(&PRESETS), shown(m.get("preset"))))?;
    Ok(DoorRecord { motion, preset, sides: None, made: DoorMade { voids: vec![], paths: vec![], lining: vec![] }, normal: None, along: None })
}

/// The record, or why it isn't one: the field is named.
fn read(v: &Value) -> Result<DoorRecord, String> {
    const FIELDS: &str = "{ motion, preset, sides, made, normal?, along? }";
    let m = obj(v).ok_or_else(|| format!("a door record is an object: {FIELDS}"))?;
    let odd = |m: &Map, known: &[&str]| m.iter().map(|(k, _)| k).find(|k| !known.iter().any(|n| *k == n)).map(|k| quoted(Some(&string_value(&k.to_units()))));
    if let Some(k) = odd(m, &["motion", "preset", "sides", "made", "normal", "along"]) {
        return Err(format!("a door record has no field {k}; it is {FIELDS}"));
    }
    let mut out = read_but_made(m)?;
    if m.get("sides") != Some(&Value::Null) {
        let side = |v: &Value| if *v == str_value("outside") { Some(DoorSide::Outside) } else { id_of(Some(v)).map(DoorSide::Part) };
        let two = match list(m.get("sides")) {
            Some([a, b]) => side(a).zip(side(b)),
            _ => None,
        };
        out.sides = Some(two.map(|(a, b)| [a, b]).ok_or("its sides must be null or two sides, each a part id or 'outside'")?);
    }
    let made = m.get("made").and_then(obj).ok_or("its made must be an object: { voids, paths, lining }")?;
    if let Some(k) = odd(made, &["voids", "paths", "lining"]) {
        return Err(format!("its made has no field {k}; it is {{ voids, paths, lining }}"));
    }
    let ids = |k: &str| ids_of(made.get(k)).ok_or_else(|| format!("its made.{k} must be a list of part ids"));
    out.made = DoorMade { voids: ids("voids")?, paths: ids("paths")?, lining: ids("lining")? };
    let way = |k: &str| match m.get(k) {
        None | Some(Value::Undef) => Ok(None),
        v => nums::<3>(v).filter(|q| *q != [0.0; 3]).map(Some).ok_or_else(|| format!("its {k}, when given, must be three numbers, not all 0")),
    };
    (out.normal, out.along) = (way("normal")?, way("along")?);
    if let (Some(n), Some(a)) = (&out.normal, &out.along) {
        let lean = dot(n, a).abs() / (length_hypot(n) * length_hypot(a));
        // Five degrees off parallel.
        if lean.is_nan() || lean >= cos((5.0 * std::f64::consts::PI) / 180.0) {
            let shown = |q: &Vec3| stringify(&num_list(q), None);
            return Err(format!("its along {} runs along its normal {}; it must lie across the leaf, more than 5\u{b0} off the normal", shown(a), shown(n)));
        }
    }
    Ok(out)
}

/// The fields every record has, as the file has them, but the sides and what was made.
pub(super) fn write_but_made<Id>(r: &DoorRecord<Id>) -> Out {
    let motion = match r.motion {
        None => Value::Null,
        Some(DoorMotion::Slide { direction, distance_ft }) => Out::new().put("kind", str_value("slide")).put("direction", word(direction, &DIRECTIONS)).put("distanceFt", Value::Num(distance_ft)).done(),
        Some(DoorMotion::Swing { hinge, angle_deg, opens_to_front }) => {
            Out::new().put("kind", str_value("swing")).put("hinge", word(hinge, &HINGES)).put("angleDeg", Value::Num(angle_deg)).put("opensTo", word(opens_to_front, &OPENS_TO)).done()
        }
        Some(DoorMotion::Split { distance_ft }) => Out::new().put("kind", str_value("split")).maybe("distanceFt", distance_ft.map(Value::Num)).done(),
    };
    Out::new().put("motion", motion).put("preset", word(r.preset, &PRESETS))
}

/// A record as the file has it.
pub(super) fn write_door_record(r: &DoorRecord) -> Value {
    record_value(r, &|id| Value::Num(f64::from(id.0)))
}

/// The same for a record that names its helpers another way (a prop's, by its members' stable ids).
pub(crate) fn record_value<Id>(r: &DoorRecord<Id>, name: &dyn Fn(&Id) -> Value) -> Value {
    let side = |s: &DoorSide| match s {
        DoorSide::Outside => str_value("outside"),
        DoorSide::Part(id) => Value::Num(f64::from(id.0)),
    };
    let sides = r.sides.as_ref().map_or(Value::Null, |s| Value::List(s.iter().map(side).collect()));
    let ids = |l: &[Id]| Value::List(l.iter().map(name).collect());
    let made = Out::new().put("voids", ids(&r.made.voids)).put("paths", ids(&r.made.paths)).put("lining", ids(&r.made.lining)).done();
    let way = |q: &Option<Vec3>| q.as_ref().map(|q| num_list(q));
    write_but_made(r).put("sides", sides).put("made", made).maybe("normal", way(&r.normal)).maybe("along", way(&r.along)).done()
}

/// The motion with its ways changed over: left with right, and up with down.
fn swapped(m: DoorMotion, lr: bool, ud: bool) -> DoorMotion {
    let other = |e: Edge| match e {
        Edge::Left if lr => Edge::Right,
        Edge::Right if lr => Edge::Left,
        Edge::Top if ud => Edge::Bottom,
        Edge::Bottom if ud => Edge::Top,
        e => e,
    };
    match m {
        DoorMotion::Slide { direction, distance_ft } => DoorMotion::Slide { direction: other(direction), distance_ft },
        DoorMotion::Swing { hinge, angle_deg, opens_to_front } => DoorMotion::Swing { hinge: other(hinge), angle_deg, opens_to_front },
        m => m,
    }
}

fn stretched(m: DoorMotion, k: f64) -> DoorMotion {
    match m {
        m if (k - 1.0).abs() < 1e-12 => m,
        DoorMotion::Slide { direction, distance_ft } => DoorMotion::Slide { direction, distance_ft: distance_ft * k },
        DoorMotion::Split { distance_ft } => DoorMotion::Split { distance_ft: distance_ft.map(|d| d * k) },
        m => m,
    }
}

/// How much `m` stretches along a direction.
fn stretch_along(m: &Mat4, v: &Vec3) -> f64 {
    let l: Vec3 = std::array::from_fn(|i| m[i * 4] * v[0] + m[i * 4 + 1] * v[1] + m[i * 4 + 2] * v[2]);
    length_hypot(&l) / length_hypot(v)
}

/// The one scale `m` has every way; None when it shears or scales unevenly.
fn uniform_scale(m: &Mat4) -> Option<f64> {
    let cols: [Vec3; 3] = std::array::from_fn(|j| [m[j], m[4 + j], m[8 + j]]);
    let s = cols.map(|c| length_hypot(&c));
    let tol = 1e-9 * s[0] * s[0];
    let square = [(0, 1), (0, 2), (1, 2)].iter().all(|(a, b)| dot(&cols[*a], &cols[*b]).abs() <= tol);
    (s.iter().all(|x| (x - s[0]).abs() <= 1e-9 * s[0]) && square).then_some(s[0])
}

/// A leaf's level direction from its normal; None for one that lies flat.
fn sideways(n: &Vec3) -> Option<Vec3> {
    const LEVEL_Z: f64 = 0.9;
    let len = length_hypot(n);
    if len.is_nan() || len <= 0.0 || (n[2] / len).abs() >= LEVEL_Z || n[2].is_nan() {
        return None;
    }
    let level = crate::js::jsmath::hypot2(n[0], n[1]);
    Some([-n[1] / level, n[0] / level, 0.0])
}

/// The record of a door moved whole by `m`, whose leaf faced `was`.
fn followed(r: &DoorRecord, was: &Vec3, m: &Mat4) -> Result<DoorRecord, SohError> {
    let normal = apply_direction(m, was)?;
    let along = r.along.map(|a| apply_vector(m, &a));
    let motion = match (r.motion, sideways(was).or(r.along), sideways(&normal).or(along)) {
        (Some(motion), Some(t_was), Some(t_now)) => {
            let up_was = cross(was, &t_was);
            let axis = if matches!(motion, DoorMotion::Slide { direction: Edge::Top | Edge::Bottom, .. }) { &up_was } else { &t_was };
            let turned = swapped(motion, dot(&apply_vector(m, &t_was), &t_now) < 0.0, dot(&apply_vector(m, &up_was), &cross(&normal, &t_now)) < 0.0);
            Some(stretched(turned, stretch_along(m, axis)))
        }
        (Some(motion), ..) => Some(stretched(motion, uniform_scale(m).unwrap_or(1.0))),
        (None, ..) => None,
    };
    Ok(DoorRecord { motion, normal: Some(normal), along, ..r.clone() })
}
