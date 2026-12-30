// SPDX-License-Identifier: MIT
//! Preview's ops (preview/OUTLINE.md). An instance has at most one run, which lives beside the handles and isn't one: it is named by
//! a number, so that a late message about an earlier run finds nothing. The preview worker calls these, and Claude's
//! walk_crew in the instance of its session, which ends the run it began; the page never has a run in its instance.

use super::fight::{fight_out, quality, FightOut};
use super::game::{PictureAsk, PictureOut};
use super::ground::{tiles, world, GroundOut};
use super::{ops, On};
use crate::api::plain_in::{field, flag, list, map, word};
use crate::api::plain_out::{plain, Plain};
use crate::checks::volumes::{Allocation, VolumeKey};
use crate::companion::Text;
use crate::figure::skin3::figure_of;
use crate::figure::{FigureSet, Outfit, OutfitKind};
use crate::format::parts::PartId;
use crate::format::view::{num, object, text};
use crate::model::bodies::design_stop;
use crate::model::mat4::{identity, invert_affine, multiply, Mat4};
use crate::ops::Ops;
use crate::preview::asks::Where;
use crate::preview::body::{In, Pose};
use crate::preview::camera::{Camera, View, Views};
use crate::preview::character::Character;
use crate::preview::crew::list::{row, Doing, Row};
use crate::preview::crew::places::Work;
use crate::preview::crew::{Goal, Seen, Trouble};
use crate::preview::doors::Pressed;
use crate::preview::duty::{kept, Kept};
use crate::preview::fight::arms::Sort;
use crate::preview::figure::measures;
use crate::preview::lifts::Called;
use crate::preview::light::{lit_by, unseen};
use crate::preview::orders::{self, Arrives, Change, Lacks, Line, ShipOrder, UnitOrder, Word};
use crate::preview::outside::Setting;
use crate::preview::helm::{Shows, Steer};
use crate::preview::panels::hits::Pixel;
use crate::preview::panels::marks::{From as MarkFrom, Mark, What};
use crate::preview::panels::pictures::PICTURES;
use crate::preview::panels::{Hand, Kind};
use crate::preview::prompts::{Prompt, Said};
use crate::preview::recording;
use crate::preview::run::{Began, Choices, Entry, Frame, Run, NOT_YET};
use crate::preview::stations::{Cannot, Hands, Picture, Seat};
use crate::preview::flight::{Flying, Warns};
use crate::preview::wish::{Does, Held, KeySet, Wish};
use crate::preview::works::Undid;
use crate::preview::world::Goal as Bound;
use crate::render::library::body_picture;
use crate::vec3::{distance, Vec3};
use crate::wire::{SohError, Value};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "preview.enter" => enter,
        "preview.step" => step,
        "preview.tune" => tune,
        "preview.tunes" => tunes,
        "preview.choose" => choose,
        "preview.leave" => leave,
        "preview.play" => play,
        "preview.character" => character,
        "preview.crew" => crew,
        "preview.orders" => orders,
        "preview.order" => order,
        "preview.units" => units,
        "preview.ground" => ground,
        "preview.pictures" => pictures,
        "figure.make" => figure,
        "figure.archetype" => figure_archetype,
        "figure.picture" => figure_picture,
    );
}

/// The run and its number.
static RUN: Mutex<Option<(u32, Run)>> = Mutex::new(None);
/// The number of the last one, never given again.
static LAST: AtomicU32 = AtomicU32::new(0);

fn held() -> MutexGuard<'static, Option<(u32, Run)>> {
    RUN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something done in the run of this number, and the picture after it. The caller's mistake when it is over.
fn in_run(number: u32, f: impl FnOnce(&mut Run) -> Result<Frame, SohError>) -> Result<FrameOut, SohError> {
    Ok(asked_in(number, |run| Ok(((), f(run)?)))?.1)
}
/// The same with an answer besides the picture (fight.rs), and with an answer alone.
pub(super) fn asked_in<T>(number: u32, f: impl FnOnce(&mut Run) -> Result<(T, Frame), SohError>) -> Result<(T, FrameOut), SohError> {
    in_run_alone(number, |run| {
        let (out, frame) = f(run)?;
        Ok((out, shown(run, &frame)))
    })
}
pub(super) fn in_run_alone<T>(number: u32, f: impl FnOnce(&mut Run) -> Result<T, SohError>) -> Result<T, SohError> {
    let mut held = held();
    let Some((_, run)) = held.as_mut().filter(|(n, _)| *n == number) else { return Err(SohError::arg(format!("there is no run {number}"))) };
    f(run)
}

crate::api::plain_out::plain_names!(Setting, View, Pose, KeySet, Outfit, Kind);

