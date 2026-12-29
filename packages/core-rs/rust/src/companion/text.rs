// SPDX-License-Identifier: MIT
//! The companion file's text, read and written (companion/index.ts readCompanion and writeCompanion). The sections with
//! records of their own are read and written in their own files: this one puts them together.

use super::given::{flag, id, id_key, id_list, id_record, ids, list, nums, num, num_list, obj, one_of, record, rest, some_map, text, text_value, word, Out};
use super::index::{ReadCompanionO, ReadCompanionResult, RecoveryLeftOut, WriteCompanionOptions};
use super::new_part_type::NEW_PART_TYPES;
use super::rec::{IdMap, Rec, Text};
use super::types::*;
use super::{cursor, doors, drawings, faces, folding, game_textures, groups, guide, hidden_faces, ignored, links, new_part_type, part_names, placed_props, prop_library, rooms, sketches, surface, systems};
use crate::format::errors::SohError;
use crate::js::json::{parse, stringify, string_value, Key, Map};
use crate::js::jsstr::cmp_utf16_units;
use crate::js::jsnum::{is_js_whitespace, to_js_string};
use crate::vec3::{dot, length_hypot, Vec3};
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// JSON nested deeper than this (the file's top object is level 1) is refused on read and cut to null on write.
const MAX_DEPTH: usize = 64;

const DOORS: [(&str, DoorsAre); 3] = [("closed", DoorsAre::Closed), ("open", DoorsAre::Open), ("stored", DoorsAre::Stored)];
const GEAR: [(&str, GearIs); 3] = [("retracted", GearIs::Retracted), ("extended", GearIs::Extended), ("stored", GearIs::Stored)];
const VIEWS: [(&str, FitView); 6] = [("front", FitView::Front), ("back", FitView::Back), ("left", FitView::Left), ("right", FitView::Right), ("top", FitView::Top), ("bottom", FitView::Bottom)];
const AXES: [(&str, Axis); 3] = [("x", Axis::X), ("y", Axis::Y), ("z", Axis::Z)];
const KEEPS: [(&str, bool); 2] = [("positive", true), ("negative", false)];
const REFERENCE_KEYS: [&str; 11] = ["id", "file", "view", "origin", "u", "v", "widthFt", "heightFt", "opacity", "locked", "shown"];

fn too_deep(v: &Value, depth: usize) -> bool {
    match v {
        Value::List(l) => depth > MAX_DEPTH || l.iter().any(|x| too_deep(x, depth + 1)),
        Value::Obj(m) => depth > MAX_DEPTH || m.iter().any(|(_, x)| too_deep(x, depth + 1)),
        _ => false,
    }
}

// ------------------------------------------------------------------ the entries this file reads itself

/// Why a value isn't a picture path a companion keeps, or None when it is one: relative to the design's folder, names joined
/// by /, none of them empty, . or .., and no backslash, colon or control character.
pub(super) fn reference_file_problem(file: Option<&Value>) -> Option<String> {
    let good = text(file).is_some_and(|t| {
        let u = t.to_units();
        let odd = |u: &u16| *u < 0x20 || *u == u16::from(b'\\') || *u == u16::from(b':');
        !u.iter().any(odd) && u.split(|u| *u == u16::from(b'/')).all(|n| !n.is_empty() && n.iter().any(|u| *u != u16::from(b'.')) || n.len() > 2)
    });
    (!good).then(|| "its file must be a path inside the design's folder, with / between names and no .., drive or leading /, like references/side.png".to_owned())
}

/// The right and the up of a picture on an axis view: it faces that view's camera (render/cameras.ts viewBasis).
pub(super) fn axis_frame(view: FitView) -> (Vec3, Vec3) {
    match view {
        FitView::Front => ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        FitView::Back => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        FitView::Left => ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        FitView::Right => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        FitView::Top => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        FitView::Bottom => ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    }
}

/// A reference picture, or why it isn't one: the first fault found.
pub(super) fn read_plane(v: &Value) -> Result<ReferencePlane, String> {
    let o = obj(v).ok_or("a reference picture is an object: { id, file, view, origin, u, v, widthFt, heightFt, opacity, locked, shown }")?;
    let id = text(o.get("id")).filter(|t| t.as_str().is_some_and(|s| super::given::number_after(s, "ref-").is_some())).ok_or("its id must be 'ref-' and a whole number from 1, like ref-1")?;
    let file = match reference_file_problem(o.get("file")) {
        Some(why) => return Err(why),
        None => text(o.get("file")).unwrap_or_else(|| "".into()),
    };
    let view = match o.get("view") {
        Some(Value::Null) => None,
        v => Some(one_of(v, &VIEWS).ok_or("its view must be one of front, back, left, right, top, bottom, or null")?),
    };
    let origin = nums::<3>(o.get("origin")).ok_or("its origin must be a point [x, y, z] in feet")?;
    // JSON keeps doubles exactly, so this only allows hand edits' rounding.
    const TOL: f64 = 1e-6;
    let unit = |x: &Vec3| (length_hypot(x) - 1.0).abs() <= TOL;
    let square = nums::<3>(o.get("u")).zip(nums::<3>(o.get("v"))).filter(|(u, v)| unit(u) && unit(v) && dot(u, v).abs() <= TOL);
    let (u, v) = square.ok_or("its u and v must be unit directions [x, y, z] square to each other")?;
    if let Some(view) = view {
        let (right, up) = axis_frame(view);
        let near = |x: &Vec3, y: &Vec3| (0..3).all(|i| (x[i] - y[i]).abs() <= TOL);
        if !near(&u, &right) || !near(&v, &up) {
            let name = VIEWS.iter().find(|(_, x)| *x == view).map_or("", |(n, _)| n);
            return Err(format!("its u and v must be the {name} view's frame (see referenceFrame), or its view null for a plane turned any other way"));
        }
    }
    let above_0 = |k: &str| num(o.get(k)).filter(|x| *x > 0.0);
    let (width_ft, height_ft) = above_0("widthFt").zip(above_0("heightFt")).ok_or("its widthFt and heightFt must be numbers above 0")?;
    let opacity = num(o.get("opacity")).filter(|x| (0.0..=1.0).contains(x)).ok_or("its opacity must be a number from 0 to 1")?;
    let (locked, shown) = flag(o.get("locked")).zip(flag(o.get("shown"))).ok_or("its locked and shown must each be true or false")?;
    Ok(ReferencePlane { id, file, view, origin, u, v, width_ft, height_ft, opacity, locked, shown, extra: rest(o, &REFERENCE_KEYS) })
}

