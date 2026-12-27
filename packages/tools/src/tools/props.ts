// SPDX-License-Identifier: MIT
// The prop tools: Claude's side of the prop library. list_props reads a library and the design's placed props,
// place_prop places a prop linked or appended, reload_library and relocate_library keep linked props following their
// library, make_prop_local cuts the link, and set_prop makes, redefines and dissolves props in a library design.
// revert_prop_overrides and duplicate_placed_props are generated from the core's edits (edits.ts), not written here.
// Every change goes through the Session, which hands the core the design's companion, so each is one undo step with
// the core's notes in the answer. Library paths are taken from the design's folder, and the core is given the ref
// relative to it, as the app keeps them.
//
// Prior art: place_kit (a library read from a file, listed when nothing is placed), and Blender's Link, Append,
// Make Local and Reload (a library read again by path).
import { readFile } from 'node:fs/promises';
import { dirname, isAbsolute, join, relative, resolve } from 'node:path';
import {
  companionPathOf, dissolveProp, EMPTY_COMPANION, libraryOf, loadDesign, makeProp, makePropLocal, PART_TYPES, placedPropsOf, placedRooms, placeProps, propOverrides, propsIn,
  placeRoom, propStatus, relocateLibrary, savedRooms, saveRoom, updateProp, updateProps,
  type Companion, type Design, type LibraryInput, type LibraryRef, type Mat4, type PartOverride, type PropListing, type PropStatus, type Vec3,
} from '@drydock-soh/core/api';
import { furnitureUrl, op } from '@drydock-soh/core-rs';
import { splitSoh } from '../companion-inside';
import { FileRefused } from '../files';
import { questions } from '../questions';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { companionTool } from './companion-tool';
import { pairOf, roomNamed, roomStep, roomTool } from './room-tool';

const NL = '\n';
const plural = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;
const num = (x: number): string => String(Math.round(x * 100) / 100);

/** The library file the project keeps its props in. */
const LIBRARY_FILE = 'Props.SoH';
/** The name `library` takes for Drydock's furniture set, which ships with Drydock. No file has it, so the user's own are never hidden. */
const FURNITURE = 'drydock:furniture';
const FURNITURE_NAME = "Drydock's furniture set";
/** Who makes a library: the app asks the user before it writes one beside their ships (main/prop-library.ts createLibraryFiles), so no tool does. */
const MADE_BY = 'The user makes the library, once for a project: in the Drydock app, File > Prop Library > Open Prop Library. No tool does, so ask them.';

/** The part ids as a short run: "part 41", "parts 41 to 44", "parts 41, 43 and 44". */
function partsText(ids: readonly number[]): string {
  const sorted = [...ids].sort((a, b) => a - b);
  if (sorted.length === 1) return `part ${sorted[0]}`;
  if (sorted.length > 2 && sorted.every((id, i) => id === sorted[0]! + i)) return `parts ${sorted[0]} to ${sorted[sorted.length - 1]}`;
  return `parts ${sorted.slice(0, -1).join(', ')} and ${sorted[sorted.length - 1]}`;
}

/** A library as a tool read it: the core's input (its path is the ref, relative to the design's folder), and the file's own path. */
interface ReadLibrary {
  readonly input: LibraryInput;
  readonly file: string;
}

/** Where the open design is: its folder, or the project folder for an untitled one. Refuses when neither is known. */
function folderOf(s: Session, tool: string): string {
  const folder = s.designFolder();
  if (folder === null) throw new ToolRefused(`${tool}: this design has no folder yet and no project folder is open, so a library path can't be taken from anywhere; save the design or open a project folder first`);
  return folder;
}

/** The ref a file at `abs` has from the design's folder: / between names, or a refusal when no such path exists (another drive). */
function refOf(s: Session, tool: string, abs: string): string {
  const rel = relative(folderOf(s, tool), abs);
  if (rel === '' || isAbsolute(rel)) throw new ToolRefused(`${tool}: ${abs} can't be reached by a relative path from this design's folder, and library paths are kept relative`);
  return rel.split(/[\\/]/).join('/');
}

