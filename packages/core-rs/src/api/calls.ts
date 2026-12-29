// SPDX-License-Identifier: MIT
// The api's functions that Rust answers, by name (rust/src/api/ops/call.rs): each checks nothing here and hands on what
// it was given. One that needs more than that (a callback, an
// iterator, the page's own objects) is `later` here, and stays TypeScript over the ops.
import { SohError } from '../errors';
import { ask, instanceNow, isLive, isReady, op, whenGone } from './core';
import { BIT_HIDE, BIT_LOCK, EFFECT_FRAMES_PER_SEC, EMPTY_COMPANION, MAX_IMAGE_PIXELS } from './constants';
import { isHeld, keptWithPart, partOf, withoutFaces } from './design';
import type { Ops } from './ops';
import { applyDeltas, deltasOf } from './pixels';
import type {
  Allocation, AtlasMark, AtlasMarkSpec, AtlasMaterial, AtlasMaterialSpec, AtlasOptions, AtlasPattern, AtlasPlan, AutoDensity, Box, CheckDelta, CheckResult,
  CombatValues, CommittedSheets, Companion, CompanionEdit, CompressedSizeCheck, CrewRoles, CrewSpot, DensityRole, Design, DesignFields,
  DesignModuleSlot, DesignPatch, DesignState, DesignerFaces, DoorAddedPart, DoorDefaults, DoorInfo, DoorRecord, DrawnFrom, DrawnPicture, Edit, EditLights, EditResult, ExportedFaces, ExportOptions, Face,
  FaceAttributes, FaceColourOptions, FaceFigures, FaceRef, FaceTexture, FinalizeResult, FinalizeStep, FitReport, HullVolumeParts, ImageCallBudget,
  ImageCompressor, ImagePreview, ImportOptions, ImportReport, Island, KitPiece, KitPlacement, LaidLayer, LayerBytes, LayerTrouble, LeafFrame, LibraryInput, LibraryRef, MaskAsIf,
  LiftStop, LiveSymmetry, Mat4, MeasureFacts, MemoryReport, MeshElements, MirrorPlane, MisplacedLayers, ModuleInfo, ModuleSystemName, NewPartOptions, NewPartType, OffsetSearch,
  OwnedJob, OwnedState, PackOptions, PackPlan, PaletteReport, RoomOffers, Part, PartFamily, PartGeometry, PartKind, PartModule, PartOverride, PathBlock, PathGraph, PathNetwork,
  PictureOptions, PixelDelta, PlacedPart, PlacedProp, PlacedProps, PlacedRooms, PlacingCost, PlannedSlot, PlateScreen, ProbeEnd, Problem, PropDef, PropLibrary, PropListing,
  PropPlacement, PropStatus, PropTarget, Raster, Rebalanced, RecoveryLeftOut, ReferenceFit, ReferenceFitOptions, ReferenceImage, ReferencePlane, ReferenceView,
  RenderOptions, ReportLine, ReportSection, RoomsEntry, Route, RouteExplanation, SavedProbe, ScreenLayoutName, ScreenOptions, ScreenOutline, ScreenPlateOptions,
  SeamEdge, SettingSpec, SettingValue, ShapeName, ShipReport, SightOptions, SightReport, SizeRule, Sketch, SlotRow, StackDrawer, StaleEntry, StationSet,
  StationSetChange, StoredStates, SurfaceEntry, SurfaceHit, SurfaceRay, SurfaceSources, TextureKind, TextureOptions, TextureRequest, ThemeColors, TroubledLayers, TurretPiece, UvCornerRef,
  UvLayer, UvReport, UvSelection, Vec3, ViewCone, ViewConeOptions, ViewName, VoidKind, VolumeKey,
} from './types/api';
import type { BooleanMode } from './types/build/hull/boolean';
import type { DecimateStop } from './types/build/hull/decimate';
import type { FILLET_PAINTS } from './types/build/hull/fillet-trim';
import type { LoftCaps } from './types/build/hull/loft';
import type { ProfileSpec } from './types/build/hull/profiles';
import type { SimilarBy } from './types/build/hull/similar';
import type { IgnoreMark, ModPackRef } from './types/companion';
import type { Axis, Shading, Vec2, WedgeSlope } from './types/build/shapes';
import type { FaceOwn } from './types/companion/surface-uv';
import type { FaceType } from './types/format/geometry';
import type { Placement, ReferenceFamily } from './types/knowledge/parts';
import type { EffectClock, EffectState } from './types/render/effect-clock';
import type { FaceColour } from './types/render/face-colours';
import type { LibraryTextureRule } from './types/render/library';
import type { OwnPicture, OwnTextureImage } from './types/render/own-image';
import type { LibraryTextureImage, SlotSource } from './types/render/sampler';
import type { FacesWhere, Fade, Rgb, SystemName, TieOptions } from './types/texture/finish';
import type { RGBA } from './types/texture/image';

/**
 * Reads a .SoH file's bytes into a design. Throws SohError when the bytes are not a design this library can read,
 * and for a building design: this tool doesn't support buildings yet (they come after v1).
 */
export function loadDesign(bytes: Uint8Array): Design {
  return ask('loadDesign', [bytes]);
}

/**
 * diffDesign(before, after): what changed from `before` to `after`, as a patch for patchDesign. Parts are compared by
 * identity (===), never by id, since ids can repeat. An empty patch when they are the same object. The patch holds the
 * new parts themselves; it must not be mutated.
 */
export function diffDesign(before: Design, after: Design): DesignPatch {
  return ask('diffDesign', [before, after]);
}

/**
 * sharedBufferViews(value, limit?): where in `value` (a design, a patch, any message) a typed array is a view into a
 * larger buffer, as paths with sizes; at most `limit` (10). Structured clone copies such a view with its whole buffer,
 * so a value sent to another thread or process should give an empty list. For checks in tests and development.
 */
export function sharedBufferViews(value: unknown, limit?: number): string[] {
  const most = limit ?? 10;
  const out: string[] = [];
  const seen = new Set<object>();
  const walk = (v: unknown, path: string): void => {
    if (out.length >= most || v === null || typeof v !== 'object' || seen.has(v)) return;
    seen.add(v);
    if (ArrayBuffer.isView(v)) {
      if (v.byteLength !== v.buffer.byteLength) out.push(`${path || '(value)'}: ${v.byteLength} of ${v.buffer.byteLength} bytes`);
    } else if (v instanceof ArrayBuffer) return;
    else if (v instanceof Map) for (const [k, x] of v) walk(x, `${path}.get(${String(k)})`);
    else if (v instanceof Set) for (const x of v) walk(x, `${path}{}`);
    else if (Array.isArray(v)) v.forEach((x, i) => walk(x, `${path}[${i}]`));
    else for (const [k, x] of Object.entries(v)) walk(x, path ? `${path}.${k}` : k);
  };
  walk(value, '');
  return out;
}

/**
 * patchDesign(before, patch): the design `patch` (from diffDesign(before, after)) turns `before` into. `before` itself
 * for an empty patch; the parts the patch keeps are `before`'s own objects. A patch that names a part index `before`
 * lacks is for another design: a SohError. The new design must not be mutated (see the file header).
 */
export function patchDesign(before: Design, patch: DesignPatch): Design {
  return ask('patchDesign', [before, patch]);
}

/** A design as .SoH file bytes (file version 2 by default, as the game writes; 1 for the older container). A building is refused. */
export function saveDesign(d: Design, fileVersion?: 1 | 2 | null): Uint8Array {
  return ask('saveDesign', [d, fileVersion]);
}

/**
 * newDesign(kind, name?): a new, empty 'spacecraft', as the game's designer starts one: no parts, the default texture
 * palette and properties, at the versions the game writes. Named `name`, or "New Spacecraft". A 'building' is
 * refused for now: this tool doesn't support buildings yet (they come after v1). Must not be mutated (see the file
 * header).
 */
export function newDesign(kind: 'spacecraft' | 'building', name?: string | null): Design {
  return ask('newDesign', [kind, name]);
}

/** Whether a withShapeBudget is under way. */
let sharing = false;

/**
 * Runs `run` with one triangle budget (MAX_SHAPE_TRIANGLES) for every edit's faces as shapes built while it runs, so
 * several edits made one after another, such as a script's, can't each build a full budget. Inside another
 * withShapeBudget it shares that one's total. Host only: it takes a function.
 */
export function withShapeBudget<T>(run: () => T): T {
  if (sharing) return run();
  op('read.budget', { shared: true });
  sharing = true;
  try {
    return run();
  } finally {
    sharing = false;
    // After a crash there is none to give back.
    if (isReady()) op('read.budget', { shared: false });
  }
}

/**
 * shapeFaces(shape, args): one shape's faces, by the same builders and checks as an edit's { shapes } (editFaces), so
 * the app's Add menu builds what add_part_of_type's shapes build. A refusal names the shape: "shapeFaces (capsule): ...".
 */
export function shapeFaces(shape: ShapeName, args: readonly unknown[]): readonly Face[] {
  return ask('shapeFaces', [shape, args]);
}

/**
 * The design after one edit, and what changed. Pure: `d` is left as it is. Throws SohError when the edit is refused.
 * The new design must not be mutated (see the file header).
 */
export function applyEdit(d: Design, e: Edit): EditResult {
  return ask('applyEdit', [d, e]);
}

/**
 * The design after several edits in turn, each made on the design the one before left, as one step, and what they
 * changed together. All or nothing: when any edit is malformed or refused, a SohError says which ("edit 2
 * (deletePart): ..."), keeping the value the refusal names as data (its suggest), and nothing is applied. The new design must not be mutated (see the file header).
 */
export function applyEdits(d: Design, edits: readonly Edit[]): EditResult {
  return ask('applyEdits', [d, edits]);
}

/**
 * kitPieces(library): the pieces of a kit library design: every group name its parts carry (an empty name is none, as
 * in the game; names are told apart exactly, case and all), in the order each first appears, with its parts' ids and the
 * box round their faces ({ min, max }, feet; [0, 0, 0] to [0, 0, 0] for a piece with no faces). Pieces are what
 * importMesh's `group` makes: import each into one library design, then place them with placeKit.
 */
export function kitPieces(library: Design): readonly KitPiece[] {
  return ask('kitPieces', [library]);
}

/**
 * Edit placeKit(library, placements): copies kit pieces (kitPieces) from the `library` design into this one, in one
 * undoable step. Each placement { piece, matrix, group } copies every part of the piece under the lowest free ids,
 * moved by `matrix` as transformParts moves a part (normals by the inverse transpose; a mirror re-winds each triangle so
 * its facing is kept, every corner's UV, glow and normal going with it), with its part references cleared (a kit piece
 * is never associated with another part: an associated Mesh is hidden in flight) and in group `group` (a room's name,
 * whose Room part lights it). Face attributes are kept but for the slot. The pictures the faces show go onto shared sheets
 * of the palette in the same step, their UVs with them, but for those this design has already; a library texture, or an
 * image that repeats on its faces, takes a free slot of its own unless a slot here shows it. When the slots run out the
 * whole palette is packed. The change, then a design change, has notes saying so. Refuses, changing nothing, when it
 * doesn't fit even packed, saying how many slots are missing; and refuses an
 * unknown piece, a piece holding a Room part (the game would draw the room's kit once more for each), a matrix that
 * can't move parts, an empty group, and placements past the game's 65,534 parts.
 */
export function placeKit(library: Design, placements: readonly KitPlacement[], game?: string | null): Edit {
  return ask('placeKit', [library, placements, game]);
}

/**
 * Edit placeProps(lib, placements, linked?): places props from prop library `lib` ({ design, companion, path }, the
 * path relative to this design's folder) in one undoable step. Each placement { prop, matrix, roomGroup, backGroup? }
 * copies the prop's members under the lowest free ids, measured from the prop's frame and moved by `matrix` as
 * transformParts moves a part; ties among them are renumbered and other references cleared, as pasteParts does; the
 * pictures they show go onto shared sheets, as placeKit's do, and none comes twice (placingCost tells what it costs). Room parts (Mesh decor, a door's doorway void and
 * lining) take `roomGroup` (null keeps the library's, with a note); a door prop's parts on its back side take
 * `backGroup`; a Door's record is copied with the door, and a note says its walk path isn't joined to the rooms' paths.
 * Linked (the default) also keeps the library ref, the prop as read and one placed prop per placement in the companion's
 * `props`; a prop the library has changed since this design read it is placed as last read, with a note, so every copy
 * stays one prop for the next update. `linked` false appends: the same parts, no record of the library. Refused,
 * changing nothing, for no placements, into a prop library, from a design with no props, for an unknown prop (naming
 * the props), for a prop holding a part a prop can't hold, and for pasteParts' refusals (matrix, parts limit,
 * triangles, slots).
 */
export function placeProps(lib: LibraryInput, placements: readonly PropPlacement[], linked?: boolean): Edit {
  return ask('placeProps', [lib, placements, linked]);
}

/**
 * Edit revertPropOverrides(target): Revert Overrides on placed prop `target.placed` (every overridden part set back to
 * the library as this design last read it, moved by its placement, and the members deleted here placed again under the
 * lowest free ids, which can be a deleted part's own) or on one placed part `target.part`. Reverted parts keep their ids, groups and settings: only faces are set (every
 * state of a door, a path's ends); a reverted door's record is set back with its states. One undo step, "Revert
 * Overrides". Refused for a part outside every linked placed prop and for a target with nothing to revert. It reads the
 * design's placed props, so it runs on the design with its companion (DesignDocument, the tools' edit tools): applyEdit
 * and applyEdits, and so run_script, refuse it with PROPS_COMPANION_NEEDED's words.
 */
export function revertPropOverrides(target: PropTarget): Edit {
  const t: unknown = target;
  // A field of the target that doesn't fit is refused when the edit runs.
  if (t === null || typeof t !== 'object' || Array.isArray(t)) throw new SohError("revertPropOverrides: target must be { placed: 'placed-1' } (a placed prop) or { part: 12 } (one placed part)");
  return ask('revertPropOverrides', [target]);
}

/**
 * Edit updateProps(libs, only?): brings the placed props of the library refs `libs` names (ref key to the library as
 * read now, { design, companion, path }) up to their library, each prop propStatus calls 'outOfDate'; `only` limits it
 * to those prop keys. Members match by stable id: a placed part follows the library's shape and paint unless it has a
 * local change, local paint is kept over a new shape and a local shape takes the new paint face by face where faces
 * correspond, else the part stays as it is with a note; a member new in the library is placed by the placed prop's
 * frame and room groups (unless deleted here); one gone from it is removed, or stays as a plain part when it has a local
 * change, with a note. Placement, groups, settings, a door's stored state and each part's hide and lock bits stay; a
 * door's record follows its states into the placement, its sides kept. Then the prop's cache is replaced. Props no
 * longer in their library, or whose ref leads to another library, are left with a note. One undo step, "Update Props";
 * no step when every prop is current. It reads the design's placed props, so it runs on the design with its companion:
 * applyEdit and applyEdits, and so run_script, refuse it with PROPS_COMPANION_NEEDED's words.
 */
export function updateProps(libs: Readonly<Record<string, LibraryInput>>, only?: readonly string[]): Edit {
  const l: unknown = libs;
  // A library in it that is none is refused when the edit runs.
  if (l === null || typeof l !== 'object' || Array.isArray(l)) throw new SohError("updateProps: libs must be an object of library ref keys to libraries as read, like { 'lib-1': { design, companion, path } }");
  return ask('updateProps', [libs, only]);
}

/**
 * propsIn(lib): prop library `lib`'s props in key order, each { key, name, partIds, bounds, problem }: its member part
 * ids, the box round its faces in its own frame (where a placement's matrix starts from), and why it can't be placed, or
 * null. Refused for a library whose companion holds no props.
 */
export function propsIn(lib: LibraryInput): readonly PropListing[] {
  return ask('propsIn', [lib]);
}

/**
 * placedRooms(design, lib, prop, matrix, companion?): the rooms prop `prop` takes where `matrix` would place it in `design`, the one
 * answer Add › Prop, a linked paste and place_prop all give a placement: a door prop's two sides (the door builder's
 * side detection from its record's stored facing), any other prop the room holding its own middle (a prop in a doorway:
 * the room on the side of the door its middle stands on, the front when exactly in the middle: the door's stored front
 * when `companion`, the design's, holds its record). A side with no room is null, so its room parts keep the library's
 * group, and is listed in `unfound`.
 */
export function placedRooms(d: Design, lib: LibraryInput, prop: string, matrix: Mat4, companion?: Companion): PlacedRooms {
  return ask('placedRooms', [d, lib, prop, matrix, companion]);
}

/**
 * placingCost(design, companion, lib, props): what placing the props `props` (keys of `lib`) would do to the palette, changing
 * nothing. placeProps does it in its own step: their pictures go onto shared sheets, but for those the design has already.
 * Throws placeProps' refusal when they don't fit, even with everything packed.
 */
export function placingCost(d: Design, companion: Companion, lib: LibraryInput, props: readonly string[]): PlacingCost {
  return ask('placingCost', [d, companion, lib, props]);
}

/**
 * doorPropRooms(design, lib, prop, matrix): a door prop's two rooms where `matrix` would place it in `design`, front
 * first, as placedRooms finds them (each the group of the Room part whose room void the door builder's side detection
 * finds on that side, the door's front its record's stored facing), or null for a side not found or Outside. Null for
 * a prop with no door.
 */
export function doorPropRooms(d: Design, lib: LibraryInput, prop: string, matrix: Mat4): [string | null, string | null] | null {
  return ask('doorPropRooms', [d, lib, prop, matrix]);
}

/**
 * clipOf(design, ids): a clip of the parts `ids` for pasteParts: the design with its header (so its palette) and only
 * those parts, in file order (of a repeated id, the one the game holds). Refused for an empty list or an id the design
 * doesn't hold. saveDesign turns it into bytes and loadDesign back, so a clip can be kept as a file or passed between
 * windows.
 */
export function clipOf(d: Design, ids: readonly number[]): Design {
  return ask('clipOf', [d, ids]);
}

/** clipCenter(clip): the center of the box round a clip's faces (a state part's every state), feet; [0, 0, 0] when it has none. */
export function clipCenter(clip: Design): Vec3 {
  return ask('clipCenter', [clip]);
}

/**
 * Edit pasteParts(clip, matrix): copies the parts of `clip` (clipOf) into this design, in one undoable step labeled
 * "Paste" for one part and "Paste N parts" for more. Each is copied under the lowest free id, moved by `matrix` as
 * transformParts moves a part; its faces keep their bytes but for the move and the palette slot. A part reference
 * naming another part of the clip is set to that part's new id, as the game renumbers associations among pasted parts;
 * one naming a part not in the clip is cleared, with a note (the game would keep it, naming an unrelated part in
 * another design). The pictures and textures the faces show come as placeKit brings a library's (refused when they
 * don't fit even packed). A captain's berth or headlight bulb pasted into a design that has one takes its
 * place, keeping its id, as the game's designer does; a hidden or locked one is left as it is and the pasted one left
 * out. Pasted parts are never linked copies and carry no names or live symmetry. Refuses, changing nothing, past the
 * game's 65,534 parts or MAX_SHAPE_TRIANGLES, for a part that can't be moved yet, and for a state part that doesn't
 * decode.
 */
export function pasteParts(clip: Design, matrix: Mat4, game?: string | null, sheets?: string | null): Edit {
  return ask('pasteParts', [clip, matrix, game, sheets]);
}

/**
 * clipSheets(design, companion, ids): what a clip of the parts `ids` takes along besides itself, as text for pasteParts' `sheets`: the
 * sheets painted in layers that they show, layers and all, and the marks and panel lines among them. null when there is nothing of the kind.
 */
export function clipSheets(d: Design, companion: Companion, ids: readonly number[]): string | null {
  return ask('clipSheets', [d, companion, ids]);
}

/**
 * turretPiecePivots(design, id): the point each piece of turret `id` turns and scales about by default: base its base
 * pivot, gun its gun pivot, screen the center of the gunner screen's box (null when it has none), gunner the gunner's
 * place. Null for a part that isn't a turret or can't be read.
 */
export function turretPiecePivots(d: Design, id: number): Readonly<Record<TurretPiece, Vec3 | null>> | null {
  return ask('turretPiecePivots', [d, id]);
}

/**
 * withPngText(png, keyword, text): `png` with one tEXt chunk added straight after IHDR; the image data is untouched.
 * The keyword is 1 to 79 printable Latin-1 characters without leading, trailing or double spaces, and the text Latin-1
 * without NUL (PNG spec 11.3.4.3). Refused for bytes that aren't a PNG starting with IHDR. The library thumbnail's stamp
 * is withPngText(png, LIBRARY_HASH_KEY, sha256 hex of the .SoH file's bytes).
 */
export function withPngText(png: Uint8Array, keyword: string, text: string): Uint8Array {
  return ask('withPngText', [png, keyword, text]);
}

/**
 * Edit importMesh(data, opts): imports a model file's bytes as one undoable step, making Hull parts (`opts.target`
 * 'hull'), which block walking, or Mesh parts ('mesh'), which can be walked through as the game's own import makes
 * them. `opts` is { format: 'obj' | 'stl' | 'gltf' | 'glb', unitsToFeet, upAxis: 'y' | 'z', target, splitComponents?,
 * creaseDeg?, orient?, materials?, materialAttributes?, group?, normals?, glow?, offset? }: the file's units are scaled to feet (3.28083989501312 for metres) and a Y-up file is turned
 * Z-up, then `offset` (a point in feet, [0, 0, 0] when left out) is added to every corner, so the file's origin lands there; its counter-clockwise faces become the game's clockwise ones; triangles degenerate at that scale are dropped;
 * each shell keeps the winding most of its area has and only faces wound against it are turned (`orient` 'keep', the
 * default, so a room box wound to be seen from inside stays so), or with 'outward' a closed shell is also turned to
 * face out (into the hollow when it lies wholly inside an odd number of others: an inner skin, but also a closed box of
 * furniture inside a closed hull with no closed room round it), or with 'file' no face is turned and each keeps the
 * file's winding (for pieces wound exactly as wanted, like interior kit pieces seen from one side); normals are
 * smoothed at `creaseDeg` (40 degrees by default) from the winding, the file's own normals not read unless
 * `normals` is 'file' (then they are kept where the file gives them, OBJ vn or glTF NORMAL, and flipped with a face that is turned); UVs are kept where the file has them
 * (0 elsewhere). For kit pieces: `materials` sends each named material's faces (OBJ usemtl, glTF primitive materials)
 * to a palette slot 0 to 14 (unlisted ones stay on 0; a slot past 14 is refused; materials are told apart by name,
 * so two glTF materials with one name share a slot); `materialAttributes` gives a
 * material's faces a self-illumination or opacity, 0 to 1 (a screen at self-illumination 1, a blended decal at
 * opacity 0.99); `group` puts every part in that group; `glow` makes glTF's COLOR_0 each corner's glow (encoded from
 * linear to sRGB, so it looks as it did in Blender; additive, so a channel below 0 is made 0 and counted). `splitComponents` makes one part per connected piece, refused past the
 * game's 65,534 parts. glTF buffers must be
 * inside the file (data: URIs, or GLB), and its nodes must form disjoint trees. The file is read now, so one past 64 MB
 * or one that can't be read is refused at once, naming its problem, and so is one of more than 7,017,543 triangles
 * (what fits, at 171 bytes a triangle face, under Drydock's safety limit of 1,200,000,000 bytes, ten times the game's),
 * or than the core has memory to build, counted before any face is built; applying the edit refuses, changing nothing, a file of more triangles than fit in
 * what the design has left under that limit, and an import that would take the design past it, naming the triangles,
 * the bytes and the limit. An import past the game's own limit is made: its note says Finalize will refuse the design
 * from 121,200,000 bytes (101 % of the game's 120,000,000-byte limit). previewImport says what it would make and cost first.
 */
export function importMesh(data: Uint8Array, opts: ImportOptions): Edit {
  if (!(data instanceof Uint8Array)) throw new SohError("importMesh: data must be a model file's bytes (a Uint8Array)");
  if (opts === null || typeof opts !== 'object' || Array.isArray(opts)) throw new SohError('importMesh: opts must be an object of names and values, e.g. { name: 1 }');
  return ask('importMesh', [data, opts]);
}

/**
 * Edit splitLengthwise(faces, { strips?, axis? }): divides flat four-sided faces into strips along the part's length
 * (`strips` of them, 2 to 16, or 'auto', as few as it takes), so that panel lines run straight over a tapering nose or
 * tail instead of zig-zagging across each face's diagonal: split first, then autoUV with projection 'wrap' (a texture
 * laid out before the split moves inside the divided faces, by up to a foot on a shuttle's hull; only the corners they
 * had keep their UVs). The shape, the faces' numbers and attributes stay, and what lies over them; the faces beside
 * gain the same corners on their edges. Faces that aren't flat and four-sided are left, as the change's notes say.
 */
export function splitLengthwise(faces: readonly UvSelection[], opts?: {
    readonly strips?: number | 'auto';
    readonly axis?: 'x' | 'y' | 'z' | Vec3;
}): Edit {
  return ask('splitLengthwise', [faces, opts]);
}

/**
 * Edit setCornerGlow(faces, glow, at?): gives the faces' corners glow `glow`, [r, g, b] 0 to 255 (black clears it), or
 * a fade of two: { from, to, values } linearly between two points, { center, radius, values } outward, each held beyond
 * its end. The game adds a corner's glow to its light. With `at`, only the corners at those points (within 1e-4 ft).
 */
export function setCornerGlow(faces: readonly UvSelection[], glow: Rgb | Fade<Rgb>, at?: readonly Vec3[]): Edit {
  return ask('setCornerGlow', [faces, glow, at]);
}

/**
 * Edit setEffectIntensity(faces, value, at?): how strongly the surface effect shows at the faces' corners (1 is the
 * game's default), stored as the game's 32-bit float, or a fade of two values as setCornerGlow's. With `at`, only the
 * corners at those points.
 */
export function setEffectIntensity(faces: readonly UvSelection[], value: number | Fade<number>, at?: readonly Vec3[]): Edit {
  return ask('setEffectIntensity', [faces, value, at]);
}

/**
 * Edit tieToSystem(faces, system, opts?): ties the faces to a ship system so they show its surface effect: FTL drives
 * (1 + the engineer station's effect number), weapons (20 + the fire control station's), transporter pads (10 + the
 * transporter station's), life support 5, the maneuver drive 6, the power plant 7, sensors 8, shields 9, the capacitor
 * 30. For the three numbered ones give opts.station (a part id) or opts.index (1 to 4, or 1 to 10). The effect frame is
 * laid over each face (opts.layout 'frame', or 'flat'), the intensity set to 1 (opts.intensity), and with
 * opts.dimOwnGlow (on by default) the faces' own glow lowered to at most 0.15. null unties (effect 0).
 */
export function tieToSystem(faces: readonly UvSelection[], system: SystemName | null, opts?: TieOptions): Edit {
  return ask('tieToSystem', [faces, system, opts]);
}

/**
 * facesWhere(design, companion, by): the faces of every part and state that match `by`, each criterion given holding:
 * `texture` (an id of the texture list), `slot`, `paint` ([r, g, b] 0 to 255), `effect` (a surface effect number, 0
 * for none) or `look` (a LOOKS name). A selection the finish and UV edits take: one entry a mesh, include 'all'.
 */
export function facesWhere(d: Design, c: Companion, by: FacesWhere): UvSelection[] {
  return ask('facesWhere', [d, c, by]);
}

/**
 * surfaceOf(design, companion): the companion's texture list, or, with none, one derived from the .SoH: a texture a slot
 * (source { slot }), named by its image name, library label or "Hull material", pins [0, 1].
 */
export function surfaceOf(d: Design, c: Companion): SurfaceEntry {
  // The list a companion has is on this side already. Asked for, it would come with every layer's pixels (80 MB for five
  // layers at 2048 px), and the page asks at each picture of a moving slider. Only the places that can't be their
  // textures' own are the module's to say (rust: companion/surface.rs `settled`).
  const s = isObject(c) && isLive(c) && isObject(d) && isLive(d) ? c.surface : undefined;
  if (!s) return ask('surfaceOf', [d, c]);
  const lost = new Set(misplacedLayers(d, c).map((x) => x.texture));
  if (!lost.size) return s;
  return { ...s, textures: s.textures.map((t) => (lost.has(t.id) ? { ...t, place: null } : t)) };
}
const isObject = (v: unknown): v is object => typeof v === 'object' && v !== null;

