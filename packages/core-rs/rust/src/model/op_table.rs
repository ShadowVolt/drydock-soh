// SPDX-License-Identifier: MIT
//! Every op an edit can be, one row each: its name, its arguments, what kind of edit it is, and the unit of the port that
//! brings it (api/index.ts EDITS, EDIT_SIGNATURES and COMPANION_SIGNATURES; build/hull/overlay-follow.ts HULL_SHAPE_OPS;
//! companion/links.ts WHOLE_MOVE_OPS).
//!
//! The rows are all here already, in the TypeScript core's order. The types of an op's arguments are the fields of its struct, in the
//! module its maker is in (OUTLINE.md, "An op"). **To bring one,** a module gives its maker with
//! `makers.add("deletePart", |a, _| ...)` in its own `register`, and adds that to `MODULES`. The maker gets arguments that
//! passed the row's checks. A row without a maker refuses by name. Kinds a later unit needs are more bits of `Kinds`;
//! the lists of ops still kept elsewhere become such bits with Task 4D.

use crate::format::errors::SohError;
use crate::model::args::Args;
use crate::model::edit::{Budget, Op};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// How an argument is checked before its op sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArgKind {
    Part,
    Id,
    Ids,
    Matrix,
    Faces,
    Object,
    Whole,
    Number,
    Text,
    TypeName,
    FaceIndices,
    Any,
}
use ArgKind::*;

pub struct Arg {
    pub name: &'static str,
    pub kind: ArgKind,
    /// It may be left out, or null.
    pub optional: bool,
}

/// What a row says of its op, a bit each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Kinds(u8);

const PLAIN: Kinds = Kinds(0);
/// The op can move the hull's points, so the overlays over them follow in the same step.
const FOLLOWS: Kinds = Kinds(1);
/// It moves parts whole: their placements follow them, and it changes no shape in place.
const MOVES_WHOLE: Kinds = Kinds(2);

impl Kinds {
    const fn and(self, o: Kinds) -> Kinds {
        Kinds(self.0 | o.0)
    }
}

/// Which of the two a row is, for the words of its refusals: an op of the design, or one that changes the companion alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Design,
    Companion,
}

pub struct OpRow {
    pub name: &'static str,
    pub side: Side,
    pub args: &'static [Arg],
    pub kinds: Kinds,
    /// The unit that ports it.
    unit: &'static str,
}

impl OpRow {
    pub fn follows(&self) -> bool {
        self.kinds.0 & FOLLOWS.0 != 0
    }

    pub fn moves_whole(&self) -> bool {
        self.kinds.0 & MOVES_WHOLE.0 != 0
    }

    /// The op's signature, as a refusal shows it: "addRoom(spec, opts?)".
    pub fn signature(&self) -> String {
        let args: Vec<String> = self.args.iter().map(|a| format!("{}{}", a.name, if a.optional { "?" } else { "" })).collect();
        format!("{}({})", self.name, args.join(", "))
    }
}

const fn arg(name: &'static str, kind: ArgKind) -> Arg {
    Arg { name, kind, optional: false }
}
const fn opt(name: &'static str, kind: ArgKind) -> Arg {
    Arg { name, kind, optional: true }
}
const fn edit(name: &'static str, args: &'static [Arg], kinds: Kinds, unit: &'static str) -> OpRow {
    OpRow { name, side: Side::Design, args, kinds, unit }
}
const fn record(name: &'static str, args: &'static [Arg], unit: &'static str) -> OpRow {
    OpRow { name, side: Side::Companion, args, kinds: PLAIN, unit }
}

/// Makes an op of its arguments.
pub type Maker = fn(&mut Args, &mut Budget) -> Result<Arc<dyn Op>, SohError>;

/// The ports of the ops so far, by name.
#[derive(Default)]
pub struct Makers(HashMap<&'static str, (Maker, bool)>);

impl Makers {
    /// Adds an op's maker. A name the table lacks, or one given twice, is a bug to find at once.
    pub fn add(&mut self, name: &'static str, f: Maker) {
        self.put(name, f, true);
    }

    /// The same for an op whose code still refuses by name. It becomes `add` when the op is ported.
    pub fn outlined(&mut self, name: &'static str, f: Maker) {
        self.put(name, f, false);
    }

    /// The same for an edit the TypeScript core never had (interior/): there is nothing to compare it with, so the harness
    /// leaves it out, ported or not.
    pub fn own(&mut self, name: &'static str, f: Maker) {
        self.put(name, f, false);
    }

    fn put(&mut self, name: &'static str, f: Maker, ported: bool) {
        assert!(find(name).is_some(), "no op is named {name}");
        assert!(self.0.insert(name, (f, ported)).is_none(), "the op {name} has two makers");
    }
}

pub fn maker(row: &OpRow) -> Result<Maker, SohError> {
    made(row).map(|m| m.0)
}

/// A row's maker, and whether its op is ported.
fn made(row: &OpRow) -> Result<(Maker, bool), SohError> {
    static MAKERS: OnceLock<Makers> = OnceLock::new();
    let all = MAKERS.get_or_init(|| {
        let mut m = Makers::default();
        crate::planned::MODULES.iter().for_each(|f| f(&mut m));
        m
    });
    all.0.get(row.name).copied().ok_or_else(|| not_ported(row.unit, row.name))
}

/// The refusal of a call into a unit that isn't ported yet.
pub fn not_ported(unit: &str, name: &str) -> SohError {
    SohError { kind: NOT_PORTED, ..SohError::new(format!("not ported: {unit} {name}")) }
}
pub const NOT_PORTED: &str = "NotPorted";

/// Every op a caller can send, in the table's order: the ported ones and the interior's own.
pub fn offered() -> impl Iterator<Item = &'static OpRow> {
    ROWS.iter().filter(|r| made(r).is_ok())
}