/** Reads the library design at `abs` with its companion, as the core takes it. Refuses a file or companion it can't read. */
async function readLibraryAt(s: Session, tool: string, abs: string): Promise<ReadLibrary> {
  const { is, design: bytes, text } = splitSoh(await s.files.read(abs));
  let design = loadDesign(bytes);
  let companion: Companion;
  if (is === 'newer' || is === 'damaged') {
    throw new ToolRefused(`${tool}: what Drydock keeps inside ${abs} couldn't be read (${is === 'newer' ? 'a newer Drydock wrote it' : 'it is damaged'}), so its props can't be told`);
  }
  try {
    // A library last saved before companions were kept inside has its own beside it.
    const r = op('inside.takeIn', { design: design as never, text: text ?? new TextDecoder().decode(await s.files.read(companionPathOf(abs))) });
    if (!r.readable) throw new ToolRefused(`${tool}: the companion of ${abs} couldn't be read (${r.warnings.join('; ') || 'it is damaged'}), so its props can't be told`);
    design = r.design as unknown as typeof design;
    companion = r.companion as unknown as Companion;
  } catch (e) {
    if (!(e instanceof FileRefused && e.missing)) throw e;
    companion = EMPTY_COMPANION as Companion;
  }
  const layers = await s.libraryLayers(abs, companion as LibraryInput['companion']);
  return { input: { design, companion, path: refOf(s, tool, abs), ...(Object.keys(layers).length ? { layers } : {}) }, file: abs };
}

/** Drydock's own set, from the copy beside the core: there with any project or none, outside the folders the file rules are about. */
async function readFurniture(): Promise<ReadLibrary> {
  const { design: bytes, text } = splitSoh(new Uint8Array(await readFile(furnitureUrl('Furniture.SoH'))));
  const r = op('inside.takeIn', { design: loadDesign(bytes) as never, text: text! });
  const input: LibraryInput = { design: r.design as unknown as Design, companion: r.companion as unknown as Companion, path: FURNITURE_NAME, whole: true };
  return { input, file: '' };
}

/** The file for `given` (from the design's folder), or for the default library when it is left out. */
async function libraryFile(s: Session, tool: string, given: string | undefined): Promise<string> {
  if (given !== undefined) return resolve(folderOf(s, tool), given);
  // The project's library is in its root; a design outside a project looks beside itself.
  const candidates = [...new Set([s.projectRoot, s.designFolder()].filter((p): p is string => p !== null).map((p) => resolve(join(p, LIBRARY_FILE))))];
  if (candidates.length === 0) throw new ToolRefused(`${tool}: no project folder is open and this design has no folder, so there is no ${LIBRARY_FILE} to look for; name the library`);
  for (const c of candidates) {
    try {
      await s.files.read(c);
      return c;
    } catch (e) {
      if (!(e instanceof FileRefused && e.missing)) throw e;
    }
  }
  throw new ToolRefused(`${tool}: there is no ${candidates.join(' or ')}. ${MADE_BY} Or name another library`);
}

async function readLibrary(s: Session, tool: string, given: string | undefined): Promise<ReadLibrary> {
  return given === FURNITURE ? readFurniture() : readLibraryAt(s, tool, await libraryFile(s, tool, given));
}

/** What an answer calls a library: its file's full path, or Drydock's own set by its name. */
const nameOf = (l: ReadLibrary): string => l.file || l.input.path;

/** A library ref by its key ('lib-1') or its path, as the design holds them. */
function refByName(s: Session, tool: string, name: string): { key: string; ref: LibraryRef } {
  const { libraries } = placedPropsOf(s.requireDoc(tool).companion as Companion);
  const keys = Object.keys(libraries);
  if (Object.hasOwn(libraries, name)) return { key: name, ref: libraries[name]! };
  const folder = s.designFolder();
  const hit = keys.find((k) => {
    const ref = libraries[k]!;
    if (ref.path === name) return true;
    if (folder === null) return false;
    try {
      return s.files.sameFile(resolve(folder, ref.path), resolve(folder, name));
    } catch {
      return false;
    }
  });
  if (hit === undefined) {
    throw new ToolRefused(`${tool}: this design places no props from ${JSON.stringify(name)}${keys.length ? `; its libraries are ${keys.map((k) => `${k} (${s.fullPath(libraries[k]!.path)})`).join(', ')}` : ' (it places no linked props)'}`);
  }
  return { key: hit, ref: libraries[hit]! };
}

