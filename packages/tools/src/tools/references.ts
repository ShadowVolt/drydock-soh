// SPDX-License-Identifier: MIT
// The tools for the reference pictures the user lays in the scene (the companion's reference planes): list them, look
// at one, and change them as the References panel does. A picture comes into the design's references/ folder only
// through the user's own file picker, or by a download the user approves in the app
// (add_reference_from_url, plan 1b-2b); the other tools use the pictures already there. Every picture is read through
// the session's file access, which admits the folder by the project root or by allow(design). save_design to another
// folder takes the pictures along (copyPictures). The sketches drawn over the pictures or in the view (the companion's
// sketches) are listed, drawn, erased, hidden, locked and removed here too, as the app's Annotate tool and Sketches group
// do (prior art: Blender's Annotate tool and Grease Pencil layers).
import { lstatSync } from 'node:fs';
import { basename, dirname, isAbsolute, join } from 'node:path';
import {
  newReferencePlane, newSketchId, pictureSize, pngSize, referenceFrame, REFERENCE_VIEWS, removeReference, removeSketch, resizeToLimit, scaleReference, setReference, setSketch,
  type ReferencePlane, type ReferenceView, type Sketch, type Vec3,
} from '@drydock-soh/core/api';
import { companionTool } from './companion-tool';
import { besideShip, markedOn } from './reference-views';
import { FileRefused } from '../files';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';

/** A number to two decimals with no trailing zeros, as measure gives them. */
const num = (x: number): string => {
  const r = Math.round(x * 100) / 100;
  return String(r === 0 ? 0 : r);
};
const point = (p: readonly number[]): string => `(${p.map(num).join(', ')})`;

/**
 * One plane in a line, in feet, its file in full: `ref-1: C:/ships/n/references/side.png, left side, 60.37 ft wide, centre (0, 0, 3.94) ft, 50% opaque,
 * locked, shown`. A chosen plane gives its facing too, as its picture's right and up: `chosen plane, right (0.87, 0.5, 0),
 * up (0, 0, 1)`.
 */
export function planeLine(s: Session, p: ReferencePlane): string {
  const facing = p.view === null ? `chosen plane, right ${point(p.u)}, up ${point(p.v)}` : `${p.view} side`;
  return `${p.id}: ${s.fullPath(p.file)}, ${facing}, ${num(p.widthFt)} ft wide, center ${point(p.origin)} ft, ` +
    `${Math.round(p.opacity * 100)}% opaque, ${p.locked ? 'locked' : 'not locked'}, ${p.shown ? 'shown' : 'hidden'}`;
}

/** The design's planes, or a refusal naming `tool` when no design is open. */
const planesOf = (s: Session, tool: string): readonly ReferencePlane[] => s.requireDoc(tool).companion.references;

/** The largest picture read, as the app's own. */
const MAX_PICTURE_BYTES = 64 * 1024 * 1024;

/** The plane with this id, or a refusal naming the ids there are. */
export function planeById(s: Session, tool: string, id: string): ReferencePlane {
  const planes = planesOf(s, tool);
  const p = planes.find((x) => x.id === id);
  if (!p) throw new ToolRefused(`${tool}: there is no reference plane ${id}; ${planes.length ? `the planes are ${planes.map((x) => x.id).join(', ')}` : 'the design has none'}`);
  return p;
}

/** The design's folder, or the refusal for a design with none (unsaved, and no project folder). */
function folderOf(s: Session, tool: string): string {
  const folder = s.designFolder();
  if (folder === null) throw new ToolRefused(`${tool}: the design has no folder yet, so it has no references folder; save it first`);
  return folder;
}

/**
 * A plane's picture as bytes, read through the session's files from the design's folder; refused, naming `tool` and
 * the file, when it can't be read. read_reference, render_view and fit_to_reference all read the pictures this way.
 */
export async function readPlanePicture(s: Session, tool: string, p: ReferencePlane): Promise<Uint8Array> {
  const folder = folderOf(s, tool);
  try {
    return await s.files.read(join(folder, p.file));
  } catch (e) {
    throw new ToolRefused(`${tool}: ${s.fullPath(p.file)} can't be read: ${(e as Error).message}`);
  }
}

// ------------------------------------------------------------------ list_references