/**
 * whyNoLayers(design, companion, texture): why texture `texture` can't start layers (startStack), as a sentence, or null
 * when it can. It reads no picture, so a screen can ask for every row: one of the game's own textures answers null, and
 * still needs its picture in startStack's sources (libraryTexturePng).
 */
export function whyNoLayers(d: Design, c: Companion, texture: string): string | null {
  return ask('whyNoLayers', [d, c, texture]);
}

/** committedDesign(design, companion): the design with every sheet that is out of date with its layers committed, on a copy: what a save writes. The design itself when none is. */
export function committedDesign(d: Design, c: Companion): Design {
  return ask('committedDesign', [d, c]);
}

/**
 * committedSheets(design, companion): committedDesign's design, with what a save should say: `notes` on the sheets just
 * drawn (colors that moved, paint a sheet has no room for, a mask that lost its faces) and `uncommitted`, the textures
 * on a slot that keep the sheet they had, as their layers can't be drawn or a shared sheet can't hold them.
 */
export function committedSheets(d: Design, c: Companion): CommittedSheets {
  return ask('committedSheets', [d, c]);
}

/**
 * layerFiles(companion): the files of the textures folder the layers and masks of every paint stack are kept in, those of
 * a stack this version can't use included. No other picture may take one of these names, in any case: two on one file
 * would lock the layers when the design is opened again.
 */
export function layerFiles(c: Companion): string[] {
  return ask('layerFiles', [c]);
}

/** uncommittedTextures(design, companion): the ids of the textures whose sheet is out of date with their layers. One whose layers can't be drawn isn't among them. */
export function uncommittedTextures(d: Design, c: Companion): string[] {
  return ask('uncommittedTextures', [d, c]);
}

/**
 * gutterBox(companion, texture): the box texture `texture`'s piece of a shared sheet is drawn in, its gutters included, as
 * [x0, y0, x1, y1] in the sheet's px from the top left (the ends not in it; it may run past the sheet's edges). A commit
 * fills the gutter with the piece's nearest edge texel. Null for a texture that isn't a piece of a sheet.
 */
export function gutterBox(c: Companion, texture: string): readonly [number, number, number, number] | null {
  return ask('gutterBox', [c, texture]);
}

/**
 * troubledLayers(companion, texture): what keeps texture `texture`'s layers from being drawn, or null when they can be, or it
 * isn't painted in layers. Only layers that show count: hide or remove the ones named and the rest are drawn again.
 */
export function troubledLayers(c: Companion, texture: string): TroubledLayers | null {
  return ask('troubledLayers', [c, texture]);
}

/** The number each layer's pixels, mask or gradient has in the module, and the instance it is in (`read.give`). */
const numbers = new WeakMap<object, { readonly n: number; readonly of: number }>();
let lastNumber = 0;
/** By texture, the numbers its last drawer of a copy was made from: the module holds those and no others. */
const inUse = new Map<string, { readonly of: number; readonly ns: ReadonlySet<number> }>();

/**
 * What `read.stack` is asked with for a companion that isn't the module's own, which would cross whole. A slider makes such
 * a copy at each of its moves: the texture, its stack and the colors go, the pixels of its drawn layers go once and are
 * then named by number, and the rest (every other stack, the unsaved images, the pins) has nothing to do with the picture.
 * One of the module's own ends that: the pixels given are let go of.
 */
function drawnFrom(c: Companion, texture: string, laid: Readonly<Record<string, LaidLayer>> | null): Pick<Ops['read.stack']['ask'], 'companion' | 'laid' | 'pixels'> {
  const now = instanceNow(), ns = new Set<number>(), give: [number, Raster | Uint8Array][] = [];
  const numberOf = (x: Raster | Uint8Array): number => {
    let had = numbers.get(x);
    if (had?.of !== now || ![...inUse.values()].some((u) => u.of === now && u.ns.has(had!.n))) {
      numbers.set(x, (had = { n: ++lastNumber, of: now }));
      give.push([had.n, x]);
    }
    ns.add(had.n);
    return had.n;
  };
  const s = c.surface;
  const t = s?.textures.find((x) => x.id === texture);
  const own = isLive(c) || !s || !t || !('stack' in t.source);
  let ask: ReturnType<typeof drawnFrom> = { companion: c, laid, pixels: null };
  if (!own) {
    const id = t.source.stack, stack = s.stacks?.[id];
    const files = (stack?.layers ?? []).filter((l) => l.visible && l.opacity > 0).flatMap((l) => [l.file, l.mask && 'file' in l.mask ? l.mask.file : undefined]);
    const surface = { textures: [t], pins: [], repeatSize: null, ...(stack && { stacks: { [id]: stack } }), ...(s.colors && { colors: s.colors }) };
    ask = {
      companion: { ...EMPTY_COMPANION, surface },
      laid: laid && Object.fromEntries(Object.entries(laid).map(([k, l]) => [k, { ...(l.mask && { mask: numberOf(l.mask) }), ...(l.fill && { fill: numberOf(l.fill) }) }])),
      pixels: Object.fromEntries(files.flatMap((f) => (f !== undefined && s.pixels?.[f] ? [[f, numberOf(s.pixels[f]!)] as const] : []))),
    };
  }
  const goes = [...inUse].filter(([k]) => own || k === texture), stays = [...inUse].filter(([k]) => !own && k !== texture);
  const kept = new Set([...ns, ...stays.flatMap(([, u]) => [...u.ns])]);
  const back = [...new Set(goes.flatMap(([, u]) => (u.of === now ? [...u.ns] : [])))].filter((n) => !kept.has(n));
  if (give.length || back.length) op('read.give', { give, back });
  for (const [k] of goes) inUse.delete(k);
  if (!own) inUse.set(texture, { of: now, ns });
  return ask;
}

/**
 * stackDrawer(design, companion, texture): texture `texture`'s layers as a drawer of their picture's tiles, in full color, as
 * the layers are now (what Commit now would reduce to the sheet): `draw(i)` is tile `i`'s straight RGBA, 64 texels to a row.
 * `why` is the end of a sentence about the texture when it can't be drawn: it isn't painted in layers, a layer's pixels aren't
 * loaded, or its layers hold something this version can't use. A layer with a face-set mask or a gradient takes about
 * 0.7 s to lay out on a 2048 px sheet: with `laid` (laidLayers' layers, worked out elsewhere) it is taken from there.
 */
export function stackDrawer(d: Design, c: Companion, texture: string, laid?: Readonly<Record<string, LaidLayer>> | null): {
    readonly ok: true;
    readonly drawer: StackDrawer;
} | {
    readonly ok: false;
    readonly why: string;
} {
  const o = op('read.stack', { design: d, ...drawnFrom(c, texture, laid ?? null), texture: typeof texture === 'string' ? texture : '' });
  if (o.why !== null) return { ok: false, why: o.why };
  const { drawer: n, w, h, count } = o;
  const drawer: StackDrawer = { w, h, count, draw: (i) => op('read.stackTile', { drawer: n, tile: i }) };
  const of = instanceNow();
  whenGone(drawer, () => {
    if (isReady() && of === instanceNow()) op('read.stackDrop', { drawer: n });
  });
  return { ok: true, drawer };
}

/**
 * laidLayers(design, companion, texture, have?): the face-set masks and gradients texture `texture`'s layers show, by layer
 * id, for stackDrawer, so a worker can lay them out (about 0.7 s on a 2048 px sheet) and the page only draw. `key` is
 * another whenever they can be; given as `have`, unchanged ones answer `layers: null` at no such cost. Null for a texture
 * with none, or whose layers can't be drawn. `asIf` lays them out as if one layer had a mask it hasn't yet, for a preview.
 * The arrays are core's own: copy them before changing or handing them over.
 */
export function laidLayers(d: Design, c: Companion, texture: string, have?: string | null, asIf?: MaskAsIf | null): {
    readonly key: string;
    readonly layers: Readonly<Record<string, LaidLayer>> | null;
} | null {
  return ask('laidLayers', [d, c, texture, have, asIf]);
}

/**
 * layStep(design, companion, texture): works out one slice (some 50 ms) of the masks by shape texture `texture`'s layers
 * show, and says how much is `done`, of how much. Ask until `done` is `of`, looking in between whether the answer is still
 * wanted; laidLayers, commitDue and a commit then find them done. To stop is to ask no more. Nothing to do answers 1 of 1.
 */
export function layStep(d: Design, c: Companion, texture: string, asIf?: MaskAsIf | null): {
    readonly done: number;
    readonly of: number;
} {
  return ask('layStep', [d, c, texture, asIf]);
}

/**
 * faceMarks(design, faces): faces by their corners, as a layer's mask names them (`{ faces }`, or the `faces` beside its
 * `rules`), from faces by part and number. A face too narrow to be named is left out.
 */
export function faceMarks(d: Design, faces: readonly UvSelection[]): FaceOwn[] {
  return ask('faceMarks', [d, faces]);
}

/**
 * commitDue(design, companion, texture): whether texture `texture`'s sheet is out of date with its layers (uncommittedTextures
 * for one). It hashes every tile it hasn't seen, about 0.13 s for a 2048 px layer: call warmCommitCheck first on a page that
 * must not wait.
 */
export function commitDue(d: Design, c: Companion, texture: string): boolean {
  return ask('commitDue', [d, c, texture]);
}

/**
 * warmCommitCheck(companion, tiles): hashes up to `tiles` layer tiles that commitDue, hasUncommitted and uncommittedTextures
 * would otherwise hash on their first call (each is 16 KB, about 0.13 ms), and answers true when none is left. A screen
 * calls it a slice at a time until it answers true, then asks, so none of its calls is long.
 */
export function warmCommitCheck(c: Companion, tiles: number): boolean {
  return ask('warmCommitCheck', [c, tiles]);
}

/**
 * misplacedLayers(design, companion): the textures painted in layers whose place can't be their own, as a release that
 * doesn't know layers moved the slots: the slot holds no image, or another texture is there. Their layers are drawn
 * nowhere, and surfaceOf gives them no place, until they are put on faces again. Empty for a design that has none.
 */
export function misplacedLayers(d: Design, c: Companion): readonly MisplacedLayers[] {
  return ask('misplacedLayers', [d, c]);
}

/** misplacedNotes(design, companion): what to tell the user of misplacedLayers when a design is opened, a sentence or two each. */
export function misplacedNotes(d: Design, c: Companion): string[] {
  return ask('misplacedNotes', [d, c]);
}

/** hasUncommitted(design, companion): whether any texture's sheet is out of date with its layers (uncommittedTextures has one). */
export function hasUncommitted(d: Design, c: Companion): boolean {
  return ask('hasUncommitted', [d, c]);
}

/**
 * commitAll(design, companion): what brings every sheet up to date with its layers: commitTextures' one edit, or none when
 * no sheet can be. A texture whose layers can't be drawn, or whose shared sheet can't hold them, keeps its sheet, so the
 * edit isn't refused for it; committedSheets names those.
 */
export function commitAll(d: Design, c: Companion): Edit[] {
  return ask('commitAll', [d, c]);
}

/** pixelDelta(before, after): what changed between two sets of layer pixels, tiles compared as objects. Host only. */
export function pixelDelta(before: Readonly<Record<string, Raster>> | undefined, after: Readonly<Record<string, Raster>> | undefined): PixelDelta[] {
  return deltasOf(before, after);
}

/** applyPixels(pixels, deltas): the pixels after pixelDelta's changes; what they don't name stays the same objects. Host only. */
export function applyPixels(p: Readonly<Record<string, Raster>> | undefined, d: readonly PixelDelta[]): Record<string, Raster> {
  return applyDeltas(p, d);
}

/**
 * layerRecords(companion): the file of each paint layer and painted mask this version can use, once each, with the hash the
 * design records for it (null for none).
 */
export function layerRecords(c: Companion): {
    file: string;
    sha256: string | null;
}[] {
  return ask('layerRecords', [c]);
}

/**
 * readLayerFiles(companions, files): the pixels and hashes of the paint layers that aren't loaded, from what was read of
 * their files by the path the companion gives each (one file at a time, say), and those the user should know of. Give
 * the first two to DesignDocument.loadPixels and the last to layerNotes. `companions`: the open design's, or those of
 * every state of its history, the one shown first, so a layer Undo brings back is read too. Host only: they are an open
 * document's own and aren't checked again, as that would read all of them for each file.
 */
export function readLayerFiles(c: Companion | readonly Companion[], files: Readonly<Record<string, LayerBytes>>): {
    pixels: Record<string, Raster>;
    hashes: Record<string, string>;
    trouble: LayerTrouble[];
} {
  return ask('readLayerFiles', [c, files]);
}

/**
 * olderSheets(design, companion, loaded, changed): the names of the textures, whole now that the files `loaded` are in,
 * whose sheet wasn't drawn from their layers, where one of these came from a file in `changed`. Host only.
 */
export function olderSheets(d: Design, c: Companion, loaded: readonly string[], changed: ReadonlySet<string>): string[] {
  return ask('olderSheets', [d, c, loaded, changed]);
}

/**
 * layerNotes(trouble, older?): what the user reads of the layer files in trouble, one line for all in the same trouble, and
 * of the textures whose sheet may be older than their layers.
 */
export function layerNotes(trouble: readonly LayerTrouble[], older?: readonly string[]): string[] {
  return ask('layerNotes', [trouble, older]);
}

/** tilesToPack(pixels, files): how many tiles of those layers a recovery copy still has to pack, about a millisecond each. Host only. */
export function tilesToPack(pixels: Readonly<Record<string, Raster>>, files: readonly string[]): number {
  return ask('tilesToPack', [pixels, files]);
}

/** layerPng(raster): the PNG a layer's file holds. Host only. */
export function layerPng(r: Raster): Uint8Array {
  return ask('layerPng', [r]);
}

/** Edit pinUVs(target, on, layer?, opts?): pins (or unpins) corners ({ corners }) or whole islands ({ islands: ids }) on a layer, so no unwrap moves them; allStates does the same in every other state's same face. */
export function pinUVs(target: {
    readonly corners: readonly UvCornerRef[];
} | {
    readonly islands: readonly string[];
    readonly faces?: readonly UvSelection[];
}, on: boolean, layer?: UvLayer | null, opts?: {
    readonly allStates?: boolean;
} | null): Edit {
  return ask('pinUVs', [target, on, layer, opts]);
}

/** planAtlas(design, companion, target, opts?): what atlasTextures would do, changing nothing: the sheet, density, waste, costs, slots freed, tiling baked flat, faces refused; the sheet as a PNG. */
export function planAtlas(d: Design, c: Companion, target: readonly UvSelection[] | {
    readonly textures: readonly string[];
}, opts?: AtlasOptions | null): AtlasPlan {
  return ask('planAtlas', [d, c, target, opts]);
}

/** autoDensity(design, companion, areaFt2, role, depth): Auto's px per foot for a new sheet of that area, its size and costs, and the cap that bound. */
export function autoDensity(d: Design, c: Companion, areaFt2: number, role: DensityRole, depth: 1 | 8 | 32): AutoDensity {
  return ask('autoDensity', [d, c, areaFt2, role, depth]);
}

/** seenFaces(design, faces): the picked faces seen from outside their parts (26 directions), as `part/state or -/face`, sorted. */
export function seenFaces(d: Design, faces: readonly UvSelection[]): readonly string[] {
  return ask('seenFaces', [d, faces]);
}

/**
 * renderUV(design, companion, faces, opts?): the 2D UV editor's picture of the picked faces as a PNG (their texture, on the
 * Effects layer the first face's effect frame as the view shows it paused (`frame` names it), or
 * a checker; island edges; pinned corners), the slots the faces show, and the slot whose image is drawn behind them
 * (`background`, null for a checker): faces of other slots are drawn over a texture not theirs. The picture keeps the
 * image's proportions, `size` px (512 by default) on its longer side.
 */
export function renderUV(d: Design, c: Companion, faces: readonly UvSelection[], opts?: {
    readonly layer?: UvLayer;
    readonly checker?: boolean;
    readonly size?: number;
} | null): {
    readonly png: Uint8Array;
    readonly slots: readonly number[];
    readonly background: number | null;
    readonly frame: string | null;
} {
  return ask('renderUV', [d, c, faces, opts]);
}

/**
 * uvLayoutImage(design, companion, texture, opts?): the UV islands of every face that shows texture `texture` as a PNG of the
 * texture's own size (a piece of a shared sheet's: the piece), for painting over in another program: their lines, clear
 * behind them. `opts.picture` puts the texture's picture under the lines; `opts.lines` false leaves the lines out. `size` is
 * [width, height].
 */
export function uvLayoutImage(d: Design, c: Companion, texture: string, opts?: {
    readonly lines?: boolean;
    readonly picture?: boolean;
} | null): {
    readonly png: Uint8Array;
    readonly size: readonly [number, number];
} {
  return ask('uvLayoutImage', [d, c, texture, opts]);
}

/** uvIslands(design, companion, faces, layer?): the picked faces' UV islands on a layer (Base by default): ids, faces, bounds, areas, px per foot, stretch, pinned. */
export function uvIslands(d: Design, c: Companion, faces: readonly UvSelection[], layer?: UvLayer | null): readonly Island[] {
  return ask('uvIslands', [d, c, faces, layer]);
}

/**
 * faceFigures(design, companion, faces, layer?): each picked face's px per foot and stretch on a layer (Base by default),
 * as an island of that face alone measures, with `target`, the px per foot Auto aims at for its part (the hull's from
 * boarding distance, a kit piece's from standing distance). The view's Density and Stretch displays read it.
 */
export function faceFigures(d: Design, c: Companion, faces: readonly UvSelection[], layer?: UvLayer | null): readonly FaceFigures[] {
  return ask('faceFigures', [d, c, faces, layer]);
}

/** faceTextures(design, companion, faces): the textures of the list the picked faces show, each once: its id, name, whether it is a picture (never tiled), whether moving its UVs would change its look, and how many of the faces show it, over how much of the ship. */
export function faceTextures(d: Design, c: Companion, faces: readonly UvSelection[]): readonly FaceTexture[] {
  return ask('faceTextures', [d, c, faces]);
}

/** densityTarget(role): the px per foot Auto aims at: 'hull' from boarding distance, 'kit' from standing distance. */
export function densityTarget(role: DensityRole): number {
  return ask('densityTarget', [role]);
}

/** seamEdges(design, companion, faces, layer?): the edges picked faces share that aren't joined: 'break' (UVs differ), 'marked' or 'cleared' by hand. */
export function seamEdges(d: Design, c: Companion, faces: readonly UvSelection[], layer?: UvLayer | null): readonly {
    readonly part: number;
    readonly state?: number;
    readonly a: Vec3;
    readonly b: Vec3;
    readonly kind: 'break' | 'marked' | 'cleared';
}[] {
  return ask('seamEdges', [d, c, faces, layer]);
}

/**
 * seamEdgeSteps(design, companion, faces, layer?): seamEdges as a resumable job, for a caller that must stay responsive
 * (the app's document worker). A generator: each `next()` does a step of about ISLAND_STEP faces or edges (about 10 ms on
 * a hull of 541 parts; the edge sort on a very large part is one longer step), and it returns what seamEdges returns for
 * the same arguments. The arguments are checked on the first `next()`; a refusal is thrown from the `next()` it comes on.
 */
export function seamEdgeSteps(d: Design, c: Companion, faces: readonly UvSelection[], layer?: UvLayer | null): Generator<void, readonly SeamEdge[]> {
  function* steps(): Generator<void, readonly SeamEdge[]> {
    // A part at a time. The answer goes by mesh in the order the parts are first named, so it is the whole's own only where
    // each part's selections stand together; elsewhere it is one step.
    const runs: UvSelection[][] = [];
    if (Array.isArray(faces)) {
      for (const f of faces) {
        const last = runs[runs.length - 1];
        if (last && last[0]?.part === f?.part) last.push(f);
        else runs.push([f]);
      }
    }
    const whole = (): readonly SeamEdge[] => {
      try {
        return ask('seamEdges', [d, c, faces, layer]);
      } catch (e) {
        throw e instanceof SohError ? new SohError(e.message.replaceAll('seamEdges', 'seamEdgeSteps'), e.suggest) : e;
      }
    };
    if (runs.length < 2 || new Set(runs.map((r) => r[0]?.part)).size !== runs.length) return whole();
    const out: SeamEdge[] = [];
    for (const r of runs) {
      let edges: readonly SeamEdge[];
      try {
        edges = ask('seamEdges', [d, c, r, layer]);
      } catch (err) {
        if (!(err instanceof SohError)) throw err;
        // A refusal names a selection by its place in the whole list, so the whole says it.
        return whole();
      }
      for (const e of edges) out.push(e);
      yield;
    }
    return out;
  }
  return steps();
}

/** hasAuthoredPixels(design, companion, texture): whether moving the UVs of texture `texture` (an id) would change how it looks: a picture or a stored image, not a library texture or a repeating Surface. */
export function hasAuthoredPixels(d: Design, c: Companion, texture: string): boolean {
  return ask('hasAuthoredPixels', [d, c, texture]);
}

/**
 * paletteReport(design, companion): each texture of the list (kind, place, faces, bytes, whether its source is gone),
 * each slot (pinned, what it holds, 'free' when no face uses it, size, depth, faces, bytes, lent when only default floors
 * and ceilings show it), the slots in use, and the
 * whole design's memory and compressed size.
 */
export function paletteReport(d: Design, c: Companion): PaletteReport {
  return ask('paletteReport', [d, c]);
}

/**
 * planPack(design, companion, sources?, opts?): what packPalette would do, changing nothing: the edits, the palette
 * before and after, the slots freed, each sheet (its PNG and each piece's rect), every color reduction with its error,
 * the pieces kept apart and why, and notes.
 */
export function planPack(d: Design, c: Companion, sources?: SurfaceSources | null, opts?: PackOptions | null): PackPlan {
  return ask('planPack', [d, c, sources, opts]);
}

/**
 * previewImage(src, opts?): what an image (PNG bytes, or { w, h, rgba }) becomes when it comes in at `opts.depth`
 * ('auto': 1-bit for two tones, else indexed; 8; 1; 32 full color), downscaled to `opts.maxPx` (2048 at most) with a
 * note: the stored PNG, the colors before and after, the error over shown pixels, whether the change shows (the
 * visible-error rule), its memory cost, PNG bytes and compressed estimate (the stored PNG's zstd 1.5.7 frame at the
 * game's estimate level, 3; by `opts.compress` when given), the kind guess, and a suggestion of full color when indexed color would show. Host only when
 * `compress` is given: a function.
 */
export function previewImage(src: Uint8Array | {
    w: number;
    h: number;
    rgba: Uint8Array;
}, opts?: {
    depth?: 'auto' | 1 | 8 | 32;
    dither?: boolean;
    maxPx?: number;
    compress?: ImageCompressor;
} | null): ImagePreview {
  return ask('previewImage', [src, opts]);
}

/** visibleError(before, after): whether changing one PNG into the other (same size) shows, by the visible-error rule, with its score. */
export function visibleError(before: Uint8Array, after: Uint8Array): {
    score: number;
    visible: boolean;
    smoothGradients: boolean;
} {
  return ask('visibleError', [before, after]);
}

/** guessKind(png): 'surface' for an image that tiles (opposite edges match, not a picture on a plain field), else 'picture'. */
export function guessKind(png: Uint8Array): 'surface' | 'picture' {
  return ask('guessKind', [png]);
}

/**
 * doorDefaults(design, companion, ids): what makeDoor would use for the parts `ids` with no options: { motion, preset,
 * access, sides, frame, notes }. Throws the refusals makeDoor gives. Plain data, a new copy.
 */
export function doorDefaults(d: Design, c: Companion, ids: readonly number[]): DoorDefaults {
  return ask('doorDefaults', [d, c, ids]);
}

/**
 * doorSideChoices(design, companion): every room void a door's side can be, in id order: { void, room, name }, the Room
 * part it belongs to (or null) and its name (or null). Voids tied to a door are left out. Plain data, a new copy.
 */
export function doorSideChoices(d: Design, c: Companion): readonly {
    void: number;
    room: number | null;
    name: string | null;
}[] {
  return ask('doorSideChoices', [d, c]);
}

/** doorRecordOf(companion, id): what the door builder kept about door `id` (its motion, preset, sides and helper parts), or null. A new copy. */
export function doorRecordOf(c: Companion, id: number): DoorRecord | null {
  return ask('doorRecordOf', [c, id]);
}

/**
 * leafFrame(faces, front?): the frame of a door leaf made of `faces`: n (the way it faces), t (along its width, the
 * viewer's right seen from the front), up, its center and its width, height and thickness. `front` is a point on the
 * side n should point to; left out, n takes the sign of its largest component. A level leaf (a floor or ceiling hatch)
 * has `level` true. Throws SohError for faces with no area. Plain data, a new copy.
 */
export function leafFrame(faces: readonly Face[], front?: Vec3 | null): LeafFrame {
  return ask('leafFrame', [faces, front]);
}

/**
 * storedStates(design, id): door or landing gear `id`'s stored states, as the game's designer lists them in its state
 * combo: { kind ('door' or 'gear'), current (its stored state), finalized (the state the game's Finalize leaves it in:
 * a door not all the way Open is Closed, gear not all the way Retracted is Extended), states (each stored state,
 * ascending, and whether it is empty) }. The Model tab's Stored row lists these and stores one with setPartState. Null
 * for any other part or a body that doesn't decode. Plain data, a new copy.
 */
export function storedStates(d: Design, id: number): StoredStates | null {
  return ask('storedStates', [d, id]);
}

/**
 * doorInfo(design, id): what the view and the door panel show of door `id`: { states (each stored state 0-14 and
 * whether it is empty), current, access, hull, switches (as stored, null when unset), switchesDrawn (where the game puts
 * them: both unset, the Closed mesh's center; one unset, that one at the origin), blocking (the box of its collision
 * silhouette, or null), openVoids (room and hull voids tied to its Open state), paths (walk paths tied to it), openPaths
 * (those tied to its Open state) }. Null for a part that isn't a door or whose body doesn't decode. Plain data, a new
 * copy.
 */
export function doorInfo(d: Design, id: number): DoorInfo | null {
  return ask('doorInfo', [d, id]);
}

/** doorNarrowNote(size, preset): the note for a leaf narrower than its preset by more than 0.5 in, or lower than 2 m; null when it is fine. */
export function doorNarrowNote(size: {
    widthFt: number;
    heightFt: number;
}, preset: 'hatch' | 'interior'): string | null {
  return ask('doorNarrowNote', [size, preset]);
}

/**
 * nameDoorSides(text, names): `text` with each of makeDoor's sentences about sides given the other way round (its note
 * and its refusal) said again with the sides named by `names`, keyed by a side's id ('12') or 'outside'; a side it
 * doesn't hold keeps makeDoor's own words ("part 12", "Outside"), as does every other word.
 */
export function nameDoorSides(text: string, names: Readonly<Record<string, string>>): string {
  return ask('nameDoorSides', [text, names]);
}

/** doorAddedNote(added): the note makeDoor gives when a rebuild adds helpers the door lacked ('doorwayVoid', 'hullVoid', 'walkPath', 'switches'), naming them. */
export function doorAddedNote(added: readonly DoorAddedPart[]): string {
  return ask('doorAddedNote', [added]);
}

/**
 * partModule(design, id): the module station, console or turret `id` holds, every module that fits it, and for a
 * shield or sensor station whether the ship uses it (a ship uses one, the lowest id's). Null for a part that holds no
 * module you pick, one saved by an old version with no place for one, and a part the design doesn't hold.
 */
export function partModule(d: Design, id: number): PartModule | null {
  return ask('partModule', [d, id]);
}

/**
 * crewRoles(design, { quality?, problems? }?): who crews a spacecraft: a row per station, console and turret, the flight
 * jobs no station does, whether it can fly itself (navigator, helm and engineer stations crew can reach) and whether an
 * officer can run its orders (an officer berth and a command seat), the bays crewed, the transporter and what it needs,
 * the berths, how many the life support keeps, and its doors. `problems` are the design's checks (checkDesign's), which
 * say which stations crew can't reach; checked here when left out. Null when the design's properties can't be read.
 */
