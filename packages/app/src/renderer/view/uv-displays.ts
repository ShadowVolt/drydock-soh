// SPDX-License-Identifier: MIT
// The Surface tab's UV displays in the 3D view (Surface B Task 5, design 2026-12-14 §5.3), from the Surface header's
// Checker, Density, Stretch and Seams toggles. Each is drawn over the picked faces (at Parts level, every face of the
// picked parts) in the view's overlays and nowhere else: nothing is ever written to the design or its companion, and
// no step is made.
//   Checker: a numbered grid on the faces' Base UVs in place of their texture, its squares square in the texels of the
//     image each face shows (one repeat of the grid to the image's shorter side), so stretch, turns and scale read at a
//     glance on an image of any shape.
//   Density: each face colored by its texels per foot against the density Auto aims at for its part (core's
//     faceFigures: the size of the image or library texture; the target from one texel a screen pixel at
//     boarding distance on a 1080 px view at the view's own 50° angle, or at standing distance for kit pieces): blue
//     under, green near (within a quarter either way), red over.
//   Stretch: each face from white (the texture keeps its shape) to red (drawn out twice one way against the other).
//   Seams: the edges between picked faces where their UVs break, solid, and the seams marked by hand for the next
//     unwrap, dashed (core's seamEdges).
// Checker, Density and Stretch replace one another, as a viewport's shading modes do; Seams goes over any of them.
//
// The faces' corners, figures and seams are worked out in the document worker (shared/uv-display.ts), a slice at a time,
// so a toggle, a row click or a pick never holds the page (Task 6). One ask runs and one waits; the last pick wins, and
// the coloring of the old pick goes at once. What the worker answers is kept per part object and per face: a part an edit
// left alone keeps its answers, a face is held once however many picks held it, and a pick that grows asks only for the
// faces that are new, as going back to a texture, or from Density to Stretch, asks for nothing. The figures are dropped
// only when what they were worked out against changed (the palette, the texture list, the placed props, compared by
// content), the seams only when the part's own pending seams did; and no more than KEEP_LIMIT_BYTES is held. After 150 ms
// without an answer the buttons show a busy mark and the status line says what is being worked out.
//
// Prior art: Blender's UV checker map (UV Grid image) and its UV stretch overlay; Unreal's texel density and Blender's
// TexTools density heat maps (blue low, red high). Pitfalls kept off: the checker written into the design (it is a
// view-only texture on overlay meshes), and density colored against no target on a library texture.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { VIEW_COLOURS } from '../theme';
import { TEXT } from '../../shared/text';
import type { UvDisplayAnswer } from '../../shared/doc-protocol';
import type { UvDisplayItem, UvDisplayUnit } from '../../shared/uv-display';
import { questions } from '../../shared/questions';

export type DisplayKind = 'checker' | 'density' | 'stretch' | 'seams';
export const DISPLAY_KINDS: readonly DisplayKind[] = ['checker', 'density', 'stretch', 'seams'];
/** The fills: one shows at a time. */
const FILLS: readonly DisplayKind[] = ['checker', 'density', 'stretch'];

type Rgb = [number, number, number];
const rgbOf = (hex: number): Rgb => [((hex >> 16) & 255) / 255, ((hex >> 8) & 255) / 255, (hex & 255) / 255];
const mix = (a: Rgb, b: Rgb, t: number): Rgb => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];

/** Density within this share of the target either way reads as near (green): a quarter, so 0.8 to 1.25 times. */
export const DENSITY_NEAR = 0.25;

/**
 * Density's color for `px` texels per foot against `target`: green within DENSITY_NEAR (on a log scale, so half and
 * double are as far apart), shading to blue at a quarter of the target and under, to red at four times and over. No
 * density (the Effects layer, a face with no area): the no-texture grey.
 */
export function densityColor(px: number | null, target: number): Rgb {
  if (px === null || !(px > 0) || !(target > 0)) return rgbOf(VIEW_COLOURS.uvNoTexture);
  const r = Math.log2(px / target);
  const near = Math.log2(1 + DENSITY_NEAR);
  if (Math.abs(r) <= near) return rgbOf(VIEW_COLOURS.uvDensityNear);
  const t = Math.min(1, (Math.abs(r) - near) / (2 - near));
  return mix(rgbOf(VIEW_COLOURS.uvDensityNear), rgbOf(r < 0 ? VIEW_COLOURS.uvDensityUnder : VIEW_COLOURS.uvDensityOver), 0.35 + 0.65 * t);
}

/** Stretch's color: white for none, red for a face drawn out twice one way against the other (stretch 1) or more. */
export function stretchColor(s: number): Rgb {
  return mix(rgbOf(VIEW_COLOURS.uvStretchNone), rgbOf(VIEW_COLOURS.uvStretchMost), Math.max(0, Math.min(1, s)));
}

/** A 3 by 5 pixel font for the checker's numbers. */
const DIGITS = ['111101101101111', '010110010010111', '111001111100111', '111001111001111', '101101111001001', '111100111001111', '111100111101111', '111001001001001', '111101111101111', '111101111001111'];

