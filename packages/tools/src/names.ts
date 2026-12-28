// SPDX-License-Identifier: MIT
// The names that changed. A tool, and the api function or edit of the same job, is listed under its new name, and its old
// one is accepted wherever a name is taken. The tools' own code and the core keep the old names: a name is turned into the
// old or the new one here, at the edge.
import type { Edit } from '@drydock-soh/core/api';

/**
 * Old tool name, new tool name; then, where the api has a function or an edit that does what the tool does, its old and new
 * name in apply_edits and a script. edit_room has none: the edit editRoom is another thing than the tool.
 */
export const NAMES: readonly (readonly [tool: string, listed: string, fn?: string, listedFn?: string])[] = Object.freeze([
  ['list_things', 'list_assemblies'],
  ['sample_surface', 'measure_surface', 'sampleSurface', 'measureSurface'],
  ['shape_notes', 'find_shape_faults', 'shapeNotes', 'findShapeFaults'],
  ['repair', 'fix_problem', 'repair', 'fixProblem'],
  ['volume_suggestions', 'suggest_hull_volume', 'volumeSuggestions', 'suggestHullVolume'],
  ['set_quality', 'set_parts_quality', 'setQuality', 'setPartsQuality'],
  ['crew_roles', 'list_crew_roles', 'crewRoles', 'listCrewRoles'],
  ['crew_spots', 'list_crew_spots', 'crewSpots', 'listCrewSpots'],
  ['station_sets', 'list_station_sets', 'stationSets', 'listStationSets'],
  ['explain_route', 'check_crew_route', 'explainRoute', 'checkCrewRoute'],
  ['save_probe', 'save_route', 'saveProbe', 'saveRoute'],
  ['list_probes', 'list_routes'],
  ['delete_probe', 'delete_route', 'deleteProbe', 'deleteRoute'],
  ['drop_stale_entries', 'delete_broken_records', 'dropStaleEntries', 'deleteBrokenRecords'],
  ['preview_image', 'preview_texture_import', 'previewImage', 'previewTextureImport'],
  ['measure_picture', 'measure_reference'],
  ['set_reference', 'add_or_change_reference', 'setReference', 'addOrChangeReference'],
  ['fit_to_reference', 'compare_with_reference', 'fitToReference', 'compareWithReference'],
  ['add_part', 'add_raw_part', 'addPart', 'addRawPart'],
  ['add_body', 'add_shape', 'addBody', 'addShape'],
  ['copy_parts', 'copy_parts_to_point'],
  ['add_form', 'add_loft_by_corners', 'addForm', 'addLoftByCorners'],
  ['set_form', 'edit_loft', 'setForm', 'editLoft'],
  ['convert_to_form', 'convert_to_loft', 'convertToForm', 'convertToLoft'],
  ['redraw', 'remake_from_sections', 'redraw', 'remakeFromSections'],
  ['set_stands_on', 'set_follows_loft', 'setStandsOn', 'setFollowsLoft'],
  ['set_body', 'set_line_default', 'setBody', 'setLineDefault'],
  ['set_points', 'set_shape_points', 'setPoints', 'setShapePoints'],
  ['set_lines', 'set_shape_lines', 'setLines', 'setShapeLines'],
  ['set_areas', 'set_shape_areas', 'setAreas', 'setShapeAreas'],
  ['room_to_body', 'convert_room_to_shape', 'roomToBody', 'convertRoomToShape'],
  ['wrap_hull', 'wrap_rooms_in_hull', 'wrapHull', 'wrapRoomsInHull'],
  ['set_cutter', 'change_or_remove_cut', 'setCutter', 'changeOrRemoveCut'],
  ['bridge', 'bridge_openings', 'bridge', 'bridgeOpenings'],
  ['split_lengthwise', 'split_faces_lengthwise', 'splitLengthwise', 'splitFacesLengthwise'],
  ['smooth_parts', 'shade_parts_smooth', 'smoothParts', 'shadePartsSmooth'],
  ['flatten_parts', 'shade_parts_flat', 'flattenParts', 'shadePartsFlat'],
  ['with_symmetry', 'edit_with_symmetry', 'withSymmetry', 'editWithSymmetry'],
  ['set_live_symmetry', 'keep_symmetric', 'setLiveSymmetry', 'keepSymmetric'],
  ['set_both_sides', 'keep_on_both_sides', 'setBothSides', 'keepOnBothSides'],
  ['mirror_twin', 'copy_to_other_side', 'mirrorTwin', 'copyToOtherSide'],
  ['set_part_state', 'set_door_or_gear_state', 'setPartState', 'setDoorOrGearState'],
  ['set_part_flags', 'hide_or_lock_parts', 'setPartFlags', 'hideOrLockParts'],
  ['propose_room', 'preview_room', 'proposeRoom', 'previewRoom'],
  ['edit_room', 'set_room_shape'],
  ['adopt_room', 'take_over_room', 'adoptRoom', 'takeOverRoom'],
  ['mend_room', 'fix_room'],
  ['pull_room', 'pull_room_wall', 'pullRoom', 'pullRoomWall'],
  ['arrange_contents', 'arrange_in_room'],
  ['fit_report', 'check_rooms_in_hull', 'fitReport', 'checkRoomsInHull'],
  ['dim_room_fixes', 'fix_dim_room'],
  ['add_use', 'add_station_or_berth', 'addUse', 'addStationOrBerth'],
  ['attach_use', 'attach_to_object', 'attachUse', 'attachToObject'],
  ['set_solid', 'set_collision', 'setSolid', 'setCollision'],
  ['generate_room_void', 'rebuild_room_void', 'generateRoomVoid', 'rebuildRoomVoid'],
  ['save_room', 'save_room_to_library', 'saveRoom', 'saveRoomToLibrary'],
  ['place_room', 'place_saved_room', 'placeRoom', 'placeSavedRoom'],
  ['set_link', 'set_room_joint'],
  ['remove_link', 'delete_room_joint'],
  ['close_gap', 'rejoin_rooms', 'closeGap', 'rejoinRooms'],
  ['set_lift_stops', 'set_raw_lift_stops', 'setLiftStops', 'setRawLiftStops'],
  ['add_door', 'add_vanishing_door', 'addDoor', 'addVanishingDoor'],
  ['make_door_from_part', 'make_vanishing_door', 'makeDoorFromPart', 'makeVanishingDoor'],
  ['add_door_between', 'add_door_to_raw_rooms', 'addDoorBetween', 'addDoorToRawRooms'],
  ['make_window_from_part', 'make_canopy_window', 'makeWindowFromPart', 'makeCanopyWindow'],
  ['add_landing_gear', 'add_vanishing_gear', 'addLandingGear', 'addVanishingGear'],
  ['gear_defaults', 'preview_gear', 'gearDefaults', 'previewGear'],
  ['gear_hinge', 'find_hinge_line', 'gearHinge', 'findHingeLine'],
  ['take_out_gear', 'take_gear_apart', 'takeOutGear', 'takeGearApart'],
  ['turret_piece', 'edit_turret_piece'],
  ['turret_sweep', 'check_turret_arcs', 'turretSweep', 'checkTurretArcs'],
  ['set_finish', 'paint_faces', 'setFinish', 'paintFaces'],
  ['tie_to_system', 'set_system_effect', 'tieToSystem', 'setSystemEffect'],
  ['make_lens', 'make_ship_light', 'makeLens', 'makeShipLight'],
  ['move_slot', 'move_palette_slot', 'moveSlot', 'movePaletteSlot'],
  ['merge_slots', 'merge_palette_slots', 'mergeSlots', 'mergePaletteSlots'],
  ['free_slot', 'free_palette_slot', 'freeSlot', 'freePaletteSlot'],
  ['pin_slot', 'pin_palette_slot', 'pinSlot', 'pinPaletteSlot'],
  ['start_stack', 'start_texture_layers', 'startStack', 'startTextureLayers'],
  ['resize_stack', 'resize_texture_layers', 'resizeStack', 'resizeTextureLayers'],
  ['commit_textures', 'commit_all_textures', 'commitTextures', 'commitAllTextures'],
  ['bake_textures', 'paint_atlas_sheet'],
  ['set_detail', 'set_texel_detail', 'setDetail', 'setTexelDetail'],
  ['sheet_info', 'list_sheets_and_marks'],
  ['snap_to_strip', 'snap_u_vs_to_strip', 'snapToStrip', 'snapUVsToStrip'],
  ['add_mark', 'add_lettering', 'addMark', 'addLettering'],
  ['set_mark', 'set_lettering', 'setMark', 'setLettering'],
  ['set_overlay', 'set_follows_hull', 'setOverlay', 'setFollowsHull'],
  ['set_prop', 'define_prop'],
]);