export function crewRoles(d: Design, o?: {
    readonly quality?: number;
    readonly problems?: readonly Problem[];
} | null): CrewRoles | null {
  return ask('crewRoles', [d, o]);
}

/** volumeName(key): a volume's name as the game's dialog says it: 'Armor', 'Bay 263', 'FTL drive 12'. */
export function volumeName(key: VolumeKey): string {
  return ask('volumeName', [key]);
}

/**
 * allocations(design): a spacecraft's volumes in the order the game's rule visits them (armor, bays, capacitor, cryo
 * berths, FTL drives, fuel, hold, life support, maneuver drive, power plant, sensors, shields, framework), one for each
 * bay and FTL drive part by part id. [] for properties that can't be read.
 */
export function allocations(d: Design): readonly Allocation[] {
  return ask('allocations', [d]);
}

/** allocatedTotal(allocations): what the volumes add up to, in cubic meters. */
export function allocatedTotal(a: readonly Allocation[]): number {
  return ask('allocatedTotal', [a]);
}

/**
 * fitToHull(allocations, hullVolume): the volumes made to add up to `hullVolume` by the game's rule with no slider held,
 * and what moved; what fitVolumes would store. Changes nothing.
 */
export function fitToHull(a: readonly Allocation[], hullVolume: number): Rebalanced {
  return ask('fitToHull', [a, hullVolume]);
}

/**
 * storeHullVolume(design): the design with the hull volume measured now in its stored figure; the same design when that
 * figure is right or the volume isn't measured. Not an edit: a save for disk settles it (settleHullVolume).
 */
export function storeHullVolume(d: Design): Design {
  return ask('storeHullVolume', [d]);
}

/** moduleInfo(cid): the ship module with this commodity id, or null when it isn't one a user picks. */
export function moduleInfo(cid: number): ModuleInfo | null {
  return ask('moduleInfo', [cid]);
}

/**
 * moduleIconFile(cid): the file name of the game's small picture for a ship module, as its Design Properties list shows it beside the
 * module's name (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:846, the commodity's iconPath, OpenShoresMain@1c4a45c src/lib/global/world/dbcommodity.h:1771).
 * The file is in packages/core-rs/assets/pictures. Null for a commodity that is not a module in the catalog or has no picture.
 */
export function moduleIconFile(cid: number): string | null {
  return ask('moduleIconFile', [cid]);
}

/** modulesFor(slot): the modules one of the six design-level slots takes ('hull', 'powerPlant', ...), by id. */
export function modulesFor(slot: DesignModuleSlot): readonly ModuleInfo[] {
  return ask('modulesFor', [slot]);
}

/**
 * modulesForSystem(system): the modules a ship system or design slot takes ('shield', 'ftl', 'weapon', 'weaponBay',
 * 'turret', 'transporter', 'sensor', 'medic', or any DESIGN_MODULE_SLOTS name), by id.
 */
export function modulesForSystem(system: ModuleSystemName): readonly ModuleInfo[] {
  return ask('modulesForSystem', [system]);
}

/**
 * sampleSurface(design, part, rays): casts `rays` against part `part`'s surface, returning the nearest hit (point,
 * normal, face index, distance) for each ray, or null when it misses.
 */
export function sampleSurface(d: Design, part: number, rays: readonly SurfaceRay[]): readonly (SurfaceHit | null)[] {
  return ask('sampleSurface', [d, part, rays]);
}

/**
 * shipReport(design, { quality? }?): the game's ship report of a spacecraft, every module and the report at `quality`
 * (1 to 255) in place of the design's Min Quality; null when its properties can't be read. Changes nothing.
 * The report is kept per design object and quality, so every caller that asks about the same design at the same quality
 * gets the same report object. Never change it, or any array or object inside it: each later reader would see the change.
 */
export function shipReport(d: Design, o?: {
    readonly quality?: number;
} | null): ShipReport | null {
  return ask('shipReport', [d, o]);
}

/** combatReport(design, { quality? }?): the report's hit points, armor, shields, bays and turrets at `quality`; null as shipReport. */
export function combatReport(d: Design, o?: {
    readonly quality?: number;
} | null): CombatValues | null {
  return ask('combatReport', [d, o]);
}

/**
 * reportLines(design, { quality?, sections? }?): the game's report as it prints it, by section in its order, at
 * `quality` (the design's Min Quality when left out); `sections` picks some of REPORT_SECTIONS. A line Drydock can't
 * compute says "not computed" and why. Null when the design's properties can't be read.
 */
export function reportLines(d: Design, o?: {
    readonly quality?: number;
    readonly sections?: readonly ReportSection[];
} | null): readonly {
    readonly section: ReportSection;
    readonly lines: readonly ReportLine[];
}[] | null {
  return ask('reportLines', [d, o]);
}

/**
 * qualityGap(design, quality): the checks that block Finalize at the design's Min Quality and pass at `quality`: the
 * ship works with parts of that quality, and the game still refuses it. Size checks aren't counted; no quality changes them.
 */
export function qualityGap(d: Design, quality: number): Problem[] {
  return ask('qualityGap', [d, quality]);
}

/**
 * systemChecks(design, { quality? }?): the ship-system checks alone (volumes, modules and what they give: maneuver
 * drive, power plant, capacitor, fuel, life support, FTL, sensors, shields, bays), at the design's Min Quality or
 * `quality`, the size checks left out: what a module or volume change can start or clear, for a what-if before it is
 * made. checkDesign runs these and every other check. [] when the design's properties can't be read.
 * `hold: true` adds the one play note a volume change can start or clear, "No room void gives access to the hold"
 * (holdAccessNote), at the end, so a what-if sees what the full check would show for it.
 */
export function systemChecks(d: Design, o?: {
    readonly quality?: number;
    readonly hold?: boolean;
} | null): Problem[] {
  return ask('systemChecks', [d, o]);
}

/** qualityOf(companion): the quality the design's numbers are worked out at: the companion's, or DEFAULT_QUALITY. */
export function qualityOf(c: Companion): number {
  return ask('qualityOf', [c]);
}

/** CompanionEdit setQuality(q): sets the chosen quality, 1 to 255, kept in the companion; the design's Min Quality stays as it is. */
export function setQuality(q: number): CompanionEdit {
  return ask('setQuality', [q]);
}

/** newPartTypeOf(companion): the part type Shift+A last added a shape as, 'Hull' or 'Mesh', or null when none was chosen. */
export function newPartTypeOf(c: Companion): NewPartType | null {
  return ask('newPartTypeOf', [c]);
}

/**
 * CompanionEdit setNewPartType(t): remembers 'Hull' or 'Mesh' as the part type Shift+A adds a shape as. Changes no
 * file by itself: give it in the same undo step as the first shape added with it.
 */
export function setNewPartType(t: NewPartType): CompanionEdit {
  return ask('setNewPartType', [t]);
}

/**
 * CompanionEdit setGuideStep(step, done): ticks a step of the building guide for this ship, or takes the tick off. The
 * step's id is one of GUIDE_STEPS'. Refused where the ship has something there that this version can't read. One undo step.
 */
export function setGuideStep(step: string, done: boolean): CompanionEdit {
  return ask('setGuideStep', [step, done]);
}

/** guideStepsDone(companion): the ids of the guide's steps ticked for this ship, those of a newer guide too. Answered here: it crosses to no module. */
export function guideStepsDone(c: Companion): ReadonlySet<string> {
  return new Set(Object.entries(c.guide ?? {}).filter(([, m]) => m.done).map(([id]) => id));
}

/**
 * CompanionEdit setIgnored(marks, on): ignores what these marks are about, or shows it again. The marks are those problemCauses gives:
 * a cause's `ignore`, or an ignored one's `marks`. Refused where the ship has something there that this version can't read. One undo step.
 */
export function setIgnored(marks: readonly IgnoreMark[], on: boolean): CompanionEdit {
  return ask('setIgnored', [marks, on]);
}

/**
 * CompanionEdit setSystemMarkers(markers): sets Preview-only coordinates for unplaced systems, or clears them with null. One undo step.
 */
export function setSystemMarkers(markers: Readonly<Record<string, Vec3>> | null): CompanionEdit {
  return ask('setSystemMarkers', [markers]);
}

/**
 * CompanionEdit setModPacks(packs): sets lightweight mod/asset pack metadata references (no binary bytes), or clears them with null or []. One undo step.
 */
export function setModPacks(packs: readonly ModPackRef[] | null): CompanionEdit {
  return ask('setModPacks', [packs]);
}

/**
 * CompanionEdit putBackNotes(text): the companion of an earlier save, by its text, in the place of the one the design has:
 * for a ship whose file lost it to a save outside Drydock. What belongs to parts that are gone is left out, and the change's
 * notes say how many. Refused for a text that can't be read. One undo step: "Put notes back".
 */
export function putBackNotes(text: string): CompanionEdit {
  return ask('putBackNotes', [text]);
}

/**
 * ownedStates(design, companion, key): each part Drydock keeps for room or link `key` and what it is now: 'follows'
 * (as Drydock wrote it, within 0.005 ft in the room's frame: it is rebuilt as the room changes), 'edited' (changed by
 * hand, or with a twin that fits as well: the user's, never rebuilt), 'not-made-here' (there before the room was taken
 * over), 'deleted' (never brought back without asking). A Room part's surfaces each give a row, each matching alone;
 * `painted` says a surface's looks changed while its shape still follows. `part` is the part now, found again by job
 * and outline when its number changed. Refused for a key the rooms record doesn't hold. Plain data, a new copy.
 */
export function ownedStates(d: Design, c: Companion, key: string): readonly {
    readonly job: OwnedJob;
    readonly key: string;
    readonly part: number | null;
    readonly state: OwnedState;
    readonly painted: boolean;
}[] {
  return ask('ownedStates', [d, c, key]);
}

/**
 * loosePieces(faces): the loose pieces of one part's faces, as stored face numbers: faces sharing a corner (welded at FUZZ)
 * are one piece; each piece ascending, the pieces in the order of their first face.
 */
export function loosePieces(faces: readonly Face[]): number[][] {
  return ask('loosePieces', [faces]);
}

/**
 * handEdits(edits, companion): the edits as the user's hand and Claude's session make them: liveSymmetryEdits with
 * the companion's symmetry first, then, when they name a part that is a linked copy (the companion's links), the
 * result as one withLinked over the groups they name, so the shape every copy shares changes together. Otherwise the
 * result of liveSymmetryEdits itself. A list that moves linked copies whole and edits nothing else in place is not
 * wrapped: the move's own step takes the copies' placements with them. A list that already holds a withLinked is
 * returned as it is. joinParts, separateParts and makeDoor are never wrapped (OWN_REFUSAL_OPS): they refuse a linked copy themselves; nor are makeGear, makeTurret and useAsTurretPiece, which unlink it. Refuses (SohError) a list that moves a linked part whole, or the whole design, and also edits a
 * linked part in place: send the move in its own call. Refuses an in-place edit of a linked part with no live symmetry
 * when another copy of its group has it (its plane went to a slant when it was turned whole). The one wrapping rule the page and the session use.
 */
export function handEdits(edits: readonly Edit[], companion: {
    readonly symmetry: Companion['symmetry'];
    readonly links?: Companion['links'];
}): Edit[] {
  return ask('handEdits', [edits, companion]);
}

/**
 * liveSymmetryEdits(edits, live): `edits` as one withSymmetry when any of them is one of LIVE_SYMMETRY_OPS on a part
 * with an entry in `live` (the companion's symmetry): a link { part, axis, at, keep } for each such part (its first
 * argument, or any id in its ids list), and every moveElements on a linked part given that plane in its clip, beside
 * the options it already has (uv, and any clip of its own, stay). Otherwise `edits` itself. A list that already holds
 * a withSymmetry is returned as it is: never nested, never merged (see liveSymmetrySkipped). The one wrapping rule the
 * page and the session use.
 */
export function liveSymmetryEdits(edits: readonly Edit[], live: Companion['symmetry']): Edit[] {
  return ask('liveSymmetryEdits', [edits, live]);
}

/**
 * liveSymmetrySkipped(edits, live): the parts with an entry in `live` that `edits` changes and that no withSymmetry in
 * it links, ascending: what liveSymmetryEdits left alone because the list already held a withSymmetry. Empty when the
 * list holds none.
 */
export function liveSymmetrySkipped(edits: readonly Edit[], live: Companion['symmetry']): number[] {
  return ask('liveSymmetrySkipped', [edits, live]);
}

/** liveSymmetryText(sym): a part's live symmetry in words, "x = 0 m, +x kept", as the app shows it (the tools give it in feet). */
export function liveSymmetryText(sym: LiveSymmetry): string {
  return ask('liveSymmetryText', [sym]);
}

/**
 * isMirrored(faces, sym, tolFt?): true when every corner of `faces` (one part's mesh) has its mirror across `sym`'s
 * plane within `tolFt` feet of a corner: the part is symmetric about it. `tolFt` is 0.001 ft unless given, the
 * distance core's chart mirroring matches corners at.
 */
export function isMirrored(faces: readonly Face[], sym: LiveSymmetry, tolFt?: number | null): boolean {
  return ask('isMirrored', [faces, sym, tolFt]);
}

/**
 * sideOfPlane(p, plane, tolFt?): which side of a mirror plane point `p` is on: 1 the kept half, -1 the far half, 0 the
 * seam (within `tolFt` of the plane, SNAP_FT unless given).
 */
export function sideOfPlane(p: Vec3, s: MirrorPlane, tolFt?: number | null): 1 | -1 | 0 {
  return ask('sideOfPlane', [p, s, tolFt]);
}

/** mirrorPoint(p, plane): point `p` mirrored across the plane { axis, at }; a point on the plane stays where it is. */
export function mirrorPoint(p: Vec3, s: Pick<MirrorPlane, 'axis' | 'at'>): Vec3 {
  return ask('mirrorPoint', [p, s]);
}

/** mirrorDirection(v, axis): direction `v` mirrored across a plane square to `axis`. */
export function mirrorDirection(v: Vec3, axis: MirrorPlane['axis']): Vec3 {
  return ask('mirrorDirection', [v, axis]);
}

/** mirrorMatrix(m, plane): S·M·S, with S the mirror across the plane { axis, at }: the move `m` as seen in the mirror. */
export function mirrorMatrix(m: Mat4, s: Pick<MirrorPlane, 'axis' | 'at'>): Mat4 {
  return ask('mirrorMatrix', [m, s]);
}

/**
 * livePlaneFor(faces, axis): the plane live symmetry takes on a part of `faces` square to `axis`, as the app's switch
 * and keep_symmetric turn it on. A part across the ship's centerline on that axis (or whose middle is within
 * SNAP_FT of it) gets 0; a part wholly to one side gets the middle of its box on the axis. The kept half is the side
 * holding more of the part's area, 'positive' on a tie.
 */
export function livePlaneFor(faces: readonly Face[], axis: MirrorPlane['axis']): MirrorPlane {
  return ask('livePlaneFor', [faces, axis]);
}

/** identity(): the identity matrix, which moves nothing. */
export const identity: () => readonly number[] = (...args) => ask('identity', args);

/** translation(v): a matrix that moves by `v` = [dx, dy, dz] feet. */
export const translation: (v: readonly [number, number, number]) => readonly number[] = (...args) => ask('translation', args);

/** scaling(s): a matrix that scales by `s` = [sx, sy, sz] about the origin. */
export const scaling: (s: readonly [number, number, number]) => readonly number[] = (...args) => ask('scaling', args);

/** rotation(axis, degrees): a matrix that turns by `degrees` about `axis` ([x, y, z], any length) through the origin, right-handed. */
export const rotation: (axis: readonly [number, number, number], degrees: number) => readonly number[] = (...args) => ask('rotation', args);

/** multiply(a, b): the matrix that applies `b` first, then `a`. */
export const multiply: (a: readonly number[], b: readonly number[]) => readonly number[] = (...args) => ask('multiply', args);

/** applyPoint(m, p): point `p` moved by matrix `m`. */
export const applyPoint: (m: readonly number[], p: readonly [number, number, number]) => readonly [number, number, number] = (...args) => ask('applyPoint', args);

/** box(min, max): an axis-aligned box between corners `min` and `max`: six quads facing out. */
export const box: (min: readonly [number, number, number], max: readonly [number, number, number]) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('box', args);

/**
 * wedge(min, max, slope): a right-angle ramp filling the box `min`..`max`: its floor is the box's bottom, and its top
 * slopes from the floor up to the box's top at the side `slope` names ('x+': full height at max x; 'x-', 'y+', 'y-').
 */
export const wedge: (min: readonly [number, number, number], max: readonly [number, number, number], slope: WedgeSlope) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('wedge', args);

/** cylinder(c, r, h, segments?, { shading? }?): a cylinder about +z, its base circle centred on `c`, radius `r`, `h` tall. */
export const cylinder: (c: readonly [number, number, number], r: number, h: number, segments?: number | undefined, opts?: {
    readonly shading?: Shading;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('cylinder', args);

/** cone(c, r, h, segments?, { shading? }?): a cone about +z, its base circle centred on `c`, radius `r`, its point `h` above. */
export const cone: (c: readonly [number, number, number], r: number, h: number, segments?: number | undefined, opts?: {
    readonly shading?: Shading;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('cone', args);

/**
 * sphere(c, r, segments?, rings?, { shading? }?): a sphere centred on `c`, radius `r`, `segments` round and `rings` bands
 * from pole to pole.
 */
export const sphere: (c: readonly [number, number, number], r: number, segments?: number | undefined, rings?: number | undefined, opts?: {
    readonly shading?: Shading;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('sphere', args);

/** capsule(c, r, h, segments?, { shading? }?): a capsule about +z, its bottom pole at `c`, radius `r`, `h` tall overall (h ≥ 2r). */
export const capsule: (c: readonly [number, number, number], r: number, h: number, segments?: number | undefined, opts?: {
    readonly shading?: Shading;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('capsule', args);

/** torus(c, R, r, segments?, sides?, { shading? }?): a torus about +z centred on `c`, ring radius `R`, tube radius `r` (r < R). */
export const torus: (c: readonly [number, number, number], R: number, r: number, segments?: number | undefined, sides?: number | undefined, opts?: {
    readonly shading?: Shading;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('torus', args);

/**
 * extrude(profile, from, to, axis?): a closed prism, the 2D `profile` (corners [u, v] in the plane across `axis`:
 * (x, y) for 'z', the default; (y, z) for 'x'; (z, x) for 'y') swept from `from` to `to` along the axis. A profile
 * has at most MAX_PROFILE_POINTS (512) corners.
 */
export const extrude: (profile: readonly (readonly [number, number])[], from: number, to: number, axis?: Axis | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('extrude', args);

/**
 * loft(sections, axis?, { lengthwiseStrips?, shading? }?): a closed solid through cross-sections [{ profile, at }, ...] along `axis` ('z' by default),
 * in order along it; every profile has the same number of corners, starting at the same corner, and the same winding.
 * lengthwiseStrips (2 to 16, or 'auto': where a side tapers, as many as it takes) divides the flat sides along the
 * axis, so a wrapped texture's panel lines run straight over a tapering nose or tail; each side stays one face.
 * shading 'smooth' (the default) is smooth across profile corners and sections that bend by less than SMOOTH_CREASE_DEG (40 degrees).
 * Each profile has at most MAX_PROFILE_POINTS (512) corners, the sections MAX_LOFT_POINTS (8,192) in all, and the
 * result at most MAX_SHAPE_TRIANGLES triangles with its strips, counted before they are made.
 */
export const loft: (sections: readonly {
    readonly profile: readonly (readonly [number, number])[];
    readonly at: number;
}[], axis?: Axis | undefined, opts?: {
    readonly lengthwiseStrips?: number | 'auto';
    readonly shading?: Shading;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('loft', args);

/**
 * revolve(profile, axis, segments?, sweepDeg?, { shading? }?): a solid of revolution, the closed `profile` (corners [distance from
 * the axis, place along it]) turned about `axis` through `sweepDeg` degrees (360 by default) in `segments` steps.
 */
export const revolve: (profile: readonly (readonly [number, number])[], axis: Axis, segments?: number | undefined, sweepDeg?: number | undefined, opts?: {
    readonly shading?: Shading;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('revolve', args);

/**
 * mirror(faces, plane, at?): `faces` mirrored across the plane `plane` = `at` (0 by default), still facing out. An
 * exact reflection: it doesn't clean, split or relight the faces (see build/shapes.ts mirror).
 */
export const mirror: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], plane: Axis, at?: number | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('mirror', args);

/**
 * array(faces, count, step): `count` copies of `faces`, the first in place, each `step` ([x, y, z]) further on. Refused
 * before copying when count times the faces' triangles is more than MAX_SHAPE_TRIANGLES.
 */
export const array: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], count: number, step: readonly [number, number, number]) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('array', args);

/**
 * mesh(vertices, polys): faces from `vertices` ([x, y, z] each) and polygons (lists of vertex indices, counter-clockwise
 * seen from outside). Pass convex, flat polygons or triangles. Refused before building when the polygons would make more
 * than MAX_SHAPE_TRIANGLES triangles.
 */
export const mesh: (vertices: readonly (readonly [number, number, number])[], polys: readonly (readonly number[])[]) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('mesh', args);

/**
 * roundedRectProfile(width, height, radius, segments?): a rectangle `width` (u) by `height` (v) feet centred on the
 * origin as a profile, counter-clockwise. `radius` is one number or four (+u+v, -u+v, -u-v, +u-v corners); each rounded
 * corner takes `segments` (4 by default) steps, so segments + 1 points, and a corner of radius 0 is one point. Point 0 is
 * the middle of the +u side. Refused when the radii on a side add up to more than the side.
 */
export const roundedRectProfile: (width: number, height: number, radius: number | readonly [number, number, number, number], segments?: number | undefined) => readonly (readonly [number, number])[] = (...args) => ask('roundedRectProfile', args);

/**
 * chamferedProfile(points, chamfer): the closed polygon `points` ([u, v] corners) with every corner cut by `chamfer`
 * feet, or by the matching number of a list (0 leaves a corner sharp). Point 0 is the first cut of corner 0. Refused
 * when the cuts of two corners overlap along their edge.
 */
export const chamferedProfile: (points: readonly (readonly [number, number])[], chamfer: number | readonly number[]) => readonly (readonly [number, number])[] = (...args) => ask('chamferedProfile', args);

/**
 * splineProfile(control, { points, kind? }): a closed curve of `points` points through the [u, v] `control` points: a
 * centripetal Catmull-Rom spline through all of them (the default, 'catmull-rom'), or 'bezier', a cubic Bezier with controls
 * as end, handle, handle, end, ... (a multiple of 3, at least 6). Point 0 is control 0; every control point the curve
 * passes through is kept, and the other points are shared out over the spans by length and spaced evenly by arc length
 * along each. `points` is at least the number of spans and at most MAX_PROFILE_POINTS (512).
 */
export const splineProfile: (control: readonly (readonly [number, number])[], opts: {
    readonly points: number;
    readonly kind?: 'catmull-rom' | 'bezier';
}) => readonly (readonly [number, number])[] = (...args) => ask('splineProfile', args);

/**
 * mirrorProfile(half, axis?): a whole profile from `half`, a run of [u, v] points from the axis round one side back to
 * the axis (both ends on it), mirrored across the v axis ('v', the default) or the u axis ('u'). The two points on
 * the axis are not doubled. The result is counter-clockwise.
 */
export const mirrorProfile: (half: readonly (readonly [number, number])[], axis?: "u" | "v" | undefined) => readonly (readonly [number, number])[] = (...args) => ask('mirrorProfile', args);

/**
 * resampleProfile(profile, count): `profile` with extra points added until it has `count`, at least its own number and
 * at most MAX_PROFILE_POINTS. Every original point stays in order (corners stay corners); the extra points are shared
 * among the edges in proportion to their lengths and spaced evenly along each.
 */
export const resampleProfile: (profile: readonly (readonly [number, number])[], count: number) => readonly (readonly [number, number])[] = (...args) => ask('resampleProfile', args);

/**
 * ellipseProfile(width, height, segments?): an ellipse `width` (u) by `height` (v) feet centred on the origin as
 * `segments` points (16 by default, 3 to 256), counter-clockwise from (width / 2, 0), evenly spaced in angle: the
 * points of the { ellipse } section form. Sections given the same count join point for point, so a loft's sides are quads.
 */
export const ellipseProfile: (width: number, height: number, segments?: number | undefined) => readonly (readonly [number, number])[] = (...args) => ask('ellipseProfile', args);

/**
 * profilePoints(spec): the points a section (a ProfileSpec: a list of [u, v] points, or { roundedRect }, { ellipse },
 * { spline }, { mirror } or { chamfered }) gives a loft, checked and counter-clockwise, so a caller can count them.
 */
export const profilePoints: (spec: readonly (readonly [number, number])[] | {
    readonly roundedRect: {
        readonly width: number;
        readonly height: number;
        readonly radius: number | readonly [number, number, number, number];
        readonly segments?: number;
    };
} | {
    readonly ellipse: {
        readonly width: number;
        readonly height: number;
        readonly segments?: number;
    };
} | {
    readonly spline: {
        readonly control: readonly (readonly [number, number])[];
        readonly points: number;
        readonly kind?: 'catmull-rom' | 'bezier';
    };
} | {
    readonly mirror: {
        readonly half: readonly (readonly [number, number])[];
        readonly axis?: 'u' | 'v';
    };
} | {
    readonly chamfered: {
        readonly points: readonly (readonly [number, number])[];
        readonly chamfer: number | readonly number[];
    };
}) => readonly (readonly [number, number])[] = (...args) => ask('profilePoints', args);

/**
 * blendProfiles(a, b, t): the profile a fraction `t` of the way from `a` to `b`, point by point. When the two have
 * different numbers of points the shorter is first resampled up to the longer's number. Give both the same
 * starting corner and winding.
 */
export const blendProfiles: (a: readonly (readonly [number, number])[], b: readonly (readonly [number, number])[], t: number) => readonly (readonly [number, number])[] = (...args) => ask('blendProfiles', args);

/**
 * offsetProfile(profile, distance): `profile` moved `distance` feet outward (inward when negative) with mitred corners.
 * Refused, naming the edge, when an edge would vanish or the result would cross itself.
 */
export const offsetProfile: (profile: readonly (readonly [number, number])[], distance: number) => readonly (readonly [number, number])[] = (...args) => ask('offsetProfile', args);

/**
 * profileBends(profile, creaseDeg?): for each point of `profile`, { corner, bendDeg, hard }: how far the outline turns
 * there in degrees, and whether the game's smoothing will show it as a hard edge (a turn past `creaseDeg`, which is
 * SMOOTH_CREASE_DEG, 40 degrees, by default).
 */
export const profileBends: (profile: readonly (readonly [number, number])[], creaseDeg?: number | undefined) => readonly {
    readonly corner: number;
    readonly bendDeg: number;
    readonly hard: boolean;
}[] = (...args) => ask('profileBends', args);

/**
 * sectionLoft(spec): a closed solid through 2D sections, each a ProfileSpec (a list of [u, v] points, or { roundedRect },
 * { ellipse }, { spline }, { mirror } or { chamfered } with the arguments of the profile function of that name). `spec` is one of:
 * - { axis, sections: [{ profile, at }, ...] }: each section across the world axis 'x', 'y' or 'z' at `at`, in order along it;
 * - { frames: [{ origin, u, v, profile }, ...] }: each section on its frame, u and v unit and square (the loft runs along u × v);
 * - { path, profile, scale?, up?, maxMitre? }: a section at each point of `path` ([x, y, z] points), or with path
 *   { through, points } at `points` points spaced evenly along a smooth curve through the `through` points; the sections
 *   ride twist-free frames, mitred at the bends (maxMitre, 2 by default, is the most a bend may stretch a section). `profile`
 *   and `scale` (a number, or [u, v]) may each be { perPoint: [...] }, one per path point or through point; on a
 *   { through, points } path each section then comes from a smooth curve through the controls' sections and scales
 *   (blend: 'smooth', the default, which leaves no crease round the loft at a control), or from a straight mix of the
 *   two neighbouring controls (blend: 'linear').
 * Options for every form: caps ('both', the default; 'start', 'end' or 'none'), shading ('smooth' or 'flat'), uv ('along':
 * u round each section, v along the loft over uvTileFt feet; or 'none'), and match ('exact': every section the same
 * number of points; or 'arc-length': points added to the smaller ones, shared among their edges by length). Point j of each section joins point j of the
 * next, so give every section the same starting corner and winding. Refused past MAX_SHAPE_TRIANGLES triangles,
 * MAX_LOFT_POINTS points in all, or where the loft runs through itself. Two sections at one place make a step; `round` ({ start?, end? }, feet) rounds a
 * closed end by a radius.
 */
export const sectionLoft: (spec: {
    readonly round?: { readonly start?: number; readonly end?: number };
    readonly caps?: LoftCaps;
    readonly shading?: Shading;
    readonly uv?: 'along' | 'none';
    readonly uvTileFt?: number;
    readonly match?: 'exact' | 'arc-length';
    readonly path: readonly (readonly [number, number, number])[] | {
        readonly through: readonly (readonly [number, number, number])[];
        readonly points: number;
    };
    readonly profile: readonly (readonly [number, number])[] | {
        readonly roundedRect: {
            readonly width: number;
            readonly height: number;
            readonly radius: number | readonly [number, number, number, number];
            readonly segments?: number;
        };
    } | {
        readonly ellipse: {
            readonly width: number;
            readonly height: number;
            readonly segments?: number;
        };
    } | {
        readonly spline: {
            readonly control: readonly (readonly [number, number])[];
            readonly points: number;
            readonly kind?: 'catmull-rom' | 'bezier';
        };
    } | {
        readonly mirror: {
            readonly half: readonly (readonly [number, number])[];
            readonly axis?: 'u' | 'v';
        };
    } | {
        readonly chamfered: {
            readonly points: readonly (readonly [number, number])[];
            readonly chamfer: number | readonly number[];
        };
    } | {
        readonly perPoint: readonly (readonly (readonly [number, number])[] | {
            readonly roundedRect: {
                readonly width: number;
                readonly height: number;
                readonly radius: number | readonly [number, number, number, number];
                readonly segments?: number;
            };
        } | {
            readonly ellipse: {
                readonly width: number;
                readonly height: number;
                readonly segments?: number;
            };
        } | {
            readonly spline: {
                readonly control: readonly (readonly [number, number])[];
                readonly points: number;
                readonly kind?: 'catmull-rom' | 'bezier';
            };
        } | {
            readonly mirror: {
                readonly half: readonly (readonly [number, number])[];
                readonly axis?: 'u' | 'v';
            };
        } | {
            readonly chamfered: {
                readonly points: readonly (readonly [number, number])[];
                readonly chamfer: number | readonly number[];
            };
        })[];
    };
    readonly scale?: number | {
        readonly perPoint: readonly (number | readonly [number, number])[];
    } | readonly [number, number] | undefined;
    readonly up?: readonly [number, number, number] | undefined;
    readonly maxMitre?: number;
    readonly blend?: 'smooth' | 'linear';
} | {
    readonly caps?: LoftCaps;
    readonly shading?: Shading;
    readonly uv?: 'along' | 'none';
    readonly uvTileFt?: number;
    readonly match?: 'exact' | 'arc-length';
    readonly axis: Axis;
    readonly sections: readonly {
        readonly profile: ProfileSpec;
        readonly at: number;
    }[];
} | {
    readonly caps?: LoftCaps;
    readonly shading?: Shading;
    readonly uv?: 'along' | 'none';
    readonly uvTileFt?: number;
    readonly match?: 'exact' | 'arc-length';
    readonly frames: readonly {
        readonly origin: readonly [number, number, number];
        readonly u: readonly [number, number, number];
        readonly v: readonly [number, number, number];
        readonly profile: ProfileSpec;
    }[];
}) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('sectionLoft', args);

/**
 * sliceFaces(faces, plane, opts?): `faces` sliced by `plane` ({ point, normal }). mode 'trim' (the default) keeps the
 * side the normal points away from: faces past the plane and faces lying in it are dropped, and each loop the cut
 * leaves is capped with a flat face on the plane (a loop inside another is a hole in its cap); the cap takes
 * `capAttributes` (a setFaceAttributes patch) over the attributes of the first face it replaces, else of the first face
 * cut. mode 'split' adds the cut's edges and removes nothing (open faces are fine); `within: { u, halfU, halfV }` keeps
 * it to a rectangle on the plane centred on `point`. Corners within 3 mm of the plane are moved onto it. Returns
 * { faces, snapped, cutFaces, capFaces }, the caps last; faces the plane misses come back unchanged. Refused for faces
 * open where a trim cuts them, a plane that misses, and a trim that would leave nothing.
 */
export const sliceFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], plane: {
    readonly point: readonly [number, number, number];
    readonly normal: readonly [number, number, number];
}, opts?: {
    readonly mode?: 'trim' | 'split';
    readonly within?: {
        readonly u: readonly [number, number, number];
        readonly halfU: number;
        readonly halfV: number;
    } | undefined;
    readonly capAttributes?: {
        readonly colorTheme?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly opacity?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly paint?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly reflectivity?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly selfIllumination?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly shine?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly surfaceEffect?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly texIndex?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
    } | undefined;
} | undefined) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly snapped: number;
    readonly cutFaces: number;
    readonly capFaces: number;
} = (...args) => ask('sliceFaces', args);

/**
 * booleanFaces(a, b, mode, opts?): two closed solids combined: 'difference' (a less b), 'intersect' or 'union'. The
 * result is closed and outward, welded, its T-junctions split and its slivers repaired (a thin face that can't be
 * cleared is kept when it is at least 0.1 mm across, counted in thinKept); faces neither solid's cut touched come back
 * as given. With newFaces { fromCut: patch }, b's faces take the attributes of a's first face the cut crosses with the
 * patch over them. Returns { faces, origin, seams, firstCutFace, repairedTJunctions, movedToEdge, flipped, thinKept }.
 * Refused, naming the place, where the solids miss, only touch, would leave a hidden cavity, a sliver or a wall under
 * 3 mm thick.
 */
export const booleanFaces: (a: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], b: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], mode: BooleanMode, opts?: {
    readonly newFaces?: "own" | {
        readonly fromCut: {
            readonly colorTheme?: number | {
                readonly spec: number;
                readonly a: number;
                readonly r: number;
                readonly g: number;
                readonly b: number;
                readonly pad: number;
            } | null | undefined;
            readonly opacity?: number | {
                readonly spec: number;
                readonly a: number;
                readonly r: number;
                readonly g: number;
                readonly b: number;
                readonly pad: number;
            } | null | undefined;
            readonly paint?: number | {
                readonly spec: number;
                readonly a: number;
                readonly r: number;
                readonly g: number;
                readonly b: number;
                readonly pad: number;
            } | null | undefined;
            readonly reflectivity?: number | {
                readonly spec: number;
                readonly a: number;
                readonly r: number;
                readonly g: number;
                readonly b: number;
                readonly pad: number;
            } | null | undefined;
            readonly selfIllumination?: number | {
                readonly spec: number;
                readonly a: number;
                readonly r: number;
                readonly g: number;
                readonly b: number;
                readonly pad: number;
            } | null | undefined;
            readonly shine?: number | {
                readonly spec: number;
                readonly a: number;
                readonly r: number;
                readonly g: number;
                readonly b: number;
                readonly pad: number;
            } | null | undefined;
            readonly surfaceEffect?: number | {
                readonly spec: number;
                readonly a: number;
                readonly r: number;
                readonly g: number;
                readonly b: number;
                readonly pad: number;
            } | null | undefined;
            readonly texIndex?: number | {
                readonly spec: number;
                readonly a: number;
                readonly r: number;
                readonly g: number;
                readonly b: number;
                readonly pad: number;
            } | null | undefined;
        };
    } | undefined;
    readonly what?: string;
} | undefined) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly origin: readonly ("a" | "b")[];
    readonly seams: readonly {
        readonly ids: readonly number[];
        readonly pos: readonly (readonly [number, number, number])[];
    }[];
    readonly firstCutFace: number | null;
    readonly repairedTJunctions: number;
    readonly movedToEdge: number;
    readonly flipped: number;
    readonly thinKept: number;
} = (...args) => ask('booleanFaces', args);

/**
 * mergeFlatFaces(faces, opts?): neighbouring faces in one plane (within maxDeg, 0.3 by default) with the same
 * attributes and one texture map are merged: the points inside such a region that nothing else uses, shaded flat, are
 * dropped and the region triangulated again, its outline kept point for point so no T-junction appears; a region whose
 * new triangles would hold a sliver is left as it was. Other faces come back as given. Returns { faces, removedPoints }.
 */
export const mergeFlatFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], opts?: {
    readonly maxDeg?: number;
} | undefined) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly removedPoints: number;
} = (...args) => ask('mergeFlatFaces', args);

/**
 * plateFaces(host, plate): a raised plate (see PlateSpec) on `host`, a closed solid, as one closed shell of its own:
 * its base sunk into the host, walls up through the skin, and its top following the skin `lift` above it, the top and
 * base triangulated whole with no slivers, normals smooth within 40 degrees. Its faces take the attributes of the host
 * face under it. Refused, naming the place, for an outline that goes off the host or covers two of its surfaces, a top
 * that would vanish, and a host too thin to hold the base ("the host is only 1.5 cm thick at (…); use a smaller sink").
 */
export const plateFaces: (host: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], plate: {
    readonly outline: ProfileSpec;
    readonly frame: {
        readonly origin: readonly [number, number, number];
        readonly u: readonly [number, number, number];
        readonly v: readonly [number, number, number];
    };
    readonly lift: number;
    readonly sink?: number;
    readonly chamferDeg?: number;
    readonly chamfer?: number;
    readonly kind?: 'plate' | 'block';
}) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('plateFaces', args);

/**
 * loopCutFaces(faces, edge, opts?): `faces` (one part's mesh) with loops cut round the ring of four-sided faces through
 * `edge` ({ a, b } or { near }). Two triangles count as one quad where they share attributes, make a convex
 * quadrilateral and bend less than 40 degrees, so a curved loft side stored as two triangles is crossed like a quad.
 * The ring is walked across each quad's opposite edge both ways; it closes, or ends each way at an open edge or at a face that isn't four-sided (a triangle or
 * a larger face, which gets the loops' points on that side and stays one face). `opts.count` evenly
 * spaced loops (1 by default, at most 64), or one at fraction `opts.at` of each crossed edge from the edge's `a` end
 * (with { near }, from its end nearer the point), so the loop runs parallel. Each crossed quad becomes count + 1 quads (two triangles each where bent); new corners mix
 * the edge ends' UVs and normals; other faces come back unchanged. Returns { faces, rings }. Refused, naming the place,
 * where no four-sided face lies on either side of the edge, at an edge on three faces, and at an edge the faces lack.
 */
export const loopCutFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], edge: {
    readonly a: readonly [number, number, number];
    readonly b: readonly [number, number, number];
} | {
    readonly near: readonly [number, number, number];
}, opts?: {
    readonly count?: number;
    readonly at?: number;
} | undefined) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly rings: number;
} = (...args) => ask('loopCutFaces', args);