pub struct ChoicesIn {
    pub setting: Setting,
    pub power_on: bool,
    pub view: View,
    /// first's distance and angle, third's, and the height from above (`camera::Views`); null for the game's own.
    pub views: Option<Arc<[f64]>>,
    /// The user's own character, as `CharacterOut.body` has it; None walks in the default human's body.
    pub body: Option<String>,
    pub keys: KeySet,
    pub starlight: Option<f64>,
}
pub struct EnterAsk {
    pub on: On,
    pub choices: ChoicesIn,
    /// The quality it flies at; null for the design's minimum.
    pub quality: Option<u32>,
    pub eye: Vec3,
    pub toward: Vec3,
    pub looked_at: Option<Vec3>,
    pub aboard: bool,
}
/// `began`: 'here', 'outside', 'lookedInto', 'station' or 'firstRoom'; `began_part` for the last two.
pub struct Entered {
    pub run: u32,
    pub began: String,
    pub began_part: Option<PartId>,
    pub dropped: Vec<PartId>,
    /// The room whose light falls on each part's faces: ids, and by the same place the room's place in `rooms`.
    pub lit_parts: Arc<[u32]>,
    pub lit_rooms: Arc<[u32]>,
    pub rooms: Vec<Text>,
    /// Every stop of every lift, and where the car is there.
    pub lift_cars: Vec<LiftCar>,
    /// No hull yet: the rooms hold them (`ShipAsks.bare`).
    pub no_hull: bool,
    /// `preview::run::NOT_YET`'s names.
    pub not_yet: Vec<String>,
    pub frame: FrameOut,
}
/// `place`: 16 numbers, row by row.
pub struct LiftCar {
    pub lift: PartId,
    pub stop: Text,
    pub place: Arc<[f64]>,
}
/// `held`: one a tick, its bits as recording.rs has them (PREVIEW_HELD in ops.ts). `turn` and `look`: one a tick. `does`: what is pressed before the first of them, each
/// `{ kind, part?, stop?, brighter? }`, kind by the words of recording.rs and 'lights'.
pub struct StepAsk {
    pub run: u32,
    pub held: Arc<[u32]>,
    pub turn: Arc<[i32]>,
    pub look: Arc<[i32]>,
    pub does: Value,
    /// `PreviewHands` of ops.ts; null for one who walks.
    pub hands: Value,
}
/// `run::Frame`. `camera` and `camera_before`: 16 numbers each, then the near plane. `rooms`: r, g, b and 1 for no sun, four a room, in `Entered.rooms`' order.
/// `light`: x, y, z, r, g, b (0 to 1), kq, kl, the way it shines (3), and the cosines of where its cone is full and where it ends.
pub struct FrameOut {
    pub now: f64,
    /// Where the ship is, which isn't always what was asked for (`Said::NoGround`).
    pub setting: Setting,
    pub camera: Arc<[f64]>,
    pub camera_before: Arc<[f64]>,
    /// The body's matrix, for third person.
    pub body: Arc<[f64]>,
    pub pose: Pose,
    pub room: Option<Text>,
    /// 'ship' or 'world'.
    pub parent: String,
    pub gravity: bool,
    pub power: bool,
    pub stamina: u32,
    pub stamina_max: u32,
    pub doors: Arc<[u32]>,
    pub door_states: Arc<[u32]>,
    pub lifts: Arc<[u32]>,
    pub lift_stops: Vec<Text>,
    pub gear: Arc<[u32]>,
    pub gear_states: Arc<[u32]>,
    /// None for a ship without gear.
    pub gear_down: Option<bool>,
    /// The ground's height in the ship's frame, which changes as the ship rises or falls on its gear.
    pub ground: Option<f64>,
    pub flying: FlyingOut,
    /// `PreviewWorld` of ops.ts, in the first frame and after another start.
    pub world: Option<Value>,
    pub rooms: Option<Arc<[f64]>>,
    pub light: Option<Arc<[f64]>>,
    /// `run::Frame::crew`, and `you` with one person in it.
    pub crew: Vec<PeopleOut>,
    pub you: Option<PeopleOut>,
    /// `PreviewPerson` of ops.ts, the one in the crosshair.
    pub person: Option<Value>,
    pub stations: StationsOut,
    /// `PreviewFight` of ops.ts; None while nothing of it is new.
    pub fight: Option<FightOut>,
    /// `PreviewPrompt` and `PreviewSaid` of ops.ts.
    pub prompts: Vec<Value>,
    pub said: Vec<Value>,
    /// `PreviewLine` of ops.ts: what the crew have said since the last frame.
    pub told: Vec<Value>,
    /// `PreviewArrives` of ops.ts, while there is a waypoint.
    pub arrives: Option<Value>,
}
/// `stations::Picture`. `seat`, `marks` and `shows` as ops.ts has them. `turrets`: ids, and by the same place turn and tilt, two
/// each. `stopped`: the part a shot of the user's turret would hit.
pub struct StationsOut {
    pub seat: Option<Value>,
    pub panel: Option<PanelOut>,
    pub lower: Option<PanelOut>,
    pub mission: Option<PanelOut>,
    /// `lower::Reading`, three numbers each: the display, its column and its row.
    pub readings: Option<Arc<[u32]>>,
    pub over: Option<u32>,
    pub marks: Vec<Value>,
    pub turrets: Arc<[u32]>,
    pub turret_poses: Arc<[f64]>,
    pub shows: Option<Value>,
    pub stopped: Option<PartId>,
}
/// `flight::Flying`. `ship` and `ship_before`: 16 numbers each, row by row, from the ship's frame to the world's. `speed` in ft/s in the ship's frame. `warns`: 'tooFast', 'damaged', 'disintegrated' or 'buckling'.
pub struct FlyingOut {
    pub ship: Arc<[f64]>,
    pub ship_before: Arc<[f64]>,
    pub speed: Arc<[f64]>,
    pub specks: f64,
    pub tunnel: f64,
    pub tunnel_turn: f64,
    pub trail: bool,
    pub stress: f64,
    pub heat: f64,
    pub hits: u32,
    pub warns: Option<String>,
    pub held: bool,
    pub moored: bool,
    pub on_hold: bool,
}
/// `World::ground_for`: `eye` in the world's frame, `have` the keys of the tiles the page still holds, `most` how many new ones at most.
pub struct GroundAsk {
    pub run: u32,
    pub eye: Vec3,
    pub have: Arc<[u32]>,
    pub most: u32,
}
/// A picture that changed: `w` x `h` x RGBA, top row first. `kind`: whose; None for the lower display and the mission screen. Every station of the kind shows it.
pub struct PanelOut {
    pub kind: Option<Kind>,
    pub w: u32,
    pub h: u32,
    pub px: Arc<[u8]>,
}
/// People at one moment, always in the same order. `at`: 16 numbers each, row by row. `bones`: `figure::BONES` of 12 each. `rooms`: by the place in `Entered.rooms`, -1 for none. `wears`: 0 the
/// suit, 1 a uniform. `jumped`: 1 for one who was put here, with nothing drawn between this and the moment before.
/// `at` is in the ship's frame as it lay at `now`, which `ship` has as in `FlyingOut`; one with `outside` 1 stands in the world and is drawn between two moments there.
pub struct PeopleOut {
    pub now: f64,
    pub ship: Arc<[f64]>,
    pub outside: Arc<[u32]>,
    pub at: Arc<[f64]>,
    pub bones: Arc<[f32]>,
    pub rooms: Arc<[i32]>,
    pub wears: Arc<[u32]>,
    pub jumped: Arc<[u32]>,
}
pub struct CrewAsk {
    pub run: u32,
}
/// `rows`: `PreviewPerson` of ops.ts, in berth order. `undid`: `PreviewUndid`, what they set back that the user had set, the latest last.
/// `kept`: `PreviewKept`, why some of them don't do their duty now.
pub struct CrewOut {
    pub now: f64,
    pub rows: Vec<Value>,
    pub undid: Vec<Value>,
    pub kept: Vec<Value>,
}
/// The mission and what one can order. `orders`: `PreviewListed` of ops.ts, the one that stands first. `system`: the star whose system the ship belongs to. `stars` and `globes`: how far each is, ft, to its middle, by the places in `PreviewWorld`.
/// `rooms`: where Go To Room goes. `lacks`: `orders::Lacks` by name.
pub struct OrdersOut {
    pub now: f64,
    pub active: bool,
    pub orders: Vec<Value>,
    pub con: Option<u32>,
    pub lacks: Vec<String>,
    pub system: u32,
    pub stars: Vec<f64>,
    pub globes: Vec<f64>,
    pub rooms: Vec<Text>,
    /// An enemy with a crew can be had (`fight::ENEMY`), and so the order to attack.
    pub enemies: bool,
}
/// `change`: `PreviewChange` of ops.ts.
pub struct OrderAsk {
    pub run: u32,
    pub change: Value,
}
/// `who`: by the places of `preview.crew`'s rows. `order`: `PreviewUnitOrder` of ops.ts.
pub struct UnitsAsk {
    pub run: u32,
    pub who: Vec<u32>,
    pub order: Value,
}
/// `body` as in `ChoicesIn`. It needs no run, and is asked where the files of assets/bodies can be read: in the document worker.
pub struct FigureAsk {
    pub body: Option<String>,
    pub outfit: Outfit,
}
pub struct FigureOut {
    pub skins: Vec<SkinOut>,
}
/// API 1.3 multi-archetype request: arbitrary `(speciesKey, body, outfitKind 0..=4)`.
pub struct ArchetypeAsk {
    pub species_key: Option<String>,
    pub body: Option<String>,
    pub outfit_kind: u32,
}
pub struct ArchetypeOut {
    pub species_key: String,
    pub outfit_kind: u32,
    pub skin_type: u32,
    pub skin_family: u32,
    pub mapped_from_dna4: bool,
    pub mask: String,
    pub skins: Vec<SkinOut>,
    /// `figure::BONES` (61) row-major `3x4` rest bone matrices (`61 * 12 = 732` floats).
    pub rest_bones: Arc<[f32]>,
    /// Standing waist height above sole of foot (`ft`), already applied to `rest_bones[b][11]`.
    pub hip_height: f64,
    /// Standing-pose joint pivots (`61 * 3 = 183` floats) in floor-origin actor space.
    pub joint_pivots: Arc<[f32]>,
    pub torso_back: u32,
    pub torso_waist: u32,
    pub neck_count: u32,
    pub head_count: u32,
    pub leg_pairs: u32,
    pub arm_pairs: u32,
    pub has_wings: bool,
    pub has_arms: bool,
    pub tail_count: u32,
    pub body_carriage: u32,
    pub shelled: bool,
    pub walks_on_hands: bool,
    pub torso_thick: f64,
    pub back_up_rad: f64,
    pub is_upright_biped: bool,
    pub native_pose_frames: u32,
    /// Flat native `DpBody` pose bank (`[walk, run, sit, crouch, prone]` × `native_pose_frames` × `61` × `12`). Empty for upright bipeds.
    pub native_poses: Arc<[f32]>,
    /// Rest-frame head center pivot (`skel.rest().head`), 3 floats.
    pub head_pivot: Arc<[f32]>,
    /// Rest-frame base of neck pivot (`skel.rest().foot_of_neck`), 3 floats.
    pub foot_of_neck: Arc<[f32]>,
    /// Whether the skeleton has neck joints (`skel.rest().neck > 0`).
    pub has_neck: bool,
}
/// `figure::Skin`, its lists laid flat.
pub struct SkinOut {
    pub pos: Arc<[f32]>,
    pub normal: Arc<[f32]>,
    pub uv: Arc<[f32]>,
    pub shine: Arc<[f32]>,
    pub top: Arc<[f32]>,
    pub bone: Arc<[u8]>,
    pub weight: Arc<[f32]>,
    pub faces: Arc<[u32]>,
    pub skin: Option<String>,
    pub clothes: Option<String>,
    pub clothes_offset_wear: Arc<[f32]>,
    pub skin_offset: Arc<[f32]>,
    pub glow: Arc<[f32]>,
    pub see_through: bool,
    pub material_tag: String,
}
/// `volumes`: `Allocation` of the api, all the design has. `quality` as in `EnterAsk`.
pub struct TuneAsk {
    pub run: u32,
    pub volumes: Vec<VolumeIn>,
    pub quality: u32,
}
pub struct VolumeIn {
    pub key: String,
    pub m3: f64,
}
pub struct TunesAsk {
    pub was: On,
    pub now: On,
}
/// `again`: the setting was chosen, so the ship goes to that start even if it is the one it left; null is no.
pub struct ChooseAsk {
    pub run: u32,
    pub choices: ChoicesIn,
    pub again: Option<bool>,
}
pub struct LeaveAsk {
    pub run: u32,
}
/// A recorded walk played in the run from where it is, all at once: what Claude's walk through a ship comes to, and a test's. `every`: a `saw` line each
/// so many ticks. The answer is a recording again.
pub struct PlayAsk {
    pub run: u32,
    pub walk: String,
    pub every: u32,
}
pub struct Played {
    pub walk: String,
    pub said: Vec<Value>,
    pub frame: FrameOut,
}
/// A character file of the game's (.chr), read and not kept.
pub struct CharacterAsk {
    pub file: Arc<[u8]>,
}
/// `body`: the file as hex digits, for `ChoicesIn`. `eye_ft`: over the floor, standing, as the game's character screen says it. In the suit that one wears in Preview it is some more.
/// `middle_ft`: its middle over the floor, standing, the higher of bare and in the suit: the place that the game tests for gravity.
pub struct CharacterOut {
    pub body: String,
    pub eye_ft: f64,
    pub middle_ft: f64,
    /// It has wings to fly with, which Preview doesn't let it.
    pub flies: bool,
}
plain! {
    CharacterAsk { file }
    CharacterOut { body, eye_ft, middle_ft, flies }
    ChoicesIn { setting, power_on, view, views, body, keys, starlight }
    EnterAsk { on, choices, quality, eye, toward, looked_at, aboard }
    Entered { run, began, began_part, dropped, lit_parts, lit_rooms, rooms, lift_cars, no_hull, not_yet, frame }
    LiftCar { lift, stop, place }
    TuneAsk { run, volumes, quality }
    VolumeIn { key, m3 }
    TunesAsk { was, now }
    StepAsk { run, held, turn, look, does, hands }
    FrameOut { now, setting, camera, camera_before, body, pose, room, parent, gravity, power, stamina, stamina_max, doors, door_states, lifts, lift_stops, gear, gear_states, gear_down, ground, flying, world, rooms, light, crew, you, person, stations, fight, prompts, said, told, arrives }
    FlyingOut { ship, ship_before, speed, specks, tunnel, tunnel_turn, trail, stress, heat, hits, warns, held, moored, on_hold }
    GroundAsk { run, eye, have, most }
    StationsOut { seat, panel, lower, mission, readings, over, marks, turrets, turret_poses, shows, stopped }
    PanelOut { kind, w, h, px }
    PeopleOut { now, ship, outside, at, bones, rooms, wears, jumped }
    CrewAsk { run }
    CrewOut { now, rows, undid, kept }
    OrdersOut { now, active, orders, con, lacks, system, stars, globes, rooms, enemies }
    OrderAsk { run, change }
    UnitsAsk { run, who, order }
    FigureAsk { body, outfit }
    FigureOut { skins }
    ArchetypeAsk { species_key, body, outfit_kind }
    ArchetypeOut { species_key, outfit_kind, skin_type, skin_family, mapped_from_dna4, mask, skins, rest_bones, hip_height, joint_pivots, torso_back, torso_waist, neck_count, head_count, leg_pairs, arm_pairs, has_wings, has_arms, tail_count, body_carriage, shelled, walks_on_hands, torso_thick, back_up_rad, is_upright_biped, native_pose_frames, native_poses, head_pivot, foot_of_neck, has_neck }
    SkinOut { pos, normal, uv, shine, top, bone, weight, faces, skin, clothes, clothes_offset_wear, skin_offset, glow, see_through, material_tag }
    ChooseAsk { run, choices, again }
    LeaveAsk { run }
    PlayAsk { run, walk, every }
    Played { walk, said, frame }
}

