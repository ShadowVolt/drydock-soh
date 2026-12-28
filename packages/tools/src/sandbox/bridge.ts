// SPDX-License-Identifier: MIT
// The host side of the script sandbox's bridge: which api names a script may call, the plain-data wire format values
// cross in, and the per-run state (the working design and companion, the designs the script holds by handle, each
// with its companion, and the edits it made).
//
// Values cross as a JSON string and a list of byte buffers, never as objects: nothing the host owns is handed to the
// sandbox, and nothing the sandbox makes is used by the host without being parsed from text first. Four things JSON
// can't carry are tagged as one-key objects whose key starts with a NUL character:
//   { "\u0000b": i }  bytes: the i-th buffer of the list (a Uint8Array on either side)
//   { "\u0000d": i }  a design, held by the host; the sandbox sees only the handle. 0 is the working design.
//   { "\u0000n": s }  a number JSON can't write: "NaN", "Infinity" or "-Infinity"
// A design never enters the sandbox (spec 11-22 §5.5: the design stays outside it).
//
// The host's own work for a run is budgeted here (ScriptBudget): the sandbox's time limit is checked between api calls,
// not inside one, and the host's memory is outside the sandbox's cap, so a call that would draw a large image, take a
// lot of bytes or leave the run holding many designs is refused before it runs, with a message naming the limit. The core
// builders refuse a single call past MAX_SHAPE_TRIANGLES before building; the bridge adds up the triangles a run's calls
// return and its edits add to the working design, and refuses builder and edit calls once that total is spent.
import * as api from '@drydock-soh/core/api';
import { EDIT_OPS, EMPTY_COMPANION, HOST_ONLY, MAX_SHAPE_TRIANGLES, pictureSize, TEXTURE_OPTION_SCHEMAS, texturePixels, type Companion, type Design, type Edit, type TextureKind } from '@drydock-soh/core/api';
import { HIDDEN, LOCKED, questions, type Pair, type Step } from '../questions';
import { refuseOnKeptRoom } from '../kept-walls';
import { AS_EDIT, coreEdit, coreName, NAMES, scriptName } from '../names';
import { NOT_IN_SCRIPTS } from '../script-help';
import { surfaceRays } from '../tools/sample';
import { Trial, type PrepareEdits } from './trial';

export const TAG_BYTES = '\u0000b';
export const TAG_DESIGN = '\u0000d';
export const TAG_NUMBER = '\u0000n';
export const TAG_BIGINT = '\u0000i';

/** A value on the wire: JSON text and the byte buffers its bytes tags point into. */
export interface Wire {
  json: string;
  bytes: Uint8Array[];
}

const exported = Object.entries(api as Record<string, unknown>).filter(([name]) => !HOST_ONLY.includes(name));

/** The api functions a script calls, by name (every api export but HOST_ONLY's that is a function). */
const FUNCTIONS = new Map<string, (...args: unknown[]) => unknown>(
  exported.filter(([, v]) => typeof v === 'function') as [string, (...args: unknown[]) => unknown][],
);
// A function or edit that has a new name answers to both.
for (const [, , fn, listed] of NAMES) if (fn && FUNCTIONS.has(fn)) FUNCTIONS.set(listed!, FUNCTIONS.get(fn)!);
for (const name of Object.keys(AS_EDIT)) FUNCTIONS.set(name, (...args) => AS_EDIT[name]!(args));
/** The parts of a design, as list_parts lists them. */
function listParts({ design, companion }: Pair): unknown[] {
  const t = questions.partTable(design);
  return Array.from(t.id, (id, i) => ({
    id, type: api.partTypeName(t.type[i]!), name: api.partName(companion, id), group: t.group[i] ? t.groups[t.group[i]! - 1]! : '', hidden: (t.flags[i]! & HIDDEN) !== 0, locked: (t.flags[i]! & LOCKED) !== 0,
  }));
}
FUNCTIONS.set('listParts', () => {
  throw new Error('api.listParts(design) takes a design');
});
/** The api's data exports (constants and tables), by name. */
const DATA: ReadonlyMap<string, unknown> = new Map(exported.filter(([, v]) => typeof v !== 'function'));
/** The functions whose answer is an edit to make. */
const EDIT_NAMES: ReadonlySet<string> = new Set([...EDIT_OPS, 'setPartName', ...Object.keys(AS_EDIT)]);