/**
 * meshTopology(faces): one part's welded view, as the hull tools see it: `points` (corners welded at FUZZ), `edges` as
 * pairs of point ids (no diagonal inside a four-sided face, and none between two tri faces that pair as one quad),
 * `faces` (each stored face's point ids in drawn order: 4 for a quad face, 3 for a tri face), `corners` (each stored
 * face's triangles as point id triples) and `pairs` (for each stored face, the other tri face it pairs with as one
 * quad, or null). Frozen throughout. The welding is done once per faces array and shared with edgeLoop and faceLoop,
 * so calls on the same array give the same object back (for the last two arrays asked about). A faces
 * array must not be changed after it is passed in; edits build new ones.
 */
export const meshTopology: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[]) => {
    readonly points: readonly (readonly [number, number, number])[];
    readonly edges: readonly (readonly [number, number])[];
    readonly faces: readonly (readonly number[])[];
    readonly corners: readonly (readonly (readonly [number, number, number])[])[];
    readonly pairs: readonly (number | null)[];
} = (...args) => ask('meshTopology', args);

/**
 * edgeLoop(faces, edge): the edge loop through `edge` ({ a, b } or { near }) as Blender selects one, as { a, b } edges
 * in walk order, `edge` first: from each end, on across points with exactly four edges, none of them open, taking the
 * edge that shares no face with the one before; it stops at any other point or at an open edge, or closes on itself.
 * An open edge gives the open edges it runs on with (the boundary loop). An edge between a quad (stored, or a pair of
 * triangles the game could not keep as one quad) and a flat region of faces that aren't stored quads, with more than
 * four edges round it (a loft's cap, a fan cap), runs round that region's border, as Blender walks round an n-gon. A
 * flat area of triangles counts as a region whoever made it, so on an imported part a crease between curved and flat
 * faces walks the flat area's border, where the same mesh built from quads walks the quad loop (a known limit). A bent
 * quad stored as two triangles counts as one face. Refused for an edge the faces lack and for the diagonal across a four-sided face.
 */
export const edgeLoop: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], edge: {
    readonly a: readonly [number, number, number];
    readonly b: readonly [number, number, number];
} | {
    readonly near: readonly [number, number, number];
}) => readonly {
    readonly a: readonly [number, number, number];
    readonly b: readonly [number, number, number];
}[] = (...args) => ask('edgeLoop', args);

/**
 * faceLoop(faces, edge): the face loop through `edge` ({ a, b } or { near }) as Blender selects one: the ring of
 * four-sided faces crossed through it, as stored face numbers ascending; a bent quad stored as two tri faces gives both. The
 * ring ends, keeping the faces crossed, at an open edge, a triangle, a face it has already crossed, a return turned
 * over, or an edge on three faces. Refused for an edge the faces lack, the diagonal across a four-sided face, and an
 * edge itself on three faces.
 */
export const faceLoop: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], edge: {
    readonly a: readonly [number, number, number];
    readonly b: readonly [number, number, number];
} | {
    readonly near: readonly [number, number, number];
}) => readonly number[] = (...args) => ask('faceLoop', args);

/**
 * similarFaces(faces, seeds, by): the indices of `faces` alike to any of the faces `seeds` names, ascending, the seeds
 * included, as the game stores faces: by 'paint', the same stored theme and paint alpha (and for a face with no theme
 * the same paint colour), every face with no paint alike; by 'material', the same palette slot shown (texture index 15
 * shows as 14); by 'attributes', every setting the game stores the same. Two tri faces that pair as one quad (as
 * meshTopology's pairs has them) come together. Refused for a seed the faces lack and for any other `by`.
 */
export const similarFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], seeds: readonly number[], by: SimilarBy) => readonly number[] = (...args) => ask('similarFaces', args);

/** slotsOfPart(design, id): the palette slots part `id`'s faces show, every state's faces counted (as slotReport counts them), ascending; [] for a part with no faces. */
export function slotsOfPart(d: Design, id: number): readonly number[] {
  return ask('slotsOfPart', [d, id]);
}

/**
 * partsOnSlots(design, slots): the ids of the parts with at least one face (in any state) on one of the palette slots
 * `slots` (0 to 14), ascending. The parts sharing a material with part 7 are partsOnSlots(design, slotsOfPart(design, 7)).
 */
export function partsOnSlots(d: Design, slots: readonly number[]): readonly number[] {
  return ask('partsOnSlots', [d, slots]);
}

/**
 * staleNormalCorners(faces): how many corners of `faces` (one part's mesh) store a normal more than 25 degrees (Drydock's
 * threshold) from the one their surface gives: what an edit-mode move relights them to with every point moved. Faces
 * lit flat stay flat; the rest are smoothed the way the part's corners already are (corners sharing a normal averaged
 * together with no crease limit, corners stored apart kept apart, by the game's Smooth Vertices average where the part's
 * normals fit it), and a group stored against its faces is compared turned round. Corners lit from behind are not
 * counted (the normal-against-facing note names them). The normals-stale shape note counts the same corners.
 */
export const staleNormalCorners: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[]) => number = (...args) => ask('staleNormalCorners', args);

/**
 * pushPullFaces(faces, region, opts): `faces` (one part's mesh) with the faces at indices `region` moved `opts.distance`
 * feet (positive outward), each face square to itself ('normals', the default) or all along `opts.direction` [x, y, z],
 * and walls grown from the region's edge to its moved copy, lit flat or, with `walls: 'smooth'`, smooth round the loop.
 * Where a wall would lie in the plane of the face beside it, that face slides and stretches instead; an open rim edge
 * moves with the region. With `segment: true` a wall grows there too, unless that face lies ahead of the move.
 * Returns { faces, walls, stretched }: the walls added and the faces beside the region that
 * slid (took a moved corner or were cut at one; a face only re-triangulated where a flat patch was made again isn't
 * counted). Refused as the pushPull edit is, naming the place.
 */
export const pushPullFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], region: readonly number[], opts: {
    readonly distance: number;
    readonly direction?: "normals" | readonly [number, number, number] | undefined;
    readonly walls?: 'flat' | 'smooth';
    readonly segment?: boolean;
}) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly walls: number;
    readonly stretched: readonly number[];
    readonly moved: readonly {
        readonly from: readonly [number, number, number];
        readonly to: readonly [number, number, number];
    }[];
    readonly made: readonly number[];
} = (...args) => ask('pushPullFaces', args);

/**
 * insetFaces(faces, region, opts): `faces` (one part's mesh) with the faces at indices `region` inset by `opts.width`
 * feet, as the inset edit does: one border round the region's edge ('region', the default) or one round each face
 * ('each', the whole part allowed). Each new point lies on the faces where the edges' lines, moved the width in on the
 * tangent plane, meet, and takes the corner data there; ring quads join the old edge to the new, taking the bordering
 * face's attributes. Returns { faces, ringFaces }: the ring faces come last. Refused as the edit is, naming the place.
 */
export const insetFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], region: readonly number[], opts: {
    readonly width: number;
    readonly mode?: 'region' | 'each';
}) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly ringFaces: number;
} = (...args) => ask('insetFaces', args);

/**
 * subdivideFaces(faces, opts?): `faces` (one part's mesh) subdivided as the subdivideParts edit does: `opts.levels`
 * levels (1 by default, at most 4), 'smooth' (Catmull-Clark, sharp edges past `creaseDeg` or named in `creases` kept)
 * or 'flat' (no point moves); new faces the game takes as flat stay four-sided, the rest are two triangles. In smooth
 * mode normals are smoothed at `creaseDeg` with every sharp edge lit sharp; flat mode keeps the faces' own lighting.
 * Refused, naming the place, as the edit is, and past `maxTriangles` or the most a whole
 * design can hold.
 */
export const subdivideFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], opts?: {
    readonly levels?: number;
    readonly mode?: 'smooth' | 'flat';
    readonly creaseDeg?: number;
    readonly creases?: readonly ({
        readonly a: readonly [number, number, number];
        readonly b: readonly [number, number, number];
    } | {
        readonly near: readonly [number, number, number];
    })[] | undefined;
    readonly maxTriangles?: number;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('subdivideFaces', args);

/**
 * bevelFaces(faces, edges, opts): `faces` (one part's mesh) with the edges `edges` picks beveled ({ edges: [...] } or
 * { sharperThanDeg, within? }), as the bevelEdges edit does with `opts` ({ width, segments?, profile? }): a round or
 * chamfered strip in place of each edge, from `width` feet on its one side to `width` feet on the other, and every corner
 * closed. Faces it doesn't reach come back as the same objects. Refused as the edit is, naming the place.
 */
export const bevelFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], edges: {
    readonly edges: readonly ({
        readonly a: readonly [number, number, number];
        readonly b: readonly [number, number, number];
    } | {
        readonly near: readonly [number, number, number];
    })[];
} | {
    readonly sharperThanDeg: number;
    readonly within?: readonly [readonly [number, number, number], readonly [number, number, number]] | undefined;
}, opts: {
    readonly width: number;
    readonly segments?: number;
    readonly profile?: 'round' | 'chamfer';
}) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('bevelFaces', args);

/**
 * filletFaces(a, b, opts): the closed solids `a` and `b` joined with a fillet of `opts.radius` feet (`opts.segments`, 1 to
 * 64, steps to a section; `opts.paint` 'a', 'b' or 'split', whose paint the strip takes), as the filletParts edit does it: their union with a round strip along each seam, each shell
 * trimmed back to it. Refused as the edit is, naming the place; the notes the edit gives (corners cut square) are the
 * edit's.
 */
export const filletFaces: (a: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], b: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], opts: {
    readonly radius: number;
    readonly segments?: number;
    readonly paint?: (typeof FILLET_PAINTS)[number];
}) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('filletFaces', args);

/**
 * bridgeFaces(a, endA, b, endB, opts?): `a` (one part's mesh) with a tube from `endA` ({ region: [face numbers] },
 * removed, or { opening: EdgeRef }) to `endB`, on `b`'s faces (which then join a's, after them) or, with `b` null, on
 * `a`'s too, as the bridge edit builds it with `opts`. Faces not removed come back as the same objects; the tube's come
 * last. Refused as the edit is, naming the place.
 */
export const bridgeFaces: (a: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], endA: {
    readonly region: readonly number[];
} | {
    readonly opening: {
        readonly a: readonly [number, number, number];
        readonly b: readonly [number, number, number];
    } | {
        readonly near: readonly [number, number, number];
    };
}, b: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] | undefined, endB: {
    readonly region: readonly number[];
} | {
    readonly opening: {
        readonly a: readonly [number, number, number];
        readonly b: readonly [number, number, number];
    } | {
        readonly near: readonly [number, number, number];
    };
}, opts?: {
    readonly segments?: number;
    readonly curve?: 'straight' | 'smooth';
    readonly strength?: number;
    readonly twist?: number;
    readonly faceAttributes?: {
        readonly colorTheme?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly opacity?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly paint?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly reflectivity?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly selfIllumination?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly shine?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly surfaceEffect?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
        readonly texIndex?: number | {
            readonly spec: number;
            readonly a: number;
            readonly r: number;
            readonly g: number;
            readonly b: number;
            readonly pad: number;
        } | null | undefined;
    } | undefined;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('bridgeFaces', args);

/**
 * deformFaces(faces, deform, range): `faces` (one part's mesh) tapered, twisted or bent over `range`, as the deformPart
 * edit does. Faces wholly at or before `from` come back as the same objects. Returns { faces, bentQuads, normalsPulled,
 * coarse }: the moved quads now two triangles, the corner normals pulled in, and each edge turning more than 20 degrees
 * ({ at, turnDeg }). Refused as the edit is, naming the place.
 */
export const deformFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], deform: {
    readonly taper: {
        readonly scale: number | Vec2;
    };
} | {
    readonly twist: {
        readonly angleDeg: number;
    };
} | {
    readonly bend: {
        readonly angleDeg: number;
        readonly toward: readonly [number, number, number];
    };
}, range: {
    readonly axis: "x" | "y" | "z" | readonly [number, number, number];
    readonly through?: readonly [number, number, number] | undefined;
    readonly from: number;
    readonly to: number;
    readonly ease?: 'linear' | 'smooth';
}) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly bentQuads: number;
    readonly normalsPulled: number;
    readonly coarse: readonly {
        readonly at: readonly [number, number, number];
        readonly turnDeg: number;
    }[];
} = (...args) => ask('deformFaces', args);

/**
 * decimateFaces(faces, { target, maxErrorFt?, creaseDeg?, locked? }): `faces` (one part's mesh) decimated as the
 * decimateParts edit does one part, joins aside. Faces no collapse touched come back as the same objects. Returns
 * { faces, before, after, maxErrorFt, stoppedBy }: maxErrorFt is how far the surface moved, in feet, never more than
 * the bound. Refused as the edit is.
 */
export const decimateFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], opts: {
    readonly target: {
        readonly triangles: number;
    } | {
        readonly ratio: number;
    } | {
        readonly maxErrorFt: number;
    };
    readonly maxErrorFt?: number;
    readonly creaseDeg?: number;
    readonly locked?: readonly (readonly [number, number, number])[] | undefined;
}) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly before: number;
    readonly after: number;
    readonly maxErrorFt: number;
    readonly stoppedBy: DecimateStop;
} = (...args) => ask('decimateFaces', args);

/**
 * shellFaces(faces, { thickness, side?, rim? }): `faces` (an open surface) given an even thickness, as the shellPart
 * edit does: a closed solid facing out. With side 'in' (the default) the faces given come back as the same objects.
 * Returns { faces, rims }, the rims one ring round each open loop. Refused as the edit is, naming the place.
 */
export const shellFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], opts: {
    readonly thickness: number;
    readonly side?: 'in' | 'out' | 'both';
    readonly rim?: 'flat' | 'smooth';
}) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly rims: number;
} = (...args) => ask('shellFaces', args);

/**
 * symmetrizeFaces(faces, { axis?, at?, keep? }): `faces` (one part's mesh) made whole from one half, as the
 * symmetrizePart edit does without a twin: split at the plane where they cross it, corners within 3 mm moved onto it,
 * the far side and faces in the plane dropped, the kept half mirrored, seam normals smooth below 40 degrees. Faces
 * with no corner on the plane come back as the same objects. Returns { faces, dropped, seamPoints, snapped, notes }.
 * Refused as the edit is, naming the place.
 */
export const symmetrizeFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], sym: {
    readonly axis?: 'x' | 'y' | 'z';
    readonly at?: number;
    readonly keep?: 'positive' | 'negative';
    readonly twin?: number | 'new';
}) => {
    readonly faces: readonly {
        readonly type: FaceType;
        readonly attr: Uint8Array;
        readonly tris: readonly (readonly {
            readonly pos: readonly [number, number, number];
            readonly uv: readonly [number, number];
            readonly normal: readonly [number, number, number];
            readonly extra: Uint8Array;
        }[])[];
        readonly edges: readonly Uint8Array<ArrayBufferLike>[];
    }[];
    readonly dropped: number;
    readonly seamPoints: number;
    readonly snapped: number;
    readonly notes: readonly string[];
} = (...args) => ask('symmetrizeFaces', args);

/**
 * radialArray(faces, count, { dir, through? }, { sweepDeg? }?): `count` copies of `faces` turned about the line along
 * `dir` ('x', 'y', 'z' or a direction [x, y, z]) through `through` (the origin by default): copy k by k * 360 / count
 * degrees, or, when `sweepDeg` is under 360, by k * sweepDeg / (count - 1) so both ends get a copy. The first copy is
 * the faces as they are. Quarter turns are exact, with no -0; normals turn with the faces. Refused before copying when
 * count times the faces' triangles is more than MAX_SHAPE_TRIANGLES, for a zero axis, a sweepDeg of 0 with more than
 * one copy, and a sweep past 360.
 */
export const radialArray: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], count: number, axis: {
    readonly dir: "x" | "y" | "z" | readonly [number, number, number];
    readonly through?: readonly [number, number, number] | undefined;
}, opts?: {
    readonly sweepDeg?: number;
} | undefined) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('radialArray', args);

/**
 * transformFaces(faces, m): `faces` moved by `m` as transformParts moves a part's: positions as points, normals by the
 * inverse transpose, and under a mirror each triangle reversed so it keeps facing out. The input is not changed.
 */
export const transformFaces: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[], m: readonly number[]) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('transformFaces', args);

/** reverseFacing(faces): the same faces facing the other way (inner faces for a room, say). */
export const reverseFacing: (faces: readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[]) => readonly {
    readonly type: FaceType;
    readonly attr: Uint8Array;
    readonly tris: readonly (readonly {
        readonly pos: readonly [number, number, number];
        readonly uv: readonly [number, number];
        readonly normal: readonly [number, number, number];
        readonly extra: Uint8Array;
    }[])[];
    readonly edges: readonly Uint8Array<ArrayBufferLike>[];
}[] = (...args) => ask('reverseFacing', args);

/** partReference(typeOrName): a part type's reference, by number or by name ('StationHelm', 'Helm Station', 'WalkPath'). */
export const partReference: (typeOrName: string | number) => {
    readonly type: number;
    readonly name: string;
    readonly title: string;
    readonly family: ReferenceFamily;
    readonly purpose: string;
    readonly requires: readonly string[];
    readonly placement: Placement;
    readonly states?: readonly {
        readonly id: number;
        readonly name: string;
    }[] | undefined;
    readonly settings: readonly {
        readonly name: string;
        readonly kind: string;
        readonly choices?: readonly string[];
        readonly default: unknown;
        readonly meaning: string;
    }[];
    readonly source: string;
} = (...args) => ask('partReference', args);

