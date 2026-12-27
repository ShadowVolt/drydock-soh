// SPDX-License-Identifier: MIT
//! Turrets made from parts, and changed later (build/TURRET.md): the points they turn about and fire from, their gunner's place and
//! screen, their base and gun taken out and put in, and the frames the game never shows. The game stores all of it in the part, so
//! a turret has no record in the companion. How a turret points and what its shots meet is in checks/turret_fire.rs.

use crate::build::clearances::{clearances_ft as clearances, default_quad_size_ft, DEFAULTQUADSIZEFTItemKey as QuadFamily};
use crate::build::crew_spots::{crew_spots, gravity_up_at, CrewSpotKind};
use crate::build::door_motion::joined;
use crate::build::gear_builder::{bytes_of, check_picked, mesh_part, named_in_group, no_faces, own_ref, state_ref, told, unlinked, unlinked_note};
use crate::build::new_part::quad_face;
use crate::build::with_lines::{with_lines, PartsWithLines};
use crate::checks::data::cid;
use crate::checks::modules::{module_info, ModuleSlot};
use crate::checks::turret_fire::{muzzle_at, piece_matrices, points_problem, turret_facts, Muzzle, Pose, TurretFacts};
use crate::companion::groups::joined_by_new;
use crate::companion::systems::quality_of;
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, TURRET};
use crate::format::parts::{Part, PartBody, PartHeader, PartId, StateBody, StateId, StateMesh};
use crate::geometry::movement::height_above_floor;
use crate::geometry::normals::face_facing;
use crate::geometry::obstruction::live_parts;
use crate::geometry::rasterise::{mesh_tris, part_faces, state_mesh};
use crate::geometry::state::flight_state;
use crate::geometry::volume::hull_volume;
use crate::interior::given::{bag, by_name};
use crate::js::jsnum::fround;
use crate::knowledge::fresh_part::fresh_part;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::body_common::describe_part;
use crate::model::change::{merge_changes, ChangeEvent};
use crate::model::commands::{add_part, faced_point, find_part, free_part_id, motions_with_reseats, replace_parts, OperatorPlaceFacing};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::{FaceRun, MadeFrom};
use crate::model::mat4::{identity, Mat4};
use crate::model::state_parts::{decode_turret, encode_turret, TurretBody};
use crate::planned::Makers;
use crate::render::preview_bridge::rotation;
use crate::vec3::{add, add_scaled, box_of, cross, distance, dot, length, mid, same_point, scale, sub, unit_div_or_same, unit_div_or_x, unit_div_over, unit_square_to, Bounds, Vec3};
use crate::wire::Value;
use std::ops::RangeInclusive;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("makeTurret", |a, _| Ok(Arc::new(MakeTurret { base: a.ids(0)?, opts: a.typed_or_default(1, "makeTurret: opts")? })));
    makers.own("setTurretPoints", |a, _| Ok(Arc::new(SetTurretPoints { id: a.id(0)?, points: a.typed(1, "setTurretPoints: points")? })));
    makers.own("setTurretGunner", |a, _| Ok(Arc::new(SetTurretGunner { id: a.id(0)?, gunner: a.typed(1, "setTurretGunner: gunner")? })));
    makers.own("takeOutTurretPiece", |a, _| Ok(Arc::new(TakeOutTurretPiece { id: a.id(0)?, piece: a.typed(1, "takeOutTurretPiece: piece")? })));
    makers.own("useAsTurretPiece", |a, _| Ok(Arc::new(UseAsTurretPiece { id: a.id(0)?, piece: a.typed(1, "useAsTurretPiece: piece")?, ids: a.ids(2)? })));
    makers.own("clearTurretFrames", |a, _| Ok(Arc::new(ClearTurretFrames { id: a.id(0)? })));
}

const MAKE: &str = "can't make a turret";
const CHANGE: &str = "can't change the turret";
// Drafts for the owner's text pass: these and the refusals and notes below.
const NO_GUN_AXIS: &str = "the barrel runs along the line the base turns about, so Drydock can't tell which way the gun tilts. Select the line it tilts about.";
const ALONG_BARREL: &str = "the gun can't tilt about a line that runs along its barrel. Select one across it.";

/// AuScTurret::STATES (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:10018-10043).
pub(crate) const BASE: StateId = StateId(0);
pub(crate) const GUN: StateId = StateId(1);
pub(crate) const SCREEN: StateId = StateId(2);
/// GunFire1 to GunReload10.
const FRAMES: RangeInclusive<u8> = 3..=22;

const X: Vec3 = [1.0, 0.0, 0.0];
const Y: Vec3 = [0.0, 1.0, 0.0];
const Z: Vec3 = [0.0, 0.0, 1.0];

// ------------------------------------------------------------------ what a caller gives

bag! {
    /// Where shots leave the gun, and which way. A part left out is as it was.
    pub struct BarrelChange {
        may {
            muzzle: Vec3 = "muzzle",
            /// Any length but 0.
            dir: Vec3 = "dir",
        }
    }
}

bag! {
    /// A change of a turret's points. What is left out is as it was. Places and directions are in the ship, with the turret as drawn.
    pub struct PointsChange {
        may {
            /// Any place on the line the base turns about.
            base_pivot: Vec3 = "basePivot",
            /// Also the middle of where crew look for targets, so it points away from the hull.
            base_axis: Vec3 = "baseAxis",
            /// Any place on the line the gun tilts about.
            gun_pivot: Vec3 = "gunPivot",
            barrel: BarrelChange = "barrel",
            /// A line the user picked, either way along; null to have it worked out again.
            gun_axis: Option<Vec3> = "gunAxis",
            /// Where the gunner's camera is; null for the muzzle.
            sight: Option<Vec3> = "sight",
        }
    }
}

bag! {
    /// What makeTurret takes beside the base.
    pub struct MakeTurretOpts {
        may {
            /// The parts of the gun.
            gun: Vec<PartId> = "gun",
            /// In place of what turretDefaults proposes.
            points: PointsChange = "points",
            /// A turret module's commodity id; the energy module when left out.
            module: f64 = "module",
        }
    }
}

impl Default for MakeTurretOpts {
    fn default() -> MakeTurretOpts {
        MakeTurretOpts { gun: None, points: None, module: None }
    }
}

bag! {
    /// The gunner screen, a flat rectangle. What is left out is as it was; for a new one, as a new station's before its operator.
    pub struct ScreenChange {
        may {
            /// Its middle.
            at: Vec3 = "at",
            /// The way its picture looks: toward the gunner.
            facing: Vec3 = "facing",
            /// Width and height, ft.
            size: [f64; 2] = "size",
        }
    }
}

named! {
    /// GUNNER_POSITION by the names a crew spot has.
    pub enum GunnerPosture {
        Sit = "Sit",
        /// The game's dialog doesn't offer it.
        SitSwivel3D = "Sit Swivel 3D",
        SitStationary = "Sit Stationary",
        Stand = "Stand",
        StandStationary = "Stand Stationary",
    }
}
by_name!(GunnerPosture);

impl GunnerPosture {
    /// By m_GunnerPosition, whose low 3 bits the game keeps. A number without a name sits, as in the game's release build
    /// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21352-21358).
    fn stored(b: &TurretBody) -> GunnerPosture {
        GunnerPosture::ALL.get(usize::from(b.gunner_position & 0x07)).copied().unwrap_or(GunnerPosture::Sit)
    }

    fn seated(self) -> bool {
        !matches!(self, GunnerPosture::Stand | GunnerPosture::StandStationary)
    }

    /// How high over a floor the gunner's place is.
    fn height(self) -> f64 {
        if self.seated() { clearances::OPERATOR_SEAT_HEIGHT_FT } else { 0.0 }
    }