/** The api functions whose companion argument may be left out, or given as null where more follow it, and its place: a script's call gets the design's own. */
const COMPANION_AT: Readonly<Record<string, number>> = Object.freeze({
  formState: 1, stationSets: 1, stationSetOf: 2, turretSetSides: 2, placedRooms: 4,
  uvIslands: 1, markSpot: 1, flatAreas: 1, previewPanelLines: 1, renderTexture: 1,
  trimOf: 1, stripsOfFaces: 1, placementOf: 1, proposeTrim: 1, stripRun: 1, tooTall: 1, bestStrips: 1,
  cutsOf: 1, partsNamed: 2,
  roomCost: 1, paletteReport: 1, renderUV: 1, gearInfo: 1, gearDefaults: 1,
});

/** The api function names a script can call, sorted, old and new (run_script lists the new: listedNames). */
export const SCRIPT_FUNCTIONS: readonly string[] = Object.freeze([...FUNCTIONS.keys()].sort());
/** The api data names a script can read, sorted. */
export const SCRIPT_DATA: readonly string[] = Object.freeze([...DATA.keys()].sort());

const MAX_DEPTH = 256;

/** What one run may ask of the host, past the sandbox's own time and memory limits. */
export interface ScriptBudget {
  /** Designs the run holds handles to, besides the working design. */
  heldDesigns: number;
  /** Those designs' size in memory, estimated (questions.weight), in bytes. */
  heldBytes: number;
  /** Pixels one image call may draw (a render, contact sheet, texture, screen or marking sheet). */
  callPixels: number;
  /** Pixels the run's image calls may draw in all. */
  runPixels: number;
  /** What the run's drawPicture calls may come to in all: each picture's pixels times its steps. */
  runStepPixels: number;
  /**
   * Pixels the PNG and JPEG images in one api call's arguments come to once decoded, each counted from its header (width x
   * height) before the call is made, whatever the function.
   */
  callImagePixels: number;
  /** Pixels the PNG and JPEG images passed to the api over the run come to once decoded. */
  runImagePixels: number;
  /** Bytes (Uint8Array arguments) one api call may be passed. */
  callBytes: number;
  /** Bytes the run may pass to the api in all. */
  runBytes: number;
  /**
   * Triangles the run may build in all: those in every faces value an api call returns, and those its edits add to the
   * working design (a state part's meshes, held as bytes, at 288 bytes a triangle).
   */
  runTriangles: number;
}

/**
 * The budget (rulings in the Task 8 report, fix round 1). Measured on the main machine: a 512 px render of the AEC
 * Draco takes about 0.4 s and the slowest texture kinds about 0.8 s at 512 px, against 1.3 s and 3 s at 1024 px; the
 * Draco is about 18 MB in memory once loaded.
 *
 * runTriangles is four times MAX_SHAPE_TRIANGLES (Drydock's safety limit, ten times what the game can hold, which is also the most one call may
 * build). A script's faces live in the sandbox's 64 MB too, which holds a few tens of thousands of triangles at once, so
 * a script that builds a large design builds it in pieces, adding each as an edit: every piece is then counted twice
 * (built, then added), and intermediate steps (a shape, then its array, then the array's mirror) are counted each time.
 * Four budgets leave room to build a design up to the game's limit that way, and still stop a loop of builds or copies
 * after a bounded amount of host work. The host keeps no builder result after the call.
 *
 * callImagePixels is 2^25, half the core's own MAX_IMAGE_PIXELS a call (which also counts the sheets a call draws),
 * set when a palette at the game's old 28,000,000-byte memory limit held at most 28 million indexed pixels; a full
 * palette of 15 images of 2048 px (about 63 million) now takes more than one call. runImagePixels is 2^26, two such calls. A 4,083 px square 1-bit PNG is about 2 KB and decodes to
 * 16.7 million pixels (64 MiB as RGBA, about 3 s here), so bytes alone don't bound this.
 */
