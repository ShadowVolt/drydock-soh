// SPDX-License-Identifier: MIT
//! Rooms made, shaped and set, and the one way a room's hidden parts are made again from its record. Every op
//! of the interior ends here: change the record, then `remake`.

use super::aboard::aboard_shell;
use super::contents::{is_joint, own_parts, room_contents, Why};
use super::open_ends::mouths_back;
use super::edges::edge_barriers;
use super::extent::{is_filled, meets, middle_of, part_bounds, refuse, walked_bounds, walked_space};
use super::follow::{attached_go_along, beside, say_apart};
use super::given::RoomRef;
use super::filled::{filled, inset_for, roomiest_in, FilledSpace};
use super::gravity::{carry_patches, gravity_notes, is_player_space, walked_parts};
use super::inside::{cutters_of, gives_way, has_middle, in_the_middle_of, meet_again, seen_round_inner, whole_space, without, Cutter};
use super::dim_fixes::settle_fixes;
use super::slabs::lowered_tops;
use super::light::light_carriers;
use super::lifts::car_pieces;
use super::keep::made_of;
use super::kept::{MeshKept, Print};
use super::costs::WALKED_FACES;
use super::looks::{hand_on, retie, say_gone, untie_walls, wear, worn, Left, Worn};
use super::joint_floors::{joints_with_floors, made_with, say_steps};
use super::links::{change_made, end_on, remake_link, remove_link, rooms_cut_by, rooms_of, settle_link};
use super::moves::{down_by, piece_by};
use super::twins::make_twins;
use super::openings::{cut_openings, openings_of, Opening};
use super::paths::{keeps_paths, wanted_paths};
use super::platforms::{check_host, check_new, check_no_walk, check_outline, check_place, host_of, is_out_of_room, light_follows, openings_under, platform_of, platforms_in, rooms_again, say_out, settle, slab, under, with_platform, Platform, PlatformOpts, Reach, LIGHT_FOLLOWS};
use super::players::{largest, HUMAN_TALL_FT};
use super::read::found_rooms;
use super::room_hull::{at_hull, heal_room_hull_cuts, hull_inset_of, open_walls_at_windows, sync_rooms_hull_cuts, walked_at_hull, with_at_hull, with_hull_inset, RoomHull};
use super::room_light::ambient_of;
use super::shape::{ceiling_at, floor_at, listed, long, next_piece_id, outline_fault, pieces_of, shells_of, ball, starter, straight_outline, Shells, Starter};
use super::sides::{drawn_of, rename_sides, Sides};
use super::solids::{barrier, led_through, sheet_in, sight_barriers, solid_barriers};
use super::split::split_under;
use super::surfaces::{carry_surface, corners_moved, cut_to_hull, hull_lining, in_look, laid_again, hull_round, paint_lost, plain_surfaces, Surfaces};
use super::theirs::{is_users, not_over_theirs, outgrown_walked, same_space, say_outgrown, space_of_parts, users_walked, users_walked_in, with_walked};
use super::work::Work;
use crate::build::fresh_look::{Picture, CEILING, FLOOR, TILE_FT};
use crate::build::new_part::void_faces;
use crate::build::room_owned::{as_it_is, held_surfaces, in_other_frame, matches_written, room_parts, states_of, written_of, HeldSurface, KeptOwned, OwnedState, WantedPart};
use crate::build::rooms::{group_text, is_tied, list_mesh, num_setting, part_of_faces, settings, RoomCeiling, RoomSpec};
use crate::checks::geometry_checks::room_void_gravity_up;
use crate::companion::drop::{drop_room_parts, link_part_ids, room_part_ids};
use crate::companion::part_names::part_name;
use crate::companion::room_look::{look_in, with_key, with_look, RoomLook};
use crate::companion::rooms::with_new_room;
use crate::companion::{
    Belongs, Ceiling, Companion, Corner, Extra, Gap, GapReason, GravityArea, GravityDown, InteriorLight, LightArea, LinkEnd, OwnedJob, OwnedPart, Piece, RoomLink, RoomNote, RoomRecord, RoomLinkKind, RoomSurfaces, RoomsEntry, Slope, Space,
    SurfaceMark, Text, Walked,
};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::header::{masked_tex_index, PALETTE_SIZE};
use crate::format::part_types::{HULL, MESH, ROOM, ROOM_VOID};
use crate::format::parts::{PartHeader, PartId};
use crate::geometry::movement::height_above_floor;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{is_inside_stored_faces, void_containing, VoidKind};
use crate::js::map::JsMap;
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::body_common::describe_part;
use crate::model::change::ChangeEvent;
use crate::model::commands::replace_parts;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{apply_point, apply_vector, identity, invert_affine, multiply, translation, Mat4};
use crate::model::settings::SettingValue;
use crate::model::state_parts::G_ARTIFICIAL;
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add, box_of, dot, length, Bounds, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("makeRoom", |a, _| Ok(Arc::new(MakeRoom { shape: a.typed(0, "makeRoom: shape")?, opts: a.typed_or_default(1, "makeRoom: opts")? })));
    makers.own("reshapeRoom", |a, _| Ok(Arc::new(ReshapeRoom { room: a.typed(0, "reshapeRoom: room")?, shape: a.typed(1, "reshapeRoom: shape")?, opts: a.typed_or_default(2, "reshapeRoom: opts")? })));
    makers.own("setRoom", |a, _| Ok(Arc::new(SetRoom { room: a.typed(0, "setRoom: room")?, patch: a.typed(1, "setRoom: patch")? })));
    makers.own("removeRoom", |a, _| Ok(Arc::new(RemoveRoom { room: a.typed(0, "removeRoom: room")?, opts: a.typed_or_default(1, "removeRoom: opts")? })));
    makers.own("letDrydockKeep", |a, _| Ok(Arc::new(LetDrydockKeep { owner: a.typed(0, "letDrydockKeep: owner")?, job: a.typed(1, "letDrydockKeep: job")?, key: a.typed(2, "letDrydockKeep: key")? })));
    makers.own("fitRoomToWalked", |a, _| Ok(Arc::new(FitRoomToWalked { room: a.typed(0, "fitRoomToWalked: room")? })));
    makers.own("refitWalked", |a, _| Ok(Arc::new(RefitWalked { room: a.typed(0, "refitWalked: room")? })));
    makers.own("regenerateInnerWalls", |a, _| Ok(Arc::new(RegenerateInnerWalls { room: a.typed(0, "regenerateInnerWalls: room")?, opts: a.typed_or_default(1, "regenerateInnerWalls: opts")? })));
    makers.own("detachRoomPart", |a, _| Ok(Arc::new(DetachRoomPart { room: a.typed(0, "detachRoomPart: room")?, part: a.id(1)? })));
}

/// What a room is made as: a starter, a space of the record's, or the shape addRoom has always taken, so an old script's room
/// comes out the same size.
// One is made for each edit, so its size costs nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum RoomShape {
    Starter(StarterShape),
    Space(SpaceShape),
    Inside(InsideShape),
    Old(RoomSpec),
}

bag! {
    /// A box, a round or a domed room of a size [x, y, height], where `frame` puts it (room to ship; the ship's own when left out).
    pub struct StarterShape {
        needs { kind: Starter = "starter", size: Vec3 = "size" }
        may { frame: Mat4 = "frame" }
    }
}

bag! {
    /// A space as the record has it. `walked` left out: the seen space, but for a model or the hull's inside, where the answer says
    /// to draw where people can walk. Null: a look-only room.
    pub struct SpaceShape {
        needs { seen: Space = "seen" }
        may { walked: Walked = "walked", frame: Mat4 = "frame" }
    }
}

bag! {
    /// All of the inside of a hull part (`Space::Filled`), without gravity and with the hull itself for walls where nobody says otherwise. `at`: a place in the ship inside it, for a
    /// part that has several insides; the roomiest when left out. `inset_ft`: how far people stay from the hull, from 0 up; by the part's width when left out (costs.rs `hull_inset_ft`).
    pub struct InsideShape {
        needs { inside: PartId = "inside" }
        may { at: Vec3 = "at", inset_ft: f64 = "insetFt", frame: Mat4 = "frame" }
    }
}

/// Told apart by the field each has: `starter`, `seen`, `inside`, or none of them.
impl FromValue for RoomShape {
    fn from_value(v: &Value, place: &str) -> Result<RoomShape, SohError> {
        let m = crate::api::plain::object(v, place)?;
        Ok(if m.get("starter").is_some() {
            RoomShape::Starter(StarterShape::from_value(v, place)?)
        } else if m.get("seen").is_some() {
            RoomShape::Space(SpaceShape::from_value(v, place)?)
        } else if m.get("inside").is_some() {
            RoomShape::Inside(InsideShape::from_value(v, place)?)
        } else {
            RoomShape::Old(RoomSpec::from_value(v, place)?)
        })
    }
}

bag! {
    /// What a new room has besides its shape. The core has no default for walls and light: left out, the answer says which were
    /// used (plain, Bright). The app gives its settings, and Claude's tool asks for both.
    #[derive(Default)]
    pub struct RoomOpts {
        may {
            name: Text = "name",
            surfaces: RoomSurfaces = "surfaces",
            /// Floor and ceiling show pictures of their own (left out), which take two of the ship's slots, or what the walls show.
            own_pictures: bool = "ownPictures",
            light: InteriorLight = "light",
            /// Walls, floor and ceiling show one flat color and no texture, which takes no slot. It goes before `own_pictures`.
            flat_color: bool = "flatColor",
            /// Left out: while a window to the outside lets the sun in (`follow_sun`).
            sunlit: bool = "sunlit",
            /// Left out: down toward its own floor.
            gravity: Vec<GravityArea> = "gravity",
            /// Left out: on, but off for a player space (gravity.rs `is_player_space`).
            crew: bool = "crew",
            access: u8 = "access",
            sight: bool = "sight",
            corridor: bool = "corridor",
            crawl: bool = "crawl",
            note: RoomNote = "note",
            /// With the hull's own inside as the seen space: copy its inner faces as the room's own walls.
            line: bool = "line",
            /// The same room on the ship's other side too, as its twin (twins.rs).
            twin: bool = "twin",
            /// How the room meets closed Hull parts: 'whole' (default), 'cut' (boolean-subtract from crossing hulls), or 'trim' (clip room to hull).
            at_hull: RoomHull = "atHull",
            /// It is a platform in another room (platforms.rs).
            platform: PlatformOpts = "platform",
        }
    }
}

bag! {
    /// How an edit that gives a room another shape treats a walked space that Drydock didn't make.
    #[derive(Default)]
    pub struct NewShapeOpts {
        may {
            /// Such a walked space is made again in the room's new shape, as "Let Drydock keep it" would, in the same step. Left out: it stays
            /// as it is, and the answer says so.
            walked_too: bool = "walkedToo",
        }
    }
}

bag! {
    /// What to change of a room; what is left out stays. Lists are given whole.
    #[derive(Default)]
    pub struct RoomPatch {
        may {
            name: Text = "name",
            surfaces: RoomSurfaces = "surfaces",
            own_pictures: bool = "ownPictures",
            /// As in RoomOpts. `own_pictures` alone takes it off.
            flat_color: bool = "flatColor",
            light: Vec<LightArea> = "light",
            gravity: Vec<GravityArea> = "gravity",
            crew: bool = "crew",
            access: u8 = "access",
            sight: bool = "sight",
            corridor: bool = "corridor",
            crawl: bool = "crawl",
            /// Null takes it away.
            note: Option<RoomNote> = "note",
            belongs: Belongs = "belongs",
            /// Its plain ceiling glows as a new room's does, or not at all.
            ceiling_glows: bool = "ceilingGlows",
            /// How the room meets closed Hull parts: 'whole', 'cut', or 'trim'.
            at_hull: RoomHull = "atHull",
            /// How high a platform's gravity goes.
            gravity_height: Reach = "gravityHeight",
            /// A room from a hull part has walls of its own, copied from the hull's inner faces, or none.
            inner_walls: bool = "innerWalls",
            /// How far people stay from the hull, in a room from a hull part or one trimmed to the hull: from 0 to what there is room for.
            inset_ft: f64 = "insetFt",
        }
    }
}

bag! {
    #[derive(Default)]
    pub struct RemoveRoomOpts {
        may {
            /// Delete what stands in it too. Left out: only the parts Drydock keeps for it go, and the answer says what stays.
            contents: bool = "contents",
            /// Delete the parts it is made of too, whoever made them: its walked space, walls and light, and what its joints have but for
            /// their doors. For a room of a ship made elsewhere, whose parts else stay, so that the room is found again. What another room
            /// uses stays.
            parts: bool = "parts",
        }
    }
}

/// The jobs by the record's names for them.
impl FromValue for OwnedJob {
    fn from_value(v: &Value, place: &str) -> Result<OwnedJob, SohError> {
        crate::companion::rooms::owned_job(v).ok_or_else(|| crate::api::plain::must_be(place, "a hidden part's job, like 'walked', 'surfaces' or 'edge'"))
    }
}

/// Adds a room as one step: its record and its parts. A new room's group is its name when free,
/// else the name and a number.
#[derive(Clone)]
pub struct MakeRoom {
    pub shape: RoomShape,
    pub opts: RoomOpts,
}

/// Gives a room another shape. What the user changed by hand stays, and paint is carried.
#[derive(Clone)]
pub struct ReshapeRoom {
    pub room: RoomRef,
    pub shape: RoomShape,
    pub opts: NewShapeOpts,
}

#[derive(Clone)]
pub struct SetRoom {
    pub room: RoomRef,
    pub patch: RoomPatch,
}

/// Takes a room away with the parts Drydock keeps for it. Its links become gaps ('far-end-gone'), and a room it was cut out of
/// closes again.
#[derive(Clone)]
pub struct RemoveRoom {
    pub room: RoomRef,
    pub opts: RemoveRoomOpts,
}

/// Hands a part or surface the user changed, or deleted, back to Drydock: it is made again from the record.
#[derive(Clone)]
pub struct LetDrydockKeep {
    /// A room's key or a link's.
    pub owner: Text,
    pub job: OwnedJob,
    pub key: Text,
}

bag! {
    /// Options for `regenerateInnerWalls`: optionally pick the source closed Hull part for non-Filled rooms.
    #[derive(Default)]
    pub struct RegenerateInnerWallsOpts {
        may {
            hull: PartId = "hull",
        }
    }
}

/// Regenerates (or creates) a room's inner wall mesh from its linked or enclosing closed Hull part.
#[derive(Clone)]
pub struct RegenerateInnerWalls {
    pub room: RoomRef,
    pub opts: RegenerateInnerWallsOpts,
}

/// Marks a room-managed child part as Custom (`users: true`) while preserving its `.SoH` `header.group`.
#[derive(Clone)]
pub struct DetachRoomPart {
    pub room: RoomRef,
    pub part: PartId,
}

/// Has the walked space made again from the record, the user's edit of it included: "Fit to the room again".
#[derive(Clone)]
pub struct RefitWalked {
    pub room: RoomRef,
}

impl RoomShape {
    /// The space it gives, and the frame when it says one. `id` is the number of the piece a single outline becomes.
    pub(super) fn space(&self, id: &str) -> Result<(Space, Option<Mat4>), SohError> {
        let mut made = match self {
            RoomShape::Space(s) => {
                check_space(&s.seen)?;
                return Ok((s.seen.clone(), s.frame));
            }
            RoomShape::Starter(s) => {
                if !s.size.iter().all(|x| x.is_finite() && *x > 0.0) {
                    return refuse("a room's size must be three numbers over 0, in feet");
                }
                if s.kind == Starter::Ball {
                    return Ok((ball(&s.size)?, s.frame));
                }
                (starter(s.kind, &s.size), s.frame)
            }
            // What it is made of takes the ship, so an edit turns it into a space first.
            RoomShape::Inside(_) => return refuse("a room from a hull part is made by itself, not as a twin or as a part of another edit"),
            RoomShape::Old(spec) => {
                let (piece, frame) = piece_of_spec(spec);
                (vec![piece], Some(frame))
            }
        };
        made.0.iter_mut().for_each(|p| p.id = Text::from(id));
        let space = Space::Pieces(made.0);
        check_space(&space)?;
        Ok((space, made.1))
    }

    pub(super) fn walked(&self) -> Option<&Walked> {
        match self {
            RoomShape::Space(s) => s.walked.as_ref(),
            _ => None,
        }
    }
}

/// addRoom's old shapes as a piece, and the frame under its middle.
fn piece_of_spec(spec: &RoomSpec) -> (Piece, Mat4) {
    let (points, floor, ceiling) = match spec {
        RoomSpec::Box { min, max } => (vec![[min[0], min[1]], [max[0], min[1]], [max[0], max[1]], [min[0], max[1]]], min[2], Slope { z: max[2], x: 0.0, y: 0.0 }),
        RoomSpec::Footprint { footprint, floor, ceiling } => {
            let c = match *ceiling {
                RoomCeiling::Flat(z) => Slope { z, x: 0.0, y: 0.0 },
                RoomCeiling::Sloped { z, slope_x, slope_y } => Slope { z, x: slope_x, y: slope_y },
            };
            (footprint.clone(), *floor, c)
        }
    };
    let ends = |k: usize| points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[k]), b.max(p[k])));
    let [x, y] = [0, 1].map(|k| (ends(k).0 + ends(k).1) / 2.0);
    let outline = points.iter().map(|p| Corner { at: [p[0] - x, p[1] - y], bulge: None }).collect();
    let ceiling = Ceiling::Slope(Slope { z: ceiling.z + ceiling.x * x + ceiling.y * y - floor, ..ceiling });
    (Piece { id: Text::from("p1"), outline, floor: Slope { z: 0.0, x: 0.0, y: 0.0 }, ceiling }, translation(&[x, y, floor]))
}

/// The room whose hidden part `id` is, when Drydock still keeps it: the older edits of a part then go through the record, or the part and
/// its record would part ways.
pub fn kept_room(c: &crate::companion::Companion, id: crate::format::parts::PartId) -> Option<RoomRef> {
    let mine = |r: &RoomRecord| r.parts.iter().any(|p| p.part == Some(id) && !p.users && matches!(p.job, OwnedJob::Surfaces | OwnedJob::Light | OwnedJob::Walked));
    c.rooms.as_ref()?.rooms.iter().find(|(_, r)| mine(r)).map(|(k, _)| RoomRef::Key(k.clone()))
}