    /// Where the middle of a new screen is from the gunner's place: ahead, and up. As a new station's is from its operator's.
    fn to_screen(self) -> [f64; 2] {
        if self.seated() { [clearances::OPERATOR_DISTANCE_FT, clearances::OPERATOR_DROP_FT] } else { [clearances::OPERATOR_STAND_DISTANCE_FT, clearances::OPERATOR_STAND_DROP_FT] }
    }
}

bag! {
    /// Where the gunner is. What is left out is as it was.
    pub struct GunnerChange {
        may {
            /// A place on a floor: the gunner goes there, at the height their posture takes, and the screen before them. Not with `at`.
            on: Vec3 = "on",
            /// The gunner's own place: a seated one's hips, a standing one's feet. The screen stays.
            at: Vec3 = "at",
            /// A direction along the floor, or the screen.
            facing: OperatorPlaceFacing = "facing",
            posture: GunnerPosture = "posture",
            screen: ScreenChange = "screen",
        }
    }
}

named! {
    /// The two pieces that go out and in.
    pub enum TurretShape {
        Base = "base",
        Gun = "gun",
    }
}
by_name!(TurretShape);

impl FromValue for OperatorPlaceFacing {
    fn from_value(v: &Value, place: &str) -> Result<OperatorPlaceFacing, SohError> {
        match v {
            Value::Str(s) if s == "screen" => Ok(OperatorPlaceFacing::Screen),
            _ => Vec3::from_value(v, place).map(OperatorPlaceFacing::Point).map_err(|_| crate::api::plain::must_be(place, "a direction [x, y, z] of finite numbers, or 'screen'")),
        }
    }
}

// ------------------------------------------------------------------ the edits

/// Mesh and Hull parts into one turret: `base`, and `opts.gun` when it has a gun of its own, each with the panel lines and decals that
/// belong to them. The parts go; linked copies are unlinked and live symmetry goes, with a note. It has no gunner yet.
#[derive(Clone)]
pub struct MakeTurret {
    pub base: Vec<PartId>,
    pub opts: MakeTurretOpts,
}

/// Where a turret turns and fires. Nothing of its shape changes.
#[derive(Clone)]
pub struct SetTurretPoints {
    pub id: PartId,
    pub points: PointsChange,
}

/// The gunner's place, the way they face, their posture and their screen. A turret without a screen gets one, as nobody can sit there
/// without. The seat and what else stands there stay.
#[derive(Clone)]
pub struct SetTurretGunner {
    pub id: PartId,
    pub gunner: GunnerChange,
}

/// The base or the gun as a Mesh part beside the turret, which keeps that state without faces, and its points.
#[derive(Clone)]
pub struct TakeOutTurretPiece {
    pub id: PartId,
    pub piece: TurretShape,
}

/// Mesh and Hull parts as the base or the gun. The parts go. A shape that was there comes out as a Mesh part, so nothing is lost.
#[derive(Clone)]
pub struct UseAsTurretPiece {
    pub id: PartId,
    pub piece: TurretShape,
    pub ids: Vec<PartId>,
}

/// The firing and reloading frames dropped.
#[derive(Clone)]
pub struct ClearTurretFrames {
    pub id: PartId,
}

fn no(what: &str, why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{what}: {why}"))
}

/// A turret as an edit starts from it.
struct Held<'a> {
    part: &'a Arc<Part>,
    states: &'a StateBody,
    body: &'a TurretBody,
}

fn held<'a>(d: &'a Design, id: PartId, what: &str) -> Result<Held<'a>, SohError> {
    let part = find_part(d, id)?;
    match &part.body {
        PartBody::State(states) if part.ty == TURRET => Ok(Held { part, states, body: decode_turret(part)? }),
        _ => Err(no(what, format!("{} isn't a turret", describe_part(part)))),
    }
}

impl Held<'_> {
    fn mesh(&self, state: StateId) -> Option<&Arc<Mesh>> {
        self.states.meshes.iter().find(|m| m.state == state).map(|m| &m.mesh)
    }

    /// The same, when it has faces.
    fn shape(&self, state: StateId) -> Option<&Arc<Mesh>> {
        self.mesh(state).filter(|m| m.faces() > 0)
    }

    /// Its meshes with that of one state changed, or added in its place.
    fn with_mesh(&self, state: StateId, mesh: Arc<Mesh>) -> Vec<StateMesh> {
        let mut out = self.states.meshes.to_vec();
        match out.iter().position(|m| m.state == state) {
            Some(i) => out[i].mesh = mesh,
            None => {
                let i = out.iter().position(|m| m.state.0 > state.0).unwrap_or(out.len());
                out.insert(i, StateMesh { state, mesh });
            }
        }
        out
    }

    /// The design with this turret so; the very same one when it is so already.
    fn put(&self, d: &Arc<Design>, current: StateId, meshes: Vec<StateMesh>, body: &TurretBody) -> Result<Arc<Design>, SohError> {
        let old = &self.states.meshes;
        let same = old.len() == meshes.len() && old.iter().zip(&meshes).all(|(a, b)| a.state == b.state && Arc::ptr_eq(&a.mesh, &b.mesh));
        if same && current == self.states.current && body == self.body {
            return Ok(d.clone());
        }
        Ok(replace_parts(d, &[Arc::new(encode_turret(self.part, current, meshes.into(), body)?)]))
    }
}

/// A turret module by its commodity id.
fn turret_module(module: Option<f64>) -> Result<u16, SohError> {
    let Some(x) = module else { return Ok(cid::ENERGY_WEAPON_TURRET_MODULE) };
    let known = if x.fract() == 0.0 && (0.0..=65535.0).contains(&x) { module_info(x as u16) } else { None };
    known.filter(|m| m.slot == ModuleSlot::Turret).map(|m| m.cid).ok_or_else(|| no(MAKE, format!("{x} is no turret module")))
}

/// The meshes of a base's parts and of a gun's, picked in that order.
fn two_meshes(picked: &PartsWithLines, bases: usize) -> (Arc<Mesh>, Option<Arc<Mesh>>) {
    let of = |l: &[crate::build::with_lines::PartWithLines]| joined(&l.iter().map(|p| p.mesh.clone()).collect::<Vec<_>>());
    let (base, gun) = picked.parts.split_at(bases);
    (of(base), (!gun.is_empty()).then(|| of(gun)))
}

impl Op for MakeTurret {
    fn label(&self) -> String {
        "Make Turret".to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        if self.base.is_empty() {
            return Err(no(MAKE, "select at least one Mesh or Hull part for the base"));
        }
        let ids = [&self.base[..], self.opts.gun.as_deref().unwrap_or_default()].concat();
        check_picked(d, c, &ids, MAKE)?;
        let module = turret_module(self.opts.module)?;
        let picked = with_lines(d, c, &ids)?;
        let (base, gun) = two_meshes(&picked, self.base.len());
        let proposed = proposed(d, &ids, &base, gun.as_ref(), None);
        let points = self.opts.points.as_ref().map_or(Ok(proposed), |p| changed_points(&proposed, p).map_err(|e| no(MAKE, e.message)))?;
        let gun_axis = points.gun_axis.ok_or_else(|| no(MAKE, NO_GUN_AXIS))?;

        let body = TurretBody {
            base_axis: points.base_axis,
            base_pivot: points.base_pivot,
            base_pivot_max: 0.0,
            base_pivot_min: 0.0,
            gun_axis,
            gun_emit_loc: points.barrel.muzzle,
            gun_emit_vec: points.barrel.dir,
            // Nobody's place until there is a screen: in the turret itself, so that it moves along.
            gunner_location: points.base_pivot,
            gunner_position: 0,
            gun_pivot: points.gun_pivot,
            gun_pivot_max: 0.0,
            gun_pivot_min: 0.0,
            module: Some(module),
            gunner_facing: None,
            gun_sight_loc: points.sight,
        };
        let id = free_part_id(d);
        let meshes: Vec<StateMesh> = [(BASE, Some(base)), (GUN, gun)].into_iter().filter_map(|(state, mesh)| Some(StateMesh { state, mesh: mesh? })).collect();
        let bare = encode_turret(&*fresh_part(TURRET, Some(id))?, BASE, meshes.into(), &body)?;
        let group = find_part(d, ids[0])?.header.group.clone();
        let turret = Arc::new(bare.with_header(PartHeader { group, ..bare.header.clone() }));
        let (without, gone) = picked.taken_out(d)?;
        let (design, added) = add_part(&without, &turret)?;
        let told = merge_changes(&gone, &added).with_notes(unlinked_note(c, &ids, "the turret"));
        let from: Vec<MadeFrom> = picked.made_of().map(|(_, of)| MadeFrom { new: id, of, m: identity() }).collect();
        let motions = motions_with_reseats(d, &design, vec![]);
        Ok(Made::new(design, told).moving(motions).made_from(from).recording(move |c, _| Ok(joined_by_new(&c, before.companion(), &ids, &[id]))))
    }
}

