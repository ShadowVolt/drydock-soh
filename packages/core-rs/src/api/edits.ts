// SPDX-License-Identifier: MIT
// The api's edit builders: each makes `{ op, args }` and changes nothing. Rust checks the arguments when the edit runs.
import { edit } from './plain';
import type {
  AddTextureOptions, AddTextureSource, AddWindowOptions, ApplySource, ApplyTextureOptions, ArraySpec, AtlasOptions, BevelOptions, BoardingRampSpec, BridgeEnd,
  BridgeOptions, ChangePartTypeOptions, ConformOptions, ConvertToFormOptions, CutOptions, CutterSpec, DecimatePartsOptions, DeformRange, DeformSpec, DesignModuleSlot, DesignPropertiesPatch, DoorAt, DoorBetweenOptions,
  DoorOptions, EdgeRef, EdgeSelector, Edit, ExtractFaceToPartOptions, Face, FaceAttributesPatch, FaceRef, FaceSelector, FacesAsShapes, FilletOptions, HandProjection, HullPartOptions, InsetOptions, KnifeCut, LayerPatch,
  LiftSpec, LiftStopSpec, LinkGroup, LookName, LoopCutOptions, MakeDoorOptions, MakeWindowOptions, Mat4, MergeAt, MeshElements, MoveElementsOptions, NewLayer, NewPartOptions,
  OperatorPlace, PackIslandsOptions, PackOptions, PaletteSlot, Part, PartGeometry, Plane, PlateScreen, PlateSpec, PlatesOptions, Problem, ProjectMode, PushPullOptions,
  RoomOptions, RoomSpec, ScreenPlateOptions, SectionLoftSpec, SeparateHow, SetCanopyWindowOptions, SettingValue, ShellOptions, SliceOptions, SlideOptions, StripSpec, SubdivideOptions, SurfaceSources,
  SymmetryLink, SymmetrySpec, TurretPiece, UnwrapOptions, UvCornerRef, UvEdge, UvLayer, UvSelection, UvTarget, UvTransform, Vec2, Vec3, VolumeKey, WindowAt, WindowIn,
  WindscreenAt, WrapHullOptions,
} from './types/api';
import type { BodyPrimitive } from './types/companion/drawings';
import type { RoomRef } from './types/interior';
import type { FinishPatch } from './types/texture/finish';
import type { SeamSide } from './types/texture/uv';

/** A screen's size, outline and flat point, all a plate needs of it (its image goes in the palette by itself). */
const plateScreen = (s: PlateScreen): PlateScreen => ({ size: s.size, outline: s.outline, ...(s.flat === undefined ? {} : { flat: s.flat }) });

/** Edit addPart(part): adds a whole part (one newPart made, say) under its own id, which must be free. */
export function addPart(part: Part): Edit {
  return edit('addPart', part);
}

/** Edit deletePart(id): deletes part `id`. Refused when another part, or a bay or FTL list, still names it. */
export function deletePart(id: number): Edit {
  return edit('deletePart', id);
}

/** Edit duplicatePart(id, matrix?): copies part `id` under the lowest free id, moved by `matrix` when given. */
export function duplicatePart(id: number, matrix?: Mat4): Edit {
  return edit('duplicatePart', id, matrix);
}

/**
 * Edit duplicateLinked(id, matrix?): duplicatePart's copy of Hull or Mesh part `id`, moved by `matrix` when given, made
 * a linked copy of the part in the same step, as Blender's Duplicate Linked (Alt+D): the two share one surface (shape,
 * paint, palette slots and face attributes), so an edit made by hand or through handEdits to either changes both, each
 * in its own place. The copy joins the part's group when it has one. The game gets an ordinary copy: the link is kept
 * in the companion (links), and unlinkPart ends it. A part kept symmetric (setLiveSymmetry) gives the copy its plane,
 * moved with it. Refused for a part that isn't a Hull or Mesh part, and for a part kept symmetric when the copy's
 * plane would be at a slant.
 */
export function duplicateLinked(id: number, matrix?: Mat4): Edit {
  return edit('duplicateLinked', id, matrix);
}

/**
 * Edit duplicatePlacedProps(placed, matrix): Duplicate Linked of the placed props `placed` (their keys): each prop's parts
 * copied as they stand, moved by `matrix`, ties among them and a door's record kept, each a new placed prop of the same
 * library prop with the same deleted members and slots, so local changes carry as overrides. One undo step, "Duplicate
 * Linked". It reads the design's placed props, so it runs on the design with its companion (DesignDocument, the tools'
 * edit tools): applyEdit and applyEdits, and so run_script, refuse it with PROPS_COMPANION_NEEDED's words.
 */
export function duplicatePlacedProps(placed: readonly string[], matrix: Mat4): Edit {
  return edit('duplicatePlacedProps', placed, matrix);
}

/**
 * Edit transformParts(ids, matrix): moves, turns or scales the parts `ids` by `matrix` (see translation, rotation,
 * scaling, multiply). Face normals go by the inverse transpose of `matrix` (mat4's applyDirection), so they stay
 * square to their faces under a stretch; the game's own transform uses `matrix` itself and tilts them
 * (AuPointTexN::Transform, OpenShoresMain@5972fc2 src/lib/math/aupoint.cpp:2018-2023). Screens' and stations' point-valued normals move as points,
 * as the game moves them.
 *
 * A part with live symmetry on (setLiveSymmetry) takes its plane with it in the same undo step, so it stays symmetric
 * about its own plane. A turn that leaves the plane square to no axis turns its symmetry off, with a warning.
 */
export function transformParts(ids: readonly number[], matrix: Mat4): Edit {
  return edit('transformParts', ids, matrix);
}

/**
 * Edit moveTurretPiece(id, piece, matrix): moves, turns, scales or mirrors one piece of turret `id` by `matrix`, and
 * nothing else of it: 'base' (its Base shape, base axis, pivot and limits), 'gun' (its Gun shape and firing frames, gun
 * axis, pivot and limits, muzzle and sight), 'screen' (its gunner screen) or 'gunner' (the gunner's place and where
 * they look). Moving the gunner screen or the gunner's place brings the turret's set (stationSets) with it; moving the
 * base or the gun moves no other part. Shapes move as transformParts moves faces, and a mirror follows its turret rule
 * for that piece. Drydock's own rule; the game's designer moves a turret only whole (transformParts still does).
 */
export function moveTurretPiece(id: number, piece: TurretPiece, matrix: Mat4): Edit {
  return edit('moveTurretPiece', id, piece, matrix);
}

/**
 * Edit transformDesign(matrix): moves, turns or scales the whole design by `matrix`, doors, gear, lifts and turrets included.
 * Face normals go by the inverse transpose, as in transformParts, and live symmetry planes move as there. The reference
 * pictures move with the ship, in the same step; a mirror leaves them where they are, as a picture can't be mirrored.
 */
export function transformDesign(matrix: Mat4): Edit {
  return edit('transformDesign', matrix);
}

/**
 * Edit setPartSettings(id, values): changes settings of part `id`. Each is named by its setting name (settingSpecs) or
 * by the game's field name (SETTING_ALIASES, with or without its m_ prefix); a choice takes its number. A refusal names
 * the setting.
 */
export function setPartSettings(id: number, values: Readonly<Record<string, SettingValue>>): Edit {
  return edit('setPartSettings', id, values);
}

/**
 * Edit setPartGroup(id, group): sets or clears the game group name on part `id` (empty text or null clears it).
 * Used by the Inspector's Mod Effects section to update `#osd1-` / `#osm1-` tags without disturbing other parts.
 */
export function setPartGroup(id: number, group: string | null): Edit {
  return edit('setPartGroup', id, group);
}

/**
 * Edit setPartState(id, state): puts a door, landing gear or lift in a state (a door: 0 Closed, 10 Open; gear: 0
 * Extended, 10 Retracted; see DOOR_STATES, GEAR_STATES and LIFT_STATES). The state must be one the part stores
 * (storedStates lists them); the Model tab's Stored row for a door or landing gear makes this edit, one undo step.
 */
export function setPartState(id: number, state: number): Edit {
  return edit('setPartState', id, state);
}

/**
 * Edit setPartFlags(ids, flags): hides, shows, locks or unlocks the parts `ids` with the game's own designer flags
 * (BIT_HIDE, BIT_LOCK in each part's header bits): flags is { hidden?, locked? }, each true to set and false to clear.
 * A hidden part isn't drawn or snapped to in the game's designer or in Drydock's view. A locked one is drawn and
 * snapped to; Drydock's view won't pick it, and the game's designer won't change it. Checks, hull volume and Finalize
 * still count every part. Only the header's bits change. A part
 * already as asked is no change; an id the design doesn't hold is refused, naming it. One undo step: "Hide Parts",
 * "Show Parts", "Lock Parts", "Unlock Parts", or "Change Part Flags" for both at once.
 */
export function setPartFlags(ids: readonly number[], flags: {
    readonly hidden?: boolean;
    readonly locked?: boolean;
}): Edit {
  return edit('setPartFlags', ids, flags);
}

/** Edit setPathEnds(id, [from, to]): moves the two ends of a walk path, ladder path or fence `id`. */
export function setPathEnds(id: number, ends: readonly [Vec3, Vec3]): Edit {
  return edit('setPathEnds', id, ends);
}

/**
 * Edit setOperatorPlace(id, { at?, facing? }): moves station `id`'s operator, or turret `id`'s gunner, to `at`, or turns them: `facing` a
 * direction along the floor (stored a metre out, levelled against the room's gravity up) or 'screen' to face the
 * screen again. A facing already stored moves with the operator. No consoles: their crew sit at its face.
 */
export function setOperatorPlace(id: number, place: OperatorPlace): Edit {
  return edit('setOperatorPlace', id, place);
}

/**
 * Edit setFaceAttributes(id, faces, patch, opts?): sets face attributes (paint, texture slot, theme colour, shine,
 * glow, opacity) of part `id`'s faces, listed by number or 'all'. For a door, landing gear, lift or turret,
 * `opts.state` names the state whose faces change; 'all' (the default) changes the same face numbers in every state
 * that has them. The number of any stored face of a joined face takes all of it.
 */
export function setFaceAttributes(id: number, faces: readonly number[] | 'all', patch: FaceAttributesPatch, opts?: {
    readonly state?: number | 'all';
}): Edit {
  return edit('setFaceAttributes', id, faces, patch, opts);
}

/**
 * Edit replaceGeometry(id, faces, opts?): gives part `id` new faces (from the shape builders, say). For a door,
 * landing gear, lift or turret they replace one state's faces: `opts.state`, or the current state's.
 */
export function replaceGeometry(id: number, faces: readonly Face[], opts?: {
    readonly state?: number;
}): Edit {
  return edit('replaceGeometry', id, faces, opts);
}

/**
 * Edit smoothParts(ids, opts?): smooths the normals of parts `ids`, so round shapes read as round: corners shared by
 * neighbouring faces whose facings differ by `opts.creaseDeg` (40 degrees by default) or less get one averaged normal,
 * and sharper edges stay sharp. With `opts.keepFlat`, where a flat field much larger than what it bends into shares a
 * corner with the bend, the light there is the field's own, and the bend takes up the turn. Every face of each part changes, or for a door, landing gear, lift or turret the faces
 * of state `opts.state` (its current state by default). Each part is smoothed on its own; a single-quad part (a
 * screen, station or console) is flattened, as the game's Smooth does. Only normals change. Refused, naming the part,
 * for an id the design doesn't have, a part with no faces, a void or barrier (the game doesn't smooth those), or a
 * state for a part without states.
 */
export function smoothParts(ids: readonly number[], opts?: {
    readonly creaseDeg?: number;
    readonly keepFlat?: boolean;
    readonly state?: number;
}): Edit {
  return edit('smoothParts', ids, opts);
}

/**
 * Edit flattenParts(ids, opts?): flattens the normals of parts `ids`, as the game's Flatten does: each triangle's
 * corners get that triangle's own normal, so every face shows its facets. Faces and states as smoothParts; voids and
 * barriers can be flattened. Only normals change. Refused, naming the part, for an id the design doesn't have, a part
 * with no faces, or a state for a part without states.
 */
