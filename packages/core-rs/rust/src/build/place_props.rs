// SPDX-License-Identifier: MIT
//! Placing props from a prop library (build/place-props.ts): the copies, their rooms, slots, ties and door records, and the
//! prop as a design last read it, compared with the library's now.

use crate::companion::game_textures::{carried, images_of};
use crate::api::plain;
use crate::build::door_builder::room_of_void;
use crate::build::doorway::{door_sides, FoundSide};
use crate::build::pictures::{bring, cached_slots, carry, cost_of, Brought, Incoming, PlacingCost};
use crate::build::kit::{box_of_parts, check_copied, check_part_room, check_placements, described, every_face, faces_of, held_parts, id_texts, list_carried, matrix_in, quoted_text, stores_group, triangles_in, used_slots, with_added, CarriedSlot, NewIds, SlotWords};
use crate::build::part_modules::part_module;
use crate::build::paste::{ties_of, with_ties};
use crate::build::paths::GENERATED_PATH_GROUP;
use crate::build::prop_part_types::{prop_part_type, prop_parts_problem, saved_room_problem, PropPartTypeGroup};
use crate::build::room_at::{door_leaf_of, group_of_side, room_group_at};
use crate::build::rooms::{group_text, num_setting, text_of_value};
use crate::build::ties::tied_refs;
use crate::checks::data::sys;
use crate::checks::problem::M3;
use crate::checks::volumes::{allocations, VolumeKey};
use crate::companion::doors::{door_record_of, follow_door_records, record_value, with_door_record};
use crate::build::carry_stacks::{carry_stacks, Copied, Sheets};
use crate::companion::placed_props::{cache_part, cache_slot, cached_parts, cached_parts_of, library_path_problem, placed_problem, placed_props_of, with_placed_props};
use crate::companion::part_names::trimmed_part_name;
use crate::companion::prop_library::{frame_of, library_of};
use crate::companion::text::read_companion;
use crate::companion::types::{empty_companion, CachedProp, CachedSet, Checked, DoorMade, DoorRecord, LibraryRef, PlacedPart, PlacedProp, PlacedProps, PropDef, PropLibrary};
use crate::companion::{Companion, IdMap, Raster, Rec, SurfaceEntry, Text};
use crate::format::clamp::clamp_notes;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{Slot, PALETTE_SIZE};
use crate::format::part_types::{BERTH_NAME, DOOR, HULL, MESH, PANEL_FTL_DRIVE, PANEL_WEAPON, PATH_WALK, ROOM_VOID, STATUS_LIFE_SUPPORT};
use crate::format::parts::{part_type_name, write_state_body, Part, PartBody, PartHeader, PartId, BIT_HIDE, BIT_LOCK};
use crate::geometry::leaf_frame::LeafFrame;
use crate::geometry::rasterise::FUZZ;
use crate::given::TypeOrName;
use crate::interior::platforms::{say_nowhere, to_their_rooms};
use crate::interior::saved_rooms::{self, cached_room, copy_names, put_rooms, record_parts, rename_parts, rooms_of, rooms_of_cache, set_placed_room, Placing};
use crate::interior::make::{remake_beside, Remake};
use crate::interior::room_light::{baked_in, baked_of, told_of_copies};
use crate::interior::contents::RoomSpace;
use crate::interior::extent::space_corners;
use crate::interior::work::Work;
use crate::js::json::{stringify, Map};
use crate::js::jsnum::{js_max, js_min, js_round, parse_js_number, to_js_string};
use crate::js::jsstr::cmp_utf16;
use crate::js::map::{JsMap, JsSet};
use crate::knowledge::parts::part_reference;
use crate::mesh::Mesh;
use crate::model::args::{field, in_front, js_text, FromValue};
use crate::model::change::{ChangeEvent, PartIds};
use crate::model::commands::{check_matrix, check_part_round_trip, copy_part_as};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::{identity, invert_affine, multiply, Mat4};
use crate::model::state_parts::{decode_door, decode_landing_gear, decode_lift, decode_state_meshes, decode_turret, Silhouette, DOOR_OPEN};
use crate::model::transform::moved_mark_offsets;
use crate::planned::Makers;
use crate::texture::fonts::give_own_font;
use crate::texture::make_room::climb;
use crate::texture::paint::files::{read_layers, LayerBytes, ReadLayersO, ReadLayersOf};
use crate::texture::surface_state::with_entry;
use crate::vec3::{Bounds, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("placeProps", |a, _| {
        let lib = LibraryInput::from_value(&a.value(0)?.unwrap_or(Value::Undef), "placeProps")?;
        let placements = a.value(1)?.unwrap_or(Value::Undef);
        check_placements(&placements, "placeProps", "a list of { prop, matrix, roomGroup, backGroup? }")?;
        let linked = match a.value(2)? {
            None | Some(Value::Undef) => true,
            Some(Value::Bool(b)) => b,
            Some(_) => return Err(plain::must_be("placeProps: linked", "true (linked to the library, the default) or false (appended)")),
        };
        Ok(Arc::new(PlacePropsCommand { lib, placements, linked }))
    });
}

/// A library as read: its design, its companion and its ref from this design's folder.
#[derive(Clone)]
pub struct LibraryInput {
    pub design: Arc<Design>,
    pub companion: Arc<Companion>,
    pub path: String,
    /// Its pictures come whole, each once, however little a face shows: Drydock's furniture set, whose pieces share their
    /// sheets and would else bring a part of one again and again.
    pub whole: bool,
}

/// One placement: the prop's key, the matrix that moves it from the prop's frame, the room group its room parts take
/// (null keeps the library's), and for a door prop the group of the room behind it (its Back; null keeps the library's).
#[derive(Clone)]
pub struct PropPlacement {
    pub prop: String,
    pub matrix: Mat4,
    pub room_group: Option<String>,
    pub back_group: Option<String>,
}

/// A prop as listed for placing: its key, name, the library part ids of its members, its box in its own frame, and why it
/// can't be placed (null when it can).
#[derive(Clone)]
pub struct PropListing {
    pub key: String,
    pub name: String,
    pub part_ids: Vec<PartId>,
    pub bounds: Bounds,
    pub problem: Option<String>,
}

/// What refuses a placement.
pub const PLACE_PROP_WHAT: &str = "can't place the prop";
/// Refused for a design that is itself a prop library: props don't nest.
pub const PROPS_INTO_LIBRARY: &str = "props can't be placed into a prop library";
/// Why a library part can't be placed or updated, after its name: its part version is older than the group field.
pub const GROUP_NOT_STORED: &str = "is from an old part version, and its version stores no group";
/// Refused for an empty list of placements.
pub const NO_PROPS_TO_PLACE: &str = "there are no props to place";

const NOTHING_CHANGED: &str = "Nothing was changed.";

/// Refused for a library design whose companion holds no props.
pub fn not_a_library_refusal(path: &str) -> String {
    format!("{} isn't a prop library: its companion holds no props", quoted_text(path))
}

/// Refused for a prop key the library lacks, naming the props it has.
pub fn no_such_prop_refusal(key: &str, lib: &PropLibrary) -> String {
    let have: Vec<String> = lib.props.iter().map(|(k, p)| format!("\"{}\" ({})", text_of(&p.name), text_of(k))).collect();
    let known = if have.is_empty() { "it has no props".to_owned() } else { format!("its props are {}", have.join(", ")) };
    format!("the library has no prop {}; {known}", quoted_text(key))
}

/// The note for a placement whose room parts kept the library's group, as no room was chosen for them.
pub fn prop_room_kept_note(prop: &str) -> String {
    format!("No room was chosen for the prop \"{prop}\", so its room parts keep the group they have in the library.")
}

/// The note for a placed door prop whose sides `sides` kept the library's group, as no room was found or chosen for them.
/// Draft for the owner's text pass.
pub fn prop_sides_kept_note(prop: &str, sides: &[PlacedRoomsUnfound]) -> String {
    match sides {
        [one] => format!("No room was found or chosen for the {} of the door in the prop \"{prop}\", so its room parts there keep the group they have in the library.", one.name()),
        _ => format!("No room was found or chosen for either side of the door in the prop \"{prop}\", so its room parts keep the group they have in the library."),
    }
}

/// The game's title for a part type ('FTL Drive Service Panel'), or its type name.
fn title_of(ty: u8) -> String {
    part_reference(&TypeOrName::Type(f64::from(ty))).map_or_else(|_| part_type_name(ty).to_owned(), |r| r.title.clone())
}

/// What a fitting's tie names, by part type: the parts the game reads it against (auscparts.h's m_PartId comments,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:5691, 5890, 6317, 13850), and the report's finalize check for
/// a service panel tied to nothing (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:1612-1627).
fn tie_needs(ty: u8) -> Option<&'static str> {
    match ty {
        PANEL_FTL_DRIVE => Some("the engineer station of the FTL drive it serves"),
        PANEL_WEAPON => Some("the fire control station of the weapon bay it serves"),
        STATUS_LIFE_SUPPORT => Some("the room void whose life support it shows"),
        BERTH_NAME => Some("the berth it names"),
        _ => None,
    }
}

/// The note for a placed fitting tied to nothing, as its tie named a part outside the prop: what to tie it to. Draft for
/// the owner's text pass, with TIE_NEEDS.
pub fn prop_tie_needed_note(prop: &str, ty: u8, id: PartId) -> String {
    format!("{} {id} from the prop \"{prop}\" is tied to nothing here. Tie it to {}.", title_of(ty), tie_needs(ty).unwrap_or("the part it serves"))
}

/// The note for a placed bay or FTL drive: it starts with no volume. Draft for the owner's text pass.
pub fn prop_no_volume_note(prop: &str, ftl: bool, id: PartId) -> String {
    format!("{} {id} from the prop \"{prop}\" has 0 {M3} until you give it volume.", if ftl { "FTL drive" } else { "Weapon bay" })
}

/// The note for shield or sensor stations that don't count, the ship using the module of `first` alone. Draft for the
/// owner's text pass.
pub fn prop_not_counting_note(system: &str, first: PartId, others: &[PartId]) -> String {
    let who = match others {
        [one] => format!("station {one} doesn't"),
        [rest @ .., last] => format!("stations {} and {last} don't", id_texts(rest).join(", ")),
        [] => "stations  and undefined don't".to_owned(),
    };
    format!("The ship uses one {system} module, the one in {system} station {first}, so {who} count while {first} stands.")
}

/// The notes on working parts just placed (`placed`, by placed part id to its prop's name) in `d`, the design after the
/// step: a fitting the game reads against another part and tied to nothing (propTieNeededNote), a bay or FTL drive with
/// no volume (propNoVolumeNote), and a shield or sensor station among them while another stands, or one taking the place
/// of the station that counted (propNotCountingNote).
fn working_part_notes(d: &Arc<Design>, placed: &JsMap<PartId, String>) -> Result<Vec<String>, SohError> {
    let mut notes = vec![];
    for (id, prop) in placed.iter() {
        if let Some(p) = d.parts.held(*id).filter(|p| tie_needs(p.ty).is_some()) {
            if num_setting(p, "assoc_part").unwrap_or(0.0) == 0.0 {
                notes.push(prop_tie_needed_note(prop, p.ty, *id));
            }
        }
    }
    for a in allocations(d)? {
        let (id, ftl) = match a.key {
            VolumeKey::Bay(id) => (id, false),
            VolumeKey::Ftl(id) => (id, true),
            _ => continue,
        };
        if let Some(prop) = placed.get(&id).filter(|_| a.m3 == 0.0) {
            notes.push(prop_no_volume_note(prop, ftl, id));
        }
    }
    // Each part's module is read once, for both systems and for the placed parts and the rest alike.
    let mut modules = vec![];
    for p in held_parts(d) {
        modules.extend(part_module(d, p.id)?.filter(|m| m.system == sys::SHIELD || m.system == sys::SENSOR));
    }
    for (system, word) in [(sys::SHIELD, "shield"), (sys::SENSOR, "sensor")] {
        let all: Vec<_> = modules.iter().filter(|m| m.system == system).collect();
        if all.len() < 2 || !all.iter().any(|m| placed.has(&m.part)) {
            continue;
        }
        let mut others: Vec<PartId> = all.iter().filter(|m| !m.counts).map(|m| m.part).collect();
        others.sort_unstable();
        notes.push(prop_not_counting_note(word, all[0].first, &others));
    }
    Ok(notes)
}

/// The note for a placed door prop from library `path`: its walk path stands alone until the rooms' paths reach it.
pub fn prop_door_path_note(prop: &str, path: &str) -> String {
    format!("The walk path of the door in the prop \"{prop}\" from {path} was placed on its own and isn't joined to the rooms' walk paths yet.")
}