/** The library a ref leads to as read now, or why it couldn't be read (the design keeps the last known parts then). */
async function readRef(s: Session, tool: string, ref: LibraryRef): Promise<{ lib: ReadLibrary } | { why: string }> {
  const folder = folderOf(s, tool);
  try {
    return { lib: await readLibraryAt(s, tool, resolve(folder, ref.path)) };
  } catch (e) {
    return { why: e instanceof Error ? e.message.replace(new RegExp(`^${tool}: `), '') : String(e) };
  }
}

/** The status in words. */
const STATUS_WORDS: Readonly<Record<PropStatus, string>> = {
  current: 'current',
  outOfDate: 'out of date',
  missing: 'library missing',
  otherLibrary: 'a different library is at its path',
  notInLibrary: 'not in the library any more',
};

// ------------------------------------------------------------------ list_props

const LIST_FIELDS = {
  library: { type: 'string', description: `the prop library design (.SoH), from this design's folder; left out, ${LIBRARY_FILE} in the project folder, else beside the design. "${FURNITURE}": ${FURNITURE_NAME}` },
} as const;

const listPropsTool: ToolDef = {
  name: 'list_props',
  description:
    `Lists the props of a prop library (by default ${LIBRARY_FILE} in the project folder): each one's key, name, part count and size, and why it can't be placed, if it can't. ` +
    `${FURNITURE_NAME} (beds, seats, tables, lockers, crates and more) is always there too, as library "${FURNITURE}". ` +
    "Then lists this design's placed props: their library and prop, their parts, whether each is current, out of date or its library is missing, and which parts have paint or shape overrides. Changes nothing.",
  inputSchema: objectSchema(LIST_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('list_props', LIST_FIELDS, input);
    const doc = s.requireDoc('list_props');
    const lines: string[] = [];
    let found: ReadLibrary | null = null;
    try {
      found = await readLibrary(s, 'list_props', f.library);
    } catch (e) {
      // Asked for by name, a library that can't be read is the answer; looked for by default, none is a plain fact.
      if (f.library !== undefined || !(e instanceof ToolRefused)) throw e;
      lines.push(e.message.replace(/^list_props: /, 'No library: '));
    }
    if (found !== null) {
      const l = libraryOf(found.input.companion);
      if (l === null) lines.push(`${nameOf(found)} isn't a prop library: its companion holds no props.`);
      else {
        const props = propsIn(found.input);
        lines.push(`${nameOf(found)}: ${plural(props.length, 'prop')}.`);
        for (const p of props) lines.push(propLine(p));
      }
    }
    if (f.library !== FURNITURE) lines.push(`${FURNITURE_NAME} is there too: list_props with library "${FURNITURE}".`);
    // The design's placed props.
    const placed = placedPropsOf(doc.companion as Companion);
    const keys = Object.keys(placed.placed);
    if (keys.length === 0) lines.push('This design places no linked props.');
    else {
      const statusByRef = new Map<string, Readonly<Record<string, PropStatus>>>();
      const reasons = new Map<string, string>();
      for (const [refKey, ref] of Object.entries(placed.libraries)) {
        const r = await readRef(s, 'list_props', ref);
        if ('why' in r) reasons.set(refKey, r.why);
        statusByRef.set(refKey, propStatus(doc.companion as Companion, refKey, 'lib' in r ? r.lib.input : null));
      }
      const overrides = propOverrides(doc.design as Design, doc.companion as Companion);
      lines.push(`This design's placed props (${keys.length}):`);
      // A library that couldn't be read is said once, not on every prop that comes from it.
      for (const [refKey, why] of reasons) lines.push(`The library ${s.fullPath(placed.libraries[refKey]!.path)} (${refKey}) couldn't be read: ${why}.`);
      for (const k of keys) {
        const p = placed.placed[k]!;
        const ref = placed.libraries[p.library]!;
        const name = ref.cache[p.prop]?.name ?? p.prop;
        const status = statusByRef.get(p.library)?.[k] ?? 'missing';
        const over = p.parts.flatMap((part) => {
          const o = overrides.get(part.id);
          return o ? [`part ${part.id} ${overrideWords(o)}`] : [];
        });
        lines.push(
          `- ${k}: "${name}" (${p.prop}) from ${s.fullPath(ref.path)}, ${p.parts.length ? partsText(p.parts.map((x) => x.id)) : 'no parts'}, ${STATUS_WORDS[status]}, ` +
          `${over.length ? `overrides: ${over.join(', ')}` : 'no overrides'}.`,
        );
      }
    }
    return { text: lines.join(NL) };
  },
};