fn enter(a: EnterAsk) -> Result<Entered, SohError> {
    // One at a time: the last one goes before the next is made, so there are never two copies in memory.
    *held() = None;
    let entry = Entry { eye: a.eye, toward: a.toward, looked_at: a.looked_at, aboard: a.aboard };
    let (mut run, began, frame) = Run::enter_at(a.on.0.design(), a.on.0.companion(), quality(a.quality)?, choices(&a.choices)?, &entry)?;
    let (began, began_part) = match began {
        Began::Here => ("here", None),
        Began::Outside => ("outside", None),
        Began::LookedInto => ("lookedInto", None),
        Began::AtStation(p) => ("station", Some(p)),
        Began::FirstRoom(p) => ("firstRoom", Some(p)),
    };
    let rooms: Vec<Text> = frame.rooms.iter().flatten().map(|r| r.room.clone()).collect();
    let (lit_parts, lit_rooms): (Vec<u32>, Vec<u32>) =
        lit_by(&run.own.copy.design)?.iter().filter_map(|(p, room)| Some((u32::from(p.0), rooms.iter().position(|r| r == room)? as u32))).unzip();
    // What the page hides: parts the running ship hasn't got, and those it has and the game never draws.
    let mut dropped = run.own.copy.dropped.clone();
    dropped.extend(unseen(&run.own.copy.design)?);
    // The ship's drawing has a car at the stop the design stores (model/bodies.rs `in_ship`): from there to each stop.
    let mut lift_cars = vec![];
    for l in &run.own.ship.lifts {
        let drawn = run.own.copy.design.parts.held(l.id).map_or_else(identity, |p| design_stop(p));
        let back = invert_affine(&drawn)?;
        lift_cars.extend(l.stops.iter().map(|s| LiftCar { lift: l.id, stop: s.name.clone(), place: multiply(&s.place, &back).iter().copied().collect() }));
    }
    let frame = shown(&mut run, &frame);
    let no_hull = run.own.asks.bare;
    let number = LAST.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    *held() = Some((number, run));
    Ok(Entered {
        run: number,
        began: began.to_owned(),
        began_part,
        dropped,
        lit_parts: lit_parts.into(),
        lit_rooms: lit_rooms.into(),
        rooms,
        lift_cars,
        no_hull,
        not_yet: NOT_YET.iter().map(|(name, _)| (*name).to_owned()).collect(),
        frame,
    })
}
fn step(a: StepAsk) -> Result<FrameOut, SohError> {
    let ticks = a.held.len();
    if a.turn.len() != ticks || a.look.len() != ticks {
        return Err(SohError::arg("preview.step takes held, turn and look of one length, one a tick"));
    }
    let mut does = does_of(&a.does)?;
    if ticks == 0 && !does.is_empty() {
        return Err(SohError::arg("preview.step takes what is pressed with the tick it comes in"));
    }
    let wishes: Vec<Wish> = (0..ticks).map(|i| Wish { held: Held::of_bits(a.held[i]), turn: a.turn[i], look: a.look[i], does: std::mem::take(&mut does) }).collect();
    let hands = hands_of(&a.hands)?;
    in_run(a.run, |run| run.step_with(&wishes, &hands))
}
fn tune(a: TuneAsk) -> Result<FrameOut, SohError> {
    let q = quality(Some(a.quality))?;
    let volumes = a.volumes.iter().map(|v| match VolumeKey::from_text(&v.key) {
        Some(key) if v.m3.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&v.m3) => Ok(Allocation { key, m3: v.m3 }),
        _ => Err(SohError::arg("a volume is a key like 'armor' or 'bay:263' and whole cubic meters from 0")),
    });
    let volumes = volumes.collect::<Result<Vec<_>, _>>()?;
    in_run(a.run, |run| {
        run.tune(&volumes, q)?;
        run.step(&[])
    })
}
fn tunes(a: TunesAsk) -> Result<bool, SohError> {
    crate::preview::tune::tunes(a.was.0.design(), a.now.0.design())
}
fn choose(a: ChooseAsk) -> Result<FrameOut, SohError> {
    let choices = choices(&a.choices)?;
    in_run(a.run, |run| run.choose(choices, a.again == Some(true)))
}
/// Drops the run. One that isn't there is no fault.
fn leave(a: LeaveAsk) -> Result<(), SohError> {
    let mut held = held();
    if held.as_ref().is_some_and(|(n, _)| *n == a.run) {
        *held = None;
    }
    Ok(())
}
fn play(a: PlayAsk) -> Result<Played, SohError> {
    let walk = recording::read(&a.walk)?;
    let mut held = held();
    let Some((_, run)) = held.as_mut().filter(|(n, _)| *n == a.run) else { return Err(SohError::arg(format!("there is no run {}", a.run))) };
    let walked = recording::play(&walk, run, a.every)?;
    let frame = run.step(&[])?;
    Ok(Played { walk: recording::write(&walked), said: frame.said.iter().map(|s| said(run, s)).collect(), frame: shown(run, &frame) })
}

