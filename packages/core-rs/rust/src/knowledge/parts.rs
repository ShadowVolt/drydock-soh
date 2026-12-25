// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The part reference: for every part type, what it is for, what it needs, how it is placed, its states and its settings
//! with their defaults (the text is in part_entries.rs). The settings' names, kinds and choices are read from the settings
//! model for a fresh part of each type (fresh_part.rs), so they are exactly what the edits accept; each default is the value
//! the game's constructor gives.

use super::fresh_part::fresh_part;
use super::part_entries::{Default_, Entry, ENTRIES, MEANING};
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, LADDER, LANDING_GEAR, LIFT, TURRET, WALK_PATH};
use crate::format::parts::{part_family, part_type_name, Family, StateId};
use crate::geometry::state::{DOOR_CLOSED, DOOR_OPEN, GEAR_EXTENDED, GEAR_RETRACTED};
use crate::given::TypeOrName;
use crate::js::jsnum::to_js_string;
use crate::model::settings::read_settings;
use crate::model::state_parts::{LIFT_CAR, LIFT_CAR_ORIGINAL, LIFT_DOOR_JIG, LIFT_ROOM_VOID};
use crate::planned::Makers;
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// Every part type's reference entry, by type number.
pub fn part_references() -> &'static BTreeMap<u8, PartReference> {
    static ALL: OnceLock<BTreeMap<u8, PartReference>> = OnceLock::new();
    ALL.get_or_init(|| ENTRIES.iter().filter_map(|e| Some((e.ty, build(e)?))).collect())
}

named! {
    pub enum ReferenceFamily {
        Mesh = "mesh",
        Void = "void",
        Barrier = "barrier",
        Screen = "screen",
        Station = "station",
        Console = "console",
        Icon = "icon",
        State = "state",
        Path = "path",
        Other = "other",
    }
}

named! {
    /// How a part's geometry is laid out: 'faces', a face list; 'floor-quad', one quad lying
    /// on the floor (an icon at a spot); 'wall-quad', one upright quad (a screen); 'point', an icon quad that marks a point;
    /// 'segment', a path or fence segment; 'state-faces', a face list for each of the part's states.
    pub enum Placement {
        Faces = "faces",
        FloorQuad = "floor-quad",
        WallQuad = "wall-quad",
        Point = "point",
        Segment = "segment",
        StateFaces = "state-faces",
    }
}

#[derive(Clone)]
pub struct SettingReference {
    pub name: String,
    /// The settings model's kind (model/settings.ts SettingSpec.kind).
    pub kind: String,
    /// For a choice: the names of the values 0, 1, 2, ...
    pub choices: Option<Vec<String>>,
    /// What a new part of the type holds: the game constructor's value. Undef where the reference has none.
    pub default: Value,
    pub meaning: String,
}

#[derive(Clone)]
pub struct PartReference {
    pub ty: u8,
    /// As partTypeName gives it.
    pub name: String,
    /// The name the game's designer shows (the class's TypeName).
    pub title: String,
    pub family: ReferenceFamily,
    /// One or two plain sentences.
    pub purpose: String,
    pub requires: Vec<String>,
    pub placement: Placement,
    /// A state part's states, by id.
    pub states: Option<Vec<PartReferenceState>>,
    pub settings: Vec<SettingReference>,
    /// The game source lines the entry comes from.
    pub source: String,
}

#[derive(Clone)]
pub struct PartReferenceState {
    pub id: StateId,
    pub name: String,
}


fn family_of(f: Family) -> ReferenceFamily {
    match f {
        Family::MeshBase => ReferenceFamily::Mesh,
        Family::Void => ReferenceFamily::Void,
        Family::Barrier => ReferenceFamily::Barrier,
        Family::Screen => ReferenceFamily::Screen,
        Family::Icon | Family::Post => ReferenceFamily::Icon,
        Family::Station => ReferenceFamily::Station,
        Family::Console => ReferenceFamily::Console,
        Family::StatePart => ReferenceFamily::State,
        Family::Path => ReferenceFamily::Path,
        Family::Fence => ReferenceFamily::Other,
    }
}

fn placement_of(f: ReferenceFamily) -> Placement {
    match f {
        ReferenceFamily::Mesh | ReferenceFamily::Void | ReferenceFamily::Barrier => Placement::Faces,
        ReferenceFamily::Screen | ReferenceFamily::Station => Placement::WallQuad,
        ReferenceFamily::Console | ReferenceFamily::Icon => Placement::FloorQuad,
        ReferenceFamily::State => Placement::StateFaces,
        ReferenceFamily::Path | ReferenceFamily::Other => Placement::Segment,
    }
}