/// Refuses pieces that hold no space at all.
fn check_space(s: &Space) -> Result<(), SohError> {
    if let Space::Run(run) = s {
        super::runs::check_run(run, None)?;
    }
    for p in pieces_of(s) {
        if let Some(why) = outline_fault(&p.outline) {
            return refuse(format!("{} can't be a room: {why}", p.id));
        }
        let points = straight_outline(&p.outline, 0.5).0;
        if points.iter().all(|q| ceiling_at(p, q) <= floor_at(&p.floor, q)) && !matches!(p.ceiling, Ceiling::Dome { z, rise } if z + rise > p.floor.z) {
            return refuse(format!("{} has its ceiling under its floor", p.id));
        }
    }
    Ok(())
}

/// Says what a new space means for the people in it.
fn space_notes(w: &mut Work, r: &RoomRecord) {
    if is_filled(r) {
        if matches!(r.seen, Space::Hull { .. }) {
            w.note(format!("{} goes with its hull part when that is moved or reshaped. From inside one looks out through the hull, since the game draws no face from behind; inner walls close the view.", r.name));
        }
    } else if matches!(r.seen, Space::Hull { .. }) {
        w.note("This room is the hull's own inside. It can't be moved, and its walls take the light from outside.");
    }
    if r.walked == Walked::Nowhere {
        w.note("Nobody can walk in this room yet: it has no walkable space.");
    } else if r.walked == Walked::Seen && matches!(r.seen, Space::Parts(_)) {
        w.note("Draw where people can walk: a model has no floor plan of its own.");
    }
}

/// GRAVITY's Zero (model/settings.rs).
const G_ZERO: u8 = 2;

/// Where a room's floor points when nobody said.
const DOWN: GravityDown = GravityDown::Flat { dir: [0.0, 0.0, -1.0] };

impl Op for MakeRoom {
    fn label(&self) -> String {
        "Add room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        if self.opts.twin == Some(true) {
            make_twins(&mut w, &self.shape, &self.opts)?;
        } else {
            make_room(&mut w, &self.shape, &self.opts)?;
        }
        Ok(w.finish(before))
    }
}

/// What a shape's down is where nobody said: its floor's, but in a ball away from the middle, where nobody weighs anything. In a hull part people float.
fn own_down(shape: &RoomShape) -> GravityArea {
    match shape {
        RoomShape::Starter(s) if s.kind == Starter::Ball => GravityArea { on: true, down: GravityDown::Point { at: [0.0, 0.0, s.size[2] / 2.0], inward: false }, weightless: true, pieces: None, turn_deg: None },
        _ => GravityArea { on: !matches!(shape, RoomShape::Inside(_)), down: DOWN, weightless: false, pieces: None, turn_deg: None },
    }
}

/// What the answers call a part: the name somebody gave it, else its number and kind.
pub(super) fn called(w: &Work, id: PartId) -> String {
    part_name(w.companion(), id).map(|n| n.to_string()).or_else(|| w.design().parts.held(id).map(|p| describe_part(p))).unwrap_or_else(|| format!("part {id}"))
}

/// All of the inside of a hull part as a space of the record's, its frame upright under the part's middle where nobody said. `take_inside` then asks whether the part gives that space.
fn space_inside(w: &Work, s: &InsideShape) -> Result<SpaceShape, SohError> {
    let Some(p) = w.design().parts.held(s.inside) else { return refuse(format!("there is no part {} in this ship", s.inside)) };
    let Some(b) = part_bounds(p).filter(|_| p.ty == HULL) else { return refuse(format!("{} isn't a hull part, and only a closed hull part has an inside that can be a room", called(w, s.inside))) };
    let middle = middle_of(&b);
    let frame = s.frame.unwrap_or_else(|| translation(&[middle[0], middle[1], b.min[2]]));
    let inset_ft = match s.inset_ft {
        Some(x) => distance_to_hull(x)?,
        None => inset_for(w, s.inside, s.at.as_ref())?,
    };
    let at = apply_point(&invert_affine(&frame)?, &s.at.unwrap_or(middle));
    Ok(SpaceShape { seen: Space::Hull { ids: vec![s.inside], at }, walked: Some(Walked::Space(Box::new(Space::Filled { of: vec![s.inside], inset_ft }))), frame: Some(frame) })
}

fn distance_to_hull(ft: f64) -> Result<f64, SohError> {
    if ft.is_finite() && ft >= 0.0 { Ok(ft) } else { refuse("the distance to the hull is a length in feet, 0 or more") }
}

/// A room whose people stay this far from the hull.
fn with_inset(mut r: RoomRecord, ft: f64) -> Result<RoomRecord, SohError> {
    let ft = distance_to_hull(ft)?;
    let of = if let Some(Space::Filled { of, .. }) = walked_space(&r) { Some(of.clone()) } else { None };
    match of {
        Some(of) => r.walked = Walked::Space(Box::new(Space::Filled { of, inset_ft: ft })),
        None if at_hull(&r) == RoomHull::Trim => r.extra = with_hull_inset(r.extra.take(), Some(ft)),
        None => return refuse(format!("{} is neither the inside of a hull part nor trimmed to the hull, so it keeps no distance to it", r.name)),
    }
    Ok(r)
}

/// Refuses an edit that asks for a space the hull doesn't give the room. Made again later for another reason, such a room keeps the walked parts it has (`walked_drawn`).
fn check_space_there(w: &Work, key: &Text) -> Result<(), SohError> {
    match whole_space(w, key, &w.room(key)?, None)? {
        Ok(_) => Ok(()),
        Err(why) => refuse(why),
    }
}

/// The space of a room from a hull part, or an error where that part gives none.
fn inside_of(w: &Work, key: &Text) -> Result<Arc<FilledSpace>, SohError> {
    check_space_there(w, key)?;
    filled(w, &*w.room(key)?)?.map_or_else(|_| refuse("this hull part has no inside that could be a room"), Ok)
}

/// Settles a room that is to have all of a hull part's inside: its place is the roomiest there. Refused where the part has none, or is another room's already.
fn take_inside(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let f = inside_of(w, key)?;
    let r = w.room(key)?;
    let Some(Space::Filled { of, .. }) = walked_space(&r) else { return Ok(()) };
    let part = of.first().map_or_else(String::new, |id| called(w, *id));
    let at = apply_point(&r.frame, &f.at);
    for (_, o) in w.rooms().rooms.iter().filter(|(k, _)| *k != key) {
        match walked_space(o) {
            Some(Space::Fit { of: l, .. }) if l == of => return refuse(format!("{} is made of {part} already. Have its walkable space fitted again, and it is all of that part's inside", o.name)),
            Some(Space::Filled { of: l, .. }) if l.iter().any(|id| of.contains(id)) => {
                let p = apply_point(&invert_affine(&o.frame)?, &at);
                if filled(w, o)?.is_ok_and(|g| g.shells.iter().any(|s| is_inside_stored_faces(&s.faces, &p))) {
                    return refuse(format!("{} is the room inside {part} already", o.name));
                }
            }
            _ => {}
        }
    }
    if let Space::Hull { ids, .. } = &r.seen {
        w.set_room(key, RoomRecord { seen: Space::Hull { ids: ids.clone(), at: f.at }, ..(*r).clone() });
    }
    Ok(())
}

/// Says which rooms a new room of a hull part goes round, and from which of its kind it keeps its distance.
fn say_goes_round(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let r = w.room(key)?;
    let Some(Space::Filled { inset_ft, .. }) = walked_space(&r) else { return Ok(()) };
    let e = w.rooms();
    let (of_hull, others): (Vec<Arc<RoomRecord>>, Vec<Arc<RoomRecord>>) = in_the_middle_of(w, key)?.iter().filter_map(|k| e.rooms.get(k).cloned()).partition(|o| is_filled(o));
    let names = |l: &[Arc<RoomRecord>]| listed(&l.iter().map(|o| o.name.to_string()).collect::<Vec<_>>());
    if !others.is_empty() {
        w.note(format!("{} {} in this hull part, so {} goes round {}.", names(&others), if others.len() == 1 { "stands" } else { "stand" }, r.name, if others.len() == 1 { "it" } else { "them" }));
    }
    if !of_hull.is_empty() {
        w.note(format!("The hull part of {} runs into this one. {} stays {} from {}: an opening joins them.", names(&of_hull), r.name, long(*inset_ft), if of_hull.len() == 1 { "it" } else { "them" }));
    }
    Ok(())
}

/// The inner faces of a room's own hull part, to be its walls, and the joints whose holes in that part they cover.
fn lining(w: &Work, key: &Text) -> Result<(Arc<Mesh>, Vec<Text>), SohError> {
    let r = w.room(key)?;
    let Some(Space::Filled { of, .. }) = walked_space(&r) else { return Ok((MeshBuilder::new(0, 0).finish(None), vec![])) };
    // Walls are copied from the hull, so a part whose inside is too complex for a walkable space has them all the same: its room keeps the space it had.
    let at = match filled(w, &r)? {
        Ok(f) => f.at,
        Err(_) => match roomiest_in(w, &r)? {
            Ok(at) => at,
            Err(_) => {
                let Some(hull_center) = of.first().and_then(|id| w.design().parts.held(*id)).and_then(|p| part_bounds(p)).map(|b| middle_of(&b)) else {
                    return refuse("this hull part has no inside that could be lined");
                };
                apply_point(&invert_affine(&r.frame)?, &hull_center)
            }
        },
    };
    // Another hull part round the same place is none of this room's walls.
    let d = w.design();
    let own: Vec<_> = d.parts.iter().filter(|p| of.contains(&p.id)).cloned().collect();
    hull_lining(&Work::reading(&State::new(d.with_parts(d.parts.after(own.into())), w.companion().clone()))?, &apply_point(&r.frame, &at))
}

/// The key of a room's inner-wall lining `OwnedPart` (`OwnedJob::Lining`), distinct from `WINDOW_SHAFTS`.
pub(super) const INNER_LINING_KEY: &str = "lining";
/// `RoomRecord.extra` key recording the source Hull part for a non-Filled room's generated inner walls.
pub(super) const LINING_HULL_KEY: &str = "liningHull";

/// Builds the canonical `OwnedPart` for a room's inner-wall lining mesh in the room's frame.
fn lining_owned_part(w: &Work, key: &Text, id: PartId, faces: &Arc<Mesh>) -> Result<OwnedPart, SohError> {
    let r = w.room(key)?;
    let to_room = invert_affine(&r.frame)?;
    let written = Some(Arc::new(written_of(faces, &to_room)));
    let settings = w
        .design()
        .parts
        .held(id)
        .map_or_else(|| Text::from(""), |p| Text::from(crate::build::room_owned::settings_text(p, &to_room)));
    Ok(OwnedPart { part: Some(id), job: OwnedJob::Lining, key: Text::from(INNER_LINING_KEY), users: false, written, settings, surfaces: None })
}

/// Whether a room's inner-wall lining `OwnedPart` has been detached or geometry-edited by hand (ignoring Drydock's doorway/window cuts).
pub(super) fn lining_is_custom(d: &Arc<Design>, c: &Arc<Companion>, key: &Text) -> bool {
    let Some(r) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return false };
    let Some(entry) = r.parts.iter().find(|p| p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY) else { return false };
    if entry.users {
        return true;
    }
    let Some(id) = entry.part else { return true };
    let Some(p) = d.parts.held(id) else { return true };
    let Ok(to_room) = invert_affine(&r.frame) else { return true };
    if !entry.settings.to_string().is_empty() && !crate::build::room_owned::same_settings(&crate::build::room_owned::settings_text(p, &to_room), &entry.settings.to_string()) {
        return true;
    }
    let Some(written) = &entry.written else { return true };
    if let Some(m) = list_mesh(p) {
        if matches_written(m, &to_room, written) {
            return false;
        }
    }
    if let Ok(w) = Work::reading(&State::new(d.clone(), c.clone())) {
        if let Ok(Some(whole)) = super::cuts::whole_for_rooms(&w, id) {
            if matches_written(&whole, &to_room, written) {
                return false;
            }
        }
    }
    true
}

/// Gives a room from a hull part walls of its own, copied from the hull's inner faces, or takes them away. The joints that have to be made again, to go through them too.
fn set_inner_walls(w: &mut Work, key: &Text, on: bool) -> Result<Vec<Text>, SohError> {
    let r = w.room(key)?;
    let of = match walked_space(&r) {
        Some(Space::Filled { of, .. }) => of.clone(),
        _ => return refuse(format!("{} isn't the inside of a hull part, so there are no inner walls to add or take away", r.name)),
    };
    match (&r.seen, on) {
        (Space::Hull { .. }, true) => {
            let (faces, links) = lining(w, key)?;
            let group = r.light.first().map_or_else(|| r.name.to_string(), |l| l.group.to_string());
            let part = part_of_faces(w.design(), MESH, &faces, &JsMap::new(), Some(&group))?;
            let id = w.add(&part)?;
            let lining_entry = lining_owned_part(w, key, id, &faces)?;
            let r_now = w.room(key)?;
            let mut parts: Vec<OwnedPart> = r_now.parts.iter().filter(|p| !(p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)).cloned().collect();
            parts.push(lining_entry);
            w.set_room(key, RoomRecord { seen: Space::Parts(vec![id]), parts, ..(*r_now).clone() });
            Ok(links.into_iter().chain(open_walls_at_windows(w, key)?).collect())
        }
        (Space::Parts(ids), false) => {
            let place = || walked_bounds(Some(w.design()), &r).map(|b| middle_of(&b));
            let at = match filled(w, &r)? {
                Ok(f) => f.at,
                Err(_) => apply_point(&invert_affine(&r.frame)?, &place().unwrap_or([r.frame[3], r.frame[7], r.frame[11]])),
            };
            let parts: Vec<OwnedPart> = r.parts.iter().filter(|p| !(p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)).cloned().collect();
            w.set_room(key, RoomRecord { seen: Space::Hull { ids: of, at }, parts, ..(*r).clone() });
            for id in ids {
                if w.design().parts.held(*id).is_some() {
                    w.delete(*id)?;
                }
            }
            Ok(vec![])
        }
        _ => Ok(vec![]),
    }
}

/// What the paint on a room's inner walls is called where it would go, or went.
pub const INNER_PAINT: &str = "the paint on the inner walls";
/// The look of a face copied from the hull (surfaces.rs `hull_lining`): none of its own.
const LINING_LOOK: &[u8] = &[0];