/// Live symmetry, or why it isn't that: exactly { axis, at, keep }.
pub(super) fn read_symmetry(v: &Value) -> Result<LiveSymmetry, String> {
    let read = || {
        let m = obj(v).filter(|m| !super::given::has_other_keys(m, &["axis", "at", "keep"]))?;
        Some(LiveSymmetry { axis: one_of(m.get("axis"), &AXES)?, at: num(m.get("at"))?, keep_positive: one_of(m.get("keep"), &KEEPS)? })
    };
    read().ok_or_else(|| "live symmetry is { axis, at, keep }: axis 'x', 'y' or 'z', at a number of feet, keep 'positive' or 'negative'".to_owned())
}

const DOOR_KEYS: &str = "doorIs is { door's part id: 'open', 'closed' or 'locked' }";
const LIFT_KEYS: &str = "liftAt is { lift's part id: the name of its stop }";

/// The doors and lifts a state sets one by one (`doorIs`, `liftAt`), or why they can't be read.
pub fn read_apart(m: &Map) -> Result<Option<&'static StatesApart>, &'static str> {
    fn all<T>(v: Option<&Value>, read: impl Fn(&Value) -> Option<T>) -> Option<IdMap<T>> {
        match v {
            None | Some(Value::Undef) => Some(IdMap::new()),
            Some(v) => obj(v)?.iter().map(|(k, v)| Some((id_key(k)?, read(v)?))).collect(),
        }
    }
    let doors = all(m.get("doorIs"), |v| if let Value::Str(s) = v { DoorIs::from_name(s) } else { None }).ok_or(DOOR_KEYS)?;
    let lifts = all(m.get("liftAt"), |v| text(Some(v))).ok_or(LIFT_KEYS)?;
    Ok((!doors.is_empty() || !lifts.is_empty()).then(|| StatesApart { doors, lifts }.kept()))
}

fn by_id<'t, T>(l: &'t IdMap<T>, f: impl Fn(&'t T) -> Value) -> Option<Value> {
    let mut out = Map::new();
    l.iter().for_each(|(id, v)| drop(out.insert_key(Key::Str(id.to_string()), f(v))));
    (!l.is_empty()).then_some(Value::Obj(out))
}
fn door_is(a: &StatesApart) -> Option<Value> {
    by_id(&a.doors, |x| Value::Str(x.name().to_owned()))
}
fn lift_at(a: &StatesApart) -> Option<Value> {
    by_id(&a.lifts, text_value)
}
/// A state's doors and lifts set one by one, put into the state as a plain value; nothing for one that sets none.
pub fn put_apart(m: &mut Map, s: &crate::companion::DesignState) {
    for (k, v) in [("doorIs", s.apart.and_then(door_is)), ("liftAt", s.apart.and_then(lift_at))] {
        if let Some(v) = v {
            m.insert(k.to_owned(), v);
        }
    }
}

fn read_set(k: &Key, v: &Value) -> Option<(crate::format::parts::PartId, StationSet)> {
    let m = obj(v)?;
    let l = |k: &str| match m.get(k) {
        None => Some(vec![]),
        v => ids(v),
    };
    Some((id_key(k)?, StationSet { add: l("add")?, remove: l("remove")?, extra: rest(m, &["add", "remove"]) }))
}

fn read_end(v: Option<&Value>) -> Option<(ProbeEnd, Extra)> {
    let m = obj(v?)?;
    match (m.get("part"), m.get("at")) {
        (Some(p), _) => Some((ProbeEnd::Part(id(Some(p))?), rest(m, &["part"]))),
        (None, at @ Some(_)) => Some((ProbeEnd::At(nums(at)?), rest(m, &["at"]))),
        _ => None,
    }
}

pub(super) fn read_probe(v: &Value) -> Option<SavedProbe> {
    let m = obj(v)?;
    let ((from, from_extra), (to, to_extra)) = (read_end(m.get("from"))?, read_end(m.get("to"))?);
    let s = obj(m.get("state")?)?;
    let state = DesignState { doors: one_of(s.get("doors"), &DOORS)?, gear: one_of(s.get("gear"), &GEAR)?, can_unlock_doors: flag(s.get("canUnlockDoors"))?, apart: read_apart(s).ok()? };
    let extra = ProbeExtra { keys: rest(m, &["name", "from", "to", "state"]), from: from_extra, to: to_extra, state: rest(s, &["doors", "gear", "canUnlockDoors", "doorIs", "liftAt"]) };
    let any = [&extra.keys, &extra.from, &extra.to, &extra.state].iter().any(|x| x.is_some());
    Some(SavedProbe { name: text(m.get("name"))?, from, to, state, extra: any.then(|| Arc::new(extra)) })
}

// ------------------------------------------------------------------ reading