const listReferences: ToolDef = {
  name: 'list_references',
  description:
    'Lists the reference pictures, one line each: id, file, view or plane, width, center, opacity, locked, shown. ' +
    'read_reference shows one; add_or_change_reference changes them.',
  inputSchema: objectSchema({}),
  async handler(s: Session, input): Promise<ToolResult> {
    readInput('list_references', {}, input);
    const planes = planesOf(s, 'list_references');
    return { text: planes.length ? planes.map((p) => planeLine(s, p)).join('\n') : 'There are no reference pictures.' };
  },
};

// ------------------------------------------------------------------ read_reference

const READ_FIELDS = {
  id: { type: 'string', description: "the plane's id, as list_references gives it ('ref-1'); with mark it may be left out, for every shown one" },
  size: { type: 'integer', description: 'longest side in pixels, 64 to 1024; 512 when left out' },
  beside: { type: 'boolean', description: 'true for the ship beside it, from the same side at the same scale' },
  mark: { type: 'array', items: { type: 'number' }, description: 'a place in the ship, [x, y, z]: lines through it are drawn on the picture' },
} as const;

const readReference: ToolDef = {
  name: 'read_reference',
  description: "One reference's picture, at most size pixels (512), with its line from list_references. Only this returns it. ",
  more: 'One reference plane\'s picture, scaled down to fit size pixels (512 when left out), with its line from list_references. Only this tool returns the picture.',
  inputSchema: objectSchema(READ_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { id, size = 512, beside, mark } = readInput('read_reference', READ_FIELDS, input);
    if (size < 64 || size > 1024) throw new ToolRefused('read_reference: size is a number of pixels from 64 to 1024');
    if (beside === true && mark !== undefined) throw new ToolRefused('read_reference: give beside or mark, not both');
    if (mark !== undefined) {
      if (mark.length !== 3 || mark.some((x) => typeof x !== 'number' || !Number.isFinite(x))) throw new ToolRefused('read_reference: mark must be three numbers, [x, y, z] in feet');
      const on = id === undefined ? planesOf(s, 'read_reference').filter((x) => x.shown) : [planeById(s, 'read_reference', id)];
      if (!on.length) throw new ToolRefused('read_reference: the design has no shown reference picture; add one with add_or_change_reference');
      return markedOn(s, on, mark as unknown as Vec3, size);
    }
    if (id === undefined) throw new ToolRefused("read_reference: id is needed (the plane's id, as list_references gives it)");
    const p = planeById(s, 'read_reference', id);
    if (beside === true) return besideShip(s, p, size);
    const bytes = await readPlanePicture(s, 'read_reference', p);
    let png: Uint8Array;
    try {
      png = resizeToLimit(bytes, size).png;
    } catch (e) {
      throw new ToolRefused(`read_reference: ${s.fullPath(p.file)} can't be read: ${(e as Error).message}`);
    }
    // A copy that owns its buffer, as every tool result carrying PNG bytes is (PR #24).
    const line = planeLine(s, p);
    return { text: line, images: [{ png: new Uint8Array(png), description: line }] };
  },
};

// ------------------------------------------------------------------ set_reference

const VIEW_CHOICES = [...REFERENCE_VIEWS, 'chosen'] as const;
const POINT = { type: 'array', items: { type: 'number' } } as const;
const SET_FIELDS = {
  id: { type: 'string', description: 'to change; left out: a new plane' },
  file: { type: 'string', description: 'for a new plane, a PNG or JPEG in the project folder, copied into the references folder unless it is there' },
  view: { type: 'string', description: "front, back, left, right, top or bottom: puts the plane on that axis view's plane; or chosen, with u and v. bottom is seen from below, nose up, so starboard is on the picture's left. A new plane goes on left when left out", schema: { type: 'string', enum: VIEW_CHOICES } },
  origin: { type: 'array', items: { type: 'number' }, description: "the picture's center, [x, y, z] in feet" },
  u: { type: 'array', items: { type: 'number' }, description: "with view: 'chosen', the picture's right, a unit vector square to v" },
  v: { type: 'array', items: { type: 'number' }, description: "with view: 'chosen', the picture's up, a unit vector square to u" },
  width_ft: { type: 'number', description: 'the width in feet, above 0; the height keeps the picture\'s aspect' },
  scale: {
    type: 'object',
    description: 'scale by two points on the picture, [right, up] feet from its center, and their real distance in feet: { a, b, real_ft }; not with width_ft',
    schema: { type: 'object', properties: { a: POINT, b: POINT, real_ft: { type: 'number' } }, required: ['a', 'b', 'real_ft'], additionalProperties: false },
  },
  opacity: { type: 'number', description: 'how solid it is drawn, 0 to 1' },
  locked: { type: 'boolean', description: 'locked planes keep their place and size' },
  shown: { type: 'boolean', description: 'whether it is drawn' },
  remove: { type: 'boolean', description: 'true, with id alone: takes the plane out (its file stays in the folder)' },
} as const;

