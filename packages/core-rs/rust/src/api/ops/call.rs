// SPDX-License-Identifier: MIT
//! The api's functions by name: `api.call({ fn, args })`. A table: a row says what a function asks of its arguments, one by
//! one (api/ask.rs), and the binding it goes on to (api/bind, `h:...`), which is the one the harness compares with the
//! original, or the function that puts its answer together (api/composed.rs, paint.rs, pictures.rs). The harness's recorded
//! calls (harness/calls.rs) come in by `call` too.
//!
//! - `args` is what the TypeScript function was given, one by one; undefined where one was left out. A design or companion
//!   in it, at any depth, is a handle or whole (`plain_in::design_of`, `plain_companion::companion` take both).
//! - The answer is a list of one, since a function may give undefined. It is the function's own, with its keys in the
//!   original's order; a design or companion in it is a new handle (`plain_out::by_handle`; the harness calls without it
//!   and gets them whole).
//! - The refusals are the api's: argument checks first, its name in front (`NAMED`, not `AS_IT_IS`). An argument that no
//!   check names and the core can't read is "the arguments don't fit", with the function's signature (api/signatures.rs).
//! - An edit's builder (`addRoom`) gives its edit as data, `{ op, args }`. What the edit does is doc.edit's.
//! - A long job (`finalizeCopy`, the UV seams) runs to its end. What takes or gives a function is TypeScript's, but for
//!   `bakeAtlas` (api/pictures.rs).

use crate::api::ask::{whole, Ask, Ask::*};
use crate::api::bind::core;
use crate::api::composed::*;
use crate::api::option_bags::{bag_schema, SCREEN_OPTION_FIELDS, TEXTURE_OPTION_FIELDS};
use crate::api::plain;
use crate::api::plain_companion::Js;
use crate::api::plain_in::{at, check_part, field, list, map, part, word, wrong, Res};
use crate::api::plain_out::by_handle;
use crate::api::{belongs, bodies, forms, gear, hands, interior, paint, pictures, sheets, signatures, turret};
use crate::boundary::{within_stop, Bound};
use crate::build::hull::similar::check_similar_by;
use crate::build::shape_args::shape_faces;
use crate::checks::data::MAX_MEMORY_BYTES;
use crate::companion::placed_props::cache_part;
use crate::fit::reference::FIT_VIEWS;
use crate::format::parts::{BIT_HIDE, BIT_LOCK};
use crate::format::view::{self, num, object, text};
use crate::handles;
use crate::js::json::Map;
use crate::model::op_table::{find, offered, Arg, ArgKind, OpRow, Side};
use crate::ops::{Ops, ARG_ERROR};
use crate::texture::image::IMAGE_CALL_PIXELS;
use crate::texture::screens::layouts::screen_layouts;
use crate::wire::{SohError, Value};
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops.add("api.call", |v| {
        let m = map(&v)?;
        by_handle(|| answer(word(field(m, "fn"))?, list(field(m, "args"))?.to_vec())).map(|v| Value::List(vec![v]))
    });
    ops.add("api.names", |_| Ok(Value::List(names().into_iter().map(|n| Value::Str(n.to_owned())).collect())));
}

/// Every function `call` answers, the edits' builders among them.
pub fn functions() -> Vec<&'static str> {
    NAMED.iter().chain(AS_IT_IS).map(|r| r.0).chain(offered().map(|r| r.name)).collect()
}

/// The functions and constants `call` answers, sorted.
pub fn names() -> Vec<&'static str> {
    let mut out = functions();
    out.extend(VALUES.iter().map(|r| r.0));
    out.sort_unstable();
    out
}

/// The functions that give a design: refused past `MEMORY_STOP`, as doc.edit is. A save is not among them.
const GIVES_A_DESIGN: [&str; 7] = ["loadDesign", "patchDesign", "applyEdit", "applyEdits", "clipOf", "storeHullVolume", "finalizeCopy"];

/// `call` for a caller, who made an argument nobody could read: told in the api's words.
fn answer(name: &str, args: Vec<Value>) -> Res<Value> {
    let gives = GIVES_A_DESIGN.contains(&name);
    if gives {
        within_stop()?;
    }
    let _stop = gives.then(Bound::stop);
    call(name, args).map_err(|e| {
        // A handle that is closed is the host's fault, and is said as it is.
        if e.kind != ARG_ERROR || e.message.contains(" handle ") || !known(name) {
            return e;
        }
        SohError::new(format!("{name}: the arguments don't fit {name}{}", signatures::of(name)))
    })
}

fn known(name: &str) -> bool {
    NAMED.iter().chain(AS_IT_IS).any(|r| r.0 == name) || VALUES.iter().any(|r| r.0 == name) || find(name).is_some()
}

/// A function of the api on its arguments. One it doesn't have is an ArgError.
pub fn call(name: &str, args: Vec<Value>) -> Res<Value> {
    if let Some(row) = NAMED.iter().find(|r| r.0 == name) {
        let args = if RELAXED.contains(&name) { args.into_iter().map(|v| if v == Value::Null { Value::Undef } else { v }).collect() } else { args };
        return go(row, args).map_err(|e| if e.kind != "SohError" || e.message.starts_with(name) { e } else { SohError { message: format!("{name}: {}", e.message), ..e } });
    }
    if let Some(row) = AS_IT_IS.iter().find(|r| r.0 == name) {
        return go(row, args);
    }
    if let Some((_, goes)) = VALUES.iter().find(|r| r.0 == name) {
        return goes.go(vec![]);
    }
    builder(name, args)
}

/// What some arguments of bytes are, in a refusal.
const PNG_IMAGE: &str = "a PNG image's bytes (a Uint8Array)";
const PNG_FILE: &str = "a PNG file's bytes (a Uint8Array)";
const PICTURE_FILE: &str = "a PNG or JPEG file's bytes (a Uint8Array)";
const CORNER_EXTRA: &str = "a corner's extra bytes (a Uint8Array)";

