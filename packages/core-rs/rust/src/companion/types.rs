// SPDX-License-Identifier: MIT
//! The companion's types (companion/index.ts and the files beside it). A companion is always an `Arc<Companion>` and never
//! changes; each of its sections is an `Arc` of its own, so what an edit left alone is told by `Arc::ptr_eq`, as the
//! TypeScript core tells it by `===`. A field that may be left out of the file is an Option; an unknown value is kept as
//! the wire's `Value`, and keys this version doesn't know as a `Map`.

use super::rec::{IdMap, Rec, Text};
use crate::format::parts::{PartId, StateId};
use crate::js::json::Map;
use crate::model::mat4::Mat4;
use crate::rev::Rev;
use crate::vec3::{Vec2, Vec3};
use crate::wire::Value;
use std::sync::{Arc, OnceLock};

/// Keys this version doesn't know, as read; None when there are none.
pub type Extra = Option<Arc<Map>>;

#[derive(Clone, Default)]
pub struct Companion {
    /// By station id: part ids to add to the station's set, and to take out of it.
    pub station_sets: Arc<IdMap<StationSet>>,
    pub probes: Arc<Vec<SavedProbe>>,
    /// The reference pictures, in the order they were added.
    pub references: Arc<Vec<ReferencePlane>>,
    /// By part id: the parts kept symmetric while they are edited.
    pub symmetry: Arc<IdMap<LiveSymmetry>>,
    /// By group key ('link-1', ...): parts that are linked copies sharing one surface.
    pub links: Arc<Rec<LinkGroup>>,
    pub sketches: Arc<Vec<Sketch>>,
    /// By part id: the part's display name.
    pub names: Arc<IdMap<Text>>,
    /// By part id: the faces hidden in edit mode, each as its corners.
    pub hidden_faces: Arc<IdMap<Vec<Vec<Vec3>>>>,
    /// By door id: what the door builder made the door from.
    pub doors: Arc<IdMap<DoorRecord>>,
    /// By part id: pure right-handed orthonormal local orientation matrix (zero translation; identity omitted).
    pub frames: Arc<IdMap<crate::model::mat4::Mat4>>,
    /// By the id of a fire control station or console whose firing point was picked on a part: that part, which the point goes with. None for one that was deleted since. A point picked in
    /// open space has no entry (build/firing_point.rs).
    pub firing_points: Arc<IdMap<Option<PartId>>>,
    /// Preview-only coordinates for unplaced systems, keyed by system name (e.g. "fuel", "sensor"). None when empty.
    pub system_markers: Option<Arc<Rec<Vec3>>>,
    /// Lightweight metadata references to signed mod/asset packs (NO base64 bytes). None when empty.
    pub mod_packs: Option<Arc<Vec<ModPackRef>>>,
    /// The 3D cursor, None at the origin and in a document's own companion, which keeps it beside the history.
    pub cursor: Option<Vec3>,
    pub library: Option<Arc<PropLibrary>>,
    pub props: Option<Arc<PlacedProps>>,
    pub surface: Option<Arc<SurfaceEntry>>,
    pub systems: Option<Arc<SystemsEntry>>,
    pub new_part_type: Option<NewPartType>,
    pub rooms: Option<Arc<RoomsEntry>>,
    /// By group key ('group-1', ...): the parts the user made into a group, and its name. None when there are none.
    pub groups: Option<Arc<super::groups::Groups>>,
    /// By landing gear's id: its pieces and how they move. None when there are none.
    pub folding: Option<Arc<super::folding::Foldings>>,
    /// What parts were drawn with, and what the user set them to stand on. None when there is none of either.
    pub drawings: Option<Arc<super::drawings::Drawings>>,
    /// By step id: what the user ticked in the building guide. None when there is nothing.
    pub guide: Option<Arc<super::guide::GuideMarks>>,
    /// The checks the user ignores, in the order they were. None when there are none.
    pub ignored: Option<Arc<Vec<super::ignored::IgnoreMark>>>,
    /// Top-level keys this version doesn't know, kept on write.
    pub other: Arc<Map>,
    /// Entries the file had that this version couldn't use.
    pub unused: Option<Arc<UnusedEntries>>,
}

/// The companion of a design that has none, one object an instance (EMPTY_COMPANION).
pub fn empty_companion() -> Arc<Companion> {
    static EMPTY: OnceLock<Arc<Companion>> = OnceLock::new();
    EMPTY.get_or_init(Arc::default).clone()
}

/// The parts of a companion an edit can change, in the order a change names them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompanionKey {
    StationSets,
    Probes,
    References,
    Symmetry,
    Links,
    Sketches,
    Names,
    HiddenFaces,
    Doors,
    Library,
    Props,
    Surface,
    Systems,
    NewPartType,
    Rooms,
    Groups,
    Folding,
    Drawings,
    Guide,
    Ignored,
    Frames,
    FiringPoints,
    SystemMarkers,
    ModPacks,
}

impl CompanionKey {
    pub const ALL: [CompanionKey; 24] = {
        use CompanionKey::*;
        [StationSets, Probes, References, Symmetry, Links, Sketches, Names, HiddenFaces, Doors, Library, Props, Surface, Systems, NewPartType, Rooms, Groups, Folding, Drawings, Guide, Ignored, Frames, FiringPoints, SystemMarkers, ModPacks]
    };

