// SPDX-License-Identifier: MIT
//! What a landing gear is made of and how it moves (build/GEAR.md): its pieces, what each rides on, their hinges and slides, and
//! which of its states the user modeled. The game stores a mesh for each state and nothing else, so this lives in the companion
//! alone. The TypeScript core never had it.
//!
//! - The landed mesh (state 0) is the only source. Nothing of it is stored here, and no fingerprint.
//! - Every place and direction is in the ship's own coordinates with the gear landed.
//! - An edit that moves, copies or removes parts calls the functions here; whose a step is after an edit is worked out in
//!   model/gear_kept.rs.

use super::given::{has_other_keys, id, id_key, list, num_list, nums, obj, one_of, rest, some_map, str_value, text, text_value, word, Out};
use super::links::list_ids;
use super::rec::{IdMap, Text};
use super::types::{Axis, Companion, Extra, LiveSymmetry};
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::json::Map;
use crate::model::args::is_int;
use crate::model::mat4::{apply_point, apply_vector, determinant3, Mat4};
use crate::model::symmetry_follow::follow_plane;
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none. The gear's edits are in build/gear_builder.rs.
pub fn register(_: &mut Makers) {}

pub const FOLDING_VERSION: u32 = 1;

/// The states between landed (0) and flying (10).
pub const BETWEEN: [u8; 9] = [1, 2, 3, 4, 5, 6, 7, 8, 9];
/// The state that is the flying pose, as `yours` names it.
pub const FLYING: u8 = 10;

/// The record of one landing gear.
#[derive(Clone, PartialEq, Debug)]
pub struct Folding {
    /// In the order of their faces: piece i is the next `faces` stored faces of the landed mesh. The runs add up to the mesh.
    pub pieces: Vec<Piece>,
    /// The key the next new piece gets. A key is never used again, so `on` can't come to mean another piece.
    pub next_key: u32,
    /// The steps the gear stores, ascending, of 1 to 9. The landed and the flying state are always stored.
    pub between: Vec<u8>,
    /// The states the user modeled, or chose to leave empty, ascending: steps of `between`, and 10. Drydock never changes them.
    pub yours: Vec<u8>,
    /// The parts that stand for the gear while it is taken out, in the order Put Back joins them. Empty: nothing is out.
    pub out: Vec<OutPart>,
    /// The leg on the other side, made and brought up to date by mirrorGear. Each of the two names the other.
    pub twin: Option<Twin>,
    /// Keys this version doesn't know, kept on write.
    pub extra: Extra,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    pub key: u32,
    pub name: Option<Text>,
    /// How many stored faces of the landed mesh are its own, from 1.
    pub faces: u32,
    /// The key of the piece it rides on. No ring.
    pub on: Option<u32>,
    /// The pose that stays where it is when the moves change. The other one follows.
    pub modeled: Pose,
    /// Each carries the ones after it.
    pub moves: Vec<Move>,
    pub extra: Extra,
}

/// The two poses, in the words the user sees.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pose {
    #[default]
    Landed,
    Flying,
}

/// One hinge or slide. Times are 0 landed to 1 flying, each a start and a later end. Before `go` it has done nothing, so every
/// move is nothing at time 0.
#[derive(Clone, PartialEq, Debug)]
pub struct Move {
    pub how: How,
    pub go: [f64; 2],
    /// There and back: when it goes back, not before `go` ends.
    pub back: Option<[f64; 2]>,
    /// Of a cover that stays open when landed: when it would open if it didn't. Such a move only shuts, in `go`, and has no `back`;
    /// this is what turns it into a move there and back again. It is never played.
    pub opens: Option<[f64; 2]>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    /// A turn about the line through `at` along `axis`, counterclockwise seen from the end `axis` points to. Over 0 to 360 degrees.
    Hinge { at: Vec3, axis: Vec3, angle_deg: f64 },
    Slide { by: Vec3 },
}

/// A part standing for something of the gear while that is taken out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OutPart {
    pub part: PartId,
    pub of: OutAs,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutAs {
    /// A piece, by its key, as landed. Several parts may be one piece: the user cut it.
    Piece(u32),
    /// A state of 1 to 10, whole. Several parts are one state, joined in their order.
    Step(u8),
}

/// The gear on the other side of the plane square to `axis` at `at` feet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Twin {
    pub part: PartId,
    pub axis: Axis,
    pub at: f64,
}

