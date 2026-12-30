// SPDX-License-Identifier: MIT
// One tool per edit in the core api's registry (EDIT_OPS), made from the registry's plain-data signatures and the core's
// EDIT_DOCS (each edit's summary and the schemas of its structured arguments), and apply_edits to run several edits as
// one undo step. A tool call is one undo step; a refused edit leaves the design
// and its history as they were (Session.edit builds every edit's command before applying any).
import { DETAIL_WRITTEN } from '@drydock-soh/core-rs';
import { allocatedTotal, allocations, EDIT_DOCS, EDIT_OPS, EDIT_SIGNATURES, hullVolume, type ArgKind, type Design, type Edit, type EditOp } from '@drydock-soh/core/api';
import { AS_EDIT, coreEdit, coreName, scriptName, toolName } from '../names';
import type { Pair } from '../questions';
import type { Tried } from '../session';
import { ToolRefused, withoutExtensions, type JsonSchema, type ToolDef } from '../tool';
import { wholeEdits } from './faces';
import { GEAR_EDIT_TEXTS } from './gear';
import { withLoftPreview } from './loft-preview';
import { claudeWords, SENDS } from './room-tool';
import { SHEET_FORMS, SHEET_TOOL_OPS } from './sheets';
import { afterRoom, withOffers } from '../make-room';
import { needsSources } from '../surface-sources';
import { needsTrial, triedEdits, type NamedEdit } from '../tried-edits';

/**
 * The JSON schema of each kind of edit argument; the one place that says what a kind looks like to the caller. The
 * structured kinds (part, object, any) are only a fallback: the core's EDIT_DOCS gives every such argument its own.
 */
const KIND_SCHEMA: Readonly<Record<ArgKind, JsonSchema>> = Object.freeze({
  part: { type: 'object', description: 'a whole part as data: its header, type and faces, as a part from the design reads' },
  id: { type: 'integer', minimum: 0, description: 'a part id, as the design lists it' },
  ids: { type: 'array', items: { type: 'integer', minimum: 0 }, description: 'a list of part ids, e.g. [12, 14]' },
  matrix: {
    type: 'array',
    items: { type: 'number' },
    minItems: 16,
    maxItems: 16,
    description: 'a transform: 16 numbers, a 4x4 matrix row by row',
  },
  faces: { type: 'array', items: { type: 'object' }, description: 'a list of faces, each with its triangles' },
  object: { type: 'object', description: 'an object of named values; the edit says which names it reads' },
  whole: { type: 'integer', minimum: 0, description: 'a whole number' },
  number: { type: 'number', description: 'a number' },
  text: { type: 'string', description: 'text' },
  typeName: { anyOf: [{ type: 'string' }, { type: 'integer' }], description: "a part type, by number (72) or by name ('RoomVoid')" },
  faceIndices: {
    anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
    description: "'all', or face numbers (list_faces); a number takes the whole face",
  },
  any: { description: 'any data; the edit says what it reads' },
});

/** The edits Claude is told of: all but the detail tools that are off (core-rs/src/api/detail-docs.ts). */
const TOLD_OPS: readonly EditOp[] = Object.freeze(EDIT_OPS.filter((op) => (DETAIL_WRITTEN as Readonly<Partial<Record<EditOp, boolean>>>)[op] !== false));

/**
 * What tool_help says of an edit beyond its inputs: a call as it is meant, and what a caller gets wrong. The refusals name the
 * place themselves; here is only what keeps one from meeting them.
 */