/// carrySlots's words for a prop library.
const SLOT_WORDS: SlotWords<'static> = SlotWords { what: PLACE_PROP_WHAT, source: "the library's", move_in: "in the library", items: "the props'", faces: "placed" };

pub(crate) fn text_of(t: &Text) -> String {
    match t {
        Text::Str(s) => s.clone(),
        Text::Wtf16(u) => String::from_utf16_lossy(u),
    }
}

/// A prop's member ids, in .SoH id order, with each one's stable id.
fn members_of(prop: &PropDef) -> Vec<(PartId, &Text)> {
    let mut all: Vec<(PartId, &Text)> = prop.members.iter().map(|(stable, id)| (*id, stable)).collect();
    all.sort_by_key(|x| x.0);
    all
}

/// A library as it is read: with the fixes of its rooms' light only described, so that a window is one part to the prop it belongs to
/// (interior/dim_fixes.rs `lifted`).
fn as_read(lib: &LibraryInput) -> Result<LibraryInput, SohError> {
    let plain = crate::interior::dim_fixes::lifted(&lib.design, &lib.companion)?;
    Ok(plain.map_or_else(|| lib.clone(), |(design, companion)| LibraryInput { design, companion, path: lib.path.clone(), whole: lib.whole }))
}

/// The library's props, refused (in `what`'s words) when its companion holds none.
fn library_in(lib: &LibraryInput, what: &str) -> Result<Arc<PropLibrary>, SohError> {
    library_of(&lib.companion).ok_or_else(|| SohError::new(format!("{what}: {}", not_a_library_refusal(&lib.path))))
}

/// The box round some parts' faces, moved by `m`.
fn moved_box<'a>(parts: impl Iterator<Item = &'a Arc<Part>>, m: &Mat4) -> Option<Bounds> {
    let mut b = Bounds { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };
    for mesh in parts.filter_map(|p| faces_of(p)).flatten() {
        for p in mesh.shape.pos.view().iter() {
            for a in 0..3 {
                let r = &m[4 * a..4 * a + 4];
                let q = r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3];
                b.min[a] = js_min(b.min[a], q);
                b.max[a] = js_max(b.max[a], q);
            }
        }
    }
    (b.min[0] <= b.max[0]).then_some(b)
}

fn middle(b: &Bounds) -> Vec3 {
    [0, 1, 2].map(|a| (b.min[a] + b.max[a]) / 2.0)
}

/// The number at the end of a key: 0 for another kind of key.
pub(crate) fn key_number(k: &Text, prefix: &str) -> f64 {
    let n = k.as_str().and_then(|k| k.strip_prefix(prefix)).map_or(0.0, parse_js_number);
    if n.is_nan() { 0.0 } else { n }
}

/// Why these parts can't be in prop `prop`, or None: a saved room may hold more than another prop.
pub(crate) fn parts_problem(lib: &LibraryInput, prop: &PropDef, ids: &[PartId]) -> Option<String> {
    let Some(r) = &prop.room else { return prop_parts_problem(&lib.design, ids) };
    let record = |k: &Text| lib.companion.rooms.as_ref().and_then(|e| e.rooms.get(k));
    if let Some(gone) = r.rooms.iter().find(|k| record(k).is_none()) {
        return Some(format!("its room {gone} is no longer in the library"));
    }
    match r.rooms.iter().filter_map(record).map(|x| RoomSpace::new(&lib.design, x)).collect::<Result<Vec<_>, _>>() {
        Ok(spaces) => saved_room_problem(&lib.design, ids, &|p| spaces.iter().any(|s| s.near(p, 1.0))),
        Err(e) => Some(e.message),
    }
}

/// The library's props in key order: each one's key, name, member part ids (in .SoH id order), the box round its members'
/// faces (a state part's every state) in the prop's own frame ([0, 0, 0] to [0, 0, 0] when they have none), and why it
/// can't be placed (a member the library design lacks, or propPartsProblem's words), or null. Refused for a library whose
/// companion holds no props.
pub fn props_in(lib: &LibraryInput) -> Result<Vec<PropListing>, SohError> {
    let l = library_in(lib, "can't list the props")?;
    let held = |id: &PartId| lib.design.parts.held(*id);
    let mut props: Vec<(&Text, &PropDef)> = l.props.iter().collect();
    props.sort_by(|a, b| key_number(a.0, "prop-").total_cmp(&key_number(b.0, "prop-")));
    let list = |(key, prop): (&Text, &PropDef)| {
        let ids: Vec<PartId> = members_of(prop).iter().map(|x| x.0).collect();
        let to = invert_affine(&frame_of(&lib.companion, prop))?;
        let mut bounds = moved_box(ids.iter().filter_map(held), &to);
        // A room is as large as its space, whatever stands in it.
        for r in prop.room.iter().flat_map(|r| &r.rooms).filter_map(|k| lib.companion.rooms.as_ref()?.rooms.get(k)) {
            for p in space_corners(Some(&lib.design), &multiply(&to, &r.frame), &r.seen) {
                let b = bounds.get_or_insert(Bounds { min: p, max: p });
                *b = Bounds { min: [0, 1, 2].map(|a| js_min(b.min[a], p[a])), max: [0, 1, 2].map(|a| js_max(b.max[a], p[a])) };
            }
        }
        let bounds = bounds.unwrap_or(Bounds { min: [0.0; 3], max: [0.0; 3] });
        let problem = match ids.iter().find(|id| held(id).is_none()) {
            Some(lost) => Some(format!("there is no part {lost} in the library")),
            None => parts_problem(lib, prop, &ids),
        };
        Ok(PropListing { key: text_of(key), name: text_of(&prop.name), part_ids: ids, bounds, problem })
    };
    props.into_iter().map(list).collect()
}

/// The door's two sides in `d` as doorSides finds them from leafOf's frame, front first.
fn sides_of_door(d: &Arc<Design>, door: &Arc<Part>, rec: Option<&DoorRecord>) -> [Option<FoundSide>; 2] {
    door_leaf_of(door, rec).map_or([None, None], |f| door_sides(d, &f).sides)
}

/// Door `id`'s record moved by `m` (a whole move of the door, as follow_door_records moves a door's record).
pub(crate) fn moved_record(rec: &DoorRecord, id: PartId, m: &Mat4) -> Result<DoorRecord, SohError> {
    let doors: IdMap<DoorRecord> = [(id, rec.clone())].into();
    let c = Arc::new(Companion { doors: Arc::new(doors), ..(*empty_companion()).clone() });
    Ok(follow_door_records(&c, &[id], m)?.doors.get(&id).cloned().unwrap_or_else(|| rec.clone()))
}

/// Where a prop would stand: the rooms its room parts take, front and back, and the sides no room was found for.
#[derive(Clone)]
pub struct PlacedRooms {
    /// The room group its room parts take (a door prop's front side), or None to keep the library's.
    pub room: Option<String>,
    /// A door prop's back side's room group; None for a prop with no door, or a back with no room.
    pub back: Option<String>,
    /// The sides no room was found for: the front for a prop with no door outside every room.
    pub unfound: Vec<PlacedRoomsUnfound>,
    /// Whether the prop holds a Door part: its `room` and `back` are then the two sides of the door.
    pub door: bool,
}

named! {
    /// A side of a placed prop.
    pub enum PlacedRoomsUnfound {
        Front = "front",
        Back = "back",
    }
}

/// The rooms prop `prop` of `lib` takes where `matrix` would put it in `d`: the one answer Add › Prop, a linked paste and
/// place_prop all give a placement. A door prop's door (its Closed mesh and record moved there, read as the door builder
/// reads them: the record's normal and along-direction give the front, F7) finds its two sides with doorSides, and each
/// side's room void gives its Room part's group (roomOfVoid). Any other prop takes the room holding its own middle (the
/// middle of the box round its members' faces, moved there): roomGroupAt, which for a prop in a doorway is the room on
/// the side of the door its middle stands on, and exactly in the middle the front (the door's stored front when `c`, the
/// design's companion, holds its record; else the leaf's own facing). A side with no room (Outside, or nothing found) is
/// null, so its room parts keep the library's group, and is listed in `unfound`. Refused for a library with no props, an
/// unknown prop key, and a matrix that can't move parts.
pub fn placed_rooms(d: &Arc<Design>, lib: &LibraryInput, prop: &str, matrix: &Mat4, c: Option<&Arc<Companion>>) -> Result<PlacedRooms, SohError> {
    let what = "can't find the prop's rooms";
    let l = library_in(lib, what)?;
    let def = l.props.get(&Text::from(prop)).ok_or_else(|| SohError::new(format!("{what}: {}", no_such_prop_refusal(prop, &l))))?;
    check_matrix(matrix).map_err(|e| in_front(what, e))?;
    let members: Vec<&Arc<Part>> = members_of(def).iter().filter_map(|x| lib.design.parts.held(x.0)).collect();
    let m = multiply(matrix, &invert_affine(&frame_of(&lib.companion, def))?);
    if def.room.is_some() {
        // It brings its own.
        return Ok(PlacedRooms { room: None, back: None, unfound: vec![], door: false });
    }
    if let Some(door) = members.iter().find(|p| p.ty == DOOR) {
        let moved = copy_part_as(door, door.id, what, Some(&m))?;
        let rec = door_record_of(&lib.companion, door.id).map(|r| moved_record(&r, door.id, &m)).transpose()?;
        let [room, back] = sides_of_door(d, &moved, rec.as_ref()).map(|s| s.and_then(|s| group_of_side(d, &s)));
        let mut unfound = vec![];
        if room.is_none() {
            unfound.push(PlacedRoomsUnfound::Front);
        }
        if back.is_none() {
            unfound.push(PlacedRoomsUnfound::Back);
        }
        return Ok(PlacedRooms { room, back, unfound, door: true });
    }
    let room = moved_box(members.into_iter(), &m).and_then(|b| room_group_at(d, &middle(&b), c));
    let unfound = if room.is_none() { vec![PlacedRoomsUnfound::Front] } else { vec![] };
    Ok(PlacedRooms { room, back: None, unfound, door: false })
}

/// A door prop's two rooms where `matrix` would put it, front first, as placedRooms finds them (null for a side with no
/// room); null for a prop with no door. Refused as placedRooms refuses.
pub fn door_prop_rooms(d: &Arc<Design>, lib: &LibraryInput, prop: &str, matrix: &Mat4) -> Result<Option<[Option<String>; 2]>, SohError> {
    let r = placed_rooms(d, lib, prop, matrix, None)?;
    Ok(r.door.then_some([r.room, r.back]))
}

/// The note for a prop placed as this design last read it, since the library has changed it since.
pub fn prop_placed_as_read_note(prop: &str) -> String {
    format!("The prop \"{prop}\" changed in the library since this design last read it, so it was placed as last read; Reload updates every copy.")
}

/// Refused when the placed props the step would write wouldn't read back (a guard: placements never make one).
pub fn placed_props_broken_refusal(why: &str) -> String {
    format!("the design's placed props wouldn't read back: {why}. {NOTHING_CHANGED}")
}

/// `c` with the placed props a step made, once every one of them, the older ones too, is known to read back as written: or
/// the next read would drop it.
pub(crate) fn put_placed_props(c: &Arc<Companion>, next: PlacedProps, what: &str) -> Result<Arc<Companion>, SohError> {
    if let Some(why) = placed_problem(&next) {
        return Err(SohError::new(format!("{what}: {}", placed_props_broken_refusal(&why))));
    }
    with_placed_props(c, Arc::new(next))
}

/// Whether `p` is tied to door `door`'s Open state (a doorway void as the door builder makes it).
fn tied_to_open(p: &Part, door: PartId) -> bool {
    num_setting(p, "assoc_part") == Some(f64::from(door.0)) && num_setting(p, "assoc_state") == Some(f64::from(DOOR_OPEN.0))
}

/// The record of a door copied into a placement: moved by `m`, its helpers renumbered by `map` (helpers not copied left
/// out), its sides cleared.
pub(crate) fn placed_record(rec: &DoorRecord, src: PartId, m: &Mat4, map: &JsMap<u32, u32>) -> Result<DoorRecord, SohError> {
    let renumber = |ids: &[PartId]| ids.iter().filter_map(|i| map.get(&u32::from(i.0))).map(|i| PartId(*i as u16)).collect();
    let r = moved_record(rec, src, m)?;
    let made = DoorMade { voids: renumber(&r.made.voids), paths: renumber(&r.made.paths), lining: renumber(&r.made.lining) };
    Ok(DoorRecord { sides: None, made, ..r })
}