pub type Foldings = IdMap<Folding>;

impl Folding {
    /// A gear of one piece without moves whose stored steps are all the user's: one made elsewhere, or one whose faces changed
    /// so that nothing is known of its pieces. `states`: those it stores. `key`: the piece's, 1, or a changed record's `next_key`.
    pub fn of_one_piece(key: u32, faces: u32, states: &[u8]) -> Folding {
        let mut yours: Vec<u8> = states.iter().copied().filter(|s| (1..=FLYING).contains(s)).collect();
        yours.sort_unstable();
        yours.dedup();
        let piece = Piece { key, name: None, faces, on: None, modeled: Pose::Landed, moves: vec![], extra: None };
        Folding { pieces: vec![piece], next_key: key + 1, between: yours.iter().copied().filter(|s| *s < FLYING).collect(), yours, out: vec![], twin: None, extra: None }
    }

    /// Whether Drydock makes state `s` from the landed mesh. The landed state it never makes.
    pub fn makes(&self, s: u8) -> bool {
        (s == FLYING || self.between.contains(&s)) && !self.yours.contains(&s)
    }

    /// Whether anything is taken out: the gear isn't drawn then where its pieces are, and Finalize refuses.
    pub fn is_out(&self) -> bool {
        !self.out.is_empty()
    }
}

// ------------------------------------------------------------------ in the companion

/// The record of gear `id`.
pub fn folding_of(c: &Companion, id: PartId) -> Option<&Folding> {
    c.folding.as_ref()?.get(&id)
}

/// The gear that part `id` was taken out of, and as what.
pub fn out_of(c: &Companion, id: PartId) -> Option<(PartId, OutAs)> {
    c.folding.iter().flat_map(|all| all.iter()).find_map(|(gear, f)| f.out.iter().find(|o| o.part == id).map(|o| (*gear, o.of)))
}

fn with(c: &Arc<Companion>, all: Foldings) -> Arc<Companion> {
    let next = (!all.is_empty()).then_some(all);
    if next.as_ref() == c.folding.as_deref() { c.clone() } else { Arc::new(Companion { folding: next.map(Arc::new), ..(**c).clone() }) }
}

fn all_of(c: &Companion) -> Foldings {
    c.folding.as_deref().cloned().unwrap_or_default()
}

/// `c` with gear `id`'s record set, or taken away with None. The very same companion when that changes nothing.
pub fn with_folding(c: &Arc<Companion>, id: PartId, f: Option<Folding>) -> Result<Arc<Companion>, SohError> {
    let mut all = all_of(c);
    match f {
        None => drop(all.remove(&id)),
        Some(f) => {
            if c.unused.as_ref().and_then(|u| u.folding_value.as_ref()).is_some_and(is_newer) {
                // A draft for the owner's text pass.
                return Err(SohError::new("A newer Drydock saved how this ship's landing gear folds, so this one can't change it. Update Drydock first. Nothing was changed."));
            }
            if let Some(why) = folding_problem(&f) {
                return Err(SohError::new(format!("how landing gear {id} folds can't be stored: {why}")));
            }
            all.insert(id, f);
        }
    }
    Ok(with(c, all))
}

/// The records of the gear among `ids`, each moved whole by `m` with its part. A twin's plane goes along when both are moved, and
/// the tie ends where the plane would be at a slant; with one of the two moved it stays, as it is the ship's.
pub fn follow_folding(c: &Arc<Companion>, ids: &[PartId], m: &Mat4) -> Arc<Companion> {
    let Some(all) = c.folding.as_ref().filter(|all| ids.iter().any(|id| all.contains_key(id))) else { return c.clone() };
    let moved: HashSet<PartId> = ids.iter().copied().collect();
    let mut next = (**all).clone();
    for (_, f) in next.iter_mut().filter(|(id, _)| moved.contains(id)) {
        *f = moved_by(f, m);
        if let Some(t) = f.twin.filter(|t| moved.contains(&t.part)) {
            f.twin = follow_plane(&LiveSymmetry { axis: t.axis, at: t.at, keep_positive: true }, m).map(|s| Twin { part: t.part, axis: s.axis, at: s.at });
        }
    }
    with(c, next)
}

/// A record whose gear was moved whole by `m`: its moves, and neither its twin nor what is out.
pub fn moved_by(f: &Folding, m: &Mat4) -> Folding {
    let mut next = f.clone();
    next.pieces.iter_mut().flat_map(|p| &mut p.moves).for_each(|x| x.how = moved_how(&x.how, m));
    next
}