// ------------------------------------------------------------------ in and out

fn choices(c: &ChoicesIn) -> Result<Choices, SohError> {
    let body = character_of(c.body.as_deref())?;
    let views = match c.views.as_deref() {
        None => Views::default(),
        Some([a, b, c, d, e]) => Views { first: [*a as f32, *b as f32], third: [*c as f32, *d as f32], above: *e as f32 }.held(),
        Some(_) => return Err(SohError::arg("the views are five numbers")),
    };
    Ok(Choices { setting: c.setting, power_on: c.power_on, view: c.view, views, body, keys: c.keys, starlight: c.starlight.map(|s| s as f32) })
}

fn character_of(body: Option<&str>) -> Result<Character, SohError> {
    body.map_or(Ok(Character::DEFAULT_HUMAN), |b| Character::of_chr(&of_hex(b)?))
}

fn skin_out(s: &crate::figure::Skin) -> SkinOut {
    SkinOut {
        pos: s.pos.concat().into(),
        normal: s.normal.concat().into(),
        uv: s.uv.concat().into(),
        shine: s.shine.clone().into(),
        top: s.top.clone().into(),
        bone: s.bone.concat().into(),
        weight: s.weight.concat().into(),
        faces: s.faces.concat().into(),
        skin: s.look.skin.clone(),
        clothes: s.look.clothes.clone(),
        clothes_offset_wear: s.look.clothes_offset_wear.into(),
        skin_offset: s.look.skin_offset.into(),
        glow: s.look.glow.into(),
        see_through: s.look.see_through,
        material_tag: s.material_tag.clone(),
    }
}

fn figure(a: FigureAsk) -> Result<FigureOut, SohError> {
    let f = figure_of(&character_of(a.body.as_deref())?, a.outfit)?;
    Ok(FigureOut { skins: f.skins.iter().map(skin_out).collect() })
}

fn figure_archetype(a: ArchetypeAsk) -> Result<ArchetypeOut, SohError> {
    let outfit = OutfitKind::from_api_code(a.outfit_kind)
        .ok_or_else(|| SohError::arg(format!("figure.archetype expects outfitKind 0..=4, got {}", a.outfit_kind)))?;
    let body_bytes = match a.body.as_deref() {
        Some(hex) if !hex.is_empty() => Some(of_hex(hex)?),
        _ => None,
    };
    let species_key = a.species_key.as_deref().filter(|s| !s.is_empty()).unwrap_or("human");
    let mut set = FigureSet::new();
    let entry = set.insert_or_get(species_key, body_bytes.as_deref(), outfit)?;
    Ok(ArchetypeOut {
        species_key: entry.key.species_key.clone(),
        outfit_kind: outfit.api_code(),
        skin_type: u32::from(entry.skin_type),
        skin_family: u32::from(entry.skin_family),
        mapped_from_dna4: entry.mapped_from_dna4,
        mask: outfit.mask_file().to_owned(),
        skins: entry.figure.skins.iter().map(skin_out).collect(),
        rest_bones: entry.rest_bones.iter().flatten().copied().collect(),
        hip_height: f64::from(entry.hip_height),
        joint_pivots: entry.joint_pivots.iter().flatten().copied().collect(),
        torso_back: u32::from(entry.torso_back),
        torso_waist: u32::from(entry.torso_waist),
        neck_count: u32::from(entry.neck_count),
        head_count: u32::from(entry.head_count),
        leg_pairs: u32::from(entry.leg_pairs),
        arm_pairs: u32::from(entry.arm_pairs),
        has_wings: entry.has_wings,
        has_arms: entry.has_arms,
        tail_count: u32::from(entry.tail_count),
        body_carriage: u32::from(entry.body_carriage),
        shelled: entry.shelled,
        walks_on_hands: entry.walks_on_hands,
        torso_thick: f64::from(entry.torso_thick),
        back_up_rad: f64::from(entry.back_up_rad),
        is_upright_biped: entry.is_upright_biped,
        native_pose_frames: entry.native_pose_frames,
        native_poses: entry.native_poses.iter().copied().collect(),
        head_pivot: entry.head_pivot.into(),
        foot_of_neck: entry.foot_of_neck.into(),
        has_neck: entry.has_neck,
    })
}

/// A picture `SkinLook` names, from assets/bodies: repeating, with no mip levels (OpenShoresMain@063e763 src/lib/graphics/augleffects.h:939-940).
fn figure_picture(a: PictureAsk) -> Result<Option<PictureOut>, SohError> {
    Ok(body_picture(&a.file).map(|t| PictureOut { w: t.w, h: t.h, px: t.px.clone(), repeat: !(t.clamp_u || t.clamp_v), mipmaps: !t.no_mips }))
}

fn crew(a: CrewAsk) -> Result<CrewOut, SohError> {
    let held = held();
    let Some((_, run)) = held.as_ref().filter(|(n, _)| *n == a.run) else { return Err(SohError::arg(format!("there is no run {}", a.run))) };
    Ok(CrewOut { now: run.now as f64, rows: run.own.crew.people.iter().enumerate().map(|(i, p)| person(&row(i, p))).collect(), undid: run.own.ship.works.undone.iter().map(undid).collect(), kept: kept(&run.own.ship, &run.own.crew.places, &run.own.crew.people).iter().map(kept_out).collect() })
}