/// The room parts of a door prop on its back side: each `room` part (but the doorway void tied to the door's Open state)
/// that belongs to the back room, by Room part: in `d` (the library), the door's sides are found (doorSides from its
/// stored facing), each side's room void taken to its Room part (roomOfVoid), and a part belongs to the room whose Room
/// part has its group. When its group doesn't single out one of the two rooms (both have it, as in a library whose two
/// rooms share a name; neither has it, as for an ungrouped part; no room was found) or there is no library to read (a
/// prop placed as last read, `d` null), the side its middle lies on decides: behind the leaf by more than half its
/// thickness is the back; else the front. So a part placed from the library and as last read goes to the same side unless
/// the library's groups contradict where its parts stand.
fn back_members(d: Option<&Arc<Design>>, members: &[Member], door: &Arc<Part>, rec: Option<&DoorRecord>) -> HashSet<PartId> {
    let mut out = HashSet::new();
    let Some(leaf) = door_leaf_of(door, rec) else { return out };
    let rooms: [Option<String>; 2] = d.map_or([None, None], |d| {
        door_sides(d, &leaf).sides.map(|s| match s {
            Some(FoundSide::Void { void, .. }) => room_of_void(d, void).and_then(|r| d.parts.held(r)).map(|p| group_text(p)).filter(|g| !g.is_empty()),
            _ => None,
        })
    });
    let behind = |p: &Arc<Part>, leaf: &LeafFrame| {
        box_of_parts([p]).is_some_and(|b| {
            let mid = middle(&b);
            let along = (mid[0] - leaf.center[0]) * leaf.n[0] + (mid[1] - leaf.center[1]) * leaf.n[1] + (mid[2] - leaf.center[2]) * leaf.n[2];
            along < -leaf.thick / 2.0
        })
    };
    for Member { part, .. } in members {
        if !takes_room(part) || tied_to_open(part, door.id) {
            continue;
        }
        let g = Some(group_text(part)).filter(|g| !g.is_empty());
        let [in_front, in_back] = [0, 1].map(|i| g.is_some() && g == rooms[i]);
        // Its group singles out one room: that room's side.
        if if in_back != in_front { in_back } else { behind(part, &leaf) } {
            out.insert(part.id);
        }
    }
    out
}

fn takes_room(p: &Part) -> bool {
    prop_part_type(p.ty).is_some_and(|t| t.group == PropPartTypeGroup::Room)
}

/// The group prop member `part` takes when placed (PROP_PART_TYPES): a `room` part takes `roomGroup`, but in a door prop
/// one on the door's back side (`back`, by the members' ids), other than the doorway void tied to the door's Open state,
/// takes `backGroup`; a room part given no group (null) keeps its own, and `kept` says on which side; a walk path in
/// GENERATED_PATH_GROUP takes none (''); every other part keeps its own.
fn placed_group(part: &Part, src: &Source, room: Option<&str>, back: Option<&str>) -> (Option<Arc<[u16]>>, Option<PlacedRoomsUnfound>) {
    let own = part.header.group.clone();
    if src.room {
        // The names of a saved room's lights are given with its records (interior/saved_rooms.rs).
        return (own, None);
    }
    if takes_room(part) {
        let on_back = src.door.as_ref().is_some_and(|door| !tied_to_open(part, door.id)) && src.back.contains(&part.id);
        return match if on_back { back } else { room } {
            None => (own, Some(if on_back { PlacedRoomsUnfound::Back } else { PlacedRoomsUnfound::Front })),
            Some(g) => (Some(g.encode_utf16().collect()), None),
        };
    }
    if part.ty == PATH_WALK && own.as_ref().is_some_and(|g| String::from_utf16_lossy(g) == GENERATED_PATH_GROUP) {
        return (Some(Arc::from([])), None);
    }
    (own, None)
}

/// A prop's member: its part (library coordinates, or the prop's frame when it comes from the cache) and its stable id.
struct Member {
    stable: Text,
    part: Arc<Part>,
}

/// Where a placement's parts come from: the library now, or the prop as this design last read it (`cached`).
struct Source {
    key: Text,
    name: String,
    /// In .SoH id order.
    members: Vec<Member>,
    /// The palette the members' slots index, and the slots they use.
    palette: [Slot; PALETTE_SIZE],
    used: JsSet<u8>,
    /// From the members' coordinates to the prop's frame.
    to_frame: Mat4,
    door: Option<Arc<Part>>,
    /// The door's record in the members' coordinates, its helpers by the members' ids.
    record: Option<DoorRecord>,
    /// The room parts on the door's back side.
    back: HashSet<PartId>,
    /// Whether the placement comes from the prop as last read.
    cached: bool,
    /// What a linked placement from the library writes to the cache.
    entry: Option<Arc<CachedProp>>,
    /// A saved room: its doors, rooms and names are put in after its parts.
    room: bool,
    /// The prop as this placement takes it, for what is recorded of it; None for one that is appended.
    read: Option<Arc<CachedProp>>,
}

/// Hide and lock: each design's own view state, never part of a prop's shape, so the cache keeps neither, no comparison
/// reads them and a placed part takes neither.
pub const VIEW_BITS: u8 = BIT_HIDE | BIT_LOCK;

/// A header without the view bits: a placed or added prop part starts visible and unlocked (placeProps, updateProps).
pub fn without_view_bits(h: &PartHeader) -> PartHeader {
    PartHeader { bits: h.bits & !VIEW_BITS, ..h.clone() }
}

/// Hidden or locked in the library is the library's view, not the prop.
fn in_view(p: Arc<Part>) -> Arc<Part> {
    if p.header.bits & VIEW_BITS == 0 { p } else { Arc::new(p.with_header(without_view_bits(&p.header))) }
}

/// Prop `key` of `lib` as the cache keeps it: its members in its frame (their ties among themselves kept), its door
/// records by stable id, the slots they use.
fn cache_entry_of(lib: &LibraryInput, prop: &PropDef, members: &[Member], used: &JsSet<u8>) -> Result<CachedProp, SohError> {
    let inv = invert_affine(&frame_of(&lib.companion, prop))?;
    let own: JsMap<u32, u32> = members.iter().map(|x| (u32::from(x.part.id.0), u32::from(x.part.id.0))).collect();
    let stable = |ids: &[PartId]| -> Vec<Text> { ids.iter().filter_map(|i| members.iter().find(|x| x.part.id == *i)).map(|x| x.stable.clone()).collect() };
    let mut entry = CachedProp { name: prop.name.clone(), parts: Rec::new(), doors: Rec::new(), palette: Rec::new(), room: None, foot: prop.foot, sets: None, baked: None, checked: Checked::default() };
    for Member { stable: key, part: src } in members {
        // In the prop's frame, under its library id, with the ties among the prop's parts kept, so a later step can renumber
        // them as a placement does.
        let p = in_view(copy_part_as(src, src.id, PLACE_PROP_WHAT, Some(&inv))?);
        let p = with_ties(p, &tied_refs(src, src.id, &own)?)?;
        entry.parts.insert(key.clone(), Text::from(cache_part(&p)?));
        if let Some(rec) = door_record_of(&lib.companion, src.id).filter(|_| src.ty == DOOR) {
            let r = moved_record(&rec, src.id, &inv)?;
            let made = DoorMade { voids: stable(&r.made.voids), paths: stable(&r.made.paths), lining: stable(&r.made.lining) };
            entry.doors.insert(key.clone(), DoorRecord { motion: r.motion, preset: r.preset, sides: None, made, normal: r.normal, along: r.along });
        }
    }
    // A station's set as the library's user changed it, among the prop's own parts.
    let mut sets = Rec::new();
    for (x, s) in members.iter().filter_map(|x| Some((x, lib.companion.station_sets.get(&x.part.id)?))) {
        let set = CachedSet { add: stable(&s.add), remove: stable(&s.remove) };
        if !(set.add.is_empty() && set.remove.is_empty()) {
            sets.insert(x.stable.clone(), set);
        }
    }
    entry.sets = (!sets.is_empty()).then(|| Arc::new(sets));
    let mut used = used.clone();
    let mut parts: HashSet<PartId> = members.iter().map(|x| x.part.id).collect();
    if let Some(r) = &prop.room {
        let is = |id: PartId| members.iter().any(|x| x.part.id == id);
        let rooms = rooms_of(&lib.design, &lib.companion, &r.rooms, &r.shared, &is, &inv)?;
        for m in rooms.hidden.iter().filter_map(|p| faces_of(p)).flatten() {
            crate::build::kit::add_slots(&mut used, m)?;
        }
        parts.extend(rooms.hidden.iter().map(|p| p.id));
        // One whose rooms are all gone from the library is parts alone.
        entry.room = if rooms.rooms.is_empty() { None } else { Some(Arc::new(cached_room(&rooms)?)) };
    }
    entry.baked = baked_of(&lib.companion, &|id| parts.contains(&id), prop.room.as_ref().map_or(&[][..], |r| &r.rooms));
    let mut slots: Vec<u8> = used.iter().copied().collect();
    slots.sort_unstable();
    for s in slots {
        entry.palette.insert(Text::from(s.to_string()), Text::from(cache_slot(&lib.design.head.header.slots[usize::from(s)])?));
    }
    Ok(entry)
}

/// How far apart two numbers of a door record, given by different routes (moved and measured back), may be and still be
/// the same.
pub const DOOR_RECORD_NEAR: f64 = 1e-6;

/// Two values the same: number by number within `by`, bytes exactly, and objects by the same keys, one that is undefined
/// going for one that isn't there.
pub fn same_values(a: Option<&Value>, b: Option<&Value>, by: f64) -> bool {
    match (a, b) {
        (None | Some(Value::Undef), None | Some(Value::Undef)) => true,
        (Some(Value::Num(a)), Some(Value::Num(b))) => a == b || (a - b).abs() <= by,
        (Some(Value::List(a)), Some(Value::List(b))) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_values(Some(a), Some(b), by)),
        (Some(Value::Obj(a)), Some(Value::Obj(b))) => {
            a.iter().all(|(k, x)| same_values(Some(x), b.get_key(k), by)) && b.iter().all(|(k, x)| *x == Value::Undef || a.get_key(k).is_some())
        }
        (a, b) => a == b,
    }
}

/// Two door records (or maps of them, or any of their values) the same: number by number within DOOR_RECORD_NEAR, the
/// same keys (one holding undefined counts as left out), every other value exactly. The one comparison of door records
/// that cachedPropMatches, Revert Overrides (prop-overrides.ts) and Update Props (prop-update.ts) share; unlike rounding
/// both to a grid, two numbers either side of a rounding edge still match.
pub fn same_door_records(a: &DoorRecord, b: &DoorRecord) -> bool {
    let value = |r: &DoorRecord| record_value(r, &|id| Value::Num(f64::from(id.0)));
    same_values(Some(&value(a)), Some(&value(b)), DOOR_RECORD_NEAR)
}

fn cached_doors(p: &CachedProp) -> Value {
    let mut m = Map::new();
    for (k, r) in p.doors.iter() {
        m.insert_key(k.clone(), record_value(r, &|t: &Text| crate::js::json::string_value(&t.to_units())));
    }
    Value::Obj(m)
}

fn grid(x: f64) -> f64 {
    js_round(x * 1e6) / 1e6
}

/// Numbers rounded to 1e-6, for the fingerprint only: a quick "maybe changed", which sameDoorRecords then decides.
fn rounded(v: &Value) -> Value {
    match v {
        Value::Num(x) => Value::Num(grid(*x)),
        Value::List(l) => Value::List(l.iter().map(rounded).collect()),
        Value::Obj(m) => {
            let mut keys: Vec<_> = m.iter().collect();
            keys.sort_by_key(|(k, _)| k.to_units());
            let mut out = Map::new();
            keys.into_iter().for_each(|(k, x)| drop(out.insert_key(k.clone(), rounded(x))));
            Value::Obj(out)
        }
        v => v.clone(),
    }
}

/// How far apart two numbers given by different routes (moved and measured back) may be and still be the same: the game's FUZZ.
fn near(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= FUZZ
}

fn double_at(b: &[u8], at: usize) -> f64 {
    b[at..at + 8].try_into().map_or(f64::NAN, f64::from_be_bytes)
}

/// Bytes `a` and `b` the same but for the three-double marks at `marks` (big-endian), which agree within FUZZ.
fn same_bytes_marked(a: &[u8], b: &[u8], marks: &[usize]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    for m in marks {
        // Marks can lie one in another's bytes no more than they do in a part: they rise.
        if a.get(at..*m) != b.get(at..*m) || !(0..3).all(|k| near(double_at(a, m + 8 * k), double_at(b, m + 8 * k))) {
            return false;
        }
        at = m + 24;
    }
    a[at..] == b[at..]
}