impl Op for SetTurretPoints {
    fn label(&self) -> String {
        "Edit Turret".to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let h = held(d, self.id, CHANGE)?;
        let now = points_of(h.body);
        let next = changed_points(&now, &self.points).map_err(|e| no(CHANGE, e.message))?;
        // One that has no axes yet, as the game makes a turret, may get them one at a time.
        if next.gun_axis.is_none() && length(&next.base_axis) > 0.0 && length(&next.barrel.dir) > 0.0 {
            return Err(no(CHANGE, NO_GUN_AXIS));
        }
        let design = h.put(d, h.states.current, h.states.meshes.to_vec(), &with_points(h.body, &now, &next))?;
        let told = told(d, &design, self.id, vec![]);
        Ok(Made::new(design, told))
    }
}

impl Op for SetTurretGunner {
    fn label(&self) -> String {
        "Place Gunner".to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = gunner_placed(before.design(), self.id, &self.gunner)?;
        Ok(Made::new(design, told))
    }
}

impl Op for TakeOutTurretPiece {
    fn label(&self) -> String {
        format!("Take Out {}", self.piece.title())
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, id, state) = (before.design(), self.id, self.piece.state());
        let h = held(d, id, CHANGE)?;
        let Some(mesh) = h.shape(state) else {
            return Err(no(CHANGE, format!("turret {id} has no {} to take out", self.piece.name())));
        };
        let (out, new) = mesh_part(d, h.part, mesh.clone())?;
        let design = h.put(&out, h.states.current, h.with_mesh(state, no_faces()), h.body)?;
        let runs = [FaceRun { from: state_ref(id, state.0), first: 0, to: own_ref(new), at: 0, faces: mesh.faces() }];
        let told = told(d, &design, id, vec![new]);
        let motions = motions_with_reseats(d, &design, vec![]);
        Ok(Made::new(design, told).moving(motions).taking_faces(runs).recording(move |c, d| named_in_group(&c, before.companion(), d, id, &[(new, self.piece.out_name().into())])))
    }
}

impl Op for UseAsTurretPiece {
    fn label(&self) -> String {
        format!("Use as {}", self.piece.title())
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, id, state) = (before.design(), before.companion(), self.id, self.piece.state());
        let h = held(d, id, CHANGE)?;
        check_picked(d, c, &self.ids, CHANGE)?;
        let picked = with_lines(d, c, &self.ids)?;
        let mesh = joined(&picked.parts.iter().map(|p| p.mesh.clone()).collect::<Vec<_>>());

        let (mut body, mut notes) = (h.body.clone(), vec![]);
        if self.piece == TurretShape::Gun && h.mesh(GUN).is_none() {
            // Its first gun: what is stored was for none.
            let now = points_of(h.body);
            let base = h.shape(BASE).cloned().unwrap_or_else(no_faces);
            let mut next = proposed(d, &[&self.ids[..], &[id]].concat(), &base, Some(&mesh), Some(&now));
            if next.gun_axis.is_none() {
                next.gun_axis = Some(unit_square_to(&X, &next.barrel.dir));
                notes.push(format!("The barrel of turret {id} runs along the line its base turns about, so the line the gun tilts about is a guess. Select it on the gun."));
            }
            body = with_points(&body, &now, &next);
            let camera = if now.sight.is_some() { " The gunner camera that was set is gone." } else { "" };
            notes.push(format!("Turret {id} had no gun before, so where its gun tilts, its muzzle and the way it fires are proposed anew from this shape. Check them.{camera}"));
        }
        // What was there comes out, so nothing is lost.
        let (mut design, mut new, mut runs) = (d.clone(), None, vec![]);
        if let Some(old) = h.shape(state) {
            let (next, out) = mesh_part(d, h.part, old.clone())?;
            runs.push(FaceRun { from: state_ref(id, state.0), first: 0, to: own_ref(out), at: 0, faces: old.faces() });
            (design, new) = (next, Some(out));
            notes.push(format!("The {} that turret {id} had is part {out} now.", self.piece.name()));
        }
        let mut at = 0;
        // The faces of the panel lines after them are found by their places.
        for p in &picked.parts {
            let own = part_faces(find_part(d, p.part)?).map_or(0, |m| m.faces());
            runs.push(FaceRun { from: own_ref(p.part), first: 0, to: state_ref(id, state.0), at, faces: own });
            at += p.mesh.faces();
        }
        let design = h.put(&design, h.states.current, h.with_mesh(state, mesh), &body)?;
        let change = told(d, &design, id, new.into_iter().collect());
        let (design, gone) = picked.taken_out(&design)?;
        notes.extend(unlinked_note(c, &self.ids, "the turret"));
        let told = merge_changes(&change, &gone).with_notes(notes);
        let from: Vec<MadeFrom> = picked.made_of().map(|(_, of)| MadeFrom { new: id, of, m: identity() }).collect();
        let motions = motions_with_reseats(d, &design, vec![]);
        let names: Vec<_> = new.into_iter().map(|p| (p, self.piece.out_name().into())).collect();
        Ok(Made::new(design, told).moving(motions).made_from(from).taking_faces(runs).recording(move |c, d| named_in_group(&c, before.companion(), d, id, &names)))
    }
}

impl Op for ClearTurretFrames {
    fn label(&self) -> String {
        "Remove Unused Frames".to_owned()
    }
    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (design, told) = frames_cleared(before.design(), self.id)?;
        let motions = motions_with_reseats(before.design(), &design, vec![]);
        Ok(Made::new(design, told).moving(motions))
    }
}

impl TurretShape {
    fn state(self) -> StateId {
        match self {
            TurretShape::Base => BASE,
            TurretShape::Gun => GUN,
        }
    }

    fn title(self) -> &'static str {
        match self {
            TurretShape::Base => "Base",
            TurretShape::Gun => "Gun",
        }
    }

    /// The name of a part that is it.
    fn out_name(self) -> &'static str {
        match self {
            TurretShape::Base => "Turret base",
            TurretShape::Gun => "Turret gun",
        }
    }
}

/// Turret `id` without its firing and reloading frames. Refused when it has none.
pub fn frames_cleared(d: &Arc<Design>, id: PartId) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let h = held(d, id, CHANGE)?;
    let meshes: Vec<StateMesh> = h.states.meshes.iter().filter(|m| !FRAMES.contains(&m.state.0)).cloned().collect();
    if meshes.len() == h.states.meshes.len() {
        return Err(no(CHANGE, format!("turret {id} has no firing or reloading frames")));
    }
    // The view draws a gunner screen only of a turret stored in that state; the frames were what kept it out of it.
    let current = if h.shape(SCREEN).is_some() {
        SCREEN
    } else if FRAMES.contains(&h.states.current.0) {
        if h.mesh(GUN).is_some() { GUN } else { BASE }
    } else {
        h.states.current
    };
    let design = h.put(d, current, meshes, h.body)?;
    Ok((design, ChangeEvent::parts(vec![], vec![], vec![id])))
}