export function flattenParts(ids: readonly number[], opts?: {
    readonly state?: number;
}): Edit {
  return edit('flattenParts', ids, opts);
}

/**
 * Edit projectPartUV(ids, mode, grid, opts?): maps the texture onto every face of parts `ids` as the game designer's
 * Project, Cylindrical and Spherical tools do, from the grid plane `grid` (a transform from grid coordinates to the
 * design's; identity is the design's own axes), so a mapping made in the game can be reproduced or continued:
 * - 'planar': u = x/size, v = y/size in grid coordinates, straight along grid Z;
 * - 'cylindrical': round grid X; u is the angle round it times `opts.reps` tiles a turn (the seam on grid +Z), v the
 *   distance along it over `opts.size`;
 * - 'spherical': round the grid origin with the poles on grid Z; `opts.reps` tiles round the equator and the same
 *   number pole to pole, so a square tile is drawn 2:1 wide at the equator. No size.
 * `opts.size` is in feet; `opts.reps` is 10 by default, as in the game. A door's, landing gear's, lift's or turret's
 * faces are those of state `opts.state` (its current state by default). Only UVs change; the palette slot doesn't
 * (setFaceAttributes sets it). Refused, naming the part, for an id the design doesn't have, a part with no faces, a
 * screen, station, console, icon or post (the game's projections leave those alone), a bad mode, size or reps, or a
 * grid with no inverse.
 */
export function projectPartUV(ids: readonly number[], mode: ProjectMode, grid: Mat4, opts?: {
    readonly size?: number;
    readonly reps?: number;
    readonly state?: number;
}): Edit {
  return edit('projectPartUV', ids, mode, grid, opts);
}

/**
 * Edit autoUV(faces, { tileFt, slot?, creaseDeg?, projection?, ... }): lays out the faces' UVs so one texture repeat covers `tileFt`
 * feet (a generator's tileFt, say). Neighbours within `creaseDeg` (30° by default) share a chart and are unfolded so
 * panel lines run on across them; flat charts follow the ship's axes (or their longest edge when it runs within 10°
 * of one), cylinders and revolved shapes wrap round their axis a whole number of times with the seam
 * underneath; pointed cones and thin pipes are unrolled, and break along a seam inside their chart: one line of
 * edges for each tube or cone unrolled, so a part with many has many (uvReport counts every one in breaks). Flat charts
 * are stretched by 0.2 at most (larger scale over smaller, less 1), or by up to 1.25 where that leaves clearly fewer
 * breaks. The layout doesn't depend on face order, nor on a nudge of each corner by up to a hundred-thousandth of a foot (one corner's copies may move apart); moved, a part
 * is cut and joined the same; and a part's mirror image (left to right) gets its UVs mirrored, u for u. A part that is
 * its own mirror image breaks alike on both sides where that costs no more breaks. Charts are framed on the ship, so
 * turning a part may lay it out differently. A whole part skips flat-colour, overlay and effect faces unless include is 'all' (uvReport lists them).
 * Faces keep their palette slot unless `slot` is given; plating in slot 1 replaces the hull material.
 * `material: 'library:<name>'` (a TEX_LIBRARY name, such as 'library:MetalPlateSquares') puts the faces on a slot
 * holding that library texture instead: one other than slot 1 that already does (slot 1 with no image shows the hull
 * plating whatever its id), else the `slot` given, which is set to it (not slot 1, nor one that faces outside the
 * selection use). With neither, it is refused, listing the slots that could be named: no slot is repurposed unasked.
 * A library texture stores no image, so it costs no design memory. Generated textures stay the default; a library texture is used only when asked for. `stagger` (true,
 * or a whole-number seed) moves each chart by a seeded offset, and with `rotatable` (by default, a library material's
 * TEXTURE_LIBRARY flag) a seeded number of quarter turns, to hide the repeat; each chart moves whole, so its inside
 * edges still match, and the same seed gives the same UVs.
 *
 * `projection: 'wrap'` is for lofted and swept shapes (hulls, fuselages, pipes): each part's faces become one skin
 * round its axis, u the position round the section (`repeats` in all: by default the whole number, at least 1, nearest
 * true scale, so the seam matches too) and v the length along the axis. The texture then breaks only at the ends
 * (laid out as charts) and, when `repeats` isn't whole, along the seam: underneath by default, or on the side `seam`
 * names. `axis` is found when not given. Sections may differ in size, shape, corner count and middle, and have holes
 * (doorways); a section that shrinks squeezes the texture across, which the change's notes give (with the stretch) and
 * uvReport's densityDrift measures; `evenDensity` splits at hard creases across the axis so each length takes its own
 * count, and `keepShape` shrinks the texture along as it does across, so a nose's panels get smaller instead of
 * thinner. Panels that meet along part of an edge only (T-junctions: a wall and a door's lintel) run on across it, and
 * a panel that touches the skin nowhere is put where the skin would be. Where wide faces taper (a nose, a tail), a
 * lengthwise panel line zig-zags across each face's diagonal: splitLengthwise first straightens it. A part that isn't one sweep (a torus, a branch, a bend through a right angle) is refused, saying why.
 * Where the texture would be smeared round a box on the hull's side (a wing root), it breaks at the box's hard creases
 * instead; a face still stretched past 3 is named in the change's notes (so it is for charts). A part turned a few
 * degrees off the ship's axes, or lying askew: name its `axis` (and `seam`), as the one found may be a little off and
 * break bends that needn't; by right angles it needs neither.
 */
export function autoUV(faces: readonly UvSelection[], opts: {
    readonly tileFt: number;
    readonly slot?: number;
    readonly creaseDeg?: number;
    readonly material?: string;
    readonly stagger?: boolean | number;
    readonly rotatable?: boolean;
    readonly projection?: 'charts' | 'wrap';
    readonly axis?: 'x' | 'y' | 'z' | Vec3;
    readonly seam?: SeamSide | Vec3;
    readonly repeats?: number;
    readonly evenDensity?: boolean;
    readonly keepShape?: boolean;
}): Edit {
  return edit('autoUV', faces, opts);
}

/**
 * Edit transformUV(faces, { offset?, rotateDeg?, scale?, target?, pivot?, layer?, aspect?, allStates?, keepLook? }): scales,
 * turns (degrees, counter-clockwise) and moves the faces' UVs (or islands of them by id, or corners: target) about the
 * middle of their UV bounds (or each island's own, or a UV: pivot), as the game moves each picked corner. On a picture
 * the move stops at its edge; the UVs slide over the image unless keepLook re-lays its pixels. With `aspect`, the image's
 * width over its height, a turn keeps the faces' shape on an image that isn't square; left out, it turns as the game does.
 */
export function transformUV(faces: readonly UvSelection[], t: UvTransform): Edit {
  return edit('transformUV', faces, t);
}

/**
 * Edit atlasUV(faces, { slot, imagePx?, marginPx? }): lays the faces out as islands packed onto one 0-1 texture sheet
 * (an atlas), every island at one texel density, `marginPx` (default 8) apart and half that from the sheet's edges.
 * The islands are autoUV's charts at true scale, each turned to its smallest box. The faces take palette slot `slot`;
 * `imagePx` is the sheet's size (default 512, at most 2048, the game's limit for a palette image). uvReport gives the px per ft; bakeAtlas
 * paints the sheet.
 */
export function atlasUV(faces: readonly UvSelection[], opts: {
    readonly slot: number;
    readonly imagePx?: number;
    readonly marginPx?: number;
}): Edit {
  return edit('atlasUV', faces, opts);
}

/**
 * Edit setEffectUV(faces, mode): lays out the faces' effect UVs, where the surface effect's frame lands. 'frame' puts
 * the whole frame over each face (Normandy's light strips); 'flat' puts every vertex at (0, 0), one texel of each frame,
 * an even pulsing tint (the Lancer's capacitor faces). A whole part means all its faces.
 */
export function setEffectUV(faces: readonly UvSelection[], mode: 'frame' | 'flat'): Edit {
  return edit('setEffectUV', faces, mode);
}

/**
 * Edit applyLook(faces, look): gives the faces a named look from LOOKS: 'light strip' (the capacitor effect, 30, at
 * self-illumination 1, the effect frame over each face), 'animated sign' (the sign's image at opacity 0.8 with the
 * capacitor effect over the frame; put a white face up to 0.15 ft behind it, and the result's change.notes say when
 * there is none), 'flat colour' (zero UVs, for paint), 'glass' (opacity 0.6) or 'lamp' (the face's paint at full
 * alpha, white where it has none, and self-illumination 1). A whole part means all its faces.
 */
export function applyLook(faces: readonly UvSelection[], look: LookName): Edit {
  return edit('applyLook', faces, look);
}

/**
 * Edit setFinish(faces, patch): sets the faces' paint (a QColor; null clears it), colorTheme (0 to 5; null clears it),
 * opacity, shine, reflectivity and selfIllumination, in one step however many parts they are in. A field left out
 * stays; a field at the game's default is stored as the game stores it (left out). A whole part means all its faces.
 */
export function setFinish(faces: readonly UvSelection[], patch: FinishPatch): Edit {
  return edit('setFinish', faces, patch);
}

/** Edit setUVs(face, uvs): sets one face's UVs exactly, one [u, v] per triangle corner in `tris` order (3 per triangle). */
export function setUVs(face: FaceRef, uvs: readonly Vec2[]): Edit {
  return edit('setUVs', face, uvs);
}

/**
 * Edit setDesignProperties(patch): changes what the game's Design Properties dialog shows ({ name?, description?,
 * structure?, streamlining?, landingOrientation?, orbitOrientation?, props? }). The name is trimmed, as the dialog stores it, and must then be one the game
 * takes: at most 30 characters, single spaces, none of / \ : ! | % < > &, nothing unprintable (an emoji included). The
 * description is plain text, lines and all (stored as the rich text the game keeps); an HTML document is stored as it
 * is, and an empty one as the null string the dialog stores. Sending back the text designProperties read keeps a
 * game-written description's formatting. The structure is a name of SPACECRAFT_STRUCTURES or its number, the
 * streamlining a name of STREAMLINING, the orientations one of LANDING_ORIENTATIONS and ORBIT_ORIENTATIONS (or a number); a value the dialog can't show is taken only when the design
 * already has it. `props` sets any of the design's properties by the game's field names.
 */
export function setDesignProperties(patch: DesignPropertiesPatch): Edit {
  return edit('setDesignProperties', patch);
}

/** Edit setPaletteSlot(index, slot): sets palette slot `index` (0 to 14) to a texture library id or a custom image. */
export function setPaletteSlot(index: number, slot: PaletteSlot): Edit {
  return edit('setPaletteSlot', index, slot);
}

/**
 * Edit addTexture(source, opts?): adds a texture to the design's texture list (the companion's surface entry); it takes
 * no slot until faces use it. `source` is { png, file, original?, name? } (the PNG's bytes, and its path from the
 * design's folder, which the host sets once it has placed the image in the textures folder) or { library, name? }.
 * The answer's notes give the import preview's numbers (previewImage). One undo step; the design itself is unchanged.
 */
export function addTexture(source: AddTextureSource, opts?: AddTextureOptions | null): Edit {
  return edit('addTexture', source, opts);
}

/** Edit renameTexture(id, name): renames texture `id` ('tex-3') of the texture list. */
export function renameTexture(id: string, name: string): Edit {
  return edit('renameTexture', id, name);
}

/** Edit setTextureKind(id, repeats): texture `id` repeats across faces (a Surface, true) or is laid once (a Picture, false). */
export function setTextureKind(id: string, repeats: boolean): Edit {
  return edit('setTextureKind', id, repeats);
}