/** What a placed part's override changed, for list_props: "shape", "paint", "module", "crew spot", or a list of them ("shape, paint and module"). */
function overrideWords(o: PartOverride): string {
  const kinds = ([['shape', 'shape'], ['paint', 'paint'], ['module', 'module'], ['spots', 'crew spot']] as const).filter(([k]) => o[k] === true).map(([, w]) => w);
  return kinds.length < 2 ? (kinds[0] ?? 'shape') : `${kinds.slice(0, -1).join(', ')} and ${kinds.at(-1)}`;
}

/** One listed prop: key, name, parts, size, and why it can't be placed. */
function propLine(p: PropListing): string {
  const size = [0, 1, 2].map((a) => num(p.bounds.max[a]! - p.bounds.min[a]!)).join(' x ');
  return `- ${p.key} "${p.name}": ${plural(p.partIds.length, 'part')}, ${size} ft${p.problem ? `. Can't be placed: ${p.problem}` : ''}.`;
}

// ------------------------------------------------------------------ place_prop

const PLACE_FIELDS = {
  prop: { type: 'string', required: true, description: "the prop's key ('prop-1') or its name, as list_props gives them" },
  at: { type: 'array', items: { type: 'number' }, description: "where the prop's box bottom center goes, [x, y, z] in feet; the 3D cursor when left out. Not with matrix" },
  matrix: { type: 'array', items: { type: 'number' }, description: "a row-major 4x4 matrix (16 numbers, the move in entries 3, 7 and 11) from the prop's own frame to the design, as transform_parts takes; not with at" },
  linked: { type: 'boolean', description: 'true (the default) keeps the prop linked to its library, so it follows later changes; false appends plain parts with no link' },
  room_group: { type: 'string', description: "the room group the prop's room parts (decor, a door's doorway void and lining) take; for a door prop, its front side's. Left out: the room holding the prop's middle (in a doorway, the room on the side of the door the middle stands on), or for a door prop the room found on its front side" },
  back_group: { type: 'string', description: "a door prop's back side room group; the room found behind the door when left out. Refused for any other prop" },
  library: LIST_FIELDS.library,
} as const;

/** Whether any of the parts `ids` is a door. */
function holdsDoor(d: Design, ids: readonly number[]): boolean {
  const { id, type } = questions.partTable(d);
  return Array.from(id).some((x, i) => type[i] === PART_TYPES.Door && ids.includes(x));
}

/** The point the placement puts the prop's box bottom center at. */
const bottomCenter = (p: PropListing): Vec3 => [(p.bounds.min[0]! + p.bounds.max[0]!) / 2, (p.bounds.min[1]! + p.bounds.max[1]!) / 2, p.bounds.min[2]!];