/// The frames a turret stores, and what they cost.
pub fn frames_of(p: &Arc<Part>) -> Result<TurretFrames, SohError> {
    let PartBody::State(s) = &p.body else { return Ok(TurretFrames { count: 0, bytes: 0.0 }) };
    let (frames, rest): (Vec<StateMesh>, Vec<StateMesh>) = s.meshes.iter().cloned().partition(|m| FRAMES.contains(&m.state.0));
    if frames.is_empty() {
        return Ok(TurretFrames { count: 0, bytes: 0.0 });
    }
    let without = encode_turret(p, BASE, rest.into(), decode_turret(p)?)?;
    Ok(TurretFrames { count: frames.len() as u32, bytes: bytes_of(p)? - bytes_of(&without)? })
}

// ------------------------------------------------------------------ the gunner

/// The gunner screen as it stands: a rectangle's own frame, or the box of one that is none.
fn screen_of(m: &Arc<Mesh>) -> Option<TurretScreen> {
    let b = box_of(m.shape.pos.view().iter())?;
    let facing = face_facing((m, 0));
    // ll, ul, ur, then ur, lr, ll (AuScTurret::MakeScreen, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21052-21079).
    let size = match mesh_tris(m).next() {
        Some([ll, ul, ur]) if m.faces() == 1 && m.kind(0) == 2 => [distance(&ul, &ur), distance(&ll, &ul)],
        _ => [length(&[b.max[0] - b.min[0], b.max[1] - b.min[1], 0.0]), b.max[2] - b.min[2]],
    };
    Some(TurretScreen { at: mid(&b.min, &b.max), facing, size })
}

/// The gravity up at a place, of length 1.
fn up_at(d: &Arc<Design>, at: &Vec3) -> Result<Vec3, SohError> {
    let g = gravity_up_at(d, at)?;
    Ok(unit_div_over(&g, length(&g), 0.0).unwrap_or(Z))
}

/// How near the height of a posture counts as being at it, ft.
const AT_HEIGHT_FT: f64 = 0.5;

/// Turret `id` with its gunner so: SetTurretGunner, and setOperatorPlace of a turret.
pub fn gunner_placed(d: &Arc<Design>, id: PartId, g: &GunnerChange) -> Result<(Arc<Design>, ChangeEvent), SohError> {
    let what = format!("can't place the gunner of turret {id}");
    let h = held(d, id, &what)?;
    if g.on.is_some() && g.at.is_some() {
        return Err(no(&what, "on is a place on a floor and at the gunner's own; give one of them"));
    }
    let was = h.body.gunner_location;
    let (old, posture) = (GunnerPosture::stored(h.body), g.posture);
    let posture = posture.unwrap_or(old);
    let at = match (&g.on, &g.at) {
        (Some(on), _) => add_scaled(on, &up_at(d, on)?, posture.height()),
        (_, Some(at)) => *at,
        _ if posture.height() == old.height() => was,
        _ => {
            // From the seat to their feet or back, where they were at the old one's height over a floor.
            let up = up_at(d, &was)?;
            let over = height_above_floor(d, &was, flight_state(), Some(&up))?;
            if (over - old.height()).abs() < AT_HEIGHT_FT { add_scaled(&was, &up, posture.height() - over) } else { was }
        }
    };
    let up = up_at(d, &at)?;
    // The point a facing is stored as, a meter out and level.
    let toward = |dir: &Vec3| faced_point(&at, dir, &up).map_err(|why| no(&what, why));

    let now = h.shape(SCREEN).and_then(screen_of);
    let asked = g.screen.as_ref();
    let default_size = || default_quad_size_ft().get(&QuadFamily::Station).copied().unwrap_or([clearances::OPERATOR_DISTANCE_FT; 2]);
    let size = asked.and_then(|s| s.size).or(now.as_ref().map(|s| s.size)).unwrap_or_else(default_size);
    let placed = asked.and_then(|s| s.at);
    // A posture alone places nobody: a screen made for it would man the turret where it was made, inside its own housing.
    let asked_more = g.at.is_some() || g.facing.is_some() || g.screen.is_some() || g.posture.is_none();
    let (screen, facing) = if (g.on.is_some() || now.is_none() && asked_more) && placed.is_none() {
        // Before the gunner, who then faces it.
        let ahead = match &g.facing {
            Some(OperatorPlaceFacing::Point(dir)) => toward(dir)?,
            _ => {
                let faced = crew_spots(d, Some(id))?.into_iter().find(|s| s.kind == CrewSpotKind::Gunner).map(|s| s.facing);
                // Facing the bow leaves the gun as drawn. Where that is straight up or down, any way will do.
                faced.and_then(|f| toward(&f).ok()).map_or_else(|| toward(&unit_square_to(&Y, &up)), Ok)?
            }
        };
        let ahead = unit_div_or_x(&sub(&ahead, &at));
        let [far, rise] = posture.to_screen();
        let facing = asked.and_then(|s| s.facing).unwrap_or(scale(&ahead, -1.0));
        (Some(TurretScreen { at: add_scaled(&add_scaled(&at, &ahead, far), &up, rise), facing, size }), None)
    } else {
        let screen = asked.map(|s| {
            let middle = s.at.or(now.as_ref().map(|n| n.at)).unwrap_or(at);
            let facing = s.facing.or(now.as_ref().map(|n| n.facing)).unwrap_or(sub(&at, &middle));
            TurretScreen { at: middle, facing, size }
        });
        let facing = match &g.facing {
            Some(OperatorPlaceFacing::Point(dir)) => Some(toward(dir)?),
            Some(OperatorPlaceFacing::Screen) => None,
            // It moves with them, so they face the same way.
            None if same_point(&at, &was) => h.body.gunner_facing,
            None => h.body.gunner_facing.map(|f| add(&at, &sub(&f, &was))),
        };
        (screen, facing)
    };

    let mut meshes = h.states.meshes.to_vec();
    if let Some(s) = &screen {
        let Some(out) = unit_div_over(&s.facing, length(&s.facing), 0.0).filter(|v| v.iter().all(|x| x.is_finite())) else { return Err(no(&what, "the screen's facing has no direction")) };
        if !s.size.iter().all(|x| x.is_finite() && *x > 0.0) {
            return Err(no(&what, "the screen's size is a width and a height over 0"));
        }
        let top = unit_square_to(&up, &out);
        meshes = h.with_mesh(SCREEN, quad_face(&s.at, &top, &cross(&top, &out), s.size));
    }
    // The view draws a gunner screen only of a turret stored in that state, and then the frames too.
    let shown = now.is_none() && !meshes.iter().any(|m| FRAMES.contains(&m.state.0));
    let current = if shown && screen.is_some() { SCREEN } else { h.states.current };
    let position = GunnerPosture::ALL.iter().position(|p| *p == posture).unwrap_or(0) as u8;
    let gunner_position = if g.posture.is_some() { h.body.gunner_position & !0x07 | position } else { h.body.gunner_position };
    let design = h.put(d, current, meshes, &TurretBody { gunner_location: at, gunner_facing: facing, gunner_position, ..h.body.clone() })?;
    let told = told(d, &design, id, vec![]);
    Ok((design, told))
}

// ------------------------------------------------------------------ the points

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Barrel {
    pub muzzle: Vec3,
    /// Of length 1.
    pub dir: Vec3,
}

/// A turret's points, whole. Directions have length 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TurretPoints {
    pub base_pivot: Vec3,
    pub base_axis: Vec3,
    pub gun_pivot: Vec3,
    pub barrel: Barrel,
    /// None when there is no answer: the barrel runs along the base axis, and the user has to pick the line.
    pub gun_axis: Option<Vec3>,
    /// None for the muzzle.
    pub sight: Option<Vec3>,
}

/// Two directions whose sine is under this run along each other: a thousandth, as nobody sees less.
const ALONG: f64 = 1e-3;
/// Worked out or not: a gun axis this near to the one worked out is it, for the digits other programs drop.
const WORKED: f64 = 1e-4;