    /// The TypeScript core's name for it, which is the file's too.
    pub fn name(self) -> &'static str {
        use CompanionKey::*;
        match self {
            StationSets => "stationSets",
            Probes => "probes",
            References => "references",
            Symmetry => "symmetry",
            Links => "links",
            Sketches => "sketches",
            Names => "names",
            HiddenFaces => "hiddenFaces",
            Doors => "doors",
            Library => "library",
            Props => "props",
            Surface => "surface",
            Systems => "systems",
            NewPartType => "newPartType",
            Rooms => "rooms",
            Groups => "groups",
            Folding => "folding",
            Drawings => "drawings",
            Guide => "guide",
            Ignored => "ignored",
            Frames => "frames",
            FiringPoints => "firingPoints",
            SystemMarkers => "systemMarkers",
            ModPacks => "modPacks",
        }
    }
}

fn same_opt<T>(a: &Option<Arc<T>>, b: &Option<Arc<T>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

impl Companion {
    /// Whether a section is the same object in both.
    pub fn same(&self, o: &Companion, k: CompanionKey) -> bool {
        use CompanionKey::*;
        match k {
            StationSets => Arc::ptr_eq(&self.station_sets, &o.station_sets),
            Probes => Arc::ptr_eq(&self.probes, &o.probes),
            References => Arc::ptr_eq(&self.references, &o.references),
            Symmetry => Arc::ptr_eq(&self.symmetry, &o.symmetry),
            Links => Arc::ptr_eq(&self.links, &o.links),
            Sketches => Arc::ptr_eq(&self.sketches, &o.sketches),
            Names => Arc::ptr_eq(&self.names, &o.names),
            HiddenFaces => Arc::ptr_eq(&self.hidden_faces, &o.hidden_faces),
            Doors => Arc::ptr_eq(&self.doors, &o.doors),
            Library => same_opt(&self.library, &o.library),
            Props => same_opt(&self.props, &o.props),
            Surface => same_opt(&self.surface, &o.surface),
            Systems => same_opt(&self.systems, &o.systems),
            NewPartType => self.new_part_type == o.new_part_type,
            Rooms => same_opt(&self.rooms, &o.rooms),
            Groups => same_opt(&self.groups, &o.groups),
            Folding => same_opt(&self.folding, &o.folding),
            Drawings => same_opt(&self.drawings, &o.drawings),
            Guide => same_opt(&self.guide, &o.guide),
            Ignored => same_opt(&self.ignored, &o.ignored),
            Frames => Arc::ptr_eq(&self.frames, &o.frames),
            FiringPoints => Arc::ptr_eq(&self.firing_points, &o.firing_points),
            SystemMarkers => same_opt(&self.system_markers, &o.system_markers),
            ModPacks => same_opt(&self.mod_packs, &o.mod_packs),
        }
    }
}

/// The parts of the companion that are other objects in `after` than in `before`.
pub fn changed_keys(before: &Companion, after: &Companion) -> Vec<CompanionKey> {
    CompanionKey::ALL.into_iter().filter(|k| !before.same(after, *k)).collect()
}

#[derive(Clone, Debug)]
pub struct StationSet {
    pub add: Vec<PartId>,
    pub remove: Vec<PartId>,
    pub extra: Extra,
}

/// A saved probe's end: a part, or a point.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ProbeEnd {
    Part(PartId),
    At(Vec3),
}

#[derive(Clone, Debug)]
pub struct SavedProbe {
    pub name: Text,
    pub from: ProbeEnd,
    pub to: ProbeEnd,
    pub state: DesignState,
    /// Unknown keys on the probe, its two ends and its state.
    pub extra: Option<Arc<ProbeExtra>>,
}

#[derive(Clone, Default, Debug)]
pub struct ProbeExtra {
    pub keys: Extra,
    pub from: Extra,
    pub to: Extra,
    pub state: Extra,
}

/// How doors and gear stand while a route is asked for (geometry/state.ts).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DesignState {
    pub doors: DoorsAre,
    pub gear: GearIs,
    pub can_unlock_doors: bool,
    /// Doors and lifts set one by one (Interior). None: as `doors` says, and a lift at every stop.
    pub apart: Option<&'static StatesApart>,
}

/// Doors and lifts set one by one, by part id. A lift not named is at every stop, as the network has always had it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct StatesApart {
    pub doors: IdMap<DoorIs>,
    /// The stop each lift stands at, by its name.
    pub lifts: IdMap<Text>,
}

impl StatesApart {
    /// The one copy of this set, for `DesignState.apart`, so that a state stays a small value that is copied and compared.
    /// Each different set is held until the module goes: a few hundred bytes for each combination someone tried.
    pub fn kept(self) -> &'static StatesApart {
        static ALL: std::sync::Mutex<Vec<&'static StatesApart>> = std::sync::Mutex::new(vec![]);
        let mut all = ALL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(one) = all.iter().find(|x| ***x == self) {
            return one;
        }
        let one: &'static StatesApart = Box::leak(Box::new(self));
        all.push(one);
        one
    }
}