/// What is read so far of a record by key: the entries that can be used, and the others as read, with a warning each.
fn split<T>(raw: &Map, warnings: &mut Vec<String>, what: &str, mut read: impl FnMut(&Key, &Value) -> Result<T, String>) -> (Vec<T>, Map) {
    let (mut good, mut unused) = (vec![], Map::new());
    for (k, v) in raw.iter() {
        match read(k, v) {
            Ok(x) => good.push(x),
            Err(why) => {
                warnings.push(format!("Left out the {what} \"{k}\": {why}."));
                unused.insert_key(k.clone(), v.clone());
            }
        }
    }
    (good, unused)
}

/// The same for a list, whose entries are named by their number.
fn split_list<T>(raw: &[Value], warnings: &mut Vec<String>, what: &str, mut read: impl FnMut(&Value) -> Result<T, String>) -> (Vec<T>, Vec<Value>) {
    let (mut good, mut unused) = (vec![], vec![]);
    for (i, v) in raw.iter().enumerate() {
        match read(v) {
            Ok(x) => good.push(x),
            Err(why) => {
                warnings.push(format!("Left out {what} {}: {why}.", i + 1));
                unused.push(v.clone());
            }
        }
    }
    (good, unused)
}

/// Refuses an entry whose id an earlier one has.
fn once(ids: &mut HashSet<Text>, id: &Text) -> Result<(), String> {
    if ids.insert(id.clone()) { Ok(()) } else { Err(format!("its id {id} is used by an earlier one")) }
}

fn parsed(text: &str) -> Result<Value, String> {
    if text.chars().all(is_js_whitespace) {
        return Err("The companion file is empty".to_owned());
    }
    parse(text).map_err(|e| {
        // As the original takes it out of JSON.parse's message: the first "position" with a number. A fault without
        // one (an unexpected token, or the end where a value was wanted) is said to end too soon.
        let digits = |(i, w): (usize, &str)| e.message[i + w.len()..].split(|c: char| !c.is_ascii_digit()).next().filter(|n| !n.is_empty());
        match e.message.match_indices("position ").find_map(digits) {
            Some(at) => format!("The companion file isn't valid JSON (position {at})"),
            None => "The companion file isn't valid JSON (it ends too soon)".to_owned(),
        }
    })
}

/// Reads a companion's text: never refuses. Bad JSON, a newer version or a field of the wrong shape gives the empty companion
/// and `readable: false`. An entry this version can't use is kept as read, with a warning.
pub fn read(text: &str, o: &ReadCompanionO) -> ReadCompanionResult {
    // A byte-order mark an editor added.
    read_value(text.strip_prefix('\u{feff}').unwrap_or(text), o).unwrap_or_else(|problem| ReadCompanionResult {
        companion: empty_companion(),
        readable: false,
        faces: None,
        warnings: vec![format!("{problem}: Drydock uses the station sets it works out from the design, and leaves the file as it is.")],
    })
}