export const SCRIPT_BUDGET: Readonly<ScriptBudget> = Object.freeze({
  heldDesigns: 16,
  heldBytes: 128 * 1024 * 1024,
  callPixels: 512 * 512,
  runPixels: 4 * 512 * 512,
  // Twenty steps at 1024 x 1024, about a second by the core's own reckoning; draw_picture draws past it, apart from the window.
  runStepPixels: 20 * 1024 * 1024,
  callImagePixels: 2 ** 25,
  runImagePixels: 2 ** 26,
  callBytes: 8 * 1024 * 1024,
  runBytes: 32 * 1024 * 1024,
  runTriangles: 4 * MAX_SHAPE_TRIANGLES,
});

const count = (n: number): string => Math.round(n).toLocaleString('en-US');

/** A positive finite number, or `dflt`. */
const num = (v: unknown, dflt: number): number => (typeof v === 'number' && Number.isFinite(v) && v > 0 ? v : dflt);
const bag = (v: unknown): Record<string, unknown> => (v !== null && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : {});

/**
 * The pixels an image call would draw, from its arguments, before it runs; null for a call that draws no image. A
 * missing size takes the call's default. A texture's comes from the core (texturePixels): for text, whose width follows
 * from the text, an allowance for the text's length. The call counts a drawn texture's real size once it is made.
 */
function pixelsOf(name: string, args: readonly unknown[]): number | null {
  switch (name) {
    case 'render': case 'renderWithNotes': case 'renderWithDescription':
      return num(bag(args[1]).size, 768) ** 2;
    case 'contactSheet': case 'contactSheetWithNotes': case 'contactSheetWithDescription':
      return (Array.isArray(args[1]) ? Math.max(1, args[1].length) : 1) * num(bag(args[2]).size, 512) ** 2;
    case 'renderScreen': {
      const o = bag(args[2]);
      return num(o.width, 512) * num(o.height, 512);
    }
    case 'tileNoise':
      return num(args[0], 1) * num(args[1], 1);
    case 'pictureZoom':
      return num(bag(args[2]).maxSide, 1024) ** 2;
    case 'markingLayer':
      return num(bag(args[2]).imagePx, 512) ** 2;
    case 'generateTexture': {
      // A kind the core doesn't have draws nothing: generateTexture refuses it.
      const kind = args[0];
      if (typeof kind !== 'string' || !Object.hasOwn(TEXTURE_OPTION_SCHEMAS, kind)) return null;
      return texturePixels(kind as TextureKind, bag(args[1]) as never);
    }
    default:
      return null;
  }
}

/** A picture's pixels times its steps, for drawPicture; 0 for one it refuses. */
function stepPixelsOf(picture: unknown): number {
  const p = bag(picture);
  return num(p.width, 0) * num(p.height, 0) * (Array.isArray(p.steps) ? p.steps.length : 0);
}

/** The api functions that return new faces: the shape builders and those that make faces from faces. */
const FACE_BUILDERS: readonly string[] = [
  'box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'extrude', 'loft', 'revolve', 'mesh', 'mirror', 'array', 'radialArray', 'reverseFacing',
  'screenPlate', 'sectionLoft', 'sliceFaces', 'booleanFaces', 'mergeFlatFaces', 'plateFaces', 'loopCutFaces', 'pushPullFaces', 'insetFaces', 'subdivideFaces',
  'bevelFaces', 'filletFaces', 'symmetrizeFaces', 'bridgeFaces', 'deformFaces', 'decimateFaces', 'shellFaces',
];
/** The calls refused once a run's triangles are spent: the builders and every edit. */
const BUILDS: ReadonlySet<string> = new Set([...FACE_BUILDERS, ...EDIT_OPS, ...Object.keys(AS_EDIT)]);

/** A face as the api gives one: a list of triangles and its attribute bytes. */
const isFace = (x: object): boolean => Array.isArray((x as { tris?: unknown }).tris) && (x as { attr?: unknown }).attr instanceof Uint8Array;

/** The triangles in the faces anywhere in an api result, designs aside (they are held by handle and budgeted so). */
function trianglesIn(x: unknown, depth = 0): number {
  if (depth > MAX_DEPTH || x === null || typeof x !== 'object' || x instanceof Uint8Array) return 0;
  let n = 0;
  if (Array.isArray(x)) {
    for (const v of x) n += trianglesIn(v, depth + 1);
    return n;
  }
  if (isFace(x)) return (x as { tris: unknown[] }).tris.length;
  if (questions.isDesign(x)) return 0;
  for (const v of Object.values(x)) n += trianglesIn(v, depth + 1);
  return n;
}