/// Whether somebody painted the inner walls of a room: a copy of the hull has no color and no texture of its own.
pub fn is_lining_painted(d: &Design, r: &RoomRecord) -> bool {
    let mut ids: Vec<PartId> = vec![];
    if let (Space::Parts(seen_ids), true) = (&r.seen, is_filled(r)) {
        ids.extend(seen_ids.iter().copied());
    }
    for p in &r.parts {
        if p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY {
            if let Some(id) = p.part {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    ids.iter().filter_map(|id| d.parts.held(*id)).flat_map(|p| p.meshes()).any(|m| (0..m.faces()).any(|f| m.attr(f) != LINING_LOOK))
}

/// The inner walls of a room whose hull part has another shape now, copied from it again. The joints that have to be made again; none for a room without inner walls.
pub(super) fn relined(w: &mut Work, key: &Text) -> Result<Vec<Text>, SohError> {
    let r = w.room(key)?;
    let (Space::Parts(ids), true) = (&r.seen, is_filled(&r)) else { return Ok(vec![]) };
    let Some(id) = ids.iter().copied().find(|id| w.design().parts.held(*id).is_some_and(|p| p.ty == MESH)) else { return Ok(vec![]) };
    let (faces, links) = lining(w, key)?;
    w.replace_faces(id, &faces)?;
    let lining_entry = lining_owned_part(w, key, id, &faces)?;
    let r_now = w.room(key)?;
    let mut parts: Vec<OwnedPart> = r_now.parts.iter().filter(|p| !(p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)).cloned().collect();
    parts.push(lining_entry);
    w.set_owned(key, parts);
    super::canopy::forget_cuts_in(w, id);
    Ok(links)
}

/// Finds the closed hull part containing a point inside `room` (for non-Filled `regenerateInnerWalls`).
fn lining_from_hull_part(w: &Work, key: &Text, hull_id: PartId) -> Result<(Arc<Mesh>, Vec<Text>), SohError> {
    let r = w.room(key)?;
    let Some(hull_part) = w.design().parts.held(hull_id).filter(|p| p.ty == HULL).cloned() else {
        return refuse(format!("part {hull_id} isn't a hull part. Nothing was changed."));
    };
    let center = walked_bounds(Some(w.design()), &r).map(|b| middle_of(&b)).unwrap_or([r.frame[3], r.frame[7], r.frame[11]]);
    let d = w.design();
    let probe = Work::reading(&State::new(d.with_parts(d.parts.after(vec![hull_part].into())), w.companion().clone()))?;
    hull_lining(&probe, &center)
}

/// `RegenerateInnerWalls` on a state.
pub fn regenerate_inner_walls<'a>(before: &State, room: &RoomRef, opts: &RegenerateInnerWallsOpts) -> Result<Made<'a>, SohError> {
    let mut w = Work::begin(before)?;
    let key = w.key(room)?;
    let r = w.room(&key)?;
    let painted = is_lining_painted(w.design(), &r);
    let mut links = vec![];
    if is_filled(&r) {
        match &r.seen {
            Space::Hull { .. } => {
                links.extend(set_inner_walls(&mut w, &key, true)?);
            }
            Space::Parts(ids) => {
                let through: Vec<Text> = w.rooms().links.iter().filter(|(_, l)| made_of(l).cuts.iter().any(|c| ids.contains(&c.part))).map(|(k, _)| k.clone()).collect();
                links.extend(relined(&mut w, &key)?);
                for k in through {
                    change_made(&mut w, &k, |m| m.cuts.retain(|c| !ids.contains(&c.part)))?;
                    if !links.contains(&k) {
                        links.push(k);
                    }
                }
                links.extend(open_walls_at_windows(&mut w, &key)?);
            }
            _ => return refuse(format!("{} has no linked hull part to copy inner walls from. Nothing was changed.", r.name)),
        }
    } else {
        // Non-Filled room: keep `r.seen` intact and store the lining Mesh in `r.parts` with `OwnedJob::Lining` + source hull in `r.extra`.
        let hull_id = opts.hull
            .or_else(|| r.extra.as_ref().and_then(|e| e.get(LINING_HULL_KEY)).and_then(|v| match v { Value::Num(n) => Some(PartId(*n as u16)), _ => None }))
            .or_else(|| {
                let center = walked_bounds(Some(w.design()), &r).map(|b| middle_of(&b)).unwrap_or([r.frame[3], r.frame[7], r.frame[11]]);
                w.design().parts.iter().filter(|p| p.ty == HULL).find(|p| p.meshes().next().is_some_and(|m| is_inside_stored_faces(m, &center))).map(|p| p.id)
            });
        let Some(hull_id) = hull_id else {
            return refuse(format!("{} isn't inside a closed hull part, so there are no inner walls to generate. Nothing was changed.", r.name));
        };
        let (faces, covered) = lining_from_hull_part(&w, &key, hull_id)?;
        links.extend(covered);
        let group = r.light.first().map_or_else(|| r.name.to_string(), |l| l.group.to_string());
        let existing_id = r.parts.iter().find(|p| p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY).and_then(|p| p.part).filter(|id| w.design().parts.held(*id).is_some_and(|p| p.ty == MESH));
        let id = if let Some(id) = existing_id {
            let through: Vec<Text> = w.rooms().links.iter().filter(|(_, l)| made_of(l).cuts.iter().any(|c| c.part == id)).map(|(k, _)| k.clone()).collect();
            w.replace_faces(id, &faces)?;
            for k in through {
                change_made(&mut w, &k, |m| m.cuts.retain(|c| c.part != id))?;
                if !links.contains(&k) {
                    links.push(k);
                }
            }
            super::canopy::forget_cuts_in(&mut w, id);
            id
        } else {
            let part = part_of_faces(w.design(), MESH, &faces, &JsMap::new(), Some(&group))?;
            w.add(&part)?
        };
        let lining_entry = lining_owned_part(&w, &key, id, &faces)?;
        let r_now = w.room(&key)?;
        let mut parts: Vec<OwnedPart> = r_now.parts.iter().filter(|p| !(p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)).cloned().collect();
        parts.push(lining_entry);
        let extra = with_key(r_now.extra.clone(), LINING_HULL_KEY, Some(Value::Num(f64::from(hull_id.0))));
        w.set_room(&key, RoomRecord { parts, extra, ..(*r_now).clone() });
        links.extend(open_walls_at_windows(&mut w, &key)?);
    }
    if painted {
        w.warn(
            format!("The inner walls of {} were copied from the hull again, and the paint on them is gone. Undo brings it back.", r.name),
            format!("The paint on the inner walls of {} is gone. Undo brings it back.", r.name),
        );
    }
    let start = w.rooms();
    if !links.is_empty() {
        remake_beside(&mut w, &start, Remake { rooms: vec![key], links, ..Remake::default() })?;
    }
    Ok(w.finish(before))
}

/// `DetachRoomPart` on a state: marks a managed child part as Custom (`users: true`) while keeping its `.SoH` `header.group`.
pub fn detach_room_part<'a>(before: &State, room: &RoomRef, part: PartId) -> Result<Made<'a>, SohError> {
    let mut w = Work::begin(before)?;
    let key = w.key(room)?;
    let r = w.room(&key)?;
    if !r.parts.iter().any(|p| p.part == Some(part)) {
        return refuse(format!("part {part} isn't managed by {}. Nothing was changed.", r.name));
    }
    let parts: Vec<OwnedPart> = r.parts.iter().map(|p| if p.part == Some(part) { OwnedPart { users: true, ..p.clone() } } else { p.clone() }).collect();
    w.set_owned(&key, parts);
    Ok(w.finish(before))
}

impl Op for RegenerateInnerWalls {
    fn label(&self) -> String {
        "Regenerate inner walls".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        regenerate_inner_walls(before, &self.room, &self.opts)
    }
}

impl Op for DetachRoomPart {
    fn label(&self) -> String {
        "Detach from room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        detach_room_part(before, &self.room, self.part)
    }
}

/// Adds a room on the work so far: `MakeRoom`, and a corridor before its doors.
pub(super) fn make_room(w: &mut Work, shape: &RoomShape, o: &RoomOpts) -> Result<Text, SohError> {
    if let Some(p) = &o.platform {
        return make_platform(w, shape, o, p);
    }
    if let RoomShape::Inside(s) = shape {
        let gravity = Some(o.gravity.clone().unwrap_or_else(|| vec![own_down(shape)]));
        return make_room(w, &RoomShape::Space(space_inside(w, s)?), &RoomOpts { gravity, ..o.clone() });
    }
    let (mut seen, frame) = shape.space("p1")?;
    let frame = frame.unwrap_or_else(identity);
    let model = matches!(seen, Space::Parts(_) | Space::Hull { .. } | Space::Filled { .. });
    let mut covered = vec![];
    let inside = matches!(shape.walked(), Some(Walked::Space(s)) if matches!(**s, Space::Filled { .. }));
    let name = named(w, o.name.as_ref().unwrap_or(&Text::from("Room")))?;
    let group = Text::from(free_group(w, &name));
    if let (Space::Hull { at, .. }, Some(true), false) = (&seen, o.line, inside) {
        let (faces, links) = hull_lining(w, &apply_point(&frame, at))?;
        covered = links;
        let part = part_of_faces(w.design(), MESH, &faces, &JsMap::new(), Some(&group.to_string()))?;
        seen = Space::Parts(vec![w.add(&part)?]);
    }
    let walked = shape.walked().cloned().unwrap_or(if model { Walked::Nowhere } else { Walked::Seen });
    if let Walked::Space(s) = &walked {
        check_space(s)?;
    }
    let plain = !model;
    let surfaces = o.surfaces.unwrap_or(RoomSurfaces { floor: plain, walls: plain, ceiling: plain });
    let light = o.light.unwrap_or(InteriorLight::Bright);
    let used: Vec<&str> = [(o.surfaces.is_none() && plain).then_some("a plain floor, walls and ceiling"), o.light.is_none().then_some("Bright light")].into_iter().flatten().collect();
    if !used.is_empty() {
        w.note(format!("The room was given {}, since nothing else was asked for.", used.join(" and ")));
    }
    let record = RoomRecord {
        name,
        frame,
        seen,
        walked,
        surfaces,
        light: vec![LightArea { group, light, sunlit: o.sunlit.unwrap_or(false), pieces: None, fix: None }],
        gravity: o.gravity.clone().unwrap_or_else(|| vec![own_down(shape)]),
        crew: o.crew.unwrap_or(true),
        access: o.access.unwrap_or(0),
        sight: o.sight.unwrap_or(false),
        corridor: o.corridor.unwrap_or(false),
        inside: vec![],
        belongs: Belongs::default(),
        open_edges: vec![],
        note: o.note.clone(),
        uses: vec![],
        parts: vec![],
        crawl: o.crawl.unwrap_or(false),
        extra: {
            let marks = marked(o.crew.and_then(|_| crew_marked(None)), SUN_FOLLOWS, o.sunlit.is_none());
            let look = fresh_look(w.design(), o.own_pictures.unwrap_or(true), o.flat_color == Some(true));
            let extra = marked(with_look(marks, &look), CEILING_GLOWS, plain);
            o.at_hull.map_or(extra.clone(), |h| with_at_hull(extra, h))
        },
    };
    let start = w.rooms();
    let (e, key) = with_new_room(&start, record);
    w.set_rooms(e);
    if inside {
        take_inside(w, &key)?;
        if o.line == Some(true) {
            covered = set_inner_walls(w, &key, true)?;
        }
    } else {
        check_space_there(w, &key)?;
        covered.extend(open_walls_at_windows(w, &key)?);
    }
    let r = w.room(&key)?;
    if o.crew.is_none() && down_turns(&r) {
        let shells = shells_of(&r)?.shells;
        let patches = walked_parts(w.design(), w.companion(), &key, &shells)?.parts.len();
        if is_player_space(&r, patches) {
            w.set_room(&key, RoomRecord { crew: false, ..(*r).clone() });
            carry_patches(&r, &w.room(&key)?);
            w.note(crew_off_note(&r, patches));
        }
    }
    space_notes(w, &r);
    if inside {
        say_goes_round(w, &key)?;
    }
    // A lining stands across the ways out through its hull until they are cut through it.
    remake_beside(w, &start, Remake { rooms: vec![key.clone()], links: covered, ..Remake::default() })?;
    Ok(key)
}

/// Adds a platform: a room of one level outline that the room it stands in names, so that the two are made together. It has the light of that room as long as nobody gives it another, and
/// shows its slab alone.
fn make_platform(w: &mut Work, shape: &RoomShape, o: &RoomOpts, p: &PlatformOpts) -> Result<Text, SohError> {
    let at = w.key(&p.room)?;
    // One put on another platform stands in the room of both.
    let host = host_of(&w.rooms(), &at).unwrap_or(at);
    let h = w.room(&host)?;
    check_host(&h)?;
    let (seen, frame) = shape.space("p1")?;
    let frame = frame.unwrap_or_else(identity);
    check_outline(&seen)?;
    if o.gravity.is_none() {
        check_over_floor(w, &host, o.name.as_ref(), &seen, &frame)?;
    }
    check_no_walk(shape.walked(), &seen)?;
    let whole = p.whole == Some(true);
    check_new(w, &host, &o.name.as_ref().map_or_else(|| "a platform".to_owned(), Text::to_string), &seen, &frame, whole)?;
    let theirs = check_their_walk(w.design(), w.companion(), &host, p.walked_too == Some(true))?;
    let like = h.light.first();
    let opts = RoomOpts {
        name: Some(o.name.clone().unwrap_or_else(|| Text::from("Platform"))),
        surfaces: Some(o.surfaces.unwrap_or(RoomSurfaces { floor: true, walls: false, ceiling: false })),
        light: o.light.or(like.map(|l| l.light)),
        access: Some(o.access.unwrap_or(h.access)),
        platform: None,
        ..o.clone()
    };
    let key = w.made_once(|w| {
        if theirs {
            hand_back(w, &host)?;
            w.note(format!("The walkable space of {} was a part of your own. Drydock made it again in the same shape, with the platform cut out of it. Undo brings your part back.", h.name));
        }
        let h = w.room(&host)?;
        let key = make_room(w, &RoomShape::Space(SpaceShape { seen, walked: None, frame: Some(frame) }), &opts)?;
        let r = w.room(&key)?;
        let mark = Platform { reach: p.gravity_height.unwrap_or(Reach::JumpOut), whole };
        let extra = marked(with_platform(r.extra.clone(), Some(&mark)), LIGHT_FOLLOWS, o.light.is_none());
        w.set_room(&key, RoomRecord { extra, ..(*r).clone() });
        w.set_room(&host, RoomRecord { inside: h.inside.iter().chain([&key]).cloned().collect(), ..(*h).clone() });
        let mut links = vec![];
        if let Some(k) = &p.joint {
            let l = w.link(k)?;
            let mut ends = l.ends.clone();
            let mine = ends.iter_mut().find_map(|x| match x {
                LinkEnd::Room { room, at, .. } if *room == host => Some((multiply(&h.frame, at), x)),
                _ => None,
            });
            let Some((at, end)) = mine else { return refuse(format!("{k} doesn't open into {}, so no platform there can be joined to it", h.name)) };
            *end = end_on(&w.rooms(), &key, &at)?;
            w.set_link(k, RoomLink { ends, ..(*l).clone() });
            links.push(k.clone());
        }
        remake(w, &Remake { rooms: vec![key.clone(), host.clone()], links, ..Remake::default() })?;
        Ok(key)
    })?;
    say_low(w, &key)?;
    Ok(key)
}

/// Refuses a platform whose top lies on the floor its room has there, where people weigh the same way already: it would change nothing, and nobody would see it.
fn check_over_floor(w: &Work, host: &Text, name: Option<&Text>, seen: &Space, frame: &Mat4) -> Result<(), SohError> {
    /// Asked this high over its top. A floor this near the top is one with it.
    const ASKED_AT_FT: f64 = 1.0;
    const ONE_FLOOR_FT: f64 = 0.1;
    let [piece] = pieces_of(seen) else { return Ok(()) };
    let (d, h) = (w.design(), w.room(host)?);
    let up = [frame[2], frame[6], frame[10]];
    let ring = straight_outline(&piece.outline, 0.5).0;
    let Some(b) = box_of(&ring.iter().map(|q| [q[0], q[1], 0.0]).collect::<Vec<Vec3>>()) else { return Ok(()) };
    let mid = middle_of(&b);
    // Its middle, and near each corner: some of it may be over a lower floor.
    let places = std::iter::once([mid[0], mid[1]]).chain(ring.iter().map(|q| std::array::from_fn(|k| mid[k] + 0.9 * (q[k] - mid[k]))));
    let mut on_floor = false;
    for q in places {
        let at = apply_point(frame, &[q[0], q[1], piece.floor.z + ASKED_AT_FT]);
        let there = void_containing(d, &at, flight_state(), Some(&[VoidKind::Room]), None)?;
        let Some(v) = there.filter(|v| h.parts.iter().any(|p| p.job == OwnedJob::Walked && p.part == Some(v.id))) else { continue };
        let weighs = num_setting(&v, "gravity") == Some(f64::from(G_ARTIFICIAL)) && dot(&room_void_gravity_up(d, v.id)?, &up) > 0.999;
        if !weighs || (height_above_floor(d, &at, flight_state(), Some(&up))? - ASKED_AT_FT).abs() > ONE_FLOOR_FT {
            return Ok(());
        }
        on_floor = true;
    }
    if on_floor {
        let name = name.map_or_else(|| "a platform".to_owned(), Text::to_string);
        return refuse(format!("{name} would lie on the floor of {} itself, where people weigh the same way already, so nothing would change. Give its top a height over that floor. For a low step, pull a wall in near its foot, as a Raised Floor", h.name));
    }
    Ok(())
}

/// Says that the largest player can't stand upright on a new platform, for want of height under the ceiling of its room. A person's own height, not the room height that builders are advised.
fn say_low(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let r = w.room(key)?;
    let [piece] = pieces_of(&r.seen) else { return Ok(()) };
    let Ceiling::Slope(top) = &piece.ceiling else { return Ok(()) };
    let over = top.z - piece.floor.z;
    if r.crawl || over >= HUMAN_TALL_FT * largest(w.companion()) || is_out_of_room(w, key)? {
        return Ok(());
    }
    w.note(format!("Over {} there is only {} of height, too little to stand upright. Put it lower, or make its room higher.", r.name, long(over)));
    Ok(())
}

/// Refuses a platform in a room where people walk by parts of the user's, unless they said `yes` to have Drydock make those again: a platform is cut out of where people can be in its room, and a part of the
/// user's is never cut without being asked for (theirs.rs). Uncut the two would lie in one place, and the game picks one by chance. Where the parts are another shape than the room, they would come out as another
/// space than people have now, so the room has to be made to fit them first. Gives whether there are such parts.
pub(super) fn check_their_walk(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, yes: bool) -> Result<bool, SohError> {
    let Some(h) = c.rooms.as_ref().and_then(|e| e.rooms.get(key)) else { return Ok(false) };
    if users_walked_in(d, c, key)?.is_empty() {
        return Ok(false);
    }
    if !outgrown_walked(d, h)?.is_empty() {
        return refuse(format!("where people walk in {} is a part of your own, and it has another shape than the room, so no platform can be cut out of it. Use Fit Room to Walkable Space on {} first", h.name, h.name));
    }
    if !h.parts.iter().any(|p| p.job == OwnedJob::Walked && is_users(p)) && is_reshaped(d, c, key, h)? {
        return refuse(format!("where people walk in {} was changed by hand and has another shape than the room, so no platform can be cut out of it. Use Refit to Room on the card of {} first: it makes that space again as the room is", h.name, h.name));
    }
    if !yes {
        return refuse(format!("where people walk in {} is a part of your own, and a platform has to be cut out of it. Choose Rebuild walkable space in Preferences, under Rooms, and Drydock makes that part again in the same shape with the platform cut out", h.name));
    }
    Ok(true)
}

/// Whether the walked parts of a room that Drydock made and somebody changed are another space together than it would make there now.
fn is_reshaped(d: &Arc<Design>, c: &Arc<Companion>, key: &Text, r: &Arc<RoomRecord>) -> Result<bool, SohError> {
    let w = Work::reading(&State::new(d.clone(), c.clone()))?;
    let held = held_tops(&w, std::slice::from_ref(key))?.into_iter().find(|h| h.0 == *key).map(|h| h.1);
    let Some((wanted, _)) = walked_drawn(&w, key, r, held)? else { return Ok(false) };
    let to_room = invert_affine(&r.frame)?;
    let there = r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| d.parts.held(p.part?)).flat_map(|p| p.meshes()).map(|m| transform_faces(m, &to_room)).collect::<Result<Vec<_>, _>>()?;
    let made: Vec<Arc<Mesh>> = wanted.into_iter().filter_map(|x| x.faces).collect();
    Ok(!same_space(&there, &made))
}

/// The key of a room's record that says the user chose whether crew use it, so that Drydock doesn't.
pub(super) const CREW_CHOSEN: &str = "crewChosen";

fn crew_marked(extra: Extra) -> Extra {
    marked(extra, CREW_CHOSEN, true)
}

/// The key of a room's record that says Drydock keeps its Sunlit by its windows. A room without it, made before or set by
/// the user, keeps what it has.
pub(super) const SUN_FOLLOWS: &str = "sunFollows";

/// What a record holds beside its fields, with this mark or without it.
pub(super) fn marked(extra: Extra, key: &str, on: bool) -> Extra {
    with_key(extra, key, on.then_some(Value::Bool(true)))
}

/// The key of a room's record that says its plain ceiling glows: a new room's does. The game's room light comes from the ship's up alone,
/// so a ceiling gets none of it (`CEILING_GLOW`), and a room made before has the black one it was made with until the user asks.
const CEILING_GLOWS: &str = "ceilingGlows";

/// The key of a room's record that says its walked space came with the ship and is Drydock's by now: it may have ways in that the record
/// doesn't know (checks_ways.rs).
const CAME_ALONG: &str = "cameWithShip";

pub(super) fn came_along(r: &RoomRecord) -> bool {
    r.extra.as_ref().is_some_and(|x| x.get(CAME_ALONG).is_some())
}

/// The record of a room that took another in, which came with the ship if either did.
pub(super) fn with_came_along(extra: Extra, of: &RoomRecord) -> Extra {
    if came_along(of) { marked(extra, CAME_ALONG, true) } else { extra }
}

pub(super) fn ceiling_glows(r: &RoomRecord) -> bool {
    r.extra.as_ref().is_some_and(|x| x.get(CEILING_GLOWS).is_some())
}

pub(super) fn sun_follows(r: &RoomRecord) -> bool {
    r.extra.as_ref().is_some_and(|x| x.get(SUN_FOLLOWS).is_some())
}

/// Has the sun reach a room while it has a window to the outside, and not else: the game lights a sunlit room from outside
/// even through a closed hull (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6944-6946). The areas that a
/// Dim room's fixes made have a light of their own.
fn follow_sun(w: &mut Work, key: &Text, quiet: bool) -> Result<(), SohError> {
    let r = w.room(key)?;
    if !sun_follows(&r) && !light_follows(&r) {
        return Ok(());
    }
    let e = w.rooms();
    // A platform has the sun of its room, and always while it has its light.
    let host = host_of(&e, key);
    let of = host.as_ref().unwrap_or(key);
    let out = |l: &RoomLink| l.kind == RoomLinkKind::Window && !l.planned && l.gap.is_none() && rooms_of(l).contains(of) && l.ends.iter().any(|x| matches!(x, LinkEnd::Outside { .. }));
    let sunlit = match host.as_ref().and_then(|h| e.rooms.get(h)).filter(|h| !sun_follows(h)) {
        Some(h) => h.light.first().is_some_and(|l| l.sunlit),
        None => e.links.values().any(|l| out(l)),
    };
    if r.light.iter().all(|l| l.fix.is_some() || l.sunlit == sunlit) {
        return Ok(());
    }
    let light = r.light.iter().map(|l| if l.fix.is_some() { l.clone() } else { LightArea { sunlit, ..l.clone() } }).collect();
    w.set_room(key, RoomRecord { light, ..(*r).clone() });
    if !quiet && host.is_none() {
        w.note(if sunlit { format!("The sun lights {} now, through its window.", r.name) } else { format!("{} is no longer sunlit: it has no window to the outside.", r.name) });
    }
    Ok(())
}

/// How many patches a room's walked space is in. What another room or its hull cuts out of one doesn't make it two, nor does a cut for its many faces.
fn patch_count(r: &RoomRecord) -> usize {
    r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter(|p| !p.key.as_str().is_some_and(|k| [" cut ", " part ", " hull ", " more ", "over "].iter().any(|x| k.contains(x)))).count()
}

/// Turns crew off in a room this edit brings past the patches crew find their way in, when the user hasn't chosen. `had`: its patches before.
fn leave_to_players(w: &mut Work, key: &Text, had: usize) -> Result<bool, SohError> {
    let (r, most) = (w.room(key)?, super::costs::PLAYER_SPACE_PATCHES);
    let now = patch_count(&r);
    let chosen = r.extra.as_ref().is_some_and(|x| x.get(CREW_CHOSEN).is_some());
    if !r.crew || chosen || !down_turns(&r) || had as f64 > most || now as f64 <= most {
        return Ok(false);
    }
    w.set_room(key, RoomRecord { crew: false, ..(*r).clone() });
    drop_laid_paths(w, key)?;
    w.note(crew_off_note(&r, now));
    Ok(true)
}

fn crew_off_note(r: &RoomRecord, patches: usize) -> String {
    format!("Crew don't use {}: its down turns over {patches} walkable parts, too many for them to find their way. Turn Crew use this on if you want them there.", r.name)
}

/// A room crew no longer use loses its laid paths, also where paths aren't kept up; one the user moved stays.
fn drop_laid_paths(w: &mut Work, key: &Text) -> Result<(), SohError> {
    let kept = w.rebuild_jobs(key, &[OwnedJob::Path], &[], &[])?;
    let r = w.room(key)?;
    say_kept(w, &r, &kept);
    Ok(())
}

/// The parts of a room or link that Drydock no longer keeps are its own again, by their job and key, or all of a job: an edited one is taken
/// as it is and made again, a deleted one is named to bring back.
pub(super) fn take_back(w: &mut Work, owner: &Text, job: OwnedJob, key: Option<&Text>) -> Result<Vec<String>, SohError> {
    let o = w.owner(owner)?;
    let mut parts = o.parts.clone();
    let (mut back, mut found) = (vec![], false);
    let held = held_surfaces(w.design(), &o)?;
    for p in parts.iter_mut().filter(|p| p.job == job) {
        let whole = key.is_none_or(|k| *k == p.key);
        let named = |m: &SurfaceMark| whole || key.is_some_and(|k| *k == m.key);
        let marks = p.surfaces.clone().filter(|l| l.iter().any(named));
        if !whole && marks.is_none() {
            continue;
        }
        found = true;
        let Some(part) = p.part.and_then(|id| w.design().parts.held(id).cloned()) else {
            back.push(p.key.to_string());
            p.part = None;
            continue;
        };
        let mesh = part.meshes().next().cloned();
        let (Some(marks), Some(mesh)) = (marks, mesh) else {
            *p = as_it_is(&part, &o.frame, p)?;
            continue;
        };
        // The faces no surface Drydock keeps accounts for, each given to the changed surface it is nearest.
        let mine: Vec<&HeldSurface> = held.iter().filter(|h| h.part == part.id).collect();
        let follows: HashSet<u32> = mine.iter().filter(|h| h.follows).flat_map(|h| h.faces.iter().copied()).collect();
        let changed: Vec<&SurfaceMark> = marks.iter().filter(|m| !mine.iter().any(|h| h.follows && h.key == m.key)).collect();
        let to_room = invert_affine(&o.frame)?;
        let mut b = MeshBuilder::new(0, 0);
        for f in 0..mesh.faces() {
            let of = if follows.contains(&f) { None } else { nearest_mark(&mesh, f, &to_room, &changed) };
            if !of.is_some_and(named) {
                b.copy_face(&mesh, f);
            }
        }
        let left = b.finish(Some(&mesh));
        if left.faces() == 0 || follows.is_empty() {
            *p = as_it_is(&part, &o.frame, p)?;
            continue;
        }
        let gone = |m: &SurfaceMark| named(m) && changed.iter().any(|c| c.key == m.key);
        p.surfaces = Some(Arc::new(marks.iter().filter(|m| !gone(m)).cloned().collect()));
        p.users = false;
        if left.faces() != mesh.faces() {
            w.replace_faces(part.id, &left)?;
        }
    }
    if !found {
        return refuse(format!("{owner} has no hidden part of that kind named {}", key.map_or(String::new(), Text::to_string)));
    }
    w.set_owned(owner, parts);
    if job == OwnedJob::Walked && o.parts.iter().any(|p| p.job == job && is_users(p)) && w.rooms().rooms.get(owner).is_some() {
        let r = w.room(owner)?;
        w.set_room(owner, RoomRecord { extra: marked(r.extra.clone(), CAME_ALONG, true), ..(*r).clone() });
    }
    Ok(back)
}

/// Hands the walked parts of a room that Drydock didn't make over to it, all of them, when the caller asked for that and the room's shape is
/// another than theirs: the remake after this makes them in the new shape. The answer says that they were replaced.
pub(super) fn walked_too(w: &mut Work, key: &Text, opts: &NewShapeOpts) -> Result<(), SohError> {
    let r = w.room(key)?;
    if opts.walked_too != Some(true) || outgrown_walked(w.design(), &r)?.is_empty() {
        return Ok(());
    }
    walked_back(w, key)
}

/// Has Drydock make a room's walked parts again that were the user's, and says so.
pub(super) fn walked_back(w: &mut Work, key: &Text) -> Result<(), SohError> {
    hand_back(w, key)?;
    let name = w.room(key)?.name.clone();
    w.note(format!("The walkable space of {name} was a part of your own. Drydock made it again to fit the room, so its old shape is gone. Undo brings it back."));
    Ok(())
}

fn hand_back(w: &mut Work, key: &Text) -> Result<(), SohError> {
    take_back(w, key, OwnedJob::Walked, None)?;
    // A deleted one has no entry any more, so it is made as a new one.
    let mut parts = w.room(key)?.parts.clone();
    parts.retain(|p| p.job != OwnedJob::Walked || p.part.is_some());
    w.set_owned(key, parts);
    Ok(())
}

/// The surface a loose face is nearest to: by its middle's way to the corners written, along the wall and off it.
fn nearest_mark<'a>(mesh: &Arc<Mesh>, f: u32, to_room: &Mat4, marks: &[&'a SurfaceMark]) -> Option<&'a SurfaceMark> {
    let c = mesh.corners(f);
    let n = f64::from(c.end - c.start);
    let sum = mesh.shape.pos.view().iter_of(c).fold([0.0; 3], |a, p| add(&a, p));
    let mid = apply_point(to_room, &sum.map(|x| x / n));
    let far = |m: &SurfaceMark| {
        let all: Vec<Vec3> = m.written.iter().flatten().flat_map(|l| l.as_chunks::<3>().0).map(|q| q.map(|x| x / 1000.0)).collect();
        let Some(b) = box_of(&all) else { return f64::INFINITY };
        length(&std::array::from_fn(|k| (b.min[k] - mid[k]).max(mid[k] - b.max[k]).max(0.0)))
    };
    marks.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)))
}