/// A hinge or a slide as `m` leaves it. A mirror reverses the sense of a turn, so the axis is negated and the angle stays over 0.
/// A slide is exact under any `m`. A hinge is where `m` scales evenly; else its line follows and its angle stays, and the steps are
/// no longer the old ones moved.
pub fn moved_how(how: &How, m: &Mat4) -> How {
    match how {
        How::Hinge { at, axis, angle_deg } => {
            let along = apply_vector(m, axis);
            let axis = if determinant3(m) < 0.0 { along.map(|x| 0.0 - x) } else { along };
            How::Hinge { at: apply_point(m, at), axis, angle_deg: *angle_deg }
        }
        How::Slide { by } => {
            let (to, from) = (apply_point(m, by), apply_point(m, &[0.0; 3]));
            How::Slide { by: std::array::from_fn(|i| to[i] - from[i]) }
        }
    }
}

/// The record of `copy`, a copy of gear `of` moved by `m` (None: where it was). It has no twin and nothing out: the parts that are
/// out are the first one's, and the copy's meshes are whole.
pub fn copy_folding(c: &Arc<Companion>, of: PartId, copy: PartId, m: Option<&Mat4>) -> Arc<Companion> {
    let Some(f) = folding_of(c, of) else { return c.clone() };
    let f = Folding { out: vec![], twin: None, ..m.map_or_else(|| f.clone(), |m| moved_by(f, m)) };
    let mut all = all_of(c);
    all.insert(copy, f);
    with(c, all)
}

/// The companion without what it says of the parts `gone`: a gear's record goes with it, a twin that is gone is no twin, and a part
/// that was out is out no longer. With other pieces still out, Put Back takes a piece none of whose parts is left as deleted; with
/// the last one gone the gear is as it was before Take Out.
pub fn drop_folding(c: &Arc<Companion>, gone: &super::drop::Ids) -> Arc<Companion> {
    let Some(all) = &c.folding else { return c.clone() };
    let names = |f: &Folding| f.out.iter().any(|o| gone.contains(&o.part)) || f.twin.is_some_and(|t| gone.contains(&t.part));
    if !all.iter().any(|(id, f)| gone.contains(id) || names(f)) {
        return c.clone();
    }
    let mut next = (**all).clone();
    next.retain(|id, _| !gone.contains(id));
    for f in next.values_mut() {
        f.out.retain(|o| !gone.contains(&o.part));
        f.twin = f.twin.filter(|t| !gone.contains(&t.part));
    }
    with(c, next)
}

/// What a part that is out was cut or separated into is out as the same piece or step, in its place. `before` is the companion
/// before the edit, in which `from` were still there.
pub fn out_by_new(c: &Arc<Companion>, before: &Companion, from: &[PartId], added: &[PartId]) -> Arc<Companion> {
    let Some((gear, of)) = from.first().and_then(|id| out_of(before, *id)).filter(|_| !added.is_empty()) else { return c.clone() };
    if from.iter().any(|id| out_of(before, *id) != Some((gear, of))) {
        return c.clone();
    }
    let (Some(was), Some(now)) = (folding_of(before, gear), folding_of(c, gear)) else { return c.clone() };
    let mut out: Vec<OutPart> = vec![];
    let last = was.out.iter().rposition(|o| from.contains(&o.part));
    for (i, o) in was.out.iter().enumerate() {
        out.extend(now.out.contains(o).then_some(*o));
        if Some(i) == last {
            out.extend(added.iter().map(|part| OutPart { part: *part, of }));
        }
    }
    let mut all = all_of(c);
    all.insert(gear, Folding { out, ..now.clone() });
    with(c, all)
}

/// The gear with something taken out, which Finalize refuses, ascending.
pub fn gear_out(c: &Companion) -> Vec<PartId> {
    c.folding.iter().flat_map(|all| all.iter()).filter(|(_, f)| f.is_out()).map(|(id, _)| *id).collect()
}

/// Why Finalize is refused while something is out, or None.
pub fn out_refusal(c: &Companion) -> Option<String> {
    // A draft for the owner's text pass.
    match &gear_out(c)[..] {
        [] => None,
        [one] => Some(format!("Landing gear {one} is taken apart: some of it is out as Mesh parts. Put it back, or delete those parts to leave the gear as it was.")),
        all => Some(format!("Landing gear {} are taken apart: some of each is out as Mesh parts. Put them back, or delete those parts to leave the gear as it was.", list_ids(all))),
    }
}