const EDIT_MORE: Readonly<Partial<Record<EditOp, string>>> = Object.freeze({
  moveElements:
    'A soft bulge, 1 ft up in the middle and nothing 5 ft away: { "id": 1, "elements": { "points": [[0, 20, 8]] }, "matrix": [1,0,0,0, 0,1,0,0, 0,0,1,1, 0,0,0,1], "opts": { "falloff": { "reach": 5 } } }. ' +
    'Only points that are there can follow, so cut loops or subdivide first where there are few. A turn is shared by its angle, the shorter way round.\nMoves points, edges or faces of a Hull or Mesh part by a transform and relights round them; clip keeps points on a plane; uv: correct keeps the texture still; falloff takes the points around along (proportional editing).',
  slideElements:
    'The loop at y 5 round a box 4 ft wide and 3 ft high, moved halfway to the next loop toward the bow: { "id": 1, "elements": { "edges": [{ "a": [0, 5, 0], "b": [4, 5, 0] }, { "a": [4, 5, 0], "b": [4, 5, 3] }, { "a": [4, 5, 3], "b": [0, 5, 3] }, { "a": [0, 5, 3], "b": [0, 5, 0] }] }, "opts": { "factor": 0.5, "side": [0, 1, 0] } }. ' +
    'Name every edge of the loop: only the edges named slide. At factor 1 the points merge with those they reach. ' +
    'Refused: faces (give their edges), edges that fork, an edge of three faces or more, and the line across a four-sided face.\nSlides points along an edge, or edges along the faces beside them, on a Hull or Mesh part. The texture stays in place. Use it to shift a loop without changing the shape of flat sides.\nopts.clip.at: where the plane crosses the axis, feet; 0 by default',
  knifeCut:
    'A hatch 2 by 4 ft in a deck at z 8, seen from above: { "id": 1, "cut": { "lines": [{ "points": [[-1, 10, 8], [1, 10, 8], [1, 14, 8], [-1, 14, 8], [-1, 10, 8]], "along": [0, 0, -1] }] } }. Set "project": true on a line to project off-surface 3D points onto curved faces along the view direction or from eye. Then select the new face with { box } or { seed }, or list_faces with near, for inset or push_pull. ' +
    'A line that isn\'t closed has to run from edge to edge: an end inside a face is left off, with a note. ' +
    'Refused: a point off the surface when project is false, a line that goes round to a side not seen from there or behind another face of the part (give another line from another view, starting at the last point), and lines that part no face, as those along edges that are there.\nCuts lines into the faces of a Hull or Mesh part, as seen from a point or along a direction (with optional projection from 3D points). The shape stays as it is. A closed line makes a face of its own, ready for inset or push-pull: a hatch, panel or window outline.',
  conformToSurface:
    'Drape a cowl onto hull part 1: { "part": 4, "target": 1, "opts": { "offset": 0.05, "thickness": 0.25 } }. Use opts.faces ({ box } / { seed }) to conform a subset.\nProjects a Hull or Mesh part (or picked faces) onto a target surface with optional standoff offset, shell thickness, projection direction and max distance.',
  makeWindowFromPart:
    'Convert a Hull/Mesh canopy to a 3D Window: { "part": 7, "opts": { "room": "Bridge", "opacity": 0.25, "cutHull": true, "style": "flush" } }. Style "flush" (default) punches an open hull hole and turns the cut hull skin into two-sided glass; "canopy" punches an open hole and trims the shell to the exterior dome.\nConverts a Hull or Mesh part into a 3D Window part (such as a wrap-around canopy), optionally tied to a room and cutting the enclosing hull.',
  cutPart:
    'The answer says whether the cut goes through, or how deep it stops and what is left behind it, and names another part that runs through the hollow and fills it. The shape twisted cuts along a face between two edges in space: { "shapes": [{ "shape": "twisted", "args": [[p, q], [r, s], 10] }] }.\nCuts a Hull or Mesh part with a solid: a pocket, a hole through it, a boolean subtract, the part kept only inside it, or the two joined.',
  setCanopyWindow:
    'Update a canopy Window: { "part": 7, "opts": { "cutHull": false, "opacity": 0.4, "room": null, "style": "canopy" } }. Style "flush" (default) uses the cut hull skin as glass; "canopy" keeps the exterior dome outside crossing hulls.\nUpdates an existing 3D Window / canopy part: toggles healable hull cutting, sets glass opacity, and/or assigns or clears its room group.\nopts: optional cutHull, opacity, style and room (null clears group)',
  wrapHull:
    'Wrap all rooms in an editable Hull form: { "opts": { "paddingFt": 0.75, "sections": 7, "name": "Main Hull" } }.\nWraps all (or selected) rooms in a closed, editable Drawing::Form Hull part with outward wall clearance, tapered ends and flat color.\nopts.paddingFt: outward wall clearance in feet (default 0.75)\nopts.style: \'loft\' (default, editable Loft form) or \'shrinkwrap\' (tight decimated hull hugging concave rooms)\nopts.flatColor: flat color with 0 palette slots (default true); false uses hull material',
  setCutter:
    'list_cuts gives the steps. shape: null takes that cut out of a loft, form or body; the others stay. One that list_cuts calls not made now doesn\'t fit the shape as it is: it comes back by itself when it does, or give it a shape that fits. A BodyShape cuts with that instead: in a script, api.changeOrRemoveCut(1, 3, api.shapeBody(\'box\', [min, max])).',
  setPrimitive:
    'Update a parametric primitive in place while keeping its pose and cuts: { "part": 4, "primitive": { "kind": "cylinder", "radiusFt": 2.5, "heightFt": 6, "sides": 16, "axis": "z" } }. Omit sides for smooth round curves.\nRebuilds a parametric Added primitive in place, preserving its moved/rotated frame and attached cuts/steps.',
  convertToForm:
    'Convert a parametric primitive (except torus) or single-loop Mesh/Body into an editable Loft: { "part": 4, "opts": { "axis": "z", "sections": 3 } }. Axis is in the part\'s local frame.\nConverts a parametric primitive (except torus) or single-loop Mesh/Body into an editable sectioned Drawing::Form.\nopts.axis: local frame axis along which sections stack (default \'z\' for primitives)\nopts.sections: number of cross-sections (default 3, or 5 for sphere/capsule)',
  addForm:
    'Create an editable sectioned Loft directly: { "shape": { "axis": "z", "frame": [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1], "corners": ["c1","c2"], "half": true, "sections": [...], "smooth": false, "ends": "none", "holes": [{ "id": "hole-1", "mode": "follow", "thickness": 0.4 }] } }. Use ends "none", "start", or "end" when holes are present.\nopts.placesOn: \'corners\' (when left out): the places are the corners, and a rounded edge lies inside them; \'edge\': the places are where the rounded edge passes, and the corners are moved out until it does: { "opts": { "placesOn": "edge" } }',
  setForm:
    'Update a Loft\'s sections or holes in place (preserving cuts, paint, and linked copies): { "part": 4, "shape": { ... }, "opts": { "bothSides": false } }. Custom hole sections must match outer sections 1-to-1. A cut that doesn\'t fit the new sections stays in list_cuts and is made again as soon as it fits. What was shaped by hand is lost, and the answer says how many corners were moved, how far and where.\nopts.placesOn: as in add_loft_by_corners: \'corners\' when left out, or \'edge\' for places on the rounded edge.\nA part\'s shape as it is, sections and all, in a script: const { drawing } = api.drawingOf(null, part); change it and call api.editLoft(part, drawing). api.formState(design, null, part) says whether it is still as drawn.',
  addBody:
    "A ready-made shape: { \"shape\": { \"primitive\": { \"kind\": \"cylinder\", \"radiusFt\": 5, \"heightFt\": 30, \"axis\": \"y\" } } }. box and wedge take sizeFt (a wedge also slope); cylinder, cone and capsule radiusFt and heightFt; sphere radiusFt; torus ringRadiusFt and tubeRadiusFt. It is centered at (0, 0, 0): frame moves it, e.g. to (0, 30, 5) with [1,0,0,0, 0,1,0,30, 0,0,1,5, 0,0,0,1]; axis turns it only where there is no frame. It keeps what it is, so set_primitive resizes it. Or give shape as a net of points, lines and areas.",
  duplicatePart:
    'Copies a part under the lowest free id, moved by the matrix when one is given.',
  duplicateLinked:
    'Copies a Hull or Mesh part as duplicatePart does and links the copy: an edit to either one\'s shape or paint changes both.',
  transformDesign:
    'Moves, turns or scales the whole design by a matrix, doors, gear, lifts and reference pictures included.',
  moveTurretPiece:
    'Moves one piece of a turret by a matrix and nothing else of it; moving its gunner screen or gunner\'s place brings the turret\'s set.\npiece: \'base\' (the turning base), \'gun\' (the gun, its muzzle and sight), \'screen\' (the gunner screen) or \'gunner\' (the gunner\'s place and facing)',
  setPartFlags:
    'Hides, shows, locks or unlocks parts with the game\'s own designer flags. A hidden part isn\'t drawn or snapped to; a locked one is, but Drydock won\'t pick it, and the game\'s designer won\'t change it. Checks, hull volume and Finalize still count every part. One undo step.',
  setPathEnds:
    'Moves the two ends of a walk path, ladder path or fence.',
  setOperatorPlace:
    'Moves a station\'s operator or a turret\'s gunner, or turns them to face a direction or the screen again.',
  setFaceAttributes:
    'Sets paint, texture slot, theme color, shine, glow or opacity on a part\'s faces. A face number takes its whole joined face; of two loose triangles that look like one quad, only the one named.\nfaces.state: one state\'s faces, or \'all\' (the default): the same face numbers in every state\nfaces.state: which state of a door, landing gear, lift or turret',
  replaceGeometry:
    'Gives a part new faces, or one state of a door, landing gear, lift or turret.',
  smoothParts:
    'opts.creaseDeg: edges whose faces differ by more than this stay sharp; 0 to 180, 40 by default\nopts.keepFlat: true keeps a flat face\'s own light where a much smaller round meets it, and the round takes up the turn; off by default',
  projectPartUV:
    'Projects the texture onto the listed parts as the game designer\'s planar, cylindrical or spherical tools do.\nopts.reps: tiles round a full turn, 0 to 65535; 10 by default',
  setDesignProperties:
    'Changes what the game\'s Design Properties dialog shows: name, description, structure, streamlining, orientations and properties.',
  setPaletteSlot:
    'slot.image: a PNG (bytes, a Uint8Array) or null for a library texture',
  renameTexture:
    'Renames texture `id` of the design\'s texture list (its id in the list, like tex-3) to `name`, text that isn\'t empty.',
  setTextureKind:
    'Makes texture `id` of the list (its id, like tex-3) a Surface that repeats across faces (repeats true) or a Picture laid once (false).',
  moveSlot:
    'Moves slot `from`\'s texture and faces to slot `to`, and `to`\'s to `from`; every state\'s faces and the pins follow.',
  mergeSlots:
    'Moves slot `from`\'s faces to slot `into` and frees `from`: the same picture as it is, two pictures on one sheet.',
  freeSlot:
    'Frees a slot no face uses: it holds the game\'s default library texture for its number again. With into, its faces merge there first.',
  startStack:
    'Starts layers on `texture` (an id, like tex-3), its picture the lowest. One of the game\'s own textures is copied into the design at its own size.',
  removeLayer:
    'Removes layer `layer` (its id, like layer-2) of texture `texture`. The only layer of a texture stays.',
  moveLayer:
    'Moves layer `layer` (its id, like layer-2) of texture `texture` to place `to`, counted from the bottom (0).',
  resizeStack:
    'Resamples every layer of texture `texture` (its id, like tex-3) once to a new size, 1 to 2048 pixels a side, in any shape.',
  commitTexture:
    'Draws the layers of texture `texture` (its id, like tex-3) to its sheet, as the game shows it, keeping the sheet\'s palette unless that shows.',
  commitTextures:
    'Draws every texture whose layers changed since its last commit to its sheet, as one step. One whose layers can\'t be drawn keeps its sheet and is named.',
  unwrap:
    'Lays the picked faces\' UVs again: conformal (cut at seams, stretch evened out) or one of the game\'s methods; pins kept, the look kept.',
  markSeams:
    'Marks seams (on true) or clears them (on false) for the next unwrap: the edges picked faces share, or edges by their ends. No UV moves.\ntarget: the faces whose shared edges to mark, or { part, state?, edges }',
  seamsFromAngle:
    'Marks every edge two picked faces share that is sharper than deg (30 by default) as a seam for the next unwrap. No UV moves.',
  clearPendingSeams:
    'Takes away the seams marked or cleared by hand on the picked faces, so their islands are the UVs\' own again. No UV moves.',
  pinUVs:
    'Pins corners (or whole islands by id) on a layer so no unwrap or pack moves them, or unpins them (on false). No UV moves.',
  packIslands:
    'Lays a texture\'s islands again on its picture or sheet rect, pinned ones kept; density even, kept or set; the look kept.',
  stitchUVs:
    'Joins islands across edges of two faces: the partner island moved rigidly so its corners meet the other side; the look kept.',
  weldUVs:
    'Puts the picked corners at each 3D spot on their mean UV; only the corners picked; the look kept.',
  flipUVs:
    'Mirrors the picked corners\' u or v about the middle of their UV bounds, over a fixed image.',
  alignUVs:
    'Sets the picked corners\' u or v (auto: the way they spread least) to their mean, over a fixed image.',
  snapUVsToTexel:
    'Puts each picked corner on the nearest texel corner of the image its face shows, at that image\'s own size.',
  projectUV:
    'Projects the faces\' UVs by the game\'s plane, cylinder or sphere (or box) placed by a gizmo; pinned islands stay; pictures never tile.',
  setDetail:
    'Sets the faces\' Detail (high, normal or low): a scale on their px per foot when unwrapped for painting or packed. No UV moves.',
  setOverlay:
    'Marks a part\'s overlay mode: \'follow\' moves it with the hull under it, \'never\' keeps it still, \'auto\' clears the mark. No geometry changes.',
  setOwnTexels:
    'Sets whether the faces keep texels of their own when unwrapped for painting, never shared with a mirror image. No UV moves.\nown: true: texels of their own; false: they may share a mirror image\'s',
  makeDoorFromPart:
    'Turns a part (a Mesh, say) into a door whose Closed state is its faces, as Make Door does.',
  addPartOfType:
    'Adds a part of any type, by number or name (e.g. \'StationHelm\'), with defaults from the part reference.\ngeom.operator.facing: a station\'s operator, when not where the station puts them\ngeom.flatColor: a Hull or Mesh part in one flat color with no texture, which takes no slot',
  addScreenPlate:
    'Adds a drawn screen as a Mesh plate; put its image in the palette slot yourself.',
  addBarrierBox:
    'Adds an invisible Barrier box nobody can walk through; run it from the floor to head height.',
  generateRoomVoid:
    'Rebuilds a room\'s void from its walls, floor and ceiling.',
  addDoorBetween:
    'Adds a working door between two rooms, or between a room and a Hull part, at a point on their shared wall. On a room Drydock keeps: join_rooms.',
  addBoardingRamp:
    'Makes a hull door\'s open stair a ramp the game boards: floor, room void, mouth and shut-state void.',
  addWindow:
    'Cuts a window you can see through, lined and glazed, through a room wall, a hull, or both. For a room Drydock keeps: join_rooms.',
  addWindscreen:
    'Cuts the window a seat needs: what an eye sees each way, over as many hull faces as that takes.',
  revertPropOverrides:
    'Sets a placed prop, or one placed part, back to the library as last read; deleted parts come back. Needs the companion: not in run_script.',
  duplicatePlacedProps:
    'Duplicate Linked: copies placed props as they stand, moved by the matrix, each a new placed copy. Needs the companion: not in run_script.',
  fitVolumes:
    'Fits the volumes to the hull volume measured now by the game\'s rule: the framework gives way first, or takes the spare.',
  setStationPads:
    'Sets a transporter station\'s pads, the spots people beam from and to: how many (places on the free floor before the station are found, and the pads there are stay), or where each one is.',
  autoUV:
    'Lays out UVs, charts or a wrap round a lofted shape: a repeat is tileFt feet wide, its height from the image\'s shape, so set the slot\'s image first.',
  transformUV:
    'Scales, turns and moves the faces\' UVs, or islands or corners of them, about a pivot, as the game moves corners.',
  setCornerGlow:
    'Gives the faces\' corners a glow color, added to their light, or a fade of two colors across them; black clears it.',
  setEffectIntensity:
    'Sets how strongly the surface effect shows at the faces\' corners (1 is the game\'s default), or a fade of two values.',
  tieToSystem:
    'Ties the faces to a ship system so they show its surface effect (FTL drives, weapons and transporter pads follow a station\'s effect number); null unties.',
  addSectionLoft:
    'Lofts a hull through 2D sections along an axis, on frames or along a path, as a new Hull or Mesh part or in place of one.',
  slicePart:
    'Slices a Hull or Mesh part with a plane: trims one side off and caps the cut, or splits it for a panel line or chine.',
  addPlates:
    'Adds raised plates or blocks on a Hull or Mesh part\'s skin, each a closed shell, in a new Hull part or appended to one.',
  loopCut:
    'Cuts loops round the ring of four-sided faces through an edge of a Hull or Mesh part, running parallel to it.',
  pushPull:
    'Pushes or pulls faces of a Hull or Mesh part, growing walls from their edge, or sliding the face beside it where a wall would lie flat on it.\nopts.distance: feet, positive outward (along the normals or the direction), negative inward; not 0\nopts.walls: \'flat\' (the default): each wall lit as one flat face; \'smooth\': lit smooth round the loop\nopts.segment: true: new sides also where the faces beside would stretch, as at the end of a box',
  inset:
    'Insets faces of a Hull or Mesh part: a border grown inward from the region\'s edge, or from each face\'s own, on the surface the faces already make.',
  subdivideParts:
    'Subdivides Hull or Mesh parts: each level splits every face into four-sided faces, rounding the shape off (smooth) or keeping it exactly (flat).',
  bevelEdges:
    'Bevels edges of a Hull or Mesh part, round or chamfered, and closes every corner; a tight spot narrows only itself. Edges named, or picked by angle.',
  filletParts:
    'Fillets the join of two Hull or Mesh parts with a round strip; the first part takes the result, the second is deleted. One pair per call; more joins in turn.',
  symmetrizePart:
    'sym.at: where the plane crosses the axis, feet; 0 by default',
  arrayPart:
    'Copies a part along a line or round an axis: as new parts, or as more faces in the same Hull or Mesh part.',
  bridge:
    'Joins two face regions or openings of Hull or Mesh parts with a tube, straight or smooth; a second part named on endB is joined in and deleted.',
  deformPart:
    'Tapers, twists or bends a Hull or Mesh part over a range along an axis; edges turning more than 20 degrees with no point between are noted.',
  decimateParts:
    'Takes triangles out of Hull or Mesh parts; no point moves, and the surface stays within 1 cm by default. Run autoUV on stock shapes first.',
  shellPart:
    'Gives an open surface in a Hull or Mesh part an even thickness: a copy of its faces behind them, joined to them by a rim round each open edge.',
  mergeByDistance:
    'Merges points of a Hull or Mesh part that lie closer together than a distance, keeping one of each cluster where it is.',
  dissolve:
    'Dissolves points, edges or faces of a Hull or Mesh part: the faces round them become one and are triangulated again, keeping the outline.\nelements: the points, edges or faces to dissolve. Dissolving an edge also takes out an end point left with exactly two edges, as Blender does, so one edge of a box leaves 5 faces',
  deleteElements:
    'Deletes points, edges or faces of a Hull or Mesh part: the faces using them go, nothing moves, and the edge of the hole is relit. A box takes each face that lies in it, so a shape only partly in it is left open: the answer says which part is open then, and where. A whole shape goes by a face of it: { seed: 6, maxAngleDeg: 180 }.\nelements: the points, edges or faces to delete. A point or edge takes every face using it; a face goes whole',
  extrudeEdges:
    'Extrudes edges of a Hull or Mesh part (Blender\'s Extrude Edges) by an offset: an open edge grows a strip, an edge between two faces a fin.\nelements: the edges: { edges: [edge, ...] }, or { points: [[x, y, z], ...] } for the edges whose ends are both picked (never a diagonal across a four-sided face). Faces are refused: push_pull moves faces out',
  joinFaces:
    'Makes the named faces of a Hull or Mesh part one face, to be picked, pushed and painted as one. They must touch, look alike and lie flat together. No triangle changes.\nelements: the faces to join, as a face selector; a number takes the whole face it belongs to',
  joinFlatFaces:
    'Joins the faces of Hull or Mesh parts wherever they touch, look alike and lie flat together, so each flat area is one face. No triangle changes.',
  joinParts:
    'Joins Hull and Mesh parts into one (Blender\'s Join): the others\' faces go into part into, byte for byte, and they go; ties to them move to into.',
  separateParts:
    'Separates faces of a Hull or Mesh part into new parts copying it (Blender\'s Separate): picked elements, or every loose piece but the first.',
  withSymmetry:
    'Runs a list of edits as one step, then rebuilds each linked part so its mirrored half follows the half the edits changed.',
  shadeFaces:
    'Shades faces of a Hull or Mesh part smooth or flat (Blender\'s Shade Smooth and Shade Flat). Only normals change. For whole parts by an angle, use shade_parts_smooth.\nelements: the faces: { faces: [i, ...] }, { seed, maxAngleDeg? }, { box: [low, high] } or { like, by }. Smooth joins them over the edges between them, so name the faces on both sides of an edge; edges to other faces keep their look\nopts: \'smooth\': lit as one surface, but for edges marked sharp between faces that are smooth already; \'flat\': each face lit by itself',
  markEdges:
    'Makes edges of a Hull or Mesh part sharp or smooth (Blender\'s Mark Sharp and Clear Sharp). Only normals change, and later edits keep the marks however far an edge bends.\nopts: \'sharp\': the light breaks at the edge; \'smooth\': it runs on over it. An edge between two faces in one plane can\'t keep a sharp mark, and the note counts those',
});