/**
 * The checker's picture: `px` square, `cells` by `cells` squares in the two checker colors, each numbered from the
 * bottom left (row by row, as V runs up) in the other color, RGBA, bottom row first (a texture with no flip: V up).
 */
export function checkerImage(px = 256, cells = 8): Uint8Array {
  const out = new Uint8Array(px * px * 4);
  const cell = px / cells;
  const light = rgbOf(VIEW_COLOURS.uvCheckerLight).map((x) => Math.round(x * 255));
  const dark = rgbOf(VIEW_COLOURS.uvCheckerDark).map((x) => Math.round(x * 255));
  const scale = Math.max(1, Math.floor(cell / 12));
  for (let y = 0; y < px; y++) {
    for (let x = 0; x < px; x++) {
      const cx = Math.floor(x / cell), cy = Math.floor(y / cell);
      const odd = (cx + cy) % 2 === 1;
      let c = odd ? dark : light;
      // The cell's number at its top left, digits 3 by 5 at `scale`, a pixel from the edge.
      const n = String(cy * cells + cx);
      const lx = Math.floor((x - cx * cell - scale * 2) / scale), ly = Math.floor((cell - 1 - (y - cy * cell) - scale * 2) / scale);
      const k = Math.floor(lx / 4), col = lx % 4;
      if (lx >= 0 && ly >= 0 && ly < 5 && k < n.length && col < 3 && DIGITS[Number(n[k])]![ly * 3 + col] === '1') c = odd ? light : dark;
      out.set([c[0]!, c[1]!, c[2]!, 255], (y * px + x) * 4);
    }
  }
  return out;
}

/**
 * How many repeats of the checker a UV unit spans each way on an image of `size`: one along its shorter side and as many
 * as keep the squares square in its texels along the longer (a 256 x 2048 image: 1 by 8).
 */
export function checkerRepeats(size: readonly [number, number]): [number, number] {
  const least = Math.min(size[0], size[1]);
  return [size[0] / least, size[1] / least];
}

/** How long a display may take before the buttons say it is working. */
export const BUSY_AFTER_MS = 150;

/** What the displays read: the design and companion shown, the faces they draw on, and the worker that works them out. */
export interface UvDisplayDeps {
  /** Where they draw: the view's overlays (asked when something is first drawn). */
  overlays(): THREE.Object3D;
  invalidate(): void;
  /** The design and companion shown, and the design's mark (the worker's answers are for one). */
  host(): { readonly design: api.Design; readonly companion: api.Companion; readonly mark: string };
  /** The faces drawn on: the picked faces (every face of the picked parts at Parts level). */
  faces(): readonly api.UvSelection[];
  /** The worker's answer for `items` on the design `host()` shows (DocumentHost.uvDisplay). */
  ask(items: UvDisplayItem[]): Promise<UvDisplayAnswer>;
  /** A display went busy, idle or off: the header reads it again. */
  changed?(): void;
  /** Says what is being worked out, or `null` when that line stopped being true; core's reason for a refusal, as a problem. */
  say?(text: string | null, kind?: 'problem'): void;
}

/**
 * What the page holds of the worker's answers, in bytes at most (UvDisplays.limit): about eight large ships. One of 541 parts
 * (41,000 faces) costs about 6 MB here (20 bytes a corner, 25 a face for its figures, 1 for its slot) and the largest part a design is
 * likely to have (27,000 faces) about 4 MB, so the limit is not met by picking around a design, only by a long session
 * on a very large one. The cost of meeting it is small: the part used longest ago is let go and asked for again.
 */
export const KEEP_LIMIT_BYTES = 48 * 1024 * 1024;
/** The seams kept for each mesh, one per distinct pick (they depend on which faces are picked together): the last few. */
export const SEAM_PICKS_KEPT = 4;

const same = (a: readonly unknown[] | undefined, b: readonly unknown[]): boolean => a !== undefined && a.length === b.length && a.every((x, i) => x === b[i]);

/** What the answers for one mesh (a part in one state) hold, by face index: each face once, however it was picked. */
class MeshKeep {
  /** The first corner of each face in `pos` and `uv`, or -1 for a face not asked for yet; a face with no triangle has none (count 0). */
  start: Int32Array | null = null;
  count = new Uint16Array(0);
  pos = new Float32Array(0);
  uv = new Float32Array(0);
  /** The palette slot each face shows. */
  slot = new Uint8Array(0);
  used = 0;
  /** Density and stretch per face (seen: 0 not asked, 1 asked and not measured, 2 measured), and what they were worked out against. */
  figs: { ctx: readonly unknown[]; seen: Uint8Array; px: Float64Array; target: Float64Array; stretch: Float64Array } | null = null;
  /** The seams of a pick (the key says which), and the pending seams they were worked out against. */
  readonly seams = new Map<string, { sig: string; data: NonNullable<UvDisplayUnit['seams']> }>();

  constructor(readonly size: number) {}

  geoSeen(f: number): boolean {
    return this.start !== null && this.start[f]! >= 0;
  }