const placePropTool: ToolDef = {
  name: 'place_prop',
  description:
    "Places a prop from a prop library, its box's bottom center on `at` (the 3D cursor when left out). Linked (the default), the placed parts follow the library; linked: false makes plain parts. Not for a prop library design. " +
    `${FURNITURE_NAME} (library "${FURNITURE}") is always there; its pieces are plain parts, not linked.`,
  more: "For linked parts, reload_library brings later changes of the library in and keeps the design's own paint and shape. Its room parts join the room it stands in unless room_group says otherwise; a door prop brings its doorway and walk path and joins the rooms on its two sides. Its pictures go onto shared palette sheets, none twice, and the reply gives the slots in use. " +
    "The room is the one holding the prop's middle (in a doorway, the room on the side of the door the middle stands on). A door prop places a whole door with its doorway void, lining and walk path, and takes room_group for its front side and back_group for its back, by default the rooms found on each side. A side with no room keeps the library's groups, with a note. A door's walk path isn't joined to the rooms' paths: generate_walk_paths joins it.",
  inputSchema: objectSchema(PLACE_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('place_prop', PLACE_FIELDS, input);
    const doc = s.requireDoc('place_prop');
    if (f.at !== undefined && f.matrix !== undefined) throw new ToolRefused('place_prop: give at or matrix, not both');
    const numbers = (name: string, v: unknown[], n: number): number[] => {
      if (v.length !== n || !v.every((x) => typeof x === 'number' && Number.isFinite(x))) throw new ToolRefused(`place_prop: ${name} must be ${n} numbers`);
      return v as number[];
    };
    const at = f.at === undefined ? undefined : (numbers('at', f.at, 3) as unknown as Vec3);
    const given = f.matrix === undefined ? undefined : numbers('matrix', f.matrix, 16);
    const furniture = f.library === FURNITURE;
    if (furniture && f.linked === true) throw new ToolRefused(`place_prop: the pieces of ${FURNITURE_NAME} are placed as plain parts, with no link to a library; leave linked out`);
    const lib = await readLibrary(s, 'place_prop', f.library);
    // The props are listed to find the key a name stands for (and to say why one can't be placed); a file with no library
    // key lists none, and core then refuses the prop in its own words.
    const listing = libraryOf(lib.input.companion) === null ? [] : propsIn(lib.input);
    const hit = listing.find((p) => p.key === f.prop) ?? listing.find((p) => p.name === f.prop);
    const key = hit?.key ?? f.prop;
    if (hit?.problem) throw new ToolRefused(`place_prop: the prop "${hit.name}" can't be placed: ${hit.problem}`);
    // Where it goes: the box bottom center on `at` (the 3D cursor by default), as the app's Add > Prop panel does it.
    const base = hit ? bottomCenter(hit) : ([0, 0, 0] as Vec3);
    const target = at ?? doc.cursor;
    const matrix = (given ?? [1, 0, 0, target[0] - base[0], 0, 1, 0, target[1] - base[1], 0, 0, 1, target[2] - base[2], 0, 0, 0, 1]) as unknown as Mat4;
    const design = doc.design as Design;
    // The rooms every way of placing gives (core's placedRooms): a side with no room keeps the library's group.
    const rooms = hit ? placedRooms(design, lib.input, key, matrix, doc.companion as Companion) : null;
    const isDoor = hit !== undefined && holdsDoor(lib.input.design, hit.partIds);
    if (f.back_group !== undefined && !isDoor) throw new ToolRefused('place_prop: back_group is for a door prop; this prop holds no door');
    const roomGroup = f.room_group ?? rooms?.room ?? null;
    const backGroup = f.back_group ?? rooms?.back ?? null;
    const linked = !furniture && f.linked !== false;
    const label = linked || furniture ? 'place prop' : 'append prop';
    const r = await s.edit(label, [placeProps(lib.input, [{ prop: key, matrix, roomGroup, ...(isDoor ? { backGroup } : {}) }], linked)]);
    const name = hit?.name ?? key;
    const said = `${linked || furniture ? 'Placed' : 'Appended'} prop "${name}" (${key}) from ${nameOf(lib)}${linked ? ', linked' : ''}${r.changed?.length ? `: ${partsText(r.changed)}` : ''}.`;
    const [, ...rest] = r.text.split(NL);
    return { ...r, text: [said, ...rest].join(NL) };
  },
};

// ------------------------------------------------------------------ make_prop_local

const LOCAL_FIELDS = {
  part: { type: 'integer', description: 'one placed part, by part id: it stops following its library and becomes a plain part' },
  placed: { type: 'string', description: "a whole placed prop, by its key ('placed-1', as list_props gives it): all its parts become plain parts" },
} as const;

