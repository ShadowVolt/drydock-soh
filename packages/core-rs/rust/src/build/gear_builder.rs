// SPDX-License-Identifier: MIT
//! Landing gear made from parts, and changed later (build/GEAR.md, "The edits"): its pieces and their moves, its states made from the
//! landed mesh, its pieces taken out and put back, and the leg on the other side. The record is in companion/folding.rs, the
//! motion in pieces_motion.rs, and what other edits do to the steps in model/gear_kept.rs.

use crate::build::door_motion::joined;
use crate::build::hinge_line::{hinge_line, longest_edge};
use crate::build::hull::elements::MeshElements;
use crate::build::pieces_motion::{matrices, pieces_problem, posed, stay_open, turned};
use crate::build::with_lines::{with_lines, PartWithLines, PartsWithLines};
use crate::checks::memory::part_memory_usage;
use crate::companion::folding::{folding_of, moved_by, out_of, piece_list_problem, read_move, with_folding, Folding, Move, OutAs, OutPart, Piece, Pose, Twin, BETWEEN, FLYING};
use crate::companion::groups::joined_by_new;
use crate::companion::links::{group_key_of, list_ids};
use crate::companion::part_names::{part_name, set_part_name, trimmed_part_name};
use crate::companion::placed_props::placed_of;
use crate::companion::{Axis, Companion, MeshRef, OwnedPart, Text};
use crate::format::build::make_mesh_part;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, LANDING_GEAR, MESH, ROOM, TURRET};
use crate::format::parts::{part_family, Family, Part, PartBody, PartHeader, PartId, StateId, StateMesh};
use crate::geometry::rasterise::{build_silhouette, part_faces, FUZZ};
use crate::geometry::silhouette::is_inside_silhouette;
use crate::geometry::volume::hull_volume;
use crate::interior::contents::reference_point;
use crate::interior::given::bag;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{field, is_int, quoted, FromValue};
use crate::model::body_common::{body_version, describe_part};
use crate::model::build::{make_landing_gear, MakeLandingGearOpts};
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{add_part, copy_part_as, delete_part, find_part, free_part_id, is_identity, motions_with_reseats, replace_parts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::{FaceRun, MadeFrom};
use crate::model::mat4::{identity, invert_affine, multiply, Mat4};
use crate::model::state_parts::{as_stored, decode_landing_gear, encode_landing_gear, invalid_silhouette, silhouette_has_margin, LandingGearBody, GEAR_EXTENDED};
use crate::model::transform::{point_of, transform_part};
use crate::planned::Makers;
use crate::render::scene::turret_faces;
use crate::vec3::{box_of, Vec3};
use crate::wire::Value;
use std::ops::Range;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("makeGear", |a, _| Ok(Arc::new(MakeGear { ids: a.ids(0)?, spec: a.typed_or_none(1, "makeGear: spec")?.unwrap_or_default() })));
    makers.own("setGearMotion", |a, _| Ok(Arc::new(SetGearMotion { id: a.id(0)?, spec: a.typed(1, "setGearMotion: spec")? })));
    makers.own("takeOutGear", |a, _| Ok(Arc::new(TakeOutGear { id: a.id(0)?, what: a.typed(1, "takeOutGear: what")? })));
    makers.own("putBackGear", |a, _| Ok(Arc::new(PutBackGear { id: a.id(0)?, add: a.typed_or_none::<PutBackSpec>(1, "putBackGear: opts")?.and_then(|o| o.add).unwrap_or_default() })));
    makers.own("setGearStep", |a, _| {
        let state = a.number(1)?;
        let state = is_int(Some(&Value::Num(state)), 1.0, f64::from(FLYING)).ok_or_else(|| SohError::new("setGearStep: state must be a step from 1 to 9, or 10 for flying"))?;
        Ok(Arc::new(SetGearStep { id: a.id(0)?, state: state as u8, how: a.typed(2, "setGearStep: how")? }))
    });
    makers.own("mirrorGear", |a, _| Ok(Arc::new(MirrorGear { id: a.id(0)?, plane: a.typed_or_none(1, "mirrorGear: plane")? })));
}

const MAKE: &str = "can't make landing gear";
const CHANGE: &str = "can't change the landing gear";

// ------------------------------------------------------------------ what a caller gives

bag! {
    /// A piece, for makeGear and setGearMotion. What is left out is as it was, or for new gear: named as its part, riding on
    /// nothing, modeled landed, without moves.
    pub struct GearPieceSpec {
        needs {
            /// In makeGear the id of the picked part; after that the piece's key.
            piece: u32 = "piece",
        }
        may {
            name: Option<Text> = "name",
            /// What it rides on, named as `piece` names it; null for nothing.
            on: Option<u32> = "on",
            /// The pose its faces are in now, and which stays as it is when the moves change.
            modeled: Pose = "modeled",
            /// All its moves, in order; axes and places in the ship with the gear landed.
            moves: Vec<Move> = "moves",
            /// A cover (a piece with a move there and back) stays open when landed, or shuts again.
            stays_open: bool = "staysOpen",
        }
    }
}

bag! {
    /// How gear folds. Pieces it doesn't name stay as they are.
    pub struct GearSpec {
        may {
            pieces: Vec<GearPieceSpec> = "pieces",
            /// The steps stored between landed and flying, of 1 to 9; all nine for new gear.
            between: Vec<u8> = "between",
            /// setGearMotion only: the keys of pieces that leave the gear, each to be a Mesh part again, as landed.
            leave: Vec<u32> = "leave",
        }
    }
}

impl Default for GearSpec {
    fn default() -> GearSpec {
        GearSpec { pieces: None, between: None, leave: None }
    }
}

bag! {
    /// What putBackGear takes beside the gear.
    pub struct PutBackSpec {
        may {
            /// Mesh and Hull parts that weren't taken out: each becomes a new piece, after the others.
            add: Vec<PartId> = "add",
        }
    }
}

bag! {
    /// The plane square to `axis` at `at` feet.
    pub struct GearPlane { needs { axis: Axis = "axis", at: f64 = "at" } }
}

impl FromValue for Axis {
    fn from_value(v: &Value, place: &str) -> Result<Axis, SohError> {
        match v {
            Value::Str(s) if s == "x" => Ok(Axis::X),
            Value::Str(s) if s == "y" => Ok(Axis::Y),
            Value::Str(s) if s == "z" => Ok(Axis::Z),
            _ => Err(crate::api::plain::must_be(place, "'x', 'y' or 'z'")),
        }
    }
}

impl FromValue for Pose {
    fn from_value(v: &Value, place: &str) -> Result<Pose, SohError> {
        match v {
            Value::Str(s) if s == "landed" => Ok(Pose::Landed),
            Value::Str(s) if s == "flying" => Ok(Pose::Flying),
            _ => Err(crate::api::plain::must_be(place, "'landed' or 'flying'")),
        }
    }
}

impl FromValue for Move {
    fn from_value(v: &Value, place: &str) -> Result<Move, SohError> {
        read_move(v).map_err(|why| SohError::new(format!("{place}: {why}")))
    }
}

/// What takeOutGear takes out: 'pieces', or `{ step }`, 10 being the flying pose.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TakeOut {
    Pieces,
    Step(u8),
}

impl FromValue for TakeOut {
    fn from_value(v: &Value, place: &str) -> Result<TakeOut, SohError> {
        let step = |m| is_int(field(m, "step"), 1.0, f64::from(FLYING));
        match v {
            Value::Str(s) if s == "pieces" => Ok(TakeOut::Pieces),
            Value::Obj(m) if m.len() == 1 && step(m).is_some() => Ok(TakeOut::Step(step(m).unwrap_or(1.0) as u8)),
            _ => Err(SohError::new(format!("{place} must be 'pieces' or {{ step }}, a step from 1 to 9 or 10 for flying, not {}", quoted(Some(v))))),
        }
    }
}

/// What setGearStep makes of a state: Drydock's again, or stored without faces, so that the game shows the one before it (as the
/// flying pose: nothing).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepHow {
    Made,
    Empty,
}

impl FromValue for StepHow {
    fn from_value(v: &Value, place: &str) -> Result<StepHow, SohError> {
        match v {
            Value::Str(s) if s == "made" => Ok(StepHow::Made),
            Value::Str(s) if s == "empty" => Ok(StepHow::Empty),
            _ => Err(crate::api::plain::must_be(place, "'made' or 'empty'")),
        }
    }
}

// ------------------------------------------------------------------ the edits

/// Mesh and Hull parts into one landing gear, a piece each in the order picked, with the panel lines and decals that belong to them
/// as faces of the same piece. The parts go. Linked copies are unlinked and live symmetry goes, with a note.
#[derive(Clone)]
pub struct MakeGear {
    pub ids: Vec<PartId>,
    pub spec: GearSpec,
}

/// How a gear folds, changed: Drydock's states are made again, the user's stay. Gear without a record gets one, of one piece.
#[derive(Clone)]
pub struct SetGearMotion {
    pub id: PartId,
    pub spec: GearSpec,
}