// ------------------------------------------------------------------ what a record must be

/// Why the pieces can't be, or None: their keys, what they ride on and their moves. Whether their runs add up to the mesh is asked
/// where the mesh is (build/pieces_motion.rs `pieces_problem`).
pub fn piece_list_problem(pieces: &[Piece]) -> Option<String> {
    if pieces.is_empty() {
        return Some("it needs at least one piece".to_owned());
    }
    let mut keys = HashSet::new();
    for p in pieces {
        let k = p.key;
        if !keys.insert(k) {
            return Some(format!("two pieces have the key {k}"));
        }
        if p.faces == 0 {
            return Some(format!("piece {k} has no faces"));
        }
        if let Some(why) = p.moves.iter().find_map(move_problem) {
            return Some(format!("piece {k}: {why}"));
        }
    }
    let on = |k: u32| pieces.iter().find(|p| p.key == k).map(|p| p.on);
    for p in pieces {
        let (mut at, mut steps) = (p.on, 0);
        while let Some(k) = at {
            let Some(next) = on(k) else { return Some(format!("piece {} rides on piece {k}, which isn't there", p.key)) };
            steps += 1;
            if steps > pieces.len() {
                return Some(format!("piece {} rides on itself, by way of the pieces it rides on", p.key));
            }
            at = next;
        }
    }
    None
}

/// Why a move can't be, or None.
pub fn move_problem(x: &Move) -> Option<String> {
    let time = |t: &[f64; 2]| t[0] >= 0.0 && t[0] < t[1] && t[1] <= 1.0;
    let way = |v: &Vec3| v.iter().all(|x| x.is_finite()) && *v != [0.0; 3];
    let why = match &x.how {
        How::Hinge { at, .. } if !at.iter().all(|x| x.is_finite()) => "a hinge's at must be three numbers",
        How::Hinge { axis, .. } if !way(axis) => "a hinge's axis must be three numbers, not all 0",
        How::Hinge { angle_deg, .. } if !(*angle_deg > 0.0 && *angle_deg <= 360.0) => "a hinge's angleDeg must be over 0 and at most 360",
        How::Slide { by } if !way(by) => "a slide's by must be three numbers, not all 0",
        _ if !time(&x.go) => "a move's go must be a start and a later end, from 0 to 1",
        _ if x.back.is_some_and(|b| !time(&b) || b[0] < x.go[1]) => "a move's back must be a start and a later end, from the end of go to 1",
        _ if x.opens.is_some_and(|o| !time(&o) || o[1] > x.go[0]) => "a move's opens must be a start and a later end, from 0 to the start of go",
        _ if x.opens.is_some() && x.back.is_some() => "a move that stays open has no back",
        _ => return None,
    };
    Some(why.to_owned())
}

/// Why a record can't be stored, or None.
pub fn folding_problem(f: &Folding) -> Option<String> {
    let rising = |l: &[u8]| l.windows(2).all(|w| w[0] < w[1]);
    if let Some(why) = piece_list_problem(&f.pieces) {
        return Some(why);
    }
    if f.pieces.iter().any(|p| p.key >= f.next_key) {
        return Some("its nextKey must be over the key of every piece".to_owned());
    }
    if !rising(&f.between) || !f.between.iter().all(|s| BETWEEN.contains(s)) {
        return Some("its between must be steps from 1 to 9, ascending".to_owned());
    }
    if !rising(&f.yours) || !f.yours.iter().all(|s| *s == FLYING || f.between.contains(s)) {
        return Some("its yours must be steps of its between, or 10, ascending".to_owned());
    }
    let mut parts = HashSet::new();
    for o in &f.out {
        let there = match o.of {
            OutAs::Piece(k) => f.pieces.iter().any(|p| p.key == k),
            OutAs::Step(s) => s == FLYING || f.between.contains(&s),
        };
        if !there {
            return Some(format!("part {} is out as something the gear doesn't have", o.part));
        }
        if !parts.insert(o.part) {
            return Some(format!("part {} is out twice", o.part));
        }
    }
    f.twin.filter(|t| !t.at.is_finite()).map(|_| "its twin's plane must be at a number".to_owned())
}

// ------------------------------------------------------------------ the text