/** The bytes (Uint8Arrays) in a call's arguments, designs aside: the script passes a handle, and walking one reads all of it. */
function bytesIn(x: unknown, depth = 0): number {
  if (x instanceof Uint8Array) return x.length;
  if (depth > MAX_DEPTH || x === null || typeof x !== 'object' || questions.isDesign(x)) return 0;
  let n = 0;
  for (const v of Array.isArray(x) ? x : Object.values(x)) n += bytesIn(v, depth + 1);
  return n;
}

const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/** A PNG's width times its height, from its IHDR (the first chunk); null for bytes that aren't a PNG with IHDR first. */
function pngPixels(b: Uint8Array): number | null {
  if (b.length < 24 || PNG_SIGNATURE.some((v, i) => b[i] !== v)) return null;
  if (b[12] !== 0x49 || b[13] !== 0x48 || b[14] !== 0x44 || b[15] !== 0x52) return null;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  return v.getUint32(16) * v.getUint32(20);
}

/** A JPEG's width times its height, from its header; null for bytes that are none, and for one the core won't unpack. */
function jpegPixels(b: Uint8Array): number | null {
  if (b[0] !== 0xff || b[1] !== 0xd8 || b[2] !== 0xff) return null;
  try {
    const [w, h] = pictureSize(b);
    return w * h;
  } catch {
    return null;
  }
}

/** The pixels a readPicture call would give the script; null for one the core refuses. */
function pixelsGiven([file, opts]: readonly unknown[]): number | null {
  if (!(file instanceof Uint8Array)) return null;
  const { region, maxSide } = bag(opts);
  try {
    const [w, h] = Array.isArray(region) ? [num(region[2], 0), num(region[3], 0)] : pictureSize(file);
    return w * h * Math.min(1, num(maxSide, Infinity) / Math.max(w, h)) ** 2;
  } catch {
    return null;
  }
}

/** The pixels the PNGs and JPEGs in a call's arguments come to once decoded, each distinct byte list counted once; designs aside, as in bytesIn. */
function imagePixelsIn(x: unknown, seen = new Set<Uint8Array>(), depth = 0): number {
  if (x instanceof Uint8Array) {
    if (seen.has(x)) return 0;
    seen.add(x);
    return pngPixels(x) ?? jpegPixels(x) ?? 0;
  }
  if (depth > MAX_DEPTH || x === null || typeof x !== 'object' || questions.isDesign(x)) return 0;
  let n = 0;
  for (const v of Array.isArray(x) ? x : Object.values(x)) n += imagePixelsIn(v, seen, depth + 1);
  return n;
}

/** One script run's state on the host side. */
export class Bridge {
  private readonly trial: Trial;
  /** The designs the script holds handles to, each with its companion; handle 0 is the working pair, whatever it is now. */
  private readonly held: Pair[];
  /** The companions of the designs in the call under way: those passed in, then those made. */
  private readonly companions = new Map<Design, Companion>();
  private heldSize = 0;
  private pixels = 0;
  private stepPixels = 0;
  private bytes = 0;
  private imagePixels = 0;
  private triangles = 0;
  /** What the script asked for and didn't get, though it went on. */
  private readonly notes = new Set<string>();
  /** The triangles, as questions.triangles counts them, of the design the script's edits so far give: before the rebuild, for those not built yet. */
  private workingTriangles: number;

  /**
   * `start` and `open.companion` are the design and companion the script starts on: the working pair until the script's
   * first edit. `open.prepare` is what the session does to edits before it runs them, and `open.unkept` why no name can be kept, if none can.
   */
  constructor(
    start: Design,
    private readonly budget: Readonly<ScriptBudget> = SCRIPT_BUDGET,
    private readonly open: { companion?: Companion; prepare?: PrepareEdits; unkept?: string | null } = {},
  ) {
    const pair = { design: start, companion: open.companion ?? EMPTY_COMPANION };
    this.trial = new Trial(pair, open.prepare);
    this.held = [pair];
    this.workingTriangles = questions.triangles(start);
  }