fn read_value(text: &str, o: &ReadCompanionO) -> Result<ReadCompanionResult, String> {
    let raw = parsed(text)?;
    if too_deep(&raw, 1) {
        return Err("The companion file is nested too deeply".to_owned());
    }
    let raw = obj(&raw).ok_or("The companion file isn't a JSON object")?;
    match raw.get("drydock") {
        None => return Err("The companion file has no \"drydock\" version number".to_owned()),
        Some(Value::Num(v)) if v.fract() == 0.0 && *v >= 1.0 => {
            if *v > 1.0 {
                return Err(format!("The companion file is version {}, newer than this Drydock reads", to_js_string(*v)));
            }
        }
        _ => return Err("The companion file's \"drydock\" version isn't a whole number from 1".to_owned()),
    }
    let map = |m: &'_ Map, k: &str, name: &str| -> Result<Map, String> {
        match m.get(k) {
            None => Ok(Map::new()),
            Some(v) => obj(v).cloned().ok_or_else(|| format!("The companion file's \"{name}\" isn't an object")),
        }
    };
    let values = |k: &str| match raw.get(k) {
        None => Ok(&[][..]),
        v => list(v).ok_or_else(|| format!("The companion file's \"{k}\" isn't a list")),
    };
    let sets = map(raw, "stationSets", "stationSets")?;
    let (probes, references) = (values("probes")?, values("references")?);
    let (symmetry, linked) = (map(raw, "symmetry", "symmetry")?, map(raw, "links", "links")?);
    let drawn = values("sketches")?;
    let (called, hidden, made) = (map(raw, "names", "names")?, map(raw, "hiddenFaces", "hiddenFaces")?, map(raw, "doors", "doors")?);

    let mut c = Companion::default();
    let mut u = UnusedEntries::default();
    let mut w: Vec<String> = vec![];
    // The rooms record: one of the wrong shape is kept aside by key; a newer version or a bad header, whole.
    if let Some(v) = raw.get("rooms") {
        let r = rooms::read_rooms(v);
        w.extend(r.warnings);
        u.rooms = r.unused;
        c.rooms = r.value.is_none().then_some(r.entry);
        u.rooms_value = r.value;
    }
    let by_id = |k: &Key, or: &str| id_key(k).ok_or_else(|| format!("the key must be a {or} id"));
    let (good, bad) = split(&sets, &mut w, "station set for", |k, v| read_set(k, v).ok_or_else(|| "the key must be a part id, with \"add\" and \"remove\" each a list of part ids".to_owned()));
    c.station_sets = Arc::new(good.into_iter().collect());
    u.station_sets = bad;
    let (good, bad) = split_list(probes, &mut w, "probe", |v| read_probe(v).ok_or_else(|| "it needs a name, two ends (a part or a point) and a state".to_owned()));
    c.probes = Arc::new(good);
    u.probes = bad;
    let mut seen = HashSet::new();
    let (good, bad) = split_list(references, &mut w, "reference picture", |v| read_plane(v).and_then(|p| once(&mut seen, &p.id).map(|()| p)));
    c.references = Arc::new(good);
    u.references = bad;
    let (good, bad) = split(&symmetry, &mut w, "live symmetry for", |k, v| Ok((by_id(k, "part")?, read_symmetry(v)?)));
    c.symmetry = Arc::new(good.into_iter().collect());
    u.symmetry = bad;
    let mut members = HashSet::new();
    let (good, bad) = split(&linked, &mut w, "linked copies", |k, v| {
        let g = links::read_link_group(v).ok_or_else(|| links::link_group_problem(v).unwrap_or_default())?;
        if let Some(p) = g.parts.iter().find(|p| members.contains(&p.id)) {
            return Err(format!("part {} is in an earlier group of linked copies", p.id));
        }
        members.extend(g.parts.iter().map(|p| p.id));
        Ok((k.clone(), g))
    });
    c.links = Arc::new(good.into_iter().collect::<Rec<_>>());
    u.links = some_map(bad);
    let mut seen = HashSet::new();
    let (good, bad) = split_list(drawn, &mut w, "sketch", |v| {
        let s = sketches::read_sketch(v).ok_or_else(|| sketches::sketch_problem(v).unwrap_or_default())?;
        once(&mut seen, &s.id).map(|()| s)
    });
    c.sketches = Arc::new(good);
    u.sketches = (!bad.is_empty()).then_some(bad);
    let (good, bad) = split(&called, &mut w, "part name for", |k, v| {
        let id = by_id(k, "part")?;
        part_names::part_name_problem(v).map_or_else(|| Ok((id, text_of(v).unwrap_or_else(|| "".into()))), Err)
    });
    c.names = Arc::new(good.into_iter().collect());
    u.part_names = some_map(bad);
    let (good, bad) = split(&hidden, &mut w, "hidden faces of", |k, v| Ok((by_id(k, "part")?, hidden_faces::read_hidden(v).ok_or_else(|| hidden_faces::hidden_faces_problem(v).unwrap_or_default())?)));
    c.hidden_faces = Arc::new(good.into_iter().collect());
    u.hidden_faces = some_map(bad);
    let (good, bad) = split(&made, &mut w, "door record for", |k, v| Ok((by_id(k, "door")?, doors::read_door_record(v).ok_or_else(|| doors::door_record_problem(v).unwrap_or_default())?)));
    c.doors = Arc::new(good.into_iter().collect());
    u.doors = some_map(bad);
    if let Some(v) = raw.get("cursor") {
        match cursor::cursor_problem(v) {
            None => c.cursor = nums(Some(v)).filter(|p| *p != [0.0; 3]),
            Some(why) => {
                w.push(format!("Left out the 3D cursor: {why}."));
                u.cursor = Some(v.clone());
            }
        }
    }
    // A section whose header has the wrong shape is kept as read, with a warning: the rest still reads.
    if let Some(v) = raw.get("library") {
        let r = prop_library::read_library(v);
        w.extend(r.problem.iter().map(|why| format!("Left out the prop library: {why}.")));
        w.extend(r.warnings);
        u.library_value = r.problem.is_some().then(|| v.clone());
        (u.library, u.library_keys, c.library) = (some_map(r.unused), some_map(r.extra), r.library);
    }
    // Which images of the placed props are the game's: kept with the props, where these are kept as read.
    let mut kept_images = None;
    if let Some(v) = raw.get("props") {
        let r = placed_props::read_placed_props(v);
        w.extend(r.problem.iter().map(|why| format!("Left out the placed props: {why}.")));
        w.extend(r.warnings);
        u.props_value = r.problem.is_some().then(|| v.clone());
        kept_images = raw.get(game_textures::GAME_KEY).filter(|_| r.problem.is_some()).cloned();
        let unused = UnusedProps { libraries: some_map(r.unused.libraries), placed: some_map(r.unused.placed) };
        u.props = (unused.libraries.is_some() || unused.placed.is_some()).then_some(unused);
        u.props_keys = some_map(r.extra);
        c.props = r.props.filter(|p| !p.libraries.is_empty() || !p.placed.is_empty()).map(|p| match game_textures::read_images(raw.get(game_textures::GAME_KEY)) {
            Some(game) => Arc::new(PlacedProps { game: Some(game), ..(*p).clone() }),
            None => p,
        });
    }
    if let Some(v) = raw.get("surface") {
        let r = surface::read_surface(v, &surface::ReadSurfaceO { unsaved: Some(o.unsaved == Some(true)) });
        w.extend(r.problem.iter().map(|why| format!("Left out the texture list: {why}.")));
        if r.problem.is_some() {
            u.surface_value = Some(v.clone());
        } else {
            // What was kept but can't be used here is said to a reader, and is no fault of the companion's shape.
            w.extend(r.warnings);
            w.extend(r.notices.into_iter().filter(|_| o.check != Some(true)));
            u.surface = (!r.unused.is_empty()).then_some(r.unused);
            u.surface_keys = some_map(r.extra);
            c.surface = r.entry;
        }
    }
    if let Some(v) = raw.get("systems") {
        let r = systems::read_systems(v);
        w.extend(r.problem.iter().map(|why| format!("Left out the Systems entry: {why}; the numbers use quality 125 until one is set.")));
        u.systems_value = r.problem.is_some().then(|| v.clone());
        c.systems = r.entry.map(Arc::new);
    }
    if let Some(v) = raw.get("newPartType") {
        c.new_part_type = new_part_type::read_new_part_type(v).ty;
        u.new_part_type_value = c.new_part_type.is_none().then(|| v.clone());
    }
    if let Some(v) = raw.get("groups") {
        if obj(v).is_some() {
            let (all, bad, said) = groups::read_groups(v);
            w.extend(said);
            (c.groups, u.groups) = (all, some_map(bad));
        } else {
            w.push("Left out the groups: they aren't an object.".to_owned());
            u.groups_value = Some(v.clone());
        }
    }
    if let Some(v) = raw.get("folding") {
        let r = folding::read(v);
        w.extend(r.warnings);
        (c.folding, u.folding, u.folding_keys, u.folding_value) = (r.folding, r.unused, r.keys, r.value);
    }
    if let Some(v) = raw.get("drawings") {
        let r = drawings::read(v);
        w.extend(r.warnings);
        (c.drawings, u.drawings, u.drawings_keys, u.drawings_value) = (r.drawings, r.unused, r.keys, r.value);
    }
    if let Some(v) = raw.get("guide") {
        let r = guide::read(v);
        w.extend(r.warnings);
        (c.guide, u.guide, u.guide_value) = (r.marks, r.unused, r.value);
    }
    if let Some(v) = raw.get("ignored") {
        let r = ignored::read(v);
        w.extend(r.warnings);
        (c.ignored, u.ignored, u.ignored_value) = (r.marks, r.unused, r.value);
    }
    if let Some(v) = raw.get("frames") {
        if let Some(m) = obj(v) {
            let (good, bad) = split(m, &mut w, "local frame for", |k, v| {
                let id = by_id(k, "part")?;
                let mat = links::placement(Some(v)).ok_or_else(|| "a frame must be 16 finite numbers".to_owned())?;
                Ok((id, mat))
            });
            c.frames = Arc::new(good.into_iter().collect());
            u.frames = bad;
        } else {
            w.push("Left out the local frames: they aren't an object.".to_owned());
        }
    }
    let mut firing = None;
    if let Some(v) = raw.get("firingPoints") {
        if let Some(m) = obj(v) {
            let (good, bad) = split(m, &mut w, "firing point of", |k, v| {
                let part = if *v == Value::Null { None } else { Some(id(Some(v)).ok_or_else(|| "it must be a part id, or null where that part is gone".to_owned())?) };
                Ok((by_id(k, "station")?, part))
            });
            c.firing_points = Arc::new(good.into_iter().collect());
            u.firing_points = some_map(bad);
        } else {
            w.push("Left out the firing points: they aren't an object.".to_owned());
            firing = Some(v.clone());
        }
    }
    if let Some(v) = raw.get("systemMarkers") {
        if let Some(m) = obj(v) {
            let (good, bad) = split(m, &mut w, "system marker", |k, v| {
                let key = k.as_str().filter(|s| !s.is_empty()).ok_or_else(|| "the key must be a non-empty string".to_owned())?;
                let pt = nums::<3>(Some(v)).ok_or_else(|| "it must be three finite numbers [x, y, z] in feet".to_owned())?;
                Ok((Text::from(key), pt))
            });
            let rec: Rec<Vec3> = good.into_iter().collect();
            c.system_markers = (!rec.is_empty()).then(|| Arc::new(rec));
            u.system_markers = some_map(bad);
        } else {
            w.push("Left out the system markers: they aren't an object.".to_owned());
            u.system_markers_value = Some(v.clone());
        }
    }
    if let Some(v) = raw.get("modPacks") {
        if let Some(l) = list(Some(v)) {
            let (good, bad) = split_list(l, &mut w, "mod pack ref", read_mod_pack_ref);
            c.mod_packs = (!good.is_empty()).then(|| Arc::new(good));
            u.mod_packs = (!bad.is_empty()).then_some(bad);
        } else {
            w.push("Left out the mod packs: they aren't a list.".to_owned());
            u.mod_packs_value = Some(v.clone());
        }
    }
    let joined = raw.get(faces::FACES_KEY).map(faces::read).unwrap_or_default();
    w.extend(joined.warnings);
    let known: Vec<&str> = ["drydock", "cursor", faces::FACES_KEY, game_textures::GAME_KEY].into_iter().chain(CompanionKey::ALL.iter().map(|k| k.name())).collect();
    c.other = rest(raw, &known).unwrap_or_default();
    if let Some(left) = joined.left {
        // As a key of the text this version doesn't know: `write_beside` puts the design's own faces over it.
        Arc::make_mut(&mut c.other).insert(faces::FACES_KEY.to_owned(), left);
    }
    if let Some(v) = kept_images {
        Arc::make_mut(&mut c.other).insert(game_textures::GAME_KEY.to_owned(), v);
    }
    if let Some(v) = firing {
        Arc::make_mut(&mut c.other).insert(CompanionKey::FiringPoints.name().to_owned(), v);
    }
    c.unused = any_unused(&u).then(|| Arc::new(u));
    Ok(ReadCompanionResult { companion: Arc::new(c), readable: true, warnings: w, faces: joined.record })
}