/** The fields that move or size a plane, refused on a locked one. */
const MOVES = ['origin', 'u', 'v', 'view', 'width_ft', 'scale'] as const;

const vec = (v: unknown[], field: string): Vec3 => {
  if (v.length !== 3 || v.some((x) => typeof x !== 'number' || !Number.isFinite(x))) throw new ToolRefused(`add_or_change_reference: ${field} must be three numbers`);
  return [v[0] as number, v[1] as number, v[2] as number];
};
const pair = (v: unknown, field: string): [number, number] => {
  if (!Array.isArray(v) || v.length !== 2 || v.some((x) => typeof x !== 'number' || !Number.isFinite(x))) throw new ToolRefused(`add_or_change_reference: scale.${field} must be two numbers, [right, up] in feet`);
  return [v[0], v[1]];
};

/** A picture for a new plane: its bytes as a PNG, and its path from the design's folder, where `store` puts it unless it is there. */
interface NewPicture { png: Uint8Array; file: string; store: boolean }

/** The picture `file` names: a PNG directly in the design's references folder as it is, or any PNG or JPEG the files may read, to be copied there. */
async function pictureIn(s: Session, file: string): Promise<NewPicture> {
  const folder = folderOf(s, 'add_or_change_reference');
  // One of the design's own is named as list_references gives it, in full, or from the design's folder.
  const name = isAbsolute(file) && s.files.sameFile(dirname(file), join(folder, 'references')) ? `references/${basename(file)}` : file.replace(/\\/g, '/');
  const isLink = (path: string): boolean => lstatSync(path, { throwIfNoEntry: false })?.isSymbolicLink() === true;
  if (isLink(join(folder, 'references'))) throw new ToolRefused("add_or_change_reference: the design's references folder is a link; pictures are kept in a plain folder beside the design");
  const own = /^references\/([^/]+)$/.exec(name)?.[1];
  if (own !== undefined && own !== '.' && own !== '..') {
    const path = join(folder, 'references', own);
    if (isLink(path)) throw new ToolRefused(`add_or_change_reference: ${path} is a link; give the picture itself`);
    let png: Uint8Array | null = null;
    try {
      png = await s.files.read(path, { maxBytes: MAX_PICTURE_BYTES });
      pngSize(png);
      return { png, file: name, store: false };
    } catch (e) {
      // Not there, or no PNG: read below as any other file is.
      if (png === null && !(e instanceof FileRefused && e.missing)) throw new ToolRefused(`add_or_change_reference: ${(e as Error).message}`);
    }
  }
  let bytes: Uint8Array;
  try {
    bytes = await s.files.read(own === undefined ? file : join(folder, name), { maxBytes: MAX_PICTURE_BYTES });
  } catch (e) {
    throw new ToolRefused(`add_or_change_reference: ${(e as Error).message}`);
  }
  try {
    pictureSize(bytes);
    // As the app keeps them: PNGs, at most 4096 px a side.
    const { png } = resizeToLimit(bytes, 4096);
    return { png, file: `references/${name.split('/').pop()!.replace(/\.[^.]*$/, '')}.png`, store: true };
  } catch (e) {
    throw new ToolRefused(`add_or_change_reference: ${own === undefined ? await s.readPath(file) : join(folder, name)} can't be read: ${(e as Error).message.replace(/^\w+: /, '')}`);
  }
}