const makePropLocalTool = ((): ToolDef => {
  const tool = companionTool(
    'make_prop_local',
    'Cuts the link of a placed prop to its library (Blender\'s Make Local): its parts stay as they are and become plain parts that library changes no longer reach. Give exactly one of part and placed. ' +
      'revert_prop_overrides is the way back to following without cutting the link.',
    LOCAL_FIELDS,
    (v) => {
      const hasPart = v.part !== undefined, hasPlaced = v.placed !== undefined;
      if (hasPart === hasPlaced) throw new ToolRefused('make_prop_local: give exactly one of part (a placed part) and placed (a placed prop)');
      return makePropLocal(hasPart ? { part: v.part as number } : { placed: v.placed as string });
    },
  );
  return tool;
})();

// ------------------------------------------------------------------ reload_library

const RELOAD_FIELDS = {
  library: { type: 'string', description: "only this library (its path or ref key, as list_props shows), else every library the design places props from" },
} as const;

/** Reads each library the design's refs name (or only `only`) and brings the linked props up to them, as one undo step. */
async function reload(s: Session, tool: string, only?: readonly string[]): Promise<ToolResult> {
  const doc = s.requireDoc(tool);
  const { libraries } = placedPropsOf(doc.companion as Companion);
  const keys = only ?? Object.keys(libraries);
  if (keys.length === 0) return { text: 'This design places no linked props, so there is no library to reload.' };
  const libs: Record<string, LibraryInput> = {};
  const skipped: string[] = [];
  for (const k of keys) {
    const ref = libraries[k]!;
    const r = await readRef(s, tool, ref);
    if ('lib' in r) libs[k] = r.lib.input;
    else skipped.push(`Couldn't read ${s.fullPath(ref.path)} (${r.why}), so its props stay as last read.`);
  }
  const before = { design: doc.design, companion: doc.companion };
  const r = Object.keys(libs).length ? await s.edit('update props', [updateProps(libs)]) : null;
  const unchanged = r === null || (doc.design === before.design && doc.companion === before.companion);
  const lead = unchanged && r?.warnings?.length ? 'No prop was changed; the notes say which could not be brought up to date.' : unchanged ? (skipped.length ? 'The props of the libraries that could be read are up to date.' : 'Every prop is up to date.') : r.text.split(NL)[0]!;
  const rest = r === null ? [] : unchanged ? [] : r.text.split(NL).slice(1);
  return { ...(r ?? {}), text: [lead, ...skipped, ...rest].join(NL) };
}

const reloadLibraryTool: ToolDef = {
  name: 'reload_library',
  description:
    "Reads each prop library the design's linked props come from and brings the props up to date with it: shapes and paint follow the library, local paint and shape overrides stay, and the notes say what changed, what was kept and what couldn't follow. " +
    'Says every prop is up to date, and changes nothing, when nothing in the libraries changed. A library that can\'t be read leaves its props as last read.',
  inputSchema: objectSchema(RELOAD_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('reload_library', RELOAD_FIELDS, input);
    s.requireDoc('reload_library');
    return reload(s, 'reload_library', f.library === undefined ? undefined : [refByName(s, 'reload_library', f.library).key]);
  },
};

// ------------------------------------------------------------------ relocate_library

const RELOCATE_FIELDS = {
  library: { type: 'string', required: true, description: "the library to point elsewhere: its ref key ('lib-1') or its old path, as list_props shows" },
  to: { type: 'string', required: true, description: "the library's new place, from this design's folder: the same library (same id), moved or renamed" },
} as const;

const relocateLibraryTool: ToolDef = {
  name: 'relocate_library',
  description:
    "Points a design's library at a new path, for a library file that moved or was renamed, then reloads it. The file there must be the same library (the same id); another library is refused. " +
    "The linked props stay linked and keep the design's overrides. Relocating is one undo step and the reload after it another.",
  inputSchema: objectSchema(RELOCATE_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('relocate_library', RELOCATE_FIELDS, input);
    s.requireDoc('relocate_library');
    const { key } = refByName(s, 'relocate_library', f.library);
    const lib = await readLibraryAt(s, 'relocate_library', resolve(folderOf(s, 'relocate_library'), f.to));
    // The id of the file at the new path, not the ref's own: core refuses another library's.
    const id = libraryOf(lib.input.companion)?.id;
    if (id === undefined) throw new ToolRefused(`relocate_library: ${nameOf(lib)} isn't a prop library: its companion holds no props`);
    s.requireDoc('relocate_library');
    const moved = await s.companionEdit(relocateLibrary(key, lib.input.path, id));
    const doc = s.requireDoc('relocate_library');
    const afterMove = { design: doc.design, companion: doc.companion };
    const read = await reload(s, 'relocate_library', [key]);
    const updated = doc.design !== afterMove.design || doc.companion !== afterMove.companion;
    const steps = updated ? ' That took 2 undo steps: Relocate Library, then Update Props.' : ' That took 1 undo step: Relocate Library.';
    return { ...read, text: [moved.text.split(NL)[0]!.replace(/\.$/, '') + ` (${key} now ${nameOf(lib)}).${steps}`, read.text].join(NL), warnings: [...(moved.warnings ?? []), ...(read.warnings ?? [])] };
  },
};