/// The pieces as landed, or one state, as Mesh parts beside the gear, which stays as it is and is out until they are back.
#[derive(Clone)]
pub struct TakeOutGear {
    pub id: PartId,
    pub what: TakeOut,
}

/// What is out goes back in and its parts go: pieces are the new landed mesh, each run counted again, and Drydock's states are made
/// from it; a step is the user's from then on. Parts `add` go in with the pieces, each a new one after the others, landed, riding on
/// nothing and without moves; with nothing out they alone do.
#[derive(Clone)]
pub struct PutBackGear {
    pub id: PartId,
    pub add: Vec<PartId>,
}

#[derive(Clone)]
pub struct SetGearStep {
    pub id: PartId,
    pub state: u8,
    pub how: StepHow,
}

/// The gear on the other side of `plane` (None: its twin's plane, else x = 0): made new, or, when it has a twin, brought up to date
/// under the twin's own id, group, settings and ties.
#[derive(Clone)]
pub struct MirrorGear {
    pub id: PartId,
    pub plane: Option<GearPlane>,
}

/// Mesh and Hull parts that can be made into pieces: refused with a name for each reason they can't.
pub(crate) fn check_picked(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId], what: &str) -> Result<(), SohError> {
    // Drafts for the owner's text pass.
    let no = |why: String| Err(SohError::new(format!("{what}: {why}")));
    if ids.is_empty() {
        return no("select at least one Mesh or Hull part".to_owned());
    }
    for (i, id) in ids.iter().enumerate() {
        let p = find_part(d, *id)?;
        if ids[..i].contains(id) {
            return no(format!("part {id} is named twice"));
        }
        if !matches!(p.ty, MESH | HULL) {
            return no(format!("{} can't be a piece: only Mesh and Hull parts can", describe_part(p)));
        }
        if part_faces(p).is_none_or(|m| m.faces() == 0) {
            return no(format!("part {id} has no faces"));
        }
        if let Some((gear, _)) = out_of(c, *id) {
            return no(format!("part {id} is taken out of landing gear {gear}. Put it back there first."));
        }
        if placed_of(c, *id).is_some() {
            return no(format!("part {id} belongs to a placed prop"));
        }
        let own = |l: &[OwnedPart]| l.iter().any(|o| o.part == Some(*id));
        if c.rooms.as_ref().is_some_and(|e| e.rooms.values().any(|r| own(&r.parts)) || e.links.values().any(|l| own(&l.parts))) {
            return no(format!("part {id} is one that Drydock keeps for a room, and would be made again"));
        }
    }
    Ok(())
}

/// Those that are linked copies or kept symmetric.
pub(crate) fn unlinked(c: &Companion, ids: &[PartId]) -> Vec<PartId> {
    let linked = |id: &PartId| group_key_of(&c.links, *id).is_some() || c.symmetry.contains_key(id);
    ids.iter().copied().filter(linked).collect()
}

/// `whole`: what they are part of now.
pub(crate) fn unlinked_note(c: &Companion, ids: &[PartId], whole: &str) -> Option<String> {
    // A draft for the owner's text pass.
    match &unlinked(c, ids)[..] {
        [] => None,
        [one] => Some(format!("Part {one} was a linked copy or kept symmetric. That ended, as it is part of {whole} now.")),
        all => Some(format!("Parts {} were linked copies or kept symmetric. That ended, as they are part of {whole} now.", list_ids(all))),
    }
}

/// New pieces of picked parts, keyed from `key` on, and all their faces.
fn pieces_of(c: &Arc<Companion>, g: &[PartWithLines], key: u32) -> Vec<Piece> {
    let one = |(k, p): (u32, &PartWithLines)| Piece { key: k, name: part_name(c, p.part), faces: p.mesh.faces(), on: None, modeled: Pose::Landed, moves: vec![], extra: None };
    (key..).zip(g).map(one).collect()
}

/// Pieces as a spec changes them, and the matrix that turns each one's landed faces for it, once. `key`: the piece a number of the spec
/// names. `fresh`: these are new pieces, whose faces are still in the pose they were modeled in.
fn respec(old: &[Piece], spec: &GearSpec, key: &dyn Fn(u32) -> Option<u32>, fresh: bool, what: &str) -> Result<(Vec<Piece>, Vec<Mat4>), SohError> {
    let no = |why: String| SohError::new(format!("{what}: {why}"));
    let opens = |p: &Piece| p.moves.iter().any(|x| x.opens.is_some());
    let mut next = old.to_vec();
    let (mut open, mut shut, mut named) = (vec![], vec![], vec![]);
    for s in spec.pieces.iter().flatten() {
        let find = |n: u32| key(n).filter(|k| old.iter().any(|p| p.key == *k)).ok_or_else(|| no(format!("there is no piece {n}")));
        let k = find(s.piece)?;
        if named.contains(&k) {
            return Err(no(format!("piece {} is named twice", s.piece)));
        }
        named.push(k);
        let on = s.on.map(|on| on.map(find).transpose()).transpose()?;
        let Some(p) = next.iter_mut().find(|p| p.key == k) else { continue };
        // Left out, a cover that stayed open does so with its new moves too.
        match s.stays_open.or_else(|| opens(p).then_some(true)) {
            Some(true) => open.push(k),
            Some(false) => shut.push(k),
            None => {}
        }
        if let Some(name) = &s.name {
            p.name = trimmed_part_name(name.as_ref())?;
        }
        p.on = on.unwrap_or(p.on);
        p.modeled = s.modeled.unwrap_or(p.modeled);
        if let Some(moves) = &s.moves {
            p.moves = moves.clone();
        }
    }
    if let Some(why) = piece_list_problem(&next) {
        return Err(no(why));
    }
    // The pose that stays: for flying what the moves make at the end, for landed the one with every cover shut, as that is how covers
    // that stay open were modeled.
    let all = |l: &[Piece]| l.iter().map(|p| p.key).collect::<Vec<_>>();
    let shut_pose = |l: &[Piece]| stay_open(l, &all(l), false).map(|r| r.1);
    let (fly_old, fly) = (matrices(old, 1.0)?, matrices(&next, 1.0)?);
    let (land_old, land) = (shut_pose(old)?, shut_pose(&next)?);
    let mut by = vec![identity(); next.len()];
    for (i, p) in next.iter().enumerate() {
        let (was, is) = match (p.modeled, fresh) {
            (Pose::Flying, true) => (identity(), fly[i]),
            (Pose::Flying, false) => (fly_old[i], fly[i]),
            (Pose::Landed, true) => continue,
            (Pose::Landed, false) => (land_old[i], land[i]),
        };
        if was != is {
            by[i] = multiply(&invert_affine(&is)?, &was);
        }
    }
    for (keys, way) in [(open, true), (shut, false)] {
        let (pieces, turn) = stay_open(&next, &keys, way)?;
        next = pieces;
        by.iter_mut().zip(&turn).filter(|(_, t)| !is_identity(t)).for_each(|(m, t)| *m = multiply(t, m));
    }
    Ok((next, by))
}

/// The steps a spec asks for, ascending.
fn steps_of(spec: &GearSpec, what: &str) -> Result<Option<Vec<u8>>, SohError> {
    let Some(l) = &spec.between else { return Ok(None) };
    let mut l = l.clone();
    l.sort_unstable();
    l.dedup();
    if !l.iter().all(|s| BETWEEN.contains(s)) {
        return Err(SohError::new(format!("{what}: the steps between landed and flying are from 1 to 9")));
    }
    Ok(Some(l))
}

/// A Mesh part of these faces, in the gear's group.
pub(crate) fn mesh_part(d: &Arc<Design>, gear: &Part, mesh: Arc<Mesh>) -> Result<(Arc<Design>, PartId), SohError> {
    let id = free_part_id(d);
    let header = PartHeader { arch_id: 0, steam_id: 0, arch_name: None, ..gear.header.clone() };
    Ok((add_part(d, &Arc::new(make_mesh_part(id, mesh, &header)))?.0, id))
}

/// Some of a mesh's faces, by runs.
fn runs(m: &Arc<Mesh>, l: &[Range<u32>]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(l.iter().flat_map(Clone::clone).map(|f| m.tris(f).len()).sum(), l.iter().map(|r| r.len()).sum());
    for r in l {
        b.copy_faces(m, r.clone());
    }
    b.finish(None)
}

/// Each piece's run of faces.
pub(crate) fn runs_of(pieces: &[Piece]) -> Vec<Range<u32>> {
    let mut first = 0;
    pieces
        .iter()
        .map(|p| {
            first += p.faces;
            first - p.faces..first
        })
        .collect()
}

/// The parts `new`, made of gear `id`, with their names, and in the group it is in.
pub(crate) fn named_in_group(c: &Arc<Companion>, before: &Companion, d: &Arc<Design>, id: PartId, new: &[(PartId, Text)]) -> Result<Arc<Companion>, SohError> {
    let mut c = c.clone();
    for (part, name) in new {
        c = set_part_name(&c, d, *part, Some(name))?;
    }
    Ok(joined_by_new(&c, before, &[id], &new.iter().map(|x| x.0).collect::<Vec<_>>()))
}