/// Faces the same in every byte but positions, which agree within FUZZ: type, attributes, triangle structure, each
/// corner's UV and extra bytes exactly; its normal within FUZZ too (a turn measured back rounds it in the last bits, a
/// relight moves it far more); each polygon edge's points within FUZZ. Joined faces aren't compared: a prop whose faces were
/// joined in its library and changed in nothing else is no newer one.
fn same_faces_near(a: &Mesh, b: &Mesh) -> bool {
    let (pa, pb, na, nb) = (a.shape.pos.view(), b.shape.pos.view(), a.nrm.view(), b.nrm.view());
    let points = |p: &Vec3, q: &Vec3| p.iter().zip(q).all(|(x, y)| near(*x, *y));
    let corner = |c: u32| points(pa.at(c), pb.at(c)) && points(na.at(c), nb.at(c)) && a.uv.at(c) == b.uv.at(c) && a.trailer(c) == b.trailer(c);
    let face = |f: u32| {
        let (ea, eb) = (a.face_edges(f), b.face_edges(f));
        a.kind(f) == b.kind(f)
            && a.attr(f) == b.attr(f)
            && a.tris(f) == b.tris(f)
            && ea.len() == eb.len()
            && ea.iter().zip(eb).all(|(x, y)| same_bytes_marked(x, y, &[0, 24]))
            && a.corners(f).all(corner)
    };
    a.faces() == b.faces() && (0..a.faces()).all(face)
}

/// A state part's body as the TypeScript core reads it, but its meshes; None for one that doesn't decode.
fn decoded_body(p: &Part) -> Option<Map> {
    let PartBody::State(s) = &p.body else { return None };
    decode_state_meshes(p).ok()??;
    let mut m = Map::new();
    let mut put = |k: &str, v: Value| drop(m.insert(k.to_owned(), v));
    let num = |x: f64| Value::Num(x);
    let vec = |v: &Vec3| Value::List(v.iter().map(|x| Value::Num(*x)).collect());
    let vec_or_null = |v: &Option<Vec3>| v.as_ref().map_or(Value::Null, |v| Value::List(v.iter().map(|x| Value::Num(*x)).collect()));
    let text = |t: &[u16]| crate::js::json::string_value(t);
    let sil = |s: &Silhouette| {
        let mut m = Map::new();
        m.insert("bytes".to_owned(), Value::Bytes(Arc::from(&s.bytes[..])));
        m.insert("valid".to_owned(), Value::Bool(s.valid));
        Value::Obj(m)
    };
    put("current", num(f64::from(s.current.0)));
    if let Ok(b) = decode_door(p) {
        put("silhouette", sil(&b.silhouette));
        put("hullDoor", Value::Bool(b.hull_door));
        put("stop", text(&b.stop));
        put("switch1", vec_or_null(&b.switches[0]));
        put("switch2", vec_or_null(&b.switches[1]));
        put("access", num(f64::from(b.access)));
        put("doorBits", num(f64::from(b.door_bits)));
        put("tail", Value::Bytes(b.tail.map_or_else(|| Arc::from([]), |t| Arc::from(&t[..]))));
    } else if let Ok(b) = decode_landing_gear(p) {
        let one = |(state, s): &(crate::format::parts::StateId, Silhouette)| {
            let mut m = Map::new();
            m.insert("state".to_owned(), Value::Num(f64::from(state.0)));
            m.insert("sil".to_owned(), sil(s));
            Value::Obj(m)
        };
        put("silhouettes", Value::List(b.silhouettes.iter().map(one).collect()));
    } else if let Ok(b) = decode_lift(p) {
        let stop = |s: &crate::model::state_parts::LiftStop| {
            let mut m = Map::new();
            m.insert("name".to_owned(), text(&s.name));
            m.insert("matrix".to_owned(), Value::List(s.matrix.iter().map(|x| Value::Num(*x)).collect()));
            Value::Obj(m)
        };
        put("currentStop", text(&b.current_stop));
        put("stops", Value::List(b.stops.iter().map(stop).collect()));
        put("gravity", num(f64::from(b.gravity)));
        put("up", vec(&b.up));
        put("extra", Value::Bytes(Arc::from(&b.extra[..])));
    } else if let Ok(b) = decode_turret(p) {
        for (k, v) in [("baseAxis", &b.base_axis), ("basePivot", &b.base_pivot), ("gunAxis", &b.gun_axis), ("gunEmitLoc", &b.gun_emit_loc), ("gunEmitVec", &b.gun_emit_vec), ("gunnerLocation", &b.gunner_location), ("gunPivot", &b.gun_pivot)] {
            put(k, vec(v));
        }
        for (k, v) in [("basePivotMax", b.base_pivot_max), ("basePivotMin", b.base_pivot_min), ("gunPivotMax", b.gun_pivot_max), ("gunPivotMin", b.gun_pivot_min)] {
            put(k, num(f64::from(v)));
        }
        put("gunnerPosition", num(f64::from(b.gunner_position)));
        put("module", b.module.map_or(Value::Null, |m| num(f64::from(m))));
        put("gunnerFacing", vec_or_null(&b.gunner_facing));
        put("gunSightLoc", vec_or_null(&b.gun_sight_loc));
    }
    Some(m)
}

fn state_bytes(p: &Part) -> Vec<u8> {
    let mut w = crate::format::binary::Writer::new();
    if let PartBody::State(s) = &p.body {
        // A body that was read is written; one that can't be is compared as nothing.
        if write_state_body(&mut w, s).is_err() {
            return vec![];
        }
    }
    w.buf
}

/// Two parts the same in every byte but positions, which agree within FUZZ: type, stored type, header (group, flags but
/// hide and lock, version and the rest), faces (sameFacesNear), the suffix and a path's body (their stored points and
/// directions, movedMarkOffsets, within FUZZ, every other byte exactly: settings included), and a state part's body
/// decoded (its state meshes by sameFacesNear, switch points within FUZZ, settings and silhouette bytes exactly).
pub(crate) fn same_part_near(a: &Part, b: &Part) -> bool {
    if a.ty != b.ty || a.stored_ty != b.stored_ty || without_view_bits(&a.header) != without_view_bits(&b.header) {
        return false;
    }
    // A file may spell out a room void's up when it is straight up, or not; a void that was tilted and set upright again does.
    let (said_a, said_b) = (without_plain_up(a), without_plain_up(b));
    let (a, b) = (said_a.as_ref().unwrap_or(a), said_b.as_ref().unwrap_or(b));
    let marks = moved_mark_offsets(a);
    if marks != moved_mark_offsets(b) {
        return false;
    }
    match (&a.body, &b.body) {
        (PartBody::List { mesh: m, suffix: s }, PartBody::List { mesh: n, suffix: t }) | (PartBody::Quad { mesh: m, suffix: s }, PartBody::Quad { mesh: n, suffix: t }) => {
            same_faces_near(m, n) && same_bytes_marked(s, t, &marks)
        }
        (PartBody::Path(s), PartBody::Path(t)) => same_bytes_marked(s, t, &marks),
        (PartBody::State(s), PartBody::State(t)) => match (decoded_body(a), decoded_body(b)) {
            (Some(x), Some(y)) => {
                same_values(Some(&Value::Obj(x)), Some(&Value::Obj(y)), FUZZ)
                    && s.meshes.len() == t.meshes.len()
                    && s.meshes.iter().zip(&t.meshes).all(|(m, n)| m.state == n.state && same_faces_near(&m.mesh, &n.mesh))
            }
            _ => state_bytes(a) == state_bytes(b),
        },
        _ => false,
    }
}

/// A room void whose stored up is straight up but for a turn's rounding, with that left out, as most files have it. None for any other.
/// The game reads the two alike (AuScRoomVoid::m_GravityUp starts as (0, 0, 1), OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:11875).
fn without_plain_up(p: &Part) -> Option<Part> {
    let PartBody::List { mesh, suffix } = &p.body else { return None };
    if p.ty != ROOM_VOID {
        return None;
    }
    let at = *moved_mark_offsets(p).first()?;
    let up = [0, 8, 16].map(|k| double_at(suffix, at + k));
    if !(near(up[0], 0.0) && near(up[1], 0.0) && near(up[2], 1.0)) {
        return None;
    }
    // The byte before it says what is stored; 0x10 is the up (model/transform.rs `store_turned_up`).
    let mut b = suffix.to_vec();
    b.drain(at..at + 24);
    b[at - 1] &= !0x10;
    Some(p.with_body(PartBody::List { mesh: mesh.clone(), suffix: b.into() }))
}

/// A library ref that holds one prop alone, for cached_parts.
fn alone(p: &Arc<CachedProp>) -> JsMap<String, Arc<Part>> {
    let key = Text::from("prop-1");
    let cache = [(key.clone(), p.clone())].into_iter().collect();
    cached_parts(&LibraryRef { path: Text::from("x.SoH"), id: Text::from("x"), cache: Arc::new(cache) }, &key)
}

/// Whether cached prop `was` still matches `now` (the library's prop read afresh): the same members, each the same in
/// every byte but positions, which agree within FUZZ (samePartNear: normals, settings and header fields count, so a
/// relight or a settings change is a change; hide and lock are not), the same slot contents, and the same door records
/// (sameDoorRecords, within 1e-6). A rename, or a prop moved whole in the library, still matches. The one out-of-date
/// rule: placing uses it, and the prop status must too.
pub fn cached_prop_matches(was: &Arc<CachedProp>, now: &Arc<CachedProp>) -> bool {
    let same_keys = |a: &Rec<Text>, b: &Rec<Text>| a.len() == b.len() && a.iter().all(|(k, _)| b.get(k).is_some());
    if !same_keys(&was.parts, &now.parts) || !same_keys(&was.palette, &now.palette) || was.palette.iter().any(|(k, s)| now.palette.get(k) != Some(s)) {
        return false;
    }
    if !same_values(Some(&cached_doors(was)), Some(&cached_doors(now)), DOOR_RECORD_NEAR) {
        return false;
    }
    if was.foot != now.foot || was.sets != now.sets || !same_rooms(was, now) {
        return false;
    }
    let (a, b) = (alone(was), alone(now));
    let same = a.iter().all(|(m, p)| b.get(m).is_some_and(|q| same_part_near(p, q)));
    same
}

/// The rooms of two cached props the same: their records (saved_rooms.rs `told`), and the hidden parts that go along with them.
fn same_rooms(was: &CachedProp, now: &CachedProp) -> bool {
    if was.room.is_none() && now.room.is_none() {
        return true;
    }
    let hidden = |p: &CachedProp| rooms_of_cache(p).map_or_else(Vec::new, |r| r.hidden);
    let (a, b) = (hidden(was), hidden(now));
    same_values(saved_rooms::told(was).as_ref(), saved_rooms::told(now).as_ref(), DOOR_RECORD_NEAR) && a.len() == b.len() && a.iter().zip(&b).all(|(p, q)| same_part_near(p, q))
}

/// Prop `key` of `lib` as a linked placement would cache it now (cacheEntryOf), for its status and fingerprint: its
/// members the library design holds (one it lacks is left out, so the prop reads as changed) in its frame, the ties among
/// them kept, its door records by stable id, and the contents of the slots they use (a state part whose meshes don't
/// decode adds none). Null when the library holds no such prop, or isn't a library. Throws a SohError for a member whose
/// settings can't be read (tiedRefs).
pub fn prop_as_read(lib: &LibraryInput, key: &str) -> Result<Option<Arc<CachedProp>>, SohError> {
    let Some(l) = library_of(&lib.companion) else { return Ok(None) };
    let Some(prop) = l.props.get(&Text::from(key)) else { return Ok(None) };
    let lib = &as_read(lib)?;
    let members: Vec<Member> = members_in(&lib.design, prop);
    let mut used = JsSet::new();
    for m in members.iter().filter_map(|x| faces_of(&x.part)).flatten() {
        crate::build::kit::add_slots(&mut used, m)?;
    }
    Ok(Some(Arc::new(cache_entry_of(lib, prop, &members, &used)?)))
}

/// A prop's members that the library holds, in .SoH id order.
fn members_in(library: &Design, prop: &PropDef) -> Vec<Member> {
    members_of(prop).into_iter().filter_map(|(id, stable)| Some(Member { stable: stable.clone(), part: library.parts.held(id)?.clone() })).collect()
}