/**
 * Edit applyTexture(faces, texture, opts?): puts a texture on the picked faces as one undo step: adds it to the list
 * when new, places it (its slot or sheet rect, a free slot, else an automatic repack of the palette, all in the same
 * step), sets the faces' slot and lays their UVs: kept when usable, else 'repeat' (By Facing's frame) for a Surface and
 * 'fit' (covered, aspect kept, centered) for a Picture, or opts.projection ('keep', 'repeat', 'facing', 'box', 'cylinder',
 * 'plane', 'fit'). opts.size is feet across a repeat (refused for a Picture), and becomes the list's repeat size for the
 * next apply; a repeat is as high as the image's shape makes it, except under 'facing', the game's own, where it is as
 * high as it is wide. With no projection named, a Surface keeps its proportions: each face's v is scaled about 0 by the
 * new image's width over height, over that of the image the face shows now. 'keep' never changes a UV: name it for UVs
 * laid for this image before it is put on.
 * opts.slot names a slot (slot 1 refuses a library texture).
 */
export function applyTexture(faces: readonly UvSelection[], texture: ApplySource, opts?: ApplyTextureOptions | null): Edit {
  return edit('applyTexture', faces, texture, opts);
}

/**
 * Edit packPalette(opts?): packs every unpinned texture faces use again, as one undo step: a Surface in a slot of its own,
 * a Picture a piece of a shared sheet, sharing colors only where the change can't be seen. planPack says what it would do.
 */
export function packPalette(opts?: PackOptions | null): Edit {
  return edit('packPalette', opts);
}

/** Edit moveSlot(from, to): slot `from`'s content and faces go to slot `to`, `to`'s to `from` (every state's faces follow; pins too). */
export function moveSlot(from: number, to: number): Edit {
  return edit('moveSlot', from, to);
}

/**
 * Edit mergeSlots(from, into, opts?): slot `from`'s faces go to slot `into` and `from` is freed: the same picture as it
 * is, two pictures on one sheet; a repeating image is refused unless opts.usePicture gives `from`'s faces `into`'s picture.
 */
export function mergeSlots(from: number, into: number, opts?: {
    readonly usePicture?: boolean;
    readonly sources?: SurfaceSources;
} | null): Edit {
  return edit('mergeSlots', from, into, opts);
}

/**
 * Edit clearSlots(offers): makes room on the palette by the offers named (roomOffers): slots unpinned, repeating textures and
 * the game's own drawn out as pictures on shared sheets, pictures made smaller. It goes before the edits that need the
 * room, in the same list. Refused when an offer is of a texture the ship doesn't have any more.
 */
export function clearSlots(offers: readonly string[]): Edit {
  return edit('clearSlots', offers);
}

/** Edit freeSlot(slot, opts?): a slot no face uses goes back to the game's default library texture for its number, and one that only default floors and ceilings show, which then show the walls' picture; with opts.into, its faces merge there first. */
export function freeSlot(slot: number, opts?: {
    readonly into?: number;
    readonly sources?: SurfaceSources;
} | null): Edit {
  return edit('freeSlot', slot, opts);
}

/** Edit pinSlot(slot, on): pins a slot (Pack and the automatic repack never move it) or unpins it. */
export function pinSlot(slot: number, on: boolean): Edit {
  return edit('pinSlot', slot, on);
}

/**
 * Edit replaceTextureImage(target, png, opts?): texture `target` (an id, or { slot }) shows `png`: on its own slot the
 * image swaps and no UV moves; on a sheet its rect is redrawn, or that sheet alone packed again when it needs more room.
 */
export function replaceTextureImage(target: string | {
    readonly slot: number;
}, png: Uint8Array, opts?: {
    readonly depth?: 'auto' | 1 | 8 | 32;
    readonly dither?: boolean;
    readonly file?: string;
    readonly original?: string;
    readonly sources?: SurfaceSources;
} | null): Edit {
  return edit('replaceTextureImage', target, png, opts);
}

/**
 * Edit startStack(texture, opts?): texture `texture` is painted in layers from now on: its picture is the bottom image
 * layer, with an empty paint layer above. No slot and no shown texel changes, but for one of the game's library
 * textures (its PNG in opts.sources, by the texture's id: libraryTexturePng), which becomes the design's own image at
 * its own size, 2048 px a side at most, in the colors an indexed sheet holds.
 */
export function startStack(texture: string, opts?: {
    readonly sources?: SurfaceSources;
} | null): Edit {
  return edit('startStack', texture, opts);
}

/** Edit addLayer(texture, layer): a new layer on a texture painted in layers (paint, a fill, a picture, a text or a display), on top or at place `at` from the bottom. Its sheet changes at the next commit. */
export function addLayer(texture: string, layer: NewLayer): Edit {
  return edit('addLayer', texture, layer);
}

/** Edit setLayer(texture, layer, patch): changes a layer's name, whether it shows, its opacity (0 to 1), blend, mask, fill, or the fields given of its text or display. */
export function setLayer(texture: string, layer: string, patch: LayerPatch): Edit {
  return edit('setLayer', texture, layer, patch);
}

/** Edit removeLayer(texture, layer): takes layer `layer` ('layer-2') off; the last one stays. */
export function removeLayer(texture: string, layer: string): Edit {
  return edit('removeLayer', texture, layer);
}

/** Edit moveLayer(texture, layer, to): puts a layer at place `to`, counted from the bottom (0). */
export function moveLayer(texture: string, layer: string, to: number): Edit {
  return edit('moveLayer', texture, layer, to);
}

/** Edit resizeStack(texture, [width, height]): every layer resampled once to a new size, 1 to 2048 px a side, in any shape. */
export function resizeStack(texture: string, size: readonly [number, number]): Edit {
  return edit('resizeStack', texture, size);
}

/**
 * Edit setLayerImage(texture, layer, png, opts?): the pixels of a paint or image layer replaced by `png`, which must be the
 * layers' size unless `opts.fit` says what becomes of another: 'resample' stretches it over the layers, 'middle' keeps its
 * pixels, centered.
 */
export function setLayerImage(texture: string, layer: string, png: Uint8Array, opts?: {
    readonly fit?: 'resample' | 'middle';
} | null): Edit {
  return edit('setLayerImage', texture, layer, png, opts);
}

/**
 * Edit commitTexture(texture, opts?): a texture's layers drawn to its sheet as the game will show it: 1 bit for two
 * tones, else indexed, or as opts.depth says from now on, keeping the sheet's palette unless that would show.
 */
export function commitTexture(texture: string, opts?: {
    readonly depth?: 'auto' | 1 | 8 | 32;
    readonly dither?: boolean;
} | null): Edit {
  return edit('commitTexture', texture, opts);
}

/**
 * Edit commitTextures(): every sheet that is out of date with its layers drawn, as one step, those sharing a slot included.
 * Several commitTexture edits of one step each read the sheets as they were before it, so they can't do this together. A
 * texture whose layers can't be drawn keeps its sheet and is named in the notes; the others are drawn.
 */
export function commitTextures(): Edit {
  return edit('commitTextures');
}

/**
 * Edit unwrap(faces, opts?): lays the picked faces' UVs again, as one undo step: conformal by default (cut at the UVs'
 * breaks and at seams marked by hand, stretch evened out, pinned corners kept), or the game's 'facing', 'face' or
 * 'edges', or 'view'. Islands keep their size in texture units; on a picture they are packed inside it, its look kept.
 */
export function unwrap(faces: readonly UvSelection[], opts?: UnwrapOptions | null): Edit {
  return edit('unwrap', faces, opts);
}

/** Edit markSeams(target, on): marks (on) or clears (off) seams for the next unwrap: the edges picked faces share, or { part, state?, edges }. No UV moves. */
export function markSeams(target: readonly UvSelection[] | {
    readonly part: number;
    readonly state?: number;
    readonly edges: readonly (readonly [Vec3, Vec3])[];
}, on: boolean): Edit {
  return edit('markSeams', target, on);
}

/** Edit seamsFromAngle(faces, deg?): marks every edge two picked faces share that is sharper than `deg` (30 by default) as a seam. No UV moves. */
export function seamsFromAngle(faces: readonly UvSelection[], deg?: number | null): Edit {
  return edit('seamsFromAngle', faces, deg);
}

/** Edit clearPendingSeams(faces): takes away the seams marked or cleared by hand on the picked faces, so the islands are the UVs' own again. */
export function clearPendingSeams(faces: readonly UvSelection[]): Edit {
  return edit('clearPendingSeams', faces);
}

/**
 * Edit packIslands(target, opts?): lays a texture's islands again on its picture or sheet rect (MaxRects, pinned islands
 * kept), density even, kept or set; the look kept on authored pixels. opts.sheetPx gives its picture a new size: one
 * number is the longer side, its shape kept, or [width, height].
 */
export function packIslands(target: readonly UvSelection[] | {
    readonly textures: readonly string[];
}, opts?: PackIslandsOptions | null): Edit {
  return edit('packIslands', target, opts);
}

/**
 * Edit stitchUVs(target, opts?): joins islands across edges of two faces, the partner moved rigidly so its corners meet;
 * the look kept. With `aspect`, the image's width over its height, the move is rigid on an image that isn't square; left
 * out, in plain UV.
 */
export function stitchUVs(target: {
    readonly corners: readonly UvCornerRef[];
} | {
    readonly edges: readonly UvEdge[];
}, opts?: {
    readonly layer?: UvLayer;
    readonly aspect?: number;
    readonly keepLook?: boolean;
    readonly sources?: SurfaceSources;
    readonly allStates?: boolean;
} | null): Edit {
  return edit('stitchUVs', target, opts);
}

/** Edit weldUVs(target, opts?): puts the picked corners at each 3D spot on their mean UV; the look kept. */
export function weldUVs(target: UvTarget, opts?: {
    readonly layer?: UvLayer;
    readonly keepLook?: boolean;
    readonly sources?: SurfaceSources;
    readonly allStates?: boolean;
} | null): Edit {
  return edit('weldUVs', target, opts);
}

/** Edit flipUVs(target, axis, opts?): mirrors the picked corners' u or v about the middle of their UV bounds, over a fixed image. */
export function flipUVs(target: UvTarget, axis: 'u' | 'v', opts?: {
    readonly layer?: UvLayer;
    readonly allStates?: boolean;
} | null): Edit {
  return edit('flipUVs', target, axis, opts);
}

/**
 * Edit alignUVs(target, axis, opts?): sets the picked corners' u or v (auto: the way they spread least) to their mean,
 * over a fixed image. With `aspect`, the image's width over its height, auto reads the spread as the image shows it; left
 * out, in plain UV.
 */
export function alignUVs(target: UvTarget, axis: 'u' | 'v' | 'auto', opts?: {
    readonly layer?: UvLayer;
    readonly aspect?: number;
    readonly allStates?: boolean;
} | null): Edit {
  return edit('alignUVs', target, axis, opts);
}

/** Edit snapUVsToTexel(target, opts?): puts each picked corner on the nearest texel corner of the image its face shows. */
export function snapUVsToTexel(target: UvTarget, opts?: {
    readonly layer?: UvLayer;
    readonly allStates?: boolean;
} | null): Edit {
  return edit('snapUVsToTexel', target, opts);
}

/** Edit projectUV(faces, projection, opts?): the game's plane, cylinder or sphere projection (or box) placed by a gizmo; a picture's faces fitted inside it; pinned islands stay; the UVs move over the image unless keepLook. */
export function projectUV(faces: readonly UvSelection[], projection: HandProjection, opts?: {
    readonly layer?: UvLayer;
    readonly allStates?: boolean;
    readonly keepLook?: boolean;
    readonly sources?: SurfaceSources;
} | null): Edit {
  return edit('projectUV', faces, projection, opts);
}

/** Edit stripUV(faces, strip, opts?): lays the faces along one strip of a repeating texture, U running on across their shared edges. */
export function stripUV(faces: readonly UvSelection[], strip: StripSpec, opts?: {
    readonly flip?: boolean;
    readonly along?: Vec3;
} | null): Edit {
  return edit('stripUV', faces, strip, opts);
}