/// The mesh of a gear's state, and of a part with one mesh, as marks name it.
pub(crate) fn state_ref(part: PartId, state: u8) -> MeshRef {
    MeshRef { part, state: Some(StateId(state)) }
}

pub(crate) fn own_ref(part: PartId) -> MeshRef {
    MeshRef { part, state: None }
}

/// What an edit of gear `id` says it did.
pub(crate) fn told(before: &Arc<Design>, after: &Arc<Design>, id: PartId, added: Vec<PartId>) -> ChangeEvent {
    let same = before.parts.held(id).zip(after.parts.held(id)).is_some_and(|(a, b)| a.rev == b.rev);
    ChangeEvent::parts(added, vec![], if same { vec![] } else { vec![id] })
}

impl Op for MakeGear {
    fn label(&self) -> String {
        "Make Landing Gear".to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        check_picked(d, c, &self.ids, MAKE)?;
        if self.spec.leave.is_some() {
            return Err(SohError::new(format!("{MAKE}: leave is for gear that is there; leave the part out of ids instead")));
        }
        let picked = with_lines(d, c, &self.ids)?;
        let key = |id: u32| self.ids.iter().position(|x| u32::from(x.0) == id).map(|i| i as u32 + 1);
        let (pieces, by) = respec(&pieces_of(c, &picked.parts, 1), &self.spec, &key, true, MAKE)?;
        let landed = joined(&picked.parts.iter().map(|p| p.mesh.clone()).collect::<Vec<_>>());
        let landed = turned(&landed, &pieces, &by)?;
        let f = Folding { next_key: pieces.len() as u32 + 1, pieces, between: steps_of(&self.spec, MAKE)?.unwrap_or(BETWEEN.to_vec()), yours: vec![], out: vec![], twin: None, extra: None };

        let id = free_part_id(d);
        let bare = make_landing_gear(id, &landed, &MakeLandingGearOpts::default())?;
        let group = find_part(d, self.ids[0])?.header.group.clone();
        let bare = bare.with_header(PartHeader { group, ..bare.header.clone() });
        let gear = with_meshes(&bare, meshes_by(&bare, &landed, &f, None)?)?.unwrap_or_else(|| Arc::new(bare));
        let (without, gone) = picked.taken_out(d)?;
        let (design, added) = add_part(&without, &gear)?;
        let told = merge_changes(&gone, &added).with_notes(unlinked_note(c, &self.ids, "the landing gear"));
        let from: Vec<MadeFrom> = picked.made_of().map(|(i, of)| MadeFrom { new: id, of, m: by[i] }).collect();
        let motions = motions_with_reseats(d, &design, vec![]);
        Ok(Made::new(design, told).moving(motions).made_from(from).recording(move |c, _| {
            // In the group the picked parts were in, whatever lay on them.
            Ok(joined_by_new(&with_folding(&c, id, Some(f))?, before.companion(), &self.ids, &[id]))
        }))
    }
}

impl Op for SetGearMotion {
    fn label(&self) -> String {
        "Edit Gear Motion".to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, id) = (before.design(), before.companion(), self.id);
        let Held { part, landed, folding } = whole(d, c, id)?;
        let (pieces, by) = respec(&folding.pieces, &self.spec, &Some, false, CHANGE)?;
        let new_landed = turned(&landed, &pieces, &by)?;

        // Pieces that leave, as they were.
        let leave: Vec<u32> = self.spec.leave.clone().unwrap_or_default();
        let no = |why: String| Err(SohError::new(format!("{CHANGE}: {why}")));
        if let Some(k) = leave.iter().find(|k| pieces.iter().all(|p| p.key != **k)) {
            return no(format!("there is no piece {k}"));
        }
        if let Some(p) = pieces.iter().find(|p| !leave.contains(&p.key) && p.on.is_some_and(|k| leave.contains(&k))) {
            return no(format!("piece {} rides on piece {}, which can't leave before it rides on something else", p.key, p.on.unwrap_or(0)));
        }
        if pieces.iter().all(|p| leave.contains(&p.key)) {
            return no("its last piece can't leave. Take the pieces out and delete the gear instead.".to_owned());
        }
        let (mut design, mut new) = (d.clone(), vec![]);
        let mut stay = vec![];
        // What is marked on a face goes with it, to where the piece is turned or out of the gear.
        let (mut faces, mut at) = (vec![], 0);
        for (p, run) in pieces.iter().zip(runs_of(&pieces)) {
            let of = FaceRun { from: state_ref(id, 0), first: run.start, to: state_ref(id, 0), at, faces: p.faces };
            if leave.contains(&p.key) {
                let (next, part_id) = mesh_part(&design, &part, runs(&landed, &[run]))?;
                design = next;
                new.push((part_id, out_name(&folding, OutAs::Piece(p.key))));
                faces.push(FaceRun { to: own_ref(part_id), at: 0, ..of });
            } else {
                faces.push(of);
                at += p.faces;
                stay.push(run);
            }
        }
        let new_landed = if new.is_empty() { new_landed } else { runs(&new_landed, &stay) };
        let pieces = pieces.into_iter().filter(|p| !leave.contains(&p.key)).collect();

        let between = steps_of(&self.spec, CHANGE)?.unwrap_or_else(|| folding.between.clone());
        let (yours, lost): (Vec<u8>, Vec<u8>) = folding.yours.iter().partition(|s| **s == FLYING || between.contains(s));
        let f = Folding { pieces, between, yours, ..folding };
        design = put(&design, &part, meshes_by(&part, &new_landed, &f, None)?)?;
        // A draft for the owner's text pass. One without faces is no loss.
        let lost: Vec<String> = lost.iter().filter(|s| mesh_of(&part, **s).is_some_and(|m| m.faces() > 0)).map(u8::to_string).collect();
        let note = (!lost.is_empty()).then(|| format!("Step {} was modeled by hand and is gone with the steps that were taken away.", lost.join(", ")));
        let told = told(d, &design, id, new.iter().map(|x| x.0).collect()).with_notes(note);
        let motions = motions_with_reseats(d, &design, vec![]);
        Ok(Made::new(design, told).moving(motions).taking_faces(faces).recording(move |c, d| named_in_group(&with_folding(&c, id, Some(f))?, before.companion(), d, id, &new)))
    }
}

impl Op for TakeOutGear {
    fn label(&self) -> String {
        if self.what == TakeOut::Pieces { "Take Out Pieces" } else { "Take Out Step" }.to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, id) = (before.design(), before.companion(), self.id);
        let Held { part, landed, folding } = whole(d, c, id)?;
        // A state as Drydock made it comes out in its pieces, one the user modeled whole.
        let by_piece = |m: &Arc<Mesh>| runs_of(&folding.pieces).into_iter().map(|r| runs(m, &[r])).collect::<Vec<_>>();
        let list: Vec<(OutAs, Arc<Mesh>)> = match self.what {
            TakeOut::Pieces => folding.pieces.iter().map(|p| OutAs::Piece(p.key)).zip(by_piece(&landed)).collect(),
            TakeOut::Step(s) => {
                let Some(m) = mesh_of(&part, s).filter(|m| m.faces() > 0) else {
                    // A draft for the owner's text pass.
                    return Err(SohError::new(format!("{CHANGE}: landing gear {id} has no faces in {}. Let Drydock make it first.", state_words(s))));
                };
                let meshes = if folding.makes(s) { by_piece(m) } else { vec![m.clone()] };
                meshes.into_iter().map(|m| (OutAs::Step(s), m)).collect()
            }
        };
        let state = if let TakeOut::Step(s) = self.what { s } else { 0 };
        let (mut design, mut out, mut names) = (d.clone(), vec![], vec![]);
        let (mut faces, mut first) = (vec![], 0);
        for (of, mesh) in list {
            let n = mesh.faces();
            let (next, part_id) = mesh_part(&design, &part, mesh)?;
            design = next;
            // What is marked on its faces it takes along. The gear keeps its own, or they would be gone if the parts are deleted.
            faces.push(FaceRun { from: state_ref(id, state), first, to: own_ref(part_id), at: 0, faces: n });
            first += n;
            out.push(OutPart { part: part_id, of });
            names.push((part_id, out_name(&folding, of)));
        }
        let new: Vec<PartId> = names.iter().map(|x| x.0).collect();
        let f = Folding { out, ..folding };
        Ok(Made::new(design, ChangeEvent::parts(new, vec![], vec![])).taking_faces(faces).recording(move |c, d| named_in_group(&with_folding(&c, id, Some(f))?, before.companion(), d, id, &names)))
    }
}

/// A state as a sentence names it.
fn state_words(s: u8) -> String {
    if s == FLYING { "its flying pose".to_owned() } else { format!("step {s}") }
}