fn read_mod_pack_ref(v: &Value) -> Result<ModPackRef, String> {
    const ALLOWED: [&str; 4] = ["id", "version", "sha256", "url"];
    let m = obj(v).ok_or("a mod pack ref is an object: { id, version, sha256, url? }")?;
    if super::given::has_other_keys(m, &ALLOWED) {
        return Err("only id, version, sha256, and url are allowed in companion modPacks".to_owned());
    }
    let id = text(m.get("id")).filter(|t| *t != "").ok_or("its id must be non-empty text")?;
    let version = text(m.get("version")).filter(|t| *t != "").ok_or("its version must be non-empty text")?;
    let sha = text(m.get("sha256")).ok_or("its sha256 must be 64 lowercase hex digits")?;
    let sha_ok = sha.as_str().is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    if !sha_ok {
        return Err("its sha256 must be 64 lowercase hex digits".to_owned());
    }
    let url = match m.get("url") {
        None | Some(Value::Null) => None,
        Some(v) => Some(text(Some(v)).filter(|t| *t != "").ok_or("its url must be non-empty text or null")?),
    };
    Ok(ModPackRef { id, version, sha256: sha, url })
}

fn write_mod_pack_ref(p: &ModPackRef) -> Value {
    Out::new()
        .put("id", text_value(&p.id))
        .put("version", text_value(&p.version))
        .put("sha256", text_value(&p.sha256))
        .maybe("url", p.url.as_ref().map(text_value))
        .done()
}