/// The gun axis Drydock works out: firing direction × base axis, which keeps the gunner's up on the base axis's side
/// (AuScTurret::TurretAimMatrix, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21424-21443). None where they run along each
/// other, or one is zero.
fn worked_axis(fires: &Vec3, base_axis: &Vec3) -> Option<Vec3> {
    let g = cross(fires, base_axis);
    // + 0, so that no 0 stays -0.
    unit_div_over(&g, length(&g), ALONG).map(|g| g.map(|x| x + 0.0))
}

/// `axis`, or the other way along where the gunner's up, -firing direction × gun axis, would be against the base axis.
fn upright(axis: &Vec3, fires: &Vec3, base_axis: &Vec3) -> Vec3 {
    if dot(&cross(axis, fires), base_axis) < -WORKED { axis.map(|x| 0.0 - x) } else { *axis }
}

fn is_along(axis: &Vec3, fires: &Vec3) -> bool {
    length(&cross(axis, fires)) < ALONG
}

fn direction(v: &Vec3, name: &str) -> Result<Vec3, SohError> {
    unit_div_over(v, length(v), 0.0).filter(|u| u.iter().all(|x| x.is_finite())).ok_or_else(|| SohError::new(format!("{name} has no direction")))
}

/// `now` with a change, by the one rule for the gun axis (TURRET.md, "The points"). For the edits, and for a drag that shows its marks
/// before anything is made.
pub fn changed_points(now: &TurretPoints, change: &PointsChange) -> Result<TurretPoints, SohError> {
    let barrel = change.barrel.as_ref();
    let base_axis = change.base_axis.map_or(Ok(now.base_axis), |v| direction(&v, "the line the base turns about"))?;
    let dir = barrel.and_then(|b| b.dir).map_or(Ok(now.barrel.dir), |v| direction(&v, "the barrel"))?;
    let worked = worked_axis(&dir, &base_axis);
    let gun_axis = match (&change.gun_axis, now.gun_axis) {
        (Some(Some(v)), _) => {
            let v = direction(v, "the line the gun tilts about")?;
            if is_along(&v, &dir) {
                return Err(SohError::new(ALONG_BARREL));
            }
            Some(upright(&v, &dir, &base_axis))
        }
        (Some(None), _) | (None, None) => worked,
        (None, Some(old)) if same_point(&base_axis, &now.base_axis) && same_point(&dir, &now.barrel.dir) => Some(old),
        (None, Some(old)) => {
            let was_worked = worked_axis(&now.barrel.dir, &now.base_axis).is_some_and(|w| distance(&w, &old) < WORKED);
            if was_worked || is_along(&old, &dir) { worked } else { Some(upright(&old, &dir, &base_axis)) }
        }
    };
    Ok(TurretPoints {
        base_pivot: change.base_pivot.unwrap_or(now.base_pivot),
        base_axis,
        gun_pivot: change.gun_pivot.unwrap_or(now.gun_pivot),
        barrel: Barrel { muzzle: barrel.and_then(|b| b.muzzle).unwrap_or(now.barrel.muzzle), dir },
        gun_axis,
        sight: change.sight.unwrap_or(now.sight),
    })
}

/// A stored turret's points. A direction it stores as zero, as the game makes a turret, stays zero, and such a gun axis is None.
fn points_of(b: &TurretBody) -> TurretPoints {
    TurretPoints {
        base_pivot: b.base_pivot,
        base_axis: unit_div_or_same(&b.base_axis),
        gun_pivot: b.gun_pivot,
        barrel: Barrel { muzzle: b.gun_emit_loc, dir: unit_div_or_same(&b.gun_emit_vec) },
        gun_axis: Some(unit_div_or_same(&b.gun_axis)).filter(|v| length(v) > 0.0),
        sight: b.gun_sight_loc,
    }
}

/// The fields with those points that differ from `now`, which are `b`'s own; every other byte stays.
fn with_points(b: &TurretBody, now: &TurretPoints, next: &TurretPoints) -> TurretBody {
    let pick = |a: Vec3, c: Vec3, stored: Vec3| if a == c { stored } else { c };
    TurretBody {
        base_pivot: next.base_pivot,
        base_axis: pick(now.base_axis, next.base_axis, b.base_axis),
        gun_pivot: next.gun_pivot,
        gun_emit_loc: next.barrel.muzzle,
        gun_emit_vec: pick(now.barrel.dir, next.barrel.dir, b.gun_emit_vec),
        gun_axis: if now.gun_axis == next.gun_axis { b.gun_axis } else { next.gun_axis.unwrap_or(b.gun_axis) },
        gun_sight_loc: next.sight,
        ..b.clone()
    }
}

// ------------------------------------------------------------------ what is proposed

/// Within 10 degrees of a ship's axis a barrel is meant to lie along it.
const SNAP_COS: f64 = 0.984_807_753;
/// Longer than this many times its thickness, a part is a barrel.
const LONG: f64 = 2.0;
/// The end of a barrel: the points within this share of its length.
const END_SHARE: f64 = 0.02;
/// How far apart gun and base may be and still meet, ft.
const MEET_FT: f64 = 0.1;

fn box_of_mesh(m: &Mesh) -> Bounds {
    box_of(m.shape.pos.view().iter()).unwrap_or(Bounds { min: [0.0; 3], max: [0.0; 3] })
}

/// The way a shape is long: the main axis of its surface, laid along a ship's axis it is near to. Of a shape that isn't long the
/// longest side of its box, and one along `up` only where it is twice the others.
fn long_way(m: &Mesh, up: &Vec3) -> Vec3 {
    let b = box_of_mesh(m);
    let side = |a: &Vec3| dot(&sub(&b.max, &b.min), a);
    // Forward first, so that it wins a tie.
    let mut start = Y;
    for a in [X, Z] {
        let must = if dot(&a, up).abs() > SNAP_COS { LONG } else { 1.0 };
        if side(&a) > side(&start) * must + 1e-6 {
            start = a;
        }
    }
    // The surface's second moments about its middle: of a triangle, area / 12 · (9 c cᵀ + Σ v vᵀ).
    let tris: Vec<(f64, [Vec3; 3])> = mesh_tris(m).map(|t| (length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))), t)).collect();
    let all: f64 = tris.iter().map(|x| x.0).sum();
    if !(all > 0.0) {
        return start;
    }
    let center = |t: &[Vec3; 3]| scale(&add(&add(&t[0], &t[1]), &t[2]), 1.0 / 3.0);
    let middle = tris.iter().fold([0.0; 3], |s, (a, t)| add_scaled(&s, &center(t), a / all));
    let spread = |v: &Vec3| {
        let one = |s: &Vec3, p: &Vec3, k: f64| add_scaled(s, p, k * dot(p, v));
        tris.iter().fold([0.0; 3], |s, (a, t)| {
            let s = one(&s, &sub(&center(t), &middle), 9.0 * a / all);
            t.iter().fold(s, |s, p| one(&s, &sub(p, &middle), a / all))
        })
    };
    let mut v = start;
    for _ in 0..64 {
        let next = spread(&v);
        let Some(next) = unit_div_over(&next, length(&next), 0.0) else { return start };
        v = next;
    }
    // Turned far from the box's own side it is no barrel's way, but that of a squat or odd shape.
    if dot(&v, &start).abs() < 0.6 {
        return start;
    }
    [X, Y, Z].into_iter().find(|a| dot(&v, a).abs() >= SNAP_COS).unwrap_or(v)
}

/// How many times as long as thick a shape is.
fn slimness(m: &Mesh) -> f64 {
    let way = long_way(m, &[0.0; 3]);
    let pos = m.shape.pos.view();
    let (lo, hi) = reach(m, &way);
    let b = box_of_mesh(m);
    let middle = mid(&b.min, &b.max);
    let thick = 2.0 * pos.iter().map(|p| length(&cross(&sub(p, &middle), &way))).fold(0.0, f64::max);
    if thick > 0.0 { (hi - lo) / thick } else { 0.0 }
}