impl Op for PutBackGear {
    fn label(&self) -> String {
        if self.add.is_empty() { "Restore Gear Pieces" } else { "Add Pieces" }.to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        // Drafts for the owner's text pass.
        let no = |why: String| Err(SohError::new(format!("{CHANGE}: {why}")));
        let (d, c, id) = (before.design(), before.companion(), self.id);
        let Held { part, landed, mut folding } = held(d, c, id, CHANGE)?;
        if folding.out.is_empty() && self.add.is_empty() {
            return no(format!("nothing of landing gear {id} is taken out"));
        }
        let step = folding.out.iter().find_map(|o| if let OutAs::Step(s) = o.of { Some(s) } else { None });
        if step.is_some() && !self.add.is_empty() {
            return no("a step is taken out. Put it back first, then add the pieces.".to_owned());
        }
        if !self.add.is_empty() {
            check_picked(d, c, &self.add, CHANGE)?;
        }
        // What is out, in its order, each with how many faces are its own. A part without a face left has nothing to put back.
        let mut back: Vec<(OutAs, PartId, Arc<Mesh>, u32)> = vec![];
        for o in &folding.out {
            let p = find_part(d, o.part)?;
            let Some(m) = part_faces(p).filter(|_| matches!(p.ty, MESH | HULL)) else { return no(format!("{} can't go back in: only Mesh and Hull parts can", describe_part(p))) };
            back.push((o.of, o.part, m.clone(), m.faces()));
        }
        // Lines and decals on a piece that is out are that piece's, as those on a part picked to join it are: one look for both, so that
        // one over both is divided between them.
        let is_back = |b: &&mut (OutAs, PartId, Arc<Mesh>, u32)| matches!(b.0, OutAs::Piece(_)) && b.3 > 0;
        let out: Vec<PartId> = back.iter_mut().filter(is_back).map(|b| b.1).collect();
        let ids: Vec<PartId> = out.iter().chain(&self.add).copied().collect();
        let taken = if ids.is_empty() { None } else { Some(with_lines(d, c, &ids)?) };
        if let Some(t) = &taken {
            for (b, g) in back.iter_mut().filter(is_back).zip(&t.parts) {
                b.2 = g.mesh.clone();
            }
        }
        let of = |of: OutAs| back.iter().filter(|b| b.0 == of && b.3 > 0).map(|b| (b.1, b.2.clone(), b.3)).collect::<Vec<_>>();
        // The marks on their faces come back in place of the gear's own there: one the user took off a piece stays off.
        let mut faces: Vec<FaceRun> = vec![];
        let mut at = 0;
        let mut take = |state: u8, l: Vec<(PartId, Arc<Mesh>, u32)>| {
            for (part, m, own) in &l {
                faces.push(FaceRun { from: own_ref(*part), first: 0, to: state_ref(id, state), at, faces: *own });
                at += m.faces();
            }
            joined(&l.into_iter().map(|x| x.1).collect::<Vec<_>>())
        };

        let meshes = if let Some(s) = step {
            let l = of(OutAs::Step(s));
            if l.is_empty() {
                return no("the parts of the step have no faces left".to_owned());
            }
            if !folding.yours.contains(&s) {
                folding.yours.push(s);
                folding.yours.sort_unstable();
            }
            folding.out.clear();
            meshes_by(&part, &landed, &folding, Some((s, as_stored(&take(s, l)))))?
        } else {
            let mut l = vec![];
            if folding.is_out() {
                let was = folding.pieces.clone();
                folding.pieces.clear();
                for p in &was {
                    let own = of(OutAs::Piece(p.key));
                    if !own.is_empty() {
                        let m = take(0, own);
                        folding.pieces.push(Piece { faces: m.faces(), ..p.clone() });
                        l.push(m);
                    }
                }
                // What rode on a piece that was deleted rides on what that one rode on.
                let there: Vec<u32> = folding.pieces.iter().map(|p| p.key).collect();
                for p in &mut folding.pieces {
                    while let Some(k) = p.on.filter(|k| !there.contains(k)) {
                        p.on = was.iter().find(|x| x.key == k).and_then(|x| x.on);
                    }
                }
                folding.out.clear();
            } else {
                l.push(landed);
            }
            if let Some(g) = &taken {
                let more = &g.parts[out.len()..];
                folding.pieces.extend(pieces_of(c, more, folding.next_key));
                folding.next_key += more.len() as u32;
                l.extend(more.iter().map(|p| p.mesh.clone()));
            }
            if l.is_empty() {
                return no("the pieces have no faces left".to_owned());
            }
            let meshes = meshes_by(&part, &joined(&l), &folding, None)?;
            return self.done(before, &part, meshes, folding, &back, faces, taken);
        };
        self.done(before, &part, meshes, folding, &back, faces, None)
    }
}

impl PutBackGear {
    fn done<'a>(&'a self, before: &'a State, part: &Part, meshes: Vec<StateMesh>, f: Folding, back: &[(OutAs, PartId, Arc<Mesh>, u32)], faces: Vec<FaceRun>, taken: Option<PartsWithLines>) -> Result<Made<'a>, SohError> {
        let (d, id) = (before.design(), self.id);
        let mut design = put(d, part, meshes)?;
        let mut change = told(d, &design, id, vec![]);
        let mut from: Vec<MadeFrom> = back.iter().map(|b| MadeFrom { new: id, of: b.1, m: identity() }).collect();
        // `taken` deletes its own; the rest of what was out goes here.
        let in_taken = |id: PartId| taken.as_ref().is_some_and(|g| g.parts.iter().any(|p| p.part == id));
        for b in back.iter().filter(|b| !in_taken(b.1)) {
            let (next, gone) = delete_part(&design, b.1)?;
            (design, change) = (next, merge_changes(&change, &gone));
        }
        if let Some(g) = &taken {
            let (next, gone) = g.taken_out(&design)?;
            (design, change) = (next, merge_changes(&change, &gone));
            from.extend(g.made_of().filter(|(_, of)| !back.iter().any(|b| b.1 == *of)).map(|(_, of)| MadeFrom { new: id, of, m: identity() }));
        }
        let change = change.with_notes(unlinked_note(before.companion(), &self.add, "the landing gear"));
        let motions = motions_with_reseats(d, &design, vec![]);
        Ok(Made::new(design, change).moving(motions).made_from(from).taking_faces(faces).recording(move |c, _| with_folding(&c, id, Some(f))))
    }
}

impl Op for SetGearStep {
    fn label(&self) -> String {
        if self.how == StepHow::Made { "Let Drydock Make Step" } else { "Empty Step" }.to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, id, s) = (before.design(), self.id, self.state);
        let Held { part, landed, folding: mut f } = whole(d, before.companion(), id)?;
        f.yours.retain(|x| *x != s);
        // One that isn't stored is, from here on.
        if s < FLYING && !f.between.contains(&s) {
            f.between.push(s);
            f.between.sort_unstable();
        }
        let empty = self.how == StepHow::Empty;
        if empty {
            f.yours.push(s);
            f.yours.sort_unstable();
        }
        let design = put(d, &part, meshes_by(&part, &landed, &f, empty.then(|| (s, no_faces())))?)?;
        let told = told(d, &design, id, vec![]);
        let motions = motions_with_reseats(d, &design, vec![]);
        Ok(Made::new(design, told).moving(motions).recording(move |c, _| with_folding(&c, id, Some(f))))
    }
}

impl Op for MirrorGear {
    fn label(&self) -> String {
        "Mirror Gear".to_owned()
    }
    fn copies(&self) -> Option<PartId> {
        Some(self.id)
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, id) = (before.design(), before.companion(), self.id);
        let Held { part, folding, .. } = whole(d, c, id)?;
        let was = folding.twin.filter(|t| d.parts.held(t.part).is_some_and(|p| p.ty == LANDING_GEAR));
        let (axis, at) = self.plane.as_ref().map(|p| (p.axis, p.at)).or(was.map(|t| (t.axis, t.at))).unwrap_or((Axis::X, 0.0));
        if !at.is_finite() {
            return Err(SohError::new(format!("{CHANGE}: the plane must be at a number")));
        }
        let k = [Axis::X, Axis::Y, Axis::Z].iter().position(|a| *a == axis).unwrap_or(0);
        let mut m = identity();
        m[k * 5] = -1.0;
        m[k * 4 + 3] = 2.0 * at;
        let mirrored = Folding { out: vec![], twin: Some(Twin { part: id, axis, at }), ..moved_by(&folding, &m) };