// ---- the fingerprint: what cached_prop_matches compares, written out, numbers rounded to 1e-6 (finer than FUZZ), as
// JSON.stringify writes the TypeScript core's lists

fn put_hex(out: &mut String, b: &[u8]) {
    out.push('"');
    for x in b {
        let _ = write!(out, "{x:02x}");
    }
    out.push('"');
}

fn put_number(out: &mut String, x: f64) {
    out.push_str(&if x.is_finite() { to_js_string(x) } else { "null".to_owned() });
}

/// A list, each item written by `each`.
fn put_list<T>(out: &mut String, items: impl IntoIterator<Item = T>, mut each: impl FnMut(&mut String, T)) {
    out.push('[');
    for (i, x) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        each(out, x);
    }
    out.push(']');
}

/// Bytes as sameBytesMarked reads them: the runs between the marks as bytes, each mark's three doubles rounded.
fn put_marked(out: &mut String, b: &[u8], marks: &[usize]) {
    out.push('[');
    let mut at = 0;
    for m in marks {
        put_hex(out, b.get(at..*m).unwrap_or(&[]));
        for k in 0..3 {
            out.push(',');
            put_number(out, grid(double_at(b, m + 8 * k)));
        }
        out.push(',');
        at = m + 24;
    }
    put_hex(out, &b[at..]);
    out.push(']');
}

/// Faces as same_faces_near reads them.
fn put_faces(out: &mut String, m: &Mesh) {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    put_list(out, 0..m.faces(), |out, f| {
        let _ = write!(out, "[{},", m.kind(f));
        put_hex(out, m.attr(f));
        out.push(',');
        put_list(out, m.face_edges(f), |out, e| put_marked(out, e, &[0, 24]));
        out.push(',');
        put_list(out, m.tris(f), |out, t| {
            put_list(out, 3 * t..3 * t + 3, |out, c| {
                out.push('[');
                for v in [pos.at(c), nrm.at(c)] {
                    put_list(out, v, |out, x| put_number(out, grid(*x)));
                    out.push(',');
                }
                for x in m.uv.at(c) {
                    put_number(out, x);
                    out.push(',');
                }
                put_hex(out, m.trailer(c));
                out.push(']');
            });
        });
        out.push(']');
    });
}

/// A decoded state-part body as sameDecoded reads it.
fn put_decoded(out: &mut String, v: &Value) {
    match v {
        Value::Num(x) => put_number(out, grid(*x)),
        Value::Bytes(b) => {
            out.push_str("{\"bytes\":");
            put_hex(out, b);
            out.push('}');
        }
        Value::List(l) => put_list(out, l, put_decoded),
        Value::Obj(m) => put_list(out, sorted_fields(m), |out, (k, x)| {
            let _ = write!(out, "[{},", quoted_text(&k));
            put_decoded(out, x);
            out.push(']');
        }),
        v => out.push_str(&stringify(v, None)),
    }
}

fn sorted_fields(m: &Map) -> Vec<(String, &Value)> {
    let mut all: Vec<(String, &Value)> = m.iter().map(|(k, x)| (text_of(k), x)).collect();
    all.sort_by(|a, b| cmp_utf16(&a.0, &b.0));
    all
}

/// A part as samePartNear reads it.
fn put_part(out: &mut String, p: &Part) {
    let said = without_plain_up(p);
    let p = said.as_ref().unwrap_or(p);
    let h = without_view_bits(&p.header);
    let text = |t: &Option<Arc<[u16]>>| t.as_ref().map_or_else(|| "null".to_owned(), |t| stringify(&crate::js::json::string_value(t), None));
    let header = format!(
        "{{\"bits\":{},\"version\":{},\"longBits\":{},\"archId\":{},\"steamId\":\"{}\",\"archName\":{},\"group\":{}}}",
        h.bits,
        h.version,
        h.long_bits,
        h.arch_id,
        h.steam_id,
        text(&h.arch_name),
        text(&h.group)
    );
    let stored = p.stored_ty.map_or_else(|| "null".to_owned(), |t| t.to_string());
    let _ = write!(out, "[{},{stored},\"{}\",{},", p.ty, p.kind().name(), quoted_text(&header));
    let marks = moved_mark_offsets(p);
    let put_marks = |out: &mut String| put_list(out, &marks, |out, m| put_number(out, *m as f64));
    match &p.body {
        PartBody::List { mesh, suffix } | PartBody::Quad { mesh, suffix } => {
            put_faces(out, mesh);
            out.push(',');
            put_marks(out);
            out.push(',');
            put_marked(out, suffix, &marks);
            out.push_str(",null");
        }
        PartBody::Path(b) => {
            out.push_str("[],");
            put_marks(out);
            out.push_str(",null,");
            put_marked(out, b, &marks);
        }
        PartBody::State(s) => {
            out.push_str("[],[],[\"\"],");
            match decoded_body(p) {
                None => {
                    out.push_str("[\"bytes\",");
                    put_hex(out, &state_bytes(p));
                }
                Some(m) => {
                    out.push_str("[\"decoded\",");
                    // The meshes stand among the fields by their name.
                    let mut fields = sorted_fields(&m);
                    fields.push(("meshes".to_owned(), &Value::Undef));
                    fields.sort_by(|a, b| cmp_utf16(&a.0, &b.0));
                    put_list(out, fields, |out, (k, x)| {
                        let _ = write!(out, "[\"{k}\",");
                        if k == "meshes" {
                            put_list(out, &s.meshes[..], |out, m| {
                                let _ = write!(out, "[{},", m.state);
                                put_faces(out, &m.mesh);
                                out.push(']');
                            });
                        } else {
                            put_decoded(out, x);
                        }
                        out.push(']');
                    });
                }
            }
            out.push(']');
        }
    }
    out.push(']');
}

/// A 106-bit hash of `s` (two 53-bit lanes, cyrb53), as hex.
fn hash_of(s: &str) -> String {
    let lane = |seed: u32| {
        let (mut h1, mut h2) = (0xdead_beef ^ seed, 0x41c6_ce57 ^ seed);
        for ch in s.encode_utf16() {
            h1 = (h1 ^ u32::from(ch)).wrapping_mul(2_654_435_761);
            h2 = (h2 ^ u32::from(ch)).wrapping_mul(1_597_334_677);
        }
        h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2_246_822_507) ^ (h2 ^ (h2 >> 13)).wrapping_mul(3_266_489_909);
        h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2_246_822_507) ^ (h1 ^ (h1 >> 13)).wrapping_mul(3_266_489_909);
        format!("{:014x}", (u64::from(h2 & 0x1f_ffff) << 32) + u64::from(h1))
    };
    lane(0) + &lane(0x9e37_79b9)
}

/// A fingerprint of cached prop `p` as cachedPropMatches compares it: its members by stable id (every byte, positions,
/// normals and moved marks rounded to 1e-6), the contents of its slots and its door records (to 1e-6), as a hash. Its
/// name, its members' .SoH ids and their hide and lock bits are left out, as the comparison leaves them out. Two equal
/// fingerprints mean cachedPropMatches holds. A prop moved whole in the library keeps its fingerprint unless one of its
/// numbers lands on a rounding edge; that is rare, and then the fingerprint changes with nothing else changed.
pub fn cached_prop_fingerprint(p: &Arc<CachedProp>) -> String {
    let mut out = "[".to_owned();
    put_list(&mut out, alone(p).iter(), |out, (m, part)| {
        let _ = write!(out, "[{},", quoted_text(m));
        put_part(out, part);
        out.push(']');
    });
    out.push(',');
    // A record's keys that are whole numbers come in rising order already.
    put_list(&mut out, p.palette.iter(), |out, (k, s)| {
        let _ = write!(out, "[{},{}]", quoted_text(&text_of(k)), quoted_text(&text_of(s)));
    });
    let _ = write!(out, ",{}", stringify(&rounded(&cached_doors(p)), None));
    // Only for a prop that has them, so another's fingerprint is what it was.
    if let Some(told) = saved_rooms::told(p) {
        let _ = write!(out, ",{}", stringify(&rounded(&told), None));
        for x in rooms_of_cache(p).iter().flat_map(|r| &r.hidden) {
            out.push(',');
            put_part(&mut out, x);
        }
    }
    if let Some(f) = &p.foot {
        out.push(',');
        put_list(&mut out, f, |out, x| put_number(out, grid(*x)));
    }
    for (k, s) in p.sets.iter().flat_map(|s| s.iter()) {
        let _ = write!(out, ",[{},{:?},{:?}]", quoted_text(&text_of(k)), s.add, s.remove);
    }
    out.push(']');
    hash_of(&out)
}

/// The palette of a prop as read: a slot it doesn't name (no member uses it) holds nothing.
pub(crate) fn cached_palette(p: &CachedProp) -> [Slot; PALETTE_SIZE] {
    (*cached_slots(p)).clone()
}

/// Prop `key` placed from `cached` (the prop as this design last read it): its parts in its frame and its own palette.
fn cache_source(key: &Text, parts: &JsMap<String, Arc<Part>>, cached: &CachedProp) -> Result<Source, SohError> {
    let mut members: Vec<Member> = parts.iter().map(|(stable, part)| Member { stable: Text::from(&**stable), part: part.clone() }).collect();
    members.sort_by_key(|x| x.part.id);
    let ids = |list: &[Text]| list.iter().filter_map(|m| members.iter().find(|x| x.stable == *m)).map(|x| x.part.id).collect();
    let door = members.iter().find(|x| x.part.ty == DOOR && cached.room.is_none());
    let record = door.and_then(|x| cached.doors.get(&x.stable)).map(|c| DoorRecord {
        motion: c.motion,
        preset: c.preset,
        sides: None,
        made: DoorMade { voids: ids(&c.made.voids), paths: ids(&c.made.paths), lining: ids(&c.made.lining) },
        normal: c.normal,
        along: c.along,
    });
    let door = door.map(|x| x.part.clone());
    let back = door.as_ref().map_or_else(HashSet::new, |door| back_members(None, &members, door, record.as_ref()));
    let used = used_slots(members.iter().map(|x| &x.part), PLACE_PROP_WHAT, "the prop as last read:")?;
    Ok(Source { key: key.clone(), name: text_of(&cached.name), members, palette: cached_palette(cached), used, to_frame: identity(), door, record, back, cached: true, entry: None, room: cached.room.is_some(), read: None })
}

/// The group each member of prop `key` as `ref` last read it takes when placed with `roomGroup` and `backGroup`, by its
/// id in the cache (its library id), as placePropsCommand sets a placement's groups from the prop as last read. Used by
/// Revert Overrides (prop-overrides.ts) for a member it places again.
pub fn cached_prop_groups(lib: &LibraryRef, key: &Text, room: Option<&str>, back: Option<&str>) -> Result<BTreeMap<PartId, Option<Arc<[u16]>>>, SohError> {
    let Some(cached) = lib.cache.get(key) else { return Ok(BTreeMap::new()) };
    let src = cache_source(key, &cached_parts(lib, key), cached)?;
    Ok(src.members.iter().map(|x| (x.part.id, placed_group(&x.part, &src, room, back).0)).collect())
}

/// Places props from library `lib` into the design in one undoable step. Each placement copies its prop's members (in
/// .SoH id order) under the lowest free ids, moved by `matrix` times the inverse of the prop's frame as transformParts
/// moves a part (copyPartAs: normals by the inverse transpose, a mirror re-winding each triangle). Ties among a prop's
/// own parts are renumbered to the copies and every other reference cleared (tiedRefs, as pasteParts does; only the
/// renumbered ones are written, a cleared one is already 0 from copyPartAs). The palette slots the members use are
/// carried by carrySlots in the library's words. Groups follow PROP_PART_TYPES: a `room` part takes `roomGroup` (null
/// keeps the library's, with a note); in a door prop the doorway void tied to the door's Open state takes `roomGroup`
/// (the front room, where the door builder puts it), and another room part on the door's back side (backMembers) takes
/// `backGroup`; `keep` parts keep theirs, but a walk path in GENERATED_PATH_GROUP takes none (''), so Generate Walk Paths
/// never takes it for one of its own. Every placed part is visible and unlocked, whatever the library shows. A Door's
/// record is copied (moved by the same matrix, so the placed door opens as its states do, its helpers renumbered, its
/// sides null), with a note that its walk path isn't joined to the rooms' paths. A room part given no group keeps the
/// library's, with one note per placement (propSidesKeptNote for a door prop, naming the sides). Working parts come
/// whole, module and operator included, and their notes say what each new one needs (workingPartNotes): a fitting the
/// game reads against a part outside the prop, tied to nothing here; a bay or FTL drive at 0 m³; a shield or sensor
/// station that doesn't count while another stands. `linked` also writes the companion's `props`: the library ref (one
/// with the same path and id reused), each placed prop as read (its members in its frame, the ties among them kept; its
/// door records with stable ids; the contents of the slots its members use) and one placed prop per placement (frame: its
/// matrix; the slot map for its slots). A prop this design has read before and the library has changed since
/// (cachedPropMatches) is placed from the prop as last read, its cached entry kept as it was, with a note, so every copy
/// stays one prop for the next update. Appended writes the same parts and door records from the library, and the prop's name
/// on its Mesh and Hull parts.
/// Refuses, changing nothing: no placements, a design that is itself a prop library, a library with no props, an unknown
/// prop key (naming the props), a prop whose parts can't be a prop (propPartsProblem) or naming a part the library lacks,
/// a member whose part version stores no group (GROUP_NOT_STORED; placeKit refuses it too), a linked placement from a
/// path a library ref can't hold or into a companion keeping a props value it couldn't read (PLACED_PROPS_KEPT), and
/// pasteParts' refusals (a matrix that can't move parts, the parts limit, the triangle budget, the slots, a reference
/// that can't be read), each in its words after "can't place the prop".
#[derive(Clone)]
pub struct PlacePropsCommand {
    pub lib: LibraryInput,
    /// A list of PropPlacements as the caller gave them, each read against the library's props.
    pub placements: Value,
    pub linked: bool,
}