/**
 * Edit setOverlay(part, mode): mark a part as an overlay ('follow': it moves with the hull under it in every edit that
 * moves the hull, rigidly with a Parts-level move), as never to follow ('never'), or clear the mark ('auto': a Decal
 * part, or a Mesh part lying just over the hull, follows). No geometry changes.
 */
export function setOverlay(part: number, mode: 'follow' | 'never' | 'auto'): Edit {
  return edit('setOverlay', part, mode);
}

/** Edit setDetail(faces, weight): the faces' Detail ('high', 'normal' or 'low'), a scale on their px per foot when unwrapped for painting or packed. No UV moves. */
export function setDetail(faces: readonly UvSelection[], weight: 'high' | 'normal' | 'low'): Edit {
  return edit('setDetail', faces, weight);
}

/** Edit setOwnTexels(faces, own): whether the faces keep texels of their own when unwrapped for painting. No UV moves. */
export function setOwnTexels(faces: readonly UvSelection[], own: boolean): Edit {
  return edit('setOwnTexels', faces, own);
}

/** Edit atlasTextures(target, opts?): the faces' (or the textures named) looks on one new sheet, the slots it empties freed; overlays refused. */
export function atlasTextures(target: readonly UvSelection[] | {
    readonly textures: readonly string[];
}, opts?: AtlasOptions | null): Edit {
  return edit('atlasTextures', target, opts);
}

/**
 * Edit makeDoor(ids, opts?): makes the Mesh or Hull leaf parts `ids` into one door with all 11 motion states (0 Closed to
 * 10 Open), stored Closed where the leaf was, with its doorway void and walk path tied to Open (and a hull void on an
 * Outside side) and a switch on each face; or, given one door, rebuilds that door's motion. The motion (a slide, swing or
 * split) is kept in the companion, so a later makeDoor on the door runs it again. Options: motion, preset ('hatch' or
 * 'interior'), access (0, 1, 5, 6), sides (front and back: a Room part or room void id, 'outside' or null), helpers, states.
 * One undo step; a refusal is in plain words and changes nothing. Notes (the door's sides weren't found, a wall in front
 * was never cut, no pocket in the wall) come with the answer.
 */
export function makeDoor(ids: readonly number[], opts?: MakeDoorOptions): Edit {
  return edit('makeDoor', ids, opts);
}

/** Edit makeDoorFromPart(id, opts?): turns part `id` (a Mesh, say) into a door whose Closed state is its faces, as the game's Make Door does. */
export function makeDoorFromPart(id: number, opts?: DoorOptions): Edit {
  return edit('makeDoorFromPart', id, opts);
}

/** Edit addDoor(faces, opts?): adds a door whose Closed state is `faces` and whose Open state is empty. */
export function addDoor(faces: readonly Face[], opts?: DoorOptions): Edit {
  return edit('addDoor', faces, opts);
}

/** Edit addLandingGear(faces, opts?): adds landing gear whose Extended state is `faces`, stored Extended, with an empty Retracted state. */
export function addLandingGear(faces: readonly Face[], opts?: {
    readonly group?: string;
}): Edit {
  return edit('addLandingGear', faces, opts);
}

/**
 * Edit addPartOfType(type, geom, settings?, opts?): adds a part of any type (by number or name, e.g. 'StationHelm')
 * with sensible defaults from the part reference; `geom` is how the type is placed (see partReference(type).placement),
 * its faces given as faces or as shapes ({ faces: { shapes: [{ shape: 'box', args: [...] }] } }, which is plain data
 * and replays from JSON), `settings` any settings to change, `opts.group` its group name. A station's operator sits at seat height or stands on
 * the floor, by its `posture` setting; `opts.operator` places them otherwise (see newPart). A Hull part's faces with
 * no texture slot, paint or color of their own start in one flat color; with `opts.flatColor` false they start on slot 1, the hull
 * material, unless that slot holds a picture. With `opts.flatColor` true every face of a Hull or Mesh part shows one flat color and no texture.
 */
export function addPartOfType(type: number | string, geom: PartGeometry | FacesAsShapes, settings?: Readonly<Record<string, SettingValue>>, opts?: NewPartOptions): Edit {
  return edit('addPartOfType', type, geom, settings, opts);
}

/**
 * Edit addScreenPlate(screen, { at, facing, widthFt, slot, up?, heightFt?, thicknessFt?, glow?, group? }): adds
 * screenPlate(screen, opts) as a Mesh part in `group`. Put the screen's `png` in palette slot `slot` yourself
 * (setPaletteSlot or planPalette).
 */
export function addScreenPlate(screen: PlateScreen, opts: ScreenPlateOptions & {
    readonly group?: string;
}): Edit {
  return edit('addScreenPlate', screen && typeof screen === 'object' ? plateScreen(screen) : screen, opts);
}

/**
 * Edit addRoom(spec, opts?): adds a room, with inner faces only and its room void set in from them: a box
 * { box: [min, max] }, or { footprint, floor, ceiling } with a polygon of [x, y] corners and the ceiling a height or a
 * sloped plane { z, slopeX, slopeY }. opts: name (the group), light ('Bright', 'Dim' or 'Dark'), sunlit (default true),
 * gravity, and walls: 'none' for a room dressed with kit pieces: the same void, and a small hidden Room part in its group
 * that carries the light, as the game lights a group's Mesh parts only through a Room part of that group (they are also
 * drawn with the hull, and the room-lit copy wins the depth test). Without its walls the room no longer blocks sight to
 * the next room, as Mesh parts don't; walking is unaffected.
 */
export function addRoom(spec: RoomSpec, opts?: RoomOptions): Edit {
  return edit('addRoom', spec, opts);
}

/**
 * Edit addBarrierBox(min, max, opts?): adds an invisible Barrier part filling the box min..max, in `opts.group` when
 * given. People can't walk through it, even inside a room void; use it for furniture, railings and the sides of stair
 * ramps in rooms dressed with kit pieces, which don't block. The game tests a step at the walker's middle, not its feet,
 * so run the box from the floor to head height: a low one, a 1 ft kerb say, is walked over.
 */
export function addBarrierBox(min: Vec3, max: Vec3, opts?: {
    readonly group?: string;
}): Edit {
  return edit('addBarrierBox', min, max, opts);
}

/** Edit generateRoomVoid(roomId): rebuilds room `roomId`'s room void from its walls, floor and ceiling. */
export function generateRoomVoid(roomId: number): Edit {
  return edit('generateRoomVoid', roomId);
}

/**
 * Edit editRoom(roomId, spec): reshapes room `roomId` to `spec` (as addRoom takes it) and regenerates its room voids in
 * the same undo step. The room keeps its id, group and settings, and its voids keep their ids and gravity. Refused for
 * a part that isn't a Room, a room with no group name, and a walls: 'none' room.
 */
export function editRoom(roomId: number, spec: RoomSpec): Edit {
  return edit('editRoom', roomId, spec);
}

/**
 * Edit deleteRoom(roomId): deletes room `roomId` and its own room voids in one undo step. The change's notes name the
 * doors and walk paths that had an end in the room; they are left as they were.
 */
export function deleteRoom(roomId: number): Edit {
  return edit('deleteRoom', roomId);
}

/**
 * Edit addLift(spec, opts?): adds a lift: its Car and RoomVoid state meshes (LIFT_STATES) are `spec.car` and
 * `spec.roomVoid`, given in the lift's own frame (where they stand at offset (0, 0, 0)), and each of `spec.stops` is a
 * stop, { name, offset } or { name, matrix } (exactly one of the two; a matrix is 16 numbers as liftBody gives them, so a
 * lift's stops can be passed back unchanged). The stops are stored in name order, as the game stores them, and the lift
 * starts at the first. A spacecraft's lift is made with Artificial gravity; the game's own default is Natural.
 * `opts.group` is its group name. A stop is linked in the game only when a door is named after it (door_stop) and a
 * walk path tied to that door's Open state ends in the room void at the stop (see liftStops); this edit adds no doors
 * or paths. Refused for more than 31 stops (the game stores the count in 5 bits), a stop with no name, a name given
 * twice, and a stop with both an offset and a matrix or with neither.
 */
export function addLift(spec: LiftSpec, opts?: {
    readonly group?: string;
}): Edit {
  return edit('addLift', spec, opts);
}

/**
 * Edit setLiftStops(liftId, stops): replaces lift `liftId`'s stops with `stops`, as addLift takes them; they read back
 * in name order. The lift keeps its current stop when a stop still has its name, else it moves to the first. Refused
 * for a part that isn't a lift and the stops addLift refuses.
 */
export function setLiftStops(liftId: number, stops: readonly LiftStopSpec[]): Edit {
  return edit('setLiftStops', liftId, stops);
}

/**
 * Edit addDoorBetween(roomA, roomB, at, opts?): adds a working door between rooms `roomA` and `roomB` (or, with
 * { hull: true }, between room A and the Hull part `roomB`) at a point on their shared wall: the opening, the door, its
 * switches, its doorway void and a walk path through it tied to its Open state. Each side of the door is drawn as the wall
 * it is in (a hull door's outside as the hull), or, with { texIndex }, in that palette slot.
 */
export function addDoorBetween(roomA: number, roomB: number, at: DoorAt, opts?: DoorBetweenOptions): Edit {
  return edit('addDoorBetween', roomA, roomB, at, opts);
}

/**
 * Edit addBoardingRamp(hatch, spec): makes hull door `hatch`'s open stair a ramp the game boards: its floor (a barrier),
 * its room void, the mouth (the door's Open-state hull void, ending where the ramp's floor meets the ground and grown past
 * the collision padding) and a hull void for the shut state, all tied to the door, and its switches at hand height.
 * Add it after the hull, rooms, doors and landing gear.
 */
export function addBoardingRamp(hatch: number, spec: BoardingRampSpec): Edit {
  return edit('addBoardingRamp', hatch, spec);
}

/**
 * Edit addRampPath(hatch, spec): lays the crew path down hull door `hatch`'s ramp (the door's own walk path to the top
 * of the stair, then legs over the treads and the ground, tied to its Open state). Run it after generateWalkPaths, with
 * the spec addBoardingRamp was given.
 *
 * Warning: on the Marram Light (V12) in the game, crew ordered aboard from the ground stall at the path's ground end,
 * because that end lies too far out. A fix is tracked for a follow-up; the notes on ramps have the
 * details.
 */
export function addRampPath(hatch: number, spec: BoardingRampSpec): Edit {
  return edit('addRampPath', hatch, spec);
}

