// SPDX-License-Identifier: MIT
//! A companion and every record in it as the TypeScript core holds them in memory, both ways: what the bindings of the
//! companion's units and of every edit that changes one take and give (see harness.rs), and the main module's ops. It is not the file's form: a room's
//! frame is always there, tiles are bytes, and what a file held that couldn't be read is under `unused`.
//!
//! `Js` is a type's plain value: `js` makes it, `of` reads it. `record!` gives one for a struct, a line a field, in the order
//! the TypeScript core makes them: `=` a field, `?` one left out when it is None, `~` a flag there only when it is true, and
//! a pair of names for a bool the TypeScript core has as one of two.

use super::plain_in::{int, Res};
use crate::companion::game_textures::GameImages;
use crate::companion::text::{put_apart, read_apart};
use crate::companion::rec::{IdMap, Rec, Text};
use crate::companion::shape_mask::{read_shape_mask, write_shape_mask};
use crate::companion::surface_sheets::{self as sheets, read_lines, read_mark, read_screen_style, read_trim_recipe, write_lines, write_mark, write_recipe, write_screen_style, write_trim_recipe, LineNetwork, MarkEntry, OwnScreenStyle, Recipe, TrimRecipe};
use crate::companion::surface_trim::{read_trim_bands, write_trim_bands, TrimBands};
use crate::companion::types::*;
use crate::format::parts::{PartId, StateId};
use crate::js::json::{Key, Map};
use crate::rev::Rev;
use crate::wire::{SohError, Value};
use std::sync::{Arc, OnceLock};

pub trait Js: Sized {
    fn js(&self) -> Value;
    fn of(v: &Value) -> Res<Self>;
}

pub fn bad(what: &str) -> SohError {
    SohError::arg(format!("not {what}"))
}
pub fn obj(v: &Value) -> Res<&Map> {
    if let Value::Obj(m) = v { Ok(m) } else { Err(bad("an object")) }
}
pub fn items(v: &Value) -> Res<&[Value]> {
    if let Value::List(l) = v { Ok(l) } else { Err(bad("a list")) }
}
/// A property, undefined when it isn't there.
pub fn get<'a>(m: &'a Map, k: &str) -> &'a Value {
    m.get(k).unwrap_or(&Value::Undef)
}
pub fn s(x: &str) -> Value {
    Value::Str(x.to_owned())
}
pub fn is(v: &Value, name: &str) -> bool {
    matches!(v, Value::Str(x) if x == name)
}
pub fn absent(v: &Value) -> bool {
    *v == Value::Undef
}
/// The argument at `i`; undefined past the last.
pub fn arg<T: Js>(a: &[Value], i: usize) -> Res<T> {
    T::of(a.get(i).unwrap_or(&Value::Undef))
}
/// The same for one that may be left out (or null).
pub fn arg_opt<T: Js>(a: &[Value], i: usize) -> Res<Option<T>> {
    match a.get(i) {
        None | Some(Value::Undef | Value::Null) => Ok(None),
        Some(v) => T::of(v).map(Some),
    }
}

// ------------------------------------------------------------------ plain types