const setReferenceTool: ToolDef = {
  name: 'add_or_change_reference',
  description:
    'Adds, changes or removes a reference plane. Without id it adds one from file (a PNG or JPEG in the project folder). ' +
    'A locked plane takes no move or size until locked: false is sent.',
  more: 'Adds, changes or removes a reference plane. Without id it adds one from file, a PNG or JPEG in the project folder; a PNG copy is kept in references. Put each picture on its own side of the ship: front ahead of the bow (+y), back astern (−y), top above (+z), bottom below (−z), left to port (−x), right to starboard (+x).',
  inputSchema: objectSchema(SET_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const f = readInput('add_or_change_reference', SET_FIELDS, input);
    const doc = s.requireDoc('add_or_change_reference');
    const given = Object.keys(f).filter((k) => (f as Record<string, unknown>)[k] !== undefined);
    if (f.remove !== undefined) {
      if (f.remove !== true || f.id === undefined || given.length !== 2) throw new ToolRefused('add_or_change_reference: remove is true, with id alone');
      const p = planeById(s, 'add_or_change_reference', f.id);
      const r = await s.companionEdit(removeReference(p.id));
      return { ...r, text: `Removed ${p.id}; ${s.fullPath(p.file)} stays in the folder.` };
    }
    if (f.view !== undefined && !(VIEW_CHOICES as readonly string[]).includes(f.view)) throw new ToolRefused(`add_or_change_reference: view is one of ${VIEW_CHOICES.join(', ')}`);
    if ((f.u !== undefined || f.v !== undefined) && f.view !== 'chosen') throw new ToolRefused("add_or_change_reference: u and v go with view: 'chosen'");
    if (f.view === 'chosen' && (f.u === undefined || f.v === undefined)) throw new ToolRefused("add_or_change_reference: view: 'chosen' needs u and v");
    if (f.width_ft !== undefined && f.scale !== undefined) throw new ToolRefused('add_or_change_reference: give width_ft or scale, not both');
    if (f.width_ft !== undefined && !(f.width_ft > 0)) throw new ToolRefused('add_or_change_reference: width_ft is a number of feet above 0');
    if (f.opacity !== undefined && !(f.opacity >= 0 && f.opacity <= 1)) throw new ToolRefused('add_or_change_reference: opacity is a number from 0 to 1');

    let plane: ReferencePlane;
    let pic: NewPicture | null = null;
    if (f.id !== undefined) {
      plane = planeById(s, 'add_or_change_reference', f.id);
      if (f.file !== undefined) throw new ToolRefused("add_or_change_reference: a plane's file can't change; add a new plane for another picture");
      if (plane.locked && MOVES.some((k) => f[k] !== undefined)) throw new ToolRefused(`add_or_change_reference: ${plane.id} is locked; send locked: false first, or ask the user to unlock it`);
    } else {
      if (f.file === undefined) throw new ToolRefused("add_or_change_reference: a new plane needs file, a PNG or JPEG in the project folder, or 'references/<name>.png'");
      pic = await pictureIn(s, f.file);
      const [w, h] = pngSize(pic.png);
      // As the panel: a new plane goes on the left view unless told otherwise; a chosen one starts from the left frame too.
      const start: ReferenceView = f.view === undefined || f.view === 'chosen' ? 'left' : (f.view as ReferenceView);
      try {
        plane = newReferencePlane(doc.design, doc.companion, pic.file, start, h / w);
      } catch (e) {
        throw new ToolRefused(`add_or_change_reference: ${(e as Error).message}`);
      }
    }
    try {
      if (f.view === 'chosen') {
        const u = vec(f.u!, 'u'), v = vec(f.v!, 'v');
        const len = (a: Vec3): number => Math.hypot(a[0], a[1], a[2]);
        if (Math.abs(len(u) - 1) > 1e-6 || Math.abs(len(v) - 1) > 1e-6 || Math.abs(u[0] * v[0] + u[1] * v[1] + u[2] * v[2]) > 1e-6) {
          throw new ToolRefused('add_or_change_reference: u and v must be unit and square to each other');
        }
        plane = { ...plane, view: null, u, v };
      } else if (f.view !== undefined) plane = { ...plane, view: f.view as ReferenceView, ...referenceFrame(f.view as ReferenceView) };
      if (f.origin !== undefined) plane = { ...plane, origin: vec(f.origin, 'origin') };
      if (f.width_ft !== undefined) plane = { ...plane, widthFt: f.width_ft, heightFt: (plane.heightFt / plane.widthFt) * f.width_ft };
      if (f.scale !== undefined) {
        const sc = f.scale as { a?: unknown; b?: unknown; real_ft?: unknown };
        if (typeof sc.real_ft !== 'number' || !Number.isFinite(sc.real_ft)) throw new ToolRefused('add_or_change_reference: scale.real_ft must be a number of feet');
        plane = scaleReference(plane, pair(sc.a, 'a'), pair(sc.b, 'b'), sc.real_ft);
      }
      if (f.opacity !== undefined) plane = { ...plane, opacity: f.opacity };
      if (f.locked !== undefined) plane = { ...plane, locked: f.locked };
      if (f.shown !== undefined) plane = { ...plane, shown: f.shown };
    } catch (e) {
      if (e instanceof ToolRefused) throw e;
      throw new ToolRefused(`add_or_change_reference: ${(e as Error).message}`);
    }
    // The copy comes last, so a call refused above leaves none.
    if (pic?.store) plane = { ...plane, file: await storeReference(s, pic) };
    const r = await s.companionEdit(setReference(plane));
    const stored = s.requireDoc('add_or_change_reference').companion.references.find((p) => p.id === plane.id) ?? plane;
    return { ...r, text: `${f.id === undefined ? 'Added' : 'Changed'} ${planeLine(s, stored)}.` };
  },
};