/**
 * Edit addWindow(where, at, opts?): a window you can see through. `where` says what it goes through: { room, hull }, with
 * `through`, the ids of any Mesh walls or linings between the two (a hull with Mesh walls and no Room part: { hull,
 * through }). The opening is cut out of each, the hole between room wall and skin is lined, and the skin cut out becomes
 * the glass: one thin double-sided Window part at the hull's side, opacity 0.25, under the room's group, whose light it
 * glows with. The walls keep their texture exactly round the opening, whatever the shape of the skin: flat, raked over
 * several faces, or curved.
 * - `where.hull` may be several Hull parts that meet edge to edge under the opening; the first takes the lining.
 * - `at`: { center, width, height, radius? }, center a point on the room's wall (or the skin) within 4 ft, radius rounding
 *   the corners; or { center, polygon }: [across, up] corners in feet from the center, across running to the right as seen
 *   from outside. `direction`: 'skin' (the default) opens it square to the skin, on average over the opening; 'straight'
 *   straight out of the room's wall; or a vector out of the ship. `up` is which way is up on it.
 * - `opts.jamb`: the lining's looks, else the hull's; with `splay` (degrees, -70 to 70) it opens inwards; with `eye`, a
 *   point in the room, it runs along the lines of sight from there, so an eye there sees all the glass and no jamb: what a
 *   raked nose needs, where a straight opening is a deep tunnel and one square to the skin looks at the sky. For a
 *   cockpit, use addWindscreen. A splayed or sighted jamb starts with 0.1 ft square to the skin.
 * - `opts.glass`: { opacity, inset (ft in from the skin), slot, colour [r, g, b] each 0 to 1 (or color), colourTheme,
 *   selfIllumination, shine, reflectivity, plating, smooth }. A pale blue grey unless a colour, theme colour or slot is
 *   given; `plating: true` keeps the texture and paint cut out, as the game's jig does; `smooth: false` keeps the skin's
 *   own shading, where the jig smooths the pane.
 * - `opts.frame`: { width, depth?, side?: 'outside' | 'inside' | 'both', ...looks } a raised rim round it, a Mesh part.
 *   `opts.mullions`: { vertical?, horizontal?, width?, depth?, ...looks } bars across it, a Mesh part.
 * - `opts.row`: { count, spacing, along?: 'across' | 'up' } a row of them, its middle at center. `opts.panes`: 'each'
 *   window its own Window part (the default), 'all' one, or each 'pane' between bars its own. `opts.group`: the glass's.
 * - `opts.blind`: 'allow' makes a window that sees nothing all the same (default 'refuse').
 * With a hull or a room alone, it makes one single-sided opaque pane (as the game's Window Jig does) and no lining. Decals
 * there are cut with the wall; ship names and other lettering are left.
 * Refused, saying why and where: names it doesn't know, an opening that runs off the wall or the skin or round a corner, a
 * wall outside the skin or too close to it for a jamb, windows of a row that overlap, a door, another window or any other
 * part in the way, an opening square to the skin that would miss the point asked for, a cut that would leave a gap (after
 * trying it up to 1% smaller and larger), and a window hidden by a part outside it (an outer hull, a plate) or by one
 * within 1 ft inside the wall. Check it with windowSight and viewCone.
 */
export function addWindow(where: WindowIn, at: WindowAt, opts?: AddWindowOptions): Edit {
  return edit('addWindow', where, at, opts);
}

/**
 * Edit addWindscreen(where, at, opts?): the window a seat needs. `at`: { eye, left, right, upward, downward, aim?, up?,
 * radius? }: how many degrees (1 to 75) an eye at point `eye`, looking along `aim` (default forward, [0, 1, 0]), is to see
 * each way. The opening is cut where those lines of sight go through the hull, over as many faces (and Hull parts, in
 * `where.hull`) as that takes, its jamb along them: the eye sees all of the glass and none of the jamb. It needs room on the
 * room's wall, so the wall must be near the skin and wide enough; several, each with its own aim, with a strip of wall left
 * between, make a canopy. `opts` as addWindow's but for `row`. Measure it with viewCone.
 */
export function addWindscreen(where: WindowIn, at: WindscreenAt, opts?: AddWindowOptions): Edit {
  return edit('addWindscreen', where, at, opts);
}

/** Edit generateWalkPaths(opts?): builds a joined walk-path network through the rooms and doors to every station, berth and post. */
export function generateWalkPaths(opts?: {
    readonly replace?: boolean;
}): Edit {
  return edit('generateWalkPaths', opts);
}

/** Edit repair(repairId, problem): fixes a problem checkDesign found with its repair (the problem's `repair`, one of REPAIRS). */
export function repair(repairId: string, problem: Problem): Edit {
  return edit('repair', repairId, problem);
}

/** Edit scaleShip(s): scales the whole ship by `s` about the origin, its allocations and reference pictures with it, in one step. */
export function scaleShip(s: number): Edit {
  return edit('scaleShip', s);
}

/**
 * Edit setVolumes(set, opts?): sets the volumes in `set` ({ key, m3 } each, in order) as the game's Spacecraft Design
 * Properties dialog takes each slider: over the hull volume the others give way, the framework first; under it the
 * framework takes the spare. `{ rebalance: false }` stores them as given and refuses a total over the hull volume. The
 * step's note says what moved. Refused on a design whose hull volume isn't measured.
 */
export function setVolumes(set: readonly {
    readonly key: VolumeKey;
    readonly m3: number;
}[], opts?: {
    readonly rebalance?: boolean;
} | null): Edit {
  return edit('setVolumes', set, opts);
}

/** Edit fitVolumes(): fits the volumes to the hull volume by the game's rule with no slider held (the framework gives way first, or takes the spare). */
export function fitVolumes(): Edit {
  return edit('fitVolumes');
}

/**
 * Edit setModule(slot, cid): swaps the module in one of the six design-level slots (DESIGN_MODULE_SLOTS) for module
 * `cid`, one of that slot's (modulesFor(slot)). Volumes and every other setting stay. A module of another system is
 * refused, naming the ones that fit.
 */
export function setModule(slot: DesignModuleSlot, cid: number): Edit {
  return edit('setModule', slot, cid);
}

/**
 * Edit setStationPads(part, pads): the pads of transporter station or console `part`. `pads` is a number from 0 to 255 (the
 * first pads there are stay, and places for more are found on the free floor of the station's room, refused when it has too
 * few) or the place [x, y, z] of each pad on the floor.
 */
export function setStationPads(part: number, pads: number | readonly Vec3[]): Edit {
  return edit('setStationPads', part, pads);
}

/**
 * Edit setPartModule(id, cid): swaps the module of station, console or turret `id` for module `cid`, one of the part's
 * system (partModule(design, id).fits). Only the module's bytes change: shape, place, effect, operator and ties stay.
 * A part that holds no module you pick, one saved by an old version with no place for one, and a module of another
 * system are refused, naming the ones that fit. An engineer station given its first FTL drive starts with 0 m³, and the
 * edit's note says to give it volume.
 */
export function setPartModule(id: number, cid: number): Edit {
  return edit('setPartModule', id, cid);
}

/**
 * Edit addSectionLoft(spec, { type?, group?, replace?, state? }?): lofts a hull section as sectionLoft(spec) does and adds it
 * as a new part, a Hull ('Hull', the default: it blocks walking and holds the ship's volume) or a Mesh (type 'Mesh'), in
 * group `group`; or, with `replace`, gives that face-list or state-mesh part the loft's faces in place of its own (it keeps its id,
 * type and group). A loft across an axis or on frames keeps its sections as a form, which setForm changes in place (forms.ts); a
 * `replace` of such a form goes that way too, so what stands on it, its paint and its cuts stay.
 * One undo step. The loft is built when the edit is made, and its triangles count against the call's
 * budget (MAX_SHAPE_TRIANGLES for one applyEdits, commandOfEdits or script). A loft left open at an end (caps other than
 * 'both') is added with a note saying which. Refused, changing nothing, for a spec sectionLoft refuses, an option it
 * doesn't take, or a part to replace that isn't a face-list or state-mesh part of the design.
 */
export function addSectionLoft(spec: SectionLoftSpec, opts?: HullPartOptions): Edit {
  return edit('addSectionLoft', spec, opts);
}

/**
 * Edit slicePart(id, plane, { mode?, within?, capAttributes?, state? }?): slices face-list or state-mesh part `id` with `plane`, as
 * sliceFaces does: 'trim' (the default) keeps the side the normal points away from and caps the cut; 'split' adds the
 * cut's edges for a panel line or chine, removing nothing. One undo step. Corners within 3 mm of the plane are moved
 * onto it, and the edit's note says how many. The triangles it leaves count against Drydock's safety limit.
 * Refused, changing nothing, for a part that isn't a face-list or state-mesh part, a trim of an open part where the plane cuts
 * it, a plane that misses the part, and a trim that would leave nothing.
 */
export function slicePart(id: number, plane: Plane, opts?: SliceOptions): Edit {
  return edit('slicePart', id, plane, opts);
}

/**
 * Edit cutPart(id, cutter, { mode, faceAttributes?, keepCutter?, mergeFlat?, state? }): cuts face-list or state-mesh part `id` with
 * `cutter` (see CutterSpec) in one undo step. mode 'pocket' takes the cutter's solid out where it leaves one seam on the
 * part (refused, naming hole, where it breaks through); 'hole' where it runs through, leaving two or more (refused,
 * naming pocket, where it stops inside); 'intersect' keeps what lies inside both; 'union' joins them. The faces the
 * cutter adds take the attributes of the part's first face the cut crosses, with `faceAttributes` (a setFaceAttributes
 * patch) over them; in a union the cutter's faces keep their own attributes unless `faceAttributes` is given, and the
 * patch then goes over the first cut face's. A part cutter must be a Hull or Mesh part; it is deleted after a union and kept after the other
 * modes, unless `keepCutter` says otherwise. `mergeFlat` (true, or { maxDeg }) merges flat faces afterwards, as
 * mergeFlatFaces does, but only in regions the cut touched. Where the cut would leave a wall or a gap under 3 mm, the
 * cutter is moved by up to 8 mm, never through a wall. The notes give the seams, another side of the part that a pocket or
 * subtract opens and probably shouldn't, how far the cutter was moved, its corners moved onto the surface, the T-junctions repaired, the seam points moved, the thin faces kept,
 * the points the merge dropped and the cutter deleted. Refused, changing nothing, for a part that isn't a face-list or state-mesh
 * part, a cutter that misses the part (but in a union, where the two are put in one part and the note says they
 * don't touch) or covers it, would leave a hidden cavity, or would leave a sliver or a wall under
 * 3 mm thick that no such move clears (each naming the place), and past Drydock's safety limit on triangles.
 */
export function cutPart(id: number, cutter: CutterSpec, opts: CutOptions): Edit {
  return edit('cutPart', id, cutter, opts);
}

/**
 * Edit addPlates(host, plates, { into?, group?, faceAttributes?, state? }?): adds raised plates on face-list or state-mesh part `host`,
 * each a closed shell of its own as plateFaces builds it, all in one new Hull part (in `group`) or after the faces of
 * face-list or state-mesh part `into`. One undo step. The plates' faces take the attributes of the host face under each, with
 * `faceAttributes` (a setFaceAttributes patch) over them. At most 500 plates; their triangles are counted before any
 * face is built, against Drydock's safety limit. The notes say how many plates were added, how many plate
 * edge points were moved onto a host corner or edge (each within 3 mm), and the thin faces kept. Refused, changing
 * nothing and naming the plate (plates[i]) and the place, for an outline that goes off the host or covers two of its
 * surfaces, a top that would vanish, a host too thin for the sink, and a part that isn't a face-list or state-mesh part.
 */
export function addPlates(host: number, plates: readonly PlateSpec[], opts?: PlatesOptions): Edit {
  return edit('addPlates', host, plates, opts);
}

/**
 * Edit loopCut(id, edge, { count?, at?, state? }?): cuts loops round face-list or state-mesh part `id`'s ring of four-sided faces through
 * `edge`, as loopCutFaces does: `count` evenly spaced loops (1 by default, at most 64), or one at fraction `at` of each
 * crossed edge from the edge's `a` end (with { near }, from its end nearer the point). One undo step. The note gives the loops cut, the quads crossed, and whether
 * the ring closed or where it ended. The ring ends at an open edge, and at a triangle or a face with more than four
 * sides, which gets the loops' points on that side and stays one face. Refused, changing nothing and naming the place,
 * where no four-sided face lies on either side of the edge, where the ring comes to an edge of three faces or more or passes
 * beside one (elsewhere on the part they don't matter), at an edge the part lacks (naming the nearest), at a part that isn't
 * a face-list or state-mesh part, and past Drydock's safety limit on triangles.
 */
export function loopCut(id: number, edge: EdgeRef, opts?: LoopCutOptions): Edit {
  return edit('loopCut', id, edge, opts);
}