fn text_of(v: &Value) -> Option<Text> {
    text(Some(v))
}

fn any_unused(u: &UnusedEntries) -> bool {
    let maps = [&u.station_sets, &u.symmetry, &u.frames].iter().any(|m| !m.is_empty());
    let extras = [&u.links, &u.part_names, &u.hidden_faces, &u.doors, &u.library, &u.library_keys, &u.props_keys, &u.surface_keys, &u.groups, &u.folding, &u.folding_keys, &u.drawings, &u.drawings_keys, &u.guide, &u.firing_points, &u.system_markers].iter().any(|m| m.is_some());
    let values = [&u.cursor, &u.library_value, &u.props_value, &u.surface_value, &u.systems_value, &u.new_part_type_value, &u.rooms_value, &u.groups_value, &u.folding_value, &u.drawings_value, &u.guide_value, &u.ignored_value, &u.system_markers_value, &u.mod_packs_value].iter().any(|v| v.is_some());
    maps || extras || values || !u.probes.is_empty() || !u.references.is_empty() || u.sketches.is_some() || u.props.is_some() || u.surface.is_some() || u.rooms.is_some() || u.ignored.is_some() || u.mod_packs.is_some()
}

// ------------------------------------------------------------------ writing

pub(super) fn write_plane(r: &ReferencePlane) -> Value {
    Out::over(&r.extra)
        .put("id", text_value(&r.id))
        .put("file", text_value(&r.file))
        .put("view", r.view.map_or(Value::Null, |v| word(v, &VIEWS)))
        .put("origin", num_list(&r.origin))
        .put("u", num_list(&r.u))
        .put("v", num_list(&r.v))
        .put("widthFt", Value::Num(r.width_ft))
        .put("heightFt", Value::Num(r.height_ft))
        .put("opacity", Value::Num(r.opacity))
        .put("locked", Value::Bool(r.locked))
        .put("shown", Value::Bool(r.shown))
        .done()
}

pub(super) fn write_probe(p: &SavedProbe) -> Value {
    let x = p.extra.as_deref().cloned().unwrap_or_default();
    let end = |e: &ProbeEnd, extra: &Extra| match e {
        ProbeEnd::Part(id) => Out::over(extra).put("part", Value::Num(f64::from(id.0))).done(),
        ProbeEnd::At(q) => Out::over(extra).put("at", num_list(q)).done(),
    };
    let state = Out::over(&x.state)
        .put("doors", word(p.state.doors, &DOORS))
        .put("gear", word(p.state.gear, &GEAR))
        .put("canUnlockDoors", Value::Bool(p.state.can_unlock_doors))
        .maybe("doorIs", p.state.apart.and_then(door_is))
        .maybe("liftAt", p.state.apart.and_then(lift_at))
        .done();
    Out::over(&x.keys).put("name", text_value(&p.name)).put("from", end(&p.from, &x.from)).put("to", end(&p.to, &x.to)).put("state", state).done()
}

/// A list's entries and the ones that couldn't be used after them.
fn all<T>(l: &[T], f: impl Fn(&T) -> Value, unused: &[Value]) -> Vec<Value> {
    l.iter().map(f).chain(unused.iter().cloned()).collect()
}

/// The companion as file text: keys sorted, two-space indent, a newline at the end. The same data gives the same text. Entries
/// and keys the reader couldn't use are written back as they were read. JSON nested deeper than 64 levels is written as null.
/// A companion read with `readable: false` is the empty one, not the file's content: never write it over the file. A recovery
/// copy leaves out a texture list, placed props or a prop library kept as read because they couldn't be used, and says so.
pub fn write(c: &Companion, o: Option<&mut WriteCompanionOptions>) -> String {
    write_beside(c, None, o)
}