// ------------------------------------------------------------------ set_prop

const SET_FIELDS = {
  name: { type: 'string', required: true, description: "the prop's name; when dissolving it isn't used" },
  ids: { type: 'array', schema: { anyOf: [{ type: 'array', items: { type: 'integer' } }, { type: 'null' }] }, description: 'the parts the prop holds, by part id in this library design; null dissolves the prop named by prop (its parts stay)' },
  prop: { type: 'string', description: "an existing prop's key ('prop-1') to redefine as ids or to dissolve; left out, a new prop is made" },
} as const;

const setPropTool: ToolDef = {
  name: 'define_prop',
  description:
    'In a prop library design, makes a prop from parts (name and ids), redefines an existing prop as other parts (name, ids and prop: its key and its links stay, and the notes name the parts joining and leaving), or dissolves one (ids null and prop: its parts stay). ' +
    'A door brings its doorway void, lining and walk path. Refused in a design that is not a prop library, for a part already in a prop (when making one), and for parts a prop can\'t hold.',
  inputSchema: objectSchema(SET_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const raw = (input ?? {}) as Record<string, unknown>;
    // ids may be null here: that is the call, not a field left out.
    const dissolving = Object.hasOwn(raw, 'ids') && raw.ids === null;
    const f = readInput('define_prop', SET_FIELDS, dissolving ? { ...raw, ids: undefined } : raw);
    const doc = s.requireDoc('define_prop');
    if (libraryOf(doc.companion as Companion) === null) throw new ToolRefused(`define_prop: the open design isn't a prop library. open_design it (${LIBRARY_FILE} in the project folder). ${MADE_BY} Nothing was changed.`);
    const keysBefore = new Set(Object.keys(libraryOf(doc.companion as Companion)?.props ?? {}));
    if (dissolving) {
      if (f.prop === undefined) throw new ToolRefused('define_prop: ids null dissolves a prop, so prop (its key) is needed');
      return finish(await s.companionEdit(dissolveProp(f.prop)), f.name, f.prop);
    }
    if (f.ids === undefined) throw new ToolRefused('define_prop: ids is needed: the parts the prop holds, or null with prop to dissolve one');
    const ids = f.ids as number[];
    if (!ids.every((id) => Number.isInteger(id))) throw new ToolRefused('define_prop: ids must be whole part ids');
    const r = await s.companionEdit(f.prop === undefined ? makeProp(f.name, ids) : updateProp(f.prop, f.name, ids, []));
    // A new prop's key is the one the library didn't have: Claude needs it to redefine or dissolve the prop later.
    const made = Object.keys(libraryOf(s.requireDoc('define_prop').companion as Companion)?.props ?? {}).find((k) => !keysBefore.has(k));
    return finish(r, f.name, f.prop ?? made);
  },
};

/** The answer's first line says which prop it was, by key and name. */
function finish(r: ToolResult, name: string, prop: string | undefined): ToolResult {
  const [first, ...rest] = r.text.split(NL);
  return { ...r, text: [`${first!.replace(/\.$/, '')} (${prop === undefined ? `"${name}"` : `${prop} "${name}"`}).`, ...rest].join(NL) };
}

// ------------------------------------------------------------------ saved rooms