/**
 * Edit pushPull(id, region, { distance, direction?, walls?, segment?, state? }): moves the faces of face-list or state-mesh part `id` that `region`
 * picks ({ faces }, { seed, maxAngleDeg? }, { box } or { like, by }), as pushPullFaces does, and grows walls from the region's edge
 * to its moved copy: `distance` feet, positive outward, each face square to itself by default or all along one world
 * direction. Where a wall would lie in the plane of the face beside it, that face slides and stretches instead (a box
 * top pushed down makes the box shorter, with no walls); with `segment` true it does so only where that face lies ahead of the move,
 * and a face that runs straight on behind it stays as it was, with a wall after it (a box top pulled up gets four new sides); an edge on the part's open rim gets no wall and moves with the
 * region, unless `segment` is true and it goes outward. One undo step. The note gives the faces moved and which way (in or out along their normals, or the way they
 * went along a direction), the walls added and the faces beside the region that slid instead. Refused, changing
 * nothing and naming the place, where the move would fold or flatten a face, make a sliver, run into the
 * rest of the part, or run along the region's edge (with the longest move that passes, where there is one); at a
 * T-junction on the region's edge (cut a loop there first); at an edge of three faces or more on or beside the faces it
 * changes, those that slide too (elsewhere on the part they don't matter); at a part that isn't a face-list or state-mesh part; and past
 * Drydock's safety limit on triangles. Known limits, refused with a true message: a cylinder's side pushed along the
 * line of its end cap's fan passes only to about half the diameter, and a pocket in a small round cap with no centre
 * corner may pass only for short distances.
 */
export function pushPull(id: number, region: FaceSelector, opts: PushPullOptions): Edit {
  return edit('pushPull', id, region, opts);
}

/**
 * Edit inset(id, region, { width, mode?, state? }): insets the faces of face-list or state-mesh part `id` that `region` picks ({ faces },
 * { seed, maxAngleDeg? }, { box } or { like, by }), as insetFaces does: a border `width` feet wide grown inward from the region's
 * edge ('region', the default; a ring-shaped region gets one round its hole too) or from each face's own edge
 * ('each'), lying on the surface the faces already make, so the shape doesn't change and textures run on. One undo
 * step. The note gives the faces inset, the width and the ring faces added. Refused, changing nothing and naming the
 * place: a width that would turn over or fold a face, put a new point on another or make two borders cross (with the
 * widest that fits, built before it is named); a border under 3 mm wide (with a width that builds); a corner too sharp
 * for an even border; a T-junction on the region's edge (cut a loop there first); an edge of three faces or more on or beside
 * the faces picked (elsewhere on the part they don't matter); the whole part in 'region' mode; a
 * part that isn't a face-list or state-mesh part; and past Drydock's safety limit on triangles.
 */
export function inset(id: number, region: FaceSelector, opts: InsetOptions): Edit {
  return edit('inset', id, region, opts);
}

/**
 * Edit subdivideParts(ids, { levels?, mode?, creaseDeg?, creases?, maxTriangles?, state? }?): subdivides face-list or state-mesh parts
 * `ids`, as subdivideFaces does, in one undo step. Each level splits every four-sided face into four and every triangle
 * into three four-sided faces. In 'smooth' mode (the default) the points move toward their neighbours (Catmull-Clark),
 * so the shape rounds off and shrinks toward the old faces: a box with no sharp edge becomes a rounded lump inside it.
 * Edges bent more than `creaseDeg` (40 degrees by default), edges named in `creases` and open edges stay sharp: a
 * corner where three sharp edges meet stays put, one on two slides along them, and where a sharp edge ends among
 * smooth ones it fades out over the next faces. An open sheet's corner with only one face stays put. In 'flat' mode no
 * point moves, so the shape stays exactly as it was with more faces to edit, and so does its lighting: each new corner
 * takes its normal from the old face's corners, so a part lit flat stays flat and one lit smooth stays smooth. New faces
 * that the game takes as flat are kept as four-sided faces, the rest stored as two triangles. In smooth mode normals are
 * smoothed at `creaseDeg`, and every sharp edge (by its bend, named in `creases`, or open) is lit sharp too. With
 * several parts, a crease given by its two corners goes to the parts that have that edge, and one given { near } a
 * point to the part with the nearest edge. The triangles of all the parts are counted together before anything is
 * built, against `maxTriangles` and, with the rest of the design, against Drydock's safety limit; a
 * refusal says what works instead (fewer levels, a higher maxTriangles, how many triangles to remove elsewhere, one
 * part on its own, or splitting a part too big for one level). The note gives the triangles before and after and the
 * share of the game's memory limit the design then uses, the same figure as the design check's. Refused, changing
 * nothing, at a part that isn't a face-list or state-mesh part, at an edge on three faces, in smooth mode at two solids touching
 * only at a corner, and at a crease no part has.
 */
export function subdivideParts(ids: readonly number[], opts?: SubdivideOptions): Edit {
  return edit('subdivideParts', ids, opts);
}

/**
 * Edit bevelEdges(id, edges, { width, segments?, profile?, state? }): bevels the edges of face-list or state-mesh part `id` that `edges`
 * picks ({ edges: [...] } by name, or { sharperThanDeg, within? } by angle), as bevelFaces does, in one undo step. Each
 * edge between two faces that bend gets a strip from `width` feet on its one side to `width` feet on the other, measured
 * over the surface: round (the default, in `segments` steps, by default enough that each turns at most 20 degrees; lit
 * smooth into its faces) or a chamfer (one flat band). Edges in line go on as one strip, and a corner of any number of
 * edges is closed: rounded, else domed, else flat. Faces the bevel doesn't reach are kept as they were, and paint and
 * textures run on over it. A closed part stays closed, and an open one is beveled up to its rim.
 *
 * Where a place has no room for the width, the strip is narrower there alone and wide again after it; an edge between two
 * narrow corners runs evenly from the one width to the other. Under a twentieth of the width, or 3 mm, there is no strip,
 * and the edge stays sharp there. A strip that stops where its edge goes on, or before an edge of three faces, runs out to
 * a point over about twice its width.
 *
 * The note gives the edges beveled, the profile, width and segments, and the triangles added. It names, each with a place,
 * edges that are nowhere as wide as asked for with their narrowest width, the narrowest spot of the others and how many
 * there are, corners closed flat that were to be round, and what stays sharp ("left crisp"), with the reason.
 *
 * Refused, changing nothing: where none of the edges can be beveled, naming the reason (an open rim, faces bent less than
 * 1 degree) or the widest that fits; at a selector that picks no edge; at a part that isn't a face-list or state-mesh part; and past
 * Drydock's safety limit on triangles.
 *
 * A body bevels its own lines, by the same arguments: one width for all of them, and refused where that doesn't fit, with
 * the widest that does.
 */
export function bevelEdges(id: number, edges: EdgeSelector, opts: BevelOptions): Edit {
  return edit('bevelEdges', id, edges, opts);
}

/**
 * Edit filletParts(a, b, { radius, segments?, paint?, state? }): fillets the join of face-list or state-mesh parts `a` and `b` with a rolling ball
 * of `radius` feet, as filletFaces does, in one undo step: part `a` takes the result and part `b` is deleted. A round
 * strip is built between the two shells where they meet, each shell trimmed back to it, and lit smooth into both;
 * `segments` (1 to 64) is the steps across a section, by default enough that each turns at most 20 degrees. By default
 * the strip takes part `a`'s paint; `paint` 'b' takes part `b`'s, and 'split' meets in the middle, each part's paint on
 * its own half. Paint is taken along the join from the faces beside the strip, so a part of several paints carries
 * them into it. Each call
 * fillets one pair. To fillet more than one join, fillet them in turn, the second on the result of the first: for
 * three parts joined in a chain, fillet the middle one to the base first, then the end one to the result. Filleting over the strip of an
 * earlier fillet isn't detected yet, so fillet the joins of a part before adding parts whose fillets would reach it.
 * The triangles the result will hold are counted before the strip is built, from the seams' length and the segments,
 * with the rest of the design, against Drydock's safety limit, and again from the faces built. Where a corner of the seam can't be rounded cleanly it is cut square, built
 * not refused, and the notes say where, how far off a round fillet it is, and what would round it. Refused, changing
 * nothing and naming the part or the place, for the same part twice, for a part that isn't a face-list or state-mesh part, for
 * parts that don't meet, for a radius too large for the bend or too near a face's corner (with a radius that builds,
 * found by building it, or what to move; where none builds, the strip narrows to nothing there and the note says where),
 * and past Drydock's safety limit on triangles.
 */
export function filletParts(a: number, b: number, opts: FilletOptions): Edit {
  return edit('filletParts', a, b, opts);
}

/**
 * Edit bridge(id, endA, endB, { segments?, curve?, strength?, twist?, faceAttributes? }?): joins two ends with a tube,
 * as bridgeFaces does, in one undo step. Each end is faces of a part ({ region }, a FaceSelector: removed, and their
 * edge, which must go round once, is the loop) or an opening ({ opening }, an edge of an open loop). `endA` is on face-list
 * or state-mesh part `id`; `endB` is on `id` too, or on the Hull or Mesh part its `part` names, whose faces then join `id`'s
 * and which is deleted. The ends must face each other. Loops of the same point count are paired point to point, the
 * start matched by least squares; where the counts differ the larger loop keeps every point, the smaller is
 * resampled by arc length for the rails and then zipped to the next ring (or straight onto the larger loop with one
 * segment). Rails are straight, or with curve 'smooth' leave each end along its own way out (handles `strength` x the
 * ends' distance / 3). The notes give the tube's faces and any end that was zipped. Refused, changing nothing and
 * naming the place: endA on another part, an end that isn't one loop, ends that don't face each other, a tube that folds
 * over, runs into a part or into itself, or is thinner than 3 mm (with a twist, strength or move that builds, found by
 * building it), a part that isn't a face-list or state-mesh part, and past Drydock's safety limit on triangles.
 */
export function bridge(id: number, endA: BridgeEnd, endB: BridgeEnd, opts?: BridgeOptions): Edit {
  return edit('bridge', id, endA, endB, opts);
}

/**
 * Edit deformPart(id, deform, range): tapers, twists or bends face-list or state-mesh part `id` over `range`, as deformFaces does,
 * in one undo step. Before `from` nothing moves; between `from` and `to` the deformation grows; past `to` a taper keeps
 * its scale, a twist its full turn, and a bend carries the part rigidly on the arc's end. Normals turn with the surface.
 * The notes give the quads that bent out of flat (now two triangles), the corner normals pulled in to within 89 degrees
 * of their triangles, and edges that turn more than 20 degrees with no point between ("loop cut first"). Refused,
 * changing nothing and naming the place: a part that isn't a face-list or state-mesh part; a taper to 0 or below, a bend over 360
 * degrees or toward the axis; a bend tighter than the part is thick; the part running into itself, turning a shell
 * inside out, or left with a fault it didn't have (with a scale nearer 1 or a smaller angle that builds, found by
 * building it); and past Drydock's safety limit on triangles.
 */
export function deformPart(id: number, deform: DeformSpec, range: DeformRange): Edit {
  return edit('deformPart', id, deform, range);
}

/**
 * Edit decimateParts(ids, { target, maxErrorFt?, creaseDeg?, locked?, keepJoins? }): fewer triangles for nearly the
 * same shape on face-list or state-mesh parts `ids`, in one undo step, as decimateFaces does each. Points merge into their
 * neighbours and none moves, so every corner left (position, UV, normal, glow) is one the part had. Flat areas and
 * straight runs go first, at no cost; curved areas go while every point taken out stays within the bound (1 cm unless
 * maxErrorFt says otherwise) of the surface left. Open rims and creases only shorten along themselves within the
 * bound, UV seams, colour lines and hard lines in the shading within 1 cm at most, and corners where such lines meet
 * stay. One queue runs across all the parts, so a flat part gives up more than a curved one toward a triangles total;
 * each part is collapsed on its own. keepJoins (the default) keeps every point that lies on another Hull or Mesh part
 * (within 3 mm, so a hairline gap counts), and every corner of each face another such part's corner stands on, so
 * parts that meet edge to edge still do and a fin stays on its hull. The notes give the triangles before and after for
 * each part, how far its surface moved in cm, why it stopped short of the target, the join points kept or lost, and a
 * part that hardly changed, with why: its faces don't share UVs (stock shapes give each face its own UV tile; lay its
 * UVs with autoUV first, then decimate) or it is shaded flat. Refused, changing
 * nothing: a part that isn't a face-list or state-mesh part, a triangles target the parts already meet, and options it can't use.
 */