impl Js for Value {
    fn js(&self) -> Value {
        self.clone()
    }
    fn of(v: &Value) -> Res<Value> {
        Ok(v.clone())
    }
}
impl Js for f64 {
    fn js(&self) -> Value {
        Value::Num(*self)
    }
    fn of(v: &Value) -> Res<f64> {
        if let Value::Num(x) = v { Ok(*x) } else { Err(bad("a number")) }
    }
}
impl Js for bool {
    fn js(&self) -> Value {
        Value::Bool(*self)
    }
    fn of(v: &Value) -> Res<bool> {
        if let Value::Bool(x) = v { Ok(*x) } else { Err(bad("true or false")) }
    }
}
macro_rules! whole {
    ($($t:ty),*) => {$(
        impl Js for $t {
            fn js(&self) -> Value {
                Value::Num(f64::from(*self))
            }
            fn of(v: &Value) -> Res<$t> {
                int(v)
            }
        }
    )*};
}
whole!(u8, u16, u32);
impl Js for usize {
    fn js(&self) -> Value {
        Value::Num(*self as f64)
    }
    fn of(v: &Value) -> Res<usize> {
        u32::of(v).map(|x| x as usize)
    }
}
impl Js for PartId {
    fn js(&self) -> Value {
        self.0.js()
    }
    fn of(v: &Value) -> Res<PartId> {
        u16::of(v).map(PartId)
    }
}
impl Js for StateId {
    fn js(&self) -> Value {
        self.0.js()
    }
    fn of(v: &Value) -> Res<StateId> {
        u8::of(v).map(StateId)
    }
}
impl Js for Text {
    fn js(&self) -> Value {
        match self {
            Key::Str(x) => s(x),
            Key::Wtf16(u) => Value::Wtf16(u.clone()),
        }
    }
    fn of(v: &Value) -> Res<Text> {
        match v {
            Value::Str(x) => Ok(Key::Str(x.clone())),
            Value::Wtf16(u) => Ok(Key::Wtf16(u.clone())),
            _ => Err(bad("a text")),
        }
    }
}
impl Js for String {
    fn js(&self) -> Value {
        s(self)
    }
    fn of(v: &Value) -> Res<String> {
        if let Value::Str(x) = v { Ok(x.clone()) } else { Err(bad("a text")) }
    }
}
impl Js for Arc<str> {
    fn js(&self) -> Value {
        s(self)
    }
    fn of(v: &Value) -> Res<Arc<str>> {
        String::of(v).map(Arc::from)
    }
}
impl Js for Map {
    fn js(&self) -> Value {
        Value::Obj(self.clone())
    }
    fn of(v: &Value) -> Res<Map> {
        obj(v).cloned()
    }
}
impl<T: Js> Js for Arc<T> {
    fn js(&self) -> Value {
        (**self).js()
    }
    fn of(v: &Value) -> Res<Arc<T>> {
        T::of(v).map(Arc::new)
    }
}
impl<T: Js> Js for Box<T> {
    fn js(&self) -> Value {
        (**self).js()
    }
    fn of(v: &Value) -> Res<Box<T>> {
        T::of(v).map(Box::new)
    }
}
/// A value or null.
impl<T: Js> Js for Option<T> {
    fn js(&self) -> Value {
        self.as_ref().map_or(Value::Null, T::js)
    }
    fn of(v: &Value) -> Res<Option<T>> {
        if matches!(v, Value::Null) { Ok(None) } else { T::of(v).map(Some) }
    }
}
impl<T: Js> Js for Vec<T> {
    fn js(&self) -> Value {
        Value::List(self.iter().map(T::js).collect())
    }
    fn of(v: &Value) -> Res<Vec<T>> {
        items(v)?.iter().map(T::of).collect()
    }
}
impl<T: Js, const N: usize> Js for [T; N] {
    fn js(&self) -> Value {
        Value::List(self.iter().map(T::js).collect())
    }
    fn of(v: &Value) -> Res<[T; N]> {
        Vec::<T>::of(v)?.try_into().map_err(|_| bad("a list of that length"))
    }
}
impl<T: Js> Js for Rec<T> {
    fn js(&self) -> Value {
        let mut m = Map::new();
        for (k, v) in self.iter() {
            m.insert_key(k.clone(), v.js());
        }
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<Rec<T>> {
        obj(v)?.iter().map(|(k, x)| Ok((k.clone(), T::of(x)?))).collect()
    }
}
impl<T: Js> Js for IdMap<T> {
    fn js(&self) -> Value {
        let mut m = Map::new();
        for (k, v) in self {
            m.insert(k.to_string(), v.js());
        }
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<IdMap<T>> {
        obj(v)?.iter().map(|(k, x)| Ok((k.as_str().and_then(|k| k.parse().ok()).map(PartId).ok_or_else(|| bad("a part id for a key"))?, T::of(x)?))).collect()
    }
}
/// Slots by slot.
impl Js for std::collections::BTreeMap<u8, u8> {
    fn js(&self) -> Value {
        let mut m = Map::new();
        for (k, v) in self {
            m.insert(k.to_string(), v.js());
        }
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<Self> {
        obj(v)?.iter().map(|(k, x)| Ok((k.as_str().and_then(|k| k.parse().ok()).ok_or_else(|| bad("a slot for a key"))?, u8::of(x)?))).collect()
    }
}
/// A result with its parts by name is made by hand where it is bound; a pair is `[a, b]`.
impl<A: Js, B: Js> Js for (A, B) {
    fn js(&self) -> Value {
        Value::List(vec![self.0.js(), self.1.js()])
    }
    fn of(v: &Value) -> Res<(A, B)> {
        if let [a, b] = items(v)? { Ok((A::of(a)?, B::of(b)?)) } else { Err(bad("a pair")) }
    }
}

// ------------------------------------------------------------------ structs and sets of names

/// The macros below are for the units' files too, so what they name is by its whole path.
/// How a field is kept: `=` always, `?` left out when None, `~` there when true, `-` never told (a memo), `("yes", "no")` one of two names.
macro_rules! put {
    ($m:ident, -, $v:expr, $name:literal) => {};
    ($m:ident, =, $v:expr, $name:literal) => {
        $m.insert($name.to_owned(), $v.js());
    };
    ($m:ident, ?, $v:expr, $name:literal) => {
        if let Some(x) = &$v {
            $m.insert($name.to_owned(), x.js());
        }
    };
    ($m:ident, ~, $v:expr, $name:literal) => {
        if $v {
            $m.insert($name.to_owned(), $crate::wire::Value::Bool(true));
        }
    };
    ($m:ident, ($yes:literal, $no:literal), $v:expr, $name:literal) => {
        $m.insert($name.to_owned(), $crate::api::plain_companion::s(if $v { $yes } else { $no }));
    };
}
macro_rules! take {
    ($m:ident, -, $name:literal) => {
        Default::default()
    };
    ($m:ident, =, $name:literal) => {
        $crate::api::plain_companion::Js::of($crate::api::plain_companion::get($m, $name))?
    };
    ($m:ident, ?, $name:literal) => {{
        let v = $crate::api::plain_companion::get($m, $name);
        if $crate::api::plain_companion::absent(v) { None } else { Some($crate::api::plain_companion::Js::of(v)?) }
    }};
    ($m:ident, ~, $name:literal) => {
        !$crate::api::plain_companion::absent($crate::api::plain_companion::get($m, $name))
    };
    ($m:ident, ($yes:literal, $no:literal), $name:literal) => {
        $crate::api::plain_companion::is($crate::api::plain_companion::get($m, $name), $yes)
    };
}
macro_rules! record {
    ($t:ty { $($f:ident $how:tt $name:literal),* $(,)? }) => {
        impl $crate::api::plain_companion::Js for $t {
            fn js(&self) -> $crate::wire::Value {
                let mut m = $crate::js::json::Map::new();
                $($crate::api::plain_companion::put!(m, $how, self.$f, $name);)*
                $crate::wire::Value::Obj(m)
            }
            fn of(v: &$crate::wire::Value) -> Result<Self, $crate::wire::SohError> {
                let m = $crate::api::plain_companion::obj(v)?;
                Ok(Self { $($f: $crate::api::plain_companion::take!(m, $how, $name)),* })
            }
        }
    };
}
macro_rules! names {
    ($t:ty { $($v:ident $name:literal),* $(,)? }) => {
        impl $crate::api::plain_companion::Js for $t {
            fn js(&self) -> $crate::wire::Value {
                $crate::api::plain_companion::s(match self { $(<$t>::$v => $name),* })
            }
            fn of(v: &$crate::wire::Value) -> Result<Self, $crate::wire::SohError> {
                match v {
                    $($crate::wire::Value::Str(x) if x == $name => Ok(<$t>::$v),)*
                    _ => Err($crate::api::plain_companion::bad("one of its names")),
                }
            }
        }
    };
}
#[allow(unused_imports)]
pub(crate) use {names, put, record, take};

/// An object of a tag and a struct's fields: `kind` first.
fn tagged(tag: &str, fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let mut m = Map::new();
    m.insert("kind".to_owned(), s(tag));
    for (k, v) in fields {
        m.insert(k.to_owned(), v);
    }
    Value::Obj(m)
}
fn tag(m: &Map) -> Res<&str> {
    if let Value::Str(k) = get(m, "kind") { Ok(k) } else { Err(bad("an object with a kind")) }
}
fn field<T: Js>(m: &Map, k: &str) -> Res<T> {
    T::of(get(m, k))
}

// ------------------------------------------------------------------ the first sections

record!(StationSet { add = "add", remove = "remove", extra ? "extra" });
record!(SavedProbe { name = "name", from = "from", to = "to", state = "state", extra ? "extra" });
record!(ProbeExtra { keys ? "keys", from ? "from", to ? "to", state ? "state" });
impl Js for DesignState {
    fn js(&self) -> Value {
        let mut m = Map::new();
        put!(m, =, self.doors, "doors");
        put!(m, =, self.gear, "gear");
        put!(m, =, self.can_unlock_doors, "canUnlockDoors");
        put_apart(&mut m, self);
        Value::Obj(m)
    }
    fn of(v: &Value) -> Result<Self, SohError> {
        let m = obj(v)?;
        Ok(DesignState { doors: take!(m, =, "doors"), gear: take!(m, =, "gear"), can_unlock_doors: take!(m, =, "canUnlockDoors"), apart: read_apart(m).map_err(bad)? })
    }
}
names!(DoorsAre { Closed "closed", Open "open", Stored "stored" });
names!(GearIs { Retracted "retracted", Extended "extended", Stored "stored" });
names!(FitView { Front "front", Back "back", Left "left", Right "right", Top "top", Bottom "bottom" });
record!(ReferencePlane {
    id = "id", file = "file", view = "view", origin = "origin", u = "u", v = "v", width_ft = "widthFt", height_ft = "heightFt", opacity = "opacity", locked = "locked", shown = "shown", extra ? "extra",
});
names!(Axis { X "x", Y "y", Z "z" });
record!(LiveSymmetry { axis = "axis", at = "at", keep_positive ("positive", "negative") "keep" });
record!(LinkMember { id = "id", matrix = "matrix" });
record!(LinkGroup { parts = "parts" });

impl Js for ProbeEnd {
    fn js(&self) -> Value {
        let mut m = Map::new();
        match self {
            ProbeEnd::Part(id) => m.insert("part".to_owned(), id.js()),
            ProbeEnd::At(p) => m.insert("at".to_owned(), p.js()),
        };
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<ProbeEnd> {
        let m = obj(v)?;
        if absent(get(m, "part")) { field(m, "at").map(ProbeEnd::At) } else { field(m, "part").map(ProbeEnd::Part) }
    }
}

impl Js for Sketch {
    fn js(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".to_owned(), self.id.js());
        let on = self.on.as_ref().map_or_else(
            || s("world"),
            |r| {
                let mut on = Map::new();
                on.insert("reference".to_owned(), r.js());
                Value::Obj(on)
            },
        );
        m.insert("on".to_owned(), on);
        let strokes = match &self.strokes {
            Strokes::Flat(l) => l.js(),
            Strokes::World(l) => l.js(),
        };
        m.insert("strokes".to_owned(), strokes);
        m.insert("hidden".to_owned(), self.hidden.js());
        m.insert("locked".to_owned(), self.locked.js());
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<Sketch> {
        let m = obj(v)?;
        let on = get(m, "on");
        let on = if is(on, "world") { None } else { Some(field(obj(on)?, "reference")?) };
        let strokes = if on.is_some() { Strokes::Flat(field(m, "strokes")?) } else { Strokes::World(field(m, "strokes")?) };
        Ok(Sketch { id: field(m, "id")?, on, strokes, hidden: field(m, "hidden")?, locked: field(m, "locked")? })
    }
}

// ------------------------------------------------------------------ doors and props

record!(DoorMade<PartId> { voids = "voids", paths = "paths", lining = "lining" });
record!(DoorMade<Text> { voids = "voids", paths = "paths", lining = "lining" });
record!(DoorRecord<PartId> { motion = "motion", preset = "preset", sides = "sides", made = "made", normal ? "normal", along ? "along" });
record!(DoorRecord<Text> { motion = "motion", preset = "preset", sides = "sides", made = "made", normal ? "normal", along ? "along" });
names!(DoorPreset { Hatch "hatch", Interior "interior" });

impl Js for DoorSide {
    fn js(&self) -> Value {
        match self {
            DoorSide::Part(id) => id.js(),
            DoorSide::Outside => s("outside"),
        }
    }
    fn of(v: &Value) -> Res<DoorSide> {
        if is(v, "outside") { Ok(DoorSide::Outside) } else { PartId::of(v).map(DoorSide::Part) }
    }
}

/// An edge's name: a slide goes up and down where a swing has a top and a bottom.
fn edge(e: Edge, slide: bool) -> Value {
    s(match (e, slide) {
        (Edge::Left, _) => "left",
        (Edge::Right, _) => "right",
        (Edge::Top, true) => "up",
        (Edge::Top, false) => "top",
        (Edge::Bottom, true) => "down",
        (Edge::Bottom, false) => "bottom",
    })
}
fn edge_of(v: &Value) -> Res<Edge> {
    let Value::Str(x) = v else { return Err(bad("an edge")) };
    Ok(match x.as_str() {
        "left" => Edge::Left,
        "right" => Edge::Right,
        "up" | "top" => Edge::Top,
        "down" | "bottom" => Edge::Bottom,
        _ => return Err(bad("an edge")),
    })
}
impl Js for DoorMotion {
    fn js(&self) -> Value {
        match self {
            DoorMotion::Slide { direction, distance_ft } => tagged("slide", [("direction", edge(*direction, true)), ("distanceFt", distance_ft.js())]),
            DoorMotion::Swing { hinge, angle_deg, opens_to_front } => {
                tagged("swing", [("hinge", edge(*hinge, false)), ("angleDeg", angle_deg.js()), ("opensTo", s(if *opens_to_front { "front" } else { "back" }))])
            }
            DoorMotion::Split { distance_ft } => tagged("split", distance_ft.map(|x| ("distanceFt", x.js()))),
        }
    }
    fn of(v: &Value) -> Res<DoorMotion> {
        let m = obj(v)?;
        Ok(match tag(m)? {
            "slide" => DoorMotion::Slide { direction: edge_of(get(m, "direction"))?, distance_ft: field(m, "distanceFt")? },
            "swing" => DoorMotion::Swing { hinge: edge_of(get(m, "hinge"))?, angle_deg: field(m, "angleDeg")?, opens_to_front: is(get(m, "opensTo"), "front") },
            _ => DoorMotion::Split { distance_ft: take!(m, ?, "distanceFt") },
        })
    }
}

record!(PropRoom { rooms = "rooms", shared = "shared" });
record!(CachedRoom { rooms = "rooms", links = "links", shared = "shared", hidden = "hidden" });
record!(PlacedRoom { rooms = "rooms", links = "links", names = "names" });
record!(CachedSet { add = "add", remove = "remove" });
record!(PropDef { name = "name", frame = "frame", members = "members", room ? "room", foot ? "foot" });
record!(PropLibrary { id = "id", next = "next", props = "props" });
record!(PlacedPart { id = "id", from = "from", matrix = "matrix" });
record!(PlacedProp {
    library = "library", prop = "prop", frame = "frame", room_group = "roomGroup", back_group = "backGroup", parts = "parts", removed = "removed", slots = "slots", room ? "room",
});
record!(CachedProp { name = "name", parts = "parts", doors = "doors", palette = "palette", room ? "room", foot ? "foot", sets ? "sets", baked ? "baked", checked - "" });
record!(LibraryRef { path = "path", id = "id", cache = "cache" });
record!(PlacedProps { libraries = "libraries", placed = "placed", game ? "game" });
/// As text: a page only hands it back.
impl Js for GameImages {
    fn js(&self) -> Value {
        Value::Str(self.text())
    }
    fn of(v: &Value) -> Result<Self, SohError> {
        String::of(v).map(|s| GameImages::of_text(&s))
    }
}

// ------------------------------------------------------------------ the texture list

impl Js for TextureSource {
    fn js(&self) -> Value {
        let mut m = Map::new();
        match self {
            TextureSource::File { file, original } => {
                m.insert("file".to_owned(), file.js());
                put!(m, ?, original, "original");
            }
            TextureSource::Library(n) => {
                m.insert("library".to_owned(), n.js());
            }
            TextureSource::Slot(n) => {
                m.insert("slot".to_owned(), n.js());
            }
            TextureSource::Stack(id) => {
                m.insert("stack".to_owned(), id.js());
            }
        }
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<TextureSource> {
        let m = obj(v)?;
        Ok(if !absent(get(m, "file")) {
            TextureSource::File { file: field(m, "file")?, original: take!(m, ?, "original") }
        } else if !absent(get(m, "library")) {
            TextureSource::Library(field(m, "library")?)
        } else if !absent(get(m, "slot")) {
            TextureSource::Slot(field(m, "slot")?)
        } else {
            TextureSource::Stack(field(m, "stack")?)
        })
    }
}
impl Js for Depth {
    fn js(&self) -> Value {
        match self {
            Depth::Auto => s("auto"),
            Depth::One => Value::Num(1.0),
            Depth::Eight => Value::Num(8.0),
            Depth::ThirtyTwo => Value::Num(32.0),
        }
    }
    fn of(v: &Value) -> Res<Depth> {
        Ok(match v {
            Value::Num(1.0) => Depth::One,
            Value::Num(8.0) => Depth::Eight,
            Value::Num(32.0) => Depth::ThirtyTwo,
            v if is(v, "auto") => Depth::Auto,
            _ => return Err(bad("a depth")),
        })
    }
}
record!(SourceCrop { file = "file", size = "size", rect = "rect" });
record!(LibraryPicture { sha256 = "sha256", size = "size", rect = "rect", at = "at", to ? "to", sheet ? "sheet", strips ? "strips" });
record!(SourceHash { file = "file", sha256 = "sha256" });
record!(TexturePlace { slot = "slot", rect ? "rect" });
record!(SheetFrom { library = "library", texture = "texture", stamp = "stamp" });
impl Js for TrimBands {
    fn js(&self) -> Value {
        write_trim_bands(self)
    }
    fn of(v: &Value) -> Res<TrimBands> {
        read_trim_bands(v).map_err(|_| bad("the strips of a picture"))
    }
}
record!(SurfaceTexture {
    id = "id", name = "name", source = "source", depth = "depth", dither = "dither", repeats = "repeats", place = "place", crop ? "crop", source_hash ? "sourceHash", pictures ? "pictures", from ? "from", trim ? "trim", game ? "gameTextures", no_source ~ "noSource", extra ? "extra",
});
names!(OverlayMode { Follow "follow", Never "never" });
names!(UvLayer { Base "base", Effect "effect" });
record!(SurfaceEntry {
    textures = "textures", pins = "pins", repeat_size = "repeatSize", seams ? "seams", uv_pins ? "uvPins", detail ? "detail", own_texels ? "ownTexels", overlays ? "overlays", unsaved ? "unsaved",
    stacks ? "stacks", colors ? "colors", pixels ? "pixels", baked_light ? "bakedLight",
    marks ? "marks", lines ? "lines", screen_styles ? "screenStyles", shown ? "shown",
});
record!(BakedLight { parts = "parts", dimmed = "dimmed" });
record!(BakedMesh { state ? "state", turned ~ "turned", corners = "corners" });
record!(Dimmed { room ? "room", part ? "part", group = "group", light = "light" });

/// A mark's mesh, `{ part, state? }`, with its own fields after it.
fn on_mesh(r: &MeshRef, fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let mut m = Map::new();
    m.insert("part".to_owned(), r.part.js());
    put!(m, ?, r.state, "state");
    for (k, v) in fields {
        m.insert(k.to_owned(), v);
    }
    Value::Obj(m)
}
fn mesh_ref(m: &Map) -> Res<MeshRef> {
    Ok(MeshRef { part: field(m, "part")?, state: take!(m, ?, "state") })
}
impl Js for PendingSeam {
    fn js(&self) -> Value {
        on_mesh(&self.on_mesh, [("a", self.a.js()), ("b", self.b.js()), ("on", self.on.js())])
    }
    fn of(v: &Value) -> Res<PendingSeam> {
        let m = obj(v)?;
        Ok(PendingSeam { on_mesh: mesh_ref(m)?, a: field(m, "a")?, b: field(m, "b")?, on: field(m, "on")? })
    }
}
impl Js for UvPin {
    fn js(&self) -> Value {
        on_mesh(&self.on_mesh, [("at", self.at.js()), ("uv", self.uv.js()), ("layer", self.layer.js())])
    }
    fn of(v: &Value) -> Res<UvPin> {
        let m = obj(v)?;
        Ok(UvPin { on_mesh: mesh_ref(m)?, at: field(m, "at")?, uv: field(m, "uv")?, layer: field(m, "layer")? })
    }
}
impl Js for FaceOwn {
    fn js(&self) -> Value {
        on_mesh(&self.on_mesh, [("at", self.at.js())])
    }
    fn of(v: &Value) -> Res<FaceOwn> {
        let m = obj(v)?;
        Ok(FaceOwn { on_mesh: mesh_ref(m)?, at: field(m, "at")? })
    }
}
impl Js for FaceDetail {
    fn js(&self) -> Value {
        on_mesh(&self.face.on_mesh, [("at", self.face.at.js()), ("weight", s(if self.high { "high" } else { "low" }))])
    }
    fn of(v: &Value) -> Res<FaceDetail> {
        Ok(FaceDetail { face: FaceOwn::of(v)?, high: is(get(obj(v)?, "weight"), "high") })
    }
}

impl Js for Tile {
    fn js(&self) -> Value {
        Value::Bytes(self.px[..].into())
    }
    fn of(v: &Value) -> Res<Tile> {
        let Value::Bytes(b) = v else { return Err(bad("a tile's bytes")) };
        Ok(Tile { rev: Rev::mint(), px: b[..].try_into().map_err(|_| bad("a tile of 64 x 64 pixels"))?, sha256: OnceLock::new() })
    }
}
impl Js for Raster {
    fn js(&self) -> Value {
        let mut m = Map::new();
        m.insert("w".to_owned(), self.w.js());
        m.insert("h".to_owned(), self.h.js());
        m.insert("tiles".to_owned(), Value::List(self.tiles.iter().map(Js::js).collect()));
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<Raster> {
        let m = obj(v)?;
        Ok(Raster { rev: Rev::mint(), w: field(m, "w")?, h: field(m, "h")?, tiles: Vec::<Option<Arc<Tile>>>::of(get(m, "tiles"))?.into() })
    }
}

names!(Blend { Normal "normal", Multiply "multiply", Screen "screen", Overlay "overlay" });
names!(LayerKind { Paint "paint", Fill "fill", Image "image", Strips "strips", Text "text", Screen "screen" });
/// A record that is here as the file has it.
macro_rules! as_the_file {
    ($($t:ty, $write:path, $read:path;)*) => {$(
        impl Js for $t {
            fn js(&self) -> Value {
                $write(self)
            }
            fn of(v: &Value) -> Res<Self> {
                $read(v).map_err(|why| bad(&why))
            }
        }
    )*};
}
as_the_file! {
    MarkEntry, write_mark, read_mark;
    TrimRecipe, write_trim_recipe, read_trim_recipe;
    LineNetwork, write_lines, read_lines;
    OwnScreenStyle, write_screen_style, read_screen_style;
}
impl Js for LayerColor {
    fn js(&self) -> Value {
        let mut m = Map::new();
        match self {
            LayerColor::Name(n) => m.insert("name".to_owned(), n.js()),
            LayerColor::Rgba(c) => m.insert("rgba".to_owned(), c.js()),
        };
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<LayerColor> {
        let m = obj(v)?;
        if absent(get(m, "name")) { field(m, "rgba").map(LayerColor::Rgba) } else { field(m, "name").map(LayerColor::Name) }
    }
}
record!(Gradient { radial ("radial", "linear") "kind", from = "from", to = "to", colors = "colors" });
impl Js for LayerFill {
    fn js(&self) -> Value {
        match self {
            LayerFill::Color(c) => c.js(),
            LayerFill::Gradient(g) => g.js(),
        }
    }
    fn of(v: &Value) -> Res<LayerFill> {
        if absent(get(obj(v)?, "kind")) { LayerColor::of(v).map(LayerFill::Color) } else { Gradient::of(v).map(LayerFill::Gradient) }
    }
}
impl Js for LayerMask {
    fn js(&self) -> Value {
        let mut m = Map::new();
        match self {
            LayerMask::File { file, sha256 } => {
                m.insert("file".to_owned(), file.js());
                put!(m, ?, sha256, "sha256");
            }
            LayerMask::Faces(f) => {
                m.insert("faces".to_owned(), f.js());
            }
            // As the file has it.
            LayerMask::Shape(s) => return write_shape_mask(s),
        }
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<LayerMask> {
        let m = obj(v)?;
        if !absent(get(m, "rules")) {
            return read_shape_mask(m).map(LayerMask::Shape).map_err(|why| bad(&why));
        }
        Ok(if absent(get(m, "faces")) { LayerMask::File { file: field(m, "file")?, sha256: take!(m, ?, "sha256") } } else { LayerMask::Faces(field(m, "faces")?) })
    }
}
impl Js for PaintLayer {
    fn js(&self) -> Value {
        let mut m = Map::new();
        put!(m, =, self.id, "id");
        put!(m, =, self.name, "name");
        put!(m, =, self.kind, "kind");
        put!(m, =, self.visible, "visible");
        put!(m, =, self.opacity, "opacity");
        put!(m, =, self.blend, "blend");
        put!(m, ?, self.mask, "mask");
        put!(m, ?, self.file, "file");
        put!(m, ?, self.sha256, "sha256");
        put!(m, ?, self.fill, "fill");
        // Under its kind's name, as the file has it.
        if let Some((k, v)) = self.recipe.as_ref().map(write_recipe) {
            m.insert(k.to_owned(), v);
        }
        put!(m, ?, self.extra, "extra");
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<PaintLayer> {
        let m = obj(v)?;
        let kind: LayerKind = field(m, "kind")?;
        let recipe = match kind {
            LayerKind::Strips => sheets::read_trim_recipe(get(m, "strips")).map(|r| Some(Recipe::Strips(r))),
            LayerKind::Text => sheets::read_text_recipe(get(m, "text"), None).map(|r| Some(Recipe::Text(r))),
            LayerKind::Screen => sheets::read_screen_recipe(get(m, "screen"), None).map(|r| Some(Recipe::Screen(r))),
            _ => Ok(None),
        };
        Ok(PaintLayer {
            id: field(m, "id")?, name: field(m, "name")?, kind, visible: field(m, "visible")?, opacity: field(m, "opacity")?, blend: field(m, "blend")?,
            mask: take!(m, ?, "mask"), file: take!(m, ?, "file"), sha256: take!(m, ?, "sha256"), fill: take!(m, ?, "fill"),
            recipe: recipe.map_err(|why| bad(&why))?, extra: take!(m, ?, "extra"),
        })
    }
}
impl Js for PaintStack {
    fn js(&self) -> Value {
        let mut m = Map::new();
        put!(m, =, self.size, "size");
        put!(m, =, self.layers, "layers");
        put!(m, ?, self.committed, "committed");
        put!(m, ?, self.planned_bytes, "plannedBytes");
        put!(m, ~, self.as_read.is_some(), "unknown");
        put!(m, ?, self.as_read, "asRead");
        put!(m, ?, self.extra, "extra");
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<PaintStack> {
        let m = obj(v)?;
        Ok(PaintStack { size: field(m, "size")?, layers: field(m, "layers")?, committed: take!(m, ?, "committed"), planned_bytes: take!(m, ?, "plannedBytes"), as_read: take!(m, ?, "asRead"), extra: take!(m, ?, "extra") })
    }
}

// ------------------------------------------------------------------ the small ones, and what couldn't be read

record!(SystemsEntry { quality = "quality", extra ? "extra" });
record!(crate::companion::groups::PartGroup { name = "name", parts = "parts", rooms = "rooms", within ? "within", extra ? "extra" });
record!(crate::companion::guide::GuideMark { done = "done", extra ? "extra" });
names!(crate::checks::problem::Weight { Stops "stops", Breaks "breaks", Shows "shows", Detail "detail" });
record!(crate::companion::ignored::IgnoreMark { check = "check", parts ? "parts", count = "count", weight = "weight", extra ? "extra" });
/// As the file has it.
impl Js for crate::companion::folding::Folding {
    fn js(&self) -> Value {
        crate::companion::folding::write_folding(self)
    }
    fn of(v: &Value) -> Res<Self> {
        crate::companion::folding::read_folding(v).map_err(|why| bad(&format!("a record of folding gear: {why}")))
    }
}
impl Js for crate::companion::drawings::Drawings {
    fn js(&self) -> Value {
        crate::companion::drawings::write_drawings(self)
    }
    fn of(v: &Value) -> Res<Self> {
        crate::companion::drawings::read_drawings(v).map_err(|why| bad(&format!("a record of drawings: {why}")))
    }
}
names!(NewPartType { Hull "Hull", Mesh "Mesh" });
record!(UnusedProps { libraries ? "libraries", placed ? "placed" });
impl Js for ModPackRef {
    fn js(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".to_owned(), self.id.js());
        m.insert("version".to_owned(), self.version.js());
        m.insert("sha256".to_owned(), self.sha256.js());
        if let Some(url) = &self.url {
            m.insert("url".to_owned(), url.js());
        }
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<ModPackRef> {
        let m = obj(v)?;
        let url = match m.get("url") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(v) => Some(Text::of(v)?),
        };
        Ok(ModPackRef { id: field(m, "id")?, version: field(m, "version")?, sha256: field(m, "sha256")?, url })
    }
}
record!(UnusedEntries {
    station_sets = "stationSets", probes = "probes", references = "references", symmetry = "symmetry", links ? "links", sketches ? "sketches", part_names ? "partNames",
    hidden_faces ? "hiddenFaces", doors ? "doors", cursor ? "cursor", library ? "library", library_keys ? "libraryKeys", library_value ? "libraryValue", props ? "props", props_keys ? "propsKeys",
    props_value ? "propsValue", surface ? "surface", surface_keys ? "surfaceKeys", surface_value ? "surfaceValue", systems_value ? "systemsValue", new_part_type_value ? "newPartTypeValue",
    rooms ? "rooms", rooms_value ? "roomsValue", groups ? "groups", groups_value ? "groupsValue", folding ? "folding", folding_keys ? "foldingKeys", folding_value ? "foldingValue",
    drawings ? "drawings", drawings_keys ? "drawingsKeys", drawings_value ? "drawingsValue",
    guide ? "guide", guide_value ? "guideValue", ignored ? "ignored", ignored_value ? "ignoredValue", frames = "frames",
    firing_points ? "firingPoints",
    system_markers ? "systemMarkers", system_markers_value ? "systemMarkersValue",
    mod_packs ? "modPacks", mod_packs_value ? "modPacksValue",
});

// ------------------------------------------------------------------ rooms

/// "in" or "out".
fn way(inward: bool) -> Value {
    s(if inward { "in" } else { "out" })
}
names!(InteriorLight { Bright "Bright", Dim "Dim", Dark "Dark" });
names!(RoomLinkKind { Door "door", Opening "opening", Window "window", Lift "lift", Ladder "ladder", Stairs "stairs", Slope "slope", Entrance "entrance" });
names!(GapReason {
    FarEndGone "far-end-gone", NotACorridor "not-a-corridor", Edited "edited", NoWall "no-wall", Height "height", TooShort "too-short", TurnsBack "turns-back", TooNarrow "too-narrow",
    ThroughRoom "through-room", ThroughHull "through-hull",
});
names!(OwnedJob {
    Walked "walked", Surfaces "surfaces", Light "light", Edge "edge", Sight "sight", Solid "solid", Doorway "doorway", Path "path", Lining "lining", Steps "steps", Use "use", Aboard "aboard",
});
record!(RoomSurfaces { floor ("plain", "none") "floor", walls ("plain", "none") "walls", ceiling ("plain", "none") "ceiling" });
record!(Belongs { add = "add", remove = "remove" });
record!(RoomNote { text = "text", pictures = "pictures" });
record!(RoomUse { part = "part", to = "to", at = "at" });
record!(Corner { at = "at", bulge ? "bulge" });
record!(Slope { z = "z", x = "x", y = "y" });
record!(Piece { id = "id", outline = "outline", floor = "floor", ceiling = "ceiling" });
record!(Leg { id = "id", to = "to", bulge ? "bulge", jog ~ "jog", facing ? "facing", roll ? "roll" });
record!(Run { start = "start", legs = "legs", closed = "closed", width = "width", height = "height", down ? "down", shape ? "shape" });
record!(RunShape { corners = "corners", half = "half", smooth = "smooth", sections = "sections" });
record!(RunSection { id = "id", at = "at", places = "places", radii = "radii" });
record!(LightArea { group = "group", light = "light", sunlit = "sunlit", pieces = "pieces", fix ? "fix" });
names!(LightFixKind { Window "window", Seat "seat" });
record!(LightFix { kind = "kind", of = "of", boxes = "boxes", regrouped = "regrouped", glass ? "glass" });
record!(FixBox { at = "at", size = "size" });
record!(Regrouped { part = "part", group = "group" });
record!(FixGlass { part = "part", faces = "faces" });
record!(GravityArea { on ("on", "none") "mode", down = "down", weightless ("weightless", "nobody") "middle", pieces = "pieces", turn_deg ? "turnDeg" });
record!(FitOptions { headroom_ft = "headroomFt", max_slope_deg = "maxSlopeDeg", inset_ft = "insetFt", floor_ft = "floorFt", side_ft = "sideFt", max_faces = "maxFaces" });
record!(LinkOn { piece ? "piece", edge ? "edge", leg ? "leg", t ? "t" });
record!(Gap { why = "why", at = "at" });
record!(SurfaceMark { key = "key", users ("user", "drydock") "whose", written = "written", looks = "looks" });
record!(OwnedPart { part = "part", job = "job", key = "key", users ("user", "drydock") "whose", written = "written", settings = "settings", surfaces ? "surfaces" });
record!(RoomBox { min = "min", max = "max" });
record!(RoomRecord {
    name = "name", frame = "frame", seen = "seen", walked = "walked", surfaces = "surfaces", light = "light", gravity = "gravity", crew = "crew", access = "access", sight = "sight", corridor = "corridor",
    inside = "inside", belongs = "belongs", open_edges = "openEdges", note ? "note", uses = "uses", parts = "parts", crawl = "crawl", extra ? "extra",
});
record!(RoomLink {
    kind = "kind", ends = "ends", outline = "outline", part = "part", planned = "planned", gap = "gap", crew = "crew", parts = "parts", extra ? "extra",
});
record!(RoomsUnused { rooms ? "rooms", links ? "links" });

record!(Players { eye_ft = "eyeFt", largest_eye_ft ? "largestEyeFt" });

impl Js for RoomsEntry {
    fn js(&self) -> Value {
        let mut m = Map::new();
        m.insert("v".to_owned(), Value::Num(1.0));
        put!(m, =, self.rooms, "rooms");
        put!(m, =, self.links, "links");
        put!(m, =, self.next, "next");
        put!(m, ?, self.players, "players");
        put!(m, ?, self.extra, "extra");
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<RoomsEntry> {
        let m = obj(v)?;
        Ok(RoomsEntry { rooms: field(m, "rooms")?, links: field(m, "links")?, next: field(m, "next")?, players: take!(m, ?, "players"), extra: take!(m, ?, "extra") })
    }
}
impl Js for Space {
    fn js(&self) -> Value {
        match self {
            Space::Pieces(p) => tagged("pieces", [("pieces", p.js())]),
            Space::Run(r) => tagged("run", [("run", r.js())]),
            Space::Parts(ids) => tagged("parts", [("ids", ids.js())]),
            Space::Hull { ids, at } => tagged("hull", [("ids", ids.js()), ("at", at.js())]),
            Space::Fit { of, options, pieces } => tagged("fit", [("of", of.js()), ("options", options.js()), ("pieces", pieces.js())]),
            Space::Filled { of, inset_ft } => tagged("filled", [("of", of.js()), ("insetFt", inset_ft.js())]),
            Space::Body(b) => tagged("body", [("body", crate::companion::body::write_body(b))]),
        }
    }
    fn of(v: &Value) -> Res<Space> {
        let m = obj(v)?;
        Ok(match tag(m)? {
            "pieces" => Space::Pieces(field(m, "pieces")?),
            "run" => Space::Run(field(m, "run")?),
            "parts" => Space::Parts(field(m, "ids")?),
            "hull" => Space::Hull { ids: field(m, "ids")?, at: field(m, "at")? },
            "body" => Space::Body(Arc::new(crate::companion::body::read_body(obj(super::plain_in::field(m, "body"))?).map_err(crate::format::errors::SohError::new)?)),
            "filled" => Space::Filled { of: field(m, "of")?, inset_ft: field(m, "insetFt")? },
            _ => Space::Fit { of: field(m, "of")?, options: field(m, "options")?, pieces: field(m, "pieces")? },
        })
    }
}
impl Js for Walked {
    fn js(&self) -> Value {
        match self {
            Walked::Seen => s("seen"),
            Walked::Space(x) => x.js(),
            Walked::Nowhere => Value::Null,
        }
    }
    fn of(v: &Value) -> Res<Walked> {
        Ok(if *v == Value::Null {
            Walked::Nowhere
        } else if is(v, "seen") {
            Walked::Seen
        } else {
            Walked::Space(Js::of(v)?)
        })
    }
}
impl Js for Ceiling {
    fn js(&self) -> Value {
        match self {
            Ceiling::Slope(x) => x.js(),
            Ceiling::Dome { z, rise } => {
                let mut m = Map::new();
                put!(m, =, z, "z");
                put!(m, =, rise, "rise");
                Value::Obj(m)
            }
        }
    }
    fn of(v: &Value) -> Res<Ceiling> {
        let m = obj(v)?;
        if absent(get(m, "rise")) { Slope::of(v).map(Ceiling::Slope) } else { Ok(Ceiling::Dome { z: field(m, "z")?, rise: field(m, "rise")? }) }
    }
}
impl Js for GravityDown {
    fn js(&self) -> Value {
        match self {
            GravityDown::Flat { dir } => tagged("flat", [("dir", dir.js())]),
            GravityDown::Point { at, inward } => tagged("point", [("at", at.js()), ("to", way(*inward))]),
            GravityDown::Line { at, along, inward } => tagged("line", [("at", at.js()), ("along", along.js()), ("to", way(*inward))]),
            GravityDown::Floor => tagged("floor", []),
            GravityDown::Curve { frame, path, closed, inward } => tagged("curve", [("frame", frame.js()), ("path", path.js()), ("closed", closed.js()), ("to", way(*inward))]),
        }
    }
    fn of(v: &Value) -> Res<GravityDown> {
        let m = obj(v)?;
        let inward = is(get(m, "to"), "in");
        Ok(match tag(m)? {
            "flat" => GravityDown::Flat { dir: field(m, "dir")? },
            "point" => GravityDown::Point { at: field(m, "at")?, inward },
            "line" => GravityDown::Line { at: field(m, "at")?, along: field(m, "along")?, inward },
            "floor" => GravityDown::Floor,
            _ => GravityDown::Curve { frame: field(m, "frame")?, path: field(m, "path")?, closed: field(m, "closed")?, inward },
        })
    }
}
impl Js for LinkEnd {
    fn js(&self) -> Value {
        let mut m = Map::new();
        match self {
            LinkEnd::Room { room, at, on } => {
                put!(m, =, room, "room");
                put!(m, =, at, "at");
                put!(m, ?, on, "on");
            }
            LinkEnd::Outside { at } => {
                put!(m, =, true, "outside");
                put!(m, =, at, "at");
            }
        }
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<LinkEnd> {
        let m = obj(v)?;
        Ok(if absent(get(m, "room")) { LinkEnd::Outside { at: field(m, "at")? } } else { LinkEnd::Room { room: field(m, "room")?, at: field(m, "at")?, on: take!(m, ?, "on") } })
    }
}

// ------------------------------------------------------------------ the whole

impl Js for Companion {
    fn js(&self) -> Value {
        let mut m = Map::new();
        m.insert("version".to_owned(), Value::Num(1.0));
        put!(m, =, self.station_sets, "stationSets");
        put!(m, =, self.probes, "probes");
        put!(m, =, self.references, "references");
        put!(m, =, self.symmetry, "symmetry");
        put!(m, =, self.links, "links");
        put!(m, =, self.sketches, "sketches");
        put!(m, =, self.names, "names");
        put!(m, =, self.hidden_faces, "hiddenFaces");
        put!(m, =, self.doors, "doors");
        put!(m, ?, self.cursor, "cursor");
        put!(m, ?, self.library, "library");
        put!(m, ?, self.props, "props");
        put!(m, ?, self.surface, "surface");
        put!(m, ?, self.systems, "systems");
        put!(m, ?, self.new_part_type, "newPartType");
        put!(m, ?, self.rooms, "rooms");
        put!(m, ?, self.groups, "groups");
        put!(m, ?, self.folding, "folding");
        put!(m, ?, self.drawings, "drawings");
        put!(m, ?, self.guide, "guide");
        put!(m, ?, self.ignored, "ignored");
        if !self.frames.is_empty() {
            put!(m, =, self.frames, "frames");
        }
        if !self.firing_points.is_empty() {
            put!(m, =, self.firing_points, "firingPoints");
        }
        put!(m, ?, self.system_markers, "systemMarkers");
        put!(m, ?, self.mod_packs, "modPacks");
        put!(m, =, self.other, "other");
        put!(m, ?, self.unused, "unused");
        Value::Obj(m)
    }
    fn of(v: &Value) -> Res<Companion> {
        if let Value::Handle(_) = v {
            return crate::handles::companion(v).map(|c| (*c).clone());
        }
        let m = obj(v)?;
        Ok(Companion {
            station_sets: field(m, "stationSets")?,
            probes: field(m, "probes")?,
            references: field(m, "references")?,
            symmetry: field(m, "symmetry")?,
            links: field(m, "links")?,
            sketches: field(m, "sketches")?,
            names: field(m, "names")?,
            hidden_faces: field(m, "hiddenFaces")?,
            doors: field(m, "doors")?,
            cursor: take!(m, ?, "cursor"),
            library: take!(m, ?, "library"),
            props: take!(m, ?, "props"),
            surface: take!(m, ?, "surface"),
            systems: take!(m, ?, "systems"),
            new_part_type: take!(m, ?, "newPartType"),
            rooms: take!(m, ?, "rooms"),
            groups: take!(m, ?, "groups"),
            folding: take!(m, ?, "folding"),
            drawings: take!(m, ?, "drawings"),
            guide: take!(m, ?, "guide"),
            ignored: take!(m, ?, "ignored"),
            frames: field(m, "frames").unwrap_or_default(),
            firing_points: take!(m, ?, "firingPoints").unwrap_or_default(),
            system_markers: take!(m, ?, "systemMarkers"),
            mod_packs: take!(m, ?, "modPacks"),
            other: field(m, "other")?,
            unused: take!(m, ?, "unused"),
        })
    }
}

/// The companion at argument `i`: by its handle, the very one, or whole.
pub fn companion(a: &[Value], i: usize) -> Res<Arc<Companion>> {
    if let Some(v @ Value::Handle(_)) = a.get(i) {
        return crate::handles::companion(v);
    }
    arg(a, i)
}