/** partTypeName(type): a part type's name ('RoomVoid' for 72). */
export const partTypeName: (t: number) => string = (...args) => ask('partTypeName', args);

/**
 * newPart(design, type, geom, settings?, opts?): a new part of any type for the design (its lowest free id), not yet
 * added: see addPart. A station's operator takes the posture its `posture` setting says ('Sit', 'Sit Swivel 3D', 'Sit
 * Stationary', 'Stand', 'Stand Stationary'; left out, Sit Stationary, or Stand Stationary for the medic and transporter
 * stations), seated at a seat's height above the floor or standing on it, CLEARANCES.operatorDistanceFt or
 * operatorStandDistanceFt in front of the screen. opts.operator changes that: `distance` from the screen, `height` above
 * the floor, or the place itself, `at`; and `facing`, a point to face other than the screen. The game draws no chair:
 * put a seat there. operatorNotes says when one is missing (operator-no-seat), or the operator is badly placed.
 */
export function newPart(d: Design, type: number | string, geom: PartGeometry, settings?: Readonly<Record<string, SettingValue>>, opts?: NewPartOptions): Part {
  return ask('newPart', [d, type, geom, settings, opts]);
}

/**
 * getPart(design, id): the part the game holds under `id` (the last of that id in the file), or null. The design's own
 * part, not a copy: it must not be mutated (see the file header).
 */
export function getPart(d: Design, id: number): Part | null {
  const known = d !== null && typeof d === 'object' && (isHeld(d) || (d.designType === 1 && Array.isArray(d.parts)));
  return known && Number.isInteger(id) && id >= 0 && id <= 65535 ? partOf(d, id) : ask('getPart', [d, id]);
}

/**
 * facesOf(design, id, state?): part `id`'s faces; a door's, landing gear's, lift's or turret's in `state`, or in its
 * current state when left out. The design's own faces, not a copy: they must not be mutated.
 */
export function facesOf(d: Design, id: number, state?: number | null): readonly Face[] {
  return keptWithPart(d, id, `facesOf ${state ?? ''}`, (p) => (p && state == null && p.kind !== 'state' ? p.faces : ask('facesOf', [d, id, state])));
}

/**
 * shownFaces(design, id, state?): the faces the game draws for part `id` as a ship in `state` (the Preview's when left
 * out: doors as stored, gear extended), with the palette slot each face shows (`slots[i]` is `faces[i]`'s). The same
 * choice as render: an omitted part, a Sketch, a jig and the families with no solid show nothing; a turret shows its
 * Base and Gun meshes together whatever state it is stored in; a lift its Car; a door or landing gear the mesh a ship
 * shows in that state. A face's slot is its stored texture index masked to four bits, with 15 shown as 14 (shownSlot).
 * Null when the part shows nothing. The design's own faces, not copies: they must not be mutated.
 */
export function shownFaces(d: Design, id: number, state?: DesignState | null): {
    faces: readonly Face[];
    slots: readonly number[];
} | null {
  const key = state == null ? '' : JSON.stringify([state.doors, state.gear, state.canUnlockDoors]);
  return keptWithPart(d, id, `shownFaces ${key}`, (p) => {
    const r: ReturnType<typeof shownFaces> = ask('shownFaces', [d, id, state]);
    // A part with a mesh of its own shows that one: the same list, as its caches are by it.
    return r && p && (p.kind === 'list' || p.kind === 'quad') ? { faces: p.faces, slots: r.slots } : r;
  });
}

/**
 * stateShownFaces(design, id, state): door, landing gear, lift or turret `id`'s stored mesh for `state`, with the palette
 * slot each face shows (shownFaces' rule): what the view's state preview draws in the part's place. Faces [] for a state
 * stored empty (the game counts it as there and draws nothing); null when the part stores no such state, has no states,
 * or its body doesn't decode. The design's own faces, not copies: they must not be mutated.
 */
export function stateShownFaces(d: Design, id: number, state: number): {
    faces: readonly Face[];
    slots: readonly number[];
} | null {
  return keptWithPart(d, id, `stateShownFaces ${state}`, () => ask('stateShownFaces', [d, id, state]));
}

/** readSettings(part): a part's settings and their values, by setting name; {} when its layout isn't known. */
export function readSettings(part: Part): Readonly<Record<string, SettingValue>> {
  return ask('readSettings', [withoutFaces(part)]);
}

/** readPads(part): a transporter station's or console's pad locations (m_PadLocs, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:7166); [] for any other part. */
export function readPads(part: Part): readonly Vec3[] {
  return ask('readPads', [withoutFaces(part)]);
}

/** setPads(part, pads): the part with these pad locations; a transporter station or console only. Add it back with addPart or a replace. */
export function setPads(part: Part, pads: readonly Vec3[]): Part {
  const bare = withoutFaces(part);
  const made: Part = ask('setPads', [bare, pads]);
  return bare === part ? made : { ...made, faces: part.faces };
}

/** settingSpecs(part): the settings a part has, given its type and version: name, kind, choices and range. */
export function settingSpecs(part: Part): readonly SettingSpec[] {
  return ask('settingSpecs', [withoutFaces(part)]);
}

/**
 * checkDesign(design, options?): every ship check the designer ports (the game's Finalize checks, then the designer's
 * collision and pathing diagnostics), with the problems each found and their repairs. The compressed-size estimate
 * uses the game's own zlib (1.3.2) at level 6. `{ shapeNotes: true }` adds the shape notes (faces lit from behind, collapsed and
 * sliver faces, T-junctions, void shells the inside test misreads, ragged seams, thin wedges, flat bands, breaks in the
 * light, the triangle budget); they are off by default.
 * `{ exactCompressed: false }` is for the edit path: a design whose v2 payload passes the compressed-size bound gets the
 * quick level-3 figure, marked `compressed.exact` false, in place of the level-19 one (seconds on a large payload).
 * SohError for any other option. Never throws on a well-formed design. The result is cached per design and must not
 * be mutated (see the file header).
 */
export function checkDesign(d: Design, opts?: {
    shapeNotes?: boolean;
    exactCompressed?: boolean;
}): CheckResult {
  return ask('checkDesign', [d, opts]);
}

/**
 * allChecks(design, options?): checkDesign with operatorNotes(design) added after its problems, so one call gives every
 * check. Takes the options checkDesign takes ({ shapeNotes: true } adds the shape notes); SohError for any other. The
 * operator notes are severity 'note' and never block finalize, so finalizeBlocked and complete are checkDesign's. The
 * result is cached per design and must not be mutated (see the file header).
 */
export function allChecks(d: Design, opts?: {
    shapeNotes?: boolean;
    exactCompressed?: boolean;
}): CheckResult {
  return ask('allChecks', [d, opts]);
}

/**
 * previewImport(design, data, opts): what importMesh(data, opts) would make in `design` and what it would cost, changing
 * nothing: { triangles, dropped, flippedToCw, parts, bytesEstimate, budgetLeftAfter, materialsUsed, glowClampedCorners,
 * fileNormalsFlipped }. `materialsUsed` names the materials the faces carry, `glowClampedCorners` the corners whose
 * colour would have darkened (with `glow`), and `fileNormalsFlipped` the file's normals that pointed against their
 * face and were turned to face it (with `normals: 'file'`). `triangles` are the faces made,
 * `dropped` the degenerate triangles left out, `flippedToCw` the triangles turned to wind like the rest of their shell,
 * `bytesEstimate` what the parts add to the game's memory figure (hull silhouettes included) and `budgetLeftAfter` what
 * is left of the 120,000,000-byte limit after: below 0 when the import is over it (the import is still made, and the
 * report carries a `warning`: past 121,200,000 bytes, 101 %, that Finalize will refuse the design). Throws SohError for
 * a file past 64 MB or that can't be read, naming its problem, for one of more triangles than fit under Drydock's safety
 * limit (counted before any face is built), and for a split past 65,534 parts.
 */
export function previewImport(d: Design, data: Uint8Array, opts: ImportOptions): ImportReport {
  return ask('previewImport', [d, data, opts]);
}

/**
 * exportFaces(design, ids): how the faces of parts `ids` (null: as exportMesh) go into an OBJ file. A face with a hole, or
 * whose picture is uneven, or that bends, goes out as several polygons; a part too large to look for faces in goes out as
 * triangles. Changes nothing.
 */
export function exportFaces(d: Design, ids: readonly number[] | null): ExportedFaces {
  return ask('exportFaces', [d, ids]);
}

/**
 * exportMesh(design, ids, opts): parts `ids` (null: every Hull and Mesh part the game holds) as a model file's bytes,
 * changing nothing. `opts.format` 'obj' writes Wavefront OBJ text with whole faces (exportFaces), 'glb' a glTF 2.0
 * binary of triangles. Corners are divided by
 * `opts.unitsToFeet` (FEET_PER_METER for meters, 1 for feet, as importMesh takes it) and, with `opts.upAxis` 'y', turned
 * from the game's z up to y up; each face is wound counter-clockwise, as the formats take a front; every corner's
 * stored normal (at unit length) and UV are written, and the faces of each palette slot used get a material named
 * "slot <n>". A door's, gear's, lift's or turret's faces are those of its current state. So a file written with one unit
 * and up axis imports back, with the same unit and up axis, to the same shape facing the same way. Throws SohError
 * for an id the design doesn't hold, and when the parts have no faces.
 */
export function exportMesh(d: Design, ids: readonly number[] | null, opts: ExportOptions): Uint8Array {
  return ask('exportMesh', [d, ids, opts]);
}

/**
 * problemKey(problem): a problem's identity across edits, as text: its id, its part ids sorted and its points rounded
 * to 0.01 ft. A 0.001 ft nudge keeps the key and a 0.1 ft move changes it (a point that crosses a rounding boundary
 * also changes it).
 */
export function problemKey(p: Problem): string {
  return ask('problemKey', [p]);
}

/**
 * checkDelta(before, after): which problems the later check added and which it resolved, matched by problemKey, with
 * the number in both: { added, resolved, unchanged }. Problems with the same key are counted, not merged: two before
 * and one after is one resolved.
 */
export function checkDelta(before: readonly Problem[], after: readonly Problem[]): CheckDelta {
  return ask('checkDelta', [before, after]);
}

/** explainProblem(problem): a problem as plain text: its title, its detail, then what to do. */
export function explainProblem(p: Problem): string {
  return ask('explainProblem', [p]);
}

/**
 * operatorNotes(design): the notes on stations whose operator is badly placed: seated at the floor (the game sinks them
 * into it) or with no seat under them (it draws none), standing above the floor, in a wall or no room, facing away from the
 * screen, with something hiding all of it, or with the eye below the screen or, for a pilot, below the window ahead.
 * Problems of severity 'note' (explainProblem takes them); checkDesign doesn't run it.
 */
export function operatorNotes(d: Design): readonly Problem[] {
  return ask('operatorNotes', [d]);
}

/** fitReport(design): how the interior fits the hull: each room's vertices outside it, headroom and tight clearances, and the scale that fixes it. */
export function fitReport(d: Design): FitReport {
  return ask('fitReport', [d]);
}

/** render(design, opts?): the design drawn from one view, as PNG bytes. Throws SohError for bad options. */
export function render(d: Design, opts?: RenderOptions | null): Uint8Array {
  return ask('render', [d, opts]);
}

/**
 * renderWithNotes(design, opts?): render, with notes on what the picture can't show as the game does: the texture library
 * not found, a palette slot whose image can't be decoded, a palette image left out because the palette's images take
 * too much memory.
 */
export function renderWithNotes(d: Design, opts?: RenderOptions | null): {
    png: Uint8Array;
    notes: string[];
} {
  return ask('renderWithNotes', [d, opts]);
}

/** contactSheetWithNotes(design, views, opts?): contactSheet, with renderWithNotes' notes, each once. */
export function contactSheetWithNotes(d: Design, views: readonly ViewName[], opts?: Omit<RenderOptions, 'view'> | null): {
    png: Uint8Array;
    notes: string[];
} {
  return ask('contactSheetWithNotes', [d, views, opts]);
}

/**
 * renderWithDescription(design, opts?): renderWithNotes' picture with a plain-text description of it, for a reader
 * that can't see it. Lines in a fixed order: the view; the parts that own a pixel of the picture, counted by part type
 * (partTypeName) in name order; the overlays shown; the problem markers in the picture by marker number, with each
 * problem's id and problemKey; then the notes. The same design and options always give the same text. A part owns a
 * pixel where it is the nearest surface at the most of that pixel's samples; a sample no side-by-side neighbour shares
 * isn't counted, so a pinhole in the drawing doesn't list what shows through it, at any size (over 1536 px a sample is a
 * pixel). A part a pixel wide is listed; one seen only as lone samples, like a diagonal one sample wide, is not. A
 * cutaway lists Hull where it draws the inside of the hull.
 */
export function renderWithDescription(d: Design, opts?: RenderOptions | null): {
    png: Uint8Array;
    description: string;
} {
  return ask('renderWithDescription', [d, opts]);
}

/**
 * contactSheetWithDescription(design, views, opts?): contactSheetWithNotes' sheet with a description: each tile's view
 * and visible parts, then the overlays, the problem markers by tile and the notes, as renderWithDescription's.
 */
export function contactSheetWithDescription(d: Design, views: readonly ViewName[], opts?: Omit<RenderOptions, 'view'> | null): {
    png: Uint8Array;
    description: string;
} {
  return ask('contactSheetWithDescription', [d, views, opts]);
}

/** contactSheet(design, views, opts?): several named views tiled in one PNG, all at one scale so they compare. */
export function contactSheet(d: Design, views: readonly ViewName[], opts?: Omit<RenderOptions, 'view'> | null): Uint8Array {
  return ask('contactSheet', [d, views, opts]);
}

/**
 * atlasMaterial(spec, where?): a bake material given as fields, as bakeAtlas's material callback returns it: { colour }
 * gives the colour, { pattern: 'hullPlating', panelFt?, seed?, tone? } the procedural plating, { image, tileFt, tint? }
 * the tiling image. Refuses a name it doesn't take, a value of the wrong kind, none or more than one of colour, pattern
 * and image, and an image without tileFt, naming each field from `where` (default "atlasMaterial: spec"), so a caller
 * can name its own field ("paint_atlas_sheet: material.colour must be a colour ...").
 */
export function atlasMaterial(spec: AtlasMaterialSpec, where?: string): readonly number[] | AtlasMaterial | AtlasPattern {
  return ask('atlasMaterial', [spec, where]);
}

/**
 * atlasMark(spec, where?): a bake marking given as fields, as bakeAtlas's marks take it. Refuses a name it doesn't take,
 * a missing one and a value of the wrong kind, naming each field from `where` (default "atlasMark: spec").
 */
export function atlasMark(spec: AtlasMarkSpec, where?: string): AtlasMark {
  return ask('atlasMark', [spec, where]);
}

/**
 * slotReport(design): each of the 15 texture palette slots in order: library texture, custom image or empty; how many
 * faces use it (door, gear, lift and turret states included); and for an image its size, PNG bytes, decoded memory
 * bytes (4 a pixel for RGBA, 1 for a palette PNG), its share of the 120,000,000-byte memory and 14,000,000-byte
 * compressed limits (over either blocks Finalize), and whether it is over the game's 2048 px, past which the game
 * scales it down when it opens or finalizes the design. A custom image
 * that matches a library texture (pixel for pixel, or by perceptual hash at another size) carries duplicateOfLibrary
 * and a note that the library slot would cost no memory; when the bundled library textures can't be read (a page
 * without Node, a broken install), custom slots note that they weren't checked.
 */
export function slotReport(d: Design): readonly SlotRow[] {
  return ask('slotReport', [d]);
}

/** faceSlot(face): the palette slot (0 to 14) a face shows, as the game reads its texture index: the slot to ask imageSizeOf about. */
export function faceSlot(face: Face): number {
  return ask('faceSlot', [face]);
}

/**
 * imageSizeOf(design, slot): the [width, height] in pixels of what palette slot `slot` shows: its stored image's own
 * size, or its library texture's real one (most are 256 x 256, not all: TEXTURE_LIBRARY's `size`). Width and height are
 * independent, each from 1 to 2048 for a stored image, so never assume a square.
 */
export function imageSizeOf(d: Design, slot: number): readonly [number, number] {
  return ask('imageSizeOf', [d, slot]);
}

/**
 * libraryTextureRule(id): how the game loads library texture `id` (AuTextureLibItem::LibraryTexture,
 * OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:672-692): the id whose image shows (an id past the end, or not
 * an integer, shows 0), whether v repeats or clamps ('clamp' for 122 to 128; u always repeats), that it is mipmapped,
 * and the alpha at or below which a texel turns clear (51 for 122, else null). Frozen.
 */
export function libraryTextureRule(id: number): LibraryTextureRule {
  return ask('libraryTextureRule', [id]);
}

/**
 * libraryTexturePng(id): the PNG bytes bundled with Drydock for library texture `id` (the image of
 * libraryTextureRule(id).shownId, the official file unchanged); null without Node or when the file can't be read.
 */
export function libraryTexturePng(id: number): Uint8Array | null {
  return ask('libraryTexturePng', [id]);
}

/**
 * libraryTextureImage(id, png, maxSize?): `png` decoded as the game loads library id `id` (RGBA, top row first, Old
 * Spacecraft's alpha cut applied before any mip level is made), at the largest mip level whose sides are both at most
 * `maxSize` (default: no limit); `level` says which. Refused when the bytes don't decode. Pure.
 */
export function libraryTextureImage(id: number, png: Uint8Array, maxSize?: number | null): LibraryTextureImage {
  return ask('libraryTextureImage', [id, png, maxSize]);
}

/**
 * slotSources(design): what each of the 15 texture palette slots shows, by the palette's bytes alone (decoding is the
 * renderer's): { kind: 'image', slot, fallback } for a custom image, `fallback` the library texture shown if it doesn't
 * decode (slot 1's the plate); { kind: 'library', id, plate } for a library texture (`id` the id shown; `plate` for slot
 * 1's hull-material plate, shown when it has no image), also for an image whose header puts it past the decoder's limit
 * or the palette's images past their total; { kind: 'none' } past the design's palette (AuScDesign::ShaderTexturePalette,
 * OpenShoresMain@ae5f268 src/lib/data/designs/auscdesign.cpp:1735-1779). Frozen.
 */
export function slotSources(d: Design): readonly SlotSource[] {
  return ask('slotSources', [d]);
}

/**
 * ownPicture(design, part, opts?): what part `part` (by id) shows on its slot-0 faces instead of the palette, as the game's
 * designer draws it (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4382-4451, 5144-5148): `key`,
 * 'picture:<file>' (a screen's, station's or icon part's picture, a spot's commodity icon, a light bulb's by its cone, the
 * turret's screen, ImperiumFlag.png), 'name:<the part's own text>', 'icon:<PartTypeName>' for an icon part drawn with
 * Drydock's icons (opts.iconParts 'drydock', the default; 'icon:ItemSpot+c_Hammer.png' for a spot holding a commodity; a
 * Runway is always 'picture:txLandingSystem.png', a strip made for its shape)
 * or 'sketch:<stored path>', and `bright`, true for the screens and stations
 * whose faces all draw at full self-illumination (not the life-support screen). Its faces keep their own paint, opacity and glow; its other slots show the palette. Null for a
 * part without its own picture, or one the design doesn't have. Pure: no Node needed.
 */
export function ownPicture(d: Design, part: number, opts?: PictureOptions | null): OwnPicture | null {
  return ask('ownPicture', [d, part, opts]);
}

/**
 * drawnInDesigner(design, part): whether the game's designer draws part `part` (by id) at all: false for an old-style
 * console (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4316-4323) and for an item or vehicle spot
 * set to a commodity with no icon (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4441-4447); true
 * otherwise. Renders in the 'edit' look leave the same parts out. Pure.
 */
export function drawnInDesigner(d: Design, part: number): boolean {
  return ask('drawnInDesigner', [d, part]);
}

/**
 * sketchPath(design, part): the path of the image Sketch part `part` (by id) names, as the design stores it (a path on
 * the computer that made it); null for another part or one naming none. Core never reads it: read it under your own
 * file rules and pass the bytes to ownTextureImage's `sketch` or a render's `sketchImages`. Pure.
 */
export function sketchPath(d: Design, part: number): string | null {
  return ask('sketchPath', [d, part]);
}

/**
 * ownTextureImage(design, part, opts?): the pixels of part `part`'s picture as core's renders sample it in the 'edit'
 * look (RGBA, top row first; pictures clamped both ways and mipmapped, names clamped without mip levels), with `key` as
 * ownPicture gives it. For a Sketch, `opts.sketch` is its image's bytes (a PNG or BMP the caller read from sketchPath).
 * Null for a part without its own picture, when the picture can't be read here (renders then draw a plain panel), and
 * for a Sketch without bytes or whose bytes don't decode within the limits (its plain faces show).
 */
export function ownTextureImage(d: Design, part: number, opts?: PictureOptions | null): OwnTextureImage | null {
  return ask('ownTextureImage', [d, part, opts]);
}

/**
 * stepEffectClock(clock, ms, roll): the effect clock at `ms` (ms since the epoch) as the game's designer steps it: the
 * sequential frame (int)((float)(ms mod 1000 / 1000) * 6), and a new random frame from roll() (a whole number 0 to 5)
 * until it differs from the last, only when the sequential frame changes. The same object when it hasn't.
 */
export function stepEffectClock(clock: EffectClock, ms: number, roll: () => number): EffectClock {
  const step = Math.trunc(Math.fround(Math.fround((ms % 1000) / 1000) * EFFECT_FRAMES_PER_SEC));
  if (step === clock.step) return clock;
  let rand: number;
  do {
    rand = roll();
    if (!Number.isInteger(rand) || rand < 0 || rand > 5) throw new RangeError(`the effect clock's roll must give a whole number from 0 to 5, not ${rand}`);
  } while (rand === clock.rand);
  return Object.freeze({ step, rand });
}

/**
 * effectImage(effect, state, clock, ms): the frame file surface effect `effect` shows ('EffManeuver3.png',
 * 'EffFTLLow1.png'), or null for none: life support, the power plant, transporter pads and the capacitor show the
 * sequential frame, the rest the random one; Live shows the FTL drives', maneuver drive's and transporter pads' Low
 * frames on odd seconds, alternating each second as the game's designer does; which seconds are odd (whole Unix
 * seconds of `ms`) is Drydock's alignment, where the game counts them on its own timer from boot. On an aerial platform
 * (design.aerialPlatform: a building, which the api doesn't open yet) the maneuver drive shows Low in Live and High, as the
 * game's designer holds it.
 * The one mapping core's renderer uses.
 */
export function effectImage(effect: number, state: EffectState, clock: EffectClock, ms: number, design?: {
    aerialPlatform?: boolean;
}): string | null {
  return ask('effectImage', [effect, state, clock, ms, design]);
}

/**
 * memoryPercent(bytes, limit?): the memory figure's whole percent of the limit as the game's report works it, truncated
 * (99.6% is 99). The game reports an error only past 100 and warns from 90.
 */
export function memoryPercent(bytes: number, limit?: number): number {
  return ask('memoryPercent', [bytes, limit]);
}

/**
 * effectFrameImage(file): effect frame `file` (a name effectImage gives, 'EffManeuver3.png') as core's renderer samples
 * it, decoded from the copy bundled with the core: RGBA, top row first. A viewer draws it with the image's bottom row
 * at v = 0, repeating both ways and mipmapped, as the game loads it (AuTextureLibItem::EffectTexture,
 * OpenShoresMain@1c4a45c src/lib/graphics/augleffects.cpp:700-706, which leaves the wrap at GL_REPEAT). Null when the
 * bundle can't be read; a name effectImage never gives is refused. Frozen.
 */
export function effectFrameImage(file: string): {
    readonly w: number;
    readonly h: number;
    readonly px: Uint8Array;
} | null {
  return ask('effectFrameImage', [file]);
}

/**
 * cornerEffect(extra): a corner's effect UV (where the surface effect's frame lands) and effect intensity, from its
 * extra bytes (a face corner's `extra`), as core's renderer reads them: (0, 0) and 1 for a corner storing none
 * (AuScPoint m_EffTx, m_EffTy and m_EffInt, OpenShoresMain@1c4a45c src/lib/math/auscface.h:479-526). The view's
 * effect attributes come from here. Frozen.
 */
export function cornerEffect(extra: Uint8Array): {
    readonly uv: readonly [number, number];
    readonly intensity: number;
} {
  return ask('cornerEffect', [extra]);
}

/**
 * tiledFaces(design, companion, ids, scaled): the faces of the parts that still wear a new part's texture at its own size,
 * which a resize keeps: more tiles, not larger ones. `scaled`: the parts are scaled whole, and those it stretches as they
 * are aren't among them (all of the ship, a room's, a placed prop's, linked copies). Else points of them are moved.
 */
export function tiledFaces(d: Design, c: Companion, ids: readonly number[], scaled: boolean): readonly { readonly part: number; readonly faces: readonly number[] }[] {
  return ask('tiledFaces', [d, c, ids, scaled]);
}

/**
 * slotsUsed(design, companion?): how many palette slots the design's faces use, every state of a door, gear, lift and turret
 * counted (paletteReport's `used`, without the rest of its work); null when a state part doesn't decode. With the companion,
 * the slots that only default floors and ceilings of rooms show aren't counted: a texture that needs one gets it.
 */
export function slotsUsed(d: Design, c?: Companion | null): number | null {
  return ask('slotsUsed', [d, c]);
}

/**
 * sketchMissWhy(why): why a Sketch part's image wasn't read, 'refused' (outside what may be read), 'missing' or
 * 'tooLarge' (past 64 MB), in the words a render's note gives; pass them as RenderOptions.sketchMisses.
 */
export function sketchMissWhy(why: 'refused' | 'missing' | 'tooLarge'): string {
  return ask('sketchMissWhy', [why]);
}

/**
 * designerFaces(design, part, opts?): the faces the game's designer draws of part `part` (by id), in the order it draws
 * them, with doors and landing gear in their stored state (the mesh each stores for it), with each face's palette slot (`slots[i]` is
 * `faces[i]`'s, shownFaces' rule) and whether the part's own picture covers it (`own[i]`: its slot-0 faces, for a part
 * ownPicture gives a picture; for a Sketch only when `opts.sketch` holds image bytes that decode). For most parts these
 * are shownFaces' faces in shownFaces' order. They differ where the designer and a ship draw differently: a door or
 * landing gear shows its stored mesh here where a ship shows a locked door's mesh, gear extended, or none, a turret its base and gun and then its own pass (the gunner screen and other states, drawn over the palette),
 * and icon parts, posts and Sketch parts, which only the designer draws. Null when the part draws nothing or the
 * designer leaves it out (drawnInDesigner). faceColours' `face` indexes `faces`. The design's own faces, not copies:
 * they must not be mutated.
 */
export function designerFaces(d: Design, part: number, opts?: PictureOptions | null): DesignerFaces | null {
  const work = (p: Part | null): DesignerFaces | null => {
    const r: DesignerFaces | null = ask('designerFaces', [d, part, opts]);
    // As shownFaces gives them, since callers find one's face in the other's list by the face itself.
    return r && p && (p.kind === 'list' || p.kind === 'quad') ? { ...r, faces: p.faces } : r;
  };
  // A picture given with the question is the caller's, and none of what is kept.
  return opts?.sketch ? work(isHeld(d) && Number.isInteger(part) ? partOf(d, part) : null) : keptWithPart(d, part, `designerFaces ${JSON.stringify(opts?.iconParts)}`, work);
}