        let mut faces = vec![];
        let (design, change, twin, theirs, from) = if let Some(t) = was {
            let other = whole(d, c, t.part)?;
            let PartBody::State(new) = &transform_part(&part, &m)?.body else { return Err(SohError::new(format!("{CHANGE}: it has no states"))) };
            // A state that is so already keeps its mesh.
            let one = |x: &StateMesh| mesh_of(&other.part, x.state.0).filter(|old| alike(old, &x.mesh)).map_or_else(|| x.clone(), |old| StateMesh { state: x.state, mesh: old.clone() });
            let design = put(d, &other.part, new.meshes.iter().map(one).collect())?;
            let change = told(d, &design, t.part, vec![]);
            faces.extend(new.meshes.iter().map(|x| FaceRun { from: state_ref(id, x.state.0), first: 0, to: state_ref(t.part, x.state.0), at: 0, faces: x.mesh.faces() }));
            let theirs = Folding { next_key: folding.next_key.max(other.folding.next_key), extra: other.folding.extra, ..mirrored };
            (design, change, t.part, theirs, vec![])
        } else {
            let twin = free_part_id(d);
            let (design, change) = add_part(d, &copy_part_as(&part, twin, CHANGE, Some(&m))?)?;
            (design, change, twin, mirrored, vec![MadeFrom { new: twin, of: id, m }])
        };
        let mine = Folding { twin: Some(Twin { part: twin, axis, at }), ..folding };
        let motions = motions_with_reseats(d, &design, vec![]);
        Ok(Made::new(design, change).moving(motions).made_from(from).taking_faces(faces).recording(move |c, _| with_folding(&with_folding(&c, id, Some(mine))?, twin, Some(theirs))))
    }
}

// ------------------------------------------------------------------ the states of a gear

/// A gear as an edit starts from it: the part, its landed mesh, and its record brought up to what the part stores.
struct Held {
    part: Arc<Part>,
    landed: Arc<Mesh>,
    folding: Folding,
}

fn held(d: &Design, c: &Companion, id: PartId, what: &str) -> Result<Held, SohError> {
    let part = find_part(d, id)?.clone();
    if part.ty != LANDING_GEAR {
        return Err(SohError::new(format!("{what}: {} isn't landing gear", describe_part(&part))));
    }
    let landed = landed_of(&part).cloned().ok_or_else(|| SohError::new(format!("{what}: landing gear {id} has no faces where it is landed")))?;
    let folding = judged(&part, folding_of(c, id))?;
    Ok(Held { part, landed, folding })
}

/// The same for an edit that wants the whole gear in place.
fn whole(d: &Design, c: &Companion, id: PartId) -> Result<Held, SohError> {
    let h = held(d, c, id, CHANGE)?;
    match h.folding.out.first() {
        // A draft for the owner's text pass.
        Some(_) => Err(SohError::new(format!("{CHANGE}: some of landing gear {id} is taken out. Put it back first, or delete those parts to leave the gear as it was."))),
        None => Ok(h),
    }
}

/// The mesh of a gear's state, as stored.
pub(crate) fn mesh_of(p: &Part, state: u8) -> Option<&Arc<Mesh>> {
    let PartBody::State(s) = &p.body else { return None };
    s.meshes.iter().find(|m| m.state.0 == state).map(|m| &m.mesh)
}

/// The landed mesh, when it has faces.
pub(crate) fn landed_of(p: &Part) -> Option<&Arc<Mesh>> {
    mesh_of(p, 0).filter(|m| m.faces() > 0)
}

/// The states a gear stores beside the landed one, ascending.
pub(crate) fn states_of(p: &Part) -> Vec<u8> {
    let PartBody::State(s) = &p.body else { return vec![] };
    let mut out: Vec<u8> = s.meshes.iter().map(|m| m.state.0).filter(|s| (1..=FLYING).contains(s)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// A record for a gear nothing is known of but its states. `f`: the one it had, whose twin and extra keys stay.
pub(crate) fn nothing_known(p: &Part, f: Option<&Folding>) -> Folding {
    let one = Folding::of_one_piece(f.map_or(1, |f| f.next_key), landed_of(p).map_or(0, |m| m.faces()), &states_of(p));
    Folding { twin: f.and_then(|f| f.twin), extra: f.and_then(|f| f.extra.clone()), ..one }
}

/// The record with the steps the gear stores: one that came is the user's, one that is gone is nobody's.
pub(crate) fn as_the_part_has(p: &Part, f: &Folding) -> Folding {
    let there = states_of(p);
    let between: Vec<u8> = there.iter().copied().filter(|s| *s < FLYING).collect();
    let yours = there.iter().copied().filter(|s| f.yours.contains(s) || *s < FLYING && !f.between.contains(s)).collect();
    let out = f.out.iter().copied().filter(|o| !matches!(o.of, OutAs::Step(s) if s < FLYING && !between.contains(&s))).collect();
    Folding { between, yours, out, ..f.clone() }
}

/// The record a gear has now: gear without one, or one whose faces another program changed, is one piece; a state that isn't what the
/// record makes any more is the user's.
fn judged(p: &Part, f: Option<&Folding>) -> Result<Folding, SohError> {
    let Some((f, landed)) = f.zip(landed_of(p)).filter(|(f, m)| pieces_problem(&f.pieces, m.faces()).is_none()) else { return Ok(nothing_known(p, f)) };
    let mut f = as_the_part_has(p, f);
    let mut theirs = vec![];
    for s in states_of(p).into_iter().filter(|s| f.makes(*s)) {
        if !mesh_of(p, s).map_or(Ok(true), |m| is_made(m, landed, &f, s))? {
            theirs.push(s);
        }
    }
    f.yours.extend(theirs);
    f.yours.sort_unstable();
    Ok(f)
}

pub(crate) fn no_faces() -> Arc<Mesh> {
    MeshBuilder::new(0, 0).finish(None)
}

/// Every corner of two meshes with the same faces within FUZZ in place.
pub(crate) fn same_places(a: &Mesh, b: &Mesh) -> bool {
    a.shape.pos.same(&b.shape.pos) || a.corners_len() == b.corners_len() && a.shape.topo == b.shape.topo && all_near(a.shape.pos.view().iter(), b.shape.pos.view().iter())
}

fn all_near<'a>(a: impl Iterator<Item = &'a Vec3>, b: impl Iterator<Item = &'a Vec3>) -> bool {
    a.zip(b).all(|(p, q)| (0..3).all(|k| (p[k] - q[k]).abs() <= FUZZ))
}

/// Two meshes of the same faces in the same order: places and normals within FUZZ, all else to the byte.
pub(crate) fn alike(a: &Mesh, b: &Mesh) -> bool {
    let edges = || match (&a.edges, &b.edges) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            let ends = |s: &[u8; 48]| [point_of(s, 0), point_of(s, 24)];
            x.start == y.start && x.seg.len() == y.seg.len() && x.seg.iter().zip(&y.seg).all(|(s, t)| s == t || all_near(ends(s).iter(), ends(t).iter()))
        }
        _ => false,
    };
    same_places(a, b)
        && all_near(a.nrm.view().iter(), b.nrm.view().iter())
        && a.uv.same_bits(&b.uv)
        && a.attrs == b.attrs
        && a.trail == b.trail
        && a.groups.as_ref().map(|g| &g.of) == b.groups.as_ref().map(|g| &g.of)
        && edges()
}

/// The gear with these meshes, the state it is in kept where it is still there; None when it has them already. A state whose shape
/// changed, or that is new, gets a collision shape that is to be made again; one that goes takes its own along.
fn with_meshes(p: &Part, meshes: Vec<StateMesh>) -> Result<Option<Arc<Part>>, SohError> {
    let PartBody::State(body) = &p.body else { return Err(SohError::new(format!("{} has no states", describe_part(p)))) };
    if body.meshes.len() == meshes.len() && body.meshes.iter().zip(&meshes).all(|(a, b)| a.state == b.state && Arc::ptr_eq(&a.mesh, &b.mesh)) {
        return Ok(None);
    }
    let old = decode_landing_gear(p)?;
    let silhouettes = meshes
        .iter()
        .map(|m| {
            let was = body.meshes.iter().find(|x| x.state == m.state);
            let kept = old.silhouettes.iter().find(|(s, _)| *s == m.state).filter(|_| was.is_some_and(|w| same_places(&w.mesh, &m.mesh)));
            (m.state, kept.map_or_else(|| invalid_silhouette(silhouette_has_margin(body_version(p))), |(_, s)| s.clone()))
        })
        .collect();
    let current = if meshes.iter().any(|m| m.state == body.current) { body.current } else { GEAR_EXTENDED };
    encode_landing_gear(p, current, meshes.into(), &LandingGearBody { silhouettes }).map(|p| Some(Arc::new(p)))
}

/// The meshes of a gear by its record: `landed`, Drydock's states made from it, the user's as they are stored, `given` in place of
/// what is stored. A state that is as made already keeps its very mesh.
fn meshes_by(p: &Part, landed: &Arc<Mesh>, f: &Folding, given: Option<(u8, Arc<Mesh>)>) -> Result<Vec<StateMesh>, SohError> {
    let landed = as_stored(landed);
    let mut out = vec![StateMesh { state: GEAR_EXTENDED, mesh: landed.clone() }];
    for s in f.between.iter().copied().chain([FLYING]) {
        let stored = given.as_ref().filter(|g| g.0 == s).map(|g| &g.1).or_else(|| mesh_of(p, s));
        let mesh = if f.makes(s) {
            let made = made_state(&landed, f, s)?;
            stored.filter(|m| alike(m, &made)).cloned().unwrap_or(made)
        } else {
            stored.cloned().unwrap_or_else(no_faces)
        };
        out.push(StateMesh { state: StateId(s), mesh });
    }
    // States the game has no name for stay as they are.
    if let PartBody::State(body) = &p.body {
        out.extend(body.meshes.iter().filter(|m| m.state.0 > FLYING).cloned());
    }
    Ok(out)
}