const AXES: [(&str, Axis); 3] = [("x", Axis::X), ("y", Axis::Y), ("z", Axis::Z)];
const POSES: [(&str, Pose); 2] = [("landed", Pose::Landed), ("flying", Pose::Flying)];
const FOLDING_KEYS: [&str; 6] = ["pieces", "nextKey", "between", "yours", "out", "twin"];
const PIECE_KEYS: [&str; 6] = ["key", "name", "faces", "on", "modeled", "moves"];

/// What a text's `folding` gave.
#[derive(Default)]
pub(super) struct Read {
    pub folding: Option<Arc<Foldings>>,
    /// The records that couldn't be used, by key.
    pub unused: Extra,
    /// Its keys this version doesn't know.
    pub keys: Extra,
    /// All of it, when it couldn't be used whole: of a newer version, or of another shape.
    pub value: Option<Value>,
    pub warnings: Vec<String>,
}

fn version_of(v: &Value) -> Option<f64> {
    is_int(obj(v)?.get("version"), 1.0, f64::from(u32::MAX))
}

/// Whether a newer Drydock wrote it.
fn is_newer(v: &Value) -> bool {
    version_of(v).is_some_and(|n| n > f64::from(FOLDING_VERSION))
}

pub(super) fn read(v: &Value) -> Read {
    let whole = |why: &str| Read { value: Some(v.clone()), warnings: vec![format!("Left out how the landing gear folds: {why}.")], ..Read::default() };
    let Some(m) = obj(v) else { return whole("it isn't an object") };
    if is_newer(v) {
        return whole("a newer Drydock wrote it");
    }
    if version_of(v).is_none() {
        return whole("its version isn't a whole number from 1");
    }
    let Some(parts) = m.get("parts").and_then(obj) else { return whole("its parts aren't an object") };
    let (mut all, mut bad, mut warnings) = (Foldings::new(), Map::new(), vec![]);
    // A part is out of one gear only.
    let mut taken = HashSet::new();
    for (k, v) in parts.iter() {
        let read = id_key(k).ok_or_else(|| "the key must be a part id".to_owned()).and_then(|id| Ok((id, read_folding(v)?)));
        let read = read.and_then(|(id, f)| match f.out.iter().find(|o| taken.contains(&o.part)) {
            Some(o) => Err(format!("part {} is out of another landing gear", o.part)),
            None => Ok((id, f)),
        });
        match read {
            Ok((id, f)) => {
                taken.extend(f.out.iter().map(|o| o.part));
                all.insert(id, f);
            }
            Err(why) => {
                warnings.push(format!("Left out how landing gear \"{k}\" folds: {why}."));
                bad.insert_key(k.clone(), v.clone());
            }
        }
    }
    Read { folding: (!all.is_empty()).then(|| Arc::new(all)), unused: some_map(bad), keys: rest(m, &["version", "parts"]), value: None, warnings }
}

/// The text's `folding`: the records over what a read left. None for neither, so that a ship without folding gear has no key.
pub(super) fn written(all: Option<&Foldings>, unused: &Extra, keys: &Extra, value: Option<&Value>) -> Option<Value> {
    // What a newer Drydock wrote stays as it is: `with_folding` puts nothing beside it.
    if let Some(v) = value.filter(|v| all.is_none() || is_newer(v)) {
        return Some(v.clone());
    }
    let mut parts = unused.as_deref().cloned().unwrap_or_default();
    all.iter().flat_map(|all| all.iter()).for_each(|(id, f)| drop(parts.insert(id.to_string(), write_folding(f))));
    if parts.is_empty() && keys.is_none() {
        return None;
    }
    Some(Out::over(keys).put("version", Value::Num(f64::from(FOLDING_VERSION))).put("parts", Value::Obj(parts)).done())
}

fn whole_from(v: Option<&Value>, min: u32) -> Option<u32> {
    is_int(v, f64::from(min), f64::from(u32::MAX)).map(|x| x as u32)
}

fn states(v: Option<&Value>) -> Option<Vec<u8>> {
    list(v)?.iter().map(|x| is_int(Some(x), 1.0, f64::from(FLYING)).map(|x| x as u8)).collect()
}

/// A field that may be left out: what it is, or why it can't be.
fn may<T>(m: &Map, k: &str, f: impl FnOnce(&Value) -> Option<T>, what: &str) -> Result<Option<T>, String> {
    match m.get(k) {
        None | Some(Value::Undef) => Ok(None),
        Some(v) => f(v).map(Some).ok_or_else(|| format!("{k}, when given, must be {what}")),
    }
}