impl Op for PlacePropsCommand {
    fn label(&self) -> String {
        let n = if let Value::List(l) = &self.placements { l.len() } else { 0 };
        let what = if n == 1 { "Prop".to_owned() } else { format!("{n} Props") };
        format!("{} {what}", if self.linked { "Place" } else { "Append" })
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        if holds_rooms(&self.lib, &self.placements) {
            let mut w = Work::begin(before)?;
            place_all(&mut w, &self.lib, &self.placements, self.linked, None, false)?;
            return Ok(w.finish(before));
        }
        let made = place_props(before.design(), before.companion(), &self.lib, &self.placements, self.linked, false)?;
        let (design, change) = (made.design.clone(), made.change.clone());
        Ok(Made::new(design, change).recording(move |c, d| {
            let ids: Vec<PartId> = made.placed.iter().flat_map(|x| x.parts.iter().map(|p| p.0)).collect();
            let c = record_placed(c, &self.lib, made, self.linked)?.0;
            // One that stays linked has it from what the ship keeps of its library (model/edit.rs).
            let baked = baked_in(&self.lib.companion).filter(|_| !self.linked);
            told_of_copies(d, &c, &baked.into_iter().collect::<Vec<_>>(), &ids, &[])
        }))
    }
}

/// Whether some placement is of a saved room.
fn holds_rooms(lib: &LibraryInput, placements: &Value) -> bool {
    let is = |v: &Value| {
        let Value::Obj(m) = v else { return false };
        let key = field(m, "prop").and_then(text_of_value);
        library_of(&lib.companion).zip(key).is_some_and(|(l, k)| l.props.get(&Text::from(&*k)).is_some_and(|p| p.room.is_some()))
    };
    matches!(placements, Value::List(l) if l.iter().any(is))
}

/// Placements of which some are saved rooms, on the work so far, one after the other, so that each sees the names and walls of the one
/// before. `name`: what the first room of each is to be called. `into`: the design is itself a library, which takes a room in to save it.
/// The rooms and parts that came, by the library's keys and numbers, for each placement.
pub(crate) fn place_all(w: &mut Work, lib: &LibraryInput, placements: &Value, linked: bool, name: Option<&Text>, into: bool) -> Result<Vec<PlacedCopy>, SohError> {
    let one = |v: &Value| Value::List(vec![v.clone()]);
    let Value::List(all) = placements else { return Err(SohError::new(format!("{PLACE_PROP_WHAT}: {NO_PROPS_TO_PLACE}"))) };
    let mut out = vec![];
    for v in all {
        let (start, before) = (w.rooms(), w.design().clone());
        let made = place_props(w.design(), w.companion(), lib, &one(v), linked, into)?;
        let Some((read, m)) = made.placed.first().and_then(|x| Some((x.read.clone()?, x.pl.matrix))) else { continue };
        let parts = cached_parts_of(&read);
        // The names are asked of the ship before the copies are in it.
        let rooms = rooms_of_cache(&read);
        let names = rooms.as_ref().map(|r| copy_names(w.design(), w.companion(), r, parts.values(), name)).transpose()?.unwrap_or_default();
        let called: Vec<(PartId, Text)> = if rooms.is_some() { made.placed.iter().flat_map(|x| called_there(lib, x)).collect() } else { vec![] };
        let here: Vec<PlacedPart> = made.placed.iter().flat_map(|x| &x.parts).map(|(id, from)| PlacedPart { id: *id, from: from.clone(), matrix: m }).collect();
        w.after(made.design.clone(), &made.change)?;
        let (c, keys) = record_placed(w.companion().clone(), lib, made, linked)?;
        w.change_companion(|x| *x = (*c).clone());
        let ids: HashMap<PartId, PartId> = here.iter().filter_map(|x| Some((parts.get(&text_of(&x.from))?.id, x.id))).collect();
        let mut copy = PlacedCopy { ids, rooms: None };
        if let Some(r) = rooms {
            let new: Vec<PartId> = here.iter().map(|x| x.id).collect();
            let copied = PlacedProp { library: Text::from(""), prop: Text::from(""), frame: m, room_group: None, back_group: None, parts: here, removed: vec![], slots: BTreeMap::new(), room: None };
            let c = record_parts(w.companion(), &copied, &read, &new, true)?;
            w.change_companion(|x| *x = (*c).clone());
            rename_parts(w, &new, &names)?;
            w.change_companion(|x| x.names = Arc::new(x.names.iter().map(|(id, n)| (*id, n.clone())).chain(called.clone()).collect()));
            let put = put_rooms(w, &r, &Placing { at: &m, ids: &copy.ids, names: &names, palette: Some(&cached_palette(&read)), known: &Rec::new() })?;
            if let Some(key) = keys.first() {
                set_placed_room(w, key, put.clone());
            }
            let keys: Vec<Text> = put.rooms.values().cloned().collect();
            // In a library they stand wherever they were saved, some of them in one place.
            if !into {
                to_their_rooms(w, &keys)?;
            }
            remake_beside(w, &start, Remake { rooms: keys.clone(), links: put.links.values().cloned().collect(), ..Remake::default() })?;
            if !into {
                saved_rooms::standing_notes(w, &keys)?;
                say_nowhere(w, &keys)?;
            }
            if !names.is_empty() {
                let list: Vec<String> = names.iter().map(|(a, b)| format!("{} is {} here", text_of(a), text_of(b))).collect();
                w.note(format!("Names this copy took: {}.", list.join(", ")));
            }
            copy.rooms = Some(put);
        }
        if let Some(baked) = &read.baked {
            let new: Vec<PartId> = w.design().parts.iter().filter(|p| before.parts.held(p.id).is_none()).map(|p| p.id).collect();
            let c = told_of_copies(w.design(), w.companion(), &[baked], &new, &[])?;
            w.change_companion(|x| *x = (*c).clone());
        }
        out.push(copy);
    }
    let c = carried(w.design(), w.companion(), &images_of(&lib.design, &lib.companion))?;
    w.change_companion(|x| *x = (*c).clone());
    Ok(out)
}

/// What one placement came to.
pub(crate) struct PlacedCopy {
    /// The parts, by their number in the library.
    pub ids: HashMap<PartId, PartId>,
    pub rooms: Option<crate::companion::PlacedRoom>,
}

/// What a placement made: the design and its change, and what the companion records of it.
struct PlacedNow {
    design: Arc<Design>,
    change: ChangeEvent,
    placed: Vec<OnePlaced>,
    /// Each prop placed from the library, as it is read now.
    entries: Vec<(Text, Arc<CachedProp>)>,
    records: Vec<(PartId, DoorRecord)>,
    carried: Vec<CarriedSlot>,
    brought: Brought,
    /// The library's sheets that came along with their layers.
    sheets: Sheets,
}

struct OnePlaced {
    prop: Text,
    pl: PropPlacement,
    parts: Vec<(PartId, Text)>,
    slots: BTreeMap<u8, u8>,
    read: Option<Arc<CachedProp>>,
}

fn read_placement(v: &Value, at: &str, l: &PropLibrary, lib: &LibraryInput) -> Result<PropPlacement, SohError> {
    let no = |s: String| SohError::new(format!("{at}{s}"));
    let Value::Obj(m) = v else { return Err(no(" must be { prop, matrix, roomGroup, backGroup? }".to_owned())) };
    let given = field(m, "prop");
    let key = given.and_then(text_of_value);
    let Some((key, prop)) = key.and_then(|k| l.props.get(&Text::from(&*k)).map(|p| (k, p))) else {
        return Err(no(format!(": {}. {NOTHING_CHANGED}", no_such_prop_refusal(&js_text(given), l))));
    };
    let (name, library) = (text_of(&prop.name), &lib.design);
    let ids: Vec<PartId> = members_of(prop).iter().map(|x| x.0).collect();
    if let Some(lost) = ids.iter().find(|id| library.parts.held(**id).is_none()) {
        return Err(no(format!(": the prop \"{name}\" names part {lost}, which the library doesn't hold. {NOTHING_CHANGED}")));
    }
    if let Some(problem) = parts_problem(lib, prop, &ids) {
        return Err(no(format!(": the prop \"{name}\": {problem}. {NOTHING_CHANGED}")));
    }
    if let Some(p) = ids.iter().filter_map(|id| library.parts.held(*id)).find(|p| !stores_group(p)) {
        return Err(no(format!(" (\"{name}\"): the library's {} {GROUP_NOT_STORED}. {NOTHING_CHANGED}", described(p))));
    }
    let group = |k: &str| match m.get(k) {
        Some(Value::Null) => Ok(None),
        None | Some(Value::Undef) if k == "backGroup" => Ok(None),
        v => v.and_then(text_of_value).map(Some).ok_or_else(|| no(format!(": {k} must be a group name or null"))),
    };
    Ok(PropPlacement { prop: key, room_group: group("roomGroup")?, back_group: group("backGroup")?, matrix: matrix_in(field(m, "matrix"), at)? })
}