enum Goes {
    /// To this binding, with the arguments as they are.
    To(&'static str),
    /// Through a function of its own.
    By(fn(Vec<Value>) -> Res<Value>),
}
use Goes::*;

impl Goes {
    fn go(&self, args: Vec<Value>) -> Res<Value> {
        match self {
            To(binding) => core(binding, args),
            By(f) => f(args),
        }
    }
}

/// A function of the api: its name, what it asks of its arguments, and where it goes.
type Row = (&'static str, &'static [Ask], Goes);

/// Those that put their name in front of a refusal of the core's (api/plain.ts `guarded`).
const NAMED: &[Row] = &[
    // The format and the model.
    ("loadDesign", &[], By(load)),
    ("saveDesign", &[ToKeep], By(save)),
    ("newDesign", &[], By(new_design)),
    ("diffDesign", &[D, D], By(diff)),
    ("patchDesign", &[ToKeep], By(patch_design)),
    ("designProperties", &[D], To("h:design-fields.designFields")),
    ("shapeFaces", &[], By(|a| shape_faces(at(&a, 0), at(&a, 1)).map(|m| view::faces(&m)))),
    ("facesOf", &[D, Id("id"), Maybe(&Whole("state"))], To("h:commands.facesOf")),
    ("shownFaces", &[D, Id("id")], By(shown_faces)),
    ("stateShownFaces", &[D, Id("id"), Whole("state")], By(state_shown_faces)),
    ("readSettings", &[Part("part")], To("h:settings.readSettings")),
    ("settingSpecs", &[Part("part")], To("h:settings.settingSpecs")),
    ("readPads", &[Part("part")], To("h:pads.readPads")),
    ("setPads", &[Part("part")], To("h:pads.setPads")),
    ("newPart", &[D, TypeName("type"), Object("geom"), Maybe(&Object("settings")), Maybe(&Object("opts"))], By(new_part)),
    ("partReference", &[], To("h:parts.partReference")),
    // A type is any number here: one that no part has is "?".
    ("partTypeName", &[], By(|a| match whole(at(&a, 0)) {
        Some(t) if (0.0..=255.0).contains(&t) => core("h:parts.partTypeName", a),
        _ => Ok(text("?")),
    })),
    ("canTransform", &[D, Id("id")], By(|a| own(&a)?.map_or(Ok(Value::Bool(false)), |p| core("h:transform.canTransform", vec![p])))),
    ("pathEnds", &[D, Id("id")], By(|a| own(&a)?.map_or(Ok(Value::Null), |p| core("h:paths.pathSegmentEnds", vec![p])))),
    ("storedStates", &[D, Id("id")], By(|a| core("h:state.storedStatesOf", vec![needed(&a)?]))),
    ("partStateIn", &[D, Id("id"), S], By(part_state_in)),
    ("turretPiecePivots", &[D, Whole("id")], By(|a| numbered("h:turret-pieces.turretPiecePivots", 1, a, Value::Null))),
    ("transformFaces", &[F, Matrix("m")], To("h:transform.transformFaces")),
    ("identity", &[], To("h:mat4.identity")),
    ("translation", &[Point("v")], To("h:mat4.translation")),
    ("scaling", &[Point("s")], To("h:mat4.scaling")),
    ("rotation", &[Point("axis"), Number("degrees")], To("h:mat4.rotation")),
    ("multiply", &[Matrix("a"), Matrix("b")], To("h:mat4.multiply")),
    ("applyPoint", &[Matrix("m"), Point("p")], To("h:mat4.applyPoint")),
    ("sideOfPlane", &[Point("p"), Plane("plane"), Maybe(&Feet("tolFt"))], To("h:mirror.sideOfPlane")),
    ("mirrorPoint", &[Point("p"), Mirror], To("h:mirror.mirrorPoint")),
    ("mirrorDirection", &[Point("v"), Axis], To("h:mirror.mirrorDirection")),
    ("mirrorMatrix", &[Matrix("m"), Mirror], To("h:mirror.mirrorMatrix")),
    ("isMirrored", &[F, Plane("sym"), Maybe(&Feet("tolFt"))], To("h:symmetry.isMirrored")),
    ("liveSymmetryText", &[Plane("sym")], To("h:symmetry.liveSymmetryText")),
    ("livePlaneFor", &[F, Axis], To("h:live-plane.livePlaneFor")),
    // Shapes and the hull tools.
    ("box", &[], To("h:shapes.box")),
    ("wedge", &[], To("h:shapes.wedge")),
    ("cylinder", &[], To("h:shapes.cylinder")),
    ("cone", &[], To("h:shapes.cone")),
    ("sphere", &[], To("h:shapes.sphere")),
    ("capsule", &[], To("h:shapes.capsule")),
    ("torus", &[], To("h:shapes.torus")),
    ("extrude", &[], To("h:shapes.extrude")),
    ("loft", &[], To("h:shapes.loft")),
    ("revolve", &[], To("h:shapes.revolve")),
    ("mirror", &[], To("h:shapes.mirror")),
    ("array", &[], To("h:shapes.array")),
    ("mesh", &[], To("h:shapes.mesh")),
    ("reverseFacing", &[], To("h:shapes.reverseFacing")),
    ("roundedRectProfile", &[], To("h:profiles.roundedRectProfile")),
    ("chamferedProfile", &[], To("h:profiles.chamferedProfile")),
    ("splineProfile", &[], To("h:profiles.splineProfile")),
    ("mirrorProfile", &[], To("h:profiles.mirrorProfile")),
    ("resampleProfile", &[], To("h:profiles.resampleProfile")),
    ("ellipseProfile", &[], To("h:profiles.ellipseProfile")),
    ("profilePoints", &[], By(|a| tool("h:profiles.profileOf", a, 1, "the profile"))),
    ("blendProfiles", &[], To("h:profiles.blendProfiles")),
    ("offsetProfile", &[], To("h:profiles.offsetProfile")),
    ("profileBends", &[], To("h:profiles.profileBends")),
    ("sectionLoft", &[], To("h:loft.sectionLoft")),
    ("sliceFaces", &[], To("h:slice.sliceFaces")),
    ("booleanFaces", &[], To("h:boolean.booleanFaces")),
    ("mergeFlatFaces", &[], To("h:merge-flat.mergeFlatFaces")),
    ("plateFaces", &[], By(|a| tool("h:plates.plateFaces", a, 2, "can't build a plate"))),
    ("loopCutFaces", &[], To("h:loop-cut.loopCutFaces")),
    ("meshTopology", &[F], To("h:elements.meshTopology")),
    ("edgeLoop", &[F], To("h:elements.edgeLoop")),
    ("faceLoop", &[F], To("h:elements.faceLoop")),
    ("similarFaces", &[F], By(|a| {
        check_similar_by(at(&a, 2), "similarFaces")?;
        tool("h:similar.similarFaces", a, 3, "similarFaces")
    })),
    ("slotsOfPart", &[D, Id("id")], To("h:similar.slotsOfPart")),
    ("partsOnSlots", &[D], To("h:similar.partsOnSlots")),
    ("staleNormalCorners", &[F], To("h:relight.staleNormalCorners")),
    ("pushPullFaces", &[], By(|a| of_region("h:push-pull.pushPullFaces", a))),
    ("insetFaces", &[], By(|a| of_region("h:inset.insetFaces", a))),
    ("subdivideFaces", &[], By(|a| tool("h:subdivide.subdivideFaces", a, 2, "can't subdivide"))),
    ("bevelFaces", &[], By(|a| tool("h:bevel.bevelFaces", a, 3, "can't bevel"))),
    ("filletFaces", &[], By(|a| get(tool("h:fillet.filletFaces", a, 3, "can't fillet")?, "faces"))),
    ("bridgeFaces", &[], By(|mut a| {
        a.resize(5, Value::Undef);
        if a[4] == Value::Undef {
            a[4] = Value::Obj(Map::new());
        }
        get(core("h:bridge.bridgeFaces", a)?, "faces")
    })),
    ("deformFaces", &[], By(|a| tool("h:deform.deformFaces", a, 3, "can't deform"))),
    ("decimateFaces", &[], By(|a| tool("h:decimate.decimateFaces", a, 2, "can't decimate"))),
    ("shellFaces", &[], By(|a| tool("h:shell.shellFaces", a, 2, "can't shell"))),
    ("symmetrizeFaces", &[], By(|a| tool("h:symmetry.symmetrizeFaces", a, 2, "can't symmetrize"))),
    ("radialArray", &[], To("h:array.radialArray")),
    ("loosePieces", &[F], To("h:join.loosePieces")),
    ("leafFrame", &[F, Maybe(&Point("front"))], To("h:leaf-frame.leafFrame")),
    // Geometry.
    ("isSolid", &[D, Point("p"), S], To("h:obstruction.isSolid")),
    ("isInsideHull", &[D, Point("p"), S], By(|a| core("h:obstruction.isInsideHull", in_model(a)))),
    ("isInsideShip", &[D, Point("p"), S], By(|a| core("h:paths.insideObstruction", in_model(a)))),
    ("isInsideVoid", &[D, Id("voidId"), Point("p"), S], By(|mut a| {
        let Some(p) = own(&a)? else { return Ok(Value::Bool(false)) };
        a[1] = p;
        core("h:voids.isInsideVoid", a)
    })),
    ("voidContaining", &[D, Point("p"), S, Maybe(&Kinds("kinds"))], By(|a| match core("h:voids.voidContaining", a)? {
        Value::Null => Ok(Value::Null),
        p => get(p, "id"),
    })),
    ("voidWalls", &[D, Id("voidId")], To("h:walls.voidWalls")),
    ("pathBlocked", &[D, Point("a"), Point("b"), S], To("h:movement.pathBlocked")),
    ("pathBlocker", &[D, Point("a"), Point("b"), S], By(|a| by_part_id(core("h:movement.pathBlocker", a)?))),
    ("windowSight", &[D, Point("eye"), Maybe(&Object("opts"))], By(window_sight)),
    ("viewCone", &[D, Point("eye"), Maybe(&Object("opts"))], By(view_cone)),
    ("route", &[D, Point("from"), Point("to"), S], To("h:paths.route")),
    ("explainRoute", &[D, Point("from"), Point("to"), S], By(explain_route)),
    ("pathGraph", &[D, S], To("h:paths.pathGraph")),
    ("pathNetwork", &[D, S], By(path_network)),
    ("closestPathNode", &[D, Point("from"), S], To("h:paths.closestPathNode")),
    ("liftStops", &[D], To("h:paths.liftStops")),
    ("hullVolume", &[D], To("h:volume.hullVolume")),
    ("hullVolumeParts", &[D], To("h:volume.hullVolumeParts")),
    ("gridCountAt", &[D, Offset("offsetFt")], To("h:volume.gridCountAt")),
    ("searchOffset", &[D], To("h:offset-search.searchOffset")),
    ("volumeSuggestions", &[D], By(|a| {
        let Value::Obj(m) = core("h:finalize.volumeSearch", a)? else { return wrong("a search") };
        // The moved design is none of the answer.
        if let h @ Value::Handle(_) = field(&m, "moved") {
            handles::close(h)?;
        }
        Ok(object(["offset", "notes"].map(|k| (k, field(&m, k).clone()))))
    })),
    ("heightAboveFloor", &[D, Point("p"), S, Up("gravityUp")], To("h:movement.heightAboveFloor")),
    ("heightOfCeiling", &[D, Point("p"), S, Up("gravityUp")], To("h:movement.heightOfCeiling")),
    ("measureDesign", &[D], To("h:measure.measureDesign")),
    ("designExtents", &[D], To("h:report.designExtents")),
    ("designTriangleCount", &[D], To("h:report.designTriangleCount")),
    ("isInsideFaces", &[F, Point("p")], To("h:voids.isInsideFaces")),
    ("openEdges", &[F], To("h:voids.openEdges")),
    ("nonPlanarFaces", &[F], To("h:voids.nonPlanarFaces")),
    ("sampleSurface", &[D, Id("part"), Any], To("h:ray-index.sampleSurface")),
    ("crewSpots", &[D, Maybe(&Id("id"))], To("h:crew-spots.crewSpots")),
    ("probeEndPlace", &[D], By(probe_end_place)),
    // Checks and the report.
    ("checkDesign", &[D], By(|a| check("checkDesign", a, "h:index.checkDesign"))),
    ("allChecks", &[D], By(|a| check("allChecks", a, "h:index.allChecks"))),
    ("problemKey", &[Object("problem")], To("h:delta.problemKey")),
    ("checkDelta", &[Problems("before"), Problems("after")], To("h:delta.checkDelta")),
    ("explainProblem", &[Object("problem")], To("h:index.explainProblem")),
    ("operatorNotes", &[D], To("h:operators.operatorNotes")),
    ("fitReport", &[D], To("h:fit.fitReport")),
    ("shapeNotes", &[D], To("h:diagnostics-shape.shapeDiagnostics")),
    ("memoryPercent", &[], By(|mut a| {
        a.resize(2, Value::Undef);
        if a[1] == Value::Undef {
            a[1] = num(MAX_MEMORY_BYTES);
        }
        core("h:data.memoryPercent", a)
    })),
    ("memoryBreakdown", &[D], By(memory_breakdown)),
    ("compressedSizeCheck", &[D], By(compressed_size_check)),
    ("exactCanMatter", &[Object("compressed")], By(exact_can_matter)),
    ("partModule", &[D, Whole("id")], By(|a| numbered("h:part-modules.partModule", 1, a, Value::Null))),
    ("crewRoles", &[D], By(crew_roles)),
    ("allocations", &[D], To("h:volumes.allocations")),
    ("storeHullVolume", &[ToKeep], To("h:systems-edits.storeHullVolume")),
    ("shipReport", &[D], By(|a| core("h:report.buildShipReport", vec![a[0].clone(), quality_of(quality_opt("shipReport", at(&a, 1), &[])?)]))),
    ("combatReport", &[D], By(|a| Ok(reported("combatReport", &a, &[])?.map_or(Value::Null, |r| r.2)))),
    ("reportLines", &[D], By(report_lines)),
    ("qualityGap", &[D], By(quality_gap)),
    ("systemChecks", &[D], By(system_checks)),
    ("finalizeCopy", &[ToKeep, C], By(finalize_copy)),
    // The companion.
    ("readCompanion", &[Text("text")], By(|a| {
        let unsaved = matches!(at(&a, 1), Value::Obj(m) if *field(m, "unsaved") == Value::Bool(true));
        core("h:index.readCompanion", vec![a[0].clone(), object([("unsaved", Value::Bool(unsaved))])])
    })),
    ("companionText", &[], By(|a| match core("h:index.companionJson", vec![if let v @ Value::Handle(_) = at(&a, 0) { handles::companion(v)?.js() } else { at(&a, 0).clone() }])? {
        Value::Str(s) => Ok(text(format!("{s}\n"))),
        Value::Wtf16(u) => Ok(Value::Wtf16(u.iter().copied().chain([10]).collect())),
        _ => wrong("a text"),
    })),
    ("writeCompanion", &[C], By(write_companion)),
    ("staleEntries", &[D, C], To("h:index.staleEntries")),
    ("cursorOf", &[C], To("h:cursor.cursorOf")),
    ("withCursor", &[C, Point("at")], To("h:cursor.withCursor")),
    ("doorRecordOf", &[C, Id("id")], To("h:doors.doorRecordOf")),
    ("doorDefaults", &[D, C, Ids("ids")], To("h:door-builder.doorDefaults")),
    ("doorSideChoices", &[D, C], To("h:door-builder.doorSideChoices")),
    ("doorInfo", &[D, Id("id")], To("h:diagnostics-door-motion.doorInfo")),
    ("referenceFrame", &[View], To("h:references.referenceFrame")),
    ("newReferencePlane", &[D, C, Text("file"), View], To("h:references.newReferencePlane")),
    ("scaleReference", &[Reference], To("h:references.scaleReference")),
    ("transformReference", &[Reference], To("h:references.transformReference")),
    ("renameReferenceFilesIn", &[C, Renamed("an object of old file paths to new ones")], To("h:references.renameReferenceFilesIn")),
    ("renameLibraryPathsIn", &[C, Renamed("an object of old library paths to new ones")], To("h:placed-props.renameLibraryPathsIn")),
    ("newSketchId", &[C], To("h:sketches.newSketchId")),
    ("hiddenFaceIndices", &[OfPart, C], By(|a| {
        let p = map(&a[0])?;
        core("h:hidden-faces.hiddenFaceIndices", vec![a[1].clone(), field(p, "id").clone(), field(p, "faces").clone()])
    })),
    ("facesOfElements", &[OfPart], By(|a| core("h:hidden-faces.facesOfElements", vec![field(map(&a[0])?, "faces").clone(), at(&a, 1).clone(), text("facesOfElements")]))),
    ("stationSets", &[D, Maybe(&C)], To("h:station-sets.stationSets")),
    ("stationSetOf", &[D, Id("partId"), Maybe(&C)], To("h:station-sets.stationSetOf")),
    ("turretSetSides", &[D, Id("id"), Maybe(&C)], To("h:station-sets.turretSetSides")),
    ("ownedStates", &[D, C, Text("key")], To("h:room-owned.ownedStates")),
    ("roomGroupAt", &[D, Point("p")], To("h:room-at.roomGroupAt")),
    // Props, kits and pasting.
    ("kitPieces", &[D], To("h:kit.kitPieces")),
    ("clipOf", &[ToKeep, Ids("ids")], To("h:paste.clipOf")),
    ("clipCenter", &[D], To("h:paste.clipCenter")),
    ("propsIn", &[Library], To("h:place-props.propsIn")),
    ("placedRooms", &[D, Library, Any, Matrix("matrix")], To("h:place-props.placedRooms")),
    ("placingCost", &[D, C, Library], To("h:place-props.placingCost")),
    ("doorPropRooms", &[D, Library, Any, Matrix("matrix")], To("h:place-props.doorPropRooms")),
    ("libraryOf", &[C], To("h:prop-library.libraryOf")),
    ("propOfPart", &[C, Id("id")], To("h:prop-library.propOfPart")),
    ("propPartsProblem", &[D, Ids("ids")], To("h:prop-part-types.propPartsProblem")),
    ("placedPropsOf", &[C], To("h:placed-props.placedPropsOf")),
    ("placedPropsProblem", &[], To("h:placed-props.placedPropsProblem")),
    ("placedOf", &[C, Id("id")], To("h:placed-props.placedOf")),
    ("cachedParts", &[], By(|a| {
        let Value::Map(l) = core("h:placed-props.cachedParts", a)? else { return wrong("a map of parts") };
        let mut m = Map::new();
        for (k, p) in l {
            m.insert(word(&k)?.to_owned(), p);
        }
        Ok(Value::Obj(m))
    })),
    ("cachePart", &[], By(|a| {
        let p = part(at(&a, 0))?;
        check_part(&a[0])?;
        cache_part(&Arc::new(p)).map(text)
    })),
    ("propOverrides", &[D, C], To("h:prop-overrides.propOverrides")),
    ("propStatus", &[C, Any, Maybe(&Library)], To("h:prop-status.propStatus")),
    ("propFingerprints", &[Library], To("h:prop-status.propFingerprints")),
    // Textures, their list and the paint layers.
    ("withPngText", &[], To("h:png-encode.withPngText")),
    ("facesWhere", &[D, Paired], To("h:finish.facesWhere")),
    ("surfaceOf", &[D, Paired], To("h:surface.surfaceOf")),
    ("whyNoLayers", &[D, C], To("h:stack.whyNoLayers")),
    ("committedDesign", &[ToKeep, C], To("h:commit.committedDesign")),
    ("committedSheets", &[ToKeep, C], By(|mut a| {
        a.truncate(2);
        core("h:commit.committedSheets", a)
    })),
    ("layerFiles", &[C], By(paint::layer_files)),
    ("uncommittedTextures", &[D, C], By(paint::uncommitted_textures)),
    ("gutterBox", &[C], By(paint::gutter)),
    ("troubledLayers", &[C], By(paint::troubled_layers)),
    ("laidLayers", &[D, C], By(paint::laid)),
    ("layStep", &[D, C], By(paint::lay_step)),
    ("faceMarks", &[D], By(paint::face_marks)),
    ("commitDue", &[D, C], By(paint::commit_due)),
    ("warmCommitCheck", &[C, Whole("tiles")], By(paint::warm_commit_check)),
    ("misplacedLayers", &[D, C], By(paint::misplaced_layers)),
    ("misplacedNotes", &[D, C], To("h:surface.misplacedNotes")),
    ("hasUncommitted", &[D, C], By(paint::has_uncommitted)),
    ("commitAll", &[D, C], By(paint::commit_all)),
    ("layerRecords", &[C], By(paint::layer_records)),
    ("layerNotes", &[], To("h:files.layerNotes")),
    ("planAtlas", &[D, C, Any, Maybe(&Object("opts"))], By(pictures::plan_atlas)),
    ("autoDensity", &[D, C], To("h:auto-density.autoDensity")),
    ("seenFaces", &[D], By(pictures::seen_faces)),
    ("renderUV", &[D, C, Any, Maybe(&Object("opts"))], By(pictures::render_uv)),
    ("uvLayoutImage", &[D, C, Any, Maybe(&Object("opts"))], By(pictures::uv_layout_image)),
    ("uvIslands", &[D, C, Any, Maybe(&Layer("can't find UV islands"))], To("h:islands.uvIslands")),
    ("faceFigures", &[D, C, Any, Maybe(&Layer("can't measure the faces"))], To("h:face-figures.faceFigures")),
    ("faceTextures", &[D, C], To("h:face-figures.faceTextures")),
    ("seamEdges", &[D, C, Any, Maybe(&Layer("can't find seams"))], To("h:islands.seamEdges")),
    ("hasAuthoredPixels", &[D, C, Text("texture")], To("h:look.hasAuthoredPixels")),
    ("paletteReport", &[D, Paired], To("h:slots.paletteReport")),
    ("planPack", &[D, Paired, Any, Maybe(&Object("opts"))], By(pictures::plan_pack)),
    ("planPalette", &[D], By(pictures::plan_palette)),
    ("gameTexturesOf", &[], By(pictures::game_textures_of)),
    ("clipSheets", &[D, C, Ids("ids")], By(pictures::clip_sheets)),
    ("roomOffers", &[D, C], By(pictures::offers_of_room)),
    ("previewImage", &[Any, Maybe(&Object("opts"))], By(pictures::preview_image)),
    ("visibleError", &[Bytes("before", PNG_IMAGE), Bytes("after", PNG_IMAGE)], By(pictures::visible_error)),
    ("guessKind", &[Bytes("png", PNG_IMAGE)], By(pictures::guess_kind)),
    ("slotReport", &[D], By(pictures::slot_report)),
    ("faceSlot", &[], By(pictures::face_slot)),
    ("imageSizeOf", &[D, Whole("slot")], To("h:image-size.imageSizeOf")),
    ("libraryTextureRule", &[Number("id")], By(pictures::library_texture_rule)),
    ("libraryTexturePng", &[Number("id")], By(pictures::library_texture_png)),
    ("libraryTextureImage", &[Number("id"), Bytes("png", PNG_FILE), Maybe(&Number("maxSize"))], By(pictures::library_texture_image)),
    ("slotSources", &[D], To("h:sampler.slotSources")),
    ("uvReport", &[D, Any, Maybe(&Number("imagePx"))], To("h:report.uvReport")),
    ("pngSize", &[Bytes("png", PNG_FILE)], To("h:image.pngSize")),
    ("pictureSize", &[Bytes("bytes", PICTURE_FILE)], To("h:picture.pictureSize")),
    ("readPicture", &[Bytes("bytes", PICTURE_FILE), Maybe(&Object("opts"))], To("h:picture.readPicture")),
    ("pictureZoom", &[Bytes("bytes", PICTURE_FILE), Any, Maybe(&Object("opts"))], To("h:picture.pictureZoom")),
    ("pictureEdges", &[Bytes("bytes", PICTURE_FILE), Any, Any, Maybe(&Object("opts"))], To("h:picture.pictureEdges")),
    ("pictureOutline", &[Bytes("bytes", PICTURE_FILE), Object("opts")], To("h:picture.pictureOutline")),
    ("resizeToLimit", &[Bytes("png", PICTURE_FILE), Maybe(&Whole("limit"))], To("h:image.resizeToLimit")),
    ("pixelsPng", &[Whole("width"), Whole("height"), Bytes("pixels", "a picture's pixels (a Uint8Array)"), Maybe(&Bytes("palette", "a palette's colors (a Uint8Array)"))], To("h:image.pixelsPng")),
    ("generateTexture", &[], By(pictures::generate_texture)),
    ("texturePixels", &[], By(pictures::texture_pixels)),
    ("tileNoise", &[Whole("width"), Whole("height")], To("h:noise.tileNoise")),
    ("drawPicture", &[Object("picture"), Maybe(&Object("opts"))], To("h:draw.drawPicture")),
    ("renderScreen", &[Text("layout"), Text("style"), Object("opts")], By(pictures::render_screen)),
    ("screenPlate", &[Object("screen"), Object("opts")], To("h:screen-plate.screenPlate")),
    ("bakeAtlas", &[D, Any, Object("opts")], By(pictures::bake_atlas)),
    ("decal", &[D], By(pictures::decal)),
    ("markingLayer", &[D, Any, Object("opts")], By(pictures::marking_layer)),
    // Models, renders and how a face shows.
    ("previewImport", &[D, Bytes("data", "a model file's bytes (a Uint8Array)"), Object("opts")], To("h:index.previewImport")),
    ("exportFaces", &[D, Maybe(&Ids("ids"))], To("h:mesh.exportFaces")),
    ("exportMesh", &[D, Maybe(&Ids("ids")), Object("opts")], By(pictures::export_mesh)),
    ("render", &[D, Options("opts")], To("h:index.render")),
    ("renderWithNotes", &[D, Options("opts")], To("h:index.renderWithNotes")),
    ("renderWithDescription", &[D, Options("opts")], To("h:index.renderWithDescription")),
    ("contactSheet", &[D, Views, Options("opts")], To("h:index.contactSheet")),
    ("contactSheetWithNotes", &[D, Views, Options("opts")], To("h:index.contactSheetWithNotes")),
    ("contactSheetWithDescription", &[D, Views, Options("opts")], To("h:index.contactSheetWithDescription")),
    ("ownPicture", &[D, Number("part"), Picture], By(|a| numbered("h:own-image.ownPicture", 1, a, Value::Null))),
    ("ownTextureImage", &[D, Number("part"), Picture], By(|a| numbered("h:own-image.ownTextureImage", 1, a, Value::Null))),
    ("drawnInDesigner", &[D, Number("part")], By(|a| numbered("h:own-image.drawnInDesigner", 1, a, Value::Bool(true)))),
    ("sketchPath", &[D, Number("part")], By(|a| numbered("h:own-image.sketchPath", 1, a, Value::Null))),
    ("designerFaces", &[D, Number("part"), Picture], By(pictures::designer_faces)),
    ("faceColours", &[D, Number("part"), Picture], By(pictures::face_colors)),
    ("tiledFaces", &[D, C, Ids("ids"), Any], By(pictures::tiled_faces)),
    ("effectImage", &[], To("h:effect-clock.effectImage")),
    ("effectFrameImage", &[], By(pictures::effect_frame_image)),
    ("cornerEffect", &[Bytes("extra", CORNER_EXTRA)], By(pictures::corner_effect)),
    ("cornerGlow", &[Bytes("extra", CORNER_EXTRA)], To("h:scene.cornerGlow")),
    ("slotsUsed", &[D, Maybe(&C)], By(pictures::slots_used)),
    ("litFaceColour", &[Object("colour"), Number("light")], By(pictures::lit_face_color)),
    ("editLights", &[], By(pictures::edit_lights)),
    ("editLight", &[Object("o")], By(pictures::edit_light)),
    ("paintOfAttr", &[Bytes("attr", "a face's attribute bytes (a Uint8Array)")], By(pictures::paint_of_attr)),
    ("faceAttributes", &[Face("face")], By(pictures::face_attributes)),
    ("facePaint", &[Face("face")], By(pictures::face_paint)),
    ("fitToReference", &[D], By(pictures::fit_to_reference)),
    ("sketchStrokesWorld", &[SketchOf, References], To("h:sketches.sketchStrokesWorld")),
    ("sketchShown", &[SketchOf, References], To("h:sketches.sketchShown")),
    ("picturePoint", &[PictureOf, Pair], To("h:sketches.picturePoint")),
    // The interior, which the TypeScript core never had (api/interior.rs).
    ("roomList", &[D, C], By(interior::room_list)),
    ("proposeRoom", &[D, Point("at"), Maybe(&C)], By(interior::propose_room)),
    ("notRecovered", &[D, C], By(interior::not_recovered)),
    ("roomEdges", &[D, C], By(interior::room_edges)),
    ("roomSpace", &[D, C], By(interior::room_space)),
    ("platformHeight", &[D, C], By(interior::platform_height)),
    ("wholeFloor", &[D, C], By(interior::whole_floor)),
    ("firingPoint", &[D, C, Id("station")], By(interior::firing_point_of)),
    ("voidTroubles", &[D, C, Id("part")], By(interior::void_troubles)),
    ("roomContents", &[D, C], By(interior::room_contents)),
    ("paintLost", &[D, C], By(interior::paint_lost)),
    ("partPlaces", &[D, C], By(interior::part_places)),
    ("roomPlaced", &[D, C], By(interior::room_placed)),
    ("snapPoints", &[D, C], By(interior::snap_points)),
    ("planFollow", &[D, C], By(interior::plan_follow)),
    ("contactOn", &[D, C, Ids("ids")], By(interior::contact_on)),
    ("gameLoad", &[D, C], By(interior::game_load)),
    ("fitWalked", &[D, Ids("parts")], By(interior::fit_walked)),
    ("fitCoarse", &[D, Ids("parts")], By(interior::fit_coarse)),
    ("keepFit", &[D, Ids("parts")], By(interior::keep_fit)),
    ("savedRooms", &[D, C], By(interior::saved_rooms_in)),
    ("roomCopies", &[D, C], By(interior::room_copies)),
    ("roomCost", &[D, C], By(interior::room_cost_of)),
    ("roomCosts", &[D, C], By(interior::room_costs)),
    ("twinOf", &[C], By(interior::twin_of)),
    ("upAt", &[D, C], By(interior::up_at)),
    ("roomSides", &[C], By(interior::room_sides)),
    ("crewReach", &[D], By(interior::crew_reach)),
    ("findWay", &[D, C, Text("link")], By(interior::find_way)),
    ("wallsAt", &[D, C], By(interior::walls_at)),
    ("entranceDrop", &[D], By(interior::entrance_drop)),
    ("bayFit", &[D, C], By(interior::bay_fit)),
    ("roomUses", &[D, C], By(interior::room_uses)),
    ("solidityOf", &[D, C, Id("part")], By(interior::solidity_of)),
    ("overboard", &[D, C], By(interior::overboard)),
    ("crewSegments", &[D, C], By(interior::crew_segments)),
    ("pathScore", &[D, C, S], By(interior::path_score)),
    ("roomFloors", &[D, C], By(interior::room_floors)),
    ("routeInShip", &[D, C, Point("from"), Point("to"), S], By(interior::route_in_ship)),
    ("liftDependents", &[D, C], By(interior::lift_dependents)),
    ("dimFixes", &[D, C], By(interior::dim_fixes)),
    ("dimRoomNotes", &[D, C], By(interior::dim_room_notes)),
    ("lightFaces", &[D, C], By(interior::light_faces)),
    ("bakeSlice", &[D, C], By(interior::bake_slice)),
    ("interiorProblems", &[D, C], By(interior::interior_problems)),
    ("unanswered", &[D, C, Problems("problems")], By(interior::unanswered)),
    ("finalNotes", &[D, C, Point("offset")], By(interior::final_notes)),
    ("problemCauses", &[D, C, Problems("problems")], By(interior::problem_causes)),
    // What belongs to what (api/belongs.rs), which it never had either.
    ("belongings", &[D, C], By(belongs::belongings)),
    ("linesOn", &[D, C, Ids("parts")], By(belongs::lines_on)),
    ("carriedBy", &[D, C, Ids("parts")], By(belongs::carried_by)),
    ("volumeParts", &[D], By(belongs::volume_parts)),
    // What parts were drawn with (api/forms.rs).
    ("drawingOf", &[C, Id("part")], By(forms::drawing_of)),
    ("formState", &[D, C, Id("part")], By(forms::form_state)),
    ("formFaces", &[Object("shape")], By(forms::form_faces)),
    ("standsOn", &[D, C, Id("form")], By(forms::stands_on)),
    // Rooms by hand (api/hands.rs).
    ("roomGrab", &[D, C, Object("ask")], By(hands::room_grab)),
    ("pullMeans", &[D, C, Object("grab"), Object("to")], By(hands::pull_means)),
    ("pullMade", &[D, C, Object("grab"), Object("to")], By(hands::pull_made)),
    ("netOfRoom", &[D, C], By(hands::net_of_room)),
    ("linkedWith", &[C], By(hands::linked_with)),
    // Bodies (api/bodies.rs).
    ("shapeBody", &[Text("kind")], By(bodies::shape_body)),
    ("bodyView", &[Object("shape")], By(bodies::body_view)),
    ("bodyAfter", &[Object("shape"), Object("edit")], By(bodies::body_after)),
    ("bodyLoop", &[Object("shape"), Whole("line"), Text("what")], By(bodies::body_loop)),
    ("bodyReading", &[D, C, Id("part")], By(bodies::body_reading)),
    ("bodyFaces", &[D, C, Id("part")], By(bodies::body_faces)),
    ("cutsOf", &[D, C, Id("part")], By(bodies::cuts_of)),
    ("cutShape", &[C, Id("part"), Whole("step")], By(bodies::cut_shape)),
    // Landing gear that folds (api/gear.rs).
    ("gearInfo", &[D, C, Id("id")], By(gear::gear_info)),
    ("gearDefaults", &[D, C, Ids("ids")], By(gear::gear_defaults)),
    ("gearHinge", &[D, Id("part")], By(gear::gear_hinge)),
    ("gearPose", &[D, C, Id("id")], By(gear::gear_pose)),
    ("gearProblems", &[D, C], By(gear::gear_problems)),
    ("gearOutRefusal", &[C], By(gear::gear_out_refusal)),
    // Turrets (api/turret.rs).
    ("turretDefaults", &[D, C, Ids("ids")], By(turret::turret_defaults)),
    ("changedTurretPoints", &[], By(turret::changed_points)),
    ("turretInfo", &[D, C, Id("id")], By(turret::turret_info)),
    ("turretPose", &[D, Id("id"), Object("at")], By(turret::turret_pose)),
    ("turretSweep", &[D, Id("id")], By(turret::turret_sweep)),
    // Sheets, marks and panel lines (api/sheets.rs).
    ("shipOutline", &[D], By(sheets::ship_outline)),
    ("layerStamp", &[C, Text("texture"), Text("layer")], By(sheets::layer_stamp)),
    ("renderTexture", &[D, C, Text("texture")], By(sheets::render_texture)),
    ("markSpot", &[D, C], By(sheets::mark_spot)),
    ("flatAreas", &[D, C], By(sheets::flat_areas)),
    ("previewPanelLines", &[D, C], By(sheets::preview_panel_lines)),
    ("fontFiles", &[C], By(sheets::font_files)),
    ("trimOf", &[D, C, Text("texture")], By(sheets::trim_of)),
    ("stripsOfFaces", &[D, C], By(sheets::strips_of_faces)),
    ("placementOf", &[D, C], By(sheets::placement_of)),
    ("proposeTrim", &[D, C, Text("texture")], By(sheets::propose_trim)),
    ("trimUse", &[D, C, Text("texture")], By(sheets::trim_use)),
    ("stripRun", &[D, C], By(sheets::strip_run)),
    ("tooTall", &[D, C], By(sheets::too_tall)),
    ("bestStrips", &[D, C], By(sheets::best_strips)),
];

/// Those that give a refusal of the core's as it is.
const AS_IT_IS: &[Row] = &[
    ("getPart", &[D, Id("id")], By(|a| Ok(own(&a)?.unwrap_or(Value::Null)))),
    ("isHidden", &[], By(|a| header_bit("isHidden", &a, BIT_HIDE))),
    ("isLocked", &[], By(|a| header_bit("isLocked", &a, BIT_LOCK))),
    ("partFamily", &[Whole("type")], To("h:parts.partFamily")),
    ("partKindOf", &[Whole("type")], By(|a| match whole(at(&a, 0)) {
        Some(t) if (0.0..=255.0).contains(&t) => core("h:parts.partKindOf", a),
        _ => Ok(Value::Null),
    })),
    ("companionPathOf", &[Text("designPath")], To("h:index.companionPathOf")),
    ("partName", &[C, Id("id")], To("h:part-names.partName")),
    ("qualityOf", &[C], To("h:systems.qualityOf")),
    ("newPartTypeOf", &[C], To("h:new-part-type.newPartTypeOf")),
    ("doorNarrowNote", &[], To("h:door-builder.doorNarrowNote")),
    ("nameDoorSides", &[], To("h:door-builder.nameDoorSides")),
    ("doorAddedNote", &[], To("h:door-builder.doorAddedNote")),
    ("libraryIdOfText", &[], By(|a| if plain::is_text(at(&a, 0)) { core("h:prop-library.libraryIdOfText", a) } else { Ok(Value::Null) })),
    ("libraryPathProblem", &[], To("h:placed-props.libraryPathProblem")),
    ("unlistedPartTypes", &[], To("h:prop-part-types.unlistedPartTypes")),
    ("volumeName", &[], To("h:systems-edits.volumeName")),
    ("allocatedTotal", &[Volumes], To("h:volumes.allocatedTotal")),
    ("fitToHull", &[Volumes, Whole("hullVolume")], To("h:volumes.fitToHull")),
    ("moduleInfo", &[Whole("cid")], By(|a| numbered("h:modules.moduleInfo", 0, a, Value::Null))),
    ("modulesFor", &[], To("h:systems-edits.modulesOfSlot")),
    ("modulesForSystem", &[Text("system")], To("h:modules.modulesForSystem")),
    ("finalizeRefusals", &[], To("h:finalize.finalizeRefusals")),
    // Edits over edits, and edits run on a design with no companion.
    ("liveSymmetryEdits", &[], By(|a| own_handles(core("h:live-symmetry.liveSymmetryEdits", live("liveSymmetryEdits", a)?)?))),
    ("liveSymmetrySkipped", &[], By(|a| core("h:live-symmetry.liveSymmetrySkipped", live("liveSymmetrySkipped", a)?))),
    ("handEdits", &[], By(by_hand)),
    ("applyEdit", &[ToKeep], By(apply_edit)),
    ("applyEdits", &[ToKeep], By(apply_edits)),
    // Pictures and layers.
    ("readLayerFiles", &[], By(paint::read_layer_files)),
    ("olderSheets", &[D], By(paint::older_sheets)),
    ("tilesToPack", &[], To("h:layer-copy.tilesToPack")),
    ("layerPng", &[], To("h:files.layerPng")),
    ("pixelDelta", &[], To("h:raster.pixelDelta")),
    ("applyPixels", &[], To("h:raster.applyPixels")),
    ("densityTarget", &[], By(pictures::density_target)),
    ("moduleIconFile", &[Whole("cid")], By(pictures::module_icon_file)),
    ("atlasMaterial", &[], To("h:texture-specs.atlasMaterial")),
    ("atlasMark", &[], To("h:texture-specs.atlasMark")),
    ("sketchMissWhy", &[], By(pictures::sketch_miss_why)),
];

/// The constants, for whoever compares TypeScript's own with them: called with no arguments.
const VALUES: &[(&str, Goes)] = &[
    ("ATLAS_DEFAULTS", To("h:texture-specs.ATLAS_DEFAULTS")),
    ("ATLAS_MARK_SCHEMA", To("h:texture-specs.ATLAS_MARK_SCHEMA")),
    ("ATLAS_MATERIAL_SCHEMA", To("h:texture-specs.ATLAS_MATERIAL_SCHEMA")),
    ("AUTO_VIEW_FOV_DEG", To("h:auto-density.AUTO_VIEW_FOV_DEG")),
    ("AUTO_VIEW_PX", To("h:auto-density.AUTO_VIEW_PX")),
    ("BIT_HIDE", To("h:parts.BIT_HIDE")),
    ("BIT_LOCK", To("h:parts.BIT_LOCK")),
    ("BOARDING_FT", To("h:auto-density.BOARDING_FT")),
    ("CHOICES", To("h:settings.CHOICES")),
    ("CLEARANCES", To("h:clearances.CLEARANCES")),
    ("CREW_JOBS", To("h:crew-roles.CREW_JOBS")),
    ("DEFAULT_EYE_FT", To("h:eye-height.DEFAULT_EYE_FT")),
    ("DEFAULT_PINS", To("h:surface.DEFAULT_PINS")),
    ("DEFAULT_QUAD_SIZE_FT", To("h:clearances.DEFAULT_QUAD_SIZE_FT")),
    ("DEFAULT_QUALITY", To("h:systems.DEFAULT_QUALITY")),
    ("DEFAULT_RINGS", To("h:shapes.DEFAULT_RINGS")),
    ("DEFAULT_SEGMENTS", To("h:shapes.DEFAULT_SEGMENTS")),
    ("DESIGN_MODULE_SLOTS", To("h:systems-edits.DESIGN_MODULE_SLOTS")),
    ("DETAIL_WEIGHT", To("h:surface-uv.DETAIL_WEIGHT")),
    ("DOOR_LEVEL_NOTE", To("h:door-builder.DOOR_LEVEL_NOTE")),
    ("DOOR_MOTION_DIAGNOSTIC_IDS", To("h:diagnostics-door-motion.DOOR_MOTION_DIAGNOSTIC_IDS")),
    ("DOOR_MOTION_WITH_KEPT_STATES", To("h:door-builder.DOOR_MOTION_WITH_KEPT_STATES")),
    ("DOOR_NO_POCKET_NOTE", To("h:door-builder.DOOR_NO_POCKET_NOTE")),
    ("DOOR_PLAY_SIZES", To("h:diagnostics-door-motion.DOOR_PLAY_SIZES")),
    ("DOOR_SIDES_NOTE", To("h:door-builder.DOOR_SIDES_NOTE")),
    ("DOOR_STATES", To("h:state-parts.DOOR_STATES")),
    ("DOOR_WALL_NOTE", To("h:door-builder.DOOR_WALL_NOTE")),
    ("EFFECT_CLOCK_START", To("h:effect-clock.EFFECT_CLOCK_START")),
    ("EFFECT_FRAMES_PER_SEC", To("h:effect-clock.EFFECT_FRAMES_PER_SEC")),
    ("EMPTY_COMPANION", To("h:index.EMPTY_COMPANION")),
    ("EXTRUDE_FIN_NOTE", To("h:extrude-edges.EXTRUDE_FIN_NOTE")),
    ("FLAT_MEAN_STRETCH", To("h:charts.FLAT_MEAN_STRETCH")),
    ("FLIGHT_JOBS", To("h:crew-roles.FLIGHT_JOBS")),
    ("FLIGHT_STATE", To("h:state.FLIGHT_STATE")),
    ("FUZZ", To("h:rasterise.FUZZ")),
    ("GEAR_STATES", To("h:state-parts.GEAR_STATES")),
    ("HULL_VOLUME_NOTE", To("h:join.HULL_VOLUME_NOTE")),
    ("ICON_PART_TYPES", To("h:icon-parts.ICON_PART_TYPES")),
    ("LANDING_ORIENTATIONS", To("h:design-fields.LANDING_ORIENTATIONS")),
    ("LANDED_STATE", To("h:state.LANDED_STATE")),
    ("LIBRARY_COLOURS", To("h:textures.LIBRARY_COLOURS")),
    ("LIFT_STATES", To("h:state-parts.LIFT_STATES")),
    ("LIVE_SYMMETRY_OPS", To("h:live-symmetry.LIVE_SYMMETRY_OPS")),
    ("LOOKS", To("h:textures.LOOKS")),
    ("MAX_ARRAY_COUNT", To("h:shapes.MAX_ARRAY_COUNT")),
    ("MAX_FILE_BYTES", To("h:index.MAX_FILE_BYTES")),
    ("MAX_LAYER_FILES", To("h:files.MAX_LAYER_FILES")),
    ("MAX_LAYER_FILE_BYTES", To("h:files.MAX_LAYER_FILE_BYTES")),
    ("MAX_LOFT_POINTS", To("h:shapes.MAX_LOFT_POINTS")),
    ("MAX_PROFILE_POINTS", To("h:shapes.MAX_PROFILE_POINTS")),
    ("MAX_REVOLVE_POINTS", To("h:shapes.MAX_REVOLVE_POINTS")),
    ("MAX_RINGS", To("h:shapes.MAX_RINGS")),
    ("MAX_SEGMENTS", To("h:shapes.MAX_SEGMENTS")),
    ("MAX_SHAPE_TRIANGLES", To("h:triangle-budget.MAX_SHAPE_TRIANGLES")),
    ("MAX_SIDES", To("h:shapes.MAX_SIDES")),
    ("MIN_RINGS", To("h:shapes.MIN_RINGS")),
    ("MIN_SEGMENTS", To("h:shapes.MIN_SEGMENTS")),
    ("ORBIT_ORIENTATIONS", To("h:design-fields.ORBIT_ORIENTATIONS")),
    ("PART_NAME_MAX", To("h:part-names.PART_NAME_MAX")),
    ("PART_REFERENCE", To("h:parts.PART_REFERENCE")),
    ("PART_TYPES", To("h:part-types.PART_TYPES")),
    ("PLANNER_CALL_PIXELS", To("h:image.PLANNER_CALL_PIXELS")),
    ("PLANNER_DEFAULTS", To("h:texture-specs.PLANNER_DEFAULTS")),
    ("PROBLEM_IDS", To("h:catalogue.PROBLEM_IDS")),
    ("PROP_PART_TYPES", To("h:prop-part-types.PROP_PART_TYPES")),
    ("PROP_REFUSED", To("h:prop-part-types.PROP_REFUSED")),
    ("REPAIRS", To("h:repairs.REPAIRS")),
    ("REPAIR_FOR", To("h:catalogue.REPAIR_FOR")),
    ("SETTING_ALIASES", To("h:settings.SETTING_ALIASES")),
    ("SET_PART_MAX_FT", To("h:station-sets.SET_PART_MAX_FT")),
    ("SET_REACH_FT", To("h:station-sets.SET_REACH_FT")),
    ("SNAP_FT", To("h:kernel.SNAP_FT")),
    ("SPACECRAFT_STRUCTURES", To("h:design-fields.SPACECRAFT_STRUCTURES")),
    ("STREAMLINING", To("h:design-fields.STREAMLINING")),
    ("TEXTURE_LIBRARY", To("h:textures.TEXTURE_LIBRARY")),
    ("TEXTURE_REQUEST_SCHEMA", To("h:texture-specs.TEXTURE_REQUEST_SCHEMA")),
    ("TEXTURE_TECHNIQUES", To("h:textures.TEXTURE_TECHNIQUES")),
    ("THEMED_FACES_NOTE", To("h:theme.THEMED_FACES_NOTE")),
    ("TURRET_PIECES", To("h:transform.TURRET_PIECES")),
    ("VIEW_NAMES", To("h:cameras.VIEW_NAMES")),
    ("applyPoint", To("h:mat4.applyPoint")),
    ("array", To("h:shapes.array")),
    ("bevelFaces", To("h:bevel.bevelFaces")),
    ("blendProfiles", To("h:profiles.blendProfiles")),
    ("booleanFaces", To("h:boolean.booleanFaces")),
    ("box", To("h:shapes.box")),
    ("bridgeFaces", To("h:bridge.bridgeFaces")),
    ("capsule", To("h:shapes.capsule")),
    ("chamferedProfile", To("h:profiles.chamferedProfile")),
    ("cone", To("h:shapes.cone")),
    ("cylinder", To("h:shapes.cylinder")),
    ("decimateFaces", To("h:decimate.decimateFaces")),
    ("deformFaces", To("h:deform.deformFaces")),
    ("edgeLoop", To("h:elements.edgeLoop")),
    ("ellipseProfile", To("h:profiles.ellipseProfile")),
    ("extrude", To("h:shapes.extrude")),
    ("faceLoop", To("h:elements.faceLoop")),
    ("filletFaces", To("h:fillet.filletFaces")),
    ("identity", To("h:mat4.identity")),
    ("insetFaces", To("h:inset.insetFaces")),
    ("loft", To("h:shapes.loft")),
    ("loopCutFaces", To("h:loop-cut.loopCutFaces")),
    ("mergeFlatFaces", To("h:merge-flat.mergeFlatFaces")),
    ("mesh", To("h:shapes.mesh")),
    ("meshTopology", To("h:elements.meshTopology")),
    ("mirror", To("h:shapes.mirror")),
    ("mirrorProfile", To("h:profiles.mirrorProfile")),
    ("multiply", To("h:mat4.multiply")),
    ("offsetProfile", To("h:profiles.offsetProfile")),
    ("partReference", To("h:parts.partReference")),
    ("partTypeName", To("h:parts.partTypeName")),
    ("plateFaces", To("h:plates.plateFaces")),
    ("profileBends", To("h:profiles.profileBends")),
    ("pushPullFaces", To("h:push-pull.pushPullFaces")),
    ("radialArray", To("h:array.radialArray")),
    ("resampleProfile", To("h:profiles.resampleProfile")),
    ("reverseFacing", To("h:shapes.reverseFacing")),
    ("revolve", To("h:shapes.revolve")),
    ("rotation", To("h:mat4.rotation")),
    ("roundedRectProfile", To("h:profiles.roundedRectProfile")),
    ("scaling", To("h:mat4.scaling")),
    ("sectionLoft", To("h:loft.sectionLoft")),
    ("shellFaces", To("h:shell.shellFaces")),
    ("similarFaces", To("h:similar.similarFaces")),
    ("sliceFaces", To("h:slice.sliceFaces")),
    ("sphere", To("h:shapes.sphere")),
    ("splineProfile", To("h:profiles.splineProfile")),
    ("staleNormalCorners", To("h:relight.staleNormalCorners")),
    ("subdivideFaces", To("h:subdivide.subdivideFaces")),
    ("symmetrizeFaces", To("h:symmetry.symmetrizeFaces")),
    ("torus", To("h:shapes.torus")),
    ("transformFaces", To("h:transform.transformFaces")),
    ("translation", To("h:mat4.translation")),
    ("wedge", To("h:shapes.wedge")),
    ("FLOOR_CUT_ABOVE_FT", By(|_| Ok(num(FLOOR_CUT_ABOVE_FT)))),
    ("EDIT_OPS", By(|_| Ok(edit_ops(|r| r.side == Side::Design)))),
    ("EDIT_SIGNATURES", By(edit_signatures)),
    ("HULL_SHAPE_OPS", By(|_| Ok(edit_ops(OpRow::follows)))),
    ("FIT_DEFAULTS", By(|_| Ok(interior::fit_defaults()))),
    ("INTERIOR_CHECKS", By(|_| Ok(interior::checks()))),
    ("TURNS_PER_PATCH_DEG", By(|_| Ok(view::nums(&crate::interior::costs::TURNS_PER_PATCH_DEG)))),
    ("MAX_IMAGE_PIXELS", By(|_| Ok(num(IMAGE_CALL_PIXELS)))),
    ("REFERENCE_VIEWS", By(|_| Ok(texts(FIT_VIEWS.iter().copied())))),
    ("REPORT_SECTIONS", By(|_| Ok(texts(REPORT_SECTIONS.iter().map(|s| s.name()))))),
    ("SCREEN_LAYOUTS", By(|_| Ok(object(screen_layouts().iter().map(|(k, l)| (*k, object([("aspect", view::nums(&l.aspect)), ("title", text(l.title))]))))))),
    ("SCREEN_OPTION_SCHEMA", By(|_| Ok(bag_schema(SCREEN_OPTION_FIELDS, "renderScreen's options")))),
    ("TEXTURE_OPTION_SCHEMAS", By(|_| Ok(object(TEXTURE_OPTION_FIELDS.iter().map(|(k, f)| (*k, bag_schema(f, &format!("{k}'s options")))))))),
];

/// Those that take a null argument as one left out (api/index.ts `relax`).
const RELAXED: [&str; 55] = [
    "identity", "translation", "scaling", "rotation", "multiply", "applyPoint", "box", "wedge", "cylinder", "cone", "sphere", "capsule", "torus",
    "extrude", "loft", "revolve", "mirror", "array", "mesh", "roundedRectProfile", "chamferedProfile", "splineProfile", "mirrorProfile",
    "resampleProfile", "ellipseProfile", "profilePoints", "blendProfiles", "offsetProfile", "profileBends", "sectionLoft", "sliceFaces",
    "booleanFaces", "mergeFlatFaces", "plateFaces", "loopCutFaces", "meshTopology", "edgeLoop", "faceLoop", "similarFaces", "staleNormalCorners",
    "pushPullFaces", "insetFaces", "subdivideFaces", "bevelFaces", "filletFaces", "bridgeFaces", "deformFaces", "decimateFaces", "shellFaces",
    "symmetrizeFaces", "radialArray", "transformFaces", "reverseFacing", "partReference", "partTypeName",
];

fn go((name, asks, goes): &Row, mut args: Vec<Value>) -> Res<Value> {
    if args.len() < asks.len() {
        args.resize(asks.len(), Value::Undef);
    }
    for (a, ask) in args.iter_mut().zip(*asks) {
        ask.check(name, a)?;
    }
    goes.go(args)
}

fn texts<'a>(l: impl IntoIterator<Item = &'a str>) -> Value {
    Value::List(l.into_iter().map(text).collect())
}
fn edit_ops(which: fn(&OpRow) -> bool) -> Value {
    texts(offered().filter(|r| which(r)).map(|r| r.name))
}
fn edit_signatures(_: Vec<Value>) -> Res<Value> {
    let arg = |a: &Arg| object([("name", text(a.name)), ("kind", text(kind_name(a.kind))), ("optional", Value::Bool(a.optional))]);
    Ok(object(offered().filter(|r| r.side == Side::Design).map(|r| (r.name, Value::List(r.args.iter().map(arg).collect())))))
}
fn kind_name(k: ArgKind) -> &'static str {
    match k {
        ArgKind::Part => "part",
        ArgKind::Id => "id",
        ArgKind::Ids => "ids",
        ArgKind::Matrix => "matrix",
        ArgKind::Faces => "faces",
        ArgKind::Object => "object",
        ArgKind::Whole => "whole",
        ArgKind::Number => "number",
        ArgKind::Text => "text",
        ArgKind::TypeName => "typeName",
        ArgKind::FaceIndices => "faceIndices",
        ArgKind::Any => "any",
    }
}