/// From where to where a shape goes along a direction.
fn reach(m: &Mesh, way: &Vec3) -> (f64, f64) {
    m.shape.pos.view().iter().map(|p| dot(p, way)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)))
}

/// The middle height of the hull over and under a place, without parts `but`; of the whole hull where none is there. None for a ship
/// without a hull.
fn hull_middle(d: &Arc<Design>, at: &Vec3, but: &[PartId]) -> Option<f64> {
    let hulls: Vec<Arc<Part>> = live_parts(d).iter().filter(|p| p.ty == HULL && !but.contains(&p.id)).cloned().collect();
    let widen = |r: Option<[f64; 2]>, z: f64| Some(r.map_or([z; 2], |[lo, hi]| [lo.min(z), hi.max(z)]));
    let (mut here, mut whole) = (None, None);
    for m in hulls.iter().filter_map(part_faces_of) {
        let b = box_of_mesh(m);
        whole = widen(widen(whole, b.min[2]), b.max[2]);
        if (0..2).any(|k| at[k] < b.min[k] || at[k] > b.max[k]) {
            continue;
        }
        for [p, q, r] in mesh_tris(m) {
            let side = |a: &Vec3, b: &Vec3| (b[0] - a[0]) * (at[1] - a[1]) - (b[1] - a[1]) * (at[0] - a[0]);
            let w = [side(&q, &r), side(&r, &p), side(&p, &q)];
            let sum: f64 = w.iter().sum();
            if sum != 0.0 && (w.iter().all(|x| *x >= 0.0) || w.iter().all(|x| *x <= 0.0)) {
                here = widen(here, (w[0] * p[2] + w[1] * q[2] + w[2] * r[2]) / sum);
            }
        }
    }
    here.or(whole).map(|[lo, hi]| (lo + hi) / 2.0)
}

fn part_faces_of(p: &Arc<Part>) -> Option<&Arc<Mesh>> {
    part_faces(p).filter(|m| m.faces() > 0)
}

/// The points Drydock proposes for these shapes (TURRET.md, "What is proposed"). `but`: the parts they are made of, which are no hull to
/// stand on. `kept`: the points of a turret that has its base already, whose base stays as it is.
fn proposed(d: &Arc<Design>, but: &[PartId], base: &Mesh, gun: Option<&Arc<Mesh>>, kept: Option<&TurretPoints>) -> TurretPoints {
    let kept = kept.filter(|k| length(&k.base_axis) > 0.0);
    let around = box_of_mesh(if base.faces() > 0 { base } else { gun.map_or(base, |g| g) });
    let middle = mid(&around.min, &around.max);
    let base_pivot = kept.map_or(middle, |k| k.base_pivot);
    let base_axis = kept.map_or_else(
        || {
            let gun_z = gun.map(|g| box_of_mesh(g)).map(|b| (b.min[2] + b.max[2]) / 2.0);
            let hung = match (hull_middle(d, &middle, but), gun_z) {
                (Some(z), _) => middle[2] < z,
                (None, Some(z)) => z < middle[2],
                _ => false,
            };
            if hung { scale(&Z, -1.0).map(|x| x + 0.0) } else { Z }
        },
        |k| k.base_axis,
    );
    let Some(gun) = gun else {
        let muzzle = [middle[0], around.max[1], middle[2]];
        return TurretPoints { base_pivot, base_axis, gun_pivot: middle, barrel: Barrel { muzzle, dir: Y }, gun_axis: worked_axis(&Y, &base_axis), sight: None };
    };

    let mut dir = long_way(gun, &base_axis);
    // The middle of the end that lies that way.
    let end = |dir: &Vec3| {
        let (lo, hi) = reach(gun, dir);
        let near = hi - END_SHARE * (hi - lo);
        let b = box_of(gun.shape.pos.view().iter().filter(|p| dot(p, dir) >= near)).unwrap_or(around);
        let at = mid(&b.min, &b.max);
        add_scaled(&at, dir, hi - dot(&at, dir))
    };
    let from_axis = |p: &Vec3| length(&cross(&sub(p, &base_pivot), &base_axis));
    let back = scale(&dir, -1.0).map(|x| x + 0.0);
    let (fore, aft) = (end(&dir), end(&back));
    let more = from_axis(&aft) - from_axis(&fore);
    let slack = END_SHARE * distance(&fore, &aft);
    // As far out on both sides: forward, or up along the mount.
    if more > slack || more >= -slack && dot(&back, &add(&Y, &base_axis)) > dot(&dir, &add(&Y, &base_axis)) {
        dir = back;
    }
    let muzzle = end(&dir);
    let (lo, hi) = reach(gun, &dir);
    let g = box_of_mesh(gun);
    let both = Bounds { min: std::array::from_fn(|k| around.min[k].max(g.min[k]) - MEET_FT), max: std::array::from_fn(|k| around.max[k].min(g.max[k]) + MEET_FT) };
    let meet = (0..3).all(|k| both.min[k] <= both.max[k]).then(|| dot(&mid(&both.min, &both.max), &dir));
    let along = meet.map_or(lo, |x| x.clamp(lo, hi));
    TurretPoints { base_pivot, base_axis, gun_pivot: add_scaled(&muzzle, &dir, along - hi), barrel: Barrel { muzzle, dir }, gun_axis: worked_axis(&dir, &base_axis), sight: None }
}

/// Which of these parts are the gun: those longer than twice their thickness, or else the one farthest from the hull. One part at least
/// is left for the base.
fn guessed_gun(d: &Arc<Design>, ids: &[PartId]) -> Result<Vec<PartId>, SohError> {
    if ids.len() < 2 {
        return Ok(vec![]);
    }
    let mut each: Vec<(PartId, f64, f64)> = vec![];
    for id in ids {
        if let Some(m) = part_faces_of(find_part(d, *id)?) {
            let b = box_of_mesh(m);
            let middle = mid(&b.min, &b.max);
            each.push((*id, slimness(m), hull_middle(d, &middle, ids).map_or(middle[2], |z| (middle[2] - z).abs())));
        }
    }
    let slim: Vec<PartId> = each.iter().filter(|x| x.1 >= LONG).map(|x| x.0).collect();
    if !slim.is_empty() && slim.len() < ids.len() {
        return Ok(slim);
    }
    let of = |x: &(PartId, f64, f64)| if slim.is_empty() { x.2 } else { x.1 };
    Ok(each.iter().reduce(|a, b| if of(b) > of(a) { b } else { a }).map(|x| x.0).into_iter().collect())
}

// ------------------------------------------------------------------ the questions

named! {
    /// The ship's side nearest to a direction.
    pub enum Way {
        Forward = "forward",
        Aft = "aft",
        Port = "port",
        Starboard = "starboard",
        Up = "up",
        Down = "down",
    }
}

/// A picked part as makeTurret would take it.
#[derive(Clone)]
pub struct TurretPick {
    pub part: PartId,
    /// The panel lines and decals that go with it.
    pub lines: Vec<PartId>,
}

/// turretDefaults' answer: what the panel says and draws before Make.
#[derive(Clone)]
pub struct TurretDefaults {
    pub base: Vec<PartId>,
    pub gun: Vec<PartId>,
    /// Base, then gun.
    pub picks: Vec<TurretPick>,
    pub points: TurretPoints,
    /// The ship's hull volume now and after, as Finalize counts it; None where it can't be worked out.
    pub volume_before: Option<f64>,
    pub volume_after: Option<f64>,
    /// Those that are linked copies or kept symmetric, which ends.
    pub unlinked: Vec<PartId>,
}