const TOOLS: ReadonlyMap<string, string> = new Map(NAMES.map(([tool, listed]) => [tool, listed]));
const WITH_FN = NAMES.filter((r) => r[2] !== undefined);
const LISTED_FN: ReadonlyMap<string, string> = new Map(WITH_FN.map((r) => [r[2]!, r[3]!]));
const CORE_FN: ReadonlyMap<string, string> = new Map(WITH_FN.map((r) => [r[3]!, r[2]!]));

/** The name a tool is listed under, for its old name or that one; any other name as it is. */
export const toolName = (name: string): string => TOOLS.get(name) ?? name;

/** The core's name of an api function or edit, for its new name or that one; any other name as it is. */
export const coreName = (name: string): string => CORE_FN.get(name) ?? name;

/** The name an api function or edit is listed under, for the core's; any other name as it is. */
export const scriptName = (name: string): string => LISTED_FN.get(name) ?? name;

/** A list of api names as a caller is told them: each under its new name, once, sorted. */
export const listedNames = (names: readonly string[]): string[] => [...new Set(names.map(scriptName))].sort();

/** The edits whose arguments hold further edits. */
const WRAPPERS: ReadonlySet<string> = new Set(['withSymmetry', 'withLinked']);

/** The tools that are one edit of another name, by the name a script and apply_edits have for them, and that edit. */
export const AS_EDIT: Readonly<Record<string, (args: readonly unknown[]) => Edit>> = Object.freeze({
  namePart: (a) => ({ op: 'setPartName', args: a }) as unknown as Edit,
  uniteParts: ([id, other]) => ({ op: 'cutPart', args: [id, { part: other }, { mode: 'union' }] }) as unknown as Edit,
  replaceLoft: ([part, spec, clearCuts]) => ({ op: 'addSectionLoft', args: [spec, { replace: part, ...(clearCuts === true ? { clearCuts } : {}) }] }) as unknown as Edit,
});