/// The same with the joined faces of the design it is written beside, which stand in its columns and not in the companion.
pub fn write_beside(c: &Companion, joined: Option<&faces::FaceRecord>, o: Option<&mut WriteCompanionOptions>) -> String {
    let mut plain = WriteCompanionOptions { unsaved: false, recovery: false, layers: None, warnings: None, left_out: None };
    let o = o.unwrap_or(&mut plain);
    let nothing = UnusedEntries::default();
    let u = c.unused.as_deref().unwrap_or(&nothing);
    // None when a recovery copy leaves it out.
    let mut as_read = |v: &Value, what: RecoveryLeftOut, called: &str| {
        if !o.recovery {
            return Some(v.clone());
        }
        if let Some(w) = &mut o.warnings {
            w.push(format!("{called} in this design's companion file couldn't be read, so this recovery copy leaves it out; the file on disk still holds it."));
        }
        if let Some(l) = &mut o.left_out {
            l.push(what);
        }
        None
    };
    let some = |m: Map| (!m.is_empty()).then_some(Value::Obj(m));
    let some_list = |l: Vec<Value>| (!l.is_empty()).then_some(Value::List(l));
    let sets = id_record(Some(&u.station_sets), &c.station_sets, |s| Out::over(&s.extra).put("add", id_list(&s.add)).put("remove", id_list(&s.remove)).done());
    let symmetry = |s: &LiveSymmetry| Out::new().put("axis", word(s.axis, &AXES)).put("at", Value::Num(s.at)).put("keep", word(s.keep_positive, &KEEPS)).done();
    let hidden = |f: &Vec<Vec<Vec3>>| Value::List(f.iter().map(|f| Value::List(f.iter().map(|p| num_list(p)).collect())).collect());
    // Left out when empty, so a file with none is written as before they were kept.
    let mut out = Out((*c.other).clone())
        .put("drydock", Value::Num(1.0))
        .put("stationSets", Value::Obj(sets))
        .put("probes", Value::List(all(&c.probes, write_probe, &u.probes)))
        .maybe("references", some_list(all(&c.references, write_plane, &u.references)))
        .maybe("symmetry", some(id_record(Some(&u.symmetry), &c.symmetry, symmetry)))
        .maybe("links", some(links::written(&c.links, u.links.as_deref())))
        .maybe("sketches", some_list(all(&c.sketches, sketches::write_sketch, u.sketches.as_deref().unwrap_or(&[]))))
        .maybe("names", some(id_record(u.part_names.as_deref(), &c.names, text_value)))
        .maybe("hiddenFaces", some(id_record(u.hidden_faces.as_deref(), &c.hidden_faces, hidden)))
        .maybe("doors", some(id_record(u.doors.as_deref(), &c.doors, doors::write_door_record)));
    out = match (&c.library, &u.library_value) {
        (Some(l), _) => out.put("library", prop_library::write_library(l, &u.library_keys, u.library.as_deref())),
        (None, Some(v)) => out.maybe("library", as_read(v, RecoveryLeftOut::Library, "The prop library")),
        _ => out,
    };
    // A props entry kept as read is written back as it was: no props are placed over it.
    out = match &u.props_value {
        Some(v) => out.maybe("props", as_read(v, RecoveryLeftOut::Props, "The placed props")),
        None => out.maybe("props", placed_props::write_placed_props(c.props.as_deref(), u.props.as_ref(), &u.props_keys)),
    };
    let left_layers = std::cell::RefCell::new(None);
    let unused_surface = u.surface.as_deref();
    out = match (&c.surface, &u.surface_value) {
        (Some(s), _) => {
            let layers = o.layers.clone().filter(|_| o.recovery);
            let layers_left: Option<Box<dyn Fn(&[Text])>> = if layers.is_some() { Some(Box::new(|files: &[Text]| *left_layers.borrow_mut() = Some(files.iter().map(Text::to_string).collect::<Vec<_>>().join(", ")))) } else { None };
            let how = surface::WriteSurfaceO { unsaved: Some(o.unsaved), layers, layers_left };
            out.put("surface", Value::Obj(surface::write_surface(s, unused_surface, u.surface_keys.as_deref(), Some(&how))))
        }
        (None, Some(v)) => out.maybe("surface", as_read(v, RecoveryLeftOut::Textures, "The texture list")),
        _ if unused_surface.is_some() || u.surface_keys.is_some() => {
            let bare = Arc::new(SurfaceEntry { pins: Arc::new(vec![0, 1]), ..SurfaceEntry::default() });
            out.put("surface", Value::Obj(surface::write_surface(&bare, unused_surface, u.surface_keys.as_deref(), None)))
        }
        _ => out,
    };
    if let Some(files) = left_layers.into_inner() {
        if let Some(w) = &mut o.warnings {
            w.push(format!("The unsaved paint of {files} is past what a recovery copy holds, so this one leaves it out."));
        }
        if let Some(l) = &mut o.left_out {
            l.push(RecoveryLeftOut::Layers);
        }
    }
    let rooms = match (&c.rooms, &u.rooms_value, &u.rooms) {
        // A rooms entry kept as read is written back as it was: nothing is written over it (interior/work.rs refuses the edits).
        (_, Some(v), _) => Some(v.clone()),
        (Some(r), None, aside) => Some(Value::Obj(rooms::write_rooms_with(r, aside.as_ref()))),
        (None, None, aside @ Some(_)) => Some(Value::Obj(rooms::write_rooms_with(&Arc::new(RoomsEntry { next: 1.0, ..RoomsEntry::default() }), aside.as_ref()))),
        _ => None,
    };
    let out = out
        .maybe("systems", c.systems.as_ref().map(|s| Value::Obj(systems::write_systems(s))).or_else(|| u.systems_value.clone()))
        .maybe("newPartType", c.new_part_type.map(|t| word(t, &NEW_PART_TYPES)).or_else(|| u.new_part_type_value.clone()))
        .maybe("rooms", rooms)
        .maybe("groups", some(record(u.groups.as_deref(), c.groups.as_deref().unwrap_or(&Rec::new()), groups::write_group)).or_else(|| u.groups_value.clone()))
        .maybe("folding", folding::written(c.folding.as_deref(), &u.folding, &u.folding_keys, u.folding_value.as_ref()))
        .maybe("drawings", drawings::written(c.drawings.as_deref(), &u.drawings, &u.drawings_keys, u.drawings_value.as_ref()))
        .maybe("guide", some(record(u.guide.as_deref(), c.guide.as_deref().unwrap_or(&Rec::new()), guide::write_mark)).or_else(|| u.guide_value.clone()))
        .maybe("ignored", some_list(all(c.ignored.as_ref().map_or(&[][..], |l| l), ignored::write_mark, u.ignored.as_deref().unwrap_or(&[]))).or_else(|| u.ignored_value.clone()))
        .maybe("frames", some(id_record(Some(&u.frames), &c.frames, |m| num_list(m))))
        .maybe("firingPoints", some(id_record(u.firing_points.as_deref(), &c.firing_points, |p| p.map_or(Value::Null, |p| Value::Num(f64::from(p.0))))))
        .maybe("systemMarkers", some(record(u.system_markers.as_deref(), c.system_markers.as_deref().unwrap_or(&Rec::new()), |pt| num_list(pt))).or_else(|| u.system_markers_value.clone()))
        .maybe("modPacks", some_list(all(c.mod_packs.as_ref().map_or(&[][..], |l| l), write_mod_pack_ref, u.mod_packs.as_deref().unwrap_or(&[]))).or_else(|| u.mod_packs_value.clone()))
        .maybe(game_textures::GAME_KEY, game_textures::written(c))
        .maybe(faces::FACES_KEY, faces::written(joined, c.other.get(faces::FACES_KEY)))
        .maybe("cursor", c.cursor.filter(|p| *p != [0.0; 3]).map(|p| num_list(&p)).or_else(|| u.cursor.clone()));
    let mut s = String::new();
    json(&out.done(), "", Some(1), &mut s);
    s.push('\n');
    s
}