/// The ops that are ported, in the table's order: those the harness compares.
pub fn ported() -> impl Iterator<Item = &'static OpRow> {
    ROWS.iter().filter(|r| made(r).is_ok_and(|m| m.1))
}

/// The row of a name.
pub fn find(name: &str) -> Option<&'static OpRow> {
    static BY_NAME: OnceLock<HashMap<&'static str, &'static OpRow>> = OnceLock::new();
    BY_NAME.get_or_init(|| ROWS.iter().map(|r| (r.name, r)).collect()).get(name).copied()
}

/// The names of one side's ops, in order, as a refusal lists them.
pub fn names(side: Side) -> String {
    ROWS.iter().filter(|r| r.side == side).map(|r| r.name).collect::<Vec<_>>().join(", ")
}

pub static ROWS: &[OpRow] = &[
    edit("addPart", &[arg("part", Part)], PLAIN, "1B-2"),
    edit("deletePart", &[arg("id", Id)], FOLLOWS, "1B-2"),
    edit("duplicatePart", &[arg("id", Id), opt("matrix", Matrix)], PLAIN, "1B-2"),
    edit("duplicateLinked", &[arg("id", Id), opt("matrix", Matrix)], PLAIN, "1C-2"),
    edit("transformParts", &[arg("ids", Ids), arg("matrix", Matrix)], FOLLOWS.and(MOVES_WHOLE), ""),
    edit("transformDesign", &[arg("matrix", Matrix)], FOLLOWS.and(MOVES_WHOLE), ""),
    edit("moveTurretPiece", &[arg("id", Id), arg("piece", Any), arg("matrix", Matrix)], FOLLOWS, "4C-4"),
    edit("setPartSettings", &[arg("id", Id), arg("values", Object)], PLAIN, "1B-2"),
    edit("setPartState", &[arg("id", Id), arg("state", Whole)], PLAIN, "1B-2"),
    edit("setPartFlags", &[arg("ids", Ids), arg("flags", Object)], PLAIN, "1B-2"),
    edit("setPathEnds", &[arg("id", Id), arg("ends", Any)], PLAIN, "1B-2"),
    edit("setOperatorPlace", &[arg("id", Id), arg("place", Object)], PLAIN, "4C-2"),
    edit("setFaceAttributes", &[arg("id", Id), arg("faces", FaceIndices), arg("patch", Object), opt("opts", Object)], PLAIN, "1B-2"),
    edit("replaceGeometry", &[arg("id", Id), arg("faces", Faces), opt("opts", Object)], FOLLOWS, "1B-2"),
    edit("smoothParts", &[arg("ids", Ids), opt("opts", Object)], FOLLOWS, "4C-1"),
    edit("flattenParts", &[arg("ids", Ids), opt("opts", Object)], FOLLOWS, "4C-1"),
    edit("projectPartUV", &[arg("ids", Ids), arg("mode", Text), arg("grid", Matrix), opt("opts", Object)], PLAIN, "4C-4"),
    edit("importMesh", &[arg("data", Any), arg("opts", Object)], PLAIN, "5C"),
    edit("setDesignProperties", &[arg("patch", Object)], PLAIN, "1B-2"),
    edit("setPaletteSlot", &[arg("index", Whole), arg("slot", Object)], PLAIN, "1B-2"),
    edit("addTexture", &[arg("source", Object), opt("opts", Object)], PLAIN, "5A"),
    edit("renameTexture", &[arg("id", Text), arg("name", Text)], PLAIN, "5A"),
    edit("setTextureKind", &[arg("id", Text), arg("repeats", Any)], PLAIN, "5A"),
    edit("applyTexture", &[arg("faces", Any), arg("texture", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("packPalette", &[opt("opts", Object)], PLAIN, "5A"),
    edit("clearSlots", &[arg("offers", Any)], PLAIN, "room"),
    edit("moveSlot", &[arg("from", Whole), arg("to", Whole)], PLAIN, "5A"),
    edit("mergeSlots", &[arg("from", Whole), arg("into", Whole), opt("opts", Object)], PLAIN, "5A"),
    edit("freeSlot", &[arg("slot", Whole), opt("opts", Object)], PLAIN, "5A"),
    edit("pinSlot", &[arg("slot", Whole), arg("on", Any)], PLAIN, "5A"),
    edit("replaceTextureImage", &[arg("target", Any), arg("png", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("startStack", &[arg("texture", Text), opt("opts", Object)], PLAIN, "5A"),
    edit("addLayer", &[arg("texture", Text), arg("layer", Object)], PLAIN, "5A"),
    edit("setLayer", &[arg("texture", Text), arg("layer", Text), arg("patch", Object)], PLAIN, "5A"),
    edit("removeLayer", &[arg("texture", Text), arg("layer", Text)], PLAIN, "5A"),
    edit("moveLayer", &[arg("texture", Text), arg("layer", Text), arg("to", Whole)], PLAIN, "5A"),
    edit("resizeStack", &[arg("texture", Text), arg("size", Any)], PLAIN, "5A"),
    edit("setLayerImage", &[arg("texture", Text), arg("layer", Text), arg("png", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("commitTexture", &[arg("texture", Text), opt("opts", Object)], PLAIN, "5A"),
    edit("commitTextures", &[], PLAIN, "5A"),
    edit("unwrap", &[arg("faces", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("markSeams", &[arg("target", Any), arg("on", Any)], PLAIN, "5A"),
    edit("seamsFromAngle", &[arg("faces", Any), opt("deg", Number)], PLAIN, "5A"),
    edit("clearPendingSeams", &[arg("faces", Any)], PLAIN, "5A"),
    edit("pinUVs", &[arg("target", Any), arg("on", Any), opt("layer", Text), opt("opts", Object)], PLAIN, "5A"),
    edit("packIslands", &[arg("target", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("stitchUVs", &[arg("target", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("weldUVs", &[arg("target", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("flipUVs", &[arg("target", Any), arg("axis", Text), opt("opts", Object)], PLAIN, "5A"),
    edit("alignUVs", &[arg("target", Any), arg("axis", Text), opt("opts", Object)], PLAIN, "5A"),
    edit("snapUVsToTexel", &[arg("target", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("projectUV", &[arg("faces", Any), arg("projection", Object), opt("opts", Object)], PLAIN, "5A"),
    edit("stripUV", &[arg("faces", Any), arg("strip", Object), opt("opts", Object)], PLAIN, "5A"),
    edit("setDetail", &[arg("faces", Any), arg("weight", Text)], PLAIN, "5A"),
    edit("setOverlay", &[arg("part", Id), arg("mode", Text)], PLAIN, "1C-2"),
    edit("setOwnTexels", &[arg("faces", Any), arg("own", Any)], PLAIN, "5A"),
    edit("atlasTextures", &[arg("target", Any), opt("opts", Object)], PLAIN, "5A"),
    edit("makeDoorFromPart", &[arg("id", Id), opt("opts", Object)], FOLLOWS, "1B-2"),
    edit("makeWindowFromPart", &[arg("part", Id), opt("opts", Object)], FOLLOWS, "canopy"),
    edit("setCanopyWindow", &[arg("part", Id), arg("opts", Object)], FOLLOWS, "canopy"),
    edit("wrapHull", &[opt("rooms", Any), opt("opts", Object)], PLAIN, "wrap hull"),
    edit("makeDoor", &[arg("ids", Ids), opt("opts", Object)], FOLLOWS, "4C-3"),
    edit("addDoor", &[arg("faces", Faces), opt("opts", Object)], PLAIN, "1B-2"),
    edit("addLandingGear", &[arg("faces", Faces), opt("opts", Object)], PLAIN, "1B-2"),
    edit("addPartOfType", &[arg("type", TypeName), arg("geom", Object), opt("settings", Object), opt("opts", Object)], PLAIN, "4C-1"),
    edit("addScreenPlate", &[arg("screen", Object), arg("opts", Object)], PLAIN, "4C-4"),
    edit("addRoom", &[arg("spec", Object), opt("opts", Object)], PLAIN, "4C-2"),
    edit("addBarrierBox", &[arg("min", Any), arg("max", Any), opt("opts", Object)], PLAIN, "4C-1"),
    edit("generateRoomVoid", &[arg("roomId", Id)], PLAIN, "4C-2"),
    edit("editRoom", &[arg("roomId", Id), arg("spec", Object)], FOLLOWS, "4C-2"),
    edit("deleteRoom", &[arg("roomId", Id)], FOLLOWS, "4C-2"),
    edit("addLift", &[arg("spec", Object), opt("opts", Object)], PLAIN, "4C-3"),
    edit("setLiftStops", &[arg("liftId", Id), arg("stops", Any)], PLAIN, "4C-3"),
    edit("addDoorBetween", &[arg("roomA", Id), arg("roomB", Id), arg("at", Object), opt("opts", Object)], FOLLOWS, "4C-3"),
    edit("addBoardingRamp", &[arg("hatch", Id), arg("spec", Object)], PLAIN, "4C-3"),
    edit("addRampPath", &[arg("hatch", Id), arg("spec", Object)], PLAIN, "4C-3"),
    edit("addWindow", &[arg("where", Object), arg("at", Object), opt("opts", Object)], FOLLOWS, "4C-4"),
    edit("addWindscreen", &[arg("where", Object), arg("at", Object), opt("opts", Object)], FOLLOWS, "4C-4"),
    edit("generateWalkPaths", &[opt("opts", Object)], PLAIN, "4C-3"),
    edit("repair", &[arg("repairId", Text), arg("problem", Object)], PLAIN, "4C-6"),
    edit("placeKit", &[arg("library", Any), arg("placements", Any), opt("game", Text)], PLAIN, "4C-5"),
    edit("placeProps", &[arg("lib", Any), arg("placements", Any), opt("linked", Any)], PLAIN, "4C-5"),
    edit("revertPropOverrides", &[arg("target", Object)], FOLLOWS, "4C-5"),
    edit("updateProps", &[arg("libs", Any), opt("only", Any)], FOLLOWS, "4C-5"),
    edit("duplicatePlacedProps", &[arg("placed", Any), arg("matrix", Matrix)], PLAIN, "4C-5"),
    edit("pasteParts", &[arg("clip", Any), arg("matrix", Matrix), opt("game", Text), opt("sheets", Text)], PLAIN, "4C-5"),
    edit("scaleShip", &[arg("s", Number)], FOLLOWS.and(MOVES_WHOLE), "4C-1"),
    edit("setVolumes", &[arg("set", Any), opt("opts", Object)], PLAIN, "4C-6"),
    edit("fitVolumes", &[], PLAIN, "4C-6"),
    edit("setModule", &[arg("slot", Text), arg("cid", Whole)], PLAIN, "4C-6"),
    edit("setPartModule", &[arg("id", Id), arg("cid", Whole)], PLAIN, "4C-5"),
    edit("setStationPads", &[arg("part", Id), arg("pads", Any)], PLAIN, ""),
    edit("setFiringPoint", &[arg("station", Id), arg("to", Any)], PLAIN, ""),
    edit("autoUV", &[arg("faces", Any), arg("opts", Object)], PLAIN, "5A"),
    edit("transformUV", &[arg("faces", Any), arg("t", Object)], PLAIN, "5A"),
    edit("splitLengthwise", &[arg("faces", Any), opt("opts", Object)], FOLLOWS, "4A-1"),
    edit("setUVs", &[arg("face", Object), arg("uvs", Any)], PLAIN, "5A"),
    edit("atlasUV", &[arg("faces", Any), arg("opts", Object)], PLAIN, "5A"),
    edit("setEffectUV", &[arg("faces", Any), arg("mode", Text)], PLAIN, "5A"),
    edit("applyLook", &[arg("faces", Any), arg("look", Text)], PLAIN, "5A"),
    edit("setFinish", &[arg("faces", Any), arg("patch", Object)], PLAIN, "5A"),
    edit("setCornerGlow", &[arg("faces", Any), arg("glow", Any), opt("at", Any)], PLAIN, "5A"),
    edit("setEffectIntensity", &[arg("faces", Any), arg("value", Any), opt("at", Any)], PLAIN, "5A"),
    edit("tieToSystem", &[arg("faces", Any), arg("system", Any), opt("opts", Object)], PLAIN, "4C-2"),
    edit("addSectionLoft", &[arg("spec", Object), opt("opts", Object)], FOLLOWS, "4A-3"),
    // Forms that keep their cross-sections (build/hull/forms.rs), and what stands on them (build/hull/bodies.rs).
    edit("addForm", &[arg("shape", Object), opt("opts", Object)], PLAIN, ""),
    edit("setForm", &[arg("part", Id), arg("shape", Object), opt("opts", Object)], FOLLOWS, ""),
    edit("redraw", &[arg("part", Id)], FOLLOWS, ""),
    edit("setStandsOn", &[arg("part", Id), opt("on", Any)], PLAIN, ""),
    // On both sides of the ship (build/hull/both_sides.rs).
    edit("setBothSides", &[arg("part", Id), arg("on", Any)], PLAIN, ""),
    // Bodies that keep their points, lines and areas (build/body). What a line or an area is changes where the skin lies.
    edit("addBody", &[arg("shape", Object), opt("opts", Object)], PLAIN, ""),
    edit("setPrimitive", &[arg("part", Id), arg("primitive", Object)], FOLLOWS, "set primitive"),
    edit("convertToForm", &[arg("part", Id), opt("opts", Object)], FOLLOWS, "convert to loft"),
    edit("setPoints", &[arg("part", Id), arg("points", Object), arg("to", Object)], FOLLOWS, ""),
    edit("setLines", &[arg("part", Id), arg("lines", Object), arg("to", Object)], FOLLOWS, ""),
    edit("setAreas", &[arg("part", Id), arg("areas", Object), arg("to", Object)], FOLLOWS, ""),
    edit("setBody", &[arg("part", Id), arg("to", Object)], PLAIN, ""),
    edit("setCutter", &[arg("part", Id), arg("step", Whole), opt("shape", Any)], FOLLOWS, ""),
    edit("slicePart", &[arg("id", Id), arg("plane", Object), opt("opts", Object)], FOLLOWS, "4A-1"),
    edit("cutPart", &[arg("id", Id), arg("cutter", Object), arg("opts", Object)], FOLLOWS, "4A-1"),
    edit("addPlates", &[arg("host", Id), arg("plates", Any), opt("opts", Object)], FOLLOWS, "4A-3"),
    edit("loopCut", &[arg("id", Id), arg("edge", Object), opt("opts", Object)], FOLLOWS, "4A-2"),
    edit("pushPull", &[arg("id", Id), arg("region", Object), arg("opts", Object)], FOLLOWS, "4A-2"),
    edit("inset", &[arg("id", Id), arg("region", Object), arg("opts", Object)], FOLLOWS, "4A-2"),
    edit("subdivideParts", &[arg("ids", Ids), opt("opts", Object)], FOLLOWS, "4B-3"),
    edit("bevelEdges", &[arg("id", Id), arg("edges", Object), arg("opts", Object)], FOLLOWS, "4B-2"),
    edit("filletParts", &[arg("a", Id), arg("b", Id), arg("opts", Object)], FOLLOWS, "4B-1"),
    edit("symmetrizePart", &[arg("id", Id), arg("sym", Object)], FOLLOWS, "4B-3"),
    edit("arrayPart", &[arg("id", Id), arg("spec", Object), opt("opts", Object)], PLAIN, "4A-3"),
    edit("bridge", &[arg("id", Id), arg("endA", Object), arg("endB", Object), opt("opts", Object)], FOLLOWS, "4A-3"),
    edit("deformPart", &[arg("id", Id), arg("deform", Object), arg("range", Object)], FOLLOWS, "4B-3"),
    edit("decimateParts", &[arg("ids", Ids), arg("opts", Object)], FOLLOWS, "4B-3"),
    edit("shellPart", &[arg("id", Id), arg("opts", Object)], FOLLOWS, "4A-2"),
    edit("moveElements", &[arg("id", Id), arg("elements", Object), arg("matrix", Matrix), opt("opts", Object)], FOLLOWS, "4B-3"),
    edit("mergePoints", &[arg("id", Id), arg("elements", Object), arg("opts", Object)], FOLLOWS, "4A-2"),
    edit("mergeByDistance", &[arg("id", Id), arg("opts", Object)], FOLLOWS, "4A-2"),
    edit("dissolve", &[arg("id", Id), arg("elements", Object), opt("opts", Object)], FOLLOWS, "4A-2"),
    edit("deleteElements", &[arg("id", Id), arg("elements", Object), opt("opts", Object)], FOLLOWS, "4A-2"),
    edit("extrudeEdges", &[arg("id", Id), arg("elements", Object), arg("opts", Object)], FOLLOWS, "4A-2"),
    // Faces (build/hull/join_faces.rs): which stored faces are one face, and nothing the file has.
    edit("joinFaces", &[arg("id", Id), arg("elements", Object), opt("opts", Object)], PLAIN, "faces"),
    edit("joinFlatFaces", &[arg("ids", Ids), opt("opts", Object)], PLAIN, "faces"),
    // Detail tools (build/hull/DETAIL.md). The knife moves no point, so nothing follows.
    edit("slideElements", &[arg("id", Id), arg("elements", Object), arg("opts", Object)], FOLLOWS, "detail tools"),
    edit("knifeCut", &[arg("id", Id), arg("cut", Object)], PLAIN, "detail tools"),
    edit("conformToSurface", &[arg("part", Id), arg("target", Id), opt("opts", Object)], FOLLOWS, "defiant"),
    edit("joinParts", &[arg("into", Id), arg("ids", Ids)], FOLLOWS, "4B-3"),
    edit("separateParts", &[arg("id", Id), arg("how", Object)], FOLLOWS, "4B-3"),
    edit("withSymmetry", &[arg("links", Any), arg("edits", Any)], FOLLOWS, "4B-3"),
    edit("withLinked", &[arg("groups", Any), arg("edits", Any)], FOLLOWS, "4B-3"),
    // The interior's (interior/). They are all edits of a design, those that change the record alone too: the companion's own
    // edits are the TypeScript core's 24.
    edit("makeRoom", &[arg("shape", Object), opt("opts", Object)], PLAIN, "interior 1"),
    edit("reshapeRoom", &[arg("room", Any), arg("shape", Object), opt("opts", Object)], FOLLOWS, "interior 1"),
    edit("setRoom", &[arg("room", Any), arg("patch", Object)], PLAIN, "interior 1"),
    edit("removeRoom", &[arg("room", Any), opt("opts", Object)], FOLLOWS, "interior 1"),
    edit("letDrydockKeep", &[arg("owner", Text), arg("job", Text), arg("key", Text)], PLAIN, "interior 1"),
    edit("setRoomEdge", &[arg("room", Any), arg("edge", Text), arg("open", Any)], PLAIN, "interior 1"),
    edit("setPlayers", &[arg("players", Object)], PLAIN, "interior 1"),
    edit("refitWalked", &[arg("room", Any)], PLAIN, "interior 1"),
    edit("fitRoomToWalked", &[arg("room", Any)], PLAIN, "interior 1"),
    edit("regenerateInnerWalls", &[arg("room", Any), opt("opts", Object)], FOLLOWS, "interior 1"),
    edit("detachRoomPart", &[arg("room", Any), arg("part", Id)], PLAIN, "interior 1"),
    edit("setPartRoom", &[arg("ids", Ids), opt("room", Any)], FOLLOWS, "interior 1"),
    edit("syncRoomGroups", &[arg("room", Any)], FOLLOWS, "interior 1"),
    edit("moveRooms", &[arg("rooms", Any), arg("matrix", Any)], FOLLOWS, "interior 3"),
    edit("resizeRoom", &[arg("room", Any), arg("side", Text), arg("byFt", Number), opt("opts", Object)], FOLLOWS, "interior 3"),
    edit("moveWalls", &[arg("moves", Any), opt("opts", Object)], FOLLOWS, ""),
    edit("scaleRoom", &[arg("room", Any), arg("by", Any), opt("opts", Object)], FOLLOWS, "interior 3"),
    edit("splitRoom", &[arg("room", Any), arg("cut", Any)], PLAIN, "interior 3"),
    edit("mergeRooms", &[arg("rooms", Any), opt("name", Text)], PLAIN, "interior 3"),
    edit("pairRooms", &[arg("a", Any), arg("b", Any)], PLAIN, ""),
    edit("unpairRooms", &[arg("room", Any)], PLAIN, ""),
    edit("keepInside", &[arg("inner", Any), opt("outer", Any)], PLAIN, "interior 3"),
    edit("adoptRoom", &[arg("parts", Ids), opt("opts", Object)], PLAIN, "interior 3"),
    edit("addCorridor", &[arg("spec", Object)], FOLLOWS, "interior 3"),
    edit("editCorridor", &[arg("room", Any), arg("run", Object), opt("opts", Object)], FOLLOWS, "interior 3"),
    edit("findAnotherWay", &[arg("link", Text)], FOLLOWS, "interior 3"),
    edit("layBarrierFloor", &[arg("lower", Any), arg("upper", Any)], PLAIN, "interior 3"),
    edit("addRoomLink", &[arg("spec", Object)], FOLLOWS, "interior 4"),
    edit("setRoomLink", &[arg("link", Text), arg("patch", Object)], FOLLOWS, "interior 4"),
    edit("removeRoomLink", &[arg("link", Text)], FOLLOWS, "interior 4"),
    edit("closeGap", &[arg("link", Text)], FOLLOWS, "interior 4"),
    edit("addLiftLink", &[arg("spec", Object)], FOLLOWS, "interior 4"),
    edit("setLiftLink", &[arg("link", Text), arg("patch", Object)], FOLLOWS, "interior 4"),
    edit("addSteps", &[arg("spec", Object)], FOLLOWS, "interior 4"),
    edit("markEntrance", &[opt("room", Any), arg("at", Any), arg("size", Any)], PLAIN, "interior 4"),
    edit("unmarkEntrance", &[arg("link", Text)], PLAIN, "interior 4"),
    edit("addEntrance", &[arg("spec", Object), arg("down", Object)], FOLLOWS, "interior 4"),
    edit("addUse", &[arg("room", Any), arg("spec", Object)], PLAIN, "interior 5"),
    edit("attachUse", &[arg("part", Id), opt("to", Any)], PLAIN, "interior 5"),
    edit("berthHere", &[arg("station", Id)], PLAIN, "interior 5"),
    edit("setSolid", &[arg("parts", Ids), arg("how", Text)], PLAIN, "interior 5"),
    edit("keepAboard", &[arg("room", Any)], PLAIN, "interior 5"),
    edit("layCrewPaths", &[opt("opts", Object)], PLAIN, "interior 5"),
    edit("keepCrewPaths", &[arg("on", Any)], PLAIN, "interior 5"),
    // Smoothing by hand (build/hull/shade.rs): normals alone change.
    edit("shadeFaces", &[arg("id", Id), arg("elements", Object), arg("opts", Object)], PLAIN, "smoothing"),
    edit("markEdges", &[arg("id", Id), arg("elements", Object), arg("opts", Object)], PLAIN, "smoothing"),
    // The user's groups (companion/groups.rs): edits of a design too, so that one can stand in a step with edits of parts.
    edit("pullRoom", &[arg("grab", Object), arg("to", Object)], FOLLOWS, ""),
    edit("roomToBody", &[arg("room", Any)], FOLLOWS, ""),
    edit("duplicateRooms", &[arg("rooms", Any), arg("matrix", Any), opt("opts", Object)], FOLLOWS, ""),
    edit("arrayRooms", &[arg("rooms", Any), arg("spec", Object)], FOLLOWS, ""),
    edit("unlinkRooms", &[arg("rooms", Any)], PLAIN, ""),
    edit("groupRooms", &[arg("rooms", Any), arg("name", Text)], PLAIN, ""),
    edit("groupParts", &[arg("ids", Ids), arg("name", Text)], PLAIN, "groups"),
    edit("setGroup", &[arg("group", Text), arg("patch", Object)], PLAIN, "groups"),
    edit("ungroup", &[arg("group", Text)], PLAIN, "groups"),
    // Landing gear that folds (build/gear_builder.rs).
    edit("makeGear", &[arg("ids", Ids), opt("spec", Object)], FOLLOWS, "gear"),
    edit("setGearMotion", &[arg("id", Id), arg("spec", Object)], PLAIN, "gear"),
    edit("takeOutGear", &[arg("id", Id), arg("what", Any)], PLAIN, "gear"),
    edit("putBackGear", &[arg("id", Id), opt("opts", Object)], FOLLOWS, "gear"),
    edit("setGearStep", &[arg("id", Id), arg("state", Whole), arg("how", Text)], PLAIN, "gear"),
    edit("mirrorGear", &[arg("id", Id), opt("plane", Object)], PLAIN, "gear"),
    // Turrets (build/turret_builder.rs).
    edit("makeTurret", &[arg("base", Ids), opt("opts", Object)], FOLLOWS, "turret"),
    edit("setTurretPoints", &[arg("id", Id), arg("points", Object)], PLAIN, "turret"),
    edit("setTurretGunner", &[arg("id", Id), arg("gunner", Object)], PLAIN, "turret"),
    edit("takeOutTurretPiece", &[arg("id", Id), arg("piece", Text)], PLAIN, "turret"),
    edit("useAsTurretPiece", &[arg("id", Id), arg("piece", Text), arg("ids", Ids)], FOLLOWS, "turret"),
    edit("clearTurretFrames", &[arg("id", Id)], PLAIN, "turret"),
    // What stands in a room (interior/arrange.rs).
    edit("placeOn", &[arg("ids", Ids), arg("on", Object), opt("opts", Object)], FOLLOWS, "interior I2"),
    edit("arrayContents", &[arg("ids", Ids), arg("spec", Object)], PLAIN, "interior I2"),
    edit("mirrorContents", &[arg("ids", Ids), arg("plane", Object)], FOLLOWS, "interior I2"),
    edit("alignContents", &[arg("ids", Ids), arg("axis", Text), arg("to", Text), opt("ref", Any), opt("frame", Any)], FOLLOWS, "interior I2"),
    edit("spaceContents", &[arg("ids", Ids), arg("axis", Text), opt("opts", Object)], FOLLOWS, "interior I2"),
    edit("saveRoom", &[arg("rooms", Any), arg("name", Text), opt("opts", Object)], PLAIN, "interior I2"),
    edit("placeRoom", &[arg("lib", Any), arg("prop", Text), arg("at", Matrix), opt("opts", Object)], PLAIN, "interior I2"),
    edit("setPropFoot", &[arg("prop", Text), arg("foot", Any)], PLAIN, "interior I2"),
    edit("bakeRoomLight", &[arg("on", Any), opt("opts", Object)], PLAIN, "interior I2"),
    edit("clearBakedLight", &[arg("on", Any)], PLAIN, "interior I2"),
    edit("applyDimFixes", &[arg("room", Any), arg("keys", Any)], PLAIN, "interior I2"),
    edit("removeDimFix", &[arg("room", Any), arg("key", Text)], PLAIN, "interior I2"),
    // Sheets (texture/sheets/SHEETS.md).
    edit("setTrimSheet", &[arg("texture", Any), arg("o", Object)], PLAIN, "sheets"),
    edit("mapToStrip", &[arg("faces", Any), arg("texture", Text), arg("strip", Text), opt("opts", Object)], PLAIN, "sheets"),
    edit("snapToStrip", &[arg("target", Any), arg("texture", Text), arg("strip", Text)], PLAIN, "sheets"),
    edit("setTrimBands", &[arg("texture", Text), arg("bands", Any)], PLAIN, "sheets"),
    edit("refitStrip", &[arg("texture", Text), arg("strip", Text), opt("opts", Object)], PLAIN, "sheets"),
    edit("mapToBest", &[arg("faces", Any), arg("texture", Text), opt("opts", Object)], PLAIN, "sheets"),
    edit("mirrorTwin", &[arg("part", Id), opt("opts", Object)], PLAIN, "sheets"),
    edit("addScreen", &[arg("sheet", Any), arg("o", Object)], PLAIN, "sheets"),
    edit("setScreenStyle", &[arg("name", Text), arg("style", Any)], PLAIN, "sheets"),
    edit("setDesignColors", &[arg("set", Object), opt("opts", Object)], PLAIN, "sheets"),
    edit("addMark", &[arg("mark", Object)], PLAIN, "sheets"),
    edit("setMark", &[arg("part", Id), arg("patch", Object)], PLAIN, "sheets"),
    edit("placeDecal", &[arg("texture", Text), arg("where", Object), opt("opts", Object)], PLAIN, "sheets"),
    edit("copyToDecal", &[arg("parts", Ids), arg("outline", Any)], PLAIN, "sheets"),
    edit("makeLens", &[arg("parts", Ids), arg("kind", Text), arg("color", Any), opt("opts", Object)], PLAIN, "sheets"),
    edit("addPanelLines", &[arg("lines", Object), opt("opts", Object)], PLAIN, "sheets"),
    edit("editPanelLines", &[arg("part", Id), arg("patch", Object)], PLAIN, "sheets"),
    // Interchangeable part types (build/part_convert.rs).
    edit("changePartType", &[arg("part", Id), arg("targetType", TypeName), opt("opts", Object)], FOLLOWS, "part convert"),
    edit("extractFaceToPart", &[arg("part", Id), arg("faces", FaceIndices), arg("targetType", TypeName), opt("opts", Object)], FOLLOWS, "part convert"),
    // Mod effects group tag editing (model/commands.rs).
    edit("setPartGroup", &[arg("id", Id), arg("group", Any)], PLAIN, "mods"),
    record("setStationSet", &[arg("stationId", Any), arg("change", Any)], "1C-2"),
    record("saveProbe", &[arg("probe", Any)], "1C-2"),
    record("deleteProbe", &[arg("name", Any)], "1C-2"),
    record("dropStaleEntries", &[], "1C-2"),
    record("setReference", &[arg("plane", Any)], "1C-2"),
    record("setReferences", &[arg("planes", Any)], "1C-2"),
    record("removeReference", &[arg("id", Any)], "1C-2"),
    record("setLiveSymmetry", &[arg("part", Any), arg("sym", Any)], "1C-2"),
    record("unlinkPart", &[arg("id", Any)], "1C-2"),
    record("setSketch", &[arg("sketch", Any)], "1C-2"),
    record("setSketches", &[arg("sketches", Any)], "1C-2"),
    record("removeSketch", &[arg("id", Any)], "1C-2"),
    record("setPartName", &[arg("id", Any), arg("name", Any)], "1C-2"),
    record("hideFaces", &[arg("part", Any), arg("faces", Any)], "1C-2"),
    record("showFaces", &[arg("part", Any)], "1C-2"),
    record("makeProp", &[arg("name", Any), arg("ids", Any)], "1C-2"),
    record("updateProp", &[arg("key", Any), arg("name", Any), arg("ids", Any), arg("keep", Any)], "1C-2"),
    record("dissolveProp", &[arg("key", Any)], "1C-2"),
    record("makePropLocal", &[arg("target", Any)], "1C-2"),
    record("relocateLibrary", &[arg("key", Any), arg("path", Any), arg("id", Any)], "1C-2"),
    record("setQuality", &[arg("quality", Any)], "1C-2"),
    record("setNewPartType", &[arg("type", Any)], "1C-2"),
    record("setGuideStep", &[arg("step", Any), arg("done", Any)], "guide"),
    record("setIgnored", &[arg("marks", Any), arg("on", Any)], "ignored checks"),
    record("setSystemMarkers", &[arg("markers", Any)], "system markers"),
    record("setModPacks", &[arg("packs", Any)], "mod packs"),
    record("putBackNotes", &[arg("text", Any)], "companion inside"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_op_has_one_row_and_its_name_leads_to_it() {
        assert_eq!((ROWS.iter().filter(|r| r.side == Side::Design).count(), ROWS.iter().filter(|r| r.side == Side::Companion).count()), (247, 27));
        assert!(ROWS.iter().all(|r| std::ptr::eq(find(r.name).unwrap(), r)));
        assert!(find("noSuchOp").is_none());
        assert_eq!(find("duplicatePart").unwrap().signature(), "duplicatePart(id, matrix?)");
        assert_eq!(ROWS.iter().filter(|r| r.moves_whole()).map(|r| r.name).collect::<Vec<_>>(), ["transformParts", "transformDesign", "scaleShip"]);
    }

    #[test]
    fn every_op_has_a_maker() {
        let without: Vec<_> = ROWS.iter().filter(|r| maker(r).is_err()).map(|r| r.name).collect();
        assert!(without.is_empty(), "{without:?}");
        assert_eq!((not_ported("4B-3", "x").kind, &not_ported("4B-3", "x").message[..]), (NOT_PORTED, "not ported: 4B-3 x"));
    }

    #[test]
    #[should_panic(expected = "the op transformParts has two makers")]
    fn two_makers_for_one_op_are_found_at_once() {
        let mut m = Makers::default();
        crate::model::commands::register(&mut m);
        crate::model::commands::register(&mut m);
    }
}