// ------------------------------------------------------------------ add_reference_from_url

/** The most links one call takes, as the app's download takes them. */
const MAX_LINKS = 10;

const URL_FIELDS = {
  urls: { type: 'array', required: true, items: { type: 'string' }, description: `1 to ${MAX_LINKS} https links to PNG, JPEG or WebP pictures` },
  view: { type: 'string', description: 'view of the new planes; left by default', schema: { type: 'string', enum: REFERENCE_VIEWS } },
} as const;

/** add_reference_from_url's input, checked: the links and the view. The app's host checks a call with it before it downloads. */
export function urlArgs(input: unknown): { urls: string[]; view: ReferenceView } {
  const f = readInput('add_reference_from_url', URL_FIELDS, input);
  const urls = f.urls as unknown[];
  if (urls.length < 1 || urls.length > MAX_LINKS || urls.some((u) => typeof u !== 'string' || u.trim() === '')) {
    throw new ToolRefused(`add_reference_from_url: urls is a list of 1 to ${MAX_LINKS} links`);
  }
  if (f.view !== undefined && !(REFERENCE_VIEWS as readonly string[]).includes(f.view)) throw new ToolRefused(`add_reference_from_url: view is one of ${REFERENCE_VIEWS.join(', ')}`);
  return { urls: (urls as string[]).map((u) => u.trim()), view: (f.view ?? 'left') as ReferenceView };
}

const addReferenceFromUrl: ToolDef = {
  name: 'add_reference_from_url',
  description:
    `Downloads pictures from 1 to ${MAX_LINKS} https links and lays each on a new reference plane on view (left when left out). The user sees the links with their sites and sizes and picks which to download: nothing is downloaded without their yes, and a no isn't asked again. The call waits for them with no time limit, and your other calls to this design wait behind it. Answers one line a link: added, or why not. Only in the Drydock app.`,
  more:
    `Each picture is checked to be a PNG, JPEG or WebP, at most 64 MB, and kept as a PNG in the design's references folder. A link refused after its size was asked is answered only as refused before download. Links to a local-network address (localhost, a private or link-local address, a name with no dot, .local and the like), and links whose name can't be looked up, are refused before any request.`,
  inputSchema: objectSchema(URL_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { urls, view } = urlArgs(input);
    if (s.fetchPictures === null) {
      throw new ToolRefused('add_reference_from_url: this server has no window to ask the user in, so it downloads nothing. Ask the user to open the design in the Drydock app and use it there, or to add the pictures with Add picture… in its References panel.');
    }
    s.requireDoc('add_reference_from_url');
    return { text: (await s.fetchPictures(urls, view)).join('\n') };
  },
};

// ------------------------------------------------------------------ the pictures go with a save

/** The `<folder>/<name>` a companion names, as its name, or null for anything else. */
const pictureName = (file: string, folder: string): string | null => {
  const at = file.indexOf('/');
  const name = at < 0 || file.slice(0, at) !== folder ? '' : file.slice(at + 1);
  return name !== '' && !/[/\\]/.test(name) && name !== '.' && name !== '..' ? name : null;
};
/** How many `<name> 2.png`, `<name> 3.png`… are tried, as the app does. */
const MAX_NUMBERED = 999;

const sameBytes = (a: Uint8Array, b: Uint8Array): boolean => a.length === b.length && a.every((x, i) => x === b[i]);