/**
 * faceColours(design, part, opts?): each face of designerFaces(design, part, opts) (`face` is its index there) and the
 * color core's renderer gives it before lighting, at one probe point: the reference a viewer is checked against. Each
 * face's probe is the centroid of its first drawable triangle's stored UVs moved to the center of the level-0 texel it
 * falls in (`uv`; a coordinate the texture clamps, outside 0 to 1, kept as is), where GL_LINEAR gives the texel itself;
 * `texel` is that texel (0-255), `drawn` false where the designer discards it (alpha at or below 0.01, so 2 or less:
 * OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:3189), `paint` the face's paint as facePaint gives
 * it with the designer's theme colors, `colour` the two mixed in stored values
 * (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-81; the shader's pattern and damage steps
 * there are the identity for a design read from a file, with the designer's Damage Preview at 0). `source` is the
 * slot's (slotSources; a custom image that doesn't decode shows its library texture) or, on the faces the part's own
 * picture covers, { kind: 'own', key } with `own` set (ownPicture), their paint, opacity and glow kept; `glow` is 1 on
 * every face of a part drawn at full self-illumination. `skip`: 'uv' when the probe UV isn't finite. A face with no drawable triangle is null; the whole is null when the part draws nothing or the designer
 * leaves it out (drawnInDesigner). For a Sketch, `opts.sketch` is its image's bytes; without them its faces show their
 * slots. `opts.iconParts` says which pictures icon parts show, as ownPicture's. Frozen.
 */
export function faceColours(d: Design, part: number, opts?: FaceColourOptions | null): readonly (FaceColour | null)[] | null {
  return ask('faceColours', [d, part, opts]);
}

/**
 * cornerGlow(extra): a corner's glow color from its extra bytes (a face corner's `extra`), [r, g, b] 0-1, as core's
 * renderer reads it; black for a corner storing none. faceColours' `vertexGlow` is the mean over a face's probe triangle.
 */
export function cornerGlow(extra: Uint8Array): readonly [number, number, number] {
  return ask('cornerGlow', [extra]);
}

/**
 * litFaceColour(colour, light): face colour `colour` (a faceColours entry) under light factor `light` (0 to 1, each
 * channel), 0-255, as the game combines them in stored values: round(colour × min(1, mix(light, 1, glow) +
 * vertexGlow[k])), in 32-bit floats (OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.v.glsl:63-70,
 * OpenShoresMain@ae5f268 src/lib/graphics/resources/shaders/Sc.f.glsl:79-89, 119-126). Frozen.
 */
export function litFaceColour(c: FaceColour, light: number): readonly [number, number, number] {
  return ask('litFaceColour', [c, light]);
}

/**
 * editLights(): the lights the game's designer lights a design with in its edit view: its three suns, fixed in the
 * design's frame 10,000 ft out (DaDesignBase::GetRenderLightsRecursive, OpenShoresMain@1c4a45c
 * src/lib/atom/entities/design/dadesignbase.cpp:72-95), and a hemispheric ambient of MaxAmbientStarlight whose up is
 * the eye's back, so it turns with the camera (OpenShoresMain@1c4a45c src/lib/atom/entities/design/dadesigner.cpp:4550-4557).
 * Frozen.
 */
export function editLights(): EditLights {
  return ask('editLights', []);
}

/**
 * editLight(o): the light, 0 to 1 per channel, the designer's edit view gives a corner at `o.point` (design space) with
 * unit normal `o.normal`, seen along unit `o.toEye` (from the point to the eye) by an eye whose back (unit, toward the
 * viewer) is `o.eyeBack`, with the corner's `shine` and `reflectivity` (0 when left out): the ambient, each sun's diffuse
 * and Blinn-Phong specular, clamped to 0 to 1 (computeLighting, OpenShoresMain@1c4a45c
 * src/lib/graphics/resources/shaders/H_SunLight.glsl:218-249, 301-381). Its result is the light litFaceColour takes.
 * Frozen.
 */
export function editLight(o: {
    point: Vec3;
    normal: Vec3;
    toEye: Vec3;
    eyeBack: Vec3;
    shine?: number;
    reflectivity?: number;
}): readonly [number, number, number] {
  return ask('editLight', [o]);
}

/**
 * paintOfAttr(attr, themeColors?): facePaint from a face's attribute bytes alone (a face's `attr`), for a caller holding
 * no whole face: the same [r, g, b, amount] facePaint gives a face with those bytes. Frozen.
 */
export function paintOfAttr(attr: Uint8Array, themeColors?: ThemeColors | null): readonly [number, number, number, number] {
  return ask('paintOfAttr', [attr, themeColors]);
}

/**
 * uvReport(design, faces, imagePx?): how the faces' UVs lay out (`allBreaks` is what an acceptance test bounds: `breaks`, on edges two faces share, with `tBreaks`, at T-junctions, which edges alone can't see, and `sharedBreaks`, on edges of three faces or more; gentle ones are on bends under 31°; the faces skipped have no part in any, as `notes` says, and edges over a thousandth of a foot apart don't meet): faces measured and those skipped (with why), texture
 * pixels per foot (min, median, max; at the size of each slot's image or library texture, or `imagePx` square), stretch in those pixels (0
 * is none; `stretched` names the faces past 3), seams, mismatched edges (inside one UV island), faces with UVs out of range, and whether slot 1's custom
 * image replaces the hull material.
 */
export function uvReport(d: Design, faces: readonly UvSelection[], imagePx?: number | null): UvReport {
  return ask('uvReport', [d, faces, imagePx]);
}

/** pngSize(png): a PNG's [width, height] in pixels, read from its header without decoding it. Refused for bytes that aren't a PNG. */
export function pngSize(png: Uint8Array): [number, number] {
  return ask('pngSize', [png]);
}

/** pictureSize(bytes): a PNG's or JPEG's [width, height] in pixels, read from its header, a photo upright as it is seen. */
export function pictureSize(bytes: Uint8Array): [number, number] {
  return ask('pictureSize', [bytes]);
}

/**
 * readPicture(bytes, opts?): the pixels of a PNG or JPEG as { width, height, pixels }, 4 bytes a pixel, rows from the
 * top: pixel (x, y) starts at (y * width + x) * 4. Red, green and blue are laid over white where the picture is clear;
 * the fourth byte is its own alpha. A photo is turned upright. opts.region [x, y, width, height] reads a part alone, and
 * opts.maxSide shows it on at most so many pixels on its longer side, each the average of those it covers.
 */
export function readPicture(bytes: Uint8Array, opts?: { region?: [number, number, number, number]; maxSide?: number }): { width: number; height: number; pixels: Uint8Array } {
  return ask('readPicture', [bytes, opts]);
}

/**
 * pictureZoom(bytes, region, opts?): a region [x, y, width, height] of a PNG or JPEG enlarged, as a PNG: each pixel a
 * square with sharp sides, with a ruler in the picture's own pixels along the top and the left. opts.maxSide is its
 * longer side with the ruler, 64 to 2048 (1024 when left out). A region with more pixels than that is shown smaller.
 */
export function pictureZoom(bytes: Uint8Array, region: [number, number, number, number], opts?: { maxSide?: number }): Uint8Array {
  return ask('pictureZoom', [bytes, region, opts]);
}

/**
 * pictureEdges(bytes, from, to, opts?): every edge a line across a PNG or JPEG meets, in order: its place `at` [x, y],
 * how far `along` the line it is in pixels (to about a tenth), and the colors before and after it. (0, 0) is the
 * picture's top left corner, and pixel n covers n to n + 1, so row 50 is y = 50.5. An edge is a change of at least
 * opts.contrast (40 when left out) between level colors, as their distance in red, green and blue levels, 1 to 441.
 */
export function pictureEdges(
  bytes: Uint8Array, from: [number, number], to: [number, number], opts?: { contrast?: number },
): { at: [number, number]; along: number; before: [number, number, number]; after: [number, number, number] }[] {
  return ask('pictureEdges', [bytes, from, to, opts]);
}

/**
 * pictureOutline(bytes, opts): where the shape in a PNG or JPEG starts and ends along rows or columns (opts.along), in
 * pixels: { background, unsure, stations: [{ at, spans: [[from, to], ...], faint }] }, with every gap left open. The shape is what
 * differs from the background by opts.contrast (40 when left out); the background is the corners' color, or the one at
 * opts.background [x, y]. opts.stations (24 when left out) are spread over the shape, or lie opts.every pixels apart; over
 * opts.range [from, to] instead when it is given. `unsure` is the share of the edge that is no clear step;
 * `faint` holds a station's gaps with faint traces of something in them, which may be pale parts of the shape and no gaps. When the
 * shape can't be told from the background the answer is { unclear } with the reason, and no numbers.
 */
export function pictureOutline(
  bytes: Uint8Array,
  opts: { along: 'rows' | 'columns'; stations?: number; every?: number; range?: [number, number]; background?: [number, number]; contrast?: number },
): { background: [number, number, number]; unsure: number; stations: { at: number; spans: [number, number][]; faint: [number, number][] }[] } | { unclear: string } {
  return ask('pictureOutline', [bytes, opts]);
}

/**
 * pixelsPng(width, height, pixels, palette?): a PNG of pixels you worked out, rows from the top: the way a script draws
 * a picture of its own, for addLayer's or setLayerImage's `png`, or a new picture of applyTexture's. The bytes `pixels`
 * holds for each pixel say what they are: 4 is red, green, blue and alpha; 3 is red, green and blue; 1 is a gray, or
 * with `palette` (red, green, blue and alpha for each color, 256 colors at most) the number of a color in it. Each side
 * is 1 to 2048 px. A gray picture or one with a palette costs the design a byte a pixel (a bit with two colors), a
 * quarter of what red, green and blue cost.
 */
export function pixelsPng(width: number, height: number, pixels: Uint8Array, palette?: Uint8Array | null): Uint8Array {
  return ask('pixelsPng', [width, height, pixels, palette]);
}

/**
 * resizeToLimit(png, limit?): the PNG scaled down, keeping its aspect ratio, so neither side is over `limit` pixels
 * (default 2048, the size Drydock writes a palette image up to: the game's own limit; at most 4096, the size a reference picture is kept at); one already within it comes back unchanged. A JPEG comes back as a PNG, upright. `from` and `to`
 * are [width, height], so a caller can say the image was downscaled.
 */
export function resizeToLimit(png: Uint8Array, limit?: number | null): {
    png: Uint8Array;
    from: [number, number];
    to: [number, number];
} {
  return ask('resizeToLimit', [png, limit]);
}

/**
 * generateTexture(kind, opts?): a generated texture as a palette PNG (1-bit for two colours; more than 256, as
 * antialiased lettering can have, are quantised to 256, and `notes` says so with the error), with its size and tileFt, the feet one repeat should cover across its width. Deterministic for its
 * options. Kinds: 'hullPlating' { panelFt, seed, tone, panels, sizePx }; 'grating' { seed, tone, cells (default 4; 8
 * until 2026-11-24, so its default tileFt is 2, not 4), cellFt (default 0.5), sizePx }; 'windowStrip' { seed, hull, glow, dark, windows, lit, windowFt, sizePx }; 'stripes' { colours, widths,
 * direction: 'diagonal' | 'horizontal' | 'vertical', sizePx, tileFt }; every one of these and the presets below that takes
 * sizePx, the width, also takes heightPx, so a texture can be long or thin (square, or the kind's own shape, when left
 * out; a tiling one holds whole plates, cells or slats), except the lettered ones and wallPanels, whose text and wallFt
 * give their height. 'lettering' { text, font: 'sans' (the
 * default) | 'lcars' | 'pixel' | a font's bytes (never a path: read the file and pass its bytes), colour, background, outline, outlinePx, shadow, sizePx,
 * sizeFt, tracking, weight, antialias, upper, paddingPx, heightFt; for 'pixel' also scale and smooth }. A font you
 * supply (TrueType or CFF OpenType) is read, never copied; what a design holds is the rendered text, and the font's
 * licence terms are yours to follow. Colours are [r, g, b] or [r, g, b, a], 0-255.
 * The Starfleet-style presets (original drawings in the style) are kinds too: 'aztecPlating' { seed, tone, cells (default 32: a 48 ft tile),
 * scale: 'fine' | 'standard' | 'broad' (1, 1.5 or 3 ft cells) or cellFt, contrast (0 to 3, default 1), run: 'across' | 'up' (which way its strakes run), sizePx (default 512; 1024 for close detail, at 1,048,576 bytes of design memory against 262,144) }; 'smoothHullPlating' { seed, tone, panels, panelFt, sizePx }; 'windowRow' { seed,
 * windows, lit, windowFt, sizePx, hull, glow }; 'nacelleGrille' { slats, slatFt, sizePx, glow }; 'bussardGlow' and
 * 'deflectorGlow' { colour, sizePx, diameterFt }; 'escapePodHatch' { number, tone, sizePx, widthFt }; 'deckPlating'
 * { seed, tone, tiles, tileFt, sizePx }; 'wallPanels' { seed, wall, accent, panels, panelFt, wallFt, sizePx
 * (by default the first width from 256 that gives wallFt a whole number of pixels) };
 * 'lcarsPanel' { rows, labels, title, seed, widthPx, heightPx, widthFt }; and, each with its `text`, 'registry',
 * 'deckLabel', 'warningSign' and 'lcarsLabel'.
 */
export function generateTexture<K extends TextureKind>(kind: K, opts?: TextureOptions[K] | null): {
    png: Uint8Array;
    size: [number, number];
    tileFt: number;
    notes: string[];
} {
  return ask('generateTexture', [kind, opts]);
}

/**
 * texturePixels(kind, opts?): the pixels generateTexture(kind, opts) would draw, worked out from the options without
 * drawing anything, each left out taking the kind's default. Exact for the square kinds, the window strips and
 * lcarsPanel. For the lettered kinds (lettering, registry, deckLabel, lcarsLabel, warningSign), whose size follows from
 * the text and the font, it is an allowance for the text's length; a wallPanels image as tall as its wallFt makes it
 * can be taller than this says. imageBudget checks the real size once a texture is drawn.
 */
export function texturePixels<K extends TextureKind>(kind: K, opts?: TextureOptions[K] | null): number {
  return ask('texturePixels', [kind, opts]);
}

/**
 * tileNoise(width, height, cells, opts?): soft, seeded noise that repeats without a seam both ways, as gray pixels: a
 * byte each, rows from the top, the darkest 0 and the lightest 255. `cells` is how many blotches lie along the longer
 * side (the other side gets as many as keep them round), or [across, down]. `octaves` (1 to 8, default 3) adds finer
 * noise, each octave half the size and half the strength of the one before; one whose blotches would be under two pixels
 * is left out. The same `seed` (a whole number from 0, default 1) gives the same pixels. Each side is 1 to 2048 px.
 */
export function tileNoise(width: number, height: number, cells: number | readonly [number, number], opts?: { readonly seed?: number; readonly octaves?: number } | null): Uint8Array {
  return ask('tileNoise', [width, height, cells, opts]);
}

/**
 * drawPicture(picture, opts?): a picture of any size (1 to 2048 px a side, each side by itself) drawn from a list of simple
 * steps, bottom first, as a palette PNG (more than 256 colors: full color). `picture` is { width, height, pxPerFt?,
 * repeats?, steps }. Lengths are pixels, or all inches when `pxPerFt` is given; x runs right and y down from the top left
 * corner. It repeats without a seam unless `repeats` is false ('across' and 'down': that way alone): spacings move to the
 * nearest that comes out whole (`notes` says so past 2%), and a shape over the border comes in on the other side.
 *
 * Every step makes a gray, 0 to 1, over the whole picture. `color` is laid as strongly as the gray says, or `ramp`
 * ([[0, color], [1, color]]) gives each gray a color; `blend` and `opacity` are a layer's; `mask` is the name of an earlier
 * step ({ step, invert: true } for its opposite, a list for several); `name` lets later steps use the gray. The kinds:
 * fill, gradient, noise, lines, threads, shape, scatter, blur, levels and warp (DrawStep has the fields of each). The same
 * picture gives the same bytes. The steps know nothing of light: shade isn't painted in.
 *
 * `bytes` is what the game holds for it as a texture, in 256 colors when it has more. With `opts.preview`, a number of
 * pixels, `preview.whole` is the picture no longer than that, and `preview.piece` 256 px from its middle at their own size.
 */
export function drawPicture(picture: DrawnFrom, opts?: { readonly preview?: number } | null): DrawnPicture {
  return ask('drawPicture', [picture, opts]);
}

const thousands = (n: number): string => Math.round(n).toLocaleString('en-US');
/** A PNG's pixels by its header; null for bytes that aren't a PNG with IHDR first (the decoder says why). */
function pngPixels(png: Uint8Array): number | null {
  const START = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  if (png.length < 24 || START.some((b, i) => png[i] !== b) || String.fromCharCode(...png.subarray(12, 16)) !== 'IHDR') return null;
  const v = new DataView(png.buffer, png.byteOffset, png.byteLength);
  return v.getUint32(16) * v.getUint32(20);
}
/** The count behind imageBudget. */
class PixelCount {
  used = 0;
  private readonly seen = new Set<Uint8Array>();

  constructor(private readonly what: string) {}

  png(png: Uint8Array): void {
    const n = this.seen.has(png) ? null : pngPixels(png);
    const now = this.used + (n ?? 0);
    if (now > MAX_IMAGE_PIXELS) {
      throw new SohError(
        `${this.what}: the images come to ${thousands(now)} pixels once decoded, and one call may decode and draw at most ` +
          `${thousands(MAX_IMAGE_PIXELS)} pixels. Nothing was decoded. Pass fewer or smaller images, or split the work over several calls`,
      );
    }
    if (n !== null) this.seen.add(png);
    this.used = now;
  }

  draw(name: string, pixels: number): void {
    if (!Number.isFinite(pixels) || pixels < 0) throw new SohError(`${this.what}: ${name} has no usable pixel count (${pixels}), so it can't be counted. Nothing was drawn`);
    if (this.used + pixels > MAX_IMAGE_PIXELS) {
      throw new SohError(
        `${this.what}: ${name} would draw ${thousands(pixels)} pixels, and with the ${thousands(this.used)} already counted in this call ` +
          `that is over the ${thousands(MAX_IMAGE_PIXELS)} pixels one call may decode and draw. Nothing was drawn. ` +
          'Ask for fewer or smaller textures, or split them over several calls',
      );
    }
    this.used += pixels;
  }

  drawn(name: string, estimate: number, actual: number): void {
    if (!Number.isFinite(estimate) || !Number.isFinite(actual) || actual < 0) throw new SohError(`${this.what}: ${name} has no usable pixel count (${actual}), so it can't be counted. Nothing more was drawn`);
    this.used += actual - estimate;
    if (this.used > MAX_IMAGE_PIXELS) {
      throw new SohError(
        `${this.what}: ${name} came to ${thousands(actual)} pixels, more than the ${thousands(estimate)} its options suggested, ` +
          `which takes this call to ${thousands(this.used)} pixels, over the ${thousands(MAX_IMAGE_PIXELS)} one call may decode and draw. ` +
          'Nothing more was drawn. Ask for fewer or smaller textures, or split them over several calls',
      );
    }
  }
}

/**
 * imageBudget(what): a count for a host call that reads PNGs and generates textures before handing them to the core
 * (a tool's plan_textures or paint_atlas_sheet), against MAX_IMAGE_PIXELS, the same budget the core's own image calls keep.
 * Count everything first (png, reserve), then draw: a call that asks for too much is refused, naming `what`, before
 * anything is drawn. A texture drawn larger than its options suggested is refused once drawn, so at most one gets past.
 */
export function imageBudget(what: string): ImageCallBudget {
  if (typeof what !== 'string' || what === '') throw new SohError('imageBudget: what must be the name of the call, for its refusals');
  const count = new PixelCount(what);
  return Object.freeze({
    png(png: Uint8Array): void {
      if (!(png instanceof Uint8Array)) throw new SohError(`${what}: png must be a PNG image's bytes (a Uint8Array)`);
      count.png(png);
    },
    reserve<K extends TextureKind>(kind: K, opts: TextureOptions[K] | null | undefined, name: string) {
      // generateTexture's own checks first, so a bad option is refused as it would be when drawing.
      op('read.textureOptions', { kind, opts: opts ?? {} });
      const estimate = texturePixels(kind, opts);
      count.draw(name, estimate);
      let drawn = false;
      return () => {
        if (drawn) throw new SohError(`${what}: ${name} was drawn already; reserve it again to draw it again`);
        drawn = true;
        const g = generateTexture(kind, opts);
        count.drawn(name, estimate, g.size[0] * g.size[1]);
        return g;
      };
    },
    get pixels(): number {
      return count.used;
    },
  });
}

/**
 * renderScreen(layout, style, { width, height, title?, labels?, values?, palette?, colours?, font?, seed?,
 * silhouette?, margin?, corners?, missing?, panelFt?, distanceFt?, strict? }): a display screen as PNG bytes: `layout` (one of SCREEN_LAYOUTS) drawn in
 * `style` ('lcars' or 'plain'), `width` × `height` pixels. Without a title, labels or values the style's filler text
 * stands in, drawn from `seed`. The 'schematic' layout needs `silhouette`: PNG bytes of the ship on a plain, smoothly
 * shaded or clear background. render(design, { view: 'top', textures: 'flat', labels: false }) is one, with `background`
 * 'light' or 'dark'; a textured render works too, but on 'dark' its engine glow is taken for ship. `margin` is the pixels of background kept
 * round the art (by default about a 50th of the shorter side). `outline` is the screen's own shape, rounded where the
 * art is (its corners' radii in pixels, and a polygon in UVs) and `flat` a point of plain background: pass the result
 * to screenPlate or addScreenPlate for a plate cut to match. `corners: 'transparent'` clears what is outside the
 * outline, for a slot that takes alpha. `panelFt` is the shorter side of the panel it goes on (0.75) and `distanceFt`
 * how far it is read from (3.5, or 5 for a door panel): capitals are at least 8 pixels high there on a 1080-line display
 * at the game's default view, so a small panel, or one read from far, shows fewer, larger things. Text with a character
 * the font lacks is refused, naming it, shown or not; `missing` is text to put in its place ('' leaves it out). `notes`
 * says how many of the labels and values given aren't shown, which are shortened or too small to read from there, what
 * the layout itself had no room for, and, for a screen of more than 256 colours (a palette PNG's limit, to which it is
 * quantised), the error; `strict` refuses the screen instead where text given isn't shown, is shortened or is too small.
 * A screen is at most 2048 pixels either way, the game's limit for a palette image. Deterministic for its options.
 */
export function renderScreen(layout: ScreenLayoutName, style: string, opts: ScreenOptions): {
    png: Uint8Array;
    size: [number, number];
    outline: ScreenOutline;
    flat: [number, number] | null;
    margin: number;
    notes: string[];
} {
  return ask('renderScreen', [layout, style, opts]);
}

/**
 * screenPlate(screen, { at, facing, widthFt, slot, up?, heightFt?, thicknessFt?, glow? }): the faces of a thin closed
 * plate cut to the outline of `screen` (renderScreen's result, or any { size, outline, flat }): rounded where the art
 * is, a rectangle where it isn't. The image lies flat across its front, which is lit; its rim and back are on the
 * image's flat dark point, so no edge colour runs round them. addScreenPlate adds one as a part.
 */
export function screenPlate(screen: PlateScreen, opts: ScreenPlateOptions): Face[] {
  return ask('screenPlate', [screen, opts]);
}

/**
 * bakeAtlas(design, faces, { imagePx?, material, marks?, paddingPx?, marginPx?, translucent? }): paints the atlas sheet
 * for faces atlasUV has laid out, with nothing done by hand; faces that aren't one atlas (two slots, UVs outside 0-1,
 * overlapping islands) are refused. Each texel inside an island is traced to the hull point and normal it covers and
 * filled from `material(worldPos, normal, pxPerFt)`: a colour [r, g, b, a?]; { pattern: 'hullPlating', ... }, drawn
 * procedurally at the sheet's own px per ft, so it stays crisp; or { image, tileFt, tint? }, a tiling image
 * (generateTexture's, say) projected along the face's dominant axis at world scale and averaged over each texel.
 * Panels line up across islands. `marks` (registry, stripes) are placed on the ship in world space, antialiased, and
 * land on every island they cross. Islands grow by `paddingPx` (default 2, at most half `marginPx`, default 8) so
 * mipmaps don't pull the background into their edges; the rest of the sheet takes the nearest island's colour. The
 * sheet is opaque unless `translucent` is set. `imagePx` defaults to 512 (2048 at most, the game's limit for a palette image): decoded, 512² RGBA is 1 MB,
 * 2048² is 16 MB, an indexed sheet a quarter of that. Returns the sheet as PNG bytes (a palette PNG when it has 256
 * colours or fewer, 1-bit for two), for setPaletteSlot, and `notes` on detail that will come out under about 2 px.
 */
export function bakeAtlas(d: Design, faces: readonly UvSelection[], opts: {
    readonly imagePx?: number;
    readonly material: (worldPos: Vec3, normal: Vec3, pxPerFt: number) => readonly number[] | AtlasMaterial | AtlasPattern;
    readonly marks?: readonly AtlasMark[];
    readonly paddingPx?: number;
    readonly marginPx?: number;
    readonly translucent?: boolean;
}): {
    png: Uint8Array;
    size: [number, number];
    notes: string[];
} {
  const o = opts as unknown as Readonly<Record<string, unknown>> | null;
  if (o === null || typeof o !== 'object' || Array.isArray(o)) return ask('bakeAtlas', [d, faces, o]);
  // Anything but a function is refused by the module, in its turn: null is no material.
  if (typeof o.material !== 'function') return ask('bakeAtlas', [d, faces, { ...o, material: null }]);
  // The module can't call the function, so it names the texels, seven numbers each, and is given each one's value.
  const { texels: t }: { readonly texels: Float64Array } = ask('bakeAtlas', [d, faces, { ...o, material: { ask: true } }]);
  const answers: unknown[] = [];
  const at = new Uint32Array(t.length / 7).fill(0xffff_ffff);
  const places = new Map<string, number>();
  const images = new Map<unknown, number>();
  let threw: SohError | null = null;
  for (let i = 0, k = 0; i < at.length && !threw; i++, k += 7) {
    let m: unknown;
    try {
      m = opts.material([t[k]!, t[k + 1]!, t[k + 2]!], [t[k + 3]!, t[k + 4]!, t[k + 5]!], t[k + 6]!);
    } catch (e) {
      threw = new SohError(`bakeAtlas: the material callback threw: ${e instanceof Error ? e.message : String(e)}`);
      break;
    }
    const [key, value] = materialValue(m, images);
    let place = places.get(key);
    if (place === undefined) places.set(key, (place = answers.push(value) - 1));
    at[i] = place;
  }
  try {
    const baked = ask('bakeAtlas', [d, faces, { ...o, material: { answers, at } }]);
    if (!threw) return baked;
  } catch (e) {
    // Of a throw, a value before it that is no material is told first; the texel with no value is the throw's own.
    if (!threw || (e instanceof SohError && !e.message.includes("the arguments don't fit"))) throw e;
  }
  throw threw!;
}

/** What a bake's material gave for a texel, as the module takes it, and a text that is the same for the same: each value crosses once. */
function materialValue(m: unknown, images: Map<unknown, number>): readonly [string, unknown] {
  if (Array.isArray(m)) return [m.length === 3 || m.length === 4 ? `${m[0]},${m[1]},${m[2]},${m[3]}` : `of ${m.length}`, m.map((x) => (typeof x === 'number' ? x : null))];
  if (m === null || typeof m !== 'object') return ['none', null];
  if ('pattern' in m) {
    const { pattern, panelFt, seed, tone } = m as AtlasPattern;
    return [JSON.stringify([pattern, panelFt, seed, tone]), { pattern, panelFt, seed, tone }];
  }
  const { image, tileFt, tint } = m as AtlasMaterial;
  if (!images.has(image)) images.set(image, images.size);
  return [JSON.stringify({ image: images.get(image), tileFt, tint }), { image, tileFt, tint: tint || undefined }];
}

/**
 * decal(design, face, region, { at, sizeFt, rotateDeg?, offsetFt?, opacity? }): an edit adding a Decal part (type 65,
 * the game's own decal: drawn after solid faces, blended) holding one quad over `face`: centred at `at` on the face's
 * plane, `sizeFt` [width, height] feet, its top toward world up turned `rotateDeg` counter-clockwise, `offsetFt` out
 * from the face (default 0.03, the community samples' median; 0.005 to 0.15), its UVs exactly `region.uv`
 * [u0, v0, u1, v1] of palette slot `region.sheetSlot` (a decalSheet's regions). The faces' opacity is 0.99 so the
 * game blends them: at exactly 1 a mark's antialiased edges would draw solid. The edit's change names the new part.
 */