fn place_props(d: &Arc<Design>, c: &Arc<Companion>, lib: &LibraryInput, placements: &Value, linked: bool, into: bool) -> Result<PlacedNow, SohError> {
    let what = PLACE_PROP_WHAT;
    let no = |s: &str| SohError::new(format!("{what}: {s}"));
    if c.library.is_some() && !into {
        return Err(no(PROPS_INTO_LIBRARY));
    }
    let lib = &as_read(lib)?;
    let l = library_in(lib, what)?;
    let Value::List(given) = placements else { return Err(no("the placements must be a list of { prop, matrix, roomGroup, backGroup? }")) };
    if given.is_empty() {
        return Err(no(NO_PROPS_TO_PLACE));
    }
    if linked {
        if let Some(why) = library_path_problem(&Value::Str(lib.path.clone())) {
            return Err(no(&format!("the library's path {} can't be kept: {why}", quoted_text(&lib.path))));
        }
    }
    let placements = given.iter().enumerate().map(|(i, v)| read_placement(v, &format!("{what}: placement {}", i + 1), &l, lib)).collect::<Result<Vec<_>, _>>()?;
    // ---- where each prop comes from: the library, or (linked, and changed since this design read it) as last read
    let known = c.props.as_ref().filter(|_| linked).and_then(|p| p.libraries.values().find(|r| r.path == *lib.path && r.id == l.id));
    let mut sources: JsMap<&str, Source> = JsMap::new();
    for pl in &placements {
        if sources.has(&&*pl.prop) {
            continue;
        }
        let key = Text::from(&*pl.prop);
        let Some(prop) = l.props.get(&key) else { continue };
        let members = members_in(&lib.design, prop);
        let used = used_slots(members.iter().map(|x| &x.part), what, "the library's")?;
        let entry = if linked || prop.room.is_some() { Some(Arc::new(cache_entry_of(lib, prop, &members, &used)?)) } else { None };
        if let (Some(r), Some(entry)) = (known, &entry) {
            if let Some(cached) = r.cache.get(&key).filter(|cached| !cached_prop_matches(cached, entry)) {
                sources.set(&pl.prop, Source { read: Some(cached.clone()), ..cache_source(&key, &cached_parts(r, &key), cached)? });
                continue;
            }
        }
        let door = members.iter().find(|x| x.part.ty == DOOR && prop.room.is_none()).map(|x| x.part.clone());
        let record = door.as_ref().and_then(|p| door_record_of(&lib.companion, p.id));
        let back = door.as_ref().map_or_else(HashSet::new, |door| back_members(Some(&lib.design), &members, door, record.as_ref()));
        let palette = lib.design.head.header.slots.clone();
        let source = Source { key, name: text_of(&prop.name), members, palette, used, to_frame: invert_affine(&frame_of(&lib.companion, prop))?, door, record, back, cached: false, read: entry.clone(), entry, room: prop.room.is_some() };
        sources.set(&pl.prop, source);
    }
    let from: Vec<&Source> = placements.iter().filter_map(|pl| sources.get(&&*pl.prop)).collect();
    // ---- the part limit and the triangles, before anything is made (as paste_parts)
    check_part_room(d, from.iter().map(|s| s.members.len()).sum(), what, "these placements add", " parts")?;
    let copying = from.iter().flat_map(|s| &s.members).map(|x| triangles_in(&x.part)).sum();
    check_copied(copying, what, "these placements copy", ". Place fewer props in one step. Nothing was changed.")?;
    // ---- the new ids, in placement order
    let mut new_ids = NewIds::of(d);
    let mut maps: Vec<JsMap<u32, u32>> = vec![];
    for s in &from {
        let mut map = JsMap::new();
        for x in &s.members {
            map.set(u32::from(x.part.id.0), u32::from(new_ids.next(what)?.0));
        }
        maps.push(map);
    }
    let to = |i: usize, id: PartId| maps[i].get(&u32::from(id.0)).map_or(id, |x| PartId(*x as u16));
    // ---- the copies, a palette at a time: the library's, then each prop placed as last read with its own. Each group's
    // slots are carried onto the design as the groups before it left it, so no two take one free slot.
    let group_of = |i: usize| from[i].cached.then_some(&from[i].key);
    let mut groups: Vec<Option<&Text>> = vec![];
    for i in 0..from.len() {
        if !groups.contains(&group_of(i)) {
            groups.push(group_of(i));
        }
    }
    // The sheets painted in layers that the props placed as the library has them now show, those of a room's own parts among them.
    let now: Vec<&Source> = from.iter().copied().filter(|s| !s.cached).collect();
    let hidden: Vec<Arc<Part>> = now.iter().filter_map(|s| rooms_of_cache(s.entry.as_ref()?)).flat_map(|r| r.hidden).collect();
    let sheets = Sheets::of(&lib.design, &lib.companion, Some(&l.id).filter(|_| !into), &now.iter().flat_map(|s| s.members.iter().map(|x| &x.part)).chain(&hidden).collect::<Vec<_>>())?;
    let sheet_notes = sheets.notes_for(c);
    let c = &sheets.met(c);
    let incoming_of = |g: Option<&Text>| {
        let of: Vec<&Source> = (0..from.len()).filter(|&i| group_of(i) == g).map(|i| from[i]).collect();
        let list = if g.is_none() { lib.companion.surface.as_deref() } else { None };
        // A prop placed twice shows the same twice.
        let mut seen = HashSet::new();
        let mut parts: Vec<&Arc<Part>> = of.iter().filter(|s| seen.insert(&s.key)).flat_map(|s| s.members.iter().map(|x| &x.part)).collect();
        // A room's own parts come after this, and find their sheets here then.
        if g.is_none() && !sheets.all.is_empty() {
            parts.extend(&hidden);
        }
        Incoming { palette: &of[0].palette, parts, list, from: BTreeMap::new(), sheets: Some(&sheets).filter(|_| g.is_none()), whole: lib.whole && g.is_none() }
    };
    let incoming: Vec<Incoming> = groups.iter().map(|g| incoming_of(*g)).collect();
    // ---- the pictures first, onto shared sheets; then each group's library textures and repeating ones into slots
    let brought = bring(d, c, &incoming, &SLOT_WORDS)?;
    let d = &brought.design;
    let mut cur = d.clone();
    let mut added = 0;
    let (mut slot_notes, mut notes, mut carried_all) = (vec![], vec![], vec![]);
    let mut copies_at: Vec<Vec<Arc<Part>>> = vec![vec![]; from.len()];
    let mut slots_at: Vec<BTreeMap<u8, u8>> = vec![BTreeMap::new(); from.len()];
    let mut records: Vec<(PartId, DoorRecord)> = vec![];
    let mut placed_names: JsMap<PartId, String> = JsMap::new();
    for (g, inc) in groups.iter().copied().zip(&incoming) {
        let idx: Vec<usize> = (0..from.len()).filter(|&i| group_of(i) == g).collect();
        let (carried, shown) = carry(&cur, &brought.companion, inc, &[], &SLOT_WORDS)?;
        added += carried.added;
        slot_notes.extend(carried.notes.iter().cloned());
        let mut made: Vec<Arc<Part>> = vec![];
        for i in idx {
            let (pl, src) = (&placements[i], from[i]);
            let m = multiply(&pl.matrix, &src.to_frame);
            let mut kept: HashSet<&str> = HashSet::new();
            for x in &src.members {
                let at = format!("{what}: placement {} (\"{}\"): the library's {}", i + 1, src.name, described(&x.part));
                if !stores_group(&x.part) {
                    return Err(SohError::new(format!("{at} {GROUP_NOT_STORED}. {NOTHING_CHANGED}")));
                }
                let id = to(i, x.part.id);
                let ties = ties_of(&x.part, id, &maps[i], &at)?;
                // Hidden or locked in the library is the library's view: the placed part is visible and unlocked.
                let copy = in_view(copy_part_as(&x.part, id, &at, Some(&m))?);
                let copy = shown.on(&with_ties(copy, &ties).map_err(|e| in_front(&at, e))?)?;
                let (group, side) = placed_group(&x.part, src, pl.room_group.as_deref(), pl.back_group.as_deref());
                kept.extend(side.map(|s| s.name()));
                let copy = if group == x.part.header.group { copy } else { Arc::new(copy.with_header(PartHeader { group, ..copy.header.clone() })) };
                check_part_round_trip(&copy).map_err(|e| in_front(&at, e))?;
                copies_at[i].push(copy.clone());
                made.push(copy);
            }
            if let Some(door) = &src.door {
                if let Some(record) = &src.record {
                    records.push((to(i, door.id), placed_record(record, door.id, &m, &maps[i])?));
                }
                notes.push(prop_door_path_note(&src.name, &lib.path));
            }
            if !kept.is_empty() {
                let sides: Vec<PlacedRoomsUnfound> = PlacedRoomsUnfound::ALL.iter().copied().filter(|s| kept.contains(s.name())).collect();
                notes.push(if src.door.is_some() { prop_sides_kept_note(&src.name, &sides) } else { prop_room_kept_note(&src.name) });
            }
            for x in &src.members {
                placed_names.set(to(i, x.part.id), src.name.clone());
            }
            slots_at[i] = src.used.iter().filter_map(|s| Some((*s, *carried.map.get(s)?))).collect();
        }
        cur = with_added(&carried.put(&cur)?, &made);
        carried_all.extend(carried.carried);
    }
    notes.extend(sources.values().filter(|s| s.cached).map(|s| prop_placed_as_read_note(&s.name)));
    let copies = copies_at.concat();
    let design = with_added(d, &copies);
    notes.extend(working_part_notes(&design, &placed_names)?);
    let mut all_notes = slot_notes;
    all_notes.extend(sheet_notes);
    all_notes.extend(clamp_notes(&cur.head.header.slots, every_face(&copies))?);
    all_notes.extend(notes);
    let ids: Vec<PartId> = copies.iter().map(|p| p.id).collect();
    let placed = (0..from.len()).map(|i| OnePlaced {
        prop: from[i].key.clone(),
        pl: placements[i].clone(),
        parts: from[i].members.iter().map(|x| (to(i, x.part.id), x.stable.clone())).collect(),
        slots: std::mem::take(&mut slots_at[i]),
        read: from[i].read.clone(),
    });
    let placed = placed.collect();
    let entries = sources.values().filter_map(|s| Some((s.key.clone(), s.entry.clone()?))).collect();
    let (design, change) = if added > 0 {
        // The palette is in the design's header, which only a design change covers; so the parts added are named in the notes.
        let one = ids.len() == 1;
        all_notes.push(format!("{} {} {} added", if one { "part" } else { "parts" }, id_texts(&ids).join(", "), if one { "was" } else { "were" }));
        (cur.with_parts(design.parts.clone()), ChangeEvent::design(PartIds { added: ids, removed: vec![], changed: vec![] }))
    } else {
        (design, ChangeEvent::parts(ids, vec![], vec![]))
    };
    Ok(PlacedNow { design, change: brought.told(change.with_notes(all_notes)), placed, entries, records, carried: carried_all, brought, sheets })
}

/// What placing props would cost the ship's palette, or why it is refused.
pub fn placing_cost(d: &Arc<Design>, c: &Arc<Companion>, lib: &LibraryInput, props: &[Text]) -> Result<PlacingCost, SohError> {
    let what = "can't tell what the props cost";
    let read = as_read(lib)?;
    let l = library_in(&read, what)?;
    // As a linked placement takes it: a prop this ship has comes as it last read it.
    let known = c.props.as_ref().and_then(|p| p.libraries.values().find(|r| r.path == *lib.path && r.id == l.id));
    let (mut now, mut before): (Vec<Arc<Part>>, Vec<(Arc<CachedProp>, Vec<Arc<Part>>)>) = (vec![], vec![]);
    for key in props {
        let Some(prop) = l.props.get(key) else { return Err(SohError::new(format!("{what}: {}", no_such_prop_refusal(&text_of(key), &l)))) };
        let entry = prop_as_read(lib, &text_of(key))?;
        let cached = known.and_then(|r| r.cache.get(key)).filter(|was| entry.as_ref().is_some_and(|now| !cached_prop_matches(was, now)));
        match cached {
            Some(p) => before.push((p.clone(), shown_parts(p))),
            None => {
                now.extend(members_in(&read.design, prop).into_iter().map(|x| x.part));
                // A room's own painted parts are on the library's palette too.
                now.extend(entry.iter().filter_map(|p| rooms_of_cache(p)).flat_map(|r| r.hidden));
            }
        }
    }
    let palettes: Vec<_> = before.iter().map(|x| cached_slots(&x.0)).collect();
    let sheets = Sheets::of(&read.design, &read.companion, Some(&l.id), &now.iter().collect::<Vec<_>>())?;
    let mut incoming = vec![Incoming { palette: &read.design.head.header.slots, parts: now.iter().collect(), list: read.companion.surface.as_deref(), from: BTreeMap::new(), sheets: Some(&sheets), whole: lib.whole }];
    incoming.extend(before.iter().zip(&palettes).map(|(x, p)| Incoming { palette: p, parts: x.1.iter().collect(), list: None, from: BTreeMap::new(), sheets: None, whole: false }));
    let on = |s: &State| cost_of(d, &bring(s.design(), &sheets.met(s.companion()), &incoming, &SLOT_WORDS)?, &incoming, &SLOT_WORDS);
    Ok(climb(&State::new(d.clone(), c.clone()), &mut |s| on(s))?.0)
}

/// Every part of a cached prop with faces of its own: its members, and those its rooms keep.
pub(crate) fn shown_parts(p: &CachedProp) -> Vec<Arc<Part>> {
    cached_parts_of(p).values().cloned().chain(rooms_of_cache(p).into_iter().flat_map(|r| r.hidden)).collect()
}

/// One above the highest number a key with this prefix has, among those in use and those kept as read.
pub(crate) fn first_free<'a>(keys: impl Iterator<Item = &'a Text>, prefix: &str) -> f64 {
    1.0 + keys.fold(0.0, |n, k| js_max(n, key_number(k, prefix)))
}

/// The keys of the placed props a file had that couldn't be used.
pub(crate) fn unused_placed(c: &Companion) -> impl Iterator<Item = &Text> {
    c.unused.iter().filter_map(|u| u.props.as_ref()?.placed.as_ref()).flat_map(|m| m.iter().map(|(k, _)| k))
}

/// Which of the library's parts each part of a placed copy is, and the matrix from there to here.
fn copied_of(lib: &LibraryInput, x: &OnePlaced) -> Result<Copied, SohError> {
    let def = library_of(&lib.companion).and_then(|l| l.props.get(&x.prop).cloned());
    let Some(def) = def else { return Ok(Copied { parts: BTreeMap::new(), matrix: x.pl.matrix }) };
    let parts = x.parts.iter().filter_map(|(here, from)| Some((*def.members.get(from)?, *here))).collect();
    Ok(Copied { parts, matrix: multiply(&x.pl.matrix, &invert_affine(&frame_of(&lib.companion, &def))?) })
}