/** "addRoom" as "add_room". */
const snake = (op: string): string => op.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
/** "addRoom" as "add room", for an undo step's name. */
const words = (op: string): string => snake(op).replace(/_/g, ' ');

/** `schema` with each choice of edits named as they are listed. */
function inListedNames(schema: JsonSchema): JsonSchema {
  const walk = (v: unknown): unknown => {
    if (Array.isArray(v)) return v.map(walk);
    if (v === null || typeof v !== 'object') return v;
    return Object.fromEntries(Object.entries(v).map(([k, x]) =>
      [k, k === 'enum' && Array.isArray(x) && x.every((n) => (EDIT_OPS as readonly unknown[]).includes(n)) ? x.map((n) => scriptName(n as string)) : walk(x)]));
  };
  return walk(schema) as JsonSchema;
}

/**
 * The schema of one argument: the core's for a structured one (EDIT_DOCS, its x- keys left out), else its kind's, with its
 * name in the description.
 */
const paramSchema = (op: EditOp, name: string, kind: ArgKind): JsonSchema => {
  const doc = EDIT_DOCS[op].params[name] as JsonSchema | undefined;
  const k = doc ? inListedNames(withoutExtensions(doc)) : KIND_SCHEMA[kind];
  return { ...k, description: `${name}: ${k.description ?? ''}`.replace(/: $/, '') } as JsonSchema;
};

