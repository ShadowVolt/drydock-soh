// SPDX-License-Identifier: MIT
// A design as the api gives it: an object that stands for a design in the module, whose fields are made when they are
// read. SWITCH.md, "Identity", is what this file keeps to.
//
// - Its fields are own, enumerable getters, so `{ ...d, name }`, `Object.keys` and a structured clone work as on a plain
//   object. What they give is a plain value with no handle, and crosses whole.
// - A Part is such an object too, its `faces` made apart from the rest of it.
// - What an edit left alone is the same object after it: the palette and its images, the list of parts, a part, its faces.
// - Nothing here is frozen or copied: a caller must not change what it is given, as before.
import type { Handle } from '../wire';
import { dropLater, isLive, op, stand } from './core';
import type { DesignHeadOut } from './ops';
import { Known } from './plain';
import type { Design, Face, PaletteSlot, Part } from './types/api';

/** What was read of a design so far. */
interface DesignRead {
  readonly rev: number;
  head: DesignHeadOut | null;
  palette: readonly PaletteSlot[] | null;
  headRest: Uint8Array | null;
  list: PartsRead | null;
}
/** A list of parts, which designs share for as long as no part changed. */
interface PartsRead {
  readonly parts: Part[];
  /** By id, the last place that has it; made when first asked. */
  byId: Map<number, number> | null;
}
/** What was read of a part so far, and where the rest can be read: the newest design the part was met in. */
interface PartRead {
  from: Design;
  at: number;
  readonly mesh: number;
  fields: Omit<Part, 'faces'> | null;
  /** Held by the part, so that a single face somebody kept stays the one its part gives. */
  faces: Face[] | null;
  answers: Map<string, unknown> | null;
}

const designRead = new WeakMap<object, DesignRead>();
const partRead = new WeakMap<object, PartRead>();
/** The lists of faces made here: of the module's own making, so nobody has changed them. */
const ownFaces = new WeakSet<object>();

const designs = new Known<Design>();
const lists = new Known<PartsRead>();
const parts = new Known<Part>();
const meshes = new Known<Face[]>();
const images = new Known<Uint8Array>();
/** By what it shows: the same palette is one object, whatever else of the design's head changed. */
const palettes = new Map<string, WeakRef<readonly PaletteSlot[]>>();

/** Everything known of the instance before (core.ts `restart`): its numbers mean other things in the next one. */
export function forgetDesigns(): void {
  for (const k of [designs, lists, parts, meshes, images]) k.clear();
  palettes.clear();
}

// ------------------------------------------------------------------ a design

function readOf(d: object): DesignRead {
  const r = designRead.get(d);
  if (!r) throw new TypeError("this isn't a design of the core's: a field of one is read on the design itself");
  return r;
}
const headOf = (d: Design): DesignHeadOut => (readOf(d).head ??= op('read.head', { design: d }));

/** An image of the palette or the thumbnail, by its number: the same bytes object for the same image, over all designs. */
function imageOf(d: Design, slot: number, rev: number): Uint8Array | null {
  return images.get(rev) ?? images.set(rev, op('read.image', { design: d, slot })!);
}

function paletteOf(d: Design): readonly PaletteSlot[] {
  const r = readOf(d);
  if (r.palette) return r.palette;
  const { slots } = headOf(d);
  const key = JSON.stringify(slots.map((s) => [s.texLibId, s.image, s.imageName]));
  let l = palettes.get(key)?.deref();
  if (!l) {
    l = slots.map((s, i) => ({ texLibId: s.texLibId, image: s.image ? imageOf(d, i, s.image) : null, imageName: s.imageName }));
    if (palettes.size > 64) for (const [k, w] of palettes) if (!w.deref()) palettes.delete(k);
    palettes.set(key, new WeakRef(l));
  }
  return (r.palette = l);
}

const field = (get: (this: Design) => unknown): PropertyDescriptor => ({ get, enumerable: true, configurable: true });
/** In the order the format's own object has them. */
const DESIGN_FIELDS: PropertyDescriptorMap = {
  designType: field(function () { return headOf(this).designType; }),
  id: field(function () { return headOf(this).id; }),
  name: field(function () { return headOf(this).name; }),
  archId: field(function () { return headOf(this).archId; }),
  archName: field(function () { return headOf(this).archName; }),
  verState: field(function () { return headOf(this).verState; }),
  // The whole header written out, images and all: made for whoever asks for it alone.
  headRest: field(function () { return (readOf(this).headRest ??= op('read.headRest', { design: this })); }),
  palette: field(function () { return paletteOf(this); }),
  typeVersion: field(function () { return headOf(this).typeVersion; }),
  pre: field(function () { return headOf(this).pre; }),
  parts: field(function () { return partsOf(this); }),
  tail: field(function () { return headOf(this).tail; }),
};

/** The object for a design's handle: the one there is for its `rev`, when somebody still holds it (the new handle is then let go), or a new one. */
export function designOf(handle: Handle): Design {
  const had = designs.get(handle.rev);
  if (had && isLive(had)) {
    dropLater(handle);
    return had;
  }
  const d = stand(Object.defineProperties({}, DESIGN_FIELDS) as Design, handle);
  designRead.set(d, { rev: handle.rev, head: null, palette: null, headRest: null, list: null });
  return designs.set(handle.rev, d);
}

/** Whether an object stands for a design of this instance (a plain design doesn't, nor one that was let go). */
export const isHeld = (d: object): boolean => designRead.has(d) && isLive(d);

// ------------------------------------------------------------------ its parts

const KINDS = ['list', 'quad', 'state', 'path'] as const;