  /** Keeps the corners the worker answered for `unit`'s faces, and notes that every face of `asked` was asked for. */
  addGeo(asked: readonly number[] | 'all', unit: UvDisplayUnit): void {
    if (!this.start) {
      this.start = new Int32Array(this.size).fill(-1);
      this.count = new Uint16Array(this.size);
      this.slot = new Uint8Array(this.size);
    }
    const start = this.start;
    const g = unit.geo!;
    const faces = unit.faces;
    let corners = 0;
    for (let j = 0; j < faces.length; j++) if (start[faces[j]!]! < 0) corners += g.corners[j]!;
    if (this.used + corners > this.pos.length / 3) {
      const cap = Math.max(this.used + corners, Math.ceil((this.pos.length / 3) * 1.5), 64);
      const pos = new Float32Array(cap * 3), uv = new Float32Array(cap * 2);
      pos.set(this.pos.subarray(0, this.used * 3));
      uv.set(this.uv.subarray(0, this.used * 2));
      this.pos = pos;
      this.uv = uv;
    }
    let at = 0;
    for (let j = 0; j < faces.length; j++) {
      const n = g.corners[j]!, f = faces[j]!;
      if (start[f]! < 0) {
        start[f] = this.used;
        this.count[f] = n;
        this.slot[f] = g.slots[j]!;
        this.pos.set(g.pos.subarray(at * 3, (at + n) * 3), this.used * 3);
        this.uv.set(g.uv.subarray(at * 2, (at + n) * 2), this.used * 2);
        this.used += n;
      }
      at += n;
    }
    // A face asked for that has no triangle is answered by nothing: it is seen, with no corners.
    if (asked === 'all') {
      for (let f = 0; f < this.size; f++) if (start[f]! < 0) start[f] = this.used;
    } else for (const f of asked) if (f >= 0 && f < this.size && start[f]! < 0) start[f] = this.used;
  }

  addFigs(asked: readonly number[] | 'all', unit: UvDisplayUnit, ctx: readonly unknown[]): void {
    let t = this.figs;
    if (!t || !same(t.ctx, ctx)) t = this.figs = { ctx, seen: new Uint8Array(this.size), px: new Float64Array(this.size), target: new Float64Array(this.size), stretch: new Float64Array(this.size) };
    if (asked === 'all') t.seen.fill(1);
    else for (const f of asked) if (f >= 0 && f < this.size) t.seen[f] = 1;
    const f = unit.figs!;
    const mine = t;
    unit.faces.forEach((face, j) => {
      if (!f.has[j]) return;
      mine.seen[face] = 2;
      mine.px[face] = f.px[j]!;
      mine.target[face] = f.target[j]!;
      mine.stretch[face] = f.stretch[j]!;
    });
  }

  addSeams(pick: string, sig: string, data: NonNullable<UvDisplayUnit['seams']>): void {
    this.seams.delete(pick);
    this.seams.set(pick, { sig, data });
    while (this.seams.size > SEAM_PICKS_KEPT) this.seams.delete(this.seams.keys().next().value!);
  }

  bytes(): number {
    let n = this.pos.byteLength + this.uv.byteLength + (this.start?.byteLength ?? 0) + this.count.byteLength + this.slot.byteLength;
    if (this.figs) n += this.figs.seen.byteLength + this.figs.px.byteLength + this.figs.target.byteLength + this.figs.stretch.byteLength;
    for (const s of this.seams.values()) n += s.data.break.byteLength + s.data.marked.byteLength + s.data.cleared.byteLength;
    return n;
  }
}

/** What the answers for one part object hold: a mesh each (by state, -1 for a part with none), and the meshes of the picks whose states weren't known beforehand. */
class PartKeep {
  readonly meshes = new Map<number, MeshKeep>();
  readonly itemMeshes = new Map<string, number[]>();
  bytes(): number {
    let n = 0;
    for (const m of this.meshes.values()) n += m.bytes();
    return n;
  }
}

/** One picked item: a part in one state (or, for a part with states and none named, in each state it shows), with its faces. */
interface Planned {
  part: object;
  sel: api.UvSelection;
  /** The item's key, its pick's key (the faces, as a count and two hashes), and its faces ascending (none when whole). */
  key: string;
  pick: string;
  whole: boolean;
  faces: readonly number[];
  /** The meshes it covers (-1 for none), when the part says so; null for a part with states and no state named (the worker knows). */
  meshes: number[] | null;
}

/** An item the worker is asked for: which of corners, figures and seams it lacks, for which faces. */
interface Ask {
  p: Planned;
  /** The mesh it is for (-1 for none), or null when the part's states aren't known yet. */
  mesh: number | null;
  geo: boolean;
  figs: boolean;
  seams: boolean;
  /** The faces asked for: the corners' and figures' lack, or the whole pick for seams alone. */
  faces: readonly number[] | 'all';
  item: UvDisplayItem;
}