fn orders(a: CrewAsk) -> Result<OrdersOut, SohError> {
    in_run_alone(a.run, orders_of)
}
fn orders_of(run: &mut Run) -> Result<OrdersOut, SohError> {
    let crew = &run.own.crew;
    orders::keep_up(&mut run.own.ship, &run.own.outside);
    let mut lacks = orders::lacks(&run.own.ship, &run.own.outside, &crew.places, &crew.people, run.you.body.parent == In::Ship)?;
    lacks.extend(orders::attack_lacks(&run.own.ship, &run.own.outside.world, run.other.as_ref().filter(|o| !o.is_gone()).map(|o| o.lies().place)));
    let (m, w, at) = (&run.own.ship.works.mission, &run.own.outside.world, &run.own.outside.lies.place);
    let listed = |l: &orders::Listed| object([("id", num(f64::from(l.id))), ("order", ship_order(&l.order))]);
    Ok(OrdersOut {
        now: run.now as f64,
        active: m.active,
        orders: m.orders.iter().map(listed).collect(),
        con: m.con.map(|who| who as u32),
        lacks: lacks.into_iter().map(Lacks::name).map(str::to_owned).collect(),
        system: orders::belongs(&run.own.ship, &run.own.outside) as u32,
        stars: w.stars.iter().map(|s| distance(&s.middle, at)).collect(),
        globes: w.globes.iter().map(|g| distance(&g.middle, at)).collect(),
        rooms: crew.places.room_names(),
        enemies: crate::preview::fight::ENEMY,
    })
}
fn order(a: OrderAsk) -> Result<OrdersOut, SohError> {
    let change = change_of(&a.change)?;
    in_run_alone(a.run, |run| {
        orders::change(&mut run.own.ship, &run.own.outside, &run.own.crew, &change, run.now)?;
        orders_of(run)
    })
}
fn units(a: UnitsAsk) -> Result<(), SohError> {
    let m = map(&a.order)?;
    let order = match word(field(m, "kind"))? {
        "stations" => UnitOrder::Stations,
        "goToRoom" => UnitOrder::GoToRoom(Text::read(field(m, "room"))?),
        "stay" => UnitOrder::Stay,
        "takeCon" => UnitOrder::TakeCon,
        "releaseCon" => UnitOrder::ReleaseCon,
        other => return Err(SohError::arg(format!("preview.units knows no order called {other}"))),
    };
    in_run_alone(a.run, |run| {
        let who: Vec<usize> = a.who.iter().map(|n| *n as usize).collect();
        if who.iter().any(|n| *n >= run.own.crew.people.len()) {
            return Err(SohError::arg("preview.units takes people there are"));
        }
        orders::order_units(&mut run.own.ship, &run.own.outside, &mut run.own.crew, &who, &order, run.now)
    })
}

/// `PreviewShipOrder` of ops.ts, both ways. An order to a star or a globe there isn't is the caller's mistake.
fn ship_order(o: &ShipOrder) -> Value {
    let to = |kind: &str, k: usize| object([("kind", text(kind)), ("to", num(k as f64))]);
    match o {
        ShipOrder::TravelDirect(k) => to("travelDirect", *k),
        ShipOrder::Orbit(k) => to("orbit", *k),
        ShipOrder::LandOn(k) => to("landOn", *k),
        ShipOrder::Stay => object([("kind", text("stay"))]),
        ShipOrder::Attack => object([("kind", text("attack"))]),
    }
}
fn ship_order_of(v: &Value) -> Result<ShipOrder, SohError> {
    use crate::preview::world::{HOME, HOME_STAR, MOON, OTHER, OTHER_STAR};
    let m = map(v)?;
    let one_of = |all: &[usize]| {
        let k = usize::read(field(m, "to"))?;
        if all.contains(&k) { Ok(k) } else { Err(SohError::arg("an order to a place there isn't")) }
    };
    Ok(match word(field(m, "kind"))? {
        "travelDirect" => ShipOrder::TravelDirect(one_of(&[HOME_STAR, OTHER_STAR])?),
        "orbit" => ShipOrder::Orbit(one_of(&[HOME, MOON, OTHER])?),
        "landOn" => ShipOrder::LandOn(one_of(&[HOME, MOON, OTHER])?),
        "stay" => ShipOrder::Stay,
        "attack" => ShipOrder::Attack,
        other => return Err(SohError::arg(format!("there is no order called {other}"))),
    })
}
/// `PreviewChange` of ops.ts.
fn change_of(v: &Value) -> Result<Change, SohError> {
    let m = map(v)?;
    let order = || ship_order_of(field(m, "order"));
    Ok(match word(field(m, "kind"))? {
        "new" => Change::New(order()?),
        "add" => Change::Add(order()?),
        "delete" => Change::Delete(u32::read(field(m, "id"))?),
        "clear" => Change::Clear,
        "activate" => Change::Activate,
        "hold" => Change::Hold,
        "complete" => Change::Complete,
        other => return Err(SohError::arg(format!("preview.order knows no change called {other}"))),
    })
}
/// `PreviewBound` of ops.ts.
fn bound(to: &Bound) -> Value {
    let of = |kind: &str, k: usize| object([("kind", text(kind)), ("which", num(k as f64))]);
    match to {
        Bound::Star(k) => of("star", *k),
        Bound::Globe(k) => of("globe", *k),
        // The crew never fly there.
        Bound::Start => Value::Null,
    }
}
fn arrives(a: &Arrives) -> Value {
    object([("to", bound(&a.to)), ("navPoint", a.nav_point.out()), ("elsewhere", a.elsewhere.out()), ("seconds", num(f64::from(a.seconds)))])
}
/// The kinds of what a bay throws, as they are told of apart.
fn thrown(s: Sort) -> &'static str {
    match s {
        Sort::SmallMissile | Sort::LargeMissile => "missile",
        Sort::SmallRocket | Sort::LargeRocket => "rocket",
        Sort::Bomb => "bomb",
        Sort::Shell | Sort::Beam => "shell",
    }
}
/// `PreviewLine` of ops.ts. Who is at the helm and at navigation goes with an order read out, as the officer calls them by name.
fn line(run: &Run, l: &Line) -> Value {
    let at = |work: Work| run.own.crew.people.iter().position(|p| p.wants.seat.and_then(|id| run.own.crew.places.station(id)).is_some_and(|s| s.work == work)).map(|n| n as f64).out();
    let to = |kind: &str, k: usize| object([("kind", text(kind)), ("to", num(k as f64))]);
    let ended = |to: &Option<Bound>| to.as_ref().map_or(Value::Null, bound);
    let target = || run.other.as_ref().and_then(|o| o.known()).map(|k| k.name.clone()).out();
    let what = match &l.what {
        Word::Answers { order, many } => {
            let (order, room) = match order {
                UnitOrder::Stations => ("stations", None),
                UnitOrder::GoToRoom(room) => ("goToRoom", Some(room.clone())),
                UnitOrder::Stay => ("stay", None),
                UnitOrder::TakeCon => ("takeCon", None),
                UnitOrder::ReleaseCon => ("releaseCon", None),
            };
            object([("kind", text("answers")), ("order", text(order)), ("room", room.out()), ("many", many.out())])
        }
        Word::Reads(o) => object([("kind", text("reads")), ("order", ship_order(o)), ("pilot", at(Work::Helm)), ("navigator", at(Work::Navigator)), ("target", target())]),
        Word::Done { order, found } => object([("kind", text("done")), ("order", ship_order(order)), ("found", found.out())]),
        Word::CourseDirect(k) => to("courseDirect", *k),
        Word::CourseTo(k) => to("courseTo", *k),
        Word::OuterReaches => object([("kind", text("outerReaches"))]),
        Word::Orbiting(k) => to("orbiting", *k),
        Word::Near(k) => to("near", *k),
        Word::WarpOn { factor, to } => object([("kind", text("warpOn")), ("factor", num(f64::from(*factor))), ("to", ended(to))]),
        Word::WarpOff { why, to } => object([("kind", text("warpOff")), ("why", text(why.name())), ("to", ended(to))]),
        Word::AttackOver(why) => object([("kind", text("attackOver")), ("why", text(why.name())), ("target", target())]),
        Word::Contact { name, range_m, clock, high } => object([("kind", text("contact")), ("name", text(name)), ("rangeM", num(f64::from(*range_m))), ("clock", num(f64::from(*clock))), ("high", num(f64::from(*high)))]),
        Word::ContactLost => object([("kind", text("contactLost"))]),
        Word::LockedOn => object([("kind", text("lockedOn"))]),
        Word::LockLost => object([("kind", text("lockLost"))]),
        Word::Shields { up, why } => object([("kind", text("shields")), ("up", up.out()), ("why", text(why.name()))]),
        Word::Strained(w) => object([("kind", text(if *w == Warns::Buckling { "buckling" } else { "stressed" }))]),
        Word::Away { target, round, count, sort } => object([("kind", text("away")), ("target", text(target)), ("round", num(f64::from(*round))), ("count", num(f64::from(*count))), ("sort", text(thrown(*sort)))]),
        Word::Hit { target, crits, did, destroyed } => {
            let did = did.iter().map(|d| object([("effect", text(d.effect.name())), ("damage", num(d.damage)), ("absorbed", num(d.absorbed))])).collect();
            object([("kind", text("hit")), ("target", text(target)), ("crits", num(f64::from(*crits))), ("did", Value::List(did)), ("destroyed", destroyed.out())])
        }
    };
    object([("at", num(l.at as f64)), ("who", l.who.map(|w| w as f64).out()), ("what", what)])
}