/**
 * The edits whose answer leaves out the check's line when the check found nothing new, so it is one line (what
 * changed): they change only what the checks never read (the game's designer flags). A check that did find something
 * keeps its lines.
 */
const ONE_LINE_OPS: readonly EditOp[] = Object.freeze(['setPartFlags']);

/**
 * set_design_properties applies a raw patch as given, volumes too; when that leaves them over the hull volume, its
 * answer says by how much and names set_volumes (Systems S1). Null when they fit or there is no measured volume.
 */
export function overHullLine(d: Design): string | null {
  const v = hullVolume(d);
  if (v === null || v <= 0) return null;
  const total = allocatedTotal(allocations(d));
  if (total <= v) return null;
  const n = (x: number): string => x.toLocaleString('en-US');
  return `The volumes now add up to ${n(total)} m³, ${n(total - v)} m³ more than the hull volume of ${n(v)} m³. Drydock's Finalize refuses that. set_volumes or fit_volumes brings them back within it by the game's rule.`;
}

/** An edit's whole input as a schema, for its tool and for tool_help, which also tells of the edits with no tool. */
export function editSchema(op: EditOp): JsonSchema {
  const params = EDIT_SIGNATURES[op];
  const required = params.filter((p) => !p.optional).map((p) => p.name);
  return {
    type: 'object',
    properties: Object.fromEntries(params.map((p) => [p.name, paramSchema(op, p.name, p.kind)])),
    ...(required.length ? { required } : {}),
    additionalProperties: false,
  };
}