/// `ReshapeRoom` on a state, for the older edits of a part.
pub fn reshape_room<'a>(before: &State, room: &RoomRef, shape: &RoomShape, opts: &NewShapeOpts) -> Result<Made<'a>, SohError> {
    let mut w = Work::begin(before)?;
    let key = w.key(room)?;
    if let (Some(_), RoomShape::Space(s)) = (platform_of(&*w.room(&key)?), shape) {
        check_no_walk(s.walked.as_ref(), &s.seen)?;
    }
    reshape(&mut w, &key, shape, opts)?;
    Ok(w.finish(before))
}

/// The same on the work so far, for a pull (interior/hands).
pub(super) fn reshape(w: &mut Work, key: &Text, shape: &RoomShape, opts: &NewShapeOpts) -> Result<(), SohError> {
    if let RoomShape::Inside(s) = shape {
        return reshape(w, key, &RoomShape::Space(space_inside(w, s)?), opts);
    }
    let (before, key) = (w.state(), key.clone());
    let r = w.room(&key)?;
    // One outline in the place of one is the same piece: its walls keep their names, and what was done to them.
    let id = match pieces_of(&r.seen) {
        [one] => one.id.to_string(),
        _ => next_piece_id(&r),
    };
    let (mut seen, frame) = shape.space(&id)?;
    let platform = platform_of(&r);
    if platform.is_some() {
        check_outline(&seen)?;
    }
    let walked = shape.walked().cloned().unwrap_or_else(|| r.walked.clone());
    if let Walked::Space(s) = &walked {
        check_space(s)?;
    }
    let frame = frame.unwrap_or(r.frame);
    let start = w.rooms();
    // The sides it had, in the new frame; where that has another up, there is no telling which is which by place.
    let to = multiply(&invert_affine(&frame)?, &r.frame);
    let was = drawn_of(&r).map(|l| if frame == r.frame { l } else { l.filter(|_| to[10] > 1.0 - 1e-9).map(|l| l.iter().map(|p| piece_by(p, &to)).collect()) });
    let of_walls = Sides::new(was[0].clone(), &mut seen);
    let had = worn_anew(w, &key, &of_walls)?;
    if frame != r.frame {
        put_in_frame(w, &key, &frame, shape.walked().is_none())?;
    }
    let r = w.room(&key)?;
    let walked = if shape.walked().is_some() { walked } else { r.walked.clone() };
    let mut next = RoomRecord { seen, walked, ..(*r).clone() };
    // A platform's space takes its new outline when it is made again (platforms.rs `settle`): until then the record has the old one, with the old sides.
    let of_floor = if platform.is_some() { of_walls.clone() } else { Sides::of_walked([&was[0], &was[1]], &of_walls, &mut next) };
    // A Whole Floor that somebody gave another outline is one no more.
    let outline = |s: &Space| pieces_of(s).first().map(|p| p.outline.clone());
    if let Some(p) = platform.filter(|p| p.whole && outline(&next.seen) != outline(&r.seen)) {
        next.extra = with_platform(next.extra.take(), Some(&Platform { whole: false, ..p }));
    }
    w.set_room(&key, next);
    rename_sides(w, &key, &of_walls, &of_floor)?;
    if is_filled(&*w.room(&key)?) && shape.walked().is_some() {
        take_inside(w, &key)?;
    } else {
        check_space_there(w, &key)?;
    }
    let now = w.room(&key)?;
    space_notes(w, &now);
    walked_too(w, &key, opts)?;
    let left = hand_on_anew(w, &key, &had)?;
    let now = w.room(&key)?;
    let on_floors = joints_with_floors(w, &start, &[(key.clone(), now)], &|_| true)?;
    let mut what = Remake { rooms: vec![key.clone()], ..Remake::default() };
    made_with(w, &on_floors, &mut what)?;
    remake_beside(w, &start, what)?;
    say_apart(w, std::slice::from_ref(&key), &start)?;
    say_steps(w, &on_floors)?;
    if let Some(left) = left {
        retie(w, left, std::slice::from_ref(&key))?;
    } else if attached_go_along(w, &before, &mut HashSet::new())? {
        // A screen on a wall that went elsewhere went with it; what is laid round such things is laid again.
        remake(w, &Remake { rooms: vec![key.clone()], quiet: vec![key.clone()], ..Remake::default() })?;
    }
    super::moves::outside_note(w, &before, &key)
}

/// What the user did to a room's walls, when an edit numbers its sides anew: it goes by place then. None where the numbers hold, and paint goes
/// along by its key.
pub(super) fn worn_anew(w: &Work, key: &Text, walls: &Sides) -> Result<Vec<Worn>, SohError> {
    if !walls.anew() {
        return Ok(vec![]);
    }
    let moved = walls.moved();
    Ok(worn(w, std::slice::from_ref(key))?.into_iter().map(|x| x.moving(&moved)).collect())
}

/// Hands on what `worn_anew` found, once the record has the new spaces and before the parts are made. What is left is for `retie` after that;
/// None when there was nothing.
pub(super) fn hand_on_anew(w: &mut Work, key: &Text, had: &[Worn]) -> Result<Option<Left>, SohError> {
    if had.is_empty() {
        return Ok(None);
    }
    let mut left = hand_on(w, had, std::slice::from_ref(key), &|_| 0, &[None])?;
    untie_walls(w, &mut left, key)?;
    Ok(Some(left))
}

/// Gives a room's record another frame with everything in the ship staying where it is: its parts as written, its joints and
/// the places its down goes by. The seen space is the caller's to set; a walked space of its own stays too, where an upright turn
/// allows it.
fn put_in_frame(w: &mut Work, key: &Text, frame: &Mat4, keep_walked: bool) -> Result<(), SohError> {
    // Drydock lays a texture by the frame, so one it laid has to lie by the new one, or it would read as the user's.
    let mut plain: Vec<(PartId, HashSet<u32>)> = vec![];
    for h in held_surfaces(w.design(), &w.owner(key)?)?.into_iter().filter(|h| h.follows && !h.painted) {
        match plain.iter_mut().find(|x| x.0 == h.part) {
            Some(x) => x.1.extend(h.faces),
            None => plain.push((h.part, h.faces.into_iter().collect())),
        }
    }
    let look = look_in(&w.room(key)?.extra);
    for (id, faces) in plain {
        let Some(mesh) = w.design().parts.held(id).and_then(|p| p.meshes().next()).cloned() else { continue };
        w.replace_faces(id, &laid_again(&mesh, &faces, frame, look.as_ref())?)?;
    }
    let r = w.room(key)?;
    let m = multiply(&invert_affine(frame)?, &r.frame);
    let upright = m[10] > 1.0 - 1e-9;
    let walked = match &r.walked {
        Walked::Space(s) if keep_walked && upright => match &**s {
            Space::Pieces(l) => Walked::Space(Box::new(Space::Pieces(l.iter().map(|p| piece_by(p, &m)).collect()))),
            _ => r.walked.clone(),
        },
        x => x.clone(),
    };
    // A flat down is the floor's own, and goes with the frame.
    let down = |d: &GravityDown| if matches!(d, GravityDown::Flat { .. }) { d.clone() } else { down_by(d, &m) };
    let gravity = r.gravity.iter().map(|g| GravityArea { down: down(&g.down), ..g.clone() }).collect();
    // An attached part's place is kept by the part it is on, whatever the room's frame.
    w.set_room(key, RoomRecord { frame: *frame, walked, gravity, parts: in_other_frame(&r.parts, &m), ..(*r).clone() });
    for (k, l) in w.rooms().links.iter() {
        if rooms_of(l).contains(key) {
            let end = |x: &LinkEnd| match x {
                LinkEnd::Room { room, at, on } if room == key => LinkEnd::Room { room: room.clone(), at: multiply(&m, at).map(|x| x + 0.0), on: on.clone() },
                x => x.clone(),
            };
            w.set_link(k, RoomLink { ends: l.ends.iter().map(end).collect(), ..(**l).clone() });
        }
    }
    Ok(())
}

impl Op for ReshapeRoom {
    fn label(&self) -> String {
        "Reshape room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        reshape_room(before, &self.room, &self.shape, &self.opts)
    }
}

