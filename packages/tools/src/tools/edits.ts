// SPDX-License-Identifier: MIT
// One tool per edit in the core api's registry (EDIT_OPS), made from the registry's plain-data signatures and the core's
// EDIT_DOCS (each edit's summary and the schemas of its structured arguments), and apply_edits to run several edits as
// one undo step. A tool call is one undo step; a refused edit leaves the design
// and its history as they were (Session.edit builds every edit's command before applying any).
import { DETAIL_WRITTEN } from '@drydock-soh/core-rs';
import { allocatedTotal, allocations, EDIT_DOCS, EDIT_OPS, EDIT_SIGNATURES, hullVolume, type ArgKind, type Design, type Edit, type EditOp } from '@drydock-soh/core/api';
import { coreEdit, coreName, scriptName } from '../names';
import { ToolRefused, withoutExtensions, type JsonSchema, type ToolDef } from '../tool';
import { wholeEdits } from './faces';
import { GEAR_EDIT_TEXTS } from './gear';
import { withLoftPreview } from './loft-preview';
import { SENDS } from './room-tool';
import { SHEET_FORMS, SHEET_TOOL_OPS } from './sheets';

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
    'Only points that are there can follow, so cut loops or subdivide first where there are few. A turn is shared by its angle, the shorter way round.',
  slideElements:
    'The loop at y 5 round a box 4 ft wide and 3 ft high, moved halfway to the next loop toward the bow: { "id": 1, "elements": { "edges": [{ "a": [0, 5, 0], "b": [4, 5, 0] }, { "a": [4, 5, 0], "b": [4, 5, 3] }, { "a": [4, 5, 3], "b": [0, 5, 3] }, { "a": [0, 5, 3], "b": [0, 5, 0] }] }, "opts": { "factor": 0.5, "side": [0, 1, 0] } }. ' +
    'Name every edge of the loop: only the edges named slide. At factor 1 the points merge with those they reach. ' +
    'Refused: faces (give their edges), edges that fork, an edge of three faces or more, and the line across a four-sided face.',
  knifeCut:
    'A hatch 2 by 4 ft in a deck at z 8, seen from above: { "id": 1, "cut": { "lines": [{ "points": [[-1, 10, 8], [1, 10, 8], [1, 14, 8], [-1, 14, 8], [-1, 10, 8]], "along": [0, 0, -1] }] } }. Set "project": true on a line to project off-surface 3D points onto curved faces along the view direction or from eye. Then select the new face with { box } or { seed }, or list_faces with near, for inset or push_pull. ' +
    'A line that isn\'t closed has to run from edge to edge: an end inside a face is left off, with a note. ' +
    'Refused: a point off the surface when project is false, a line that goes round to a side not seen from there or behind another face of the part (give another line from another view, starting at the last point), and lines that part no face, as those along edges that are there.',
  conformToSurface:
    'Drape a cowl onto hull part 1: { "part": 4, "target": 1, "opts": { "offset": 0.05, "thickness": 0.25 } }. Use opts.faces ({ box } / { seed }) to conform a subset.',
  makeWindowFromPart:
    'Convert a Hull/Mesh canopy to a 3D Window: { "part": 7, "opts": { "room": "Bridge", "opacity": 0.25, "cutHull": true } }.',
  cutPart:
    'The answer says whether the cut goes through, or how deep it stops and what is left behind it. The shape twisted cuts along a face between two edges in space: { "shapes": [{ "shape": "twisted", "args": [[p, q], [r, s], 10] }] }.',
  setCanopyWindow:
    'Update a canopy Window: { "part": 7, "opts": { "cutHull": false, "opacity": 0.4, "room": null } }.',
  wrapHull:
    'Wrap all rooms in an editable Hull form: { "opts": { "paddingFt": 0.75, "sections": 7, "name": "Main Hull" } }.',
  setCutter:
    'list_cuts gives the steps. shape: null takes that cut out of a loft, form or body; the others stay. A BodyShape cuts with that instead: in a script, api.setCutter(1, 3, api.shapeBody(\'box\', [min, max])).',
  setPrimitive:
    'Update a parametric primitive in place while keeping its pose and cuts: { "part": 4, "primitive": { "kind": "cylinder", "radiusFt": 2.5, "heightFt": 6, "sides": 16, "axis": "z" } }. Omit sides for smooth round curves.',
  convertToForm:
    'Convert a parametric primitive (except torus) or single-loop Mesh/Body into an editable Loft: { "part": 4, "opts": { "axis": "z", "sections": 3 } }. Axis is in the part\'s local frame.',
  addForm:
    'Create an editable sectioned Loft directly: { "shape": { "axis": "z", "frame": [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1], "corners": ["c1","c2"], "half": true, "sections": [...], "smooth": false, "ends": "none", "holes": [{ "id": "hole-1", "mode": "follow", "thickness": 0.4 }] } }. Use ends "none", "start", or "end" when holes are present.',
  setForm:
    'Update a Loft\'s sections or holes in place (preserving cuts, paint, and linked copies): { "part": 4, "shape": { ... }, "opts": { "bothSides": false } }. Custom hole sections must match outer sections 1-to-1.',
  addBody:
    'Pass a full BodyShape, or use primitive shorthand to create a parametric Add shape (box, wedge, cylinder, cone, sphere, capsule, torus) without raw points/lines/areas.',
});