/// A state's mesh as the record makes it (`posed` of the landed mesh at state/10), as the file will hold it.
pub fn made_state(landed: &Arc<Mesh>, f: &Folding, state: u8) -> Result<Arc<Mesh>, SohError> {
    posed(&as_stored(landed), &f.pieces, f64::from(state) / f64::from(FLYING))
}

/// Whether a stored mesh is what the record makes: the same faces in the same order, every place and normal within the core's FUZZ,
/// and the same paint, UVs, glow and groups to the byte.
pub fn is_made(stored: &Mesh, landed: &Arc<Mesh>, f: &Folding, state: u8) -> Result<bool, SohError> {
    // The cheap question first: it is asked of every state after each edit of the gear.
    Ok(stored.faces() == landed.faces() && alike(stored, &*made_state(landed, f, state)?))
}

/// The design with gear `id`'s states as its record has them: Drydock's made from the landed mesh, the user's as they are, steps the
/// record doesn't store taken away with their collision shapes, new ones added. A state whose shape changed gets a collision shape
/// that is to be made again. The very same design when nothing differs.
pub fn with_states_made(d: &Arc<Design>, id: PartId, f: &Folding) -> Result<Arc<Design>, SohError> {
    let p = find_part(d, id)?;
    let landed = landed_of(p).ok_or_else(|| SohError::new(format!("{CHANGE}: landing gear {id} has no faces where it is landed")))?;
    put(d, p, meshes_by(p, landed, f, None)?)
}

fn put(d: &Arc<Design>, p: &Part, meshes: Vec<StateMesh>) -> Result<Arc<Design>, SohError> {
    Ok(with_meshes(p, meshes)?.map_or_else(|| d.clone(), |p| replace_parts(d, &[p])))
}

// ------------------------------------------------------------------ the questions

named! {
    /// Whose a stored state is.
    pub enum StateOf {
        /// The landed state, which everything is made from.
        Landed = "landed",
        Drydock = "drydock",
        Yours = "yours",
        /// The user's, without faces.
        Empty = "empty",
    }
}

#[derive(Clone)]
pub struct GearState {
    pub state: StateId,
    pub of: StateOf,
    pub faces: u32,
    /// Drydock's by the record, but no longer what the record makes: another program changed the ship. The next edit of the gear
    /// makes it the user's.
    pub differs: bool,
}

/// A gear's size with this many steps between.
#[derive(Clone)]
pub struct GearSize {
    pub between: Vec<u8>,
    pub bytes: f64,
}

/// A move that no stored step shows under way.
#[derive(Clone)]
pub struct GearSkip {
    pub piece: u32,
    /// Its place among the piece's moves.
    pub index: u32,
}

/// gearInfo's answer: what the panel shows of a gear.
#[derive(Clone)]
pub struct GearInfo {
    /// The record, or for gear without one what it would be: one piece, its states the user's.
    pub folding: Folding,
    /// Whether the companion has it.
    pub recorded: bool,
    /// The first stored face of each piece in the landed mesh.
    pub starts: Vec<u32>,
    /// Where a new hinge of each piece starts: its longest edge.
    pub hinges: Vec<Option<GearHinge>>,
    pub states: Vec<GearState>,
    /// Its size now, in the game's count.
    pub bytes: f64,
    /// With nine, four, two and no steps between.
    pub sizes: Vec<GearSize>,
    /// Heights in feet; None for a state without faces.
    pub lowest_landed: Option<f64>,
    pub lowest_flying: Option<f64>,
    pub skipped: Vec<GearSkip>,
}

/// A hinge line on a shape, as anything that turns has it.
pub use crate::build::hinge_line::HingeLine as GearHinge;

/// A picked part as makeGear would take it.
#[derive(Clone)]
pub struct GearPick {
    pub part: PartId,
    /// The panel lines and decals that go with it.
    pub lines: Vec<PartId>,
    /// Where a new hinge starts: its longest edge.
    pub hinge: Option<GearHinge>,
}

/// gearDefaults' answer: what the panel says before Make.
#[derive(Clone)]
pub struct GearDefaults {
    pub picks: Vec<GearPick>,
    /// The ship's hull volume now and after, as Finalize counts it; None where it can't be worked out.
    pub volume_before: Option<f64>,
    pub volume_after: Option<f64>,
    /// Rooms, seats and stations inside the picked parts' shapes, which won't move with them.
    pub standing: Vec<PartId>,
    /// Those that are linked copies or kept symmetric, which ends.
    pub unlinked: Vec<PartId>,
    pub sizes: Vec<GearSize>,
}

/// gearPose's answer: the place of each piece at a time of the move. `matrices[i]` turns the landed faces from `starts[i]` on, as they
/// are stored now: with a spec that turns a piece once, that turn is in it.
#[derive(Clone)]
pub struct GearPose {
    pub starts: Vec<u32>,
    pub matrices: Vec<Mat4>,
}

/// The steps of "nine, four, two and none", for the sizes.
const FEWER: [&[u8]; 4] = [&BETWEEN, &[2, 4, 6, 8], &[3, 7], &[]];

/// The gear's size with other steps. States are made once for all of them: `made` keeps them.
fn sizes(p: &Part, landed: &Arc<Mesh>, f: &Folding) -> Result<Vec<GearSize>, SohError> {
    // As it would be with all nine: the others have some of those.
    let every = Folding { between: BETWEEN.to_vec(), ..f.clone() };
    let all = meshes_by(p, landed, &every, None)?;
    FEWER
        .iter()
        .map(|steps| {
            let there = |m: &&StateMesh| !BETWEEN.contains(&m.state.0) || steps.contains(&m.state.0);
            let with = with_meshes(p, all.iter().filter(there).cloned().collect())?;
            Ok(GearSize { between: steps.to_vec(), bytes: bytes_of(with.as_ref().map_or(p, |p| p))? })
        })
        .collect()
}

pub(crate) fn bytes_of(p: &Part) -> Result<f64, SohError> {
    Ok(part_memory_usage(&Arc::new(p.with_body(p.body.clone())), None)?.unwrap_or(0.0))
}

fn lowest(m: Option<&Arc<Mesh>>) -> Option<f64> {
    box_of(m?.shape.pos.view().iter()).map(|b| b.min[2])
}

/// Each piece's faces in the landed mesh as a mesh of their own, for its longest edge.
fn hinges(landed: &Arc<Mesh>, pieces: &[Piece]) -> Vec<Option<GearHinge>> {
    runs_of(pieces).into_iter().map(|r| longest_edge(&runs(landed, &[r]))).collect()
}

pub fn gear_info(d: &Arc<Design>, c: &Arc<Companion>, id: PartId) -> Result<GearInfo, SohError> {
    let Held { part, landed, folding: now } = held(d, c, id, "can't read the landing gear")?;
    let record = folding_of(c, id);
    // As recorded, for as long as its pieces are those of the mesh.
    let folding = record.filter(|f| pieces_problem(&f.pieces, landed.faces()).is_none()).map_or_else(|| now.clone(), |f| as_the_part_has(&part, f));
    let mut states = vec![GearState { state: GEAR_EXTENDED, of: StateOf::Landed, faces: landed.faces(), differs: false }];
    for s in states_of(&part) {
        let faces = mesh_of(&part, s).map_or(0, |m| m.faces());
        let of = if folding.makes(s) {
            StateOf::Drydock
        } else if faces == 0 {
            StateOf::Empty
        } else {
            StateOf::Yours
        };
        states.push(GearState { state: StateId(s), of, faces, differs: folding.makes(s) && !now.makes(s) });
    }
    let shown = |t: [f64; 2]| folding.between.iter().map(|s| f64::from(*s) / f64::from(FLYING)).any(|at| at > t[0] && at < t[1]);
    let skipped = folding.pieces.iter().flat_map(|p| p.moves.iter().enumerate().filter(|(_, x)| !shown(x.go) || x.back.is_some_and(|b| !shown(b))).map(|(i, _)| GearSkip { piece: p.key, index: i as u32 })).collect();
    Ok(GearInfo {
        starts: runs_of(&folding.pieces).iter().map(|r| r.start).collect(),
        hinges: hinges(&landed, &folding.pieces),
        states,
        bytes: bytes_of(&part)?,
        sizes: sizes(&part, &landed, &now)?,
        lowest_landed: lowest(Some(&landed)),
        lowest_flying: lowest(mesh_of(&part, FLYING)),
        skipped,
        recorded: record.is_some(),
        folding,
    })
}