impl Op for SetRoom {
    fn label(&self) -> String {
        "Change room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let was = w.room(&key)?;
        let p = &self.patch;
        let mut r = (*was).clone();
        if let Some(reach) = p.gravity_height {
            let Some(now) = platform_of(&was) else { return refuse(format!("{} is no platform: its gravity goes up to its ceiling", was.name)) };
            r.extra = with_platform(r.extra.take(), Some(&Platform { reach, ..now }));
        }
        if let Some(name) = p.name.as_ref().filter(|n| **n != was.name) {
            r.name = named(&w, name)?;
        }
        if let Some(s) = p.surfaces {
            let lost = paint_lost(w.design(), &was, &s)?;
            if !lost.is_empty() {
                w.note(format!("Turning these surfaces off took {} with them. Undo brings them back.", listed(&lost)));
            }
            // The first plain surfaces it gets: nothing of an older look is there to be kept.
            if was.surfaces == NO_SURFACES && s != NO_SURFACES && look_in(&r.extra).is_none() {
                r.extra = marked(with_look(r.extra.take(), &fresh_look(w.design(), true, false)), CEILING_GLOWS, true);
            }
            r.surfaces = s;
        }
        if let Some(on) = p.ceiling_glows {
            r.extra = marked(r.extra.take(), CEILING_GLOWS, on);
        }
        if let Some(h) = p.at_hull {
            r.extra = with_at_hull(r.extra.take(), h);
        }
        if let Some(ft) = p.inset_ft {
            r = with_inset(r, ft)?;
        }
        let flat = p.flat_color == Some(true);
        // No longer flat, and nothing said of pictures: a room that isn't flat stays as it is.
        let pictures = p.own_pictures.or_else(|| (flat || p.flat_color.is_some() && look_in(&r.extra).is_some_and(|l| l.plain)).then_some(true));
        if let Some(own) = pictures {
            // A room from before has the walls' picture everywhere already. It gets the size of tile of today only when it is asked for
            // others, and only as a whole: beside a wall the user painted, it would be another room's.
            match look_in(&r.extra) {
                None if !own && !flat => {}
                None if touched(&w, &key)? => w.note(format!("{} keeps its look: some of its surfaces were painted or changed by hand.", r.name)),
                old => {
                    let new = fresh_look(w.design(), own, flat);
                    if own && !flat && new.floor == 0 && new.ceiling == 0 {
                        w.note(format!("{} shows what its walls show, floor and ceiling too: the slots of the default pictures hold other textures.", r.name));
                    }
                    r.extra = with_look(r.extra.take(), &RoomLook { feet: old.map_or(new.feet, |l| l.feet), ..new });
                }
            }
        }
        if let Some(l) = p.light.clone() {
            if l.is_empty() {
                return refuse("a room needs at least one light area");
            }
            r.light = l;
            // The fixes of a Dim room have edits of their own: a list that says nothing of them leaves them, and their parts, as they are.
            let left: Vec<LightArea> = was.light.iter().filter(|x| x.fix.is_some() && !r.light.iter().any(|y| y.group == x.group)).cloned().collect();
            r.light.extend(left);
            // The user's own word on the sun stands from now on.
            let before = |l: &LightArea| was.light.iter().find(|y| y.group == l.group).or(was.light.first()).is_some_and(|y| y.sunlit);
            if r.light.iter().any(|l| l.sunlit != before(l)) {
                r.extra = marked(r.extra.take(), SUN_FOLLOWS, false);
            }
            // And so does their word on a platform's light, which was its room's till then.
            let first = |r: &RoomRecord| r.light.first().map(|l| (l.light, l.sunlit));
            if first(&r) != first(&was) {
                r.extra = marked(r.extra.take(), LIGHT_FOLLOWS, false);
            }
            for x in r.light.iter_mut() {
                x.fix = was.light.iter().find(|y| y.group == x.group).and_then(|y| y.fix.clone());
            }
        }
        if let Some(g) = p.gravity.clone() {
            r.gravity = g;
        }
        r.crew = p.crew.unwrap_or(was.crew);
        if p.crew.is_some() {
            r.extra = crew_marked(r.extra.take());
        }
        r.access = p.access.unwrap_or(was.access);
        r.sight = p.sight.unwrap_or(was.sight);
        r.corridor = p.corridor.unwrap_or(was.corridor);
        r.crawl = p.crawl.unwrap_or(was.crawl);
        r.note = p.note.clone().unwrap_or_else(|| was.note.clone());
        r.belongs = p.belongs.clone().unwrap_or_else(|| was.belongs.clone());
        // What no part is made from.
        let space_same = r.walked == was.walked && walked_at_hull(&r) == walked_at_hull(&was) && hull_inset_of(&r) == hull_inset_of(&was);
        let parts_same = space_same && r.surfaces == was.surfaces && look_in(&r.extra) == look_in(&was.extra) && ceiling_glows(&r) == ceiling_glows(&was) && at_hull(&r) == at_hull(&was) && platform_of(&r) == platform_of(&was) && r.light == was.light && r.gravity == was.gravity && r.access == was.access && r.sight == was.sight && r.crawl == was.crawl && (r.crew == was.crew || !r.crawl);
        let gravity = r.gravity != was.gravity;
        let crew_left = was.crew && !r.crew;
        let renamed = r.name != was.name;
        w.set_room(&key, r);
        if !space_same || gravity && is_filled(&was) {
            check_space_there(&w, &key)?;
        }
        if p.inner_walls == Some(false) && is_lining_painted(w.design(), &was) {
            w.note(format!("Turning the inner walls of {} off took the paint on them with it. Undo brings it back.", was.name));
        }
        let links = match p.inner_walls {
            Some(on) => set_inner_walls(&mut w, &key, on)?,
            None => vec![],
        };
        let walls_same = w.room(&key)?.seen == was.seen;
        if renamed {
            // A platform that was in its room's light until now gets a group of its own when it is made again, under the new name.
            if !light_follows(&was) {
                super::rename::rename_parts(&mut w, &key, &was.name)?;
            }
            // Lift stops that go by this room take its name, on their doors and the lift too.
            let lifts: Vec<Text> = w.rooms().links.iter().filter(|(_, l)| l.kind == RoomLinkKind::Lift && rooms_of(l).contains(&key)).map(|(k, _)| k.clone()).collect();
            lifts.iter().try_for_each(|k| super::lifts::follow_stops(&mut w, k))?;
        }
        if crew_left {
            drop_laid_paths(&mut w, &key)?;
        }
        if !(parts_same && walls_same) {
            let start = w.design().clone();
            let rooms = w.rooms();
            remake_beside(&mut w, &rooms, Remake { rooms: vec![key.clone()], links, ..Remake::default() })?;
            if gravity {
                let notes = gravity_notes(&start, w.design(), w.companion(), &key)?;
                w.notes(notes);
            }
        }
        if let Some(on) = p.ceiling_glows {
            painted_ceilings(&mut w, &key, on)?;
        }
        Ok(w.finish(before))
    }
}

/// The ceilings of a room that somebody painted keep their looks when the room is made again. Asked to glow, or not to, they do that too, and
/// nothing else of them changes.
fn painted_ceilings(w: &mut Work, key: &Text, on: bool) -> Result<(), SohError> {
    let r = w.room(key)?;
    let held = held_surfaces(w.design(), &w.owner(key)?)?;
    let mut by_part: BTreeMap<PartId, Vec<(u32, InteriorLight)>> = BTreeMap::new();
    for h in held.iter().filter(|h| (h.painted || !h.follows) && is_ceiling(&h.key.to_string())) {
        let light = light_of_surface(&r, &h.key.to_string());
        by_part.entry(h.part).or_default().extend(h.faces.iter().map(|f| (*f, light)));
    }
    for (id, faces) in by_part {
        let Some(mesh) = w.design().parts.held(id).and_then(|p| p.meshes().next()).cloned() else { continue };
        // One that glows already keeps as much as it was given.
        let glows = |f: u32| decode_face_attr(mesh.attr(f)).is_ok_and(|a| a.self_illumination.is_some_and(|x| x > 0.0));
        let now = with_glow(&mesh, &faces.into_iter().filter(|(f, _)| glows(*f) != on).map(|(f, l)| (f, on.then(|| ceiling_glow(l)))).collect::<Vec<_>>())?;
        w.replace_faces(id, &now)?;
    }
    Ok(())
}

/// `RemoveRoom` on a state. The platforms in the room go with it.
pub fn remove_room<'a>(before: &State, room: &RoomRef, opts: &RemoveRoomOpts) -> Result<Made<'a>, SohError> {
    let mut w = Work::begin(before)?;
    let key = w.key(room)?;
    let start = w.rooms();
    let mut what = Remake::default();
    let mut found: Vec<(Text, Vec<PartId>)> = vec![];
    for k in platforms_in(&start, &key).into_iter().chain([key]) {
        let name = w.room(&k)?.name.clone();
        let changed = take_away(&mut w, &k, opts, &mut what)?;
        found.push((name, changed));
    }
    remake_beside(&mut w, &start, what)?;
    for (name, changed) in found {
        if found_rooms(w.design(), w.companion()).iter().any(|f| f.parts.iter().any(|id| changed.contains(id))) {
            w.note(format!("With its own parts still in the ship, {name} is listed again as a room Drydock doesn't keep track of."));
        }
    }
    Ok(w.finish(before))
}

/// Takes one room out of the record, with its parts, and adds what has to be made again for it. Gives its parts that stayed.
fn take_away(w: &mut Work, key: &Text, opts: &RemoveRoomOpts, again: &mut Remake) -> Result<Vec<PartId>, SohError> {
    let key = key.clone();
    // Remember this room's game groups before tearing it down so surviving parts don't keep dead room names.
    let mut dead_groups: HashSet<String> = HashSet::new();
    {
        let r0 = w.room(&key)?;
        for l in &r0.light {
            let g = l.group.to_string();
            if !g.is_empty() {
                dead_groups.insert(g);
            }
        }
        for id in own_parts(&r0) {
            if let Some(p) = w.design().parts.held(id).filter(|p| matches!(p.ty, ROOM | ROOM_VOID)) {
                let g = group_text(p);
                if !g.is_empty() {
                    dead_groups.insert(g);
                }
            }
        }
    }
    // A window with a fix is one part again, and what joined a fix's group is in the room's.
    super::dim_fixes::lift(w, &key)?;
    let recut_links = heal_room_hull_cuts(w, &key)?;
    if !recut_links.is_empty() {
        super::cuts::cut_again(w, recut_links)?;
    }
    let custom_inner = lining_is_custom(w.design(), w.companion(), &key);
    let keep_inner = opts.parts == Some(false) || (opts.parts.is_none() && custom_inner);
    let painted = !keep_inner && is_lining_painted(w.design(), &*w.room(&key)?);
    if is_filled(&*w.room(&key)?) {
        if keep_inner {
            // Preserve inner wall Mesh parts with their geometry and paint intact when deleting the room only.
            let r_cur = w.room(&key)?;
            let of = match walked_space(&r_cur) {
                Some(Space::Filled { of, .. }) => of.clone(),
                _ => vec![],
            };
            let place = walked_bounds(Some(w.design()), &r_cur).map(|b| middle_of(&b)).unwrap_or([r_cur.frame[3], r_cur.frame[7], r_cur.frame[11]]);
            let at = apply_point(&invert_affine(&r_cur.frame)?, &place);
            let parts: Vec<OwnedPart> = r_cur.parts.iter().filter(|p| !(p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)).cloned().collect();
            let seen = if matches!(r_cur.seen, Space::Parts(_)) { Space::Hull { ids: of, at } } else { r_cur.seen.clone() };
            w.set_room(&key, RoomRecord { seen, parts, ..(*r_cur).clone() });
        } else {
            set_inner_walls(w, &key, false)?;
        }
    } else if keep_inner {
        let r_cur = w.room(&key)?;
        if r_cur.parts.iter().any(|p| p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY) {
            let parts: Vec<OwnedPart> = r_cur.parts.iter().filter(|p| !(p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)).cloned().collect();
            w.set_owned(&key, parts);
        }
    }
    // What opens onto a platform is in the walls of its room, which has it again.
    again.links.extend(mouths_back(w, std::slice::from_ref(&key))?);
    let start = w.rooms();
    let r = w.room(&key)?;
    let (whole, contents_too) = (opts.parts == Some(true), opts.contents == Some(true));
    let lost: Vec<String> = painted.then(|| INNER_PAINT.to_owned()).into_iter().chain(worn(w, std::slice::from_ref(&key))?.iter().flat_map(|x| x.lost(whole))).collect();
    let mut went: Vec<PartId> = vec![];
    // What joins it to nothing else goes with it, its holes in the hull healed: a way out, its own stairs, a lift that is its floor.
    let alone = |l: &RoomLink| rooms_of(l) == [key.clone()] || made_of(l).car.is_some_and(|c| c.0 == key);
    for (k, l) in start.links.iter().filter(|(_, l)| rooms_of(l).contains(&key) && alone(l)) {
        remove_link(w, k)?;
        if whole {
            went.extend(l.parts.iter().filter(|p| p.users).filter_map(|p| p.part));
        }
    }
    // Its rooms were made again without each of those, and a platform took back what opens onto it.
    again.links.extend(mouths_back(w, std::slice::from_ref(&key))?);
    let of_links: HashSet<PartId> = w.rooms().links.values().flat_map(|l| link_part_ids(l)).collect();
    let contents: Vec<PartId> = room_contents(w.design(), w.companion(), &key)?.into_iter().filter(|b| b.why != Why::Own && !of_links.contains(&b.part)).map(|b| b.part).collect();
    let own: Vec<PartId> = own_parts(&r);
    w.rebuild(&key, &[], &[])?;
    let here = |w: &Work, l: &[PartId]| -> Vec<PartId> { l.iter().copied().filter(|id| w.design().parts.held(*id).is_some()).collect() };
    let (changed, stood) = (here(w, &own), here(w, &contents));
    let count = |n: usize| format!("{n} part{}", if n == 1 { "" } else { "s" });
    // Its joints keep the place they had, now with nothing on this side.
    let mut touched = vec![];
    for (k, l) in w.rooms().links.iter().filter(|(_, l)| rooms_of(l).contains(&key)) {
        let mut at = [0.0; 3];
        let ends: Vec<LinkEnd> = l
            .ends
            .iter()
            .map(|e| match e {
                LinkEnd::Room { room, at: here, .. } if *room == key => {
                    let place = multiply(&r.frame, here);
                    at = [place[3], place[7], place[11]];
                    LinkEnd::Outside { at: place }
                }
                e => e.clone(),
            })
            .collect();
        let lift = l.kind == RoomLinkKind::Lift;
        let mine: Vec<bool> = l.ends.iter().map(|e| matches!(e, LinkEnd::Room { room, .. } if *room == key)).collect();
        let gap = if lift { l.gap } else { Some(Gap { why: GapReason::FarEndGone, at }) };
        // The door hangs in its first room's wall.
        let door = l.part.filter(|_| opts.contents == Some(true) && mine.first() == Some(&true) && !lift);
        w.set_link(k, RoomLink { ends, gap, part: l.part.filter(|_| door.is_none()), ..(**l).clone() });
        if let Some(id) = door {
            // What is tied to the door goes before it, or it would read as changed by the door's going.
            w.rebuild(k, &[], &[])?;
            change_made(w, k, |m| m.held.retain(|h| h.part != id))?;
            if w.design().parts.held(id).is_some() {
                w.delete(id)?;
            }
        }
        if lift {
            // A stop named after this room keeps the name it had.
            change_made(w, k, |m| m.stops.iter_mut().zip(&mine).filter(|x| *x.1).for_each(|(s, _)| s.typed = true))?;
            w.note("A lift still stops where the room was. Take the stop out of it if nothing comes there.");
        }
        if whole && !lift {
            // The user's doorway and path, as Drydock's own go with the joint.
            let l = w.link(k)?;
            let (theirs, parts): (Vec<OwnedPart>, Vec<OwnedPart>) = l.parts.iter().cloned().partition(|p| p.users);
            went.extend(theirs.iter().filter_map(|p| p.part));
            w.set_link(k, RoomLink { parts, ..(*l).clone() });
        }
        touched.push(k.clone());
    }
    let (changed, shared): (Vec<PartId>, Vec<PartId>) = if whole {
        let others = used_elsewhere(w, &key, &changed);
        went.extend(&changed);
        went.sort_unstable();
        went.dedup();
        // A room may be fitted to the hull, or have it for walls: that is the ship's.
        went.retain(|id| !others.contains(id) && w.design().parts.held(*id).is_some_and(|p| p.ty != HULL));
        let names: Vec<String> = went.iter().filter_map(|id| Some(describe_part(w.design().parts.held(*id)?))).collect();
        for id in &went {
            w.delete(*id)?;
        }
        if !names.is_empty() {
            w.note(format!("Deleted with it: {}.", listed(&names)));
        }
        (vec![], here(w, &changed).into_iter().filter(|id| others.contains(id)).collect())
    } else {
        (changed, vec![])
    };
    if !shared.is_empty() {
        let names: Vec<String> = shared.iter().filter_map(|id| Some(describe_part(w.design().parts.held(*id)?))).collect();
        w.note(format!("{} stayed, since another room uses {}.", listed(&names), if names.len() == 1 { "it" } else { "them" }));
    }
    if !lost.is_empty() {
        let (what, back) = (listed(&lost), if lost.len() == 1 { "it" } else { "them" });
        w.warn(format!("Gone with the room: {what}. Undo brings {back} back."), format!("Gone with {}: {what}. Undo brings {back} back.", r.name));
    }
    if !changed.is_empty() {
        let one = changed.len() == 1;
        let ids: Vec<String> = changed.iter().map(ToString::to_string).collect();
        w.note(format!("Part{} {} of this room {} changed by hand or not made by Drydock, and stayed.", if one { "" } else { "s" }, listed(&ids), if one { "was" } else { "were" }));
    }
    if contents_too {
        // What it is made of is for `parts` to say.
        let gone = stood;
        for id in &gone {
            if w.design().parts.held(*id).is_some() {
                w.delete(*id)?;
            }
        }
        if !gone.is_empty() {
            w.note(format!("Deleted {} that stood in the room.", count(gone.len())));
            // Other records that named one of them.
            let c = drop_room_parts(w.companion(), &gone.iter().copied().collect(), &Default::default());
            w.set_rooms(c.rooms.clone().unwrap_or_default());
        }
    } else if !stood.is_empty() {
        w.note(format!("{} that stood in the room stayed.", count(stood.len())));
    }
    w.change_rooms(|e| {
        e.rooms.remove(&key);
        let round: Vec<(Text, Arc<RoomRecord>)> = e.rooms.iter().filter(|(_, o)| o.inside.contains(&key)).map(|(k, o)| (k.clone(), o.clone())).collect();
        for (k, o) in round {
            let inside = o.inside.iter().filter(|x| **x != key).cloned().collect();
            e.rooms.insert(k, Arc::new(RoomRecord { inside, ..(*o).clone() }));
        }
    });
    // Clear exact dead room group names on surviving parts when no remaining room or Room/RoomVoid uses them.
    // Mod tags (e.g. "Room 1 #osd1-status") do not match exactly and stay untouched.
    if !dead_groups.is_empty() {
        let mut live_groups: HashSet<String> = super::rename::TAKEN_GROUPS.iter().map(|s| (*s).to_owned()).collect();
        for r_live in w.rooms().rooms.values() {
            for l in &r_live.light {
                let g = l.group.to_string();
                if !g.is_empty() {
                    live_groups.insert(g);
                }
            }
        }
        for p in w.design().parts.iter() {
            if matches!(p.ty, ROOM | ROOM_VOID) {
                let g = group_text(p);
                if !g.is_empty() {
                    live_groups.insert(g);
                }
            }
        }
        let mut cleared = Vec::new();
        let mut cleared_ids = Vec::new();
        for p in w.design().parts.iter() {
            if matches!(p.ty, HULL | ROOM | ROOM_VOID) {
                continue;
            }
            let g = group_text(p);
            if !g.is_empty() && dead_groups.contains(&g) && !live_groups.contains(&g) {
                cleared_ids.push(p.id);
                cleared.push(Arc::new(p.with_header(PartHeader { group: None, ..p.header.clone() })));
            }
        }
        if !cleared.is_empty() {
            let next_design = replace_parts(w.design(), &cleared);
            w.after(next_design, &ChangeEvent::parts(vec![], vec![], cleared_ids))?;
        }
    }
    // `beside` finds those it was cut out of by the record before.
    let mut rooms: Vec<Text> = vec![key.clone()];
    rooms.extend(start.rooms.iter().filter(|(_, o)| o.inside.contains(&key)).map(|(k, _)| k.clone()));
    again.rooms.extend(rooms);
    again.links.extend(touched);
    Ok(changed)
}