/** "addRoom" as "add_room". */
const snake = (op: string): string => op.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`);
/** "addRoom" as "add room", for an undo step's name. */
const words = (op: string): string => snake(op).replace(/_/g, ' ');

/**
 * The schema of one argument: the core's for a structured one (EDIT_DOCS, its x- keys left out), else its kind's, with its
 * name in the description.
 */
const paramSchema = (op: EditOp, name: string, kind: ArgKind): JsonSchema => {
  const doc = EDIT_DOCS[op].params[name] as JsonSchema | undefined;
  const k = doc ? withoutExtensions(doc) : KIND_SCHEMA[kind];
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
  const name = snake(op);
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
      const r = await s.edit(words(op), wholeEdits(s.requireDoc(name).design, [{ op, args } as Edit]));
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

const applyEditsTool: ToolDef = {
  name: 'apply_edits',
  description:
    'Applies several edits in order as one undo step. All or nothing: a refusal names the edit and nothing changes. ' +
    "op is an edit's name (moveElements) and args its arguments, mostly those of the tool move_elements. " +
    'Room and joint tools send other names (add_room: makeRoom; addRoom keeps no room), and sheet, mark and panel-line tools have their own fields. ' +
    'tool_help apply_edits lists every op and what those send.',
  more: `The ops: ${TOLD_OPS.map(scriptName).join(', ')}.\nThe room and joint tools send: ${SENDS}.\n${SHEET_FORMS}\nIn UV and texture edits a face number takes the whole face, until an edit before them in the list may have changed, joined or deleted faces; from there on just the stored faces listed.`,
  inputSchema: {
    type: 'object',
    properties: {
      edits: {
        type: 'array',
        items: {
          type: 'object',
          properties: { op: { type: 'string', enum: TOLD_OPS.map(scriptName) }, args: { type: 'array' } },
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
      return await s.edit(typeof label === 'string' ? label : 'edits', wholeEdits(s.requireDoc('apply_edits').design, given.map(coreEdit)));
    } catch (e) {
      // The core names a refused edit by its own name: say the one the caller wrote.
      if (e instanceof Error) e.message = e.message.replace(/\bedit (\d+) \((\w+)\)/, (all, n, op) => (coreName(given[n - 1]?.op ?? '') === op ? `edit ${n} (${given[n - 1]!.op})` : all));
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
  'makeRoom', 'reshapeRoom', 'setRoom', 'removeRoom', 'letDrydockKeep', 'setRoomEdge', 'setPlayers', 'refitWalked', 'fitRoomToWalked', 'moveRooms', 'resizeRoom', 'moveWalls', 'scaleRoom', 'splitRoom', 'mergeRooms', 'pairRooms', 'unpairRooms', 'keepInside', 'adoptRoom',
  // No tool sends these yet: apply_edits and a script do.
  'layBarrierFloor',
  // hands.ts: pull_room, room_to_body, duplicate_rooms, array_rooms.
  'pullRoom', 'roomToBody', 'duplicateRooms', 'arrayRooms', 'unlinkRooms',
  'addCorridor', 'editCorridor', 'findAnotherWay', 'addRoomLink', 'setRoomLink', 'removeRoomLink', 'closeGap', 'addLiftLink', 'setLiftLink', 'addSteps', 'markEntrance', 'unmarkEntrance', 'addEntrance',
  'addUse', 'attachUse', 'berthHere', 'setSolid', 'keepAboard', 'layCrewPaths', 'keepCrewPaths',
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