/// Refused as makeGear refuses the parts.
pub fn gear_defaults(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId]) -> Result<GearDefaults, SohError> {
    check_picked(d, c, ids, MAKE)?;
    let picked = with_lines(d, c, ids)?;
    let mut picks = vec![];
    for p in &picked.parts {
        // Its own edges, not those of a line on it.
        let hinge = part_faces(find_part(d, p.part)?).and_then(longest_edge);
        picks.push(GearPick { part: p.part, lines: p.lines.clone(), hinge });
    }
    let pieces = pieces_of(c, &picked.parts, 1);
    let landed = joined(&picked.parts.iter().map(|p| p.mesh.clone()).collect::<Vec<_>>());
    let f = Folding { next_key: pieces.len() as u32 + 1, pieces, between: BETWEEN.to_vec(), yours: vec![], out: vec![], twin: None, extra: None };
    let gear = make_landing_gear(PartId(1), &landed, &MakeLandingGearOpts::default())?;
    let (without, _) = picked.taken_out(d)?;

    // Anything people use whose place is within the shape as the game blocks with it, without its margin: a hull's rooms are in a hollow
    // that a test against its faces would call outside.
    let shapes: Vec<_> = picked.parts.iter().filter_map(|p| build_silhouette(&p.mesh, 0.0)).collect();
    let mut standing = vec![];
    for p in without.parts.iter() {
        if !(p.ty == ROOM || matches!(part_family(p.ty), Some(Family::Station | Family::Console | Family::Post))) || without.parts.held(p.id).is_none_or(|h| h.rev != p.rev) {
            continue;
        }
        if reference_point(&without, p)?.is_some_and(|at| shapes.iter().any(|s| is_inside_silhouette(s, &at))) {
            standing.push(p.id);
        }
    }
    standing.sort_unstable();
    // A volume that can't be worked out is no reason to refuse the gear.
    let volume = |d: &Arc<Design>| hull_volume(d).ok().flatten();
    Ok(GearDefaults { picks, volume_before: volume(d), volume_after: volume(&without), standing, unlinked: unlinked(c, ids), sizes: sizes(&gear, &landed, &f)? })
}

/// The hinge line that elements of a part name: along one edge, through two points, or for a round loop of edges the axis through its
/// middle (hinge_line.rs). For gear, the elements are those of its landed mesh; for a turret, those of its base and gun as drawn.
/// Refused where they name no line.
pub fn gear_hinge(d: &Arc<Design>, part: PartId, on: &MeshElements) -> Result<GearHinge, SohError> {
    const WHAT: &str = "can't find a hinge";
    let p = find_part(d, part)?;
    let turret = if p.ty == TURRET { turret_faces(p) } else { None };
    let mesh = if p.ty == LANDING_GEAR { landed_of(p) } else { turret.as_ref().or_else(|| part_faces(p)) };
    hinge_line(mesh.ok_or_else(|| SohError::new(format!("{WHAT}: {} has no faces of its own", describe_part(p))))?, on, WHAT)
}

/// Gear `id` at time `at` (0 landed, 1 flying). `spec`: as if setGearMotion had it, for a drag; nothing is made. Pieces that `spec` says
/// leave are still among them, as the faces are.
pub fn gear_pose(d: &Arc<Design>, c: &Arc<Companion>, id: PartId, at: f64, spec: Option<&GearSpec>) -> Result<GearPose, SohError> {
    const WHAT: &str = "can't place the pieces";
    let p = find_part(d, id)?;
    let landed = landed_of(p).filter(|_| p.ty == LANDING_GEAR).ok_or_else(|| SohError::new(format!("{WHAT}: {} isn't landing gear with faces", describe_part(p))))?;
    // Not `held`: that looks at every state, and this is asked at each move of the pointer.
    let recorded = folding_of(c, id).filter(|f| pieces_problem(&f.pieces, landed.faces()).is_none());
    let old = recorded.map_or_else(|| nothing_known(p, None).pieces, |f| f.pieces.clone());
    let starts = runs_of(&old).iter().map(|r| r.start).collect();
    let Some(spec) = spec else { return Ok(GearPose { starts, matrices: matrices(&old, at)? }) };
    let (pieces, by) = respec(&old, spec, &Some, false, WHAT)?;
    Ok(GearPose { starts, matrices: matrices(&pieces, at)?.iter().zip(&by).map(|(m, b)| multiply(m, b)).collect() })
}