function editTool(op: EditOp): ToolDef {
  const params = EDIT_SIGNATURES[op];
  const name = toolName(snake(op));
  const signature = `${op}(${params.map((p) => p.name + (p.optional ? '?' : '')).join(', ')})`;
  return {
    name,
    // What every edit does (one undo step, a check after it, nothing changed when refused) is in the host's instructions.
    description: GEAR_EDIT_TEXTS[op]?.description ?? EDIT_DOCS[op].summary,
    more: `${GEAR_EDIT_TEXTS[op] ? `${GEAR_EDIT_TEXTS[op]!.more}\n` : ''}${EDIT_MORE[op] ? `${EDIT_MORE[op]}\n` : ''}In a script: api.${scriptName(op)}${signature.slice(op.length)}. In apply_edits: { op: '${scriptName(op)}', args: [${params.map((p) => p.name).join(', ')}] }.`,
    inputSchema: editSchema(op),
    async handler(s, input) {
      const given = input ?? {};
      if (typeof given !== 'object' || Array.isArray(given)) throw new ToolRefused(`${name}: the input must be an object`);
      const known = new Set(params.map((p) => p.name));
      for (const k of Object.keys(given)) {
        if (!known.has(k)) throw new ToolRefused(`${name}: there is no field "${k}"; the fields are ${params.map((p) => p.name).join(', ') || 'none'}`);
      }
      const args: unknown[] = [];
      for (const p of params) {
        const v = (given as Record<string, unknown>)[p.name];
        if ((v === undefined || v === null) && !p.optional) throw new ToolRefused(`${name}: ${p.name} is needed (${signature})`);
        args.push(v ?? undefined);
      }
      while (args.length && args[args.length - 1] === undefined) args.pop();
      const r = await s.edit(words(op), wholeEdits(s.requireDoc(name).design, [coreEdit({ op, args } as Edit)]));
      if (op === 'setDesignProperties') {
        const over = overHullLine(s.requireDoc(name).design);
        if (over !== null) return { ...r, text: `${r.text}\n${over}` };
      }
      if (!ONE_LINE_OPS.includes(op) || r.delta === undefined || r.delta.added.length || r.delta.resolved.length) return r;
      // The check's own line goes; any other line (the session's notes) stays.
      return { ...r, text: r.text.split('\n').filter((l, i) => i === 0 || !l.startsWith('Check: ')).join('\n') };
    },
  };
}