  /** The edits as the script was given them back, before the session prepared them. */
  readonly ran: Edit[] = [];

  /** The edits the script made, in order, the ones not built yet among them. */
  get edits(): readonly Edit[] {
    return this.trial.edits;
  }

  /** The script's edits as its undo step runs them, a step for each group (trial.ts). finish() builds the last one. */
  get steps(): readonly Step[] {
    return this.trial.steps;
  }

  /** The numbers its edits freed and gave to new parts. */
  get again(): readonly number[] {
    return this.trial.again;
  }

  /** What wasn't done of what the script asked for: the refusals of the groups that were dropped when it read the design, and its notes. */
  get dropped(): readonly string[] {
    return [...this.trial.dropped, ...this.notes];
  }

  /** Builds the edits made since the script last read the design, throwing what the build refuses. */
  finish(): void {
    this.read();
  }

  /** The working pair, with the edits since the last read built into it. A refused group is dropped and its refusal thrown. */
  private read(): Pair {
    const was = this.trial.lastRead;
    try {
      const pair = this.trial.read((d) => this.countAdded(d, 'the edits made since the script last read the design'));
      this.held[0] = pair;
      return pair;
    } catch (e) {
      this.workingTriangles = questions.triangles(was.design);
      throw e;
    }
  }

  /** Counts the triangles `d` has past the working design's, refusing it once the run's are spent. */
  private countAdded(d: Design, what: string, end = ''): void {
    const now = questions.triangles(d);
    const added = now - this.workingTriangles;
    const had = this.triangles;
    if (added > 0) {
      this.triangles += added;
      if (this.triangles > this.budget.runTriangles) {
        throw new Error(
          `${what} added ${count(added)} triangles to the design, and a script may build at most ${count(this.budget.runTriangles)} in all; ` +
            `this run had built ${count(had)} before${end}`,
        );
      }
    }
    this.workingTriangles = now;
  }

  /** What the run has used of its budget so far. */
  get spent(): { pixels: number; bytes: number; imagePixels: number; heldDesigns: number; heldBytes: number; triangles: number } {
    return { pixels: this.pixels, bytes: this.bytes, imagePixels: this.imagePixels, heldDesigns: this.held.length - 1, heldBytes: this.heldSize, triangles: this.triangles };
  }

  /** The design as the script's edits so far have left it. Builds the edits since the last read, as a script's read does. */
  get working(): Design {
    return this.read().design;
  }

  /** The companion as the script's edits so far have left it, built as `working` is. */
  get workingCompanion(): Companion {
    return this.read().companion;
  }

  private companionOf(d: Design): Companion {
    return this.companions.get(d) ?? this.held.find((h) => h.design === d)?.companion ?? EMPTY_COMPANION;
  }

  /**
   * The api call itself, with the companion of the design it is given: applyEdit and applyEdits run as one step on the
   * pair, and a function that may take a companion gets it when the script passes none.
   */
  private answer(name: string, f: (...a: unknown[]) => unknown, args: unknown[]): unknown {
    // drawingOf takes the companion alone, which a script never holds: the design, or null, stands for its own.
    if (name === 'drawingOf') {
      const of = args[0] !== null && typeof args[0] === 'object' && questions.isDesign(args[0]) ? this.companionOf(args[0]) : args[0] === null ? this.read().companion : null;
      if (of !== null) return f(of, ...args.slice(1));
    }
    const first = args[0];
    if (first === null || typeof first !== 'object' || !questions.isDesign(first)) return f(...args);
    const companion = this.companionOf(first);
    this.companions.set(first, companion);
    if (name === 'listParts') return listParts({ design: first, companion });
    // measure_surface's own form: points along an axis.
    if (name === 'sampleSurface' && args[2] !== null && typeof args[2] === 'object' && !Array.isArray(args[2])) return f(first, args[1], surfaceRays(first, args[1] as number, args[2]));
    if (name === 'applyEdit' || (name === 'applyEdits' && Array.isArray(args[1]))) {
      const made = questions.applied({ design: first, companion }, name === 'applyEdit' ? { one: coreEdit(args[1] as Edit) } : { list: (args[1] as Edit[]).map(coreEdit) });
      this.companions.set(made.design, made.companion);
      return { design: made.design, change: made.change };
    }
    const at = Object.hasOwn(COMPANION_AT, name) ? COMPANION_AT[name]! : null;
    if (at !== null && (args.length <= at || args[at] === null)) {
      const full = [...args];
      while (full.length < at) full.push(undefined);
      full[at] = companion;
      return f(...full);
    }
    return f(...args);
  }