const surfaceSigs = new WeakMap<object, string>();
const propsSigs = new WeakMap<object, string>();
/** The placed props as text (the figures read which parts are kit pieces): remembered per object, as companions are read again on every change. */
function propsSig(c: api.Companion): string {
  const props = (c as { props?: object }).props;
  if (!props) return '';
  let s = propsSigs.get(props);
  if (s === undefined) propsSigs.set(props, (s = JSON.stringify((props as { placed?: unknown }).placed ?? null)));
  return s;
}
/**
 * What the figures read besides the part, as the page works it out now: the palette (one object while it is the same), the texture list's content
 * (figuresSign; a derived list scans the whole design, so it is remembered per design) and the placed props' content. The
 * worker's answers carry the second as it worked it out, so a first answer costs the page none of it.
 */
function figsCtx(h: { design: api.Design; companion: api.Companion }): readonly unknown[] {
  const holder = (h.companion as { surface?: object }).surface ?? (h.design as unknown as object);
  let surface = surfaceSigs.get(holder);
  if (surface === undefined) surfaceSigs.set(holder, (surface = questions.figuresSign({ design: h.design, companion: h.companion })));
  return [h.design.palette, surface, propsSig(h.companion)];
}

/** The pending seams of one mesh, as text: what the seams of its picks were worked out against besides the part. */
function seamSig(c: api.Companion, part: number, state: number | undefined): string {
  const all = (c as { surface?: { seams?: readonly { part: number; state?: number }[] } }).surface?.seams;
  const mine = all?.filter((s) => s.part === part && s.state === state);
  return mine?.length ? JSON.stringify(mine) : '';
}

const sameFaces = (a: readonly number[] | 'all', b: readonly number[] | 'all'): boolean => a === b || (a !== 'all' && b !== 'all' && a.length === b.length && a.every((x, i) => x === b[i]));

/** The picked faces as one item per part and state, faces ascending and each once; a whole part stays whole. */
function itemsOf(sel: readonly api.UvSelection[]): { sel: api.UvSelection; key: string; pick: string; whole: boolean; faces: number[] }[] {
  const by = new Map<string, { part: number; state: api.UvSelection['state']; whole: boolean; faces: number[] }>();
  for (const s of sel) {
    const k = `${s.part}/${s.state ?? ''}`;
    const e = by.get(k) ?? by.set(k, { part: s.part, state: s.state, whole: false, faces: [] }).get(k)!;
    if (s.faces === undefined || s.faces === 'all') e.whole = true;
    else if (!e.whole) for (const f of s.faces) e.faces.push(f);
  }
  return [...by.values()].map((e) => {
    const base = { part: e.part, ...(e.state === undefined ? {} : { state: e.state }) };
    if (e.whole) return { sel: { ...base, faces: 'all' as const }, key: `${e.part}/${e.state ?? ''}/all`, pick: 'all', whole: true, faces: [] };
    // Ascending, each once; a list that already is (the usual) is left as it is.
    let faces = e.faces;
    if (!faces.every((f, i) => i === 0 || f > faces[i - 1]!)) faces = Array.from(new Set(Int32Array.from(faces).sort()));
    let h1 = 0, h2 = 0x811c9dc5;
    for (const f of faces) {
      h1 = (Math.imul(h1, 31) + f) | 0;
      h2 = Math.imul(h2 ^ f, 16777619);
    }
    const pick = `${faces.length}:${h1}:${h2}`;
    return { sel: { ...base, faces }, key: `${e.part}/${e.state ?? ''}/${pick}`, pick, whole: false, faces };
  });
}

interface Todo {
  planned: Planned[];
  asks: Ask[];
}
interface Drawable {
  p: Planned;
  st: number;
  mk: MeshKeep;
  faces: Int32Array;
}

let current: UvDisplays | null = null;
/** The displays of the Surface tab now, for the test hooks (window.drydockTest.uvDisplays). */
export const uvDisplaysNow = (): UvDisplays | null => current;