export function decimateParts(ids: readonly number[], opts: DecimatePartsOptions): Edit {
  return edit('decimateParts', ids, opts);
}

/**
 * Edit shellPart(id, { thickness, side?, rim?, state? }): gives face-list or state-mesh part `id`, an open surface, an even thickness, in
 * one undo step, as shellFaces does. Each face gets the thickness square to itself (a crease corner moves up to 4
 * times as far). With side 'in' (the default) the faces stay as they are and a copy goes behind them; 'out' puts the
 * copy in front and turns the faces themselves to face in; 'both' moves each side half the thickness. A rim joins each
 * open edge to its copy, one ring round each open loop, lit flat or (rim 'smooth') smooth round the loop, its UVs laid
 * by length along the loop and across. The note gives the thickness, the side and the rims. Refused, changing nothing
 * and naming the place: a part that isn't a face-list or state-mesh part; a shell under 3.1 mm (its rims would be slivers); a
 * closed solid (shell is for open surfaces); faces wound opposite ways; an edge on three faces; a surface that already
 * crosses itself; a crease too sharp to offset; a shell thicker than the surface's curve allows, than faces beside a
 * crease or a thin triangle can take, narrowing faces to a sliver, or running into another part of the surface (each
 * naming that cause, and a thinner shell that builds where one does, found by building it); and past
 * Drydock's safety limit on triangles.
 */
export function shellPart(id: number, opts: ShellOptions): Edit {
  return edit('shellPart', id, opts);
}

/**
 * Edit moveElements(id, elements, matrix, { clip?, uv?, falloff? }?): moves the points `elements` names (MeshElements: points,
 * edges or faces) in face-list or state-mesh part `id` by `matrix` (affine, as transformParts takes it; build it about the pivot,
 * and a scale of 0 along an axis flattens). One undo step. Every corner round a moved point is relit, following the
 * smoothing the part already has. A point that lands within FUZZ of another is merged into it, and triangles left with
 * two corners on one point are dropped; a quad bent out of flat is stored as two triangles; a triangle turned over is
 * kept. A face of five corners or more folds when one of them leaves its plane by more than 0.001 ft: along the line
 * between the corners beside those that moved, each flat side then a face of its own. With clip, a point on a plane stays on it and slides in it. With uv 'correct', each moved corner reads its UV
 * and trailer from the old surface of its own UV island where it lands (the move's part along the surface's normal
 * doesn't count); a point whose landing place is off that surface, or whose way there crosses a sharp edge, keeps its
 * UVs. With falloff, every point within its reach takes a share of the move, less the farther away it is (Falloff). The notes
 * give the points moved and those that took a share, then any merged, quads bent, triangles turned over, points that left their
 * surface, and points kept back by a sharp edge. Refused, changing nothing: a part
 * that isn't a face-list or state-mesh part, a matrix that isn't affine or finite, the elements as checkElements and
 * resolvePoints refuse them, a clip plane with a twin, a uv other than 'keep' or 'correct', a falloff without a reach, and a triangle left with
 * no area that no merge dropped (naming where).
 */
export function moveElements(id: number, elements: MeshElements, matrix: Mat4, opts?: MoveElementsOptions): Edit {
  return edit('moveElements', id, elements, matrix, opts);
}

/**
 * Edit mergePoints(id, elements, { at, state? }): merges the points `elements` names (MeshElements) in face-list or state-mesh part `id`
 * into one, as Blender's Merge: at 'centre', all at their mean; at 'first' or 'last', all at the first or last point
 * given (elements must be { points }, in the order picked); at 'collapse', each group of named points joined by edges
 * of the part at its own mean. One undo step. Triangles left with two corners on one point are dropped, two triangles
 * brought onto the same points with the same winding keep one and with opposite windings both go, a quad that lost a
 * corner becomes a tri face, and every corner round a merged point is relit (an edge the merge bends past 40 degrees
 * is creased). Notes: `merged <n> points into <k>` and `removed <t> triangles`. Refused, changing nothing: a part that
 * isn't a face-list or state-mesh part, elements as checkElements and resolvePoints refuse them, first or last without { points },
 * fewer than two points (or no connected group of two, for collapse), a triangle left with no area, and a merge that
 * would leave the part with no faces.
 */
export function mergePoints(id: number, elements: MeshElements, opts: {
    readonly at: MergeAt;
    readonly state?: number;
}): Edit {
  return edit('mergePoints', id, elements, opts);
}

/**
 * Edit mergeByDistance(id, { distanceFt, elements?, state? }): merges the points of face-list or state-mesh part `id` (or those `elements`
 * names) that lie closer than distanceFt (more than FUZZ, at most 1 ft) to a lower-numbered point into it, which keeps
 * its place (Blender's Merge by Distance; clusters don't chain). Triangles are dropped and relit as mergePoints does.
 * When no two points are that close, the design is given back as it was, with the note `no points were closer than
 * <d>`, and no undo step. Refused, changing nothing: a distance out of range (named in mm and ft), elements as
 * checkElements and resolvePoints refuse them, and a merge that would leave the part with no faces.
 */
export function mergeByDistance(id: number, opts: {
    readonly distanceFt: number;
    readonly elements?: MeshElements;
    readonly state?: number;
}): Edit {
  return edit('mergeByDistance', id, opts);
}

/**
 * Edit dissolve(id, elements, opts?): dissolves the points, edges or faces `elements` names (MeshElements; what is dissolved
 * follows its form) in face-list or state-mesh part `id`, as Blender's Dissolve Vertices, Dissolve Edges and Dissolve Faces. The
 * faces round them become one region, triangulated again keeping its outline point for point (Drydock stores
 * triangles and quads only, so a region with four corners making a good quad is one quad face). Points: each is taken
 * out of every face outline it is on (inside the surface the faces round it join; on an open edge its two open-edge
 * neighbours are joined; a point with two edges on one line just leaves both faces). Edges: the faces on both sides
 * join (a pair of tri faces shown as one quad joins whole), and every end left with exactly two edges is taken out
 * too, at any angle, as Blender's Dissolve Vertices option does: dissolving a loop of edges gives quads, and the
 * surface moves slightly where the loop bent. Faces: each connected group becomes one region; its inner points go. The new
 * faces take the region's first face's attributes, each outline corner keeps its UV, and every corner round each
 * region is relit. One undo step. Note: `dissolved <n> points|edges|faces; <k> regions triangulated again`. Refused,
 * changing nothing: a part that isn't a face-list or state-mesh part, elements as checkElements and resolvePoints refuse them, an
 * open edge, a group of faces round a hole, a region bent by more than 5 degrees with more than four outline corners
 * (naming the bend), and a fold: a new triangle facing more than 90 degrees away from its region, or an outline the
 * points taken out turn inside out.
 */
export function dissolve(id: number, elements: MeshElements, opts?: {
    readonly state?: number;
}): Edit {
  return edit('dissolve', id, elements, opts);
}

/**
 * Edit deleteElements(id, elements, opts?): deletes the points, edges or faces `elements` names (MeshElements) of face-list or state-mesh
 * part `id`, as Blender's Delete Vertices, Edges and Faces. Points: every face using a named point goes; edges: every
 * face using a named edge goes; faces: those faces go. A face always goes whole: a joined one by the number of any of its
 * stored faces, and a tri face shown with another as one quad together with it. No corner moves; the corners
 * round the hole are relit (relightAround), and the other faces keep their bytes. One undo step. Note:
 * `deleted <n> faces`. Refused, changing nothing: a part that isn't a face-list or state-mesh part, elements as checkElements,
 * resolvePoints and resolveFaces refuse them, and a delete that would take every face of the part ("...would delete
 * every face of part 4; delete the part instead (deletePart)").
 */
export function deleteElements(id: number, elements: MeshElements, opts?: {
    readonly state?: number;
}): Edit {
  return edit('deleteElements', id, elements, opts);
}

/**
 * Edit extrudeEdges(id, elements, { offset, state? }): extrudes edges of face-list or state-mesh part `id`, as Blender's Extrude Edges, in
 * one undo step "Extrude". The edges are `elements`' edges, or with points the edges whose ends are both picked (a quad's
 * diagonal is no edge, so it is never extruded); faces are refused (E on faces is Push-pull). Each edge (a, b) grows the
 * quad a, b, b + offset, a + offset; edges sharing a point share its new point, so a chain grows one strip. An open
 * edge's quad is wound to continue its face (the shared edge runs the other way round in it), so the strip shows the
 * same side; an edge with two faces grows a fin wound as for its first face in stored order, with EXTRUDE_FIN_NOTE. A
 * new face takes the attributes of the face its edge came from, and its new corners their edge corners' UVs; the
 * corners round the edges are relit (relightAround), and faces away from them keep their
 * bytes. Notes: `extruded <n> edges of part <id> into <n> faces`, then EXTRUDE_FIN_NOTE for a fin. Refused, changing
 * nothing: a part that isn't Hull or Mesh, faces, no edge between the picked points, an edge the part lacks (naming
 * the nearest), an offset shorter than 3.1 mm or whose part square to any edge is (that face would have no area), and
 * past Drydock's safety limit on triangles.
 */
export function extrudeEdges(id: number, elements: MeshElements, opts: {
    readonly offset: Vec3;
    readonly state?: number;
}): Edit {
  return edit('extrudeEdges', id, elements, opts);
}

/**
 * Edit joinFaces(id, faces, opts?): makes the faces `faces` names (a FaceSelector) in face-list or state-mesh part `id` one face, which every
 * pick and tool then takes whole. A number names the whole face its stored face belongs to. No triangle, point or UV changes,
 * and the game's part of the file saves the same bytes: which faces are one is kept in the companion. One undo step. Refused,
 * changing nothing: a part that isn't a face-list or state-mesh part, fewer than two faces, faces that don't touch, that differ in
 * paint, texture or a setting, or that don't lie in one plane within 0.001 ft (with how far off, and where). On a part with
 * live symmetry the faces that mirror these are joined alike; name a face with its own mirror image, and the two become one
 * face over the plane where they touch.
 */
export function joinFaces(id: number, faces: FaceSelector, opts?: {
    readonly state?: number;
}): Edit {
  return edit('joinFaces', id, faces, opts);
}

/** Edit joinFlatFaces(ids, opts?): joinFaces for every flat area of one look on face-list or state-mesh parts `ids`, in one undo step. */
export function joinFlatFaces(ids: readonly number[], opts?: {
    readonly state?: number;
}): Edit {
  return edit('joinFlatFaces', ids, opts);
}

/**
 * Edit slideElements(id, elements, { factor, side?, even?, flip?, clamp?, clip?, state? }): slides points along an edge, or edges
 * along the faces beside them, on face-list or state-mesh part `id`, as Blender's Slide Vertices and Edge Slide. Each point has a
 * straight rail, or an edge's two, from where it is (`draw.slide` gives them), and goes `factor` of the way. The texture
 * stays in place, always. The rest is as in moveElements: points that meet merge, faces fold, corners are relit. Refused,
 * changing nothing: faces, a point with no edge, an edge of three faces or between two that face opposite ways, and picked
 * edges that fork, each with its place.
 */
export function slideElements(id: number, elements: MeshElements, opts: SlideOptions): Edit {
  return edit('slideElements', id, elements, opts);
}

/**
 * Edit knifeCut(id, { lines }): cuts lines into the faces of face-list or state-mesh part `id`, as Blender's Knife without Cut Through.
 * Between two of its points a line follows the surface seen from its `eye`, or `along` its direction. Nothing moves: faces
 * are parted, and each piece keeps what its face had. A loose end inside a face parts nothing and is left off, with a note.
 * Refused, changing nothing: a point more than 3 mm off the part, a line that leaves the surface seen or crosses an edge of
 * three faces (one that starts on that edge may go on from it), lines so close that they leave a sliver, each with its place,
 * and lines that part no face.
 */
export function knifeCut(id: number, cut: KnifeCut): Edit {
  return edit('knifeCut', id, cut);
}