  /**
   * Calls the api function `name` with `args` and gives back its result. An edit (one of EDIT_OPS) is also added to the
   * edits since the last read, which are built into the working pair when the script next reads it; a refused edit
   * throws the core's error and is not added, so a script that catches the refusal carries on as it was.
   */
  call(asked: string, args: unknown[]): unknown {
    const name = coreName(asked);
    try {
      return this.run(name, args);
    } catch (e) {
      if (e instanceof Error && asked !== name) e.message = e.message.replaceAll(`api.${name}`, `api.${asked}`);
      throw e;
    }
  }

  private run(name: string, args: unknown[]): unknown {
    const f = FUNCTIONS.get(name);
    if (!f) {
      throw new Error(DATA.has(name) ? `api.${name} is data, not a function` : `there is no api function named ${JSON.stringify(name)}`);
    }
    const b = this.budget;
    const given = bytesIn(args);
    if (given > b.callBytes) {
      throw new Error(`api.${name} was passed ${count(given)} bytes; one api call in a script takes at most ${count(b.callBytes)} (${b.callBytes / 1024 / 1024} MB)`);
    }
    if (this.bytes + given > b.runBytes) {
      throw new Error(
        `a script passes at most ${count(b.runBytes)} bytes (${b.runBytes / 1024 / 1024} MB) to the api in all, and this run has passed ${count(this.bytes)}; api.${name} was passed ${count(given)} more`,
      );
    }
    const decoded = imagePixelsIn(args);
    if (decoded > b.callImagePixels) {
      throw new Error(
        `api.${name} was passed pictures of ${count(decoded)} pixels once decoded; one call in a script decodes at most ${count(b.callImagePixels)}. ` +
          'Pass fewer or smaller images, or split the work over several calls',
      );
    }
    if (this.imagePixels + decoded > b.runImagePixels) {
      throw new Error(
        `a script decodes at most ${count(b.runImagePixels)} pixels of pictures in all, and this run has decoded ${count(this.imagePixels)}; api.${name} was passed ${count(decoded)} more`,
      );
    }
    // What it gives sits in the sandbox's memory, 4 bytes a pixel: as much as a call may be passed.
    const giving = name === 'readPicture' ? pixelsGiven(args) : null;
    if (giving !== null && giving * 4 > b.callBytes) {
      throw new Error(
        `api.${name} would give the script ${count(giving)} pixels, more than its memory is for: one call gives at most ${count(b.callBytes / 4)}. ` +
          'Read a part with region [x, y, width, height], or a smaller picture with maxSide',
      );
    }
    const drawn = name === 'drawPicture' ? stepPixelsOf(args[0]) : 0;
    if (this.stepPixels + drawn > b.runStepPixels) {
      throw new Error(
        `a script's drawPicture calls come to at most ${count(b.runStepPixels)} in all, each picture's pixels times its steps, and this run has used ${count(this.stepPixels)}; ` +
          `this picture is ${count(drawn)}. Make it smaller, or draw it with the tool draw_picture, which takes any size with more steps`,
      );
    }
    const px = pixelsOf(name, args);
    // A generated texture counts in the image budget as well as the drawing one: what a script generates and the
    // PNGs it passes share one count.
    const generated = name === 'generateTexture' ? px : null;
    if (generated !== null && this.imagePixels + decoded + generated > b.runImagePixels) {
      throw new Error(
        `a script decodes and draws at most ${count(b.runImagePixels)} pixels of images in all, and this run has used ${count(this.imagePixels)}; ` +
          `api.${name} would draw ${count(generated)} more`,
      );
    }
    if (px !== null) {
      const side = Math.sqrt(b.callPixels);
      if (px > b.callPixels) {
        throw new Error(
          `api.${name} would draw ${count(px)} pixels; one image call in a script draws at most ${count(b.callPixels)} (${side} x ${side}). ` +
            'Pass a smaller size (render and contactSheet: size; textures: sizePx, widthPx and heightPx; renderScreen: width and height; markingLayer: imagePx; pictureZoom: maxSide), or draw it with a tool outside the script',
        );
      }
      if (this.pixels + px > b.runPixels) {
        throw new Error(`a script draws at most ${count(b.runPixels)} pixels in all, and this run has drawn ${count(this.pixels)}; api.${name} would draw ${count(px)} more`);
      }
    }
    if (BUILDS.has(name) && this.triangles > b.runTriangles) {
      throw new Error(`this run has built ${count(this.triangles)} triangles, past the ${count(b.runTriangles)} a script may build in all, so api.${name} wasn't called`);
    }
    this.bytes += given;
    this.imagePixels += decoded + (generated ?? 0);
    if (px !== null) this.pixels += px;
    this.stepPixels += drawn;
    if (name === 'setPartName' || name === 'namePart') return this.named({ op: 'setPartName', args } as unknown as Edit);
    // An edit built from others (api.withSymmetry) may hold them under their new names.
    const answered = this.answer(name, f, args);
    const out = EDIT_NAMES.has(name) ? coreEdit(answered as Edit) : answered;
    if (generated !== null) {
      // The texture's real size in place of the estimate (a tall wallPanels, long lettering): the next call sees it.
      const size = (out as { size?: unknown }).size;
      if (Array.isArray(size) && typeof size[0] === 'number' && typeof size[1] === 'number') {
        const real = size[0] * size[1];
        this.pixels += real - generated;
        this.imagePixels += real - generated;
      }
    }
    if (Object.hasOwn(NOT_IN_SCRIPTS, name)) {
      const tool = NOT_IN_SCRIPTS[name];
      this.notes.add(`api.${scriptName(name)} did nothing: a script can't change that. ${tool ? `The tool ${tool} does it` : 'It is set in the app'}`);
      return out;
    }
    if (EDIT_NAMES.has(name)) {
      refuseOnKeptRoom(this.trial.ahead, out as Edit);
      const { made, gone } = this.trial.add(out as Edit, (d) => this.countAdded(d, `api.${name}`, " it, so the edit wasn't made"));
      this.ran.push(out as Edit);
      // Beside the edit, whose own keys a script may hand to the api again (fromWire takes these off).
      return { ...(out as Edit), ...(made.length ? { id: made[0], made } : {}), ...(gone.length ? { gone } : {}) };
    }
    const made = trianglesIn(out);
    const had = this.triangles;
    if (made > 0) {
      this.triangles += made;
      if (this.triangles > b.runTriangles) {
        throw new Error(`api.${name} made ${count(made)} triangles, and a script may build at most ${count(b.runTriangles)} in all; this run had built ${count(had)} before it`);
      }
    }
    return out;
  }