/// The name of a part that is out, for the parts list: "Strut" or "Step 4".
pub fn out_name(f: &Folding, of: OutAs) -> Text {
    match of {
        OutAs::Piece(k) => f.pieces.iter().find(|p| p.key == k).and_then(|p| p.name.clone()).unwrap_or_else(|| format!("Piece {k}").into()),
        OutAs::Step(FLYING) => "Flying".into(),
        OutAs::Step(s) => format!("Step {s}").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::folding::How;
    use crate::format::build::box_faces;
    use crate::model::commands::transform_parts;
    use crate::model::edit::{Budget, Edit};
    use crate::model::mat4::{scaling, translation};
    use crate::model::op_table::Side;
    use crate::model::testing::{design, plain};

    const LEG: PartId = PartId(1);
    const FOOT: PartId = PartId(2);

    fn boxed(id: PartId, lo: Vec3, hi: Vec3) -> Arc<Part> {
        Arc::new(plain(id.0, MESH, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }))
    }
    fn hinge(at: Vec3, axis: Vec3) -> Move {
        Move { how: How::Hinge { at, axis, angle_deg: 90.0 }, go: [0.3, 0.7], back: None, opens: None }
    }
    fn piece(piece: u32, on: Option<u32>, moves: Vec<Move>) -> GearPieceSpec {
        GearPieceSpec { piece, name: None, on: Some(on), modeled: None, moves: Some(moves), stays_open: None }
    }
    fn motion(pieces: Vec<GearPieceSpec>) -> GearSpec {
        GearSpec { pieces: Some(pieces), ..GearSpec::default() }
    }
    fn run(s: &State, op: impl Op + 'static) -> State {
        crate::model::edit::run(&Edit::internal(Arc::new(op)), s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state
    }
    /// A leg with a foot that stays level, and the gear's id.
    fn leg() -> (State, PartId) {
        let d = design(vec![boxed(LEG, [-0.5, -0.5, 1.0], [0.5, 0.5, 4.0]), boxed(FOOT, [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0])]);
        let spec = motion(vec![piece(1, None, vec![hinge([0.0, 0.0, 4.0], [1.0, 0.0, 0.0])]), piece(2, Some(1), vec![hinge([0.0; 3], [-1.0, 0.0, 0.0])])]);
        let s = run(&State::new(d, Arc::default()), MakeGear { ids: vec![LEG, FOOT], spec });
        let id = s.design().parts.iter().next().unwrap().id;
        (s, id)
    }
    fn part(s: &State, id: PartId) -> Arc<Part> {
        s.design().parts.held(id).unwrap().clone()
    }
    fn folding(s: &State, id: PartId) -> Folding {
        folding_of(s.companion(), id).unwrap().clone()
    }
    fn all_made(s: &State, id: PartId) -> bool {
        let (p, f) = (part(s, id), folding(s, id));
        states_of(&p).into_iter().all(|x| f.makes(x) && is_made(mesh_of(&p, x).unwrap(), landed_of(&p).unwrap(), &f, x).unwrap())
    }

    #[test]
    fn picked_parts_become_one_gear_with_eleven_states_and_a_shape_to_be_made_for_each() {
        let (s, id) = leg();
        let p = part(&s, id);
        assert!(s.design().parts.len() == 1 && states_of(&p) == [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] && all_made(&s, id));
        let b = decode_landing_gear(&p).unwrap();
        assert!(b.silhouettes.len() == 11 && b.silhouettes.iter().all(|(_, x)| !x.valid));
        assert!(Arc::ptr_eq(mesh_of(&p, 3).unwrap(), landed_of(&p).unwrap()));
        // Fewer steps, and the taken ones have no shape left behind.
        let four = run(&s, SetGearMotion { id, spec: GearSpec { between: Some(vec![8, 2, 4, 6]), ..GearSpec::default() } });
        assert!(states_of(&part(&four, id)) == [2, 4, 6, 8, 10] && decode_landing_gear(&part(&four, id)).unwrap().silhouettes.len() == 6);
    }

    #[test]
    fn a_piece_modeled_flying_keeps_that_pose_when_its_hinge_changes() {
        let d = design(vec![boxed(LEG, [0.0; 3], [1.0, 2.0, 3.0])]);
        let flat = d.parts.held(LEG).and_then(|p| part_faces(p)).unwrap().clone();
        let spec = |angle_deg| GearSpec { pieces: Some(vec![GearPieceSpec { modeled: Some(Pose::Flying), ..piece(1, None, vec![Move { how: How::Hinge { at: [0.0; 3], axis: [1.0, 0.0, 0.0], angle_deg }, ..hinge([0.0; 3], [0.0; 3]) }]) }]), ..GearSpec::default() };
        let s = run(&State::new(d, Arc::default()), MakeGear { ids: vec![LEG], spec: spec(90.0) });
        let id = s.design().parts.iter().next().unwrap().id;
        for s in [s.clone(), run(&s, SetGearMotion { id, spec: spec(50.0) })] {
            assert!(same_places(mesh_of(&part(&s, id), FLYING).unwrap(), &flat) && !same_places(landed_of(&part(&s, id)).unwrap(), &flat) && all_made(&s, id));
        }
    }

    #[test]
    fn pieces_go_back_as_they_are_now_with_new_ones_after_them_and_without_the_deleted() {
        let (s, id) = leg();
        let out = run(&s, TakeOutGear { id, what: TakeOut::Pieces });
        let parts: Vec<PartId> = folding(&out, id).out.iter().map(|o| o.part).collect();
        assert!(parts.len() == 2 && Arc::ptr_eq(&part(&s, id), &part(&out, id)));
        let same = run(&out, PutBackGear { id, add: vec![] });
        assert!(folding(&same, id) == folding(&s, id) && all_made(&same, id));
        // The leg goes: the foot rides on nothing. A part beside them comes along.
        let (d, _) = delete_part(out.design(), parts[0]).unwrap();
        let gone = parts[..1].iter().copied().collect();
        let mut new = Arc::into_inner(boxed(PartId(30), [5.0; 3], [6.0; 3])).unwrap();
        (new.read_version, new.header.version) = (None, 0x11);
        let (d, _) = add_part(&d, &Arc::new(new)).unwrap();
        let less = State::new(d, crate::companion::folding::drop_folding(out.companion(), &gone));
        let s = run(&less, PutBackGear { id, add: vec![PartId(30)] });
        let f = folding(&s, id);
        assert!(f.pieces.iter().map(|p| (p.key, p.on, p.faces)).eq([(2, None, 6), (3, None, 6)]) && f.next_key == 4 && f.out.is_empty());
        assert!(all_made(&s, id) && s.design().parts.len() == 1);
    }

    #[test]
    fn lines_laid_on_a_piece_that_is_out_are_that_pieces_at_put_back() {
        let (s, id) = leg();
        let out = run(&s, TakeOutGear { id, what: TakeOut::Pieces });
        // A plate that faces up, on the top of the leg.
        let top = box_faces(&[-0.25, -0.25, 3.0], &[0.25, 0.25, 4.02]);
        let up = (0..6).find(|f| top.nrm.view().at(top.corners(*f).start)[2] > 0.5).unwrap();
        let mut b = crate::mesh::MeshBuilder::new(2, 1);
        b.copy_face(&top, up);
        let mut plate = plain(30, MESH, 0, PartBody::List { mesh: b.finish(None), suffix: Arc::default() });
        (plate.read_version, plate.header.version) = (None, 0x11);
        let (d, _) = add_part(out.design(), &Arc::new(plate)).unwrap();
        let back = run(&State::new(d, out.companion().clone()), PutBackGear { id, add: vec![] });
        assert!(folding(&back, id).pieces.iter().map(|p| (p.key, p.faces)).eq([(1, 7), (2, 6)]));
        assert!(back.design().parts.len() == 1 && all_made(&back, id));
    }

    #[test]
    fn a_step_put_back_is_the_users_until_drydock_may_make_it() {
        let (s, id) = leg();
        let out = run(&s, TakeOutGear { id, what: TakeOut::Step(5) });
        let first = folding(&out, id).out[0].part;
        let (d, _) = transform_parts(out.design(), &[first], &translation(&[0.0, 0.0, 1.0])).unwrap();
        let back = run(&State::new(d, out.companion().clone()), PutBackGear { id, add: vec![] });
        assert_eq!(folding(&back, id).yours, [5]);
        // A new motion leaves it.
        let moved = run(&back, SetGearMotion { id, spec: motion(vec![piece(2, None, vec![])]) });
        assert!(Arc::ptr_eq(mesh_of(&part(&moved, id), 5).unwrap(), mesh_of(&part(&back, id), 5).unwrap()));
        assert!(all_made(&run(&moved, SetGearStep { id, state: 5, how: StepHow::Made }), id));
    }

    #[test]
    fn a_marked_face_keeps_its_mark_in_every_step_and_out_of_the_gear_and_back() {
        use crate::companion::surface_uv::mark_of;
        use crate::companion::SurfaceEntry;
        let (s, id) = leg();
        // The number of the marked face of each mesh of a part, none where it has no mark.
        let marked = |s: &State, on: MeshRef, m: &Arc<Mesh>| -> Vec<u32> {
            let l = s.companion().surface.as_ref().and_then(|x| x.own_texels.clone()).unwrap_or_default();
            (0..m.faces()).filter(|f| mark_of(on, (m, *f)).is_some_and(|x| l.contains(&x))).collect()
        };
        let face = mark_of(state_ref(id, 0), (landed_of(&part(&s, id)).unwrap(), 2)).unwrap();
        let entry = SurfaceEntry { own_texels: Some(Arc::new(vec![face])), ..SurfaceEntry::default() };
        let s = State::new(s.design().clone(), Arc::new(Companion { surface: Some(Arc::new(entry)), ..(**s.companion()).clone() }));
        // Another motion makes the steps again, and turns the landed faces too.
        let flying = GearPieceSpec { modeled: Some(Pose::Flying), ..piece(1, None, vec![hinge([0.0, 0.0, 4.0], [0.0, 1.0, 0.0])]) };
        let s = run(&s, SetGearMotion { id, spec: motion(vec![flying]) });
        let p = part(&s, id);
        for x in [0, 4, 5, 6, 10] {
            assert_eq!(marked(&s, state_ref(id, x), mesh_of(&p, x).unwrap()), [2], "state {x}");
        }
        let out = run(&s, TakeOutGear { id, what: TakeOut::Pieces });
        let first = folding(&out, id).out[0].part;
        assert_eq!(marked(&out, own_ref(first), part_faces(&part(&out, first)).unwrap()), [2]);
        // Taken off the piece, it is off the gear when that is put back.
        let l: Vec<_> = out.companion().surface.as_ref().unwrap().own_texels.iter().flat_map(|l| l.iter()).filter(|x| x.on_mesh.part != first).cloned().collect();
        let entry = SurfaceEntry { own_texels: Some(Arc::new(l)), ..SurfaceEntry::default() };
        let off = State::new(out.design().clone(), Arc::new(Companion { surface: Some(Arc::new(entry)), ..(**out.companion()).clone() }));
        for (from, faces) in [(out, vec![2]), (off, vec![])] {
            let back = run(&from, PutBackGear { id, add: vec![] });
            assert_eq!(marked(&back, state_ref(id, 0), landed_of(&part(&back, id)).unwrap()), faces);
        }
    }

    #[test]
    fn the_other_side_is_brought_up_to_date_under_its_own_id() {
        let (s, id) = leg();
        let plane = Some(GearPlane { axis: Axis::X, at: 5.0 });
        let two = run(&s, MirrorGear { id, plane });
        let twin = folding(&two, id).twin.unwrap();
        assert!(all_made(&two, twin.part) && folding(&two, twin.part).twin.unwrap().part == id);
        assert_eq!(folding(&two, twin.part).pieces[0].moves[0].how, How::Hinge { at: [10.0, 0.0, 4.0], axis: [1.0, 0.0, 0.0], angle_deg: 90.0 });
        let changed = run(&two, SetGearMotion { id, spec: motion(vec![piece(2, Some(1), vec![])]) });
        let again = run(&changed, MirrorGear { id, plane: None });
        assert!(again.design().parts.len() == 2 && folding(&again, twin.part).pieces[1].moves.is_empty() && all_made(&again, twin.part));
    }

    #[test]
    fn the_gear_of_an_opened_ship_gets_another_side() {
        use crate::format::design::{decode_design, encode_design};
        use crate::format::geometry::FaceListMode;
        let (s, id) = leg();
        let s = State::new(decode_design(&encode_design(s.design(), FaceListMode::Old).unwrap()).unwrap(), s.companion().clone());
        assert!(part(&s, id).read_version.is_some());
        let two = run(&s, MirrorGear { id, plane: Some(GearPlane { axis: Axis::X, at: 5.0 }) });
        assert!(two.design().parts.len() == 2 && all_made(&two, folding(&two, id).twin.unwrap().part));
    }

    #[test]
    fn what_other_edits_leave_of_the_steps() {
        let (s, id) = leg();
        let edited = |op: &str, args: Vec<Value>| {
            let mut m = crate::js::json::Map::new();
            m.insert("op".to_owned(), Value::Str(op.to_owned()));
            m.insert("args".to_owned(), Value::List(args));
            let e = Edit::read(Value::Obj(m), Side::Design, &mut Budget::default()).unwrap_or_else(|e| panic!("{}", e.message));
            crate::model::edit::run(&e, &s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message))
        };
        let of = |m: Mat4| edited("transformParts", vec![Value::List(vec![Value::Num(f64::from(id.0))]), Value::List(m.iter().map(|x| Value::Num(*x)).collect())]);
        // Moved whole or mirrored: as made by itself. Stretched: made again, with a note.
        for m in [translation(&[3.0, 4.0, 5.0]), scaling(&[-2.0, 2.0, 2.0])] {
            let r = of(m);
            assert!(all_made(&r.state, id) && r.told.notes.is_empty());
        }
        let r = of(scaling(&[1.0, 1.0, 2.0]));
        assert!(all_made(&r.state, id) && r.told.notes.len() == 1);
    }
}