/**
 * Edit conformToSurface(part, target, opts?): conforms part `part` (or its selected `opts.faces`) onto `target`'s
 * surface, with optional standoff `offset`, `thickness`, projection `direction`, and `maxDistance`.
 */
export function conformToSurface(part: number, target: number, opts?: ConformOptions): Edit {
  return edit('conformToSurface', part, target, opts);
}

/**
 * Edit makeWindowFromPart(part, opts?): converts Hull or Mesh part `part` into a 3D Window part, optionally tied to
 * `opts.room`, with `opts.opacity`, `opts.cutHull`, and `opts.keepSource`.
 */
export function makeWindowFromPart(part: number, opts?: MakeWindowOptions): Edit {
  return edit('makeWindowFromPart', part, opts);
}

/**
 * Edit setCanopyWindow(part, opts): updates an existing 3D Window / canopy part's hull-cutting toggle (`opts.cutHull`),
 * glass opacity (`opts.opacity`), and/or room group (`opts.room`, or `null` to clear the group).
 */
export function setCanopyWindow(part: number, opts: SetCanopyWindowOptions): Edit {
  return edit('setCanopyWindow', part, opts);
}

/**
 * Edit wrapHull(rooms?, opts?): wraps all (or selected) rooms in a new closed, editable `Drawing::Form` Hull part
 * with outward wall clearance (`opts.paddingFt`), cross-section count (`opts.sections`), flat color (`opts.flatColor`),
 * and optional part display name (`opts.name`).
 */
export function wrapHull(rooms?: readonly RoomRef[], opts?: WrapHullOptions): Edit {
  return edit('wrapHull', rooms, opts);
}

/** Edit setPrimitive(part, primitive): rebuilds a parametric Added primitive's net in place while preserving its frame and steps. */
export function setPrimitive(part: number, primitive: BodyPrimitive): Edit {
  return edit('setPrimitive', part, primitive);
}

/** Edit convertToForm(part, opts?): converts a parametric primitive or single-loop Mesh/Body into an editable sectioned FormDrawing. */
export function convertToForm(part: number, opts?: ConvertToFormOptions): Edit {
  return edit('convertToForm', part, opts);
}

/**
 * Edit joinParts(into, ids): joins the face-list or state-mesh parts `ids` into part `into` (it may be listed too), as Blender's
 * Join into the active object, in one undo step "Join". The other parts' faces, in the order given, are added after
 * `into`'s own, every byte kept, and those parts go as deletePart takes a part (bay and FTL entries removed), except that
 * a setting naming a part joined away is set to `into` (a window or decal stays tied to the hull it sat on), and one that
 * would then name `into` itself is cleared. `into` keeps its header, version, group, settings and suffix. The names of
 * the parts joined away go; their hidden faces stay hidden in `into`. Notes: HULL_VOLUME_NOTE when faces of two or more
 * parts end in a Hull part or a Hull part goes into a Mesh part; a join whose kinds differ says the faces now block
 * walking (into a Hull) or no longer do (into a Mesh). Refused, changing nothing: `into` not held, no other part, a part
 * that isn't Hull or Mesh (naming it and its kind), and a linked copy ("part 7 is a linked copy; Unlink it before
 * joining") or a part with live symmetry ("turn Symmetry off on part 3 before joining into it") among them. handEdits
 * never wraps it, so that refusal is what the caller hears.
 */
export function joinParts(into: number, ids: readonly number[]): Edit {
  return edit('joinParts', into, ids);
}

/**
 * Edit separateParts(id, how): separates faces of face-list or state-mesh part `id` into new parts, as Blender's Separate, in one
 * undo step "Separate". `{ elements }`: points take the faces whose corners are all picked, edges the faces whose edges
 * are all picked, faces the faces; they become one new part. `{ loose: true }`: the first loose piece stays and each
 * other piece becomes a part; one piece is no change, with a note. Each new part copies the source (version, header,
 * group, settings and suffix, part references included) under the lowest free ids and holds its faces byte for byte;
 * separated faces from a state-mesh part become new Mesh parts.
 * Hidden faces go with the faces they match. A Hull source gives HULL_VOLUME_NOTE. Refused, changing nothing: a part
 * that isn't a face-list or state-mesh part, elements that take no face or every face, a linked copy, and a part with live symmetry on.
 */
export function separateParts(id: number, how: SeparateHow): Edit {
  return edit('separateParts', id, how);
}

/**
 * Edit symmetrizePart(id, { axis?, at?, keep?, twin? }): makes face-list or state-mesh part `id` symmetric about the plane `axis`
 * = `at` (x = 0 by default), in one undo step. Without `twin` the part is rebuilt from one half, as symmetrizeFaces
 * does: the `keep` side (+x by default) kept, split along the plane where the part crosses it, and mirrored onto the
 * other side; corners within 3 mm of the plane are moved onto it, so the two halves share every seam point exactly;
 * faces on the far side and faces lying in the plane are dropped; the seam is lit smooth where the halves meet at less
 * than 40 degrees, and a sharper seam (a keel) keeps its lighting. The mirrored half carries the same UVs, so a texture
 * shows mirrored there (lettering reads backwards). With `twin` the part must lie wholly on one side of the plane, and
 * its mirror image becomes the twin: 'new' adds it as a copy of the part (its type, group and settings) under the next
 * free id, as the game's Symmetrical Copy adds one, and a part id gives that face-list or state-mesh part the mirror in place of
 * its own faces. Mirrored normals are reflections of the originals. The notes give the faces dropped, the seam points,
 * the corners snapped, and the twin's id. Refused, changing nothing and naming the place: a part that isn't a face-list or
 * state-mesh part, nothing on the kept side, a twin for a part that crosses the plane, a snap that would turn a face over or
 * leave a sliver, and past Drydock's safety limit on triangles.
 */
export function symmetrizePart(id: number, sym: SymmetrySpec): Edit {
  return edit('symmetrizePart', id, sym);
}

/**
 * Edit arrayPart(id, spec, { into? }?): copies part `id` along a line or round an axis (see ArraySpec), in one undo step.
 * With `into` 'parts' (the default) it adds count - 1 parts, each a copy of the part moved to its place under the lowest
 * free id, as the game's Paste At and Paste Radial add parts: their group kept, settings that name another part cleared;
 * any part that can be moved. With 'same' the part must be a face-list or state-mesh part and its faces are replaced by all the
 * copies' (array or radialArray). Refused, changing nothing and naming the place: a part that can't be moved or, for
 * 'same', isn't a face-list or state-mesh part; copies that meet in 'same' mode (touching counts) or come within 3.1 mm of each other, naming the two copies and a
 * point; more parts than the game numbers; and past Drydock's safety limit on triangles, counted before copying.
 * The notes give the new part ids, or the triangles added.
 */
export function arrayPart(id: number, spec: ArraySpec, opts?: {
    readonly into?: 'parts' | 'same';
    readonly linked?: boolean;
    readonly state?: number;
}): Edit {
  return edit('arrayPart', id, spec, opts);
}

/**
 * Edit withSymmetry(links, edits): runs the list of edits as one undo step, then rebuilds each linked part so its
 * mirrored half follows the half the edits changed: without a twin, the part is made whole from its `keep` side as
 * symmetrizePart does (+x kept by default); with a numbered `twin`, that part becomes the mirror image of the edited
 * part, which must lie on one side of the plane. The far half is always rebuilt from the kept half, so its face order
 * changes and a face selector by number must be read again afterwards; its UVs, paint and glow always come from the
 * kept half, mirrored. An edit whose work the rebuild would undo (one that changes only the far half, or only a twin)
 * is refused, naming the half and saying to edit the other or keep the other side, so no work is dropped without a word.
 * Far-half changes made alongside kept-half changes in the same list are rebuilt over. A far half that didn't match
 * the kept half before the edits (faces, paint or glow), or had UVs of its own, is rebuilt, and the notes say so. A
 * twist or a sideways bend gives the kept half as deformed, mirrored; edits that leave the part unable to be split
 * along its plane without a sliver (a small twist carries the centre line's corners a few millimetres off it) are
 * refused saying so, with another angle named when one was built. The
 * notes are the edits' own, then one for each link. Refused, changing nothing: an empty or non-list edits list, a part
 * linked twice, a twin that is the part itself or 'new', a nested withSymmetry (list every link in one), a part the
 * edits deleted, a link symmetrizePart would refuse, and past Drydock's safety limit on triangles. The edits'
 * shapes count against the call's budget.
 */
export function withSymmetry(links: readonly SymmetryLink[], edits: readonly Edit[]): Edit {
  return edit('withSymmetry', links, edits);
}

/**
 * Edit withLinked(groups, edits): runs the list of edits as one undo step, then gives every other member of each group
 * the shape a member was given: the first member, in the group's order, whose faces the edits changed (and that they
 * didn't move whole) is the source, and each other member gets its faces moved by M_other·M_source⁻¹, normals and
 * winding with them (a member placed by a mirror is turned the right way out). The notes name the copies changed.
 * With no groups the edits only count as one: what lies or stands on the parts they move follows once, after all of
 * them, and a part that one of them moves itself doesn't follow another as well.
 * Refused, changing nothing: a malformed group, a part in two groups, an empty edits list, a nested withLinked, a list
 * that moves a member whole and changes the shape its group shares, and past Drydock's safety limit on triangles.
 * handEdits makes this edit from the companion; there is no need to write one.
 */
export function withLinked(groups: readonly LinkGroup[], edits: readonly Edit[]): Edit {
  return edit('withLinked', groups, edits);
}

/**
 * Edit shadeFaces(id, elements, { how, state? }): shades the faces `elements` picks (a FaceSelector) of face-list or state-mesh part `id`
 * 'smooth' or 'flat', as Blender's Shade Smooth and Shade Flat. Normals alone change. Smooth joins the faces over the edges
 * between them, with no crease angle (smoothParts has one), but an edge between two faces that are smooth already is one
 * somebody marked, and stays sharp. Flat gives each triangle its own normal, and the smooth faces beside it no longer lean
 * towards it. An edge to a face that isn't picked keeps its look. One undo step; none when nothing changes, and a warning
 * says why. Refused, changing nothing: a part the hull tools don't take, and faces as resolveFaces refuses them.
 */
export function shadeFaces(id: number, elements: FaceSelector, opts: {
    readonly how: 'smooth' | 'flat';
    readonly state?: number;
}): Edit {
  return edit('shadeFaces', id, elements, opts);
}

/**
 * Edit markEdges(id, elements, { how, state? }): makes edges of face-list or state-mesh part `id` 'sharp' or 'smooth', as Blender's Mark
 * Sharp and Clear Sharp: the edges named, those between two points named, or all edges of the faces named. Normals alone
 * change, and they are the mark: later edits read it back, so the edge keeps it however far it is bent. The notes count the
 * edges now as asked, and warnings those where a mark can't be kept: between two faces in one plane, where the surface runs
 * on smoothly round both ends of the edge, with one face alone, and (smooth) where the faces turn too far to share a
 * normal. One undo step; none when nothing changes. Refused, changing nothing: a part the hull tools don't take, elements
 * as checkElements and resolvePoints refuse them, and points with no edge between them.
 */
export function markEdges(id: number, elements: MeshElements, opts: {
    readonly how: 'sharp' | 'smooth';
    readonly state?: number;
}): Edit {
  return edit('markEdges', id, elements, opts);
}

/** Edit changePartType(part, targetType, opts?): changes `part` to `targetType` in place (or adds a front quad when `opts.quadMode === 'addFront'`). */
export function changePartType(part: number, targetType: number | string, opts?: ChangePartTypeOptions): Edit {
  return edit('changePartType', part, targetType, opts);
}

/** Edit extractFaceToPart(part, faces, targetType, opts?): extracts `faces` from `part` into a new part of `targetType` (or converts in place when extracting all faces). */
export function extractFaceToPart(part: number, faces: readonly number[], targetType: number | string, opts?: ExtractFaceToPartOptions): Edit {
  return edit('extractFaceToPart', part, faces, targetType, opts);
}
