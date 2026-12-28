// SPDX-License-Identifier: MIT
// How a script calls what a tool does, where that isn't one of the edits (whose help is made from their signatures), and the
// functions a script reads a design with that no tool stands for. tool_help tells it. Beside it, the functions that can't work
// in a script, with the tool to use.

/** A function's arguments, and what a caller would get wrong. */
export type ScriptForm = readonly [args: string, more?: string];

const USE_TOOL = 'It does nothing in a script: use the tool.';

/** By the name a script calls it. `null` stands for the companion, which a script never holds. */
export const IN_SCRIPTS: Readonly<Record<string, ScriptForm>> = Object.freeze({
  // Tools' names.
  setPartName: ['(id, name)', "name null takes it away. One that can't be given is said in the answer, and the rest is done"],
  uniteParts: ['(id, with)'],
  replaceLoft: ['(part, spec, clearCuts?)'],
  listParts: ['(design)', '[{ id, type, name, group, hidden, locked }, ...]'],
  getPart: ['(design, id)', 'api.facesOf(design, id) has its faces'],
  checkDesign: ['(design)', '{ problems, ... }'],
  measureDesign: ['(design, query)', 'query { part }, { from, to, corner? } or { at }'],
  measureSurface: ['(design, part, rays)', 'rays [{ origin, dir }, ...], or { points, axis, side? } as the tool takes them; the nearest hit of each, or null'],
  cutsOf: ['(design, null, part)'],
  findShapeFaults: ['(design)'],
  checkRoomsInHull: ['(design)'],
  explainProblem: ['(problem)', 'a problem of api.checkDesign(design).problems'],
  checkCrewRoute: ['(design, from, to, state?)', 'from and to are points [x, y, z]'],
  listStationSets: ['(design)'],
  listCrewSpots: ['(design, id?)'],
  listCrewRoles: ['(design)'],
  previewRoom: ['(design, at)'],
  roomCost: ['(design, null, room)'],
  applyEdits: ['(design, edits)', "gives { design, change }, a design of the script's own; the open one stays as it is"],
  newDesign: ['(kind, name)', "a design of the script's own to try things on; it opens no tab"],
  saveDesign: ['(design)', 'the bytes a file would hold; a script writes no file'],
  compareWithReference: ['(design, references, opts)'],
  hullVolume: ['(design)'],
  suggestHullVolume: ['(design)'],
  memoryBreakdown: ['(design)'],
  paletteReport: ['(design, null)'],
  previewTextureImport: ['(bytes, opts)'],
  renderTexture: ['(design, null, texture, opts?)'],
  renderUV: ['(design, null, faces, opts?)'],
  uvIslands: ['(design, null, faces, layer?)'],
  drawPicture: ['(picture, opts?)'],
  render: ['(design, opts?)', 'a PNG as bytes'],
  gearInfo: ['(design, null, id)'],
  previewGear: ['(design, null, ids)'],
  findHingeLine: ['(design, part, elements)'],
  checkTurretArcs: ['(design, id, state?, stepDeg?)'],
  setStationSet: ['(stationId, change)', USE_TOOL],
  saveRoute: ['(route)', USE_TOOL],
  deleteRoute: ['(name)', USE_TOOL],
  deleteBrokenRecords: ['()', USE_TOOL],
  addOrChangeReference: ['(plane)', USE_TOOL],
  setSketch: ['(sketch)', USE_TOOL],
  removeSketch: ['(id)', USE_TOOL],
  keepSymmetric: ['(part, plane)', USE_TOOL],
  setPartsQuality: ['(quality)', USE_TOOL],
  unlinkPart: ['(id)', USE_TOOL],
  makePropLocal: ['(target)', USE_TOOL],
  relocateLibrary: ['(key, path, id)', USE_TOOL],
  // No tool's.
  facesOf: ['(design, id, state?)', 'the stored faces, each { tris: [[{ pos, ... } x 3], ...] }; its place in the list is its number'],
  openEdges: ['(faces)', 'the edges only one of the faces uses, as { a, b }: none on a closed part. faces: api.facesOf(design, id)'],
  loosePieces: ['(faces)', 'the pieces that share no corner, each a list of face numbers'],
  designExtents: ['(design)', '{ hull, model }, each { min, max }'],
  partsNamed: ['(design, name)', 'the ids of the parts with that name'],
  drawingOf: ['(null, part)', "a loft's or shape's own record, for api.editLoft"],
  isInsideHull: ['(design, point)'],
});

/** The tools whose script function has another name than theirs. */
export const FUNCTION_OF: Readonly<Record<string, string>> = Object.freeze({
  name_part: 'setPartName', check: 'checkDesign', measure: 'measureDesign', list_cuts: 'cutsOf', render_view: 'render',
});

/** The functions that change what is kept beside the design, which a script's edits don't: the tool that does, if there is one. */
export const NOT_IN_SCRIPTS: Readonly<Record<string, string | null>> = Object.freeze({
  setStationSet: 'set_station_set', saveProbe: 'save_route', deleteProbe: 'delete_route', dropStaleEntries: 'delete_broken_records',
  setReference: 'add_or_change_reference', setReferences: 'add_or_change_reference', removeReference: 'add_or_change_reference',
  setLiveSymmetry: 'keep_symmetric', unlinkPart: 'unlink_part', setSketch: 'set_sketch', setSketches: 'set_sketch', removeSketch: 'remove_sketch',
  hideFaces: 'hide_elements', showFaces: 'hide_elements', makeProp: 'define_prop', updateProp: 'define_prop', dissolveProp: 'define_prop',
  makePropLocal: 'make_prop_local', relocateLibrary: 'relocate_library', setQuality: 'set_parts_quality',
  setNewPartType: null, setGuideStep: null, setIgnored: null, putBackNotes: null,
});

/** "measure_surface" as "measureSurface", "render_u_v" as "renderUV". */
export const camel = (tool: string): string => tool.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase());

/** How a script does what the tool `tool` does, as a line; '' where nothing is to say. */
export function inScript(tool: string): string {
  const name = FUNCTION_OF[tool] ?? camel(tool);
  return Object.hasOwn(IN_SCRIPTS, name) ? `In a script: ${scriptForm(name)}` : '';
}
/** "api.openEdges(faces): the edges ..." */
export function scriptForm(name: string): string {
  const [args, more] = IN_SCRIPTS[name]!;
  return `api.${name}${args}${more ? `: ${more}` : ''}`;
}