  /** A part's name, given with the edits. One that can't be given costs the script nothing else: it is said in the answer. */
  private named(edit: Edit): Edit {
    try {
      if (this.open.unkept) throw new Error(this.open.unkept);
      this.trial.add(edit);
      this.ran.push(edit);
    } catch (e) {
      const given = (edit.args as readonly unknown[]).map((x) => JSON.stringify(x) ?? 'nothing').join(', ');
      this.notes.add(`api.setPartName(${given}) gave no name, and the rest was done: ${(e as Error).message}`);
    }
    return edit;
  }

  /** The api data export `name`. */
  data(name: string): unknown {
    if (!DATA.has(name)) throw new Error(`there is no api data named ${JSON.stringify(name)}`);
    return DATA.get(name);
  }

  /** `value` (a host value: an api result, of api.`name` when given) on the wire, each design in it as a handle. */
  toWire(value: unknown, name?: string): Wire {
    const bytes: Uint8Array[] = [];
    const walk = (x: unknown, depth: number): unknown => {
      if (depth > MAX_DEPTH) throw new Error('the api result is nested too deeply to give to the script');
      switch (typeof x) {
        case 'number':
          return Number.isFinite(x) ? x : { [TAG_NUMBER]: String(x) };
        case 'string':
        case 'boolean':
          return x;
        case 'bigint':
          return { [TAG_BIGINT]: x.toString() };
        case 'undefined':
          return null;
        case 'object': {
          if (x === null) return null;
          if (x instanceof Uint8Array) {
            bytes.push(x);
            return { [TAG_BYTES]: bytes.length - 1 };
          }
          if (Array.isArray(x)) return x.map((e) => walk(e, depth + 1));
          if (questions.isDesign(x)) return { [TAG_DESIGN]: this.handleOf(x, name) };
          const proto = Object.getPrototypeOf(x);
          if (proto !== Object.prototype && proto !== null) throw new Error(`the api result holds a ${proto?.constructor?.name ?? 'non-plain object'}, which a script can't receive`);
          const o: Record<string, unknown> = {};
          for (const [k, v] of Object.entries(x)) if (v !== undefined) o[k] = walk(v, depth + 1);
          return o;
        }
        default:
          throw new Error(`the api result holds a ${typeof x}, which a script can't receive`);
      }
    };
    return { json: JSON.stringify(walk(value, 0)), bytes };
  }