/// A record as the file and the api have it, or why it isn't one.
pub fn read_folding(v: &Value) -> Result<Folding, String> {
    let m = obj(v).ok_or("it must be an object: { pieces, nextKey, between, yours, out?, twin? }")?;
    let pieces = list(m.get("pieces")).ok_or("its pieces must be a list")?.iter().map(read_piece).collect::<Result<_, _>>()?;
    let f = Folding {
        pieces,
        next_key: whole_from(m.get("nextKey"), 1).ok_or("its nextKey must be a whole number from 1")?,
        between: states(m.get("between")).ok_or("its between must be a list of steps from 1 to 9")?,
        yours: states(m.get("yours")).ok_or("its yours must be a list of states from 1 to 10")?,
        out: may(m, "out", |v| list(Some(v))?.iter().map(read_out).collect(), "a list of { part, piece } or { part, step }")?.unwrap_or_default(),
        twin: may(m, "twin", read_twin, "{ part, axis, at }")?,
        extra: rest(m, &FOLDING_KEYS),
    };
    folding_problem(&f).map_or(Ok(f), Err)
}

fn read_piece(v: &Value) -> Result<Piece, String> {
    let m = obj(v).ok_or("a piece must be an object: { key, name?, faces, on?, modeled?, moves }")?;
    let key = whole_from(m.get("key"), 1).ok_or("a piece's key must be a whole number from 1")?;
    let of = |why: String| format!("piece {key}: {why}");
    Ok(Piece {
        key,
        name: may(m, "name", |v| text(Some(v)), "text").map_err(of)?,
        faces: whole_from(m.get("faces"), 1).ok_or_else(|| of("its faces must be a whole number from 1".to_owned()))?,
        on: may(m, "on", |v| whole_from(Some(v), 1), "the key of a piece").map_err(of)?,
        modeled: may(m, "modeled", |v| one_of(Some(v), &POSES), "'landed' or 'flying'").map_err(of)?.unwrap_or_default(),
        moves: list(m.get("moves")).ok_or_else(|| of("its moves must be a list".to_owned()))?.iter().map(read_move).collect::<Result<_, _>>().map_err(of)?,
        extra: rest(m, &PIECE_KEYS),
    })
}

/// A move as the file and the api have it. One with a key this version doesn't know is refused, as it would play otherwise than it
/// was made.
pub fn read_move(v: &Value) -> Result<Move, String> {
    const FORMS: &str = "a move is { kind: 'hinge', at, axis, angleDeg, go, back?, opens? } or { kind: 'slide', by, go, back?, opens? }";
    let m = obj(v).ok_or(FORMS)?;
    let point = |k: &str| nums::<3>(m.get(k)).ok_or_else(|| format!("a move's {k} must be three numbers"));
    let times = |v: &Value| nums::<2>(Some(v));
    let (how, keys): (How, &[&str]) = match m.get("kind") {
        Some(Value::Str(k)) if k == "hinge" => {
            let angle_deg = super::given::num(m.get("angleDeg")).ok_or("a hinge's angleDeg must be a number")?;
            (How::Hinge { at: point("at")?, axis: point("axis")?, angle_deg }, &["kind", "at", "axis", "angleDeg", "go", "back", "opens"])
        }
        Some(Value::Str(k)) if k == "slide" => (How::Slide { by: point("by")? }, &["kind", "by", "go", "back", "opens"]),
        _ => return Err(FORMS.to_owned()),
    };
    if has_other_keys(m, keys) {
        return Err(FORMS.to_owned());
    }
    let x = Move {
        how,
        go: m.get("go").and_then(times).ok_or("a move's go must be a start and an end")?,
        back: may(m, "back", times, "a start and an end")?,
        opens: may(m, "opens", times, "a start and an end")?,
    };
    move_problem(&x).map_or(Ok(x), Err)
}

fn read_out(v: &Value) -> Option<OutPart> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["part", "piece", "step"]))?;
    let of = match (m.get("piece"), m.get("step")) {
        (k @ Some(_), None) => OutAs::Piece(whole_from(k, 1)?),
        (None, s @ Some(_)) => OutAs::Step(is_int(s, 1.0, f64::from(FLYING))? as u8),
        _ => return None,
    };
    Some(OutPart { part: id(m.get("part"))?, of })
}