export function decal(d: Design, target: FaceRef, region: {
    readonly sheetSlot: number;
    readonly uv: readonly [number, number, number, number];
}, opts: {
    readonly at: Vec3;
    readonly sizeFt: readonly [number, number];
    readonly rotateDeg?: number;
    readonly offsetFt?: number;
    readonly opacity?: number;
}): Edit {
  return ask('decal', [d, target, region, opts]);
}

/**
 * markingLayer(design, marks, { slot, imagePx?, offsetFt?, marginPx?, opacity? }): the marking layer, for unique
 * markings over tiled plating. Builds overlay faces over just the areas the marks cover (the Hull and Mesh faces each
 * mark lands on, clipped to its rectangle plus 0.1 ft, `offsetFt` out, default 0.03), as one Decal part per marked
 * part; atlas-maps them onto one sheet of `imagePx` (default 512) in palette slot `slot`; and bakes the marks onto it
 * with a transparent background. Returns the edits (apply them, then setPaletteSlot(slot, { image: png })), the sheet
 * as PNG bytes (a palette PNG: 1 bit a pixel in the game for two colours, else 1 byte, quantised to 256 colours
 * when it has more, which a note gives with the error), its px per ft (far
 * above a whole-hull atlas's: only the marks share the sheet) and notes.
 * `mirror` ('x', 'y' or 'z') also places each mark reflected across that axis's zero plane, sampling the same texels
 * with u flipped so its lettering still reads: on a symmetric ship that halves the sheet. A mark's `paint` [r, g, b]
 * colours its faces at alpha 1 over a white stencil, so marks of one image share one sheet region whatever their
 * colours. With mirror or paint, `regions` gives the sheet's region count. `depth` 1 snaps coverage at 50% for a true
 * 1-bit stencil (1 bit a pixel in the game); 'auto' (the default) keeps antialiased edges.
 */
export function markingLayer(d: Design, marks: readonly (AtlasMark & {
    readonly paint?: RGBA;
})[], opts: {
    readonly slot: number;
    readonly imagePx?: number;
    readonly offsetFt?: number;
    readonly marginPx?: number;
    readonly opacity?: number;
    readonly mirror?: 'x' | 'y' | 'z';
    readonly depth?: 'auto' | 1 | 8 | 32;
}): {
    edits: Edit[];
    png: Uint8Array;
    pxPerFt: number;
    notes: string[];
    regions?: number;
} {
  return ask('markingLayer', [d, marks, opts]);
}

/**
 * planPalette(design, requests, { keepExisting?, replaceSlots?, pins?, maxSheetPx?, colourErrorLimit?, budget? }): packs a whole design's
 * textures into the 15 palette slots. Each tiling texture takes a slot of its own (repeat-wrap needs the whole image);
 * non-tiling ones (screens, signs, decals, glow images, atlas pieces) are packed into shared sheets by colour depth (a
 * 1-bit sheet, an indexed sheet, and an RGBA sheet only when one needs it), each piece in a gutter of its own edge
 * texels, so its mip levels to the third (an eighth of full size) show no neighbour, and their faces' UVs moved onto their
 * place in the sheet. With keepExisting (the default), the slots faces outside the requests use (door, gear, lift and
 * turret states included) and the pinned ones (`pins`, slots 0 and 1 by default) are left untouched; a slot no face uses
 * is free whatever it holds. Free slots are taken those `replaceSlots` names first, then those holding nothing, a library
 * texture, slot 1's plating, and last an image. When a state part doesn't decode only named slots are taken, and with none
 * named the plan is refused. With keepExisting: false a named slot outside faces use may be taken too, last and with a
 * note. Faces a whole-part selection skips stay on their slots, with a note of how many and why. `maxSheetPx`
 * caps a sheet's side (default 2048, at most 2048: the game scales a larger palette image down to fit 2048 when it opens
 * or finalizes the design, AuDesignTex::RepairPalette, OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:61-79, so a
 * larger maxSheetPx is refused). An image of up to 2048 px tiles: true takes a slot to itself with no gutters. An option,
 * limit or request name it doesn't have is refused. `colourErrorLimit` { worst?, mean? } (0-255) refuses a quantising asked for (shareColours, depth)
 * whose error is over it; `visible: true` leaves apart, with a note, the shareColours pieces whose shared colors would
 * show a change; every quantising is noted with its error, and none is done unasked. One call decodes and draws at most
 * PLANNER_CALL_PIXELS (a full palette's sources at 2048 px and as many sheet pixels). `budget` caps the whole
 * design's share of the 120,000,000-byte memory limit (palette, parts, geometry and thumbnail) and of the 14,000,000-byte
 * compressed limit, as checkDesign counts them (default 1 each: the limits themselves; Finalize, which drops the fraction
 * of a percent, blocks from 1% past them). A library texture never goes on slot 1, which shows the hull material's plating
 * whatever its library id. Returns the edits (apply them with applyEdits), each slot, the slots used, memoryShare (the
 * palette's images, as slotReport sums them), designMemoryShare and compressedShare (the whole design's, after the plan;
 * the first is null when it couldn't be estimated, with a note) and notes. A plan that doesn't fit is refused with
 * concrete suggestions (drop to 1-bit, halve a sheet, merge two tiling textures, and, last and optional, a library
 * texture); nothing is downgraded unasked. Deterministic. With the design's `companion`, a plan short of slots is made on
 * the ship as the silent steps of every other edit leave it (images no face shows let go, equal ones merged, the palette
 * packed): the first of its edits is then clearSlots(['tidy']), which takes those steps.
 */
export function planPalette(d: Design, requests: readonly TextureRequest[], opts?: {
    readonly keepExisting?: boolean;
    readonly replaceSlots?: readonly number[];
    readonly pins?: readonly number[];
    readonly maxSheetPx?: number;
    readonly colourErrorLimit?: {
        readonly worst?: number;
        readonly mean?: number;
        readonly visible?: true;
    };
    readonly budget?: {
        readonly memoryShare?: number;
        readonly compressedShare?: number;
    };
} | null, companion?: Companion): {
    edits: Edit[];
    slots: PlannedSlot[];
    usedSlots: number;
    memoryShare: number;
    designMemoryShare: number | null;
    compressedShare: number;
    notes: string[];
} {
  return ask('planPalette', [d, requests, opts, companion]);
}

/**
 * gameTexturesOf(design, companion) or gameTexturesOf(bytes): which images of a design, or of a .SoH file by the companion
 * inside it, hold pictures made from textures of the game's library, as text for pasteParts and placeKit, whose clip and
 * library have no companion; null when none do. A ship with such pictures carries the notice of their license.
 */
export function gameTexturesOf(d: Design | Uint8Array, companion?: Companion): string | null {
  return ask('gameTexturesOf', [d, companion]);
}

/**
 * roomOffers(design, companion, edits): what can make room on the palette for `edits`, which are refused for want of slots
 * (SohError.noRoom) though all was done that changes nothing on the ship; null when they go through, or are refused for
 * another reason. Each offer has its price, and `enough` names the cheapest that are enough, found by trying the edits with
 * them, so on a ship with many large pictures this takes a while. The user chooses; then
 * [clearSlots(names), ...edits] in one step does it.
 */
export function roomOffers(d: Design, companion: Companion, edits: readonly Edit[]): RoomOffers | null {
  return ask('roomOffers', [d, companion, edits]);
}

/** isSolid(design, p, state?): whether point `p` is solid to crew in the state: inside a barrier, or inside a solid part and in no void. */
export function isSolid(d: Design, p: Vec3, s?: DesignState | null): boolean {
  return ask('isSolid', [d, p, s]);
}

/** isInsideHull(design, p, state?): whether point `p` is inside the hull (room voids don't cut the hull; hull and environment voids do). */
export function isInsideHull(d: Design, p: Vec3, s?: DesignState | null): boolean {
  return ask('isInsideHull', [d, p, s]);
}

/** isInsideVoid(design, voidId, p, state?): whether point `p` is inside void part `voidId`; false when it is no void. */
export function isInsideVoid(d: Design, voidId: number, p: Vec3, s?: DesignState | null): boolean {
  return ask('isInsideVoid', [d, voidId, p, s]);
}

/** voidContaining(design, p, state?, kinds?): the id of the first void (of `kinds`, by default any) holding point `p`, or null. */
export function voidContaining(d: Design, p: Vec3, s?: DesignState | null, kinds?: readonly VoidKind[] | null): number | null {
  return ask('voidContaining', [d, p, s, kinds]);
}

/**
 * voidWalls(design, voidId): the visible walls round room void `voidId`, as faces with the ids of the parts they are
 * in: its Room part's faces, or, for a void with no Room part, the Mesh parts that wall it in (community designs build
 * walls from Mesh parts), with the Window, Room and Hull faces round it. Empty lists when it has no walls. Throws
 * SohError when `voidId` is no live room void with faces. The faces are the parts' own and must not be mutated (see the
 * file header).
 */
export function voidWalls(d: Design, voidId: number): {
    readonly faces: readonly Face[];
    readonly parts: readonly number[];
} {
  return ask('voidWalls', [d, voidId]);
}

/** pathBlocked(design, a, b, state?): whether a straight move from `a` to `b` is blocked, as the game steps it. */
export function pathBlocked(d: Design, a: Vec3, b: Vec3, s?: DesignState | null): boolean {
  return ask('pathBlocked', [d, a, b, s]);
}

/** pathBlocker(design, a, b, state?): where a straight move from `a` to `b` is first blocked, and the part blocking it; null when it isn't. */
export function pathBlocker(d: Design, a: Vec3, b: Vec3, s?: DesignState | null): PathBlock | null {
  return ask('pathBlocker', [d, a, b, s]);
}

/**
 * windowSight(design, eye, opts?): what an eye at point `eye` sees out of. Lines go to points all over every see-through
 * face (a Window, or any part with opacity below 0.8), and on to outside the ship. For each such part: how many lines were
 * tried (opts.rays, 60 unless given), how many see out (`clear`: past nothing the game shows that eye, back faces not
 * drawn), how many are clear `bothWays` (so the eye can be seen from outside too: no face in the way at all), and which
 * parts stopped the rest. opts.parts: only these parts; opts.state: how doors and gear are.
 */
export function windowSight(d: Design, eye: Vec3, opts?: SightOptions | null): SightReport {
  return ask('windowSight', [d, eye, opts]);
}

/**
 * viewCone(design, eye, opts?): how much of outside an eye sees: whole degrees left, right, up and down of where it looks
 * (opts.aim, default forward) without a break, the `farthest` it sees out at all each way past any bars, and the `share` of
 * the half of the sky before it. No solid face may be on the line, whichever way it faces; glass doesn't count.
 */
export function viewCone(d: Design, eye: Vec3, opts?: ViewConeOptions | null): ViewCone {
  return ask('viewCone', [d, eye, opts]);
}

/** route(design, from, to, state?): how an NPC gets from `from` to `to` over the walk paths: whether it can, and the points it walks. */
export function route(d: Design, from: Vec3, to: Vec3, s?: DesignState | null): Route {
  return ask('route', [d, from, to, s]);
}

/** pathGraph(design, state?): the design's walk-path network: nodes (joined within 1e-5 ft) and the segments usable in the state. */
export function pathGraph(d: Design, s?: DesignState | null): PathGraph {
  return ask('pathGraph', [d, s]);
}

/** closestPathNode(design, from, state?): the pathGraph node an NPC at `from` walks to first (the nearest path end in sight), or null. */
export function closestPathNode(d: Design, from: Vec3, s?: DesignState | null): number | null {
  return ask('closestPathNode', [d, from, s]);
}

/** liftStops(design): every lift stop, and whether the game links it at Finalize (and why not). */
export function liftStops(d: Design): readonly LiftStop[] {
  return ask('liftStops', [d]);
}

/**
 * designProperties(design): what the game's Design Properties dialog shows: the name, the description as text, the
 * structure, the streamlining and the two orientations by name ('' for no name or description; a value the dialog
 * can't show comes back as its number, and an orientation the design's version doesn't store as null).
 */
export function designProperties(d: Design): DesignFields {
  return ask('designProperties', [d]);
}

/** hullVolume(design): the hull's volume in cubic metres as the game measures it at Finalize; null when it isn't measured. */
export function hullVolume(d: Design): number | null {
  return ask('hullVolume', [d]);
}

/**
 * hullVolumeParts(design): the three estimates the game's HullVolume takes the least of, in cubic metres
 * (AuScParts::HullVolume, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5252-5285): `silhouettes`, each hull's silhouette volume summed; `voxels`, the
 * 1 m grid corners inside some hull's silhouette; `box`, the box round the hulls; `volume`, the least of them (hullVolume).
 * `oldPlan` is a compact Old Plan's volume, which the game takes instead when the design has one (then `volume` is it);
 * null without one. `outOfBounds` lists the hulls reaching past the game's size limit, when the hulls' volume isn't
 * computed (the three are 0, and `volume` is null unless an Old Plan gives it). Frozen.
 */
export function hullVolumeParts(d: Design): HullVolumeParts {
  return ask('hullVolumeParts', [d]);
}

/**
 * gridCountAt(design, offsetFt): the grid corners the hulls would hold if the whole design were moved by `offsetFt`
 * feet, as hullVolumeParts(moved).voxels counts them, without moving it (each hull keeps its silhouette; its grid is
 * rounded again on the game's whole-meter corners). 0 when a moved hull would reach past the size limit.
 */
export function gridCountAt(d: Design, offsetFt: Vec3): number {
  return ask('gridCountAt', [d, offsetFt]);
}

/**
 * searchOffset(design): the off-grid offset, under a meter on each axis, that gives the hulls the most of the game's
 * whole-meter grid corners: one offset tested inside each interval between the events where the count can change,
 * at most 1,024 counts, the best five measured on the really moved design, and of those the one that gains most, at
 * least 1 m³, and adds no error or warning to checkDesign used. Runs only when the grid points set the hull volume. Changes nothing.
 */
export function searchOffset(d: Design): OffsetSearch {
  return ask('searchOffset', [d]);
}

/**
 * volumeSuggestions(design): what Finalize would do to raise the hull volume of `design`: its off-grid offset, and notes on why
 * there is none. Changes nothing.
 */
export function volumeSuggestions(d: Design): {
    readonly offset: OffsetSearch;
    readonly notes: readonly string[];
} {
  return ask('volumeSuggestions', [d]);
}

/**
 * finalNotes(design, companion, offset): the companion's text for the design's final copy, which finalizeCopy moved by `offset` feet.
 * The copy itself goes to the game with no notes in it, so a host keeps the text on the PC. Without the texture list, the prop
 * library and the pictures: the files they name are the design's.
 */
export function finalNotes(d: Design, c: Companion, offset: Vec3): string {
  return ask('finalNotes', [d, c, offset]);
}

/** finalizeRefusals(check): what refuses Finalize in a check: each blocking problem, and each blocking check that couldn't run. */
export function finalizeRefusals(check: CheckResult): readonly Problem[] {
  return ask('finalizeRefusals', [check]);
}

/**
 * finalizeCopy(design, companion, opts?): the finalize pass, on a copy: the paint sheets committed first (hasUncommitted,
 * commitAll; a sheet that can't be committed keeps its last picture, with a note naming it), then the off-grid offset,
 * the measured hull volume stored with the gain
 * put into the framework, and the whole check with the exact compressed size. A generator: it yields each step as it
 * starts, so a host can stop between them, and returns the result. Refused at the start, with the design's own check,
 * when anything blocks Finalize (finalizeRefusals), and at the call while landing gear is taken apart (gearOutRefusal). The
 * design and companion given are never changed. `opts` takes nothing: an old call with `accept` is refused.
 */
export function finalizeCopy(d: Design, c: Companion, opts: Record<string, never> = {}): Generator<FinalizeStep, FinalizeResult> {
  // Refused at the call, and not at its first step. Whether a sheet is due is asked here, as that looks at both.
  const out = ask('gearOutRefusal', [c]);
  if (out !== null) throw new SohError(out);
  let due: boolean;
  try {
    due = hasUncommitted(d, c);
  } catch (e) {
    throw e instanceof SohError ? new SohError(e.message.replace(/^hasUncommitted/, 'finalizeCopy'), e.suggest) : e;
  }
  if (opts === null || typeof opts !== 'object' || Array.isArray(opts)) throw new SohError('finalizeCopy: opts must be an object of names and values, e.g. { name: 1 }');
  for (const key of Object.keys(opts)) {
    if (key === 'accept') throw new SohError("can't finalize: there is no accept any more, as Finalize adds no boxes inside the hull: they don't work in the game. Call it without accept. Nothing was changed.");
    throw new SohError(`finalizeCopy: opts.${key} must be left out`);
  }
  function* steps(): Generator<FinalizeStep, FinalizeResult> {
    let design = d;
    const notes: string[] = [];
    if (due) {
      const sheets = committedSheets(d, c);
      design = sheets.design;
      notes.push(...sheets.notes, ...sheets.uncommitted.map((u) => `${u.name} keeps its last committed sheet in the final copy, as ${u.why}.`));
    }
    // The pass in as many calls as leave their work with the design: the first check, the search, and the rest in one.
    const of = 3;
    if (op('read.finalize', { design, until: 'start' })) {
      yield { kind: 'offset', done: 0, of };
      op('read.finalize', { design, until: 'search' });
      yield { kind: 'framework', done: 1, of };
      yield { kind: 'check', done: 2, of };
    }
    // The sheets are committed, so the companion has nothing left to say.
    const r: FinalizeResult = ask('finalizeCopy', [design, EMPTY_COMPANION, {}]);
    return { ...r, notes: [...notes, ...r.notes] };
  }
  return steps();
}

/**
 * compressedSizeCheck(design, opts?): the game's compressed-size check, AuBpV2::CheckSize
 * (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:466-471), as Finalize and checkDesign run it. `rule` is
 * 'client' by default, judged as a client whose zstd is the server's 1.5.7 (the figure is the game's own: zstd 1.5.7 as
 * WebAssembly, the frame plus the 14-byte header, an estimate at level 3 when the v2 payload's bound fits the limit, else
 * the size at level 19, or zlib 9 when zstd fails there, as the game falls back); 'new' is the server's rule and 'old'
 * the old figure alone. `exact: false` gives the quick level-3 figure past the bound, marked `exact` false, for the
 * edit path. `zlib` reuses an old figure
 * (qCompress(Pack()) with its 4-byte prefix) already made. The fields are the game's SizeCheck's (-1 where not
 * measured); `shown` of `shownLimit` at `percent` is the figure the game reports, `reportError` whether Finalize refuses.
 * It runs zstd, which needs a worker or Node: a page reads the figure from checkDesign's result (CheckResult.compressed)
 * instead. Throws SohError when the design can't be written.
 */
export function compressedSizeCheck(d: Design, opts?: {
    readonly rule?: SizeRule;
    readonly zlib?: number;
    readonly exact?: boolean;
} | null): CompressedSizeCheck {
  return ask('compressedSizeCheck', [d, opts]);
}

/**
 * exactCanMatter(compressed): whether the game's own compressed size (zstd at level 19) could change what a check made with
 * `{ exactCompressed: false }` says. It can't while the design's old figure takes the larger share of its limit with room to
 * spare; then a host needn't make it. False for a figure that is exact already, and for none.
 */
export function exactCanMatter(compressed: CompressedSizeCheck | null | undefined): boolean {
  return compressed?.exact === false && ask('exactCanMatter', [compressed]);
}

/**
 * memoryBreakdown(design, opts?): the design's memory as the game's Finalize counts it (AuScDesign::MemoryUsage,
 * OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.cpp:3115-3138), split into the design's fields, the decoded images, the parts and the spacecraft's
 * fields, with the 120,000,000-byte limit, the share of it used, and the parts' bytes by part type. `opts.compressed`
 * is the compressed-size check to report beside it (checkDesign's CheckResult.compressed, or compressedSizeCheck's):
 * memoryBreakdown reads it and never makes it, so it runs on a page. Throws SohError when the header or a part body
 * doesn't decode.
 */
export function memoryBreakdown(d: Design, opts?: {
    readonly compressed?: CompressedSizeCheck | null;
} | null): MemoryReport {
  return ask('memoryBreakdown', [d, opts]);
}

/**
 * shapeNotes(design): the shape notes alone, as checkDesign(design, { shapeNotes: true }) adds them: faces lit from
 * behind, collapsed and sliver faces, T-junctions, void shells the inside test misreads, ragged seams, thin wedges,
 * flat bands, shading lines, and the triangle budget. All are designer notes that don't block Finalize.
 */
export function shapeNotes(d: Design): Problem[] {
  return ask('shapeNotes', [d]);
}

/**
 * referenceFrame(view): the right (u) and up (v) of a picture put on the axis view `view`, facing the camera the
 * renderer uses for that view, so the side a fit scores and the side the view draws agree. left: u [0, -1, 0]; right:
 * [0, 1, 0]; front: [-1, 0, 0]; back: [1, 0, 0] (v [0, 0, 1] for these four); top: u [1, 0, 0]; bottom:
 * [-1, 0, 0] (v [0, 1, 0] for these two).
 */
export function referenceFrame(view: ReferenceView): {
    readonly u: Vec3;
    readonly v: Vec3;
} {
  return ask('referenceFrame', [view]);
}

/**
 * newReferencePlane(design, companion, file, view, aspect): a new reference picture as the References panel makes one:
 * the next id, `file` (relative to the design's folder), the frame of `view`, width the design's size along its right
 * (10 m when it has none), height that times `aspect` (the picture's height over its width), centred on the design's
 * box centre on the view's plane through the origin, half seen through, not locked, shown. Add it with setReference.
 */
export function newReferencePlane(d: Design, c: Companion, file: string, view: ReferenceView, aspect: number): ReferencePlane {
  return ask('newReferencePlane', [d, c, file, view, aspect]);
}

/**
 * scaleReference(plane, a, b, realFt): the plane scaled so the points `a` and `b` ([right, up] feet from its origin, as
 * picked on the picture) are `realFt` apart, about `a`: the picture's point at `a` stays where it is, and width and
 * height scale together. Refused for a locked plane, for `a` and `b` under 1 mm apart, and for a `realFt` that isn't
 * above 0.
 */
export function scaleReference(p: ReferencePlane, a: readonly [number, number], b: readonly [number, number], realFt: number): ReferencePlane {
  return ask('scaleReference', [p, a, b, realFt]);
}

/**
 * transformReference(plane, m): the plane moved by the affine matrix `m` (build it about a pivot): its origin moved, u
 * and v turned and made unit and square again, width and height scaled by the matrix's stretch along u so the picture
 * keeps its aspect. Its view stays while u and v still match that view's frame (a move), else it becomes null.
 * Refused for a locked plane, a matrix that isn't affine and finite, and one that scales it to nothing or turns it
 * inside out.
 */
export function transformReference(p: ReferencePlane, m: Mat4): ReferencePlane {
  return ask('transformReference', [p, m]);
}

/**
 * renameReferenceFilesIn(companion, renamed): the companion with each reference picture whose file `renamed` names (old
 * path to new, both relative to the design's folder) under its new name, and each texture of the list whose source file
 * or original it names, or the same companion when it names none.
 * For a host that keeps its own copy of a document's history after Save As renames pictures: the same companion and
 * the same `renamed` object give the same answer object each time, so the copies stay the document's own states.
 */
export function renameReferenceFilesIn(c: Companion, renamed: Readonly<Record<string, string>>): Companion {
  return ask('renameReferenceFilesIn', [c, renamed]);
}

/**
 * cursorOf(companion): the 3D cursor the companion keeps, in feet; [0, 0, 0] when it keeps none. A DesignDocument keeps
 * its cursor beside its companion (doc.cursor, set with doc.setCursor), outside the undo history, so its own companion
 * holds none: what a save writes is withCursor(doc.companion, doc.cursor).
 */
export function cursorOf(c: Companion): Vec3 {
  return ask('cursorOf', [c]);
}

/**
 * withCursor(companion, at): the companion with the 3D cursor at `at` (feet), for writing a document's companion with
 * its cursor. The same companion when the cursor is there already, and the same object again for the same companion
 * and the same three numbers. At the origin the companion keeps no cursor, so the file is written as before. A cursor
 * set drops a bad cursor value read from the file, which is otherwise written back as it was.
 */
export function withCursor(c: Companion, at: Vec3): Companion {
  // One object for the same question, so that a caller can tell by `===` whether anything changed.
  const key = JSON.stringify(at);
  let kept = withCursors.get(c);
  if (!kept) withCursors.set(c, (kept = new Map()));
  let out = kept.get(key);
  if (!out || (out !== c && !isLive(out))) kept.set(key, (out = ask('withCursor', [c, at]) as Companion));
  return out;
}
const withCursors = new WeakMap<Companion, Map<string, Companion>>();

/**
 * fitToReference(design, refs, { lengthFt?, beamFt?, heightFt?, parts? }): how well the design's outline matches
 * reference drawings of the ship, a view at a time, as `soh fit` scores it. Each drawing is read as the shapes that
 * stand out from the colour at its corners, holes filled, and scaled to the stated size (front and back to the width,
 * the rest to the length), or by its own `ftPerPx` when it has one; the design's Hull parts (and Mesh, with 'hull+mesh') are drawn from the same side. The
 * silhouette score is the intersection over the union of the two outlines laid together on their bounding-box centres:
 * 1 is a perfect match. A side view is tried as drawn and mirrored, and the better kept. Each view comes with the
 * shares in one outline only, the sizes, the stated size it wasn't scaled by against what it measures, warnings (a small
 * separate piece that may be a label; a drawing that may be an outline), an overlay PNG (grey both, red the reference
 * only, blue the design only) and a description of it in words; `description` sums them up. Changes nothing. Refuses
 * an empty list, a view given twice or not one of REFERENCE_VIEWS, no lengthFt when some drawing has no ftPerPx, a
 * front or back view with neither its own ftPerPx nor beamFt, an ftPerPx not above 0, a size out of range, an option it
 * doesn't take, and a drawing that can't be read or holds no shape, naming the view.
 */
export function fitToReference(d: Design, refs: readonly ReferenceImage[], opts: ReferenceFitOptions): ReferenceFit {
  return ask('fitToReference', [d, refs, opts]);
}

/**
 * heightAboveFloor(design, p, state?, gravityUp?): how far point `p` is above the floor under it, in feet, falling
 * against `gravityUp` ([0, 0, 1] by default) through the voids that hold it. 0 when no void holds `p`.
 */
export function heightAboveFloor(d: Design, p: Vec3, s?: DesignState | null, gravityUp?: Vec3 | null): number {
  return ask('heightAboveFloor', [d, p, s, gravityUp]);
}

/**
 * heightOfCeiling(design, p, state?, gravityUp?): how far the ceiling over point `p` is above it, in feet, climbing
 * along `gravityUp` ([0, 0, 1] by default). 0 when no void holds `p` (hull and environment voids have no ceiling).
 */
export function heightOfCeiling(d: Design, p: Vec3, s?: DesignState | null, gravityUp?: Vec3 | null): number {
  return ask('heightOfCeiling', [d, p, s, gravityUp]);
}

/**
 * measureDesign(design, { part?, from?, to?, corner?, at? }): the measure tool's facts as data, so Claude's measure and
 * the app's measuring give the same numbers. `part`: its id, type name and the box round its faces (null with none).
 * `from` and `to`: the distance and its x, y and z. With `corner` too: the angle at the corner between the lines to
 * `from` and to `to`, 0 to 180 degrees. `at`: the void holding the point, its height above the floor and the ceiling's
 * above it (each null when no void holds it). With none of them: the design's hull and model bounds (designExtents).
 * Refused (each starting `measureDesign: `): from without to or to without from; corner without both; a corner within
 * FUZZ of from or to; an unknown part; a point that isn't three finite numbers.
 */
export function measureDesign(d: Design, q: {
    readonly part?: number;
    readonly from?: Vec3;
    readonly to?: Vec3;
    readonly corner?: Vec3;
    readonly at?: Vec3;
}): MeasureFacts {
  return ask('measureDesign', [d, q]);
}

/**
 * designExtents(design): the hull bounds (its Hull parts) and the whole model's, by the check report's own rule, each
 * null when nothing counts; no check runs. The report's hullExtents and modelExtents are these.
 */