pub(super) fn flying(f: &Flying) -> FlyingOut {
    let warns = f.strain.warns.map(|w| match w {
        Warns::TooFast => "tooFast",
        Warns::Damaged => "damaged",
        Warns::Disintegrated => "disintegrated",
        Warns::Buckling => "buckling",
    });
    FlyingOut {
        ship: f.ship.iter().copied().collect(),
        ship_before: f.ship_before.iter().copied().collect(),
        speed: f.speed.iter().copied().collect(),
        specks: f.specks.into(),
        tunnel: f.tunnel.into(),
        tunnel_turn: f.tunnel_turn.into(),
        trail: f.trail,
        stress: f.strain.stress.into(),
        heat: f.strain.heat.into(),
        hits: f.strain.hits,
        warns: warns.map(str::to_owned),
        held: f.held,
        moored: f.moored,
        on_hold: f.on_hold,
    }
}

/// The ground as the page draws it, asked of the run whose world it is.
fn ground(a: GroundAsk) -> Result<GroundOut, SohError> {
    let held = held();
    let Some((_, run)) = held.as_ref().filter(|(n, _)| *n == a.run) else { return Err(SohError::arg(format!("there is no run {}", a.run))) };
    if !a.eye.iter().all(|x| x.is_finite()) {
        return Err(SohError::arg("preview.ground takes an eye in the world's frame"));
    }
    Ok(tiles(&run.own.outside.world, &a.eye, &a.have, a.most))
}

/// The names of the game's pictures the panels paint with (panels/pictures.rs).
fn pictures(_: Value) -> Result<Vec<String>, SohError> {
    Ok(PICTURES.iter().map(|f| (*f).to_owned()).collect())
}

/// `PreviewHands` of ops.ts.
fn hands_of(v: &Value) -> Result<Hands, SohError> {
    if matches!(v, Value::Null | Value::Undef) {
        return Ok(Hands::default());
    }
    let m = map(v)?;
    let pixel = |[u, v]: [f64; 2]| Pixel::at(u, v);
    let clicks = <Vec<[f64; 2]>>::read(field(m, "clicks"))?.into_iter().map(pixel).collect();
    let stick = <[f64; 2]>::read(field(m, "stick"))?.map(|x| x as f32);
    let keys = list(field(m, "keys"))?.iter().map(|k| word(k).map(str::to_owned)).collect::<Result<_, _>>()?;
    let fire = matches!(field(m, "fire"), Value::Bool(true));
    let becomes = match field(m, "becomes") {
        Value::Null | Value::Undef => None,
        v => Some(Kind::from_name(word(v)?).ok_or_else(|| SohError::arg("preview.step knows no station of that kind"))?),
    };
    Ok(Hands { steer: Steer { stick, ..Steer::of_bits(u32::read(field(m, "steer"))?) }, becomes, fire, panel: Hand { clicks, keys } })
}

/// `PreviewKept` of ops.ts.
fn kept_out((who, why): &(Option<usize>, Kept)) -> Value {
    let (kind, system, part) = match why {
        Kept::PlantOff => ("plantOff", None, None),
        Kept::NoFuel => ("noFuel", None, None),
        Kept::NotCharged => ("notCharged", None, None),
        Kept::NoEngineer => ("noEngineer", None, None),
        Kept::WaitsForCharge => ("waitsForCharge", None, None),
        Kept::UserHasIt => ("userHasIt", None, None),
        Kept::Dead(system) => ("dead", Some(f64::from(*system)), None),
        Kept::SavesFuel => ("savesFuel", None, None),
        Kept::Moored => ("moored", None, None),
        Kept::Blind => ("blind", None, None),
        Kept::JammedDoor(door) => ("jammedDoor", None, Some(*door)),
    };
    object([("who", who.map(|n| n as f64).out()), ("kind", text(kind)), ("system", system.out()), ("part", part.out())])
}

/// `PreviewUndid` of ops.ts.
fn undid((who, what, at): &(usize, Undid, u64)) -> Value {
    let (kind, system, part, shunt) = match what {
        Undid::Shunt(n) => ("shunt", None, None, Some(f64::from(*n))),
        Undid::Link(id) => ("link", Some(f64::from(id.system)), Some(id.which), None),
        Undid::Overclock(id) => ("overclock", Some(f64::from(id.system)), Some(id.which), None),
        Undid::Transporter(id) => ("transporter", None, Some(*id), None),
    };
    // A system there is one of has no part.
    let part = part.filter(|p| *p != PartId(0));
    object([("who", num(*who as f64)), ("at", num(*at as f64)), ("kind", text(kind)), ("system", system.out()), ("part", part.out()), ("shunt", shunt.out())])
}

fn floats(x: &[f32]) -> Value {
    Value::List(x.iter().map(|x| num(f64::from(*x))).collect())
}