/** `edit` as the core reads it: its name, and those of the edits it wraps. What is no edit is left for the core to refuse. */
export function coreEdit(edit: Edit): Edit {
  const e = edit as { op?: unknown; args?: unknown } | null;
  if (typeof e?.op !== 'string') return edit;
  if (Object.hasOwn(AS_EDIT, e.op) && Array.isArray(e.args)) return AS_EDIT[e.op]!(e.args);
  const op = coreName(e.op);
  const wrapped = WRAPPERS.has(op) && Array.isArray(e.args);
  if (op === e.op && !wrapped) return edit;
  const args = wrapped ? (e.args as unknown[]).map((a) => (Array.isArray(a) ? a.map((x) => coreEdit(x as Edit)) : a)) : e.args;
  return { ...e, op, args } as Edit;
}

/** Old names by the new: tools and api functions in one. */
const RENAMED: ReadonlyMap<string, string> = new Map([...NAMES.map(([tool, listed]) => [tool, listed] as const), ...WITH_FN.map((r) => [r[2]!, r[3]!] as const)].filter(([a, b]) => a !== b));
/** Old names that are plain words (repair, bridge, redraw): a name only where they are written as a call. */
const PLAIN: readonly string[] = [...RENAMED.keys()].filter((n) => /^[a-z]+$/.test(n));
const MARKED: readonly string[] = [...RENAMED.keys()].filter((n) => !PLAIN.includes(n));
/** Not inside a longer word, a path or a file's name. */
const OLD_NAME = new RegExp(`(?<![\\w/\\\\-])(?:(?:${MARKED.join('|')})(?![\\w/\\\\-]|\\.\\w)|(?:${PLAIN.join('|')})(?=\\(| needs its ))|(?<=\\bedit \\d+ \\()(?:${PLAIN.join('|')})(?=\\))`, 'g');

/**
 * `text`, a refusal or a warning, with the tools and edits named as they are called now. `own` are the builder's words
 * (part, room and texture names), which stay as they are.
 */
export function inNewNames(text: string, own: readonly string[] = []): string {
  // The longest first, so that one name inside another doesn't cut it in two.
  const kept = own.filter((w) => w.search(OLD_NAME) >= 0).sort((a, b) => b.length - a.length);
  if (kept.length) {
    const w = kept[0]!;
    return text.split(w).map((piece) => inNewNames(piece, kept.slice(1))).join(w);
  }
  return text
    // The edit list, which names every edit by its old name.
    .replace(/(there is no edit named [^;]*; the edits are )([\w, ]+)/g, (_all, head: string, list: string) => head + listedNames(list.split(', ')).join(', '))
    .replace(OLD_NAME, (n) => RENAMED.get(n)!)
    .replace(/\bsaved probe/g, 'saved route')
    .replace(/\bprobe's name/g, "route's name");
}