  /**
   * A value from the sandbox, parsed from the wire: bytes tags become Uint8Arrays, number tags numbers, and design
   * handles the designs they stand for (or `designAs` instead, for a value the host only reports, not uses).
   */
  fromWire(w: Wire, designAs?: (handle: number) => unknown): unknown {
    this.companions.clear();
    return JSON.parse(w.json, (key, v: unknown) => {
      if (key === '__proto__') return undefined;
      if (v === null || typeof v !== 'object' || Array.isArray(v)) return v;
      const keys = Object.keys(v);
      if (!designAs && (keys.includes('made') || keys.includes('gone')) && keys.includes('op') && keys.includes('args')) return { op: (v as Edit).op, args: (v as Edit).args };
      if (keys.length !== 1 || !keys[0]?.startsWith('\u0000')) return v;
      const tag = keys[0];
      const t = (v as Record<string, unknown>)[tag];
      if (tag === TAG_BYTES && Number.isInteger(t) && (t as number) >= 0 && (t as number) < w.bytes.length) return w.bytes[t as number];
      if (tag === TAG_NUMBER && (t === 'NaN' || t === 'Infinity' || t === '-Infinity')) return Number(t);
      if (tag === TAG_BIGINT && typeof t === 'string' && /^-?\d{1,400}$/.test(t)) return BigInt(t);
      if (tag === TAG_DESIGN && Number.isInteger(t) && (t as number) >= 0 && (t as number) < this.held.length) {
        if (designAs) return designAs(t as number);
        // Handle 0 passed to a call is a read of the working design.
        const { design, companion } = t === 0 ? this.read() : this.held[t as number]!;
        // Two handles to one design in one call: the first one's companion is the one the call reads.
        if (!this.companions.has(design)) this.companions.set(design, companion);
        return design;
      }
      throw new Error('a value passed to the api has a key starting with a NUL character that is not a handle the sandbox gave');
    });
  }

  /**
   * The handle of `d` with its companion: 0 for the working pair, else its place among the designs the script holds. A
   * design past the budget's count or size is refused, so a run can't keep designs without bound (a handle can't be let go of).
   */
  private handleOf(d: Design, name?: string): number {
    const companion = this.companions.get(d) ?? EMPTY_COMPANION;
    const at = this.held.findIndex((h) => h.design === d && h.companion === companion);
    if (at >= 0) return at;
    const b = this.budget, has = this.held.length - 1, from = name ? `api.${name}` : 'the api';
    if (has >= b.heldDesigns) {
      throw new Error(`a script keeps at most ${b.heldDesigns} designs it got from the api, and this run has ${has}, so the design from ${from} can't be given to it`);
    }
    const size = questions.weight(d);
    if (this.heldSize + size > b.heldBytes) {
      throw new Error(
        `a script keeps at most ${b.heldBytes / 1024 / 1024} MB of designs it got from the api, and this run holds about ${count(this.heldSize / 1024 / 1024)} MB, ` +
          `so the design from ${from} (about ${count(size / 1024 / 1024)} MB) can't be given to it`,
      );
    }
    this.heldSize += size;
    this.held.push({ design: d, companion });
    return this.held.length - 1;
  }
}