/// `PreviewSeat`, `PreviewMark` and `PreviewShows` of ops.ts.
fn stations(p: &Picture) -> StationsOut {
    let place = |(kind, no): &(Kind, Option<Cannot>)| object([("kind", text(kind.name())), ("cannot", no.map(|n| text(n.name())).unwrap_or(Value::Null))]);
    let seat = |s: &Seat| {
        let corners = s.panel.as_ref().map(|c| Value::List(c.iter().flatten().map(|x| num(*x)).collect()));
        object([("station", s.station.out()), ("kind", s.kind.map(|k| text(k.name())).unwrap_or(Value::Null)), ("panel", corners.unwrap_or(Value::Null)), ("chair", Value::List(p.chair.iter().map(place).collect())), ("camera", p.remote.out())])
    };
    let mark = |m: &Mark| {
        let (place, edge) = match &m.from {
            MarkFrom::Middle | MarkFrom::Hud => (Value::Null, 0.0),
            MarkFrom::Place { at, edge } => (Value::List(at.iter().map(|x| num(*x)).collect()), f64::from(*edge)),
        };
        let what = match &m.what {
            What::Piece { picture, corners, uv } => object([("kind", text("piece")), ("picture", text(*picture)), ("corners", floats(corners.as_flattened())), ("uv", floats(uv.as_flattened()))]),
            What::Line { from, to } => object([("kind", text("line")), ("ends", floats(&[from[0], from[1], to[0], to[1]]))]),
            What::Text { words, at, high } => object([("kind", text("text")), ("words", text(words)), ("at", floats(at)), ("high", num(f64::from(*high)))]),
        };
        object([("place", place), ("hud", (m.from == MarkFrom::Hud).out()), ("edge", num(edge)), ("what", what), ("color", floats(&m.color)), ("glows", m.glows.out()), ("ahead", num(f64::from(m.ahead))), ("behind", num(f64::from(m.behind)))])
    };
    let picture = |kind, [w, h]: [i32; 2], px: &[u8]| PanelOut { kind, w: w as u32, h: h as u32, px: px.into() };
    StationsOut {
        seat: p.seat.as_ref().map(seat),
        panel: p.panel.as_ref().map(|x| picture(Some(x.kind), x.size, &x.px)),
        lower: p.lower.as_ref().map(|s| picture(None, s.size(), s.bytes())),
        mission: p.mission.as_ref().map(|s| picture(None, s.size(), s.bytes())),
        readings: p.readings.as_ref().map(|all| all.iter().flat_map(|r| [r.display.0.into(), r.column.into(), r.row.into()]).collect()),
        over: p.over.map(|k| k as u32),
        marks: p.marks.iter().map(mark).collect(),
        turrets: p.turrets.iter().map(|(id, _)| u32::from(id.0)).collect(),
        turret_poses: p.turrets.iter().flat_map(|(_, at)| [at.turn, at.tilt]).collect(),
        shows: p.shows.as_ref().map(shows),
        stopped: p.stopped,
    }
}

/// `PreviewShows`, of either ship.
pub(super) fn shows(s: &Shows) -> Value {
    let l = &s.lights;
    let lights = object([("head", l.head.out()), ("navigation", l.navigation.out()), ("beacons", l.beacons.out()), ("strobes", l.strobes.out())]);
    object([("state", text(s.state.name())), ("hot", s.hot.map(f64::from).out()), ("alert", text(s.alert.name())), ("power", s.power.out()), ("lights", lights)])
}

fn people(run: &Run, now: u64, ship: &Mat4, all: &[Seen]) -> PeopleOut {
    let light = |s: &Seen| s.room.as_ref().and_then(|r| run.lit.iter().position(|x| x == r)).map_or(-1, |i| i as i32);
    PeopleOut {
        now: now as f64,
        ship: ship.iter().copied().collect(),
        outside: all.iter().map(|s| u32::from(s.outside)).collect(),
        at: all.iter().flat_map(|s| s.at).collect(),
        bones: all.iter().flat_map(|s| s.bones.iter().flatten().copied()).collect(),
        rooms: all.iter().map(light).collect(),
        wears: all.iter().map(|s| s.wears as u32).collect(),
        jumped: all.iter().map(|s| u32::from(s.jumped)).collect(),
    }
}

/// `PreviewPerson` of ops.ts.
fn person(r: &Row) -> Value {
    let goal = |g: &Goal| match g {
        Goal::Station(id) => object([("kind", text("station")), ("part", id.out())]),
        Goal::Bunk(id) => object([("kind", text("bunk")), ("part", id.out())]),
        Goal::Door(id) => object([("kind", text("door")), ("part", id.out())]),
        Goal::Room(name) => object([("kind", text("room")), ("room", name.out())]),
    };
    let doing = match &r.doing {
        Doing::At(id) => object([("kind", text("at")), ("part", id.out())]),
        Doing::GoingTo(g) => object([("kind", text("goingTo")), ("to", goal(g))]),
        Doing::WaitsForLift(id) => object([("kind", text("waitsForLift")), ("part", id.out())]),
        Doing::Looks => object([("kind", text("looks"))]),
        Doing::Naps => object([("kind", text("naps"))]),
        Doing::Stays => object([("kind", text("stays"))]),
    };
    let troubles = r.troubles.iter().map(|t| {
        let part = |kind: &str, id: &PartId| object([("kind", text(kind)), ("part", id.out())]);
        let what = match &t.what {
            Trouble::Stuck { on, at } => object([("kind", text("stuck")), ("part", on.out()), ("at", Value::List(at.iter().map(|x| num(*x)).collect()))]),
            Trouble::NoWay { to, near } => object([("kind", text("noWay")), ("to", goal(to)), ("part", near.out())]),
            Trouble::LiftWaits(id) => part("liftWaits", id),
            Trouble::LiftFailed(id, c) => object([("kind", text("liftFailed")), ("part", id.out()), ("what", text(called(*c)))]),
            Trouble::DoorShut(id) => part("doorShut", id),
            Trouble::TooLong { to } => object([("kind", text("tooLong")), ("to", goal(to))]),
            Trouble::StationTaken(id) => part("stationTaken", id),
            Trouble::NoStation => object([("kind", text("noStation"))]),
            Trouble::LeftShip => object([("kind", text("leftShip"))]),
        };
        object([("what", what), ("first", num(t.first as f64)), ("last", num(t.last as f64)), ("times", num(f64::from(t.times))), ("over", t.over.out())])
    });
    object([
        ("who", num(r.who as f64)),
        ("role", text(r.role.name())),
        ("number", num(f64::from(r.number))),
        ("name", text(&r.named.name)),
        ("called", text(&r.named.called)),
        ("berth", r.berth.out()),
        ("doing", doing),
        ("room", r.room.out()),
        ("troubles", Value::List(troubles.collect())),
    ])
}

fn of_hex(s: &str) -> Result<Vec<u8>, SohError> {
    let digit = |d: u8| char::from(d).to_digit(16).map(|d| d as u8);
    let bytes = s.as_bytes().chunks(2).map(|two| Some(digit(two[0])? << 4 | digit(*two.get(1)?)?)).collect::<Option<_>>();
    bytes.ok_or_else(|| SohError::arg("a character's body is the hex digits of its file"))
}

fn character(a: CharacterAsk) -> Result<CharacterOut, SohError> {
    let who = Character::of_chr(&a.file)?;
    let [bare, suited] = [false, true].map(|suit| measures(&who, suit));
    let stand = &bare.poses[Pose::Stand as usize];
    let middle_ft = f64::from(stand.middle_over_feet.max(suited.poses[Pose::Stand as usize].middle_over_feet));
    Ok(CharacterOut { body: a.file.iter().map(|b| format!("{b:02x}")).collect(), eye_ft: f64::from(stand.middle_over_feet) + stand.eye[2], middle_ft, flies: who.dna.can_fly() })
}

/// `PreviewDoes` of ops.ts.
fn does_of(v: &Value) -> Result<Vec<Does>, SohError> {
    let one = |v: &Value| {
        let m = map(v)?;
        let part = || PartId::read(field(m, "part"));
        Ok(match word(field(m, "kind"))? {
            "use" => Does::Use,
            "prone" => Does::ProneOrStand,
            "sit" => Does::SitOrStand,
            "keep" => Does::KeepGoing,
            "light" => Does::SuitLight,
            "gear" => Does::Gear,
            "door" => Does::Door(part()?),
            "lock" => Does::Lock(part()?),
            "lift" => Does::Lift { lift: part()?, stop: Text::read(field(m, "stop"))? },
            "lights" => Does::Lights { brighter: flag(field(m, "brighter"))? },
            other => return Err(SohError::arg(format!("preview.step knows no press called {other}"))),
        })
    };
    list(v)?.iter().map(one).collect()
}