/**
 * Puts a picture in the folder `dir` by the app's rule: a file of that name with the same bytes is reused; one with other
 * bytes is left as it is, and the picture goes in as `<name> 2.png` (or the next free number). Its path as a companion
 * has it, `<folder>/<name>`.
 */
async function storeNamed(s: Session, dir: string, folder: string, name: string, bytes: Uint8Array): Promise<string> {
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const ext = dot > 0 ? name.slice(dot) : '';
  for (let n = 1; n <= MAX_NUMBERED; n++) {
    const there = n === 1 ? name : `${stem} ${n}${ext}`;
    const to = join(dir, there);
    let old: Uint8Array | null = null;
    try {
      old = await s.files.read(to);
    } catch (e) {
      if (!(e instanceof FileRefused && e.missing)) throw e;
    }
    // A new file, written whole and never over another: one that appeared meanwhile sends it to the next number.
    if (old === null ? await s.files.writeNew(to, bytes) : sameBytes(old, bytes)) return `${folder}/${there}`;
  }
  throw new Error(`there are too many pictures named like ${name} there`);
}

/** A new plane's picture in the design's references folder: its path from the design's folder. */
async function storeReference(s: Session, pic: NewPicture): Promise<string> {
  s.requireOpen('add_or_change_reference');
  try {
    return await storeNamed(s, join(folderOf(s, 'add_or_change_reference'), 'references'), 'references', pic.file.slice('references/'.length), pic.png);
  } catch (e) {
    throw new ToolRefused(`add_or_change_reference: the picture can't be copied into the references folder: ${(e as Error).message}`);
  }
}

/**
 * A save to another folder: copies each picture `files` names from `fromDir`'s references folder to `toDir`'s, through
 * the session's files, by the app's rule (main/references.ts copyReferences; storeNamed).
 * The folders are as the files take them (relative to the project folder, or absolute). Returns the notes for pictures
 * it couldn't copy and the files stored under a new name, old path to new; a picture already where it would go is left.
 * `folder` 'textures' copies the texture list's sources the same way.
 */
export async function copyPictures(s: Session, fromDir: string, toDir: string, files: readonly string[], folder: 'references' | 'textures' = 'references'): Promise<{ notes: string[]; renamed: Record<string, string> }> {
  const notes: string[] = [];
  const renamed: Record<string, string> = {};
  const why = (e: unknown): string => (e instanceof Error ? e.message : String(e));
  for (const file of new Set(files)) {
    const name = pictureName(file, folder);
    if (name === null) {
      notes.push(`${join(fromDir, file)} wasn't copied beside the new file: it isn't a file directly in the ${folder} folder.`);
      continue;
    }
    const from = join(fromDir, folder, name);
    if (s.files.sameFile(from, join(toDir, folder, name))) continue;
    try {
      const bytes = await s.files.read(from);
      const stored = await storeNamed(s, join(toDir, folder), folder, name, bytes);
      if (stored !== file) renamed[file] = stored;
    } catch (e) {
      notes.push(`${from} wasn't copied beside the new file: ${why(e)}`);
    }
  }
  return { notes, renamed };
}

/** The folder the open design's pictures are in, as the files take it: its own file's folder, else the project folder, else null. */
export function picturesFolder(s: Session): string | null {
  return s.path !== null ? dirname(s.path) : s.projectRoot;
}

// ------------------------------------------------------------------ sketches

/** The design's sketches, or a refusal naming `tool` when no design is open. */
const sketchesOf = (s: Session, tool: string): readonly Sketch[] => s.requireDoc(tool).companion.sketches;

/**
 * One sketch in a line: `sketch-1: on reference picture ref-1, 3 strokes, shown, not locked`. A sketch on a picture
 * that is hidden says so, since it hides with the picture (sketchShown). `refs`: the companion's pictures.
 */
export function sketchLine(k: Sketch, refs: readonly ReferencePlane[] = []): string {
  const n = k.strokes.length;
  const strokes = `${n} ${n === 1 ? 'stroke' : 'strokes'}, ${k.hidden ? 'hidden' : 'shown'}, ${k.locked ? 'locked' : 'not locked'}`;
  if (k.on === 'world') return `${k.id}: in the view (world feet), ${strokes}`;
  const id = k.on.reference;
  const hiddenWith = refs.some((r) => r.id === id && !r.shown);
  return `${k.id}: on reference picture ${id}${hiddenWith ? ', which is hidden, so the sketch is too;' : ','} ${strokes}`;
}