/// Those of a room's parts that other rooms have a use for: named by their records or joints, or a light and walls by a name another room's
/// walked space has, which the game takes for one room with it.
fn used_elsewhere(w: &Work, key: &Text, parts: &[PartId]) -> HashSet<PartId> {
    let e = w.rooms();
    let named: HashSet<PartId> = e.rooms.iter().filter(|(k, _)| *k != key).flat_map(|(_, r)| room_part_ids(r).collect::<Vec<_>>()).chain(e.links.values().flat_map(|l| link_part_ids(l).collect::<Vec<_>>())).collect();
    let d = w.design();
    let mut groups: HashSet<String> = d.parts.iter().filter(|p| p.ty == ROOM_VOID && !is_tied(p) && !parts.contains(&p.id)).map(|p| group_text(p)).collect();
    groups.extend(e.rooms.iter().filter(|(k, _)| *k != key).flat_map(|(_, r)| r.light.iter().map(|l| l.group.to_string())));
    groups.remove("");
    parts.iter().copied().filter(|id| named.contains(id) || d.parts.held(*id).is_some_and(|p| p.ty == ROOM && groups.contains(&group_text(p)))).collect()
}

impl Op for RemoveRoom {
    fn label(&self) -> String {
        "Delete room".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        remove_room(before, &self.room, &self.opts)
    }
}

impl Op for LetDrydockKeep {
    fn label(&self) -> String {
        "Reset part".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        // The walked space is made as one, so where a part of it is the user's, all of it comes back.
        let whole = self.job == OwnedJob::Walked && w.rooms().rooms.get(&self.owner).is_some() && !users_walked(&w, &self.owner)?.is_empty();
        let bring_back = take_back(&mut w, &self.owner, self.job, if whole { None } else { Some(&self.key) })?;
        let owner = vec![self.owner.clone()];
        let what = if w.rooms().rooms.get(&self.owner).is_some() { Remake { rooms: owner, bring_back, ..Remake::default() } } else { Remake { links: owner, bring_back, ..Remake::default() } };
        let start = w.rooms();
        // A path is laid again because the user asks, also where paths aren't kept up.
        let path = (self.job == OwnedJob::Path && start.rooms.get(&self.owner).is_some() && !keeps_paths(&start)).then(|| what.bring_back.clone());
        remake_beside(&mut w, &start, what)?;
        if let Some(bring_back) = path {
            remake_paths(&mut w, &self.owner, &bring_back)?;
        }
        Ok(w.finish(before))
    }
}

/// `RefitWalked` on a state.
pub fn refit_walked<'a>(before: &State, room: &RoomRef) -> Result<Made<'a>, SohError> {
    let mut w = Work::begin(before)?;
    let key = w.key(room)?;
    let r = w.room(&key)?;
    if matches!(walked_space(&r), Some(Space::Parts(_) | Space::Hull { .. })) {
        return refuse(format!("the walkable space of {} is a model of your own, so there is no drawing to fit it to again. To replace it, draw where people walk, or fit it to the room's model", r.name));
    }
    // Made from one hull part before there were rooms of all of its inside: people were kept near its floors.
    let hull = match (&r.seen, walked_space(&r)) {
        (Space::Parts(seen) | Space::Fit { of: seen, .. }, Some(Space::Fit { of, .. })) if seen == of && down_is_straight(&r) => match of[..] {
            [id] if w.design().parts.held(id).is_some_and(|p| p.ty == HULL) => Some(id),
            _ => None,
        },
        _ => None,
    };
    if let Some(id) = hull {
        let s = space_inside(&w, &InsideShape { inside: id, at: None, inset_ft: None, frame: Some(r.frame) })?;
        w.set_room(&key, RoomRecord { seen: s.seen, walked: s.walked.unwrap_or(Walked::Seen), ..(*r).clone() });
        take_inside(&mut w, &key)?;
        w.note(format!("{} is all of the inside of {} now, and goes with it.", r.name, called(&w, id)));
    } else {
        if at_hull(&r) == RoomHull::Trim {
            w.set_room(&key, RoomRecord { extra: with_at_hull(r.extra.clone(), RoomHull::Trim), ..(*r).clone() });
        }
        check_space_there(&w, &key)?;
    }
    meet_again(&mut w, &key)?;
    let owns = r.parts.iter().any(|p| p.job == OwnedJob::Walked);
    let bring_back = if owns { take_back(&mut w, &key, OwnedJob::Walked, None)? } else { vec![] };
    let start = w.rooms();
    remake_beside(&mut w, &start, Remake { rooms: vec![key], bring_back, ..Remake::default() })?;
    Ok(w.finish(before))
}

/// Makes the room fit its own walked space, the other way out of room-outgrown: its outline is read from the walked parts there are again, as
/// when it was found, and they stay as they are and are the user's. Behind plain walls the walked space alone takes the shape, as the
/// walls stand off from it.
#[derive(Clone)]
pub struct FitRoomToWalked {
    pub room: RoomRef,
}

impl Op for FitRoomToWalked {
    fn label(&self) -> String {
        "Fit Room to Walkable Space".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let mut w = Work::begin(before)?;
        let key = w.key(&self.room)?;
        let r = w.room(&key)?;
        if !matches!(walked_space(&r), Some(Space::Pieces(_) | Space::Run(_))) {
            return refuse(format!("{} isn't drawn as an outline or a path, so there is no shape to fit to its walkable space", r.name));
        }
        let mut parts = r.parts.clone();
        let ids: Vec<PartId> = parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part).filter(|id| w.design().parts.held(*id).is_some()).collect();
        let Some(space) = space_of_parts(w.design(), &r, &ids)? else {
            return refuse(format!("the walkable space of {} has no outline that could be the room's: a room's stands upright, with one floor and one ceiling. Let Drydock keep it instead, or draw the room anew", r.name));
        };
        let was = drawn_of(&r);
        let mut next = with_walked(&r, space);
        let of_walls = Sides::new(was[0].clone(), &mut next.seen);
        let of_floor = Sides::of_walked([&was[0], &was[1]], &of_walls, &mut next);
        let had = worn_anew(&w, &key, &of_walls)?;
        let mut n = 0;
        for p in parts.iter_mut().filter(|p| p.job == OwnedJob::Walked && p.part.is_some_and(|id| ids.contains(&id))) {
            n += 1;
            *p = OwnedPart { users: true, written: None, settings: Text::from(""), surfaces: None, key: format!("p{n}").into(), ..p.clone() };
        }
        // Another of Drydock's that the user deleted is no more in the room's shape.
        parts.retain(|p| p.job != OwnedJob::Walked || p.part.is_some());
        let start = w.rooms();
        w.set_room(&key, RoomRecord { parts, ..next });
        rename_sides(&mut w, &key, &of_walls, &of_floor)?;
        let left = hand_on_anew(&mut w, &key, &had)?;
        remake_beside(&mut w, &start, Remake { rooms: vec![key.clone()], ..Remake::default() })?;
        if let Some(left) = left {
            retie(&mut w, left, &[key])?;
        }
        Ok(w.finish(before))
    }
}

impl Op for RefitWalked {
    fn label(&self) -> String {
        "Fit to the room again".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        refit_walked(before, &self.room)
    }
}

// ------------------------------------------------------------------ making parts again

/// Which rooms' and links' parts are to be made again.
#[derive(Clone, Default)]
pub struct Remake {
    pub rooms: Vec<Text>,
    /// Links besides those of the rooms.
    pub links: Vec<Text>,
    /// Deleted parts to bring back, and edited ones to take over, by their key.
    pub bring_back: Vec<String>,
    /// Those of `rooms` the edit isn't about: made again because they stand beside one it is. The answer says nothing of their shape, and
    /// nothing the user deleted there comes back.
    pub quiet: Vec<Text>,
}

/// `remake` with the rooms beside those of `what`, before the edit (`start`) or now: their edges, holes and walked tops may depend on it.
pub(crate) fn remake_beside(w: &mut Work, start: &RoomsEntry, mut what: Remake) -> Result<(), SohError> {
    let of = what.rooms.len();
    beside(start, &w.rooms(), &w.design().clone(), &mut what.rooms);
    what.quiet.extend_from_slice(&what.rooms[of..]);
    // One the edit took away counted for where it stood.
    what.rooms.retain(|k| w.rooms().rooms.get(k).is_some());
    // And a joint that lost its room on one side may have gone with the one on its other side since.
    what.links.retain(|k| w.rooms().links.get(k).is_some());
    remake(w, &what)
}

/// Makes the hidden parts of some rooms and links again from their records, on the work so far. **The one order** (OUTLINE.md,
/// "How parts are made again"):
/// 1. the rooms' walked spaces: shells (shape.rs), what is cut out of them (inside.rs), light areas (light.rs), patches
///    (gravity.rs), and the tops lowered for the least slab, theirs and their neighbors';
/// 2. their plain surfaces, cut to the hull and at every opening (surfaces.rs, openings.rs);
/// 3. the links on them (links.rs `remake_link`): doorways, paths, steps;
/// 4. what depends on the ones before: edge barriers (edges.rs), barriers that block sight (sight.rs), aboard zones (aboard.rs);
/// 5. crew paths that Drydock keeps, for the rooms touched and their neighbors (paths.rs), when the ship has some and is to have them kept up.
///
/// Each room's and link's parts go through one `Work::rebuild` a pass, so numbers stay. Its notes go to the work.
///
/// A Dim room's fixes are brought up to date before it is made. Its paths come last, and a seat's area reaches to the last joint before the
/// seat: where that is another one now, the room is made once more.
pub fn remake(w: &mut Work, what: &Remake) -> Result<(), SohError> {
    if w.puts_off(what) {
        return Ok(());
    }
    let (near, mut again) = remake_once(w, what)?;
    for k in near {
        if w.rooms().rooms.get(&k).is_some() && settle_fixes(w, &k)? && !again.contains(&k) {
            again.push(k);
        }
    }
    if !again.is_empty() {
        remake_once(w, &Remake { rooms: again.clone(), quiet: again, ..Remake::default() })?;
    }
    Ok(())
}

/// The rooms it made again, with those near them; and those whose walls were made before one of their joints came apart or met again: only the new space of a room tells that of some.
fn remake_once(w: &mut Work, what: &Remake) -> Result<(Vec<Text>, Vec<Text>), SohError> {
    let mut rooms: Vec<Text> = vec![];
    what.rooms.iter().for_each(|k| if !rooms.contains(k) { rooms.push(k.clone()) });
    let asked = rooms.len();
    settle(w, &mut rooms)?;
    let mut quiet: Vec<Text> = what.quiet.iter().chain(&rooms[asked..]).cloned().collect();
    for k in rooms.iter().filter(|k| !quiet.contains(k)) {
        check_place(w, k)?;
    }
    for k in &rooms {
        settle_fixes(w, k)?;
    }
    // A joint that moved, came apart or met again has its holes elsewhere, in the walls on both its sides.
    for (k, _) in w.rooms().links.iter() {
        let on = rooms_cut_by(w, &*w.link(k)?);
        if (what.links.contains(k) || on.iter().any(|r| rooms.contains(r))) && settle_link(w, k)? {
            on.into_iter().filter(|r| w.room(r).is_ok()).for_each(|r| if !rooms.contains(&r) { rooms.push(r) });
        }
    }
    for k in &rooms {
        follow_sun(w, k, quiet.contains(k))?;
    }
    let mut recut_links = sync_rooms_hull_cuts(w, &rooms, &quiet)?;
    // 1 and 2. A top held down for another room's floor is that room's to say, so it is asked for every one that is made.
    let mut held = held_tops(w, &rooms)?;
    // The platforms of one that is held down go no higher than it.
    let more: Vec<Text> = held.iter().map(|h| h.0.clone()).filter(|k| !rooms.contains(k) && !platforms_in(&w.rooms(), k).is_empty()).collect();
    if !more.is_empty() {
        let known = rooms.len();
        rooms.extend(more);
        settle(w, &mut rooms)?;
        quiet.extend(rooms[known..].iter().cloned());
        held = held_tops(w, &rooms)?;
    }
    let back = |k: &Text| -> &[String] { if (what.rooms.contains(k) || what.links.contains(k)) && !quiet.contains(k) { &what.bring_back } else { &[] } };
    for k in &rooms {
        let at = held.iter().find(|h| h.0 == *k).map(|h| h.1);
        let had = patch_count(&*w.room(k)?);
        remake_space(w, k, at, back(k), quiet.contains(k))?;
        if leave_to_players(w, k, had)? {
            // Its patches no longer mind where crew come to a seat from.
            remake_space(w, k, at, back(k), true)?;
        }
    }
    for (k, ft) in held.iter().filter(|h| !rooms.contains(&h.0)) {
        let r = w.room(k)?;
        let Some(made) = walked_wanted(w, k, &r, Some(*ft))? else { continue };
        let was = walked_box(w, k)?;
        w.rebuild_jobs(k, &[OwnedJob::Walked], &made.0, &[])?;
        say_held(w, k, *ft, &was)?;
    }
    let recut = remake_middles(w, &rooms)?;
    // 3.
    let mut links = what.links.clone();
    for k in recut_links.drain(..) {
        if !links.contains(&k) {
            links.push(k);
        }
    }
    let mut near = rooms.clone();
    near.extend(held.iter().filter(|h| !rooms.contains(&h.0)).map(|h| h.0.clone()));
    for (k, l) in w.rooms().links.iter() {
        let ends: Vec<&Text> = l.ends.iter().filter_map(|e| if let LinkEnd::Room { room, .. } = e { Some(room) } else { None }).collect();
        if ends.iter().any(|r| rooms.contains(r)) && !links.contains(k) {
            links.push(k.clone());
        }
        if links.contains(k) {
            ends.into_iter().for_each(|r| if !near.contains(r) { near.push(r.clone()) });
        }
    }
    let mut late: Vec<Text> = vec![];
    for k in &links {
        let was = w.link(k)?.gap.is_some();
        remake_link(w, k, back(k))?;
        let l = w.link(k)?;
        if l.gap.is_some() != was {
            rooms_cut_by(w, &l).into_iter().filter(|r| w.room(r).is_ok()).for_each(|r| if !late.contains(&r) { late.push(r) });
        }
    }
    // The edges of a room, and what stops people in it, go by the ways of its platforms and by what is cut out of it.
    let e = w.rooms();
    for k in near.iter().filter_map(|k| host_of(&e, k)).chain(recut).collect::<Vec<_>>() {
        if !near.contains(&k) {
            near.push(k);
        }
    }
    // 4. A door made or gone changes the edge on its far side too.
    let has = |w: &Work, k: &Text, job: OwnedJob| w.rooms().rooms.get(k).is_some_and(|r| r.parts.iter().any(|p| p.job == job));
    for k in near.iter().filter(|k| w.rooms().rooms.get(k).is_some()).cloned().collect::<Vec<_>>() {
        remake_edges(w, &k, back(&k))?;
        let r = w.room(&k)?;
        if r.sight || has(w, &k, OwnedJob::Sight) {
            let wanted = if r.sight { sight_barriers(w, &k, &r)? } else { vec![] };
            let kept = w.rebuild_jobs(&k, &[OwnedJob::Sight], &wanted, back(&k))?;
            say_kept(w, &r, &kept);
        }
        if has(w, &k, OwnedJob::Solid) || is_filled(&r) {
            let wanted = solids_wanted(w, &k)?;
            let kept = w.rebuild_jobs(&k, &[OwnedJob::Solid], &wanted, back(&k))?;
            say_kept(w, &r, &kept);
        }
        if has(w, &k, OwnedJob::Aboard) {
            let wanted = aboard_shell(w, &k)?;
            let kept = w.rebuild_jobs(&k, &[OwnedJob::Aboard], &wanted, back(&k))?;
            say_kept(w, &r, &kept);
        }
    }
    // 5. Paths are kept up only on a ship that has some of Drydock's, and whose user hasn't turned it off.
    if keeps_paths(&w.rooms()) && w.rooms().rooms.iter().any(|(_, r)| r.parts.iter().any(|p| p.job == OwnedJob::Path)) {
        for k in near.iter().filter(|k| w.rooms().rooms.get(k).is_some()).cloned().collect::<Vec<_>>() {
            remake_paths(w, &k, back(&k))?;
        }
    }
    Ok((near, late))
}