/** What as: 'platform' is told: the word had another meaning before, and an old script may still mean that. */
export const PLATFORM_WORD = "A platform is a floor with its own gravity. The low step is as: 'raised'.";
/** The note for pulls among `edits` that ask for a platform; no list without one. */
export const platformNotes = (edits: readonly Edit[]): string[] =>
  edits.some((e) => e.op === 'pullRoom' && (e.args[1] as { readonly as?: unknown } | undefined)?.as === 'platform') ? [PLATFORM_WORD] : [];

const applyEditsTool: ToolDef = {
  name: 'apply_edits',
  description:
    'Applies several edits in order as one undo step. All or nothing: a refusal names the edit and nothing changes. ' +
    "op is an edit's name (moveElements) and args its arguments, mostly those of the tool move_elements. " +
    'An edit\'s "as" names the part it makes, and "$name" in the args of a later edit is that part\'s id. ' +
    'Room and joint tools send other names (add_room: makeRoom; addRoom keeps no room), and sheet, mark and panel-line tools have their own fields. ' +
    'tool_help apply_edits lists every op and what those send.',
  more: `setPartName(id, name) names a part. uniteParts(id, with) and replaceLoft(part, spec, clearCuts?) are the tools unite_parts and replace_loft.\nas: { op: 'addShape', args: [...], as: 'pod' }, and later { op: 'joinParts', args: [4, ['$pod']] }. Of an edit that makes several parts, '$pod.1' is the first; in a list, '$pod' is all of them. The answer has the numbers.\nThe ops: ${TOLD_OPS.map(scriptName).join(', ')}.\nThe room and joint tools send: ${SENDS}.\n${SHEET_FORMS}\nIn UV and texture edits a face number takes the whole face, until an edit before them in the list may have changed, joined or deleted faces; from there on just the stored faces listed.`,
  inputSchema: {
    type: 'object',
    properties: {
      edits: {
        type: 'array',
        items: {
          type: 'object',
          properties: { op: { type: 'string', enum: [...TOLD_OPS.map(scriptName), 'setPartName', ...Object.keys(AS_EDIT).filter((n) => n !== 'namePart')] }, args: { type: 'array' }, as: { type: 'string', description: 'a name for what it makes' } },
          required: ['op', 'args'],
          additionalProperties: false,
        },
        description: 'the edits, in the order to apply them',
      },
      label: { type: 'string', description: "the undo step's name; \"edits\" when left out" },
    },
    required: ['edits'],
    additionalProperties: false,
  },
  async handler(s, input) {
    if (input === null || typeof input !== 'object' || Array.isArray(input)) throw new ToolRefused('apply_edits: the input must be an object');
    const { edits, label, ...rest } = input as { edits?: unknown; label?: unknown };
    const extra = Object.keys(rest);
    if (extra.length) throw new ToolRefused(`apply_edits: there is no field "${extra[0]}"; the fields are edits, label`);
    if (!Array.isArray(edits)) throw new ToolRefused('apply_edits: edits is needed: a list of { op, args }');
    if (label !== undefined && label !== null && (typeof label !== 'string' || label === '')) throw new ToolRefused('apply_edits: label must be a non-empty string');
    // Each edit is checked, copied and named by the api when the command is built, so nothing runs until all are fine.
    const given = edits as Edit[];
    try {
      let made = given.map(coreEdit);
      let tried: Tried | undefined;
      if (needsTrial(edits as NamedEdit[])) {
        const prepare = needsSources(made) ? await s.sourcesForEdits() : (l: Edit[]): Edit[] => l;
        const on = s.requireDoc('apply_edits') as unknown as Pair;
        const { design, companion } = on;
        ({ edits: made, tried } = triedEdits({ design, companion }, edits as NamedEdit[], afterRoom(s.makeRoom, []), prepare, (e, l) => withOffers(e, design, companion, l)));
      }
      const r = await s.edit(typeof label === 'string' ? label : 'edits', wholeEdits(s.requireDoc('apply_edits').design, made), { tried });
      const notes = platformNotes(made);
      return notes.length ? { ...r, warnings: [...(r.warnings ?? []), ...notes] } : r;
    } catch (e) {
      // The core names a refused edit by its own name: say the one the caller wrote.
      if (e instanceof Error) e.message = claudeWords(e.message).replace(/\bedit (\d+) \((\w+)\)/, (all, n, op) => (coreEdit(given[n - 1]!)?.op === op ? `edit ${n} (${given[n - 1]!.op})` : all));
      throw e;
    }
  },
};