const saveRoomTool = roomTool(
  'save_room_to_library',
  'Keeps one room, or several with the joints between them, as a saved room of a prop library, with what stands in them, or takes in what stands in a saved room now. The open design must be the library (open_design it); ' +
    'for rooms of a ship, save the ship first and give its file as from. One undo step in the library, which save_design then writes.',
  {
    rooms: { type: 'array', required: true, items: { type: 'string' }, description: 'their names, in the ship they are in' },
    name: { type: 'string', required: true, description: "the saved room's name" },
    from: { type: 'string', description: "the ship file the rooms are in, from this library's folder; left out, they are the library's own" },
    shared: { type: 'array', items: { type: 'string' }, description: 'names of things that every copy keeps as they are, without numbers' },
  },
  async (s, v) => {
    const tool = 'save_room_to_library';
    if (libraryOf(pairOf(s, tool).companion) === null) throw new ToolRefused('save_room_to_library: the open design is not a prop library. Save the ship, open_design the library (Props.SoH), and call save_room_to_library with from set to the ship file. ' + `${MADE_BY} Nothing was changed.`);
    // With the pictures of its layers, so that painted sheets come with them.
    let from: LibraryInput | undefined;
    if (v.from !== undefined) {
      from = (await readLibraryAt(s, tool, resolve(folderOf(s, tool), v.from))).input;
    }
    const source = from ?? pairOf(s, tool);
    const refs = (v.rooms as string[]).map((name) => {
      const { row } = roomNamed(tool, source.design, source.companion, name);
      if (row.key === null) throw new ToolRefused(`save_room_to_library: ${row.name} was made outside Drydock. Take it over with take_over_room first. Nothing was changed.`);
      return row.key;
    });
    return roomStep(s, tool, 'Save room', [saveRoom(refs, v.name, { ...(from ? { from } : {}), ...(v.shared === undefined ? {} : { shared: v.shared as string[] }) })], () => `Saved room "${v.name}" is in this library. save_design makes it available to ships.`);
  },
);

const placeRoomTool = roomTool(
  'place_saved_room',
  "Places a saved room of a prop library (list_props lists it among the props) as rooms of this ship, with names of their own, linked so that it follows the library unless linked is false. at is where the middle of its first room's floor goes.",
  {
    prop: { type: 'string', required: true, description: "the saved room's name or key" },
    at: { type: 'array', description: 'the 3D cursor when left out', schema: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 } },
    turn_deg: { type: 'number', description: 'turned about the up axis' },
    name: { type: 'string', description: "the room's name here" },
    mirror: { type: 'boolean', description: "true: the room's left and right change places, before the turn" },
    linked: { type: 'boolean', description: 'false: plain rooms that follow no library' },
    library: PLACE_FIELDS.library,
  },
  async (s, v) => {
    const tool = 'place_saved_room';
    const lib = await readLibrary(s, tool, v.library);
    const all = savedRooms(lib.input.design, lib.input.companion);
    const hit = all.find((r) => r.prop === v.prop) ?? all.find((r) => r.name === v.prop);
    if (!hit) throw new ToolRefused(`place_saved_room: ${nameOf(lib)} has no saved room "${v.prop}"${all.length ? `; it has ${all.map((r) => r.name).join(', ')}` : ''}. Nothing was changed.`);
    const [x, y, z] = (v.at as number[] | undefined) ?? s.requireDoc(tool).cursor;
    const turn = ((v.turn_deg ?? 0) * Math.PI) / 180;
    const [c, sin] = [Math.cos(turn), Math.sin(turn)];
    const side = v.mirror === true ? -1 : 1;
    const at = [side * c, -sin, 0, x!, side * sin, c, 0, y!, 0, 0, 1, z!, 0, 0, 0, 1] as unknown as Mat4;
    const how = { ...(v.name === undefined ? {} : { name: v.name }), ...(v.linked === undefined ? {} : { linked: v.linked }) };
    return roomStep(s, tool, 'Place room', [placeRoom(lib.input, hit.prop, at, how)], () => `Placed saved room "${hit.name}" from ${nameOf(lib)}.`);
  },
);

/** The prop tools (revert_prop_overrides and duplicate_placed_props are the edits' own, generated). */
export const propTools: readonly ToolDef[] = Object.freeze([listPropsTool, placePropTool, makePropLocalTool, reloadLibraryTool, relocateLibraryTool, setPropTool, saveRoomTool, placeRoomTool]);