/// How far the tops of these rooms, and of those near them, are held down for a slab under another room.
fn held_tops(w: &Work, rooms: &[Text]) -> Result<Vec<(Text, f64)>, SohError> {
    let mut held: Vec<(Text, f64)> = vec![];
    if w.rooms().rooms.len() > 1 {
        for k in rooms {
            for (other, ft) in lowered_tops(w, k)? {
                match held.iter_mut().find(|h| h.0 == other) {
                    Some(h) => h.1 = h.1.min(ft),
                    None => held.push((other, ft)),
                }
            }
        }
    }
    Ok(held)
}

fn remake_paths(w: &mut Work, key: &Text, bring_back: &[String]) -> Result<(), SohError> {
    let wanted = wanted_paths(w, key)?;
    let kept = w.rebuild_jobs(key, &[OwnedJob::Path], &wanted, bring_back)?;
    let r = w.room(key)?;
    say_kept(w, &r, &kept);
    Ok(())
}

/// What stops people at things in a room, and in one from a hull part at the other hull parts that stick into it and that nobody is led through.
fn solids_wanted(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    static SHEETS: MeshKept<Option<Arc<Mesh>>> = MeshKept::new(512);
    let r = w.room(key)?;
    let mut out = solid_barriers(w, key)?;
    let (Some(Space::Filled { of, .. }), Some(b)) = (walked_space(&r), walked_bounds(Some(w.design()), &r)) else { return Ok(out) };
    if super::inside::has_custom_walked(w, key, &r)? {
        return Ok(out);
    }
    // Never the blocks an object gets, which would stop people far from anything they see.
    let hull = |id: PartId| w.design().parts.held(id).is_some_and(|p| p.ty == HULL);
    out.retain(|x| !x.key.split('.').next().and_then(|n| n.parse().ok()).is_some_and(|n| hull(PartId(n))));
    let Ok(space) = filled(w, &r)? else { return Ok(out) };
    let mut round = Print::new();
    space.shells.iter().flat_map(|s| s.faces.shape.pos.view().iter()).for_each(|p| round.near(p));
    r.frame.iter().for_each(|x| round.put(*x));
    for p in w.design().parts.iter().filter(|p| p.ty == HULL && !of.contains(&p.id) && part_bounds(p).is_some_and(|x| meets(&x, &b))) {
        let Some(m) = list_mesh(p) else { continue };
        let Some(faces) = SHEETS.get_or(m, round.0, || Ok(sheet_in(w, &r, &space, p.id)?.and_then(|x| x.faces)))? else { continue };
        if !led_through(w, key, &r, p.id, &faces)? {
            out.push(barrier(OwnedJob::Solid, format!("{}.0", p.id), faces));
        }
    }
    Ok(out)
}

/// The rooms not made again that others are cut out of without being told so: a weightless middle, and a room that gives way (inside.rs `gives_way`). Another room that came into
/// one, moved in it or left it changes what is cut out of it. One whose space comes out as it is keeps its parts. Gives those of the second kind that changed.
fn remake_middles(w: &mut Work, made: &[Text]) -> Result<Vec<Text>, SohError> {
    let mut out = vec![];
    let e = w.rooms();
    let round: Vec<Text> = e.rooms.iter().filter(|(k, r)| !made.contains(k) && (has_middle(r) || gives_way(&e, k))).map(|(k, _)| k.clone()).collect();
    for k in round {
        let r = w.room(&k)?;
        let Some((wanted, notes)) = walked_wanted(w, &k, &r, None)? else { continue };
        let same = |x: &WantedPart| -> Result<bool, SohError> {
            let held = r.parts.iter().find(|p| p.job == x.job && *p.key.to_string() == x.key).and_then(|p| w.design().parts.held(p.part?)?.meshes().next());
            let (Some(held), Some(faces)) = (held, &x.faces) else { return Ok(false) };
            let now = transform_faces(faces, &r.frame)?;
            Ok(now.faces() == held.faces() && now.shape.pos.view().iter().zip(held.shape.pos.view().iter()).all(|(a, b)| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)))
        };
        // Only the middle depends on other rooms, or all of one that gives way.
        let all = gives_way(&e, &k);
        let middle = |k: &str| all || k.contains(".middle");
        let mut changed = wanted.iter().filter(|x| middle(&x.key)).count() != r.parts.iter().filter(|p| p.job == OwnedJob::Walked && middle(&p.key.to_string())).count();
        for x in wanted.iter().filter(|x| middle(&x.key)) {
            changed = changed || !same(x)?;
        }
        if changed {
            w.rebuild_jobs(&k, &[OwnedJob::Walked], &wanted, &[])?;
            w.notes(notes);
            if all {
                out.push(k);
            }
        }
    }
    Ok(out)
}

/// Names what the user changed and Drydock left alone.
pub(super) fn say_kept(w: &mut Work, r: &RoomRecord, kept: &[KeptOwned]) {
    let changed: Vec<String> = kept.iter().filter(|k| k.state == OwnedState::Edited).map(|k| k.key.clone()).collect();
    if !changed.is_empty() {
        w.note(format!("In {}, {} {} left as you changed {}.", r.name, listed(&changed), if changed.len() == 1 { "was" } else { "were" }, if changed.len() == 1 { "it" } else { "them" }));
    }
}

/// Steps 1 and 2 for one room.
fn remake_space(w: &mut Work, key: &Text, held: Option<f64>, bring_back: &[String], quiet: bool) -> Result<(), SohError> {
    let r = w.room(key)?;
    let was = walked_box(w, key)?;
    let walked = walked_wanted(w, key, &r, held)?;
    let mut jobs = vec![OwnedJob::Surfaces, OwnedJob::Light, OwnedJob::Lining];
    if walked.is_some() {
        jobs.push(OwnedJob::Walked);
    }
    let (mut wanted, mut notes) = walked.unwrap_or_default();
    let (mut surfaces, mut surface_notes) = surfaces_wanted_with_notes(w, key, &r)?;
    if other_parts(&r, &surfaces) {
        // Another light area has some of them now.
        let had = worn(w, std::slice::from_ref(key))?;
        let left = hand_on(w, &had, std::slice::from_ref(key), &|_| 0, &[None])?;
        retie(w, left, std::slice::from_ref(key))?;
        (surfaces, surface_notes) = surfaces_wanted_with_notes(w, key, &w.room(key)?)?;
    }
    notes.extend(surface_notes);
    let r = w.room(key)?;
    let gone = carry_paint(w, key, &surfaces)?;
    // One the user turned off is told by the edit that did.
    let on = |k: &String| match k.split(' ').next() {
        // A platform's slab goes by its floor.
        Some("floor" | "side" | "under") => r.surfaces.floor,
        Some("ceiling") => r.surfaces.ceiling,
        _ => r.surfaces.walls,
    };
    say_gone(w, &gone.into_iter().filter(on).collect::<Vec<_>>());
    wanted.extend(surfaces);
    let saved_lining: Vec<OwnedPart> = w.room(key)?.parts.iter().filter(|p| p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY).cloned().collect();
    if !saved_lining.is_empty() {
        let rest: Vec<OwnedPart> = w.room(key)?.parts.iter().filter(|p| !(p.job == OwnedJob::Lining && p.key == INNER_LINING_KEY)).cloned().collect();
        w.set_owned(key, rest);
    }
    let kept = w.rebuild_jobs(key, &jobs, &wanted, bring_back)?;
    if !saved_lining.is_empty() {
        let mut parts = w.room(key)?.parts.clone();
        parts.extend(saved_lining);
        parts.sort_by_key(|p| p.job as u8);
        w.set_owned(key, parts);
    }
    super::body_room::light_by_curves(w, key)?;
    // A platform that was made there, or moved, is told each time.
    let made_out = !quiet && was.is_none() && is_out_of_room(w, key)?;
    // Rooms within it that fill it are walked in themselves, and the notes say so.
    if (was.is_some() || made_out) && r.walked != Walked::Nowhere && walked_box(w, key)?.is_none() && (r.inside.is_empty() || has_none_by_itself(w, key, &r)?) {
        if is_out_of_room(w, key)? {
            say_out(w, key)?;
        } else if host_of(&w.rooms(), key).is_some() {
            w.note(format!("{} lies outside the walkable space of its room now, so nobody can stand on it.", r.name));
        } else if matches!(r.seen, Space::Body(_)) {
            w.note(format!("{} has too little headroom or space in its new shape to fit a walkable space (low-headroom). Raise the ceiling, widen the room, or set Walkable to Separate shape.", r.name));
        } else {
            return refuse(format!("this would leave {} with no walkable space, so nobody could walk in it: nothing in its new shape is wide and high enough for people", r.name));
        }
    }
    if !quiet {
        w.notes(notes);
        say_kept(w, &r, &kept);
        say_outgrown(w, key)?;
    }
    if let Some(ft) = held {
        say_held(w, key, ft, &was)?;
    }
    Ok(())
}

/// Whether a room has no walked space even before the platforms and the rooms in it are cut out of it.
fn has_none_by_itself(w: &Work, key: &Text, r: &Arc<RoomRecord>) -> Result<bool, SohError> {
    let Ok(all) = whole_space(w, key, r, None)? else { return Ok(false) };
    Ok(walked_parts(w.design(), w.companion(), key, &all.shells)?.parts.is_empty())
}

/// Whether some surface of a room is wanted in another Room part than the one it is in.
fn other_parts(r: &RoomRecord, wanted: &[WantedPart]) -> bool {
    let of = |key: &Text| wanted.iter().find(|x| x.surfaces.as_ref().is_some_and(|s| s.has(&key.to_string())));
    r.parts.iter().filter(|p| p.job == OwnedJob::Surfaces && !p.users && p.part.is_some()).any(|p| p.surfaces.iter().flat_map(|s| s.iter()).any(|m| of(&m.key).is_some_and(|x| p.key != *x.key.as_str())))
}

/// The box round a room's walked parts, in its frame.
fn walked_box(w: &Work, key: &Text) -> Result<Option<Bounds>, SohError> {
    let r = w.room(key)?;
    let to_room = invert_affine(&r.frame)?;
    let ids = r.parts.iter().filter(|p| p.job == OwnedJob::Walked).filter_map(|p| p.part);
    let points: Vec<Vec3> = ids.filter_map(|id| w.design().parts.held(id)).flat_map(|p| p.meshes()).flat_map(|m| m.shape.pos.view().iter().map(|p| apply_point(&to_room, p)).collect::<Vec<_>>()).collect();
    Ok(box_of(&points))
}

/// Says that a walked top is held down, when this edit is what changed it.
fn say_held(w: &mut Work, key: &Text, ft: f64, was: &Option<Bounds>) -> Result<(), SohError> {
    let now = walked_box(w, key)?;
    let top = |b: &Option<Bounds>| b.as_ref().map_or(f64::NEG_INFINITY, |b| b.max[2]);
    if now.is_some() && top(&now) <= ft + 0.01 && (top(&now) - top(was)).abs() > 0.01 {
        let name = w.room(key)?.name.clone();
        w.note(format!("The top of the walkable space of {name} is held down to {} over its floor, so that a slab stays between it and the next room.", long(ft)));
    }
    Ok(())
}

/// The edge barriers of a room, made again.
pub fn remake_edges(w: &mut Work, key: &Text, bring_back: &[String]) -> Result<(), SohError> {
    let r = w.room(key)?;
    let mut wanted = edge_barriers(w.design(), w.companion(), key, &r)?;
    wanted.extend(under(w, key, &r)?);
    let kept = w.rebuild_jobs(key, &[OwnedJob::Edge], &wanted, bring_back)?;
    say_kept(w, &r, &kept);
    Ok(())
}

/// Painted surfaces brought to their new shape before the rest is made: the user's triangles go with the corners, and the record says
/// that this is now the shape Drydock wrote. `rebuild_owned` then finds them as they should be and keeps the paint. Gives the painted ones
/// the room has no more.
fn carry_paint(w: &mut Work, key: &Text, wanted: &[WantedPart]) -> Result<Vec<String>, SohError> {
    let o = w.owner(key)?;
    let painted: Vec<HeldSurface> = held_surfaces(w.design(), &o)?.into_iter().filter(|h| h.follows && h.painted).collect();
    if painted.is_empty() {
        return Ok(vec![]);
    }
    let is_wanted = |h: &HeldSurface| wanted.iter().any(|x| x.surfaces.as_ref().is_some_and(|s| s.has(&h.key.to_string())));
    let gone = painted.iter().filter(|h| !is_wanted(h)).map(|h| h.key.to_string()).collect();
    let to_room = invert_affine(&o.frame)?;
    let mut parts = o.parts.clone();
    for p in parts.iter_mut().filter(|p| p.surfaces.is_some()) {
        let Some(want) = wanted.iter().find(|x| x.job == p.job && p.key == *x.key.as_str()) else { continue };
        let (Some(faces), Some(of), Some(id)) = (&want.faces, &want.surfaces, p.part) else { continue };
        let Some(mut mesh) = w.design().parts.held(id).and_then(|x| x.meshes().next().cloned()) else { continue };
        let mut marks = p.surfaces.as_ref().map_or(vec![], |m| (**m).clone());
        let mut new: Vec<(HashSet<u32>, Arc<Mesh>)> = vec![];
        for h in painted.iter().filter(|h| h.part == id) {
            let (Some(mine), Some(mark)) = (of.get(&h.key.to_string()), marks.iter_mut().find(|m| m.key == h.key)) else { continue };
            let goal = some_faces(faces, mine);
            let written = written_of(&goal, &identity());
            let old = transform_faces(&some_faces(&mesh, &h.faces), &to_room)?;
            if matches_written(&old, &identity(), &written) {
                continue;
            }
            // With a corner more or less, as when a door comes or goes, the painted faces are cut to the new shape.
            let carried = match corners_moved(&mark.written, &written) {
                Some(moved) => carry_surface(&old, &goal, &moved)?,
                None => wear(&goal, &[&old])?,
            };
            new.push((h.faces.iter().copied().collect(), transform_faces(&carried, &o.frame)?));
            mark.written = Arc::new(written);
        }
        if new.is_empty() {
            continue;
        }
        let mut b = MeshBuilder::new(0, 0);
        for f in (0..mesh.faces()).filter(|f| !new.iter().any(|n| n.0.contains(f))) {
            b.copy_face(&mesh, f);
        }
        for (_, m) in &new {
            b.copy_faces(m, 0..m.faces());
        }
        mesh = b.finish(Some(&mesh));
        w.replace_faces(id, &mesh)?;
        p.surfaces = Some(Arc::new(marks));
    }
    w.set_owned(key, parts);
    Ok(gone)
}

pub(crate) fn some_faces(m: &Arc<Mesh>, of: &[u32]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(0, of.len());
    for f in of {
        b.copy_face(m, *f);
    }
    b.finish(Some(m))
}

/// Whether one down can't serve a whole room, going by its record.
fn down_turns(r: &RoomRecord) -> bool {
    let level = |s: &Space| match s {
        Space::Run(run) => run.legs.iter().all(|l| l.roll.is_none_or(|x| x == 0.0) && l.to[2] == run.start[2]),
        s => pieces_of(s).iter().all(|p| p.floor.x == 0.0 && p.floor.y == 0.0),
    };
    let run_down = |s: &Space| matches!(s, Space::Run(run) if run.down.as_ref().is_some_and(|d| !matches!(d, GravityDown::Flat { .. })));
    let Some(space) = walked_space(r) else { return false };
    r.gravity.len() > 1
        || run_down(space)
        || r.gravity.iter().any(|g| {
            g.pieces.is_some()
                || match g.down {
                    GravityDown::Flat { .. } => false,
                    GravityDown::Floor => !level(space),
                    _ => true,
                }
        })
}

/// Whether one down, or each floor's own, serves the whole room, so that its walked space isn't made patch by patch.
pub(super) fn down_is_straight(r: &RoomRecord) -> bool {
    r.gravity.iter().all(|g| !g.on || matches!(g.down, GravityDown::Flat { .. } | GravityDown::Floor))
}

/// The walked parts of a room, and what its shape has to say.
type Walks = (Vec<WantedPart>, Vec<String>);

/// The walked parts a room wants, none over a part of the user's. None at all: its hull gives it no space any more, and it keeps the parts it has (keeps_to_part.rs says so).
fn walked_wanted(w: &Work, key: &Text, r: &Arc<RoomRecord>, held: Option<f64>) -> Result<Option<Walks>, SohError> {
    let Some((wanted, notes)) = walked_drawn(w, key, r, held)? else { return Ok(None) };
    Ok(Some((not_over_theirs(w, key, wanted)?, notes)))
}

fn walked_drawn(w: &Work, key: &Text, r: &Arc<RoomRecord>, held: Option<f64>) -> Result<Option<Walks>, SohError> {
    let Some(space) = walked_space(r) else { return Ok(Some((vec![], vec![]))) };
    let Ok(Shells { mut shells, mut notes }) = whole_space(w, key, r, held)? else { return Ok(None) };
    let straight = down_is_straight(r);
    // A fit under a turning down is made patch by patch, so what stands in it is cut out of its patches; out of any other space before it
    // is cut up. The slices of a corridor that rolls or climbs are made from its path, so it is the same with them.
    let fit = matches!(space, Space::Fit { .. } | Space::Filled { .. } | Space::Body(_)) && !straight || matches!(space, Space::Run(_)) && down_turns(r);
    let inner = cutters_of(w, key)?;
    // A drawn room that no platform is cut out of was never cut up for its faces, and stays as it is.
    let split = straight && (is_filled(r) || host_of(&w.rooms(), key).is_some() || inner.iter().any(|c| !matches!(c, Cutter::Room(_))));
    if !inner.is_empty() && !fit {
        let cut = without(w, key, shells, &inner)?;
        shells = cut.shells;
        notes.extend(cut.notes);
        for again in rooms_again(w, key)? {
            let rest: Vec<Cutter> = inner.iter().filter(|c| !matches!(c, Cutter::Platform(k) if again.but.contains(k))).cloned().collect();
            let cut = without(w, key, again.shells, &rest)?;
            shells.extend(cut.shells);
            notes.extend(cut.notes);
        }
    }
    let made = walked_parts(w.design(), w.companion(), key, &shells)?;
    notes.extend(made.notes);
    let middle = if made.parts.iter().any(|p| p.middle) { in_the_middle_of(w, key)? } else { vec![] };
    let mut out: Vec<WantedPart> = vec![];
    for p in made.parts {
        let mut others: Vec<Cutter> = if fit { inner.clone() } else { vec![] };
        if p.middle {
            others.extend(middle.iter().cloned().map(Cutter::Room).filter(|c| !inner.contains(c)));
        }
        let mut cut = if others.is_empty() {
            vec![p.shell]
        } else {
            let cut = without(w, key, vec![p.shell], &others)?;
            notes.extend(cut.notes);
            cut.shells
        };
        if split {
            cut = split_under(cut, WALKED_FACES.quiet, &p.up.unwrap_or([0.0, 0.0, 1.0]))?;
        }
        let gravity = f64::from(if p.up.is_some() { G_ARTIFICIAL } else { G_ZERO });
        let up = apply_vector(&r.frame, &p.up.unwrap_or([0.0, 0.0, 1.0])).map(|x| x + 0.0);
        let group = r.light.get(p.light).map_or_else(|| r.name.to_string(), |l| l.group.to_string());
        for s in &cut {
            let settings = settings([
                ("gravity", SettingValue::Num(gravity)),
                ("gravity_up", SettingValue::Vec3(up)),
                ("access", SettingValue::Num(f64::from(r.access))),
            ]);
            out.push(WantedPart { job: OwnedJob::Walked, key: s.key.clone(), ty: ROOM_VOID, faces: Some(void_faces(&s.faces)?), ends: None, facing: None, group: group.clone(), settings, surfaces: None });
        }
    }
    Ok(Some((out, notes)))
}