named! {
    pub enum DoorIs {
        Open = "open",
        Closed = "closed",
        Locked = "locked",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DoorsAre {
    Closed,
    Open,
    Stored,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GearIs {
    Retracted,
    Extended,
    Stored,
}

/// The axis views a picture or a camera can be on (fit/reference.ts FIT_VIEWS, in its order).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FitView {
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
}

/// A picture placed round the design to model from. Feet.
#[derive(Clone, Debug)]
pub struct ReferencePlane {
    /// 'ref-1', 'ref-2', ...
    pub id: Text,
    /// Relative to the design's folder.
    pub file: Text,
    pub view: Option<FitView>,
    pub origin: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub width_ft: f64,
    pub height_ft: f64,
    pub opacity: f64,
    pub locked: bool,
    pub shown: bool,
    pub extra: Extra,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// A part kept symmetric while it is edited: the plane square to `axis` at `at` feet, the side kept.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LiveSymmetry {
    pub axis: Axis,
    pub at: f64,
    /// The positive side is kept, else the negative one.
    pub keep_positive: bool,
}

/// A member of a linked group: a part and its placement against the group's first shape.
#[derive(Clone, PartialEq, Debug)]
pub struct LinkMember {
    pub id: PartId,
    pub matrix: Mat4,
}

/// Parts sharing one surface, in the order they joined. Two or more.
#[derive(Clone, PartialEq, Debug)]
pub struct LinkGroup {
    pub parts: Vec<LinkMember>,
}

#[derive(Clone, Debug)]
pub struct Sketch {
    pub id: Text,
    /// On this reference picture, or in the world.
    pub on: Option<Text>,
    pub strokes: Strokes,
    pub hidden: bool,
    pub locked: bool,
}

/// Each stroke two or more points: [right, up] on a picture, [x, y, z] in the world.
#[derive(Clone, Debug)]
pub enum Strokes {
    Flat(Vec<Vec<[f64; 2]>>),
    World(Vec<Vec<Vec3>>),
}

// ------------------------------------------------------------------ doors

/// The parts made with a door: its doorway voids, its walk paths and its lining.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct DoorMade<Id> {
    pub voids: Vec<Id>,
    pub paths: Vec<Id>,
    pub lining: Vec<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DoorPreset {
    Hatch,
    Interior,
}

/// A side of a door as given to its maker.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DoorSide {
    Part(PartId),
    Outside,
}

/// The way a door slides, and the edge it swings on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Left,
    Right,
    /// Up for a slide, the top for a hinge.
    Top,
    /// Down for a slide, the bottom for a hinge.
    Bottom,
}

/// build/door-motion.ts DoorMotion.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DoorMotion {
    Slide { direction: Edge, distance_ft: f64 },
    Swing { hinge: Edge, angle_deg: f64, opens_to_front: bool },
    Split { distance_ft: Option<f64> },
}

/// A door's record; `Id` is a part id, or a stable id ('m4') in a cached prop, which has no sides.
#[derive(Clone, PartialEq, Debug)]
pub struct DoorRecord<Id = PartId> {
    /// None for a door made elsewhere whose own states were kept.
    pub motion: Option<DoorMotion>,
    pub preset: DoorPreset,
    pub sides: Option<[DoorSide; 2]>,
    pub made: DoorMade<Id>,
    /// The leaf frame's normal and its along direction when it was made; None in records an older version wrote.
    pub normal: Option<Vec3>,
    pub along: Option<Vec3>,
}

// ------------------------------------------------------------------ props

#[derive(Clone, Debug)]
pub struct PropDef {
    pub name: Text,
    pub frame: Mat4,
    /// By stable id ('m2'): the member's part id. Empty only for a saved room with nothing in it.
    pub members: Rec<PartId>,
    /// The rooms of the library that this prop is, None for a prop of parts alone.
    pub room: Option<Arc<PropRoom>>,
    /// Where it stands on what is under it: a frame in the prop's own frame, +z up out of its base. None: by the box round it.
    pub foot: Option<Mat4>,
}

/// The rooms a saved room holds, in the library's own record, so a change of one there is a change of the prop. The joints with every
/// end on one of them go along.
#[derive(Clone, PartialEq, Debug)]
pub struct PropRoom {
    /// Their keys. The prop's frame is the first one's.
    pub rooms: Vec<Text>,
    /// Names every copy keeps as they are: a light or a lift stop that is one for all of them.
    pub shared: Vec<Text>,
}

/// A saved room as a design last read it: the records in the prop's frame, their parts by the numbers the cached parts have.
#[derive(Clone, Default, Debug)]
pub struct CachedRoom {
    /// By the library's keys, the one the prop's frame is of first.
    pub rooms: Rec<Arc<RoomRecord>>,
    pub links: Rec<Arc<RoomLink>>,
    pub shared: Vec<Text>,
    /// Parts Drydock keeps that the records alone don't give again: painted walls, the barriers of solid objects. Each as cache_part
    /// has it.
    pub hidden: Vec<Text>,
}

/// The rooms of a placed copy: which of the design's is which of the library's, and the names it was given.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct PlacedRoom {
    /// The library's key to the design's.
    pub rooms: Rec<Text>,
    pub links: Rec<Text>,
    /// The library's name to the copy's, for those that differ.
    pub names: Rec<Text>,
}