/// A state part's states with their names, by id.
fn states_of(ty: u8) -> Option<Vec<PartReferenceState>> {
    let named = |l: &[(StateId, &str)]| l.iter().map(|(id, n)| PartReferenceState { id: *id, name: (*n).to_owned() }).collect();
    Some(match ty {
        DOOR => named(&[(DOOR_CLOSED, "Closed"), (DOOR_OPEN, "Open")]),
        LANDING_GEAR => named(&[(GEAR_EXTENDED, "Extended"), (GEAR_RETRACTED, "Retracted")]),
        LIFT => named(&[(LIFT_CAR, "Car"), (LIFT_DOOR_JIG, "DoorJig"), (LIFT_CAR_ORIGINAL, "CarOriginal"), (LIFT_ROOM_VOID, "RoomVoid")]),
        // AuScTurret::STATES (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9984-10010): the base, the gun, the
        // gunner's screen, 10 firing and 10 reloading frames.
        TURRET => ["Base", "Gun", "GunnerScreen"]
            .map(str::to_owned)
            .into_iter()
            .chain((1..=10).map(|i| format!("GunFire{i}")))
            .chain((1..=10).map(|i| format!("GunReload{i}")))
            .zip(0..)
            .map(|(name, id)| PartReferenceState { id: StateId(id), name })
            .collect(),
        _ => return None,
    })
}

/// What every station's purpose adds: a station is only a screen, so it needs furniture under it, at the desk height
/// build/clearances.rs gives.
const STATION_FURNITURE: &str = "Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game";

fn default_value(d: &Default_) -> Value {
    match d {
        Default_::Num(x) => Value::Num(*x),
        Default_::Bool(b) => Value::Bool(*b),
        Default_::Text(t) => Value::Str((*t).to_owned()),
        Default_::Three(v) => Value::List(v.iter().map(|x| Value::Num(*x)).collect()),
    }
}

/// None for a type the format doesn't know, which the table has none of.
fn build(e: &Entry) -> Option<PartReference> {
    let family = family_of(part_family(e.ty)?);
    let fresh = fresh_part(e.ty, None).ok()?;
    let said = |l: &[(&'static str, &'static str)], name: &str| l.iter().find(|(n, _)| *n == name).map(|(_, m)| *m);
    let settings = read_settings(&fresh)
        .iter()
        .map(|(s, _)| SettingReference {
            name: s.name.to_owned(),
            kind: s.kind.name().to_owned(),
            choices: s.choices.map(|c| c.iter().map(|n| (*n).to_owned()).collect()),
            default: e.defaults.iter().find(|(n, _)| *n == s.name).map_or(Value::Undef, |(_, d)| default_value(d)),
            meaning: said(e.meanings, s.name).or_else(|| said(MEANING, s.name)).unwrap_or("").to_owned(),
        })
        .collect();
    let furniture = (family == ReferenceFamily::Station).then_some(STATION_FURNITURE);
    Some(PartReference {
        ty: e.ty,
        name: part_type_name(e.ty).to_owned(),
        title: e.title.to_owned(),
        family,
        purpose: e.purpose.to_owned(),
        requires: e.requires.iter().copied().chain(furniture).map(str::to_owned).collect(),
        placement: e.placement.unwrap_or_else(|| placement_of(family)),
        states: states_of(e.ty),
        settings,
        source: e.source.to_owned(),
    })
}

/// A name as lookups compare it: lower case, without spaces or punctuation ("Helm Station" -> "helmstation").
fn key(s: &str) -> String {
    s.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect()
}

/// Each type by its name, its title and the short names WalkPath and Ladder.
fn by_name() -> &'static HashMap<String, u8> {
    static NAMES: OnceLock<HashMap<String, u8>> = OnceLock::new();
    NAMES.get_or_init(|| part_references().values().flat_map(|r| [(key(&r.name), r.ty), (key(&r.title), r.ty)]).chain([(key("WalkPath"), WALK_PATH), (key("Ladder"), LADDER)]).collect())
}

/// `part_reference`, with no copy made.
pub(crate) fn reference_of(type_or_name: &TypeOrName) -> Result<&'static PartReference, SohError> {
    match type_or_name {
        TypeOrName::Type(n) => {
            let ty = ((0.0..=255.0).contains(n) && n.trunc() == *n).then_some(*n as u8);
            ty.and_then(|t| part_references().get(&t)).ok_or_else(|| SohError::new(format!("there is no part type {}", to_js_string(*n))))
        }
        TypeOrName::Name(s) => by_name().get(&key(s)).and_then(|t| part_references().get(t)).ok_or_else(|| SohError::new(format!("there is no part type named '{s}'"))),
    }
}

/// The reference entry for a part type, by number or by name: its type name ('StationHelm'), the game's title ('Helm
/// Station') or a short name ('WalkPath'), ignoring case, spaces and punctuation.
pub fn part_reference(type_or_name: &TypeOrName) -> Result<PartReference, SohError> {
    reference_of(type_or_name).cloned()
}