/// What `makeTurret` would make of these parts. `gun`: those of them that are the gun; None to have it guessed.
pub fn turret_defaults(d: &Arc<Design>, c: &Arc<Companion>, ids: &[PartId], gun: Option<&[PartId]>) -> Result<TurretDefaults, SohError> {
    check_picked(d, c, ids, MAKE)?;
    if let Some(id) = gun.and_then(|g| g.iter().find(|id| !ids.contains(id))) {
        return Err(no(MAKE, format!("part {id} of the gun isn't among those selected")));
    }
    let named = gun.map_or_else(|| guessed_gun(d, ids), |g| Ok(g.to_vec()))?;
    let (gun, base): (Vec<PartId>, Vec<PartId>) = ids.iter().partition(|id| named.contains(id));
    if base.is_empty() {
        return Err(no(MAKE, "leave at least one part for the base"));
    }
    let picked = with_lines(d, c, &[&base[..], &gun].concat())?;
    let (base_mesh, gun_mesh) = two_meshes(&picked, base.len());
    let (without, _) = picked.taken_out(d)?;
    // A volume that can't be worked out is no reason to refuse the turret.
    let volume = |d: &Arc<Design>| hull_volume(d).ok().flatten();
    let volume_before = volume(d);
    // Only Hull parts count, so without one among them the second is the first: not worked out again.
    let mut hull = false;
    for id in ids {
        hull |= find_part(d, *id)?.ty == HULL;
    }
    Ok(TurretDefaults {
        points: proposed(d, ids, &base_mesh, gun_mesh.as_ref(), None),
        base,
        gun,
        picks: picked.parts.iter().map(|p| TurretPick { part: p.part, lines: p.lines.clone() }).collect(),
        volume_after: if hull { volume(&without) } else { volume_before },
        volume_before,
        unlinked: unlinked(c, ids),
    })
}

/// How many faces a piece has: None when the turret has no such state, 0 while it is out.
#[derive(Clone)]
pub struct TurretPieces {
    pub base: Option<u32>,
    pub gun: Option<u32>,
    pub screen: Option<u32>,
}

#[derive(Clone)]
pub struct TurretScreen {
    pub at: Vec3,
    pub facing: Vec3,
    /// Width and height, ft.
    pub size: [f64; 2],
}

#[derive(Clone)]
pub struct TurretGunner {
    pub at: Vec3,
    /// None without a screen: then the game gives nobody a place there.
    pub facing: Option<Vec3>,
    pub faces_screen: bool,
    pub posture: Option<String>,
}

/// Which way the gun points as drawn.
#[derive(Clone)]
pub struct TurretDrawn {
    pub dir: Vec3,
    pub way: Way,
}

/// Which way it points when somebody has sat down and looks straight ahead.
#[derive(Clone)]
pub struct TurretManned {
    /// The turn of the base, radians: turretPose at `{ turn, tilt: 0 }` shows it.
    pub turn: f64,
    pub dir: Vec3,
    pub way: Way,
}

#[derive(Clone)]
pub struct TurretFrames {
    pub count: u32,
    /// What the ship's size loses without them, in the game's count.
    pub bytes: f64,
}

#[derive(Clone)]
pub struct TurretInfo {
    pub points: TurretPoints,
    pub pieces: TurretPieces,
    pub gunner: TurretGunner,
    pub screen: Option<TurretScreen>,
    /// None where the points don't say (`facts.problem`).
    pub drawn: Option<TurretDrawn>,
    /// None as well without a gunner screen.
    pub manned: Option<TurretManned>,
    pub frames: TurretFrames,
    /// At the quality the companion has.
    pub facts: TurretFacts,
}

fn way_of(dir: &Vec3) -> Way {
    // Forward and aft first, so that they win a tie.
    let k = [1, 0, 2].into_iter().reduce(|a, b| if dir[b].abs() > dir[a].abs() + 1e-6 { b } else { a }).unwrap_or(1);
    match (k, dir[k] < 0.0) {
        (0, false) => Way::Starboard,
        (0, true) => Way::Port,
        (1, false) => Way::Forward,
        (1, true) => Way::Aft,
        (_, false) => Way::Up,
        (_, true) => Way::Down,
    }
}

/// The turn a turret's base has once somebody sits down: the heading of the gunner's frame (AuScTurret::OperatorStation,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21320-21374) by the game's own Euler angles, which is what the base is
/// turned by (DaSc::PositionTurret, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15335-15356). `up` has length 1.
fn manned_turn(at: &Vec3, facing: &Vec3, up: &Vec3) -> f64 {
    let x = unit_div_or_x(&cross(facing, up));
    let mut m = identity();
    for k in 0..3 {
        m[k * 4..k * 4 + 4].copy_from_slice(&[x[k], facing[k], up[k], at[k]]);
    }
    fround(rotation(&m)[2])
}

pub fn turret_info(d: &Arc<Design>, c: &Arc<Companion>, id: PartId) -> Result<TurretInfo, SohError> {
    let h = held(d, id, "can't read the turret")?;
    let faces = |s| h.mesh(s).map(|m| m.faces());
    let at = h.body.gunner_location;
    let facing = crew_spots(d, Some(id))?.into_iter().find(|s| s.kind == CrewSpotKind::Gunner).map(|s| s.facing);
    let points_so = points_problem(h.body).is_none();
    let fires = |turn: f64| muzzle_at(h.body, &Pose { turn, tilt: 0.0 }).dir;
    let manned = match &facing {
        Some(f) if points_so => {
            let turn = manned_turn(&at, f, &up_at(d, &at)?);
            let dir = fires(turn);
            Some(TurretManned { turn, dir, way: way_of(&dir) })
        }
        _ => None,
    };
    Ok(TurretInfo {
        points: points_of(h.body),
        pieces: TurretPieces { base: faces(BASE), gun: faces(GUN), screen: faces(SCREEN) },
        gunner: TurretGunner {
            at,
            facing,
            faces_screen: h.body.gunner_facing.is_none_or(|f| same_point(&f, &at)),
            posture: GunnerPosture::ALL.get(usize::from(h.body.gunner_position & 0x07)).map(|p| p.name().to_owned()),
        },
        screen: h.shape(SCREEN).and_then(screen_of),
        drawn: points_so.then(|| fires(0.0)).map(|dir| TurretDrawn { dir, way: way_of(&dir) }),
        manned,
        frames: frames_of(h.part)?,
        facts: turret_facts(d, id, quality_of(c))?,
    })
}

/// turretPose's answer: where the pieces are at a turn and tilt. `matrices[i]` turns the drawn faces from `starts[i]` on.
#[derive(Clone)]
pub struct TurretPose {
    pub starts: Vec<u32>,
    pub matrices: Vec<Mat4>,
    /// None where the points don't say (`TurretFacts::problem`).
    pub muzzle: Option<Muzzle>,
}

pub fn turret_pose(d: &Arc<Design>, id: PartId, at: &Pose) -> Result<TurretPose, SohError> {
    let h = held(d, id, "can't turn the turret")?;
    let [base, gun] = piece_matrices(h.body, at);
    let (mut starts, mut matrices, mut first) = (vec![], vec![], 0);
    // As the view joins them (render/scene.rs turret_faces): the base's and the gun's faces in the file's order, then its own pass.
    for m in h.states.meshes.iter().filter(|m| m.state == BASE || m.state == GUN) {
        starts.push(first);
        matrices.push(if m.state == BASE { base } else { gun });
        first += m.mesh.faces();
    }
    starts.push(first);
    matrices.push(identity());
    Ok(TurretPose { starts, matrices, muzzle: points_problem(h.body).is_none().then(|| muzzle_at(h.body, at)) })
}