const listSketches: ToolDef = {
  name: 'list_sketches',
  description:
    'Lists the sketches on reference pictures or in the view, one line each: id, what it is on, strokes, hidden or locked. ' +
    'set_sketch draws, erases, hides and locks them; render_view with sketches: true shows them.',
  inputSchema: objectSchema({}),
  async handler(s: Session, input): Promise<ToolResult> {
    readInput('list_sketches', {}, input);
    const list = sketchesOf(s, 'list_sketches');
    const refs = s.requireDoc('list_sketches').companion.references;
    return { text: list.length ? list.map((k) => sketchLine(k, refs)).join('\n') : 'There are no sketches.' };
  },
};

const SKETCH_FIELDS = {
  id: { type: 'string', description: "the sketch to change, like sketch-1; left out, a new sketch is made with the next id" },
  on: { type: 'string', description: "what it is drawn on: a reference picture's id (ref-1), its strokes in the picture's own frame, or 'world' for strokes in world feet. Needed for a new sketch; left out, an existing one keeps its own" },
  strokes: {
    type: 'array', items: { type: 'array', items: { type: 'array', items: { type: 'number' } } },
    description: "every stroke the sketch keeps, each two or more points: [right, up] in feet from a picture's center, or [x, y, z] in world feet. They replace the strokes it had, so to erase strokes give the rest. Needed for a new sketch; left out, an existing one keeps its own",
  },
  hidden: { type: 'boolean', description: 'true hides it in the view and in render_view; false when left out for a new sketch, else as it was' },
  locked: { type: 'boolean', description: 'true keeps its strokes from being changed until it is unlocked (unlock it in the same call to change them); false when left out for a new sketch, else as it was' },
} as const;

const setSketchTool = companionTool(
  'set_sketch',
  "Draws, erases, hides or locks a sketch, as the user's Annotate tool and the Sketches group in the app do: strokes over a reference picture, which move, turn and scale with it, or in the view. " +
    'The strokes given replace the sketch\'s own. Refused while the sketch stays locked and its strokes change, and for a picture the design has no reference of.',
  SKETCH_FIELDS,
  (v, s) => {
    const old = v.id === undefined ? undefined : sketchesOf(s, 'set_sketch').find((k) => k.id === v.id);
    if (v.id !== undefined && !old && (v.on === undefined || v.strokes === undefined)) {
      throw new ToolRefused(`set_sketch: there is no sketch ${String(v.id)}; to make one, give on and strokes`);
    }
    if (!old && v.on === undefined) throw new ToolRefused("set_sketch: on is needed for a new sketch: a reference picture's id, or 'world'");
    if (!old && v.strokes === undefined) throw new ToolRefused('set_sketch: strokes is needed for a new sketch: a list of strokes, each a list of points');
    if (v.on !== undefined && v.on !== 'world' && !/^ref-[1-9]\d*$/.test(v.on as string)) throw new ToolRefused("set_sketch: on must be a reference picture's id, like ref-1, or 'world'");
    const on: Sketch['on'] = v.on === undefined ? old!.on : v.on === 'world' ? 'world' : { reference: v.on as string };
    return setSketch({
      id: (v.id as string | undefined) ?? newSketchId(s.requireDoc('set_sketch').companion),
      on,
      strokes: (v.strokes ?? old!.strokes) as Sketch['strokes'],
      hidden: (v.hidden as boolean | undefined) ?? old?.hidden ?? false,
      locked: (v.locked as boolean | undefined) ?? old?.locked ?? false,
    });
  },
  { oneLine: true, about: (e) => (e.args[0] as Sketch).id },
);

const removeSketchTool = companionTool(
  'remove_sketch',
  'Removes a sketch and its strokes, as the bin beside it in the Sketches group does. Locked sketches can be removed too.',
  { id: { type: 'string', required: true, description: 'the sketch, like sketch-1 (list_sketches lists them)' } },
  (v) => removeSketch(v.id as string),
  { oneLine: true },
);

/**
 * The tools for the reference planes: list_references, read_reference, set_reference, add_reference_from_url; and for
 * the sketches drawn over them or in the view: list_sketches, set_sketch, remove_sketch.
 */
export const referenceTools: readonly ToolDef[] = Object.freeze([listReferences, readReference, setReferenceTool, addReferenceFromUrl, listSketches, setSketchTool, removeSketchTool]);