/** The parts of `d`, a list made once: each the very object an earlier design of this instance had for the same part. */
export function partsOf(d: Design): readonly Part[] {
  const r = designRead.get(d);
  return r ? listOf(d, r).parts : d.parts;
}

function listOf(d: Design, r: DesignRead): PartsRead {
  if (r.list) return r.list;
  const { parts: rev } = headOf(d);
  const had = lists.get(rev);
  if (had) {
    had.parts.forEach((p, i) => readFrom(p, d, i));
    return (r.list = had);
  }
  const c = op('read.parts', { design: d });
  const made: Part[] = new Array(c.id.length);
  for (let i = 0; i < made.length; i++) {
    const p = parts.get(c.rev[i]!);
    if (p) readFrom(p, d, i);
    made[i] = p ?? parts.set(c.rev[i]!, newPart(d, i, c.id[i]!, c.type[i]!, c.kind[i]!, c.has[i]!, c.mesh[i]!));
  }
  return (r.list = lists.set(rev, { parts: made, byId: null }));
}

/** From now on the rest of `p` is read out of `d`, so that no older design is kept alive for it. */
function readFrom(p: Part, d: Design, at: number): void {
  const r = partRead.get(p)!;
  r.from = d;
  r.at = at;
}

/** Before `d` is let go (core.ts `drop`): a part another design has too is read there from now on. */
export function handPartsOn(d: Design): void {
  const mine = designRead.get(d)?.list;
  if (!mine) return;
  for (const other of designs.live()) {
    const list = other === d || !isLive(other) ? null : designRead.get(other)!.list;
    list?.parts.forEach((p, i) => {
      if (partRead.get(p)!.from === d) readFrom(p, other, i);
    });
  }
}

const fieldsOf = (p: Part): Omit<Part, 'faces'> => {
  const r = partRead.get(p)!;
  return (r.fields ??= op('read.part', { design: r.from, index: r.at }));
};
function facesIn(p: Part): Face[] {
  const r = partRead.get(p)!;
  if (r.faces) return r.faces;
  // A part with no faces of its own (a door, a path) has an empty list, its own.
  let l = r.mesh ? meshes.get(r.mesh) : [];
  if (!l) l = meshes.set(r.mesh, op('read.faces', { design: r.from, index: r.at }) as Face[]);
  ownFaces.add(l);
  return (r.faces = l);
}

const ofPart = (get: (this: Part) => unknown): PropertyDescriptor => ({ get, enumerable: true, configurable: true });
const HEADER = ofPart(function () { return fieldsOf(this).header; });
const READ_VERSION = ofPart(function () { return fieldsOf(this).readVersion; });
const FACES = ofPart(function () { return facesIn(this); });
const SUFFIX = ofPart(function () { return fieldsOf(this).suffix; });
const BODY = ofPart(function () { return fieldsOf(this).body; });
const STORED_TYPE = ofPart(function () { return fieldsOf(this).storedType; });

function newPart(from: Design, at: number, id: number, type: number, kind: number, has: number, mesh: number): Part {
  // In the order format/parts.ts gives them; the two that may be missing are missing here too.
  const p = { id, type } as { -readonly [K in keyof Part]: Part[K] };
  Object.defineProperty(p, 'header', HEADER);
  if (has & 2) Object.defineProperty(p, 'readVersion', READ_VERSION);
  p.kind = KINDS[kind]!;
  Object.defineProperty(p, 'faces', FACES);
  Object.defineProperty(p, 'suffix', SUFFIX);
  Object.defineProperty(p, 'body', BODY);
  if (has & 1) Object.defineProperty(p, 'storedType', STORED_TYPE);
  partRead.set(p, { from, at, mesh, fields: null, faces: null, answers: null });
  return p;
}

/** The part of `d` an id names (the last of that id in the file), or null; `getPart`. */
export function partOf(d: Design, id: number): Part | null {
  const r = designRead.get(d);
  if (!r) {
    for (let i = d.parts.length - 1; i >= 0; i--) if (d.parts[i]!.id === id) return d.parts[i]!;
    return null;
  }
  const l = listOf(d, r);
  l.byId ??= new Map(l.parts.map((p, i) => [p.id, i]));
  const at = l.byId.get(id);
  return at === undefined ? null : l.parts[at]!;
}

// ------------------------------------------------------------------ for the api's calls (calls.ts)

/** Whether a value is the module's own and unchanged, so that it needs no copy when it is kept. */
export const isOwn = (v: object): boolean => ownFaces.has(v) || partRead.has(v);

/**
 * `p` without its faces, for a call that reads none of them: a part crosses whole, and a hull's faces may be a hundred
 * thousand. A plain part goes as it is, so that its own faults are refused in words.
 */
export const withoutFaces = (p: Part): Part => {
  if (p === null || typeof p !== 'object' || !partRead.has(p)) return p;
  return { ...fieldsOf(p), faces: [] };
};

/**
 * The answer about part `id` of `d` that depends on that part alone, kept with the part, so that asking again gives the
 * very same object, as the design's own faces were. `ask` works it out, given the part where there is one; about a plain
 * design's it is asked each time.
 */
export function keptWithPart<T>(d: Design, id: number, key: string, ask: (p: Part | null) => T): T {
  const can = d !== null && typeof d === 'object' && Number.isInteger(id) && (isHeld(d) || (!designRead.has(d) && Array.isArray(d.parts)));
  const p = can ? partOf(d, id) : null;
  const r = p && partRead.get(p);
  if (!r) return ask(p);
  const kept = (r.answers ??= new Map());
  if (!kept.has(key)) kept.set(key, ask(p));
  return kept.get(key) as T;
}