/// A turret's base or gun that is there without faces, as one that is taken out is.
pub fn pieces_out(p: &Part) -> Vec<TurretShape> {
    let out = |s: StateId| state_mesh(p, s).is_some_and(|m| m.faces() == 0);
    [TurretShape::Base, TurretShape::Gun].into_iter().filter(|x| out(x.state())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::part_types::MESH;
    use crate::model::edit::Edit;
    use crate::model::mat4::scaling;
    use crate::model::testing::{design, near, part_bytes, plain, reread};
    use crate::model::transform::transform_turret;

    const DOME: PartId = PartId(1);
    const TUBE: PartId = PartId(2);
    /// The turret made of them.
    const TURRET_ID: PartId = PartId(3);

    fn boxed(id: PartId, lo: Vec3, hi: Vec3) -> Arc<Part> {
        Arc::new(plain(id.0, MESH, 0, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }))
    }
    /// A squat box, and a gun 6 ft long that begins in its middle and points forward.
    fn two_parts() -> State {
        State::new(design(vec![boxed(DOME, [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0]), boxed(TUBE, [-0.2, 0.0, 0.3], [0.2, 6.0, 0.7])]), Arc::default())
    }
    fn run(s: &State, op: impl Op + 'static) -> State {
        crate::model::edit::run(&Edit::internal(Arc::new(op)), s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state
    }
    fn points() -> PointsChange {
        PointsChange { base_pivot: None, base_axis: None, gun_pivot: None, barrel: None, gun_axis: None, sight: None }
    }
    fn gunner() -> GunnerChange {
        GunnerChange { on: None, at: None, facing: None, posture: None, screen: None }
    }
    fn info(s: &State) -> TurretInfo {
        turret_info(s.design(), s.companion(), s.design().parts.iter().find(|p| p.ty == TURRET).unwrap().id).unwrap()
    }
    fn made(points: PointsChange) -> State {
        let s = run(&two_parts(), MakeTurret { base: vec![DOME], opts: MakeTurretOpts { gun: Some(vec![TUBE]), points: Some(points), module: None } });
        assert!(s.design().parts.iter().map(|p| p.id).eq([TURRET_ID]));
        s
    }

    #[test]
    fn two_parts_are_told_apart_and_made_into_a_turret_that_reads_back() {
        let s = two_parts();
        let t = turret_defaults(s.design(), s.companion(), &[TUBE, DOME], None).unwrap();
        assert!(t.base == [DOME] && t.gun == [TUBE]);
        let p = t.points;
        assert!(near(&p.barrel.muzzle, &[0.0, 6.0, 0.5]) && p.barrel.dir == Y && p.base_axis == Z && p.gun_axis == Some(X));
        assert!(near(&p.gun_pivot, &[0.0, 0.5, 0.5]) && near(&p.base_pivot, &[0.0, 0.0, 0.5]));
        let s = made(points());
        let part = s.design().parts.held(TURRET_ID).unwrap();
        assert!(part_bytes(&reread(part)) == part_bytes(part));
        let i = info(&s);
        assert!(i.points == p && i.facts.module == Some(cid::ENERGY_WEAPON_TURRET_MODULE) && i.manned.is_none());
    }

    #[test]
    fn the_seat_turns_the_gun() {
        let down = Some(scale(&Z, -1.0));
        let aft = Some(BarrelChange { muzzle: None, dir: Some([0.0, -1.0, 0.0]) });
        for (change, seat, gun_axis, way) in [
            (points(), [-1.0, 0.0, 0.0], X, Way::Port),
            (PointsChange { base_axis: down, ..points() }, [-1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], Way::Starboard),
            (PointsChange { barrel: aft, ..points() }, [0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], Way::Forward),
        ] {
            let s = run(&made(change), SetTurretGunner { id: TURRET_ID, gunner: GunnerChange { on: Some([0.0, 0.0, -10.0]), facing: Some(OperatorPlaceFacing::Point(seat)), ..gunner() } });
            let i = info(&s);
            assert!(near(&i.points.gun_axis.unwrap(), &gun_axis), "{way:?}");
            let manned = i.manned.unwrap();
            assert_eq!(manned.way, way);
            let pose = turret_pose(s.design(), TURRET_ID, &Pose { turn: manned.turn, tilt: 0.0 }).unwrap();
            assert!(near(&pose.muzzle.unwrap().dir, &manned.dir) && pose.starts == [0, 6, 12]);
        }
    }

    #[test]
    fn the_gun_axis_follows_and_a_picked_line_stays() {
        let now = info(&made(points())).points;
        // On its side, and mirrored: the gunner's up stays on the base axis's side.
        let side = changed_points(&now, &PointsChange { base_axis: Some([-2.0, 0.0, 0.0]), ..points() }).unwrap();
        assert!(near(&side.gun_axis.unwrap(), &Z));
        let s = made(points());
        let other = transform_turret(s.design().parts.held(TURRET_ID).unwrap(), &scaling(&[-1.0, 1.0, 1.0])).unwrap();
        let m = points_of(decode_turret(&other).unwrap());
        assert!(near(&m.gun_axis.unwrap(), &worked_axis(&m.barrel.dir, &m.base_axis).unwrap()));
        // A picked line either way along is the same line, and stays when the barrel turns.
        let line = [-0.8, 0.0, 0.6];
        let picked = changed_points(&now, &PointsChange { gun_axis: Some(Some(line)), ..points() }).unwrap();
        assert!(near(&picked.gun_axis.unwrap(), &scale(&line, -1.0)));
        let up = PointsChange { barrel: Some(BarrelChange { muzzle: None, dir: Some([0.0, 1.0, 0.2]) }), ..points() };
        assert_eq!(changed_points(&picked, &up).unwrap().gun_axis, picked.gun_axis);
        assert!(changed_points(&now, &PointsChange { gun_axis: Some(Some(Y)), ..points() }).is_err());
        // Along the base axis there is no answer.
        let along = PointsChange { barrel: Some(BarrelChange { muzzle: None, dir: Some(Z) }), ..points() };
        assert_eq!(changed_points(&now, &along).unwrap().gun_axis, None);
    }

    #[test]
    fn a_gunner_moves_and_nothing_else_does() {
        let s = run(&made(points()), SetTurretGunner { id: TURRET_ID, gunner: GunnerChange { on: Some([0.0, 0.0, -10.0]), ..gunner() } });
        let i = info(&s);
        // Facing the bow, with the screen before them.
        let screen = i.screen.unwrap();
        assert!(near(&i.gunner.at, &[0.0, 0.0, -10.0 + clearances::OPERATOR_SEAT_HEIGHT_FT]) && i.gunner.faces_screen);
        assert!(screen.at[1] > i.gunner.at[1] + 2.0 && near(&screen.facing, &[0.0, -1.0, 0.0]));
        assert_eq!(i.manned.unwrap().way, Way::Forward);
        let to = [1.0, 0.0, -8.0];
        let t = run(&s, SetTurretGunner { id: TURRET_ID, gunner: GunnerChange { at: Some(to), ..gunner() } });
        let (a, b) = (s.design().parts.held(TURRET_ID).unwrap(), t.design().parts.held(TURRET_ID).unwrap());
        let (was, is) = (decode_turret(a).unwrap(), decode_turret(b).unwrap());
        assert_eq!(is, &TurretBody { gunner_location: to, ..was.clone() });
        let meshes = |p: &Arc<Part>| if let PartBody::State(s) = &p.body { s.meshes.clone() } else { panic!() };
        assert!(meshes(a).iter().zip(meshes(b).iter()).all(|(x, y)| Arc::ptr_eq(&x.mesh, &y.mesh)));
    }

    #[test]
    fn a_gun_goes_out_and_in_and_the_points_stay() {
        let s = made(points());
        let out = run(&s, TakeOutTurretPiece { id: TURRET_ID, piece: TurretShape::Gun });
        assert_eq!(info(&out).pieces.gun, Some(0));
        let part = out.design().parts.iter().find(|p| p.ty == MESH).unwrap().id;
        let back = run(&out, UseAsTurretPiece { id: TURRET_ID, piece: TurretShape::Gun, ids: vec![part] });
        let turret = |s: &State| part_bytes(s.design().parts.held(TURRET_ID).unwrap());
        assert!(turret(&back) == turret(&s) && back.design().parts.len() == 1);
    }
}