export class UvDisplays {
  readonly group = new THREE.Group();
  private readonly onNow = new Set<DisplayKind>();
  private readonly checker: THREE.DataTexture;
  private readonly fillMat: THREE.MeshBasicMaterial;
  private readonly colorMat: THREE.MeshBasicMaterial;
  private readonly breakMat = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.uvIslandEdge, depthTest: false, transparent: true });
  private readonly markMat = new THREE.LineDashedMaterial({ color: VIEW_COLOURS.uvIslandEdge, dashSize: 0.25, gapSize: 0.15, depthTest: false, transparent: true });
  private readonly clearedMat = new THREE.LineDashedMaterial({ color: VIEW_COLOURS.uvFaceEdge, dashSize: 0.25, gapSize: 0.15, depthTest: false, transparent: true });
  /** What is held of the worker's answers: by part object (it goes with the part an edit replaces), the parts used longest ago first in `order`. */
  private kept = new WeakMap<object, PartKeep>();
  private order: { ref: WeakRef<object>; keep: PartKeep }[] = [];
  /** The most the answers held may come to, in bytes (KEEP_LIMIT_BYTES; a test sets it lower). */
  limit = KEEP_LIMIT_BYTES;
  /** The units the fill shows now, and where each face's corners start in its mesh, for reading a face's color back. */
  private shown: { part: number; state: number | undefined; faces: Int32Array; corners: Uint16Array; start: number }[] = [];
  private lookup: Map<string, [number, number]> | null = null;
  /** What is drawn now: the fill's faces, the seams' solid and dashed edges. */
  readonly drawn = { faces: 0, breaks: 0, dashed: 0 };
  /** One ask runs and one waits: a refresh while one runs only says another is due, and the last pick is the one worked out. */
  private runP: Promise<void> | null = null;
  private running = false;
  private again = false;
  private gen = 0;
  private gone = false;
  private busyTimer: ReturnType<typeof setTimeout> | null = null;
  private busyNow = false;

  constructor(private readonly d: UvDisplayDeps) {
    current = this;
    this.group.name = 'uv displays';
    this.checker = new THREE.DataTexture(checkerImage(), 256, 256, THREE.RGBAFormat);
    this.checker.wrapS = this.checker.wrapT = THREE.RepeatWrapping;
    this.checker.magFilter = THREE.NearestFilter;
    this.checker.colorSpace = THREE.SRGBColorSpace;
    this.checker.needsUpdate = true;
    // The corners are as the design stores them, which is the game's winding: a triangle runs clockwise as seen from
    // outside (ship-scene.ts partGeometry turns its own), so the outside is three's back.
    const over = { polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2, side: THREE.BackSide } as const;
    this.fillMat = new THREE.MeshBasicMaterial({ map: this.checker, ...over });
    this.colorMat = new THREE.MeshBasicMaterial({ vertexColors: true, ...over });
  }

  /** Whether display `k` is on. */
  on(k: DisplayKind): boolean {
    return this.onNow.has(k);
  }

  /** Whether display `k` is on and still being worked out, past BUSY_AFTER_MS. */
  busy(k?: DisplayKind): boolean {
    return this.busyNow && (k === undefined || this.onNow.has(k));
  }

  /** Whether an ask is out or due (the busy mark shows only after BUSY_AFTER_MS of it). */
  working(): boolean {
    return this.running;
  }

  /** The bytes of the worker's answers held now. */
  heldBytes(): number {
    this.order = this.order.filter((o) => o.ref.deref() !== undefined);
    return this.order.reduce((n, o) => n + o.keep.bytes(), 0);
  }

  /** Resolves once nothing is being worked out (for tests and the smoke). */
  async idle(): Promise<void> {
    while (this.running) await this.runP;
  }

  /** Turns display `k` on or off (a fill turns the other fills off), and draws again. */
  toggle(k: DisplayKind, on = !this.onNow.has(k)): void {
    if (on) {
      if (FILLS.includes(k)) for (const f of FILLS) this.onNow.delete(f);
      this.onNow.add(k);
    } else this.onNow.delete(k);
    this.refresh();
    // The line names what is being worked out: it says so again for the displays on now.
    if (this.busyNow) this.sayWorking();
  }

  /**
   * Draws the displays on again for the faces and design now (the pick or the design changed). What the last pick showed
   * goes at once; what the worker has answered already is drawn in this call, and the rest is asked for.
   */
  refresh(): void {
    if (this.gone) return;
    this.gen++;
    this.clear();
    this.drawn.faces = this.drawn.breaks = this.drawn.dashed = 0;
    if (!this.onNow.size) {
      this.again = false;
      this.stopBusy();
      if (!this.group.parent) return;
      this.group.removeFromParent();
      return this.d.invalidate();
    }
    const todo = this.todo();
    if (!todo.asks.length) {
      // Everything is held: drawn now, even while an ask for another pick is out (its answer is only kept).
      this.again = false;
      this.draw(todo.planned);
      this.stopBusy();
      return;
    }
    this.again = true;
    this.startBusy();
    if (!this.running) this.runP = this.run(todo);
  }

  /** The color face `face` of part `part` (state `state`) is drawn in by Density or Stretch now, or null. */
  faceColor(part: number, face: number, state?: number): Rgb | null {
    if (!this.lookup) {
      this.lookup = new Map();
      this.shown.forEach((u, k) => u.faces.forEach((f, j) => this.lookup!.set(`${u.part}/${u.state ?? ''}/${f}`, [k, j])));
    }
    const at = this.lookup.get(`${part}/${state ?? ''}/${face}`);
    const mesh = this.group.children.find((c) => c.userData.fill === true) as THREE.Mesh | undefined;
    const col = mesh?.geometry.getAttribute('color');
    if (!at || !col) return null;
    const u = this.shown[at[0]]!;
    let corner = u.start;
    for (let j = 0; j < at[1]; j++) corner += u.corners[j]!;
    return [col.getX(corner), col.getY(corner), col.getZ(corner)];
  }

  private fillKind(): DisplayKind | undefined {
    return FILLS.find((f) => this.onNow.has(f));
  }

  private async run(first: Todo): Promise<void> {
    this.running = true;
    try {
      let askedFor = -1;
      let todo: Todo | null = first;
      while (this.again && !this.gone && this.onNow.size) {
        this.again = false;
        const gen = this.gen;
        const h = this.d.host();
        const { planned, asks }: Todo = todo ?? this.todo();
        todo = null;
        if (!asks.length) {
          this.draw(planned);
          this.stopBusy();
          continue;
        }
        // Asked once for this pick: an answer that leaves something missing (a state the part no longer stores) is not
        // asked for again, and what the answers did give is drawn.
        if (askedFor === gen) {
          this.draw(planned);
          break;
        }
        askedFor = gen;
        this.startBusy();
        let a: UvDisplayAnswer;
        try {
          a = await this.d.ask(asks.map((m) => m.item));
        } catch (e) {
          a = { ok: false, refused: e instanceof Error ? e.message : String(e) };
        }
        if (this.gone) break;
        if (a.ok) {
          if (this.store(asks, a, h)) this.again = true;
        } else if ('refused' in a) {
          if (gen === this.gen) this.failed(a.refused);
        }
        // Stale: the design moved on, so its step brings a refresh (or the worker is gone, and nothing can be shown).
      }
    } finally {
      this.running = false;
      this.stopBusy();
    }
  }

  /** The picked items now, and what the worker must still be asked for them. */
  private todo(): Todo {
    const h = this.d.host();
    const fill = this.fillKind();
    const wantGeo = fill !== undefined, wantFigs = fill === 'density' || fill === 'stretch', wantSeams = this.onNow.has('seams');
    // What the figures held were worked out against, as it is now: asked for only when some are held to compare.
    let ctxNow: readonly unknown[] | null = null;
    const ctx = (): readonly unknown[] => (ctxNow ??= figsCtx(h));
    const planned: Planned[] = [];
    const asks: Ask[] = [];
    for (const it of itemsOf(this.d.faces())) {
      const part = api.getPart(h.design, it.sel.part) as ({ kind?: string } & object) | null;
      if (!part) continue;
      const named = part.kind === 'state' ? (typeof it.sel.state === 'number' ? [it.sel.state] : null) : [-1];
      const p: Planned = { part, sel: it.sel, key: it.key, pick: it.pick, whole: it.whole, faces: it.faces, meshes: named };
      planned.push(p);
      const keep = this.kept.get(part);
      const meshes = named ?? keep?.itemMeshes.get(p.key) ?? null;
      const pick: readonly number[] | 'all' = p.whole ? 'all' : p.faces;
      if (meshes === null) {
        // A part with states and none named: which it shows is the worker's to say, and said once for this pick.
        if (wantGeo || wantFigs || wantSeams) asks.push({ p, mesh: null, geo: wantGeo, figs: wantFigs, seams: wantSeams, faces: pick, item: { sel: p.sel, geo: wantGeo, figs: wantFigs, seams: wantSeams } });
        continue;
      }
      for (const st of meshes) {
        const mk = keep?.meshes.get(st);
        const geo = wantGeo ? this.lack(p, mk, (f) => mk!.geoSeen(f)) : null;
        let figs: readonly number[] | 'all' | null = null;
        if (wantFigs) {
          const t = mk?.figs;
          figs = t && same(t.ctx, ctx()) ? this.lack(p, mk, (f) => t.seen[f]! > 0) : pick;
        }
        const seams = wantSeams && mk?.seams.get(p.pick)?.sig !== seamSig(h.companion, p.sel.part, st < 0 ? undefined : st);
        // Kinds lacking the same faces go in one ask.
        const groups: { faces: readonly number[] | 'all'; geo: boolean; figs: boolean; seams: boolean }[] = [];
        const add = (faces: readonly number[] | 'all' | null, k: 'geo' | 'figs' | 'seams'): void => {
          if (faces === null) return;
          const g = groups.find((x) => sameFaces(x.faces, faces));
          if (g) g[k] = true;
          else groups.push({ faces, geo: false, figs: false, seams: false, [k]: true });
        };
        add(geo, 'geo');
        add(figs, 'figs');
        add(seams ? pick : null, 'seams');
        for (const g of groups) {
          const sel: api.UvSelection = { part: p.sel.part, ...(st < 0 ? {} : { state: st }), faces: g.faces === 'all' ? 'all' : [...g.faces] };
          asks.push({ p, mesh: st, geo: g.geo, figs: g.figs, seams: g.seams, faces: g.faces, item: { sel, geo: g.geo, figs: g.figs, seams: g.seams } });
        }
      }
    }
    return { planned, asks };
  }

  /** The faces of item `p` that `mk` hasn't got (by `seen`): 'all' when it has none of a whole part, null when it lacks none. */
  private lack(p: Planned, mk: MeshKeep | undefined, seen: (f: number) => boolean): readonly number[] | 'all' | null {
    if (!mk) return p.whole ? 'all' : p.faces;
    if (p.whole) {
      const out: number[] = [];
      for (let f = 0; f < mk.size; f++) if (!seen(f)) out.push(f);
      return out.length === 0 ? null : out.length === mk.size ? 'all' : out;
    }
    const out = p.faces.filter((f) => f >= 0 && f < mk.size && !seen(f));
    return out.length === 0 ? null : out.length === p.faces.length ? p.faces : out;
  }

  private partKeep(part: object): PartKeep {
    let k = this.kept.get(part);
    if (!k) {
      k = new PartKeep();
      this.kept.set(part, k);
      this.order.push({ ref: new WeakRef(part), keep: k });
    }
    return k;
  }

  /** Lets go of the parts used longest ago while more than `limit` bytes are held. */
  private trim(): void {
    this.order = this.order.filter((o) => o.ref.deref() !== undefined);
    let n = this.order.reduce((s, o) => s + o.keep.bytes(), 0);
    while (n > this.limit && this.order.length) {
      const o = this.order.shift()!;
      n -= o.keep.bytes();
      const part = o.ref.deref();
      if (part) this.kept.delete(part);
    }
  }

  /** Marks `part` as used now (it goes last in line to be let go). */
  private touch(part: object): void {
    const i = this.order.findIndex((o) => o.ref.deref() === part);
    if (i >= 0 && i < this.order.length - 1) this.order.push(...this.order.splice(i, 1));
  }

  /** Keeps what the worker answered, with the part objects asked about; false when the answer doesn't match what was asked. */
  private store(asked: readonly Ask[], a: Extract<UvDisplayAnswer, { ok: true }>, h: { design: api.Design; companion: api.Companion }): boolean {
    if (a.items.length !== asked.length) return false;
    // What the figures asked for were worked out against: the worker's texture list, the palette and the props as they are here.
    const ctx = [h.design.palette, a.sig ?? '', propsSig(h.companion)];
    asked.forEach((ask, k) => {
      const keep = this.partKeep(ask.p.part);
      const units = a.items[k]!;
      if (ask.mesh === null) keep.itemMeshes.set(ask.p.key, units.map((u) => u.state ?? -1));
      for (const u of units) {
        const st = u.state ?? -1;
        const mk = keep.meshes.get(st) ?? keep.meshes.set(st, new MeshKeep(u.size)).get(st)!;
        if (ask.geo && u.geo) mk.addGeo(ask.faces, u);
        if (ask.figs && u.figs) mk.addFigs(ask.faces, u, ctx);
        if (ask.seams && u.seams) mk.addSeams(ask.p.pick, seamSig(h.companion, u.part, u.state), u.seams);
      }
      this.touch(ask.p.part);
    });
    return true;
  }

  private failed(why: string): void {
    this.onNow.clear();
    this.again = false;
    this.clear();
    this.stopBusy();
    if (this.group.parent) this.group.removeFromParent();
    this.d.invalidate();
    this.d.changed?.();
    this.d.say?.(why, 'problem');
  }

  private startBusy(): void {
    if (this.busyNow || this.busyTimer !== null) return;
    this.busyTimer = setTimeout(() => {
      this.busyTimer = null;
      this.busyNow = true;
      this.d.changed?.();
      this.sayWorking();
    }, BUSY_AFTER_MS);
  }

  private sayWorking(): void {
    const names = DISPLAY_KINDS.filter((k) => this.onNow.has(k)).map((k) => TEXT.surface.uv.displays[k].toLowerCase());
    this.d.say?.(TEXT.surface.uv.displays.working(names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : (names[0] ?? '')));
  }

  private stopBusy(): void {
    if (this.busyTimer !== null) clearTimeout(this.busyTimer);
    this.busyTimer = null;
    if (!this.busyNow) return;
    this.busyNow = false;
    this.d.changed?.();
    this.d.say?.(null);
  }

  /** The faces of item `p` in mesh `st` that have corners held, with the mesh; null when it holds none. */
  private drawable(p: Planned, st: number): Drawable | null {
    const mk = this.kept.get(p.part)?.meshes.get(st);
    if (!mk) return null;
    const out: number[] = [];
    // (A mesh asked for its seams alone has no corners: nothing to fill.)
    if (mk.start) {
      if (p.whole) {
        for (let f = 0; f < mk.size; f++) if (mk.count[f]! > 0) out.push(f);
      } else for (const f of p.faces) if (f >= 0 && f < mk.size && mk.count[f]! > 0) out.push(f);
    }
    return { p, st, mk, faces: Int32Array.from(out) };
  }

  /** Draws what the plan holds (every part of it answered): the fill, then the seams. */
  private draw(planned: readonly Planned[]): void {
    this.clear();
    if (this.gone || !this.onNow.size) return;
    const fill = this.fillKind();
    const parts: Drawable[] = [];
    for (const p of planned) {
      const meshes = p.meshes ?? this.kept.get(p.part)?.itemMeshes.get(p.key) ?? [];
      for (const st of meshes) {
        const d = this.drawable(p, st);
        if (d) parts.push(d);
      }
      this.touch(p.part);
    }
    if (fill && parts.length) this.fill(fill, parts);
    if (this.onNow.has('seams')) this.seams(parts);
    if (!this.group.parent) this.d.overlays().add(this.group);
    this.d.invalidate();
    this.trim();
  }

  private fill(kind: DisplayKind, parts: readonly Drawable[]): void {
    let corners = 0, faces = 0;
    for (const u of parts) {
      for (const f of u.faces) corners += u.mk.count[f]!;
      faces += u.faces.length;
    }
    const pos = new Float32Array(corners * 3);
    const uv = kind === 'checker' ? new Float32Array(corners * 2) : null;
    const color = kind === 'checker' ? null : new Float32Array(corners * 3);
    this.shown = [];
    this.lookup = null;
    const none = rgbOf(VIEW_COLOURS.uvNoTexture);
    // Each slot's image as it is now: the corners held stay good when only the image on a slot changes.
    const design = this.d.host().design;
    const repeats = uv ? Array.from({ length: design.palette.length }, (_, slot) => checkerRepeats(api.imageSizeOf(design, slot))) : [];
    let at = 0;
    for (const u of parts) {
      const { mk, faces: fs } = u;
      const counts = new Uint16Array(fs.length);
      this.shown.push({ part: u.p.sel.part, state: u.st < 0 ? undefined : u.st, faces: fs, corners: counts, start: at });
      const figs = mk.figs;
      for (let j = 0; j < fs.length; j++) {
        const f = fs[j]!, n = mk.count[f]!, s = mk.start![f]!;
        counts[j] = n;
        pos.set(mk.pos.subarray(s * 3, (s + n) * 3), at * 3);
        if (uv) {
          const [ru, rv] = repeats[mk.slot[f]!] ?? [1, 1];
          for (let i = 0; i < n; i++) {
            uv[(at + i) * 2] = mk.uv[(s + i) * 2]! * ru;
            uv[(at + i) * 2 + 1] = mk.uv[(s + i) * 2 + 1]! * rv;
          }
        }
        if (color) {
          const m = figs?.seen[f] === 2;
          const c: Rgb = kind === 'density' ? densityColor(m && !Number.isNaN(figs!.px[f]!) ? figs!.px[f]! : null, m ? figs!.target[f]! : 0) : m ? stretchColor(figs!.stretch[f]!) : none;
          let k = at * 3;
          for (let i = n; i > 0; i--) {
            color[k++] = c[0];
            color[k++] = c[1];
            color[k++] = c[2];
          }
        }
        at += n;
      }
    }
    const geo = new THREE.BufferGeometry();
    geo.setAttribute('position', new THREE.BufferAttribute(pos, 3));
    if (uv) geo.setAttribute('uv', new THREE.BufferAttribute(uv, 2));
    if (color) geo.setAttribute('color', new THREE.BufferAttribute(color, 3));
    const mesh = new THREE.Mesh(geo, kind === 'checker' ? this.fillMat : this.colorMat);
    mesh.userData.fill = true;
    mesh.userData.kind = kind;
    mesh.renderOrder = 3;
    mesh.raycast = () => undefined;
    this.group.add(mesh);
    this.drawn.faces = faces;
  }

  private seams(parts: readonly Drawable[]): void {
    const by = { break: [] as Float32Array[], marked: [] as Float32Array[], cleared: [] as Float32Array[] };
    for (const u of parts) {
      const s = u.mk.seams.get(u.p.pick)?.data;
      if (!s) continue;
      for (const k of ['break', 'marked', 'cleared'] as const) if (s[k].length) by[k].push(s[k]);
    }
    const counts = { break: 0, marked: 0, cleared: 0 };
    for (const [kind, mat] of [['break', this.breakMat], ['marked', this.markMat], ['cleared', this.clearedMat]] as const) {
      const n = by[kind].reduce((s, a) => s + a.length, 0);
      counts[kind] = n;
      if (!n) continue;
      const at = new Float32Array(n);
      let k = 0;
      for (const a of by[kind]) {
        at.set(a, k);
        k += a.length;
      }
      const g = new THREE.BufferGeometry();
      g.setAttribute('position', new THREE.BufferAttribute(at, 3));
      const lines = new THREE.LineSegments(g, mat);
      if (kind !== 'break') lines.computeLineDistances();
      lines.userData.seams = kind;
      lines.renderOrder = 6;
      lines.raycast = () => undefined;
      this.group.add(lines);
    }
    this.drawn.breaks = counts.break / 6;
    this.drawn.dashed = (counts.marked + counts.cleared) / 6;
  }

  private clear(): void {
    for (const c of [...this.group.children]) {
      (c as THREE.Mesh).geometry?.dispose();
      this.group.remove(c);
    }
    this.shown = [];
    this.lookup = null;
  }

  dispose(): void {
    const shown = this.group.parent !== null;
    // Nothing draws after this, whatever answer is still on its way.
    this.gone = true;
    this.gen++;
    this.again = false;
    this.onNow.clear();
    this.kept = new WeakMap();
    this.order = [];
    this.stopBusy();
    this.clear();
    this.group.removeFromParent();
    this.checker.dispose();
    for (const m of [this.fillMat, this.colorMat, this.breakMat, this.markMat, this.clearedMat]) m.dispose();
    if (current === this) current = null;
    if (shown) this.d.invalidate();
  }
}