/// What the pieces of a saved room are called where it comes from, by their numbers here: a part by its own name, a body of a linked prop by the
/// prop's. A copy's own library knows the room's name alone.
fn called_there(lib: &LibraryInput, x: &OnePlaced) -> Vec<(PartId, Text)> {
    let c = &lib.companion;
    let Some(def) = library_of(c).and_then(|l| l.props.get(&x.prop).cloned()) else { return vec![] };
    let props = placed_props_of(c);
    let mut of_prop: HashMap<PartId, &Text> = HashMap::new();
    // A copy of a saved room names no piece in it: its name is the room's.
    for pp in props.placed.values().filter(|pp| pp.room.is_none()) {
        if let Some(p) = props.libraries.get(&pp.library).and_then(|l| l.cache.get(&pp.prop)) {
            of_prop.extend(pp.parts.iter().map(|y| (y.id, &p.name)));
        }
    }
    let is_body = |id: PartId| lib.design.parts.held(id).is_some_and(|p| p.ty == MESH || p.ty == HULL);
    let name = |id: PartId| c.names.get(&id).cloned().or_else(|| trimmed_part_name(of_prop.get(&id).copied().filter(|_| is_body(id))).ok().flatten());
    x.parts.iter().filter_map(|(here, from)| Some((*here, name(*def.members.get(from)?)?))).collect()
}

/// The bodies of appended props take the prop's name: nothing else says afterwards what a plain Mesh or Hull part is. A saved
/// room's parts are its walls, and a linked prop's name is in the companion's `props`.
fn named_by_prop(c: Arc<Companion>, made: &PlacedNow, l: &PropLibrary) -> Arc<Companion> {
    let mut names = (*c.names).clone();
    for x in made.placed.iter().filter(|x| x.read.as_ref().is_none_or(|r| r.room.is_none())) {
        let Some(name) = l.props.get(&x.prop).and_then(|p| trimmed_part_name(Some(&p.name)).ok().flatten()) else { continue };
        for (id, _) in &x.parts {
            if made.design.parts.held(*id).is_some_and(|p| p.ty == MESH || p.ty == HULL) {
                names.insert(*id, name.clone());
            }
        }
    }
    if names == *c.names { c } else { Arc::new(Companion { names: Arc::new(names), ..(*c).clone() }) }
}

/// The entries of the slots just carried that the set lists as a Surface are one here too: its pieces run past the picture's edge.
fn as_the_set_lists(c: Arc<Companion>, set: &Companion, carried: &[CarriedSlot]) -> Arc<Companion> {
    let (Some(here), Some(there)) = (c.surface.as_ref(), set.surface.as_ref()) else { return c };
    let mut textures = (*here.textures).clone();
    for t in textures.iter_mut() {
        let new = t.place.as_ref().is_some_and(|p| carried.iter().any(|x| u16::from(x.slot) == p.slot));
        if new && there.textures.iter().any(|s| s.repeats && s.name == t.name) {
            t.repeats = true;
        }
    }
    let surface = Some(Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(**here).clone() }));
    Arc::new(Companion { surface, ..(*c).clone() })
}

fn record_placed(c: Arc<Companion>, lib: &LibraryInput, made: PlacedNow, linked: bool) -> Result<(Arc<Companion>, Vec<Text>), SohError> {
    let what = PLACE_PROP_WHAT;
    // The texture list follows the slots the placement carried (final review I2), as paste_parts and place_kit do.
    let mut out = list_carried(&made.brought.record(&made.sheets.met(&c)), &made.carried);
    let copies = made.placed.iter().map(|x| copied_of(lib, x)).collect::<Result<Vec<_>, _>>()?;
    out = carry_stacks(&made.design, &out, &made.sheets, &copies)?;
    if lib.whole {
        out = as_the_set_lists(out, &lib.companion, &made.carried);
    }
    for (id, r) in &made.records {
        out = with_door_record(&out, *id, Some(r))?;
    }
    let game = images_of(&lib.design, &lib.companion);
    out = carried(&made.design, &out, &game)?;
    let l = library_in(lib, what)?;
    if !linked {
        return Ok((named_by_prop(out, &made, &l), vec![]));
    }
    let props = placed_props_of(&out);
    let path = Text::from(&*lib.path);
    // A ref with the same path and id is reused; else a new key past every one in use or kept as read.
    let same = props.libraries.iter().find(|(_, r)| r.path == path && r.id == l.id).map(|(k, _)| k.clone());
    let ref_key = same.unwrap_or_else(|| {
        let kept = out.unused.iter().filter_map(|u| u.props.as_ref()?.libraries.as_ref()).flat_map(|m| m.iter().map(|(k, _)| k));
        Text::from(format!("lib-{}", to_js_string(first_free(props.libraries.iter().map(|(k, _)| k).chain(kept), "lib-"))))
    });
    let mut cache = props.libraries.get(&ref_key).map_or_else(Rec::new, |r| (*r.cache).clone());
    // A prop placed from the library refreshes its entry; one placed as last read keeps its entry as it was.
    for (key, entry) in made.entries {
        cache.insert(key, entry);
    }
    let mut next = (*props).clone();
    let mut k = first_free(props.placed.iter().map(|(k, _)| k).chain(unused_placed(&out)), "placed-");
    next.libraries.insert(ref_key.clone(), LibraryRef { path, id: l.id.clone(), cache: Arc::new(cache) });
    let mut keys = vec![];
    for x in made.placed {
        let parts = x.parts.into_iter().map(|(id, from)| PlacedPart { id, from, matrix: x.pl.matrix }).collect();
        let group = |g: Option<String>| g.map(Text::from);
        let placed = PlacedProp {
            library: ref_key.clone(),
            prop: x.prop,
            frame: x.pl.matrix,
            room_group: group(x.pl.room_group),
            back_group: group(x.pl.back_group),
            parts,
            removed: vec![],
            slots: x.slots,
            // Which rooms it is is said once they are in the ship (`place_all`). That it is a room is said now: a room may have no parts.
            room: x.read.as_ref().and_then(|r| r.room.as_ref()).map(|_| Arc::default()),
        };
        if let Some(read) = &x.read {
            let ids: Vec<PartId> = placed.parts.iter().map(|x| x.id).collect();
            out = record_parts(&out, &placed, read, &ids, false)?;
        }
        let key = Text::from(format!("placed-{}", to_js_string(k)));
        keys.push(key.clone());
        next.placed.insert(key, placed);
        k += 1.0;
    }
    Ok((put_placed_props(&out, next, what)?, keys))
}

/// The layers a host read last, by file and hash: a panel gives the same library again with each value tried.
type LastLayers = Option<(Vec<(String, [u64; 3])>, Rec<Arc<Raster>>)>;
static LAYERS: Mutex<LastLayers> = Mutex::new(None);

/// The length of `b` and 128 bits of hash of it, which tell files that are the same from others: some ten times as fast as their SHA-256,
/// as the whole library comes again for each value tried in the prop panel.
fn quick_name(b: &[u8]) -> [u64; 3] {
    let (mut x, mut y) = (0x9e37_79b9_7f4a_7c15_u64, 0xc2b2_ae3d_27d4_eb4f_u64);
    let mut add = |w: u64| {
        x = (x ^ w).wrapping_mul(0xff51_afd7_ed55_8ccd);
        x ^= x >> 32;
        y = (y ^ w).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        y ^= y >> 29;
    };
    let (words, rest) = b.as_chunks::<8>();
    words.iter().for_each(|w| add(u64::from_le_bytes(*w)));
    rest.iter().for_each(|b| add(u64::from(*b)));
    [b.len() as u64, x, y]
}

/// `c` with the pixels of its layers, from the PNGs of `layers`, by the files it names. What isn't given or can't be used stays unread:
/// its sheet then comes as a picture, and a note says so (carry_stacks.rs). `lib`: the library as the host gives it. Its `fonts` are known to
/// this copy of the core from then on, as a sheet that comes along is lettered with them.
pub fn with_layers(c: &Arc<Companion>, lib: &Map) -> Result<Arc<Companion>, SohError> {
    if let Some(Value::List(fonts)) = lib.get("fonts") {
        for f in fonts {
            let Value::Obj(f) = f else { continue };
            if let (Some(Value::Str(sha256)), Some(Value::Bytes(b))) = (f.get("sha256"), f.get("bytes")) {
                // One that can't be used is as one that isn't there: its sheets stay as they were committed.
                let _ = give_own_font(sha256, b);
            }
        }
    }
    let (Some(entry), Some(Value::Obj(given))) = (&c.surface, lib.get("layers")) else { return Ok(c.clone()) };
    let files: Vec<(String, &[u8])> = given.iter().filter_map(|(k, v)| if let Value::Bytes(b) = v { Some((k.to_string(), &b[..])) } else { None }).collect();
    if files.is_empty() {
        return Ok(c.clone());
    }
    let key: Vec<(String, [u64; 3])> = files.iter().map(|(f, b)| (f.clone(), quick_name(b))).collect();
    let mut last = LAYERS.lock().unwrap_or_else(PoisonError::into_inner);
    if last.as_ref().is_none_or(|(k, _)| *k != key) {
        let mut bytes = JsMap::new();
        files.iter().for_each(|(f, b)| drop(bytes.set(f.clone(), LayerBytes::U8s(b.to_vec()))));
        let read = read_layers(Some(&ReadLayersOf::SurfaceEntry(entry.clone())), &bytes, &ReadLayersO::default())?;
        *last = Some((key, read.pixels.iter().map(|(f, r)| (Text::from(&**f), r.clone())).collect()));
    }
    let mut pixels = entry.pixels.as_deref().cloned().unwrap_or_default();
    last.iter().flat_map(|x| x.1.iter()).for_each(|(f, r)| pixels.insert(f.clone(), r.clone()));
    Ok(with_entry(c, &Arc::new(SurfaceEntry { pixels: Some(Arc::new(pixels)), ..(**entry).clone() })))
}

impl FromValue for LibraryInput {
    /// `place` is the function it is given to; the companion comes as its text or by its handle.
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let m = plain::object(v, &format!("{place}: the library"))?;
        let design = Arc::<Design>::from_value(m.get("design").unwrap_or(&Value::Undef), &format!("{place}: the design"))?;
        let companion = match m.get("companion") {
            Some(Value::Str(text)) => read_companion(text)?,
            // As a caller of the api gives it (api/edits_in.rs): it may hold its layers' pixels, which its text doesn't.
            Some(v @ Value::Handle(_)) => crate::handles::companion(v)?,
            _ => return Err(plain::must_be(&format!("{place}: the companion"), "a companion")),
        };
        let companion = with_layers(&companion, m)?;
        let path = m.get("path").and_then(text_of_value).ok_or_else(|| plain::must_be(&format!("{place}: the library's path"), "its path from this design's folder, like Props.SoH"))?;
        let whole = matches!(m.get("whole"), Some(Value::Bool(true)));
        Ok(LibraryInput { design, companion, path, whole })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::{Depth, SurfaceTexture, TexturePlace, TextureSource};

    /// Entries for pictures in slots 2 and 3, named as given.
    fn listing(of: &[(&str, bool)]) -> Arc<Companion> {
        let textures = (2u16..).zip(of).map(|(slot, (name, repeats))| SurfaceTexture {
            id: Text::from(format!("tex-{slot}")),
            name: Text::from(*name),
            source: TextureSource::Slot(slot),
            depth: Depth::Auto,
            dither: false,
            repeats: *repeats,
            place: Some(TexturePlace { slot, rect: None }),
            crop: None,
            source_hash: None,
            pictures: None,
            from: None,
            trim: None,
            game: None,
            no_source: false,
            extra: None,
        });
        let surface = SurfaceEntry { textures: Arc::new(textures.collect()), ..Default::default() };
        Arc::new(Companion { surface: Some(Arc::new(surface)), ..(*empty_companion()).clone() })
    }

    #[test]
    fn a_surface_of_the_set_is_a_surface_where_its_piece_is_placed() {
        let set = listing(&[("Weave", true), ("Sign", false)]);
        let carried = [CarriedSlot { slot: 2, name: Text::from("Weave"), image: true }, CarriedSlot { slot: 3, name: Text::from("Sign"), image: true }];
        let out = as_the_set_lists(listing(&[("Weave", false), ("Sign", false)]), &set, &carried);
        let repeats: Vec<bool> = out.surface.as_ref().unwrap().textures.iter().map(|t| t.repeats).collect();
        assert_eq!(repeats, [true, false]);
    }
}