fn read_twin(v: &Value) -> Option<Twin> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["part", "axis", "at"]))?;
    Some(Twin { part: id(m.get("part"))?, axis: one_of(m.get("axis"), &AXES)?, at: super::given::num(m.get("at"))? })
}

fn whole(n: u32) -> Value {
    Value::Num(f64::from(n))
}

/// A record as the file and the api have it. What is empty or as it mostly is, is left out.
pub fn write_folding(f: &Folding) -> Value {
    let steps = |l: &[u8]| Value::List(l.iter().map(|s| whole(u32::from(*s))).collect());
    let out = f.out.iter().map(|o| {
        let row = Out::new().put("part", whole(u32::from(o.part.0)));
        match o.of {
            OutAs::Piece(k) => row.put("piece", whole(k)),
            OutAs::Step(s) => row.put("step", whole(u32::from(s))),
        }
        .done()
    });
    let twin = f.twin.map(|t| Out::new().put("part", whole(u32::from(t.part.0))).put("axis", word(t.axis, &AXES)).put("at", Value::Num(t.at)).done());
    Out::over(&f.extra)
        .put("pieces", Value::List(f.pieces.iter().map(write_piece).collect()))
        .put("nextKey", whole(f.next_key))
        .put("between", steps(&f.between))
        .put("yours", steps(&f.yours))
        .maybe("out", f.is_out().then(|| Value::List(out.collect())))
        .maybe("twin", twin)
        .done()
}

fn write_piece(p: &Piece) -> Value {
    Out::over(&p.extra)
        .put("key", whole(p.key))
        .maybe("name", p.name.as_ref().map(text_value))
        .put("faces", whole(p.faces))
        .maybe("on", p.on.map(whole))
        .maybe("modeled", (p.modeled != Pose::Landed).then(|| word(p.modeled, &POSES)))
        .put("moves", Value::List(p.moves.iter().map(write_move).collect()))
        .done()
}