/// Total triangle area of all plain `"floor ..."` surfaces in `s`.
fn floor_area(s: &Surfaces) -> f64 {
    let pos = s.faces.shape.pos.view();
    let mut total = 0.0;
    for (k, faces) in s.of.iter() {
        if k.split(' ').next() != Some("floor") {
            continue;
        }
        for &f in faces {
            for t in pos.tris_of(s.faces.tris(f)) {
                let [a, b, c] = t.map(|p| *p);
                total += length(&crate::vec3::cross(&crate::vec3::sub(&b, &a), &crate::vec3::sub(&c, &a))) * 0.5;
            }
        }
    }
    total
}

/// The part of a room's own that has the shafts from its windows out to the hull (window_reveal.rs).
pub(super) const WINDOW_SHAFTS: &str = "windows";

/// The Room parts a room wants: one a light area, with the plain surfaces of its pieces, cut to the hull and at every opening. One
/// without any carries the light on a small triangle.
pub(super) fn surfaces_wanted(w: &Work, key: &Text, r: &Arc<RoomRecord>) -> Result<Vec<WantedPart>, SohError> {
    Ok(surfaces_wanted_with_notes(w, key, r)?.0)
}

fn surfaces_wanted_with_notes(w: &Work, key: &Text, r: &Arc<RoomRecord>) -> Result<(Vec<WantedPart>, Vec<String>), SohError> {
    let platform = host_of(&w.rooms(), key).is_some();
    // Nor the light of its own that it may have: nobody is in it, and a part outside of the hull is refused by the game.
    if platform && is_out_of_room(w, key)? {
        return Ok((vec![], vec![]));
    }
    let mut plain = if platform { slab(w, key, r)? } else { plain_surfaces(r)? };
    let bare = Surfaces { of: JsMap::new(), ..plain.clone() };
    let mut notes = vec![];
    if !plain.of.is_empty() {
        if at_hull(r) == RoomHull::Trim {
            if let Some(hull) = hull_round(w, r)? {
                let before_floor = floor_area(&plain);
                plain = cut_to_hull(&plain, &hull)?;
                let after_floor = floor_area(&plain);
                if before_floor > 1e-3 && after_floor < before_floor * 0.25 {
                    let how = if after_floor <= 1e-3 { "all" } else { "most" };
                    notes.push(format!(
                        "Trimming {} to the hull removed {how} of its floor because the floor sits outside or below the hull at this height. Raise the floor, or switch Hull overlap to Keep room or Cut hull.",
                        r.name
                    ));
                }
            }
        }
        if !r.inside.is_empty() {
            plain = seen_round_inner(w, key, &plain)?;
        }
        plain = super::canopy::cut_surfaces_around_canopies(w, r, &plain)?;
        if !w.rooms().links.is_empty() {
            let mut openings: Vec<Opening> = openings_of(w.companion(), key)?.into_iter().map(|o| o.1).collect();
            if platform {
                openings.extend(openings_under(&openings));
            }
            openings.extend(onto_platforms(w, key, r)?);
            if !openings.is_empty() {
                plain = cut_openings(&plain, &openings)?;
            }
            // A lift's car brings its own floor.
            let cars: Vec<String> = car_pieces(w.companion(), key).iter().map(|p| format!("floor {p}")).collect();
            if !cars.is_empty() {
                plain.of = plain.of.iter().filter(|(k, _)| !cars.contains(k)).map(|(k, f)| (k.clone(), f.clone())).collect();
            }
        }
    }
    plain = looked(w, r, plain)?;
    // "wall p1.3" is of piece p1.
    let piece = |k: &str| k.split(' ').nth(1).and_then(|k| k.split('.').next()).unwrap_or("").to_owned();
    let area_of = |k: &str| r.light.iter().skip(1).position(|l| l.pieces.iter().flatten().any(|p| *p == *piece(k).as_str())).map_or(0, |i| i + 1);
    // A platform in its room's light carries none.
    let shared = r.light.len() > 1 || light_follows(r) || r.light.iter().any(|l| w.rooms().rooms.iter().any(|(k, o)| k != key && !light_follows(o) && o.light.iter().any(|x| x.group == l.group)));
    let mut out = vec![];
    // The areas with no surface left whose part has faces of the user's: it stays, and carries the light.
    let kept: Vec<String> = if (0..r.light.len()).any(|i| r.parts.iter().any(|p| p.job == OwnedJob::Surfaces && p.key == *format!("a{}", i + 1).as_str()) && !plain.of.keys().any(|k| area_of(k) == i)) {
        let o = w.owner(key)?;
        room_parts(w.design(), &o)?.into_iter().filter(|p| p.follows && !p.users.is_empty()).map(|p| o.parts[p.at].key.to_string()).collect()
    } else {
        vec![]
    };
    for (i, l) in r.light.iter().enumerate() {
        let mut b = MeshBuilder::new(0, 0);
        let mut of = JsMap::new();
        for (k, faces) in plain.of.iter().filter(|(k, _)| area_of(k) == i) {
            of.set(k.clone(), faces.iter().map(|f| b.copy_face(&plain.faces, *f)).collect::<Vec<u32>>());
        }
        // The triangle is a part of another name: a part whose surfaces are all gone can't be told from one the user emptied.
        let (key, faces, surfaces) = match (of.is_empty() && !kept.contains(&format!("a{}", i + 1)), shared) {
            (false, _) => (format!("a{}", i + 1), b.finish(None), Some(of)),
            // light_carriers knows whether another room has it.
            (true, true) => continue,
            (true, false) if bare.faces.faces() == 1 => (format!("light a{}", i + 1), bare.faces.clone(), None),
            (true, false) => (format!("light a{}", i + 1), plain_surfaces(&Arc::new(RoomRecord { surfaces: NO_SURFACES, ..(**r).clone() }))?.faces, None),
        };
        let (ty, settings) = seen_as(r, i);
        out.push(WantedPart { job: if surfaces.is_some() { OwnedJob::Surfaces } else { OwnedJob::Light }, key, ty, faces: Some(faces), ends: None, facing: None, group: l.group.to_string(), settings, surfaces });
    }
    if shared {
        out.extend(light_carriers(w.design(), w.companion(), key)?);
    }
    if let (false, Some(faces)) = (platform, super::window_reveal::shafts(w, r, &plain.faces)?) {
        let group = r.light.first().map_or_else(|| r.name.to_string(), |l| l.group.to_string());
        out.push(WantedPart { job: OwnedJob::Lining, key: WINDOW_SHAFTS.to_owned(), ty: MESH, faces: Some(faces), ends: None, facing: None, group, settings: JsMap::new(), surfaces: None });
    }
    Ok((out, notes))
}

/// The kind and the settings of the part that shows the surfaces of a room's light area `i`: a Room part, which lights its group, or a Mesh in the group of another one's (platforms.rs, "Its light").
pub(super) fn seen_as(r: &RoomRecord, i: usize) -> (u8, JsMap<String, SettingValue>) {
    if i == 0 && light_follows(r) { (MESH, JsMap::new()) } else { (ROOM, r.light.get(i).map_or_else(JsMap::new, light_settings)) }
}

/// The openings onto a room's platforms, in the room's frame: they are in its walls.
fn onto_platforms(w: &Work, key: &Text, r: &RoomRecord) -> Result<Vec<Opening>, SohError> {
    let e = w.rooms();
    let to_room = invert_affine(&r.frame)?;
    let mut out = vec![];
    for k in platforms_in(&e, key) {
        let to = multiply(&to_room, &w.room(&k)?.frame);
        let joints = openings_of(w.companion(), &k)?.into_iter().filter(|(l, _)| e.links.get(l).is_some_and(|l| is_joint(l)));
        out.extend(joints.map(|(_, o)| o.moved(&to)));
    }
    Ok(out)
}

/// Whether the user painted or changed any of a room's plain surfaces.
fn touched(w: &Work, key: &Text) -> Result<bool, SohError> {
    let states = states_of(w.design(), &w.owner(key)?)?;
    Ok(states.iter().any(|s| s.job == OwnedJob::Surfaces && (s.painted || s.state != OwnedState::Follows)))
}

/// The look of what is made now: with pictures of their own for floor and ceiling, or with the walls' everywhere, which takes no slot more; or
/// `plain`, one flat color.
pub(super) fn fresh_look(d: &Design, own_pictures: bool, plain: bool) -> RoomLook {
    let slot = |p: &Picture| if own_pictures && !plain { p.slot_in(d) } else { 0 };
    RoomLook { feet: TILE_FT, floor: slot(&FLOOR), ceiling: slot(&CEILING), plain }
}

/// The look a record has, on the slots its pictures are on now. A slot the user gave another picture stays the room's while some of the
/// room is on it; a picture that went to another slot, or a room placed in another ship, is followed there; else slot 0.
pub(super) fn look_now(d: &Design, extra: &Extra, parts: &[OwnedPart]) -> Option<RoomLook> {
    let look = look_in(extra)?;
    let on = |slot: u8| {
        let mut meshes = parts.iter().filter(|p| p.job == OwnedJob::Surfaces).filter_map(|p| d.parts.held(p.part?)).flat_map(|p| p.meshes());
        meshes.any(|m| (0..m.attrs.blocks()).any(|b| decode_face_attr(m.attrs.block(b)).is_ok_and(|a| masked_tex_index(a.tex_index) == slot)))
    };
    let now = |slot: u8, p: &Picture| if slot == 0 || p.shows_on(d, slot) || on(slot) { slot } else { (2..PALETTE_SIZE as u8).find(|s| p.shows_on(d, *s)).unwrap_or(0) };
    Some(RoomLook { floor: now(look.floor, &FLOOR), ceiling: now(look.ceiling, &CEILING), ..look })
}

/// How much a plain ceiling in a room with Bright light glows by itself, as a face's self-illumination.
///
/// The game's room light is an ambient of 0.7 (OpenShoresMain@063e763 src/lib/graphics/augllight.h:195-198) in the color of a daylight tube,
/// 249, 251, 255 (src/lib/graphics/augllight.cpp:41, taken at src/lib/atom/entities/vehicles/dasc.cpp:6903-6907), and a face has
/// `(n . up + 1) / 2` of it (src/lib/graphics/resources/shaders/H_SunLight.glsl:371), with the ship's up (dasc.cpp:18065). So a floor has all of
/// it, a wall half, and a ceiling nothing: it is black. Self-illumination takes a face's light that share of the way to full
/// (src/lib/graphics/resources/shaders/Sc.f.glsl:88), so on a ceiling it is the light itself. Half of the ambient, by its three channels' mean,
/// is 0.345: a ceiling as bright as the walls, before their pictures. Worked out from the source, and to be measured in Preview.
pub(super) const CEILING_GLOW: f64 = 0.345;

/// The same in a room with another light: as much less as its walls have.
pub(super) fn ceiling_glow(light: InteriorLight) -> f32 {
    let of = |l: InteriorLight| ambient_of(l).iter().sum::<f64>();
    (CEILING_GLOW * of(light) / of(InteriorLight::Bright)) as f32
}

/// A surface's key, "ceiling p1", and whether it is one.
pub(super) fn is_ceiling(key: &str) -> bool {
    key.split(' ').next() == Some("ceiling")
}

/// The light in the part of a room that a surface is of.
pub(super) fn light_of_surface(r: &RoomRecord, key: &str) -> InteriorLight {
    let piece = key.split(' ').nth(1).and_then(|k| k.split('.').next()).unwrap_or("");
    let own = r.light.iter().skip(1).find(|l| l.pieces.iter().flatten().any(|p| *p == *piece));
    own.or(r.light.first()).map_or(InteriorLight::Bright, |l| l.light)
}

/// A mesh with some of its faces glowing this much, or not at all; the rest of their looks stays.
pub(super) fn with_glow(m: &Arc<Mesh>, faces: &[(u32, Option<f32>)]) -> Result<Arc<Mesh>, SohError> {
    let new = faces.iter().map(|(f, glow)| Ok((*f, encode_face_attr(&FaceAttr { self_illumination: *glow, ..decode_face_attr(m.attr(*f))? })))).collect::<Result<Vec<_>, SohError>>()?;
    let mut c = Columns::of(m);
    c.set_attrs(new.iter().map(|(f, a)| (*f, &a[..])));
    Ok(c.finish(Some(m)))
}

/// What a light area says of its Room part.
pub(super) fn light_settings(l: &LightArea) -> JsMap<String, SettingValue> {
    let light = match l.light {
        InteriorLight::Dark => 0.0,
        InteriorLight::Bright => 1.0,
        InteriorLight::Dim => 2.0,
    };
    settings([("light", SettingValue::Num(light)), ("sunlit", SettingValue::Bool(l.sunlit))])
}

pub(super) const NO_SURFACES: RoomSurfaces = RoomSurfaces { floor: false, walls: false, ceiling: false };

/// A room's plain surfaces in the look its record has, its ceiling glowing.
fn looked(w: &Work, r: &RoomRecord, mut plain: Surfaces) -> Result<Surfaces, SohError> {
    if let Some(look) = look_now(w.design(), &r.extra, &r.parts) {
        plain = in_look(&plain, &look);
    }
    if ceiling_glows(r) {
        let faces: Vec<(u32, Option<f32>)> = plain.of.iter().filter(|(k, _)| is_ceiling(k)).flat_map(|(k, l)| l.iter().map(|f| (*f, Some(ceiling_glow(light_of_surface(r, k))))).collect::<Vec<_>>()).collect();
        plain.faces = with_glow(&plain.faces, &faces)?;
    }
    Ok(plain)
}

/// The parts a room wants, steps 1 and 2 of `remake`, in the room's frame.
pub fn wanted_of_room(w: &Work, key: &Text) -> Result<Vec<WantedPart>, SohError> {
    let r = w.room(key)?;
    let held = if w.rooms().rooms.len() > 1 { lowered_tops(w, key)?.into_iter().find(|h| h.0 == *key).map(|h| h.1) } else { None };
    let mut out = walked_wanted(w, key, &r, held)?.unwrap_or_default().0;
    out.extend(surfaces_wanted(w, key, &r)?);
    Ok(out)
}

/// A group name for a new room's parts: its name when no part has it, else the name and a number.
pub fn free_group(w: &Work, name: &Text) -> String {
    let kept: Vec<String> = w.rooms().rooms.iter().flat_map(|(_, r)| r.light.iter().map(|l| l.group.to_string())).collect();
    unused_group(w.design(), kept.into_iter(), &name.to_string())
}

/// `name` when no part has it for its group, nor `kept` has it, else the name and a number.
pub(crate) fn unused_group(d: &Design, kept: impl Iterator<Item = String>, name: &str) -> String {
    let used: HashSet<String> = d.parts.iter().map(|p| group_text(p)).chain(kept).chain(super::rename::TAKEN_GROUPS.map(str::to_owned)).collect();
    numbered(name, &|n| used.contains(n))
}

/// A room's name when no other room has it, ignoring case, else "Name 2"; "Room 3" goes on with "Room 4".
pub fn free_name(w: &Work, name: &Text) -> Text {
    let used: HashSet<String> = w.rooms().rooms.iter().map(|(_, r)| r.name.to_string().to_lowercase()).collect();
    Text::from(numbered(&name.to_string(), &|n| used.contains(&n.to_lowercase())))
}

/// `free_name` of a name a caller gave, which has to be one: the record's reader takes no blank one.
pub(super) fn named(w: &Work, name: &Text) -> Result<Text, SohError> {
    if name.to_string().chars().all(crate::js::jsnum::is_js_whitespace) {
        return refuse("a room needs a name, not an empty one");
    }
    Ok(free_name(w, name))
}

pub(super) fn numbered(name: &str, used: &dyn Fn(&str) -> bool) -> String {
    // A number the name ends in is counted on, so that no name ends in two.
    let last = name.rsplit_once(' ').and_then(|(a, n)| Some((a, n.parse::<u32>().ok()?))).filter(|(a, _)| !a.trim().is_empty());
    let (base, from) = last.map_or((name, 2), |(a, n)| (a, u64::from(n) + 1));
    let more = (from..).map(|k| format!("{base} {k}"));
    std::iter::once(name.to_owned()).chain(more).find(|n| !used(n)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::numbered;

    #[test]
    fn a_name_that_ends_in_a_number_counts_on() {
        let next = |name: &str, used: &[&str]| numbered(name, &|n| used.contains(&n));
        assert_eq!(next("Room 3", &["Room 1", "Room 3", "Room 4"]), "Room 5");
        assert_eq!(next("Cabin", &["Cabin"]), "Cabin 2");
        assert_eq!(next("7", &["7"]), "7 2");
        assert_eq!(next("Room 3", &[]), "Room 3");
    }
}