/**
 * The edits whose own tool takes a file path instead (pipeline.ts, surface.ts): their arguments are a model file's or
 * an image's bytes, or a whole library design, which JSON can't carry, so import_mesh and place_kit read them from a
 * file, place_prop reads a prop library for placeProps, reload_library reads the libraries for updateProps, and
 * add_texture, apply_texture and replace_texture_image read a PNG (or draw one) for addTexture, applyTexture and
 * replaceTextureImage, pack_palette reports Pack's plan before packPalette, and atlas_textures the atlas's plan before
 * atlasTextures (Surface B Task 2); add_layer and set_layer_image read a layer's picture (paint.ts, Surface C Task 18A).
 * set_volumes takes the volumes by name for setVolumes, and swap_module a module by name for setModule (systems.ts, Systems S1)
 * and for setPartModule, a station's, console's or turret's module (Systems S2 Task 3).
 * save_room and place_room (props.ts) read a ship or a library for saveRoom and placeRoom.
 * apply_edits still names them, for a caller that has the bytes.
 */
export const PATH_TOOL_OPS: readonly EditOp[] = Object.freeze(['importMesh', 'placeKit', 'placeProps', 'updateProps', 'addTexture', 'applyTexture', 'replaceTextureImage', 'packPalette', 'atlasTextures', 'addLayer', 'setLayerImage', 'setVolumes', 'setModule', 'setPartModule', 'saveRoom', 'placeRoom']);