pub fn write_move(x: &Move) -> Value {
    let out = match &x.how {
        How::Hinge { at, axis, angle_deg } => Out::new().put("kind", str_value("hinge")).put("at", num_list(at)).put("axis", num_list(axis)).put("angleDeg", Value::Num(*angle_deg)),
        How::Slide { by } => Out::new().put("kind", str_value("slide")).put("by", num_list(by)),
    };
    let times = |t: [f64; 2]| num_list(&t);
    out.put("go", times(x.go)).maybe("back", x.back.map(times)).maybe("opens", x.opens.map(times)).done()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::text::{read as read_text, write};
    use crate::companion::index::ReadCompanionO;
    use crate::model::mat4::{scaling, translation};

    fn hinge(axis: Vec3, go: [f64; 2]) -> Move {
        Move { how: How::Hinge { at: [2.0, 0.0, 5.0], axis, angle_deg: 90.0 }, go, back: None, opens: None }
    }
    fn leg() -> Folding {
        let piece = |key, on, moves| Piece { key, name: None, faces: 6, on, modeled: Pose::Landed, moves, extra: None };
        let pieces = vec![piece(1, None, vec![hinge([1.0, 0.0, 0.0], [0.3, 0.7])]), piece(2, Some(1), vec![])];
        Folding { pieces, next_key: 3, between: BETWEEN.to_vec(), yours: vec![4], out: vec![], twin: None, extra: None }
    }
    fn gear(l: Vec<(u16, Folding)>) -> Arc<Companion> {
        l.into_iter().fold(Arc::new(Companion::default()), |c, (id, f)| with_folding(&c, PartId(id), Some(f)).unwrap())
    }
    fn gone(l: &[u16]) -> HashSet<PartId> {
        l.iter().map(|id| PartId(*id)).collect()
    }

    #[test]
    fn a_record_is_read_as_it_was_written_and_a_ship_without_one_has_no_key() {
        let mut f = leg();
        f.pieces[1].name = Some("Foot".into());
        f.pieces[1].modeled = Pose::Flying;
        f.pieces[1].moves = vec![Move { how: How::Slide { by: [0.0, 0.0, 1.5] }, go: [0.0, 0.3], back: Some([0.7, 1.0]), opens: None }];
        f.out = vec![OutPart { part: PartId(8), of: OutAs::Piece(1) }, OutPart { part: PartId(9), of: OutAs::Step(10) }];
        f.twin = Some(Twin { part: PartId(12), axis: Axis::X, at: 0.0 });
        let c = gear(vec![(7, f)]);
        let r = read_text(&write(&c, None), &ReadCompanionO::default());
        assert!(r.warnings.is_empty() && r.companion.folding == c.folding);
        assert!(!write(&Companion::default(), None).contains("folding"));
    }

    #[test]
    fn what_a_newer_drydock_wrote_stays_as_it_is_and_nothing_is_put_beside_it() {
        let text = r#"{"drydock": 1, "folding": {"version": 2, "parts": {"7": {"cables": 3}}}}"#;
        let r = read_text(text, &ReadCompanionO::default());
        assert!(r.companion.folding.is_none() && r.warnings.len() == 1 && write(&r.companion, None).contains("\"cables\": 3"));
        assert!(with_folding(&r.companion, PartId(7), Some(leg())).is_err());
    }

    #[test]
    fn a_mirror_turns_the_axis_round_and_a_second_one_gives_the_first_back() {
        let c = gear(vec![(7, leg())]);
        let mirror = scaling(&[-1.0, 1.0, 1.0]);
        let once = follow_folding(&c, &[PartId(7)], &mirror);
        // Across x a turn about x keeps its sense in space: the axis is mirrored and negated, so it is the same.
        assert_eq!(folding_of(&once, PartId(7)).unwrap().pieces[0].moves[0].how, How::Hinge { at: [-2.0, 0.0, 5.0], axis: [1.0, 0.0, 0.0], angle_deg: 90.0 });
        assert!(follow_folding(&once, &[PartId(7)], &mirror).folding == c.folding);
        let y = moved_how(&How::Hinge { at: [2.0, 0.0, 5.0], axis: [0.0, 1.0, 0.0], angle_deg: 90.0 }, &mirror);
        assert_eq!(y, How::Hinge { at: [-2.0, 0.0, 5.0], axis: [0.0, -1.0, 0.0], angle_deg: 90.0 });
    }

    #[test]
    fn a_copy_has_the_moves_and_neither_the_twin_nor_the_parts_that_are_out() {
        let f = Folding { out: vec![OutPart { part: PartId(8), of: OutAs::Piece(1) }], twin: Some(Twin { part: PartId(12), axis: Axis::X, at: 0.0 }), ..leg() };
        let c = copy_folding(&gear(vec![(7, f)]), PartId(7), PartId(20), Some(&translation(&[0.0, 3.0, 0.0])));
        let copy = folding_of(&c, PartId(20)).unwrap();
        assert!(!copy.is_out() && copy.twin.is_none());
        assert_eq!(copy.pieces[0].moves[0].how, How::Hinge { at: [2.0, 3.0, 5.0], axis: [1.0, 0.0, 0.0], angle_deg: 90.0 });
    }

    #[test]
    fn a_part_that_was_out_leaves_the_list_and_what_it_was_cut_into_takes_its_place() {
        let out = |l: &[(u16, u32)]| l.iter().map(|(id, k)| OutPart { part: PartId(*id), of: OutAs::Piece(*k) }).collect::<Vec<_>>();
        let twin = Some(Twin { part: PartId(12), axis: Axis::X, at: 0.0 });
        let c = gear(vec![(7, Folding { out: out(&[(8, 1), (9, 2)]), twin, ..leg() })]);
        let less = drop_folding(&c, &gone(&[8, 12]));
        let f = folding_of(&less, PartId(7)).unwrap();
        assert!(f.out == out(&[(9, 2)]) && f.twin.is_none());
        let cut = out_by_new(&less, &c, &[PartId(8)], &[PartId(30), PartId(31)]);
        assert_eq!(folding_of(&cut, PartId(7)).unwrap().out, out(&[(30, 1), (31, 1), (9, 2)]));
        assert!(drop_folding(&c, &gone(&[7])).folding.is_none());
        assert!(Arc::ptr_eq(&drop_folding(&c, &gone(&[40])), &c));
    }

    #[test]
    fn pieces_that_ride_in_a_ring_are_refused() {
        let mut f = leg();
        f.pieces[0].on = Some(2);
        assert!(folding_problem(&f).unwrap().contains("rides on itself"));
        f.pieces[0].on = Some(5);
        assert!(folding_problem(&f).unwrap().contains("isn't there"));
    }
}