export function designExtents(d: Design): {
    readonly hull: Box | null;
    readonly model: Box | null;
} {
  return ask('designExtents', [d]);
}

/**
 * designTriangleCount(design): the design's triangles as the game counts them, the check report's triangleCount by the
 * same function (every state of a door, gear or lift part; a bent quad as four); no check runs.
 */
export function designTriangleCount(d: Design): number {
  return ask('designTriangleCount', [d]);
}

/** isInsideFaces(faces, p): whether point `p` is inside or on the closed surface `faces`, as the game tests a void. */
export function isInsideFaces(faces: readonly Face[], p: Vec3): boolean {
  return ask('isInsideFaces', [faces, p]);
}

/** openEdges(faces): the edges of `faces` that only one face uses (a closed shell has none), each as its two ends. */
export function openEdges(faces: readonly Face[]): readonly {
    readonly a: Vec3;
    readonly b: Vec3;
}[] {
  return ask('openEdges', [faces]);
}

/** nonPlanarFaces(faces): the indices of the faces that aren't flat. */
export function nonPlanarFaces(faces: readonly Face[]): readonly number[] {
  return ask('nonPlanarFaces', [faces]);
}

/**
 * pathNetwork(design, state?): the walk-path network as the checks see it, in pieces (connected sets of segments), with
 * each piece's hull exits and the main piece: on a ship with no landing gear and a transporter, the piece most
 * transporters walk to first; otherwise the largest piece with a hull exit, or else the largest. Plain data, a new copy.
 */
export function pathNetwork(d: Design, s?: DesignState | null): PathNetwork {
  return ask('pathNetwork', [d, s]);
}

/**
 * isInsideShip(design, p, state?): whether point `p` is inside some solid part's silhouette in the state, the test route
 * picks its case by (AuScParts::Route, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7411-7412, and IsInsideObstructionModel,
 * OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5157-5168). From inside, an NPC walks to the path network; from outside, around the hull.
 */
export function isInsideShip(d: Design, p: Vec3, s?: DesignState | null): boolean {
  return ask('isInsideShip', [d, p, s]);
}

/**
 * explainRoute(design, from, to, state?): route(design, from, to, state)'s own `ok` and `points`, with a leg per point
 * (how it was walked, and the walk path, ladder path or lift it went along) and, when the route fails, why: no path end
 * in a clear straight line from the start or the target (with the nearest nodes tried and what blocks each), no walk
 * path outside the hull, or the two ends on separate pieces of the network (with the nearest gap, the paths switched
 * off in the state that would join them, and the lift stops the game drops). The failure's `text` says it in words,
 * distances in metres. AuScParts::Route, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7398-7563. Plain data, a
 * new copy.
 */
export function explainRoute(d: Design, from: Vec3, to: Vec3, s?: DesignState | null): RouteExplanation {
  return ask('explainRoute', [d, from, to, s]);
}

/**
 * partStateIn(design, id, state?): the state door or landing gear `id` is in for the design state (DOOR_STATES,
 * GEAR_STATES, or a stored state such as a locked door's); null for any other part, or no part.
 */
export function partStateIn(d: Design, id: number, s?: DesignState | null): number | null {
  return ask('partStateIn', [d, id, s]);
}

function headerBits(p: Part, fn: string): number {
  const bits: unknown = p?.header?.bits;
  if (typeof bits !== 'number' || !Number.isInteger(bits)) throw new SohError(`${fn}: part must be a part, as getPart gives it`);
  return bits;
}

/** isHidden(part): whether the part's header has the game's hide flag (BIT_HIDE) set. */
export function isHidden(p: Part): boolean {
  return headerBits(p, 'isHidden') & BIT_HIDE ? true : false;
}

/** isLocked(part): whether the part's header has the game's lock flag (BIT_LOCK) set. */
export function isLocked(p: Part): boolean {
  return headerBits(p, 'isLocked') & BIT_LOCK ? true : false;
}

/** partFamily(type): the base part type `type`'s class derives from in the game ('station', 'statePart', 'path', ...); null for an unknown type. */
export function partFamily(type: number): PartFamily | null {
  return ask('partFamily', [type]);
}

/** Alias of partFamily. */
export const partFamilyOf = partFamily;

/** partKindOf(type): where a part of `type` keeps its geometry ('list', 'quad', 'state', or 'path'); null for an unknown type. */
export function partKindOf(type: number): PartKind | null {
  return ask('partKindOf', [type]);
}

/** canTransform(design, id): whether transformParts can move part `id`; every part can since turrets move too (Systems S1 Task 3), so false only for no such part. */
export function canTransform(d: Design, id: number): boolean {
  return ask('canTransform', [d, id]);
}

/**
 * crewSpots(design, id?): where each part's crew are and the way they face, as the game places them: a station's
 * operator, a console's user (a seat's height off its face), a turret's gunner, a berth's sleeper, a post's occupant,
 * and a medic station's or console's patient. Every part's, in part order, or part `id`'s only ([] for none). Each
 * spot's `facing` is a unit vector; `facesScreen` is true when no other facing is stored. Doors and lifts are as in
 * flight where a place's room gives its gravity up. Plain data, a new copy.
 */
export function crewSpots(d: Design, id?: number | null): readonly CrewSpot[] {
  return ask('crewSpots', [d, id]);
}

/**
 * readCompanion(text): the companion file's text as a companion: { companion, readable, warnings }. Never throws. A file
 * that isn't valid JSON, has no "drydock" version or one above 1, or has a field of the wrong shape gives the empty
 * companion, `readable: false` and one warning saying why; one bad entry in a readable file is left out with its own
 * warning and the rest is kept. Keys this version doesn't know are kept in `other`; an entry left out, and keys inside a
 * kept entry that this version doesn't know, are kept raw in the companion and written back unchanged (never applied or
 * checked for stale parts). JSON nested deeper than 64 levels is unreadable. The warnings don't name the file. A companion
 * with `readable: false` is the empty one, not the file's content: never write it over the file.
 */
export function readCompanion(text: string, o?: {
    readonly unsaved?: boolean;
} | null): {
    readonly companion: Companion;
    readonly readable: boolean;
    readonly warnings: readonly string[];
} {
  return ask('readCompanion', [text, o]);
}

/** companionText(value): plain JSON data as a companion file's text is laid out: two-space indent, each array of numbers on one line, a newline at the end. For the app's changes to a companion's text (a file renamed), so the file reads the same as writeCompanion writes it. Keys stay in the order given. */
export function companionText(value: unknown): string {
  return ask('companionText', [value]);
}

/** writeCompanion(companion, o?): the companion as the text of its file: keys sorted, two-space indent, a newline at the end, unknown keys and left-out entries written back. The same data gives the same text. The texture list's unsaved images go in only with `o.unsaved` (a save writes them as files); a recovery copy (`o.recovery`) also leaves out a texture list, placed props or a prop library kept as read because they couldn't be used, takes the pixels of the paint layers whose files `o.layers` names, and says what it left out in `o.warnings` and `o.leftOut`. With options, both `unsaved` and `recovery` are given. Never throws; JSON nested deeper than 64 levels is written as null. Never write a companion read with `readable: false` over the file: it is the empty one, and the file's content would be lost. */
export function writeCompanion(c: Companion, o?: {
    readonly unsaved: boolean;
    readonly recovery: boolean;
    readonly layers?: Iterable<string>;
    readonly warnings?: string[];
    readonly leftOut?: RecoveryLeftOut[];
} | null): string {
  if (!o) return ask('writeCompanion', [c, o]);
  const { warnings, leftOut, layers } = o;
  const r: { readonly text: string; readonly warnings: readonly string[]; readonly leftOut: readonly RecoveryLeftOut[] } =
    ask('writeCompanion', [c, { unsaved: o.unsaved === true, recovery: o.recovery === true, ...(layers ? { layers: [...layers] } : {}), tells: true }]);
  warnings?.push(...r.warnings);
  leftOut?.push(...r.leftOut);
  return r.text;
}

/**
 * staleEntries(design, companion): the entries of the companion that name a part the design doesn't hold (a
 * station-set override, a probe end, a part name), or a hidden face of edit mode that matches none of its part's
 * faces anymore (missing empty then), each with the missing ids and a sentence saying so. Nothing is removed:
 * stale entries stay in the companion and its file, and what applies overrides skips them. Plain data, a new copy.
 */
export function staleEntries(d: Design, c: Companion): readonly StaleEntry[] {
  return ask('staleEntries', [d, c]);
}

/**
 * stationSets(design, companion?): each station's, console's, and turret's explicit set, by anchor id.
 * Proximity auto-pairing is disabled; only the companion's explicit `add` overrides join a set (an add takes a part
 * out of any other set, with the lower station id keeping a part two entries add). Entries that name a part the design
 * doesn't hold, or can't be applied, are listed in `stale` and skipped (they stay in the companion); legacy `remove`
 * entries referencing existing parts emit no stale warning. Moving a set is transformParts(set.members, m). Plain data,
 * a new copy.
 */
export function stationSets(d: Design, companion?: Companion | null): {
    readonly sets: readonly StationSet[];
    readonly stale: readonly StaleEntry[];
} {
  return ask('stationSets', [d, companion]);
}

/** stationSetOf(design, partId, companion?): the station set part `partId` is a member of (stationSets); null when it is in none. */
export function stationSetOf(d: Design, partId: number, companion?: Companion | null): StationSet | null {
  return ask('stationSetOf', [d, partId, companion]);
}

/**
 * turretSetSides(design, id, companion?): which side of turret `id`'s set (stationSets) each member is on, by id: the
 * gunner screen's (nearer its centre than the gunner's place) or the gunner's. moveTurretPiece brings the screen's side
 * with the screen and the gunner's side with the gunner's place. Null when `id` is no turret with a set.
 */
export function turretSetSides(d: Design, id: number, companion?: Companion | null): {
    readonly screen: readonly number[];
    readonly gunner: readonly number[];
} | null {
  return ask('turretSetSides', [d, id, companion]);
}

/**
 * CompanionEdit setStationSet(stationId, change): replaces the station-set override of station or console
 * `stationId` with the part ids to add and to take out (a list left out is empty); null removes the override.
 */
export function setStationSet(stationId: number, change: StationSetChange | null): CompanionEdit {
  return ask('setStationSet', [stationId, change]);
}

/** CompanionEdit saveProbe(probe): keeps a probe by its name, in the place of a saved probe of the same name or at the end. A probe's `extra` is ignored: only a file read keeps one. */
export function saveProbe(probe: SavedProbe): CompanionEdit {
  return ask('saveProbe', [probe]);
}

/** CompanionEdit deleteProbe(name): removes the saved probe named `name`. */
export function deleteProbe(name: string): CompanionEdit {
  return ask('deleteProbe', [name]);
}

/**
 * CompanionEdit dropStaleEntries(): removes every entry the readers report as stale for the design, and nothing else:
 * the `stale` entries of stationSets() (an override naming a part the design doesn't hold, or one that
 * can't be applied), and the probes staleEntries reports (a part end the design doesn't hold), and the hidden faces of edit
 * mode that match none of their part's faces anymore.
 */
export function dropStaleEntries(): CompanionEdit {
  return ask('dropStaleEntries', []);
}

/**
 * CompanionEdit setReference(plane): adds the reference picture `plane`, or puts it in the place of the one with its id.
 * Its `extra` is ignored: the one replaced keeps the keys the file had that this version doesn't know.
 */
export function setReference(plane: ReferencePlane): CompanionEdit {
  return ask('setReference', [plane]);
}

/**
 * CompanionEdit setReferences(planes): setReference for each plane in turn, as one undo step: a batch of pictures added
 * together (Add from link) is taken back together. Refused whole for an empty list, a malformed plane or two planes
 * with one id.
 */
export function setReferences(planes: readonly ReferencePlane[]): CompanionEdit {
  return ask('setReferences', [planes]);
}

/** CompanionEdit removeReference(id): takes the reference picture with id `id` out of the companion (the file is left alone). */
export function removeReference(id: string): CompanionEdit {
  return ask('removeReference', [id]);
}

/**
 * CompanionEdit setLiveSymmetry(part, sym): keeps Hull or Mesh part `part`, or the room whose walls it shows, symmetric
 * about `sym` while it is edited (see liveSymmetryEdits); null turns it off. Turning it off works for a part the design no longer holds. On a linked
 * copy (duplicateLinked) it does the same on every copy of its group, each plane moved to the copy's place; refused
 * when a copy's plane would be at a slant.
 */
export function setLiveSymmetry(part: number, sym: LiveSymmetry | null): CompanionEdit {
  return ask('setLiveSymmetry', [part, sym]);
}

/**
 * CompanionEdit unlinkPart(id): takes part `id`, or each of a list of parts, out of its group of linked copies
 * (duplicateLinked), as Blender's Make Single User: it keeps its shape and is edited on its own from then on. A group
 * left with one part goes. Refused when none of them is a linked copy.
 */
export function unlinkPart(id: number | readonly number[]): CompanionEdit {
  return ask('unlinkPart', [id]);
}

/**
 * CompanionEdit setSketch(sketch): adds the sketch, or puts it in the place of the one with its id. Refused when the
 * stored sketch is locked and stays locked while its strokes or its picture change (the same rule for the hand and for
 * Claude), and when it is drawn on a reference picture the companion doesn't hold. A picture moved or turned takes its
 * sketches along with no step of their own (their strokes are in its frame); one resized scales them with it.
 */
export function setSketch(sketch: Sketch): CompanionEdit {
  return ask('setSketch', [sketch]);
}

/** CompanionEdit setSketches(sketches): setSketch for each in turn, as one undo step: a drag that erases strokes of several sketches. */
export function setSketches(sketches: readonly Sketch[]): CompanionEdit {
  return ask('setSketches', [sketches]);
}

/** CompanionEdit removeSketch(id): takes the sketch with id `id` out, its strokes with it. */
export function removeSketch(id: string): CompanionEdit {
  return ask('removeSketch', [id]);
}

/**
 * CompanionEdit setPartName(id, name): gives part `id` a display name, kept in the companion (the game's group field is
 * not touched). Trimmed; 1 to 64 characters, no line break; null or a blank name takes the name away. Refused for a
 * part the design doesn't hold. One undo step: "Rename Part", or "Clear Part Name".
 */
export function setPartName(id: number, name: string | null): CompanionEdit {
  return ask('setPartName', [id, name]);
}

/**
 * CompanionEdit makeProp(name, ids): in a prop library, a new prop named `name` (trimmed) of parts `ids`, a door's
 * helpers brought along (the parts tied to it and the lining its record names), each member a stable id that is never
 * given again; its frame at the bottom center of the members' box. Refused, changing nothing, for a design that isn't
 * a prop library, an empty or taken name (case aside), no ids, a part the design lacks, a part type a prop can't hold
 * (PROP_REFUSED), a lone door helper, a lift door, and a part already in a prop. Its notes name the helpers brought in.
 * One undo step: "Make Prop".
 */
export function makeProp(name: string, ids: readonly number[]): CompanionEdit {
  return ask('makeProp', [name, ids]);
}

/**
 * CompanionEdit updateProp(key, name, ids, keep): redefines prop `key` as parts `ids` (a door's helpers brought along)
 * plus `keep`, its members the caller couldn't select (hidden, locked, outside local view); kept members keep their
 * stable ids, new ones take new ids, its key and frame stay, its name becomes `name`. Refused as makeProp is, and for
 * no such prop, a `keep` id that isn't its member, and a part of another prop. Its notes name the helpers brought in
 * and the parts joining and leaving. One undo step: "Update Prop".
 */
export function updateProp(key: string, name: string, ids: readonly number[], keep: readonly number[]): CompanionEdit {
  return ask('updateProp', [key, name, ids, keep]);
}

/** CompanionEdit dissolveProp(key): prop `key` goes and its parts stay; its key is never given again. One undo step: "Dissolve Prop". */
export function dissolveProp(key: string): CompanionEdit {
  return ask('dissolveProp', [key]);
}

/**
 * CompanionEdit makePropLocal(target): Make Local. The placed prop `target.placed`, or the whole placed prop part
 * `target.part` is in (a prop is local or linked as a whole), stops following its library: its entry goes and its parts
 * stay as they are, plain; a library ref no placed prop names anymore goes with it. A list of targets makes each local in
 * the one step. Its notes name the parts that went local. Refused for an unknown placed prop and a part in no placed
 * prop. One undo step: "Make Local".
 */
export function makePropLocal(target: PropTarget | readonly PropTarget[]): CompanionEdit {
  return ask('makePropLocal', [target]);
}

/**
 * CompanionEdit relocateLibrary(key, path, id): Relocate. Library ref `key` takes `path` (from the design's folder, as
 * libraryPathProblem allows) for the library read there, whose id is `id`; the cache and the placed props stay, and the
 * library is read again after it. Refused for an unknown ref, a path a ref can't hold, another library's id ("<path> is
 * a different prop library; its props aren't these") and a path leading to another ref's file. One undo step:
 * "Relocate Library".
 */
export function relocateLibrary(key: string, path: string, id: string): CompanionEdit {
  return ask('relocateLibrary', [key, path, id]);
}

/** libraryOf(companion): the prop library the companion holds ({ id, next, props }), or null for a design that isn't one. A new copy. */
export function libraryOf(c: Companion): PropLibrary | null {
  return ask('libraryOf', [c]);
}

/** propOfPart(companion, id): the prop holding part `id` in a prop library, as { key, prop, member } (member its stable id), or null. A new copy. */
export function propOfPart(c: Companion, id: number): {
    key: string;
    prop: PropDef;
    member: string;
} | null {
  return ask('propOfPart', [c, id]);
}

/** libraryIdOfText(text): the library id in a companion file's text, or null when it holds no prop library (or isn't one to read). Never throws. */
export function libraryIdOfText(text: string): string | null {
  return ask('libraryIdOfText', [text]);
}

/** unlistedPartTypes(types): the names in `types` (PART_TYPES or more) whose number is in neither PROP_PART_TYPES nor PROP_REFUSED. */
export function unlistedPartTypes(types: Readonly<Record<string, number>>): string[] {
  return ask('unlistedPartTypes', [types]);
}

/**
 * propPartsProblem(design, ids): null, or why parts `ids` can't be a prop, naming the part: a part the design lacks, a
 * part type a prop can't hold (PROP_REFUSED's words), a door helper whose door isn't among them, a lift door.
 */
export function propPartsProblem(d: Design, ids: readonly number[]): string | null {
  return ask('propPartsProblem', [d, ids]);
}

/**
 * roomGroupAt(design, p): the group of the Room part whose room void holds point `p` (the innermost when rooms nest),
 * or null outside every room. A void belongs to a room as a door's side does (doorSideChoices).
 */
export function roomGroupAt(d: Design, p: Vec3): string | null {
  return ask('roomGroupAt', [d, p]);
}

/** placedPropsOf(companion): the design's placed props ({ libraries, placed }), empty when it places none. A new copy. */
export function placedPropsOf(c: Companion): PlacedProps {
  return ask('placedPropsOf', [c]);
}

/**
 * placedPropsProblem(v): null, or why `v` can't be a design's placed props, naming the field: a library ref's path, id,
 * palette or cached props (door records with stable ids, sides null); a placed prop's library, prop, frame, groups,
 * parts, removed or slots; a part in two placed props.
 */
export function placedPropsProblem(v: unknown): string | null {
  return ask('placedPropsProblem', [v]);
}

/** libraryPathProblem(path): null, or why `path` can't be a library ref: / between names, .. allowed, no drive or leading /, ending .SoH (any case). */
export function libraryPathProblem(path: unknown): string | null {
  return ask('libraryPathProblem', [path]);
}

/** placedOf(companion, id): the placed prop holding part `id`, as { key, placed, part }, or null. A new copy. */
export function placedOf(c: Companion, id: number): {
    key: string;
    placed: PlacedProp;
    part: PlacedPart;
} | null {
  return ask('placedOf', [c, id]);
}

/**
 * cachedParts(ref, prop): the cached prop `prop` of library ref `ref` as parts in the prop's frame, by stable id in
 * member order, an object; empty when the ref keeps no such prop. The slots they use hold what the cached prop's palette keeps.
 */
export function cachedParts(ref: LibraryRef, prop: string): Record<string, Part> {
  return ask('cachedParts', [ref, prop]);
}

/**
 * propOverrides(design, companion): each placed part of a linked prop whose paint or shape differs from the library as
 * this design last read it, moved by its placement, by part id: { shape, paint }. Paint is attributes, UVs and extra
 * bytes; shape is edges, triangles, positions, normals, every state of a door and a path's ends. Faces that no longer
 * correspond (an extrude, a cut) read as a shape override with paint following. Settings and a door's stored state are
 * never compared. Worked out, never stored: undo can't make or lose one. A new Map.
 */
export function propOverrides(d: Design, c: Companion): Map<number, PartOverride> {
  return ask('propOverrides', [d, c]);
}

/**
 * propStatus(companion, key, lib): each placed prop of library ref `key` by placed prop key: 'missing' when `lib` is
 * null (no file read), 'otherLibrary' when `lib` isn't a prop library or has another id, 'notInLibrary' when it has no
 * such prop, 'outOfDate' when the prop differs from the one this design last read (the rule placing uses: its members,
 * every byte of them in its frame with positions and normals within FUZZ, their slots' contents, its door records by
 * stable id), else 'current'. A rename, a prop moved whole in the library and a slot no member uses change nothing.
 * Refused for a ref key the design doesn't hold. A new object.
 */
export function propStatus(c: Companion, key: string, lib: LibraryInput | null): Record<string, PropStatus> {
  return ask('propStatus', [c, key, lib]);
}

/**
 * propFingerprints(lib): each prop of library `lib` (prop key to text) fingerprinted as propStatus compares it, so a
 * page can tell which props changed since it last read the library: a rename, a prop moved whole or a slot no member
 * uses leaves a fingerprint as it was. Empty for a design that isn't a prop library. A new object.
 */
export function propFingerprints(lib: LibraryInput): Record<string, string> {
  return ask('propFingerprints', [lib]);
}

/** cachePart(part): `part` as a cached prop member: base64 of a one-part design saved under a fixed blank header. */
export function cachePart(p: Part): string {
  return ask('cachePart', [p]);
}

/**
 * renameLibraryPathsIn(companion, renamed): the companion with each library ref whose path `renamed` names (old relative
 * path to new) under its new path; the same companion when none is. Refused for a new path a ref can't hold.
 */
export function renameLibraryPathsIn(c: Companion, renamed: Readonly<Record<string, string>>): Companion {
  return ask('renameLibraryPathsIn', [c, renamed]);
}

/**
 * partsNamed(design, name, companion?): the ids of the parts whose display name (setPartName) is `name`, upper and lower case alike, in ascending
 * order; none when no part has it. A script may leave the companion out.
 */
export function partsNamed(d: Design, name: string, c: Companion = EMPTY_COMPANION): number[] {
  if (typeof name !== 'string') throw new SohError('partsNamed: name must be text');
  const want = name.trim().toLowerCase();
  const ids = Object.entries(c.names).filter(([, n]) => n.toLowerCase() === want).map(([id]) => Number(id));
  const there = new Set(op('ask.partTable', { on: { design: d, companion: c } }).id);
  return ids.filter((id) => there.has(id)).sort((a, b) => a - b);
}

/** partName(companion, id): part `id`'s display name (setPartName), or null when it has none. */
export function partName(c: Companion, id: number): string | null {
  return ask('partName', [c, id]);
}

/**
 * CompanionEdit hideFaces(part, faces): hides faces of Hull or Mesh part `part` in the app's edit mode, each given as
 * its corners (meshTopology's points of the face). Kept in the companion's hiddenFaces; the game has no flag for a
 * face, so the design is not touched. Faces already hidden are left as they are. Refused for a part that isn't a held
 * Hull or Mesh part, and for corners that aren't a face of it. One undo step: "Hide".
 */
export function hideFaces(part: number, faces: readonly (readonly Vec3[])[]): CompanionEdit {
  return ask('hideFaces', [part, faces]);
}

/** CompanionEdit showFaces(part): shows every hidden face of part `part` again (hideFaces). One undo step: "Show". */
export function showFaces(part: number): CompanionEdit {
  return ask('showFaces', [part]);
}

/**
 * hiddenFaceIndices(part, companion): the indices of the part's faces hidden in edit mode (hideFaces), ascending: each
 * face whose corners all match a hidden face's within FUZZ (through a PointLookup). A hidden face whose corners an edit
 * moved matches nothing, so its face shows again; staleEntries reports it.
 */
export function hiddenFaceIndices(p: Part, c: Companion): number[] {
  return ask('hiddenFaceIndices', [p, c]);
}

/**
 * facesOfElements(part, elements): the indices of the part's faces that `elements` reach, ascending, as Blender's
 * edit-mode Hide takes them: points give every face using one, edges every face using one, faces themselves (any face
 * selector), each with the tri face it pairs with as one quad (meshTopology's pairs). Refused as the edit-mode edits
 * refuse elements the part lacks.
 */
export function facesOfElements(p: Part, e: MeshElements): number[] {
  return ask('facesOfElements', [p, e]);
}

/** newSketchId(companion): the id a new sketch takes: 'sketch-' and one above the highest number in use. */
export function newSketchId(c: Companion): string {
  return ask('newSketchId', [c]);
}

/**
 * sketchStrokesWorld(sketch, references): the sketch's strokes in world feet, each a list of points: a sketch on a
 * picture through that picture's center, right and up as `references` (the companion's) has them, none when the
 * picture isn't there; a world sketch as it is. New arrays.
 */
export function sketchStrokesWorld(s: Sketch, references: readonly ReferencePlane[]): Vec3[][] {
  return ask('sketchStrokesWorld', [s, references]);
}

/**
 * sketchShown(sketch, references): whether the sketch is drawn, in the view and in render_view alike: not hidden, and
 * when it is on a picture, that picture is in `references` (the companion's) and shown. A sketch on a hidden picture
 * hides with it.
 */
export function sketchShown(s: Sketch, references: readonly ReferencePlane[]): boolean {
  return ask('sketchShown', [s, references]);
}

/** picturePoint(plane, [right, up]): the point that many feet right and up from the picture's center, in world feet. */
export function picturePoint(plane: ReferencePlane, p: readonly [number, number]): Vec3 {
  return ask('picturePoint', [plane, p]);
}

/**
 * probeEndPlace(design, end): where a saved probe's end is, as a route takes it: an `at` end's point, or a `part` end's
 * first crew spot (crewSpots order, so a medic station's operator before its patient). Null when the design has no
 * such part or the part has no crew spot (only stations, consoles, turrets, berths and posts have one).
 */
export function probeEndPlace(d: Design, end: ProbeEnd): Vec3 | null {
  return ask('probeEndPlace', [d, end]);
}

/** companionPathOf(designPath): where a design's companion file goes: a final .SoH (any case) becomes .drydock.json, else .drydock.json is added. Text only; nothing is read or written. */
export function companionPathOf(designPath: string): string {
  return ask('companionPathOf', [designPath]);
}

/** pathEnds(design, id): walk or ladder path `id`'s two ends; null for any other part, no part, or a path body that doesn't decode. Must not be mutated. */
export function pathEnds(d: Design, id: number): readonly [Vec3, Vec3] | null {
  return ask('pathEnds', [d, id]);
}

/** faceAttributes(face): the attributes face `face` stores (theme colour, texture slot, opacity, paint, ...), decoded; a new object. */
export function faceAttributes(face: Face): FaceAttributes {
  return ask('faceAttributes', [face]);
}

/**
 * facePaint(face, themeColors?): the colour blended over face `face`'s texture, as [r, g, b, amount] from 0 to 1. A
 * themed face takes its theme colour (from `themeColors`; for those left out the game designer's: blue, near black and
 * gold, OpenShoresMain@ae5f268 src/lib/data/core/dgempire.cpp:158-163) with its own paint's
 * alpha, another face its paint; [0, 0, 0, 0] when it has no paint (AuScFace::PaintColor,
 * OpenShoresMain@5972fc2 src/lib/math/auscface.h:1638-1658).
 */
export function facePaint(face: Face, themeColors?: ThemeColors | null): readonly [number, number, number, number] {
  return ask('facePaint', [face, themeColors]);
}