/**
 * The edits whose own tool takes the design's parts instead (copy-parts.ts): pasteParts's clip is a whole design, which
 * JSON can't carry, so copy_parts makes the clip from the design's own parts (clipOf). apply_edits still names it, for a
 * caller that has a clip.
 */
export const CLIP_TOOL_OPS: readonly EditOp[] = Object.freeze(['pasteParts']);

/**
 * The edits whose tool is in things.ts, under the same name: delete_part takes what belongs to the part with it.
 * apply_edits still names it, for the one part.
 */
export const THING_TOOL_OPS: readonly EditOp[] = Object.freeze(['deletePart']);

/**
 * The edits with no tool of their own: withLinked is the wrapper the session puts round edits on a linked copy by
 * itself (api.handEdits), so Claude never needs to write one; and clearSlots goes in front of the edits that need its room,
 * by the field make_room of their tools (make-room.ts). apply_edits still names both.
 */
export const WRAPPER_OPS: readonly EditOp[] = Object.freeze(['withLinked', 'clearSlots']);

/**
 * The edits whose tools are the room tools (rooms.ts, joints.ts, uses.ts), which name rooms and joints as
 * the user does: every edit of the interior, and the older ones whose tools' names they take. apply_edits still names them all.
 */
export const ROOM_TOOL_OPS: readonly EditOp[] = Object.freeze([
  'addRoom', 'editRoom', 'deleteRoom', 'addLift', 'generateWalkPaths',
  'makeRoom', 'reshapeRoom', 'setRoom', 'removeRoom', 'letDrydockKeep', 'setRoomEdge', 'setPlayers', 'refitWalked', 'fitRoomToWalked', 'moveRooms', 'resizeRoom', 'moveWalls', 'scaleRoom', 'splitRoom', 'mergeRooms', 'pairRooms', 'unpairRooms', 'keepInside', 'adoptRoom', 'setPartRoom', 'regenerateInnerWalls',
  // No tool sends these yet: apply_edits and a script do.
  'layBarrierFloor',
  // hands.ts: pull_room, room_to_body, duplicate_rooms, array_rooms.
  'pullRoom', 'roomToBody', 'duplicateRooms', 'arrayRooms', 'unlinkRooms',
  'addCorridor', 'editCorridor', 'findAnotherWay', 'addRoomLink', 'setRoomLink', 'removeRoomLink', 'closeGap', 'addLiftLink', 'setLiftLink', 'addSteps', 'markEntrance', 'unmarkEntrance', 'addEntrance',
  'addUse', 'attachUse', 'berthHere', 'setSolid', 'keepAboard', 'layCrewPaths', 'keepCrewPaths',
  // uses.ts: set_firing_point.
  'setFiringPoint',
  // contents.ts: arrange_contents.
  'arrayContents', 'mirrorContents', 'alignContents', 'spaceContents',
  // interior.ts: bake_room_light, clear_baked_light, dim_room_fixes.
  'bakeRoomLight', 'clearBakedLight', 'applyDimFixes', 'removeDimFix',
]);

/** The edits whose tools are turrets.ts's (make_turret, set_turret, turret_piece), which answer with the turret as it then is. apply_edits still names them. */
export const TURRET_TOOL_OPS: readonly EditOp[] = Object.freeze(['makeTurret', 'setTurretPoints', 'setTurretGunner', 'takeOutTurretPiece', 'useAsTurretPiece', 'clearTurretFrames']);

/**
 * No Loft ops are excluded anymore: add_form and set_form are exposed as standalone MCP tools alongside add_section_loft.
 * Kept as an exported empty list for callers and tests referencing LOFT_TOOL_OPS.
 */
export const LOFT_TOOL_OPS: readonly EditOp[] = Object.freeze([]);

/** One tool per edit (less those PATH_TOOL_OPS, CLIP_TOOL_OPS, WRAPPER_OPS, ROOM_TOOL_OPS, THING_TOOL_OPS, TURRET_TOOL_OPS and LOFT_TOOL_OPS and sheets.ts' SHEET_TOOL_OPS name), and apply_edits. */
export const editTools: readonly ToolDef[] = Object.freeze([
  ...TOLD_OPS.filter((op) => !PATH_TOOL_OPS.includes(op) && !CLIP_TOOL_OPS.includes(op) && !WRAPPER_OPS.includes(op) && !ROOM_TOOL_OPS.includes(op) && !THING_TOOL_OPS.includes(op) && !TURRET_TOOL_OPS.includes(op) && !LOFT_TOOL_OPS.includes(op) && !SHEET_TOOL_OPS.includes(op)).map(editTool).map((t) => (t.name === 'add_section_loft' ? withLoftPreview(t) : t)),
  applyEditsTool,
]);