#[derive(Clone, Debug)]
pub struct PropLibrary {
    pub id: Text,
    /// The number the next prop key or stable id takes, never given twice. A whole number under 2^53.
    pub next: f64,
    pub props: Rec<PropDef>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PlacedPart {
    pub id: PartId,
    /// The member's stable id in the library.
    pub from: Text,
    pub matrix: Mat4,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PlacedProp {
    /// A key of PlacedProps.libraries.
    pub library: Text,
    /// The library's prop key.
    pub prop: Text,
    pub frame: Mat4,
    pub room_group: Option<Text>,
    pub back_group: Option<Text>,
    pub parts: Vec<PlacedPart>,
    /// Stable ids the user deleted here.
    pub removed: Vec<Text>,
    /// Library palette slot to this design's slot, as placed.
    pub slots: std::collections::BTreeMap<u8, u8>,
    pub room: Option<Arc<PlacedRoom>>,
}

#[derive(Clone, Debug)]
pub struct CachedProp {
    pub name: Text,
    pub parts: Rec<Text>,
    pub doors: Rec<DoorRecord<Text>>,
    pub palette: Rec<Text>,
    pub room: Option<Arc<CachedRoom>>,
    /// As PropDef's.
    pub foot: Option<Mat4>,
    /// By a station's stable id: the parts the library's user added to its set, and took out of it.
    pub sets: Option<Arc<Rec<CachedSet>>>,
    /// The room light that is baked into these parts, by the numbers they have here, and the rooms it dimmed by the library's keys.
    pub baked: Option<Arc<BakedLight>>,
    /// What `placed_problem` (placed_props.rs) found of this prop, so its members are decoded once.
    pub checked: Checked,
}

#[derive(Clone, PartialEq, Debug)]
pub struct CachedSet {
    pub add: Vec<Text>,
    pub remove: Vec<Text>,
}

/// What a check found of the value it sits on, None being nothing. A copy starts without it, since a copy is made to be changed.
#[derive(Default, Debug)]
pub struct Checked(pub std::sync::OnceLock<Option<String>>, pub CachedSlots);

/// A cached prop's palette, decoded once (build/pictures.rs).
#[derive(Default)]
pub struct CachedSlots(pub std::sync::OnceLock<Arc<[crate::format::header::Slot; crate::format::header::PALETTE_SIZE]>>);

impl std::fmt::Debug for CachedSlots {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CachedSlots")
    }
}

impl Clone for Checked {
    fn clone(&self) -> Checked {
        Checked::default()
    }
}

impl PartialEq for Checked {
    fn eq(&self, _: &Checked) -> bool {
        true
    }
}

#[derive(Clone, Debug)]
pub struct LibraryRef {
    pub path: Text,
    pub id: Text,
    pub cache: Arc<Rec<Arc<CachedProp>>>,
}

#[derive(Clone, Default, Debug)]
pub struct PlacedProps {
    pub libraries: Rec<LibraryRef>,
    pub placed: Rec<PlacedProp>,
    /// The cached images that hold pictures made from the game's textures; the file has them under a key of their own (game_textures.rs).
    pub game: Option<Arc<super::game_textures::GameImages>>,
}

// ------------------------------------------------------------------ the Surface workspace

#[derive(Clone, PartialEq, Debug)]
pub enum TextureSource {
    File { file: Text, original: Option<Text> },
    Library(u16),
    Slot(u16),
    Stack(Text),
}

#[derive(Clone, PartialEq, Debug)]
pub struct SourceCrop {
    pub file: Text,
    pub size: [u16; 2],
    pub rect: [u16; 4],
}

#[derive(Clone, PartialEq, Debug)]
pub struct SourceHash {
    pub file: Text,
    pub sha256: Text,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Depth {
    Auto,
    One,
    Eight,
    ThirtyTwo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TexturePlace {
    pub slot: u16,
    /// Its rectangle on a shared sheet: x, y, w, h.
    pub rect: Option<[u16; 4]>,
}

#[derive(Clone, Debug)]
pub struct SurfaceTexture {
    pub id: Text,
    pub name: Text,
    pub source: TextureSource,
    pub depth: Depth,
    pub dither: bool,
    pub repeats: bool,
    pub place: Option<TexturePlace>,
    pub crop: Option<SourceCrop>,
    pub source_hash: Option<SourceHash>,
    /// The pictures of libraries that its picture is, or holds a part of, by which a prop placed again finds them.
    pub pictures: Option<Arc<Vec<LibraryPicture>>>,
    /// The library sheet it came as, for Update Props.
    pub from: Option<SheetFrom>,
    /// The strips and pieces marked on it. A sheet that Drydock draws has its strips in its recipe, which goes before these.
    pub trim: Option<Arc<super::surface_trim::TrimBands>>,
    /// The textures of the game's library its picture was made from (game_textures.rs). None for one with no pixels of theirs.
    pub game: Option<super::game_textures::GameIds>,
    /// Set when its source file couldn't be read.
    pub no_source: bool,
    pub extra: Extra,
}

/// Which sheet of a prop library a texture painted in layers came as.
#[derive(Clone, PartialEq, Debug)]
pub struct SheetFrom {
    /// The library's own id (`PropLibrary::id`), which it keeps where its key or path here doesn't.
    pub library: Text,
    /// The texture's id there.
    pub texture: Text,
    /// The stack's stamp when it came (texture/paint/stamp.rs `stack_stamp`): the same now means nobody changed it here.
    pub stamp: Text,
}

/// A part of a palette image of a library (or of the design a paste came from), and where it lies in a texture's picture.
#[derive(Clone, PartialEq, Debug)]
pub struct LibraryPicture {
    /// The SHA-256 of the image's PNG as that design stores it, lower-case hex.
    pub sha256: Text,
    /// The whole image's size.
    pub size: [u16; 2],
    /// The part of it, x, y, w, h, y down.
    pub rect: [u16; 4],
    /// Where that part starts in the texture's own picture.
    pub at: [u16; 2],
    /// Its size there, where the picture was made smaller here to save room; None: as large as in the image.
    pub to: Option<[u16; 2]>,
    /// The size of the picture that `at` and `to` are counted in, for a sheet painted in layers that grew since the part came (Add
    /// display): whatever its size is now, the part lies on that share of it. None: a sheet painted in layers is all of the part.
    pub sheet: Option<[u16; 2]>,
    /// Of a trim sheet: the strips as that design had them, less their looks. The faces that show the image were laid for these, so by
    /// them they are found again after the sheet's strips changed here (build/pictures.rs).
    pub strips: Option<Arc<super::surface_sheets::TrimRecipe>>,
}

impl LibraryPicture {
    /// The size of the part as it lies in the texture's own picture.
    pub fn laid(&self) -> [u16; 2] {
        self.to.unwrap_or([self.rect[2], self.rect[3]])
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OverlayMode {
    Follow,
    Never,
}

/// A part, or one state of a part that has states.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct MeshRef {
    pub part: PartId,
    pub state: Option<StateId>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PendingSeam {
    pub on_mesh: MeshRef,
    pub a: Vec3,
    pub b: Vec3,
    pub on: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UvLayer {
    Base,
    Effect,
}

#[derive(Clone, PartialEq, Debug)]
pub struct UvPin {
    pub on_mesh: MeshRef,
    pub at: Vec3,
    pub uv: [f64; 2],
    pub layer: UvLayer,
}

/// A face named by its corners.
#[derive(Clone, PartialEq, Debug)]
pub struct FaceOwn {
    pub on_mesh: MeshRef,
    pub at: Vec<Vec3>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct FaceDetail {
    pub face: FaceOwn,
    /// The weight is high, else low.
    pub high: bool,
}

/// The texture list and what the Surface workspace keeps with it. A list that is left out of the file when it is empty is
/// None when the companion has none.
#[derive(Clone, Default, Debug)]
pub struct SurfaceEntry {
    pub textures: Arc<Vec<SurfaceTexture>>,
    /// Slots Pack and the automatic repack never move.
    pub pins: Arc<Vec<u8>>,
    pub repeat_size: Option<f64>,
    pub seams: Option<Arc<Vec<PendingSeam>>>,
    pub uv_pins: Option<Arc<Vec<UvPin>>>,
    pub detail: Option<Arc<Vec<FaceDetail>>>,
    pub own_texels: Option<Arc<Vec<FaceOwn>>>,
    pub overlays: Option<Arc<IdMap<OverlayMode>>>,
    /// New source images an edit made, by file: the PNG as base64. Never written to the file.
    pub unsaved: Option<Arc<Rec<Arc<str>>>>,
    pub stacks: Option<Arc<Rec<Arc<PaintStack>>>>,
    pub colors: Option<Arc<Rec<[u8; 3]>>>,
    /// The stacks' pixels by layer file. In memory only.
    pub pixels: Option<Arc<Rec<Arc<Raster>>>>,
    /// The room light baked into corners, for Clear and for baking again (interior/room_light.rs).
    pub baked_light: Option<Arc<BakedLight>>,
    // Sheets (surface_sheets.rs).
    /// By Decal part: lettering and pictures on the hull.
    pub marks: Option<Arc<super::surface_sheets::Marks>>,
    /// By Decal part: the panel lines it is.
    pub lines: Option<Arc<super::surface_sheets::Lines>>,
    /// By name: the user's own screen styles.
    pub screen_styles: Option<Arc<Rec<super::surface_sheets::OwnScreenStyle>>>,
    /// By texture with a source file: in a file, the picture its slot had at the save. In an open design, only the pictures
    /// another program put there since (companion/shown.rs).
    pub shown: Option<Arc<Rec<Text>>>,
}

/// What the last bake of room light changed.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct BakedLight {
    pub parts: IdMap<Vec<BakedMesh>>,
    /// The rooms it set to Dim, with the light each had.
    pub dimmed: Vec<Dimmed>,
}

/// The corners of one mesh that a bake lit.
#[derive(Clone, PartialEq, Debug)]
pub struct BakedMesh {
    pub state: Option<StateId>,
    /// Baked with the fill for a room whose down isn't the ship's.
    pub turned: bool,
    /// Each corner's glow before and after, packed (companion/baked_light.rs `corners_of`).
    pub corners: Arc<str>,
}

/// `room` and its light area's group, or for a room with no record its Room part.
#[derive(Clone, PartialEq, Debug)]
pub struct Dimmed {
    pub room: Option<Text>,
    pub group: Text,
    pub part: Option<PartId>,
    pub light: InteriorLight,
}

/// 64 x 64 pixels, RGBA.
pub struct Tile {
    pub rev: Rev,
    pub px: [u8; TILE_BYTES],
    pub sha256: OnceLock<[u8; 32]>,
}
pub const TILE_BYTES: usize = 64 * 64 * 4;

pub struct Raster {
    pub rev: Rev,
    pub w: u32,
    pub h: u32,
    pub tiles: Arc<[Option<Arc<Tile>>]>,
}

impl std::fmt::Debug for Raster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Raster({} x {})", self.w, self.h)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Blend {
    Normal,
    Multiply,
    Screen,
    Overlay,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayerKind {
    Paint,
    Fill,
    Image,
    /// The three that are drawn from a recipe (surface_sheets.rs).
    Strips,
    Text,
    Screen,
}

#[derive(Clone, PartialEq, Debug)]
pub enum LayerColor {
    Name(Text),
    Rgba([u8; 4]),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Gradient {
    /// Radial, else linear.
    pub radial: bool,
    pub from: Vec3,
    pub to: Vec3,
    pub colors: [LayerColor; 2],
}

#[derive(Clone, PartialEq, Debug)]
pub enum LayerFill {
    Color(LayerColor),
    Gradient(Gradient),
}

#[derive(Clone, PartialEq, Debug)]
pub enum LayerMask {
    File { file: Text, sha256: Option<Text> },
    Faces(Vec<FaceOwn>),
    /// Worked out from the ship's shape (companion/shape_mask.rs).
    Shape(crate::companion::shape_mask::ShapeMask),
}

#[derive(Clone, Debug)]
pub struct PaintLayer {
    pub id: Text,
    pub name: Text,
    pub kind: LayerKind,
    pub visible: bool,
    pub opacity: f64,
    pub blend: Blend,
    pub mask: Option<LayerMask>,
    pub file: Option<Text>,
    pub sha256: Option<Text>,
    pub fill: Option<LayerFill>,
    /// There exactly when the kind is one of the three with a recipe, and then of that kind.
    pub recipe: Option<super::surface_sheets::Recipe>,
    pub extra: Extra,
}

#[derive(Clone, Debug)]
pub struct PaintStack {
    pub size: [u16; 2],
    /// Bottom first. Of an unknown stack, the ones this version could read.
    pub layers: Vec<PaintLayer>,
    pub committed: Option<Text>,
    pub planned_bytes: Option<f64>,
    /// Set when something in it can't be used here: the whole value as the file had it, which is what is written back.
    pub as_read: Option<Value>,
    pub extra: Extra,
}

// ------------------------------------------------------------------ the small ones

#[derive(Clone, Debug)]
pub struct SystemsEntry {
    /// 1 to 255.
    pub quality: u8,
    pub extra: Extra,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NewPartType {
    Hull,
    Mesh,
}

/// Entries read from a file that this version couldn't use, as the file had them: written back, never applied. A record
/// that is left out when it is empty is None then.
#[derive(Clone, Default, Debug)]
pub struct UnusedEntries {
    pub station_sets: Map,
    pub probes: Vec<Value>,
    pub references: Vec<Value>,
    pub symmetry: Map,
    pub links: Extra,
    pub sketches: Option<Vec<Value>>,
    pub part_names: Extra,
    pub hidden_faces: Extra,
    pub doors: Extra,
    pub cursor: Option<Value>,
    pub library: Extra,
    pub library_keys: Extra,
    pub library_value: Option<Value>,
    pub props: Option<UnusedProps>,
    pub props_keys: Extra,
    pub props_value: Option<Value>,
    pub surface: Option<Vec<Value>>,
    pub surface_keys: Extra,
    pub surface_value: Option<Value>,
    pub systems_value: Option<Value>,
    pub new_part_type_value: Option<Value>,
    pub rooms: Option<Arc<RoomsUnused>>,
    pub rooms_value: Option<Value>,
    pub groups: Extra,
    /// The `groups` of a file when it isn't an object.
    pub groups_value: Option<Value>,
    pub folding: Extra,
    pub folding_keys: Extra,
    /// The `folding` of a file when it couldn't be used whole.
    pub folding_value: Option<Value>,
    pub drawings: Extra,
    pub drawings_keys: Extra,
    /// The `drawings` of a file when they couldn't be used whole.
    pub drawings_value: Option<Value>,
    pub guide: Extra,
    /// The `guide` of a file when it isn't an object.
    pub guide_value: Option<Value>,
    pub ignored: Option<Vec<Value>>,
    /// The `ignored` of a file when it isn't a list.
    pub ignored_value: Option<Value>,
    pub frames: Map,
    pub firing_points: Extra,
    pub system_markers: Extra,
    pub system_markers_value: Option<Value>,
    pub mod_packs: Option<Vec<Value>>,
    pub mod_packs_value: Option<Value>,
}

/// Lightweight metadata reference to a mod or asset pack stored in companion JSON.
/// Binary pack bytes live only in the trailing `DRMODPK\x1a` chunk, never here.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ModPackRef {
    pub id: Text,
    pub version: Text,
    pub sha256: Text,
    pub url: Option<Text>,
}

#[derive(Clone, Default, Debug)]
pub struct UnusedProps {
    pub libraries: Extra,
    pub placed: Extra,
}

// ------------------------------------------------------------------ rooms

#[derive(Clone, Default, Debug)]
pub struct RoomsEntry {
    pub rooms: Rec<Arc<RoomRecord>>,
    pub links: Rec<Arc<RoomLink>>,
    /// The number the next key takes, above every key the entry has held. A whole number.
    pub next: f64,
    /// Who the ship is for; None: the game's default human.
    pub players: Option<Players>,
    pub extra: Extra,
}

/// Eye heights of the players a ship is for, in feet over the floor (interior/players.rs).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Players {
    pub eye_ft: f64,
    /// Of the largest, where some are larger.
    pub largest_eye_ft: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct RoomRecord {
    pub name: Text,
    /// Room to ship, a proper turn and a move.
    pub frame: Mat4,
    /// What the walls enclose, and where people can be.
    pub seen: Space,
    pub walked: Walked,
    pub surfaces: RoomSurfaces,
    /// The first area covers what the others don't.
    pub light: Vec<LightArea>,
    pub gravity: Vec<GravityArea>,
    pub crew: bool,
    pub access: u8,
    pub sight: bool,
    pub corridor: bool,
    /// The rooms cut out of this one.
    pub inside: Vec<Text>,
    pub belongs: Belongs,
    pub open_edges: Vec<Text>,
    pub note: Option<RoomNote>,
    pub uses: Vec<RoomUse>,
    pub parts: Vec<OwnedPart>,
    pub crawl: bool,
    pub extra: Extra,
}

/// Which of a room's surfaces are plain; the others are none.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RoomSurfaces {
    pub floor: bool,
    pub walls: bool,
    pub ceiling: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Belongs {
    pub add: Vec<PartId>,
    pub remove: Vec<PartId>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RoomNote {
    pub text: Text,
    pub pictures: Vec<Text>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RoomUse {
    pub part: PartId,
    pub to: PartId,
    pub at: Mat4,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Space {
    Pieces(Vec<Piece>),
    Run(Run),
    /// A model as it is.
    Parts(Vec<PartId>),
    /// The hull's own inside; it can't move. `at` is a place inside it, in the room's frame.
    Hull { ids: Vec<PartId>, at: Vec3 },
    Fit { of: Vec<PartId>, options: FitOptions, pieces: Vec<Piece> },
    /// All of the inside of closed hull parts, moved in from them. It is worked out from the parts as they are without Drydock's holes (interior/filled.rs), and is where people
    /// can be in a room that is seen as the hull's own inside.
    Filled { of: Vec<PartId>, inset_ft: f64 },
    /// Points, lines and areas that stay open to change. The net is in the room's frame, its areas facing into the room (interior/body_room.rs).
    Body(Arc<super::body::BodyDrawing>),
}

/// Where people can be: the seen space, another, or nowhere (a look-only room).
#[derive(Clone, PartialEq, Debug)]
pub enum Walked {
    Seen,
    Space(Box<Space>),
    Nowhere,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Piece {
    pub id: Text,
    pub outline: Vec<Corner>,
    pub floor: Slope,
    pub ceiling: Ceiling,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Corner {
    pub at: [f64; 2],
    pub bulge: Option<f64>,
}

/// z + x·X + y·Y.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Slope {
    pub z: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ceiling {
    Slope(Slope),
    Dome { z: f64, rise: f64 },
}

/// A corridor's path.
#[derive(Clone, PartialEq, Debug)]
pub struct Run {
    pub start: Vec3,
    pub legs: Vec<Leg>,
    pub closed: bool,
    pub width: f64,
    pub height: f64,
    pub down: Option<GravityDown>,
    /// How it is shaped across its way, when it isn't a box.
    pub shape: Option<Arc<RunShape>>,
}

/// A corridor's cross-sections, as a form's (drawings.rs): the corners all of them share, and where each has them.
#[derive(Clone, PartialEq, Debug)]
pub struct RunShape {
    pub corners: Vec<Text>,
    /// The other half is the mirror image.
    pub half: bool,
    /// A curve through all sections that never bulges past two neighbors; else straight from one to the next.
    pub smooth: bool,
    /// One or more, each at or after the one before. Before the first and after the last the shape stays as it is there.
    pub sections: Vec<RunSection>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct RunSection {
    pub id: Text,
    /// Its share of the way along, 0 to 1.
    pub at: f64,
    /// For each corner how far it is to the right of the middle, looking the way on, in the corridor's widths, and over the floor, in its heights.
    pub places: Vec<Vec2>,
    /// A radius for each corner, in heights; 0 for a sharp one.
    pub radii: Vec<f64>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Leg {
    pub id: Text,
    pub to: Vec3,
    pub bulge: Option<f64>,
    pub jog: bool,
    /// A straight leg that leans: the way its two ends face in plan, of length 1. Its section stands square to that all along, so the leg
    /// meets a door or the next leg flush, and is as wide across the way it goes as the width times the cosine between the two.
    pub facing: Option<Vec2>,
    pub roll: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InteriorLight {
    Bright,
    Dim,
    Dark,
}

/// `pieces` None: every piece.
#[derive(Clone, PartialEq, Debug)]
pub struct LightArea {
    pub group: Text,
    pub light: InteriorLight,
    pub sunlit: bool,
    pub pieces: Option<Vec<Text>>,
    /// A Dim-room fix (interior/dim_fixes.rs): an area with no pieces, whose walked space is the fix's own.
    pub fix: Option<LightFix>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LightFixKind {
    /// The glass turned into the room, in a group whose light a sealed walked space out of reach carries.
    Window,
    /// The places of some seats and the last stretch of path to them.
    Seat,
}

#[derive(Clone, PartialEq, Debug)]
pub struct LightFix {
    pub kind: LightFixKind,
    /// The window, or the stations of the seats.
    pub of: Vec<PartId>,
    /// Its walked space, in the room's frame.
    pub boxes: Vec<FixBox>,
    /// The parts that joined its group, for the way back.
    pub regrouped: Vec<Regrouped>,
    pub glass: Option<FixGlass>,
}

/// A box about the origin of `at`, `size` along its axes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FixBox {
    pub at: Mat4,
    pub size: Vec3,
}

/// A part, and the group it had; None for one that had none.
#[derive(Clone, PartialEq, Debug)]
pub struct Regrouped {
    pub part: PartId,
    pub group: Option<Text>,
}

/// The part that took a window's inner faces, and their places in the window as it was. Where the fix is only described, as in what a design
/// keeps of a saved room, the window is whole and `part` is the window itself.
#[derive(Clone, PartialEq, Debug)]
pub struct FixGlass {
    pub part: PartId,
    pub faces: Vec<u32>,
}

impl LightFix {
    /// Every part it names.
    pub fn parts(&self) -> impl Iterator<Item = PartId> + '_ {
        self.of.iter().copied().chain(self.regrouped.iter().map(|r| r.part)).chain(self.glass.as_ref().map(|g| g.part))
    }

    /// The same with other parts in the place of its own, those left out for which `to` gives none; None when nothing of what it is about is left.
    pub fn through(&self, to: &dyn Fn(PartId) -> Option<PartId>) -> Option<LightFix> {
        let of: Vec<PartId> = self.of.iter().filter_map(|id| to(*id)).collect();
        // Each seat has its box, so the box goes with it.
        let boxes = if self.boxes.len() == self.of.len() { self.of.iter().zip(&self.boxes).filter(|x| to(*x.0).is_some()).map(|x| *x.1).collect() } else { self.boxes.clone() };
        let regrouped = self.regrouped.iter().filter_map(|r| Some(Regrouped { part: to(r.part)?, group: r.group.clone() })).collect();
        let glass = self.glass.as_ref().and_then(|g| Some(FixGlass { part: to(g.part)?, faces: g.faces.clone() }));
        (!of.is_empty()).then(|| LightFix { kind: self.kind, of, boxes, regrouped, glass })
    }

    /// Without the parts of `gone`. One that is about nothing any more stays, for its room to take away when it is made again.
    pub fn without(&self, gone: &dyn Fn(PartId) -> bool) -> LightFix {
        let keep = |id: PartId| (!gone(id)).then_some(id);
        self.through(&keep).unwrap_or_else(|| LightFix { of: vec![], regrouped: self.regrouped.iter().filter(|r| !gone(r.part)).cloned().collect(), glass: self.glass.clone().filter(|g| !gone(g.part)), ..self.clone() })
    }

    /// In a frame that `m` takes its own to.
    pub fn moved(&self, m: &Mat4) -> LightFix {
        LightFix { boxes: self.boxes.iter().map(|b| FixBox { at: crate::model::mat4::multiply(m, &b.at), ..*b }).collect(), ..self.clone() }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct GravityArea {
    /// On, else none.
    pub on: bool,
    pub down: GravityDown,
    /// The middle is weightless, else nobody is there.
    pub weightless: bool,
    pub pieces: Option<Vec<Text>>,
    pub turn_deg: Option<f64>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum GravityDown {
    Flat { dir: Vec3 },
    Point { at: Vec3, inward: bool },
    Line { at: Vec3, along: Vec3, inward: bool },
    Floor,
    Curve { frame: Mat4, path: Vec<Corner>, closed: bool, inward: bool },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FitOptions {
    pub headroom_ft: f64,
    pub max_slope_deg: f64,
    pub inset_ft: f64,
    pub floor_ft: f64,
    pub side_ft: f64,
    pub max_faces: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RoomLinkKind {
    Door,
    Opening,
    Window,
    Lift,
    Ladder,
    Stairs,
    Slope,
    Entrance,
}

#[derive(Clone, Debug)]
pub struct RoomLink {
    pub kind: RoomLinkKind,
    pub ends: Vec<LinkEnd>,
    pub outline: Vec<Corner>,
    pub part: Option<PartId>,
    pub planned: bool,
    pub gap: Option<Gap>,
    pub crew: bool,
    pub parts: Vec<OwnedPart>,
    pub extra: Extra,
}

#[derive(Clone, PartialEq, Debug)]
pub enum LinkEnd {
    Room { room: Text, at: Mat4, on: Option<LinkOn> },
    Outside { at: Mat4 },
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct LinkOn {
    pub piece: Option<Text>,
    pub edge: Option<f64>,
    pub leg: Option<Text>,
    pub t: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Gap {
    pub why: GapReason,
    pub at: Vec3,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GapReason {
    FarEndGone,
    NotACorridor,
    Edited,
    NoWall,
    Height,
    TooShort,
    TurnsBack,
    TooNarrow,
    ThroughRoom,
    ThroughHull,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OwnedJob {
    Walked,
    Surfaces,
    Light,
    Edge,
    Sight,
    Solid,
    Doorway,
    Path,
    Lining,
    Steps,
    Use,
    Aboard,
}

/// Flat areas, each a list of loops, each loop x, y, z in thousandths of a foot, in the owner's frame.
pub type Written = Vec<Vec<Vec<f64>>>;

#[derive(Clone, PartialEq, Debug)]
pub struct OwnedPart {
    /// None for one the user deleted.
    pub part: Option<PartId>,
    pub job: OwnedJob,
    pub key: Text,
    /// The user's, else Drydock's.
    pub users: bool,
    pub written: Option<Arc<Written>>,
    pub settings: Text,
    pub surfaces: Option<Arc<Vec<SurfaceMark>>>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct SurfaceMark {
    pub key: Text,
    pub users: bool,
    pub written: Arc<Written>,
    pub looks: Text,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RoomBox {
    pub min: Vec3,
    pub max: Vec3,
}

/// The rooms records kept aside because they had the wrong shape, as read, by key.
#[derive(Clone, Default, Debug)]
pub struct RoomsUnused {
    pub rooms: Extra,
    pub links: Extra,
}