/// JSON as JSON.stringify(v, null, 2) writes it, but an array of numbers on one line ("[1, 2.5, -3]"): written outlines, frames
/// and points stay short, and a diff still shows which entry changed. With a `depth` each object's keys are sorted as
/// JavaScript sorts them, whole numbers first, and what is nested past MAX_DEPTH is null.
pub(super) fn json(v: &Value, pad: &str, depth: Option<usize>, out: &mut String) {
    let below = depth.map(|d| d + 1);
    let cut = depth.is_some_and(|d| d > MAX_DEPTH);
    match v {
        Value::List(_) | Value::Obj(_) if cut => out.push_str("null"),
        Value::List(l) if l.is_empty() => out.push_str("[]"),
        Value::List(l) if l.iter().all(|x| matches!(x, Value::Num(_))) => {
            out.push('[');
            for (i, x) in l.iter().enumerate() {
                out.push_str(if i > 0 { ", " } else { "" });
                out.push_str(&stringify(x, None));
            }
            out.push(']');
        }
        Value::List(l) => {
            let inner = format!("{pad}  ");
            for (i, x) in l.iter().enumerate() {
                out.push_str(if i > 0 { ",\n" } else { "[\n" });
                out.push_str(&inner);
                json(if *x == Value::Undef { &Value::Null } else { x }, &inner, below, out);
            }
            out.push_str(&format!("\n{pad}]"));
        }
        Value::Obj(m) => {
            let mut entries: Vec<(&Key, &Value)> = m.iter().filter(|(_, x)| **x != Value::Undef).collect();
            if depth.is_some() {
                // The whole numbers come first, ascending, as they are.
                let is_number = |k: &Key| k.as_str().and_then(crate::js::json::array_index).is_some();
                let from = entries.iter().take_while(|(k, _)| is_number(k)).count();
                entries[from..].sort_by(|a, b| cmp_utf16_units(&a.0.to_units(), &b.0.to_units()));
            }
            if entries.is_empty() {
                return out.push_str("{}");
            }
            let inner = format!("{pad}  ");
            for (i, (k, x)) in entries.into_iter().enumerate() {
                out.push_str(if i > 0 { ",\n" } else { "{\n" });
                out.push_str(&inner);
                out.push_str(&stringify(&string_value(&k.to_units()), None));
                out.push_str(": ");
                json(x, &inner, below, out);
            }
            out.push_str(&format!("\n{pad}}}"));
        }
        Value::Big(_) if depth.is_some() => out.push_str("null"),
        // A tile of paint is an object by place, as Object.entries has it: only a companion given whole has any.
        Value::Bytes(b) if !b.is_empty() => {
            for (i, x) in b.iter().enumerate() {
                out.push_str(&format!("{}{pad}  \"{i}\": {x}", if i > 0 { ",\n" } else { "{\n" }));
            }
            out.push_str(&format!("\n{pad}}}"));
        }
        v => out.push_str(&stringify(v, None)),
    }
}

/// `write` as an ordinary save has it.
pub fn write_companion(c: &Companion) -> Result<String, SohError> {
    Ok(write(c, None))
}

/// The companion a text holds, or the empty one when it can't be read.
pub fn read_companion(text: &str) -> Result<Arc<Companion>, SohError> {
    Ok(read(text, &ReadCompanionO::default()).companion)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_markers_and_mod_packs_roundtrip_without_blobs() {
        let sha = "a".repeat(64);
        let mut markers = Rec::new();
        markers.insert(Text::from("fuel"), [10.0, 20.5, 3.0]);
        let c = Companion {
            system_markers: Some(Arc::new(markers)),
            mod_packs: Some(Arc::new(vec![ModPackRef {
                id: Text::from("announcer"),
                version: Text::from("1.0.0"),
                sha256: Text::from(sha.clone()),
                url: Some(Text::from("https://example.org/announcer.zip")),
            }])),
            ..Companion::default()
        };
        let written = write(&c, None);
        assert!(written.contains("\"drydock\": 1"));
        assert!(written.contains("\"systemMarkers\""));
        assert!(written.contains("\"modPacks\""));

        let parsed = read(&written, &ReadCompanionO::default());
        assert!(parsed.readable && parsed.warnings.is_empty(), "{:?}", parsed.warnings);
        assert_eq!(parsed.companion.system_markers, c.system_markers);
        assert_eq!(parsed.companion.mod_packs, c.mod_packs);

        // Rejects embedded pack bytes or invalid sha256 in modPacks.
        let bad = format!(r#"{{"drydock": 1, "modPacks": [{{"id": "x", "version": "1.0.0", "sha256": "{sha}", "bytes": "AAAA"}}]}}"#);
        let res = read(&bad, &ReadCompanionO::default());
        assert!(res.readable);
        assert!(res.companion.mod_packs.is_none());
        assert!(!res.warnings.is_empty());
    }
}