/// `run::Frame` as it crosses.
fn shown(run: &mut Run, f: &Frame) -> FrameOut {
    let told = std::mem::take(&mut run.own.ship.works.mission.said);
    let run = &*run;
    // Asked with a waypoint alone.
    let arrive = run.own.ship.works.mission.waypoint.and_then(|_| orders::arrives(&run.own.ship, &run.own.outside));
    let eye = |c: &Camera| c.at.iter().copied().chain([c.near]).collect();
    let b = &f.body;
    FrameOut {
        now: f.now as f64,
        setting: run.own.outside.setting,
        camera: eye(&f.camera),
        camera_before: eye(&f.camera_before),
        body: b.at.iter().copied().collect(),
        pose: b.pose,
        room: match &b.around.place {
            Where::Room { name, .. } => Some(name.clone()),
            _ => None,
        },
        parent: match b.parent {
            In::Ship => "ship",
            In::World => "world",
        }
        .to_owned(),
        gravity: b.around.gravity,
        power: run.own.ship.power.on(),
        stamina: b.stamina.max(0) as u32,
        stamina_max: b.of.stamina.max(1) as u32,
        doors: f.doors.iter().map(|(id, _)| u32::from(id.0)).collect(),
        door_states: f.doors.iter().map(|(_, s)| u32::from(s.0)).collect(),
        lifts: f.lifts.iter().map(|(id, _)| u32::from(id.0)).collect(),
        lift_stops: f.lifts.iter().map(|(_, stop)| stop.clone()).collect(),
        gear: f.gear.iter().map(|(id, _)| u32::from(id.0)).collect(),
        gear_states: f.gear.iter().map(|(_, s)| u32::from(s.0)).collect(),
        gear_down: f.gear_down,
        ground: f.ground,
        flying: flying(&f.flying),
        world: f.world.as_ref().map(world),
        rooms: f.rooms.as_ref().map(|l| l.iter().flat_map(|r| r.ambient.map(f64::from).into_iter().chain([f64::from(u8::from(r.suns_blocked))])).collect()),
        light: f.light.as_ref().map(|t| {
            let color = t.color.map(|c| f64::from(c) / 255.0);
            t.at.into_iter().chain(color).chain([t.kq, t.kl].map(f64::from)).chain(t.toward).chain([t.full, t.edge].map(f64::from)).collect()
        }),
        crew: f.crew.iter().map(|c| people(run, c.now, &c.ship, &c.people)).collect(),
        you: f.you.as_ref().map(|s| people(run, f.now, &f.flying.ship, std::slice::from_ref(s))),
        person: f.person.as_ref().map(person),
        stations: stations(&f.stations),
        fight: fight_out(&f.fight),
        prompts: f.prompts.iter().map(prompt).collect(),
        said: f.said.iter().map(|s| said(run, s)).collect(),
        told: told.iter().map(|l| line(run, l)).collect(),
        arrives: arrive.as_ref().map(arrives),
    }
}

/// `PreviewPrompt` of ops.ts.
fn prompt(p: &Prompt) -> Value {
    match p {
        Prompt::Ladder => object([("kind", text("ladder"))]),
        Prompt::OnLadder => object([("kind", text("onLadder"))]),
        Prompt::Station(id) => object([("kind", text("station")), ("part", id.out())]),
        Prompt::Door { door, open, locked, jammed, lift, by_use } => {
            object([("kind", text("door")), ("part", door.out()), ("open", open.out()), ("locked", locked.out()), ("jammed", jammed.out()), ("lift", lift.out()), ("byUse", by_use.out())])
        }
        Prompt::Lift { lift, stops, at } => object([("kind", text("lift")), ("part", lift.out()), ("stops", stops.out()), ("at", at.out())]),
        Prompt::Lights { room, brighter, darker } => object([("kind", text("lights")), ("room", room.out()), ("brighter", brighter.out()), ("darker", darker.out())]),
    }
}

fn called(c: Called) -> &'static str {
    match c {
        Called::There => "there",
        Called::NoDoorAtStop => "noDoorAtStop",
        Called::Waits => "waits",
        Called::DoorStuck => "doorStuck",
        Called::Broken => "broken",
        Called::Moved => "moved",
        Called::Opened => "opened",
        Called::DoorBlocked => "doorBlocked",
    }
}

/// `PreviewSaid` of ops.ts. A door's button that called its lift is said as the lift's.
fn said(run: &Run, s: &Said) -> Value {
    let lift = |id: &PartId, what: Called| object([("kind", text("lift")), ("part", id.out()), ("what", text(called(what)))]);
    match s {
        Said::Door(id, pressed) => {
            let what = match pressed {
                Pressed::Opened => "opened",
                Pressed::Closed => "closed",
                Pressed::Unjammed => "unjammed",
                Pressed::HeldOpen => "heldOpen",
                Pressed::Lift(what) => return lift(&run.own.ship.states.doors.get(id).and_then(|d| d.lift).unwrap_or(*id), *what),
                Pressed::Locked => "locked",
                Pressed::WillNotOpen => "willNotOpen",
                Pressed::WillNotClose => "willNotClose",
                Pressed::NoSuchDoor => "noSuchDoor",
            };
            object([("kind", text("door")), ("part", id.out()), ("what", text(what))])
        }
        Said::Lock(id, locked) => object([("kind", text("lock")), ("part", id.out()), ("locked", locked.out())]),
        Said::Lift(id, what) => lift(id, *what),
        Said::LeftShip { into, outside_hull, hull_void } => object([("kind", text("leftShip")), ("into", text(into.name())), ("outsideHull", outside_hull.out()), ("hullVoid", hull_void.map_or(Value::Null, |id| f64::from(id.0).out()))]),
        Said::BackAboard => object([("kind", text("backAboard"))]),
        Said::HardHit(speed) => object([("kind", text("hardHit")), ("ftPerS", num(*speed))]),
        Said::StationNotYet(id) => object([("kind", text("stationNotYet")), ("part", id.out())]),
        Said::LadderBlocked => object([("kind", text("ladderBlocked"))]),
        Said::RoomsOverlap(a, b) => object([("kind", text("roomsOverlap")), ("rooms", Value::List([a, b].iter().map(|r| r.out()).collect()))]),
        Said::Weightless(room) => object([("kind", text("weightless")), ("room", room.out())]),
        Said::LifeSupportEmpty => object([("kind", text("lifeSupportEmpty"))]),
        Said::LifeSupportOut => object([("kind", text("lifeSupportOut"))]),
        Said::NoGround => object([("kind", text("noGround"))]),
        Said::NoRoom { asked, now } => object([("kind", text("noRoom")), ("asked", text(asked.name())), ("now", text(now.name()))]),
        Said::Gear(down) => object([("kind", text("gear")), ("down", down.out())]),
        Said::HeldUp => object([("kind", text("heldUp"))]),
        Said::NoAir => object([("kind", text("noAir"))]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interior::walker::MIDDLE_OVER_FEET_FT;
    use crate::knowledge::eye_height::DEFAULT_EYE_FT;

    #[test]
    fn a_character_file_tells_eyes_and_middle() {
        // The game's default human.
        let file = [0x11, 1, 0, 0, 0, 24, 0x65, 0x0d, 0x80, 0x92, 0x80, 0x10, 0x71, 0x16, 0x82, 0x77, 0x58, 0x6a, 0x54, 0x46, 0x05, 0x82, 0xa2, 0x54, 0xc2, 0x72, 0x56, 0x14, 0x14, 0x00, 1, 0];
        let one = character(CharacterAsk { file: Arc::from(file) }).unwrap();
        assert!((one.eye_ft - DEFAULT_EYE_FT).abs() < 0.1 && (one.middle_ft - MIDDLE_OVER_FEET_FT).abs() < 0.2, "{} {}", one.eye_ft, one.middle_ft);
        // In the suit it is no lower.
        let bare = measures(&Character::DEFAULT_HUMAN, false);
        assert!(one.middle_ft >= f64::from(bare.poses[Pose::Stand as usize].middle_over_feet));
    }
}
