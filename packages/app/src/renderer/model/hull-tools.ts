// SPDX-License-Identifier: MIT
// The hull tools by hand, one per HULL_TOOL_LIST entry: each tool's icon, mode, name, tooltip and status hint, and the
// edits its options make. The options panel (tool-panel.ts) builds the arguments from the edit's schema (tool-form.ts),
// so a tool here only says how its arguments become edits (through live symmetry's one wrapping rule, as every edit by
// hand), which rows it leaves out for the values it has, and which side of a plane it draws shaded. Also here, with
// no DOM: the frames, sections and plates the panel's own rows make (a frame on a plane, a plate where a click lands),
// and what a tool does with the view's pointer beyond its rows (pointer): loop cut's hover, click, wheel and the drag that
// slides its line, and the drag that sets push-pull's distance and inset's and bevel's width (ValueDrag), by the tool's
// handle in the view (view/pull-arrow.ts) or, elsewhere in the view, by the pick's middle. Letting such a drag go makes
// the step (tool-drag.ts). And the values a tool's rows start
// from where the schema's rule doesn't fit (start): decimate's half of the triangles, deform's axis along the part's
// longest side from end to end, array's step and axis; an axis as a world axis or a direction (axisDir, axisValue);
// symmetrize's plane drawn as live symmetry's is; and when the panel says live symmetry doesn't apply (notMirrored).
//
// Prior art: Blender's Bisect (a plane from a drawn line, the side it clears), the Boolean modifier (Difference,
// Union, Intersect with another object) and decal or panel tools that place on the surface under the pointer, square to
// its normal; Blender's Loop Cut and Slide (the loop drawn under the pointer, the wheel for more cuts), Extrude Region
// (a drag along the faces' normal), Inset Faces and Bevel (a drag nearer to or away from the middle sets the width);
// Blender's Decimate (Collapse ratio), Solidify, Simple Deform (its origin and limits along the axis), Array and
// Symmetrize, and Garland and Heckbert's quadric error metric behind the error bound (core's decimate.ts).
import * as api from '@drydock-soh/core/api';
import { HULL_TOOL_LIST, type HullToolMode, type HullToolOp } from '../../shared/hull-tool-list';
import { drawnNormal } from '../../shared/drawn-triangles';
import { snapTo } from '../../shared/grid-snap';
import type { Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { FEET_PER_METER } from '../core-root';
import type { IconName } from '../icons';
import { formatLength, placesIn } from '../units';
import type { WorkspaceContext } from '../workspaces';
import type { ActionId, KeyContext } from '../../shared/keys';
import { knifePointer, type KnifeHost } from './knife-tool';
import { planeColour, planeQuad } from './symmetry-switch';
import { niceFeet, type Box } from './tool-form';
import { figuresOf } from '../view/part-rows';
import type { FacePlaces } from '../view/ship-scene';
import type { HandleKind } from '../view/pull-arrow';

// Every listed op is one of core's edits.
HULL_TOOL_LIST satisfies readonly { op: api.EditOp; mode: HullToolMode }[];

export type Plane = { point: api.Vec3; normal: api.Vec3 };
export type Frame = { origin: api.Vec3; u: api.Vec3; v: api.Vec3 };
export type SectionKind = 'ellipse' | 'roundedBox';
/** One plate as addPlates takes it, as a click makes it. */
export type Plate = { outline: api.ProfileSpec; frame: Frame; lift: number; kind: 'plate' | 'block' };

export interface HullTool {
  op: HullToolOp;
  icon: IconName;
  mode: HullToolMode;
  /** Changes the shading only: it stands with Shading in the menus, not on the shelf. */
  shading?: true;
  name: string;
  tip: string;
  /** A line the panel always shows under the tool's name: what the edit doesn't keep. */
  note?: string;
  /** What the status bar says while the tool is open: what to do in the view. */
  hint?: string;
  key?: { shown: string; code: string; ctrl?: boolean };
  /** The edits the panel's arguments make, wrapped for live symmetry; what the preview runs and Apply commits. */
  edits(args: unknown[], ctx: Pick<WorkspaceContext, 'session'>): api.Edit[];
  /** Whether what the user is drawing in the view isn't finished: a refusal of it waits for Apply. */
  drawing?(values: ReadonlyMap<string, unknown>): boolean;
  /** Whether the row (or value) at `key` is left out for these values: not drawn, and not in the edit. */
  hidden?(key: string, values: ReadonlyMap<string, unknown>): boolean;
  /** Whether the row at `key` is set by controls of the tool's own (Slice's Take Off, for its mode), so that it isn't drawn a second time. */
  own?(key: string): boolean;
  /** The values as the edit takes them, where the tool's own controls hold them another way. */
  taken?(values: ReadonlyMap<string, unknown>): ReadonlyMap<string, unknown>;
  /** The tool's handle in the view, and the row that a drag on it sets, in feet. */
  handle?: { readonly kind: HandleKind; readonly key: string };
  /** What the status bar says once the step is made, out of the core's notes in the app's own words; null for nothing. */
  told?(notes: readonly string[], units: Units): string | null;
  /** The plane whose normal side the edit takes away, drawn shaded over the preview; null for none. */
  shade?(values: ReadonlyMap<string, unknown>): Plane | null;
  /**
   * What to do first while the values make nothing yet (Plates before its first click), shown as a note in place of a
   * refusal; Apply stays off, as the edits throw. Null once there is something to make.
   */
  idle?(values: ReadonlyMap<string, unknown>): string | null;
  /** What the tool does with the view's pointer while its panel is open, beyond what its rows wait for. */
  pointer?(v: ToolView): ToolWant;
  /** Closed groups open from the start, by the key of a row inside them (loop cut's count). */
  opened?: readonly string[];
  /**
   * What row `key` starts with, where the schema's rule (startValue) doesn't fit: undefined leaves it to that rule. The
   * panel asks row by row in form order, so a later row can read an earlier one's start in `values`.
   */
  start?(key: string, o: StartFrom): unknown;
  /** A plane the tool works about, drawn as live symmetry's plane is (symmetrize's); null for none. */
  drawnPlane?(values: ReadonlyMap<string, unknown>, box: Box | null): { quad: readonly [api.Vec3, api.Vec3, api.Vec3, api.Vec3]; colour: number } | null;
}

/** What a tool's start values come from: the design, the parts the tool works on, their box, and the rows' values so far. */
/** `pivot`: the 3D cursor, given when the header's Pivot is 3D Cursor; Deform's and Array's centers start there. */
export type StartFrom = { design: api.Design; ids: readonly number[]; box: Box | null; values: ReadonlyMap<string, unknown>; pivot?: api.Vec3 };

type Px = readonly [number, number];
type Mods = { shift: boolean; ctrl: boolean };

/** Loop cut's cuts as its rows hold them: evenly spaced, or one at a fraction of each crossed edge. */
export type LoopCuts = { count?: number; at?: number };

/**
 * Where a drag measures from, on screen: the middle of the pick, the way one foot along its faces' mean normal is drawn
 * (null for none, as for edges), and how many pixels a foot across the screen covers there.
 */
export type DragFrame = { center: Px; along: Px | null; pxPerFt: number };

/** Edit mode's side of a tool's own pointer handling (EditMode). */
export interface ToolEdit {
  /** Loop cut's hover at `px`: the loop that would be cut through the edge under it is drawn; null draws none. */
  hoverLoop(px: Px | null, cuts: LoopCuts): void;
  /** The edge the hover is on, as core names one; null off every edge. */
  hoveredEdge(): api.EdgeRef | null;
  /** The hovered loop drawn again for other cuts, asking core nothing. */
  redrawLoop(cuts: LoopCuts): void;
  /** Where a drag on the pick measures from; null outside edit mode. */
  dragFrame(): DragFrame | null;
}

/** The tool's handle in the view, as its drag asks it (view/pull-arrow.ts). */
export interface HandlePress {
  /** Whether a press at `px` is on it. */
  hit(px: Px): boolean;
  /** A drag from `press` along the handle as it is drawn now, of a value that is `start`; null while none shows. `least`: the smallest it gives. */
  begin(o: { press: Px; start: number; snapFt: number; least?: number }): ValueDrag | null;
  /** That drag is over. */
  done(): void;
}

/** The panel's side of a tool's own pointer handling (ToolPanel). */
export interface ToolView {
  values(): ReadonlyMap<string, unknown>;
  /** Sets row `key` (undefined: its default), shown as `words` for a picked row, and previews again. */
  set(key: string, value: unknown, words?: string): void;
  /** Says `words` in the status bar. */
  status(words: string): void;
  /** A drag has row `key` at `value`, with the pointer at `px`: it shows in the row's field and at the pointer, where it can be typed, and on the part. */
  drag(key: string, value: number, px: Px): void;
  /** That drag is over: what it reached is the step, or everything goes back. */
  dropped(keep: boolean): void;
  handle: HandlePress;
  /** Where `at` is drawn. */
  project(at: api.Vec3): Px;
  /** Opens the closed groups holding row `key`. */
  open(key: string): void;
  /** The snap step Ctrl moves by, in feet (the Preferences setting). */
  snapFt(): number;
  edit: ToolEdit;
  /** The knife's side of the view (knife-tool.ts), made at the first call and disposed with the panel. */
  knife(): KnifeHost;
  /** Applies, as the panel's button does. */
  apply(): void;
  /** Closes the panel, changing nothing. */
  close(): void;
}

/**
 * What a tool waits for from the view (ToolPointer): the pointer at rest, a click (true when taken), the wheel (true
 * when taken), a drag from the press `a` to `b` (end: kept at the release, or put back by Esc or a right press; first: before the view's own handles; from:
 * where its dashed guide to the pointer starts), and
 * `stop` as the panel closes. The knife also takes Shift+clicks, double clicks, right clicks, keys and Ctrl+Z.
 */
export interface ToolWant {
  hover?(px: Px, mods: Mods): void;
  /** The pointer left the view. */
  left?(): void;
  click?(px: Px, mods: Mods): boolean;
  /** A click with Shift held; without it the view toggles its pick. */
  shiftClick?(px: Px, mods: Mods): boolean;
  /** The second click of a double click (the first came as a click). */
  double?(px: Px, mods: Mods): boolean;
  /** A right click, in place of the context menu. */
  menu?(px: Px): void;
  wheel?(px: Px, dy: number): boolean;
  drag?: { takes?(px: Px): boolean; first?(px: Px): boolean; move(a: Px, b: Px, mods: Mods): void; end(keep: boolean): void; from?(): Px | null };
  stop?(): void;
  /** A layer of keys of the tool's own, and what they do: each is registered while the panel is open. */
  layer?: KeyContext;
  keys?: Readonly<Partial<Record<ActionId, () => void>>>;
  /** What the label at the pointer says while the tool is open: null for the part's name, '' for none (ToolWait.name). */
  name?(px: Px): string | null;
  /** Ctrl+Z while the tool has a step of its own to take back; else it is the design's. */
  undo?: { takes(): boolean; run(): void };
}

/** Shift held: the pointer's travel counts this much, as Blender's precision and the transforms' (transform.ts). */
const FINE = 0.1;
/** A full snap step is too coarse for a bevel or inset width, so Ctrl on these drags snaps to a tenth of it (5 cm at the default 0.5 m). */
export const HULL_SNAP_DIVISOR = 10;
/** A normal drawn shorter than this share of a foot across faces the viewer: the drag then goes up the screen. */
const FACING = 0.1;
/** A normal that is drawn short makes long ways of small drags: from this share of a foot across on (squared), the value goes slower than what is drawn. */
const LEANS = 0.08;
/** The least width a drag sets: about 3 mm, so the width never reaches 0, which core refuses. */
const LEAST_WIDTH_FT = 0.01;
/** An inset pressed nearer the pick's middle than this many pixels has no room to near it, so the press starts no drag. */
const NEAR_PX = 40;

/**
 * A drag that sets one length: push-pull's distance along the faces' normal as drawn (`along`: the pointer's travel
 * along it; facing the viewer, up the screen), inset's width as the pointer nears the pick's middle (`in`), bevel's as
 * it leaves it (`out`), both as Blender's: the width changes by how much nearer to or farther from the middle the
 * pointer is than at the press. It starts from the row's value. Shift counts the travel a tenth while held, and
 * letting it go keeps what was reached; Ctrl puts the value on steps. A width never goes below LEAST_WIDTH_FT, nor any value below `least`.
 */
export class ValueDrag {
  private counted = 0;
  private last = 0;

  constructor(private readonly o: { kind: 'along' | 'in' | 'out'; start: number; press: Px; frame: DragFrame; snapFt: number; least?: number }) {}

  /** The pointer's travel from the press, in feet, as this drag counts it. */
  private travel(px: Px): number {
    const { kind, press, frame } = this.o;
    if (kind === 'along') {
      const a = frame.along;
      const dx = px[0] - press[0];
      const dy = px[1] - press[1];
      if (!a || Math.hypot(a[0], a[1]) < FACING * frame.pxPerFt) return -dy / frame.pxPerFt;
      return (dx * a[0] + dy * a[1]) / Math.max(a[0] * a[0] + a[1] * a[1], LEANS * frame.pxPerFt * frame.pxPerFt);
    }
    const from = (p: Px): number => Math.hypot(p[0] - frame.center[0], p[1] - frame.center[1]);
    const out = (from(px) - from(press)) / frame.pxPerFt;
    return kind === 'out' ? out : -out;
  }

  /** The pointer at `px` with `mods` held: the value it sets, in feet. */
  move(px: Px, mods: Mods): number {
    const raw = this.travel(px);
    this.counted += (raw - this.last) * (mods.shift ? FINE : 1);
    this.last = raw;
    let v = this.o.start + this.counted;
    if (mods.ctrl) {
      v = snapTo(v, this.o.snapFt / HULL_SNAP_DIVISOR);
    }
    const least = this.o.least ?? (this.o.kind === 'along' ? -Infinity : LEAST_WIDTH_FT);
    v = Math.max(v, least);
    return Math.round(v * 1e9) / 1e9 + 0;
  }
}

/** One notch of a mouse wheel, in pixels as the wheel event gives them (a trackpad sends many small events for one). */
const NOTCH_PX = 100;
/** A loop that is slid stops in the middle of its edge by itself when it is this near, and with Ctrl goes in steps; it stays this far from both ends. */
const MIDDLE_WITHIN = 0.03;
const SLIDE_STEP = 0.05;
const SLIDE_END = 0.01;

/** How far along the edge drawn from `a` to `b` the pointer is, from 0 to 1, as a loop slides along it. */
export function alongEdge(px: Px, a: Px, b: Px, mods: Mods): number {
  const [x, y] = [b[0] - a[0], b[1] - a[1]];
  const l2 = x * x + y * y;
  let k = l2 > 0 ? ((px[0] - a[0]) * x + (px[1] - a[1]) * y) / l2 : 0.5;
  if (mods.ctrl) k = Math.round(k / SLIDE_STEP) * SLIDE_STEP;
  else if (!mods.shift && Math.abs(k - 0.5) <= MIDDLE_WITHIN) k = 0.5;
  return Math.round(Math.min(1 - SLIDE_END, Math.max(SLIDE_END, k)) * 1e4) / 1e4;
}

/**
 * Loop cut's view: the hover draws the loop, a click on an edge picks it, the wheel over one changes the count by one a
 * notch, and a drag along the edge slides one loop to where the pointer is. The wheel's travel is gathered until it makes
 * a notch (what is left over then is dropped, so a notch read as 125 px on a scaled screen is still one); turning the
 * other way starts again.
 */
function loopCutPointer(v: ToolView): ToolWant {
  let gathered = 0;
  /** A loop being slid: its edge's ends as they are drawn, and the count that the slide took the place of. */
  let slid: { readonly a: Px; readonly b: Px; readonly count: unknown } | null = null;
  const cuts = (): LoopCuts => {
    const at = v.values().get('opts.at');
    const count = v.values().get('opts.count');
    return typeof at === 'number' ? { at } : { count: typeof count === 'number' ? count : 1 };
  };
  return {
    hover: (px) => v.edit.hoverLoop(px, cuts()),
    click: () => {
      const e = v.edit.hoveredEdge();
      if (!e) return false;
      v.set('edge', e, TEXT.toolPanel.picked(1, 'edge'));
      return true;
    },
    wheel: (_px, dy) => {
      if (!v.edit.hoveredEdge() || dy === 0) return false;
      if (Math.sign(gathered) !== Math.sign(dy)) gathered = 0;
      gathered += dy;
      const notches = Math.trunc(gathered / NOTCH_PX);
      if (notches === 0) return true;
      gathered = 0;
      // As Blender's: the wheel turned away from the user adds a loop, toward takes one off; a fraction gives way to a count.
      const now = cuts().count ?? 1;
      const next = Math.min(64, Math.max(1, now - notches));
      if (v.values().has('opts.at')) v.set('opts.at', undefined);
      if (next !== now || !v.values().has('opts.count')) v.set('opts.count', next);
      v.open('opts.count');
      v.edit.redrawLoop(cuts());
      return true;
    },
    drag: {
      takes: () => v.edit.hoveredEdge() !== null,
      move: (_a, b, mods) => {
        if (!slid) {
          const e = v.edit.hoveredEdge();
          if (!e || !('a' in e)) return;
          slid = { a: v.project(e.a as api.Vec3), b: v.project(e.b as api.Vec3), count: v.values().get('opts.count') };
          v.set('edge', e, TEXT.toolPanel.picked(1, 'edge'));
          // One loop at a place takes the place of a count of even ones.
          if (slid.count !== undefined) v.set('opts.count', undefined);
        }
        v.drag('opts.at', alongEdge(b, slid.a, slid.b, mods), b);
        v.edit.redrawLoop(cuts());
      },
      end: (keep) => {
        const was = slid;
        slid = null;
        if (!was) return;
        v.dropped(keep);
        if (!keep && was.count !== undefined) v.set('opts.count', was.count);
        v.edit.hoverLoop(null, cuts());
      },
    },
    stop: () => v.edit.hoverLoop(null, cuts()),
  };
}

/**
 * A tool whose drag in the view sets row `key`. A drag on the tool's handle, and any drag of push-pull's, goes along the handle as it is drawn, so that the handle stays
 * under the pointer. A drag elsewhere in the view goes by the pick's middle (ValueDrag `kind`), with a dashed guide from there.
 */
const dragSets = (key: string, kind: 'along' | 'in' | 'out') => (v: ToolView): ToolWant => {
  let drag: ValueDrag | null = null;
  let center: Px | null = null;
  const least = kind === 'along' ? {} : { least: LEAST_WIDTH_FT };
  return {
    drag: {
      first: (px) => v.handle.hit(px),
      takes: (px) => {
        if (v.handle.hit(px)) return true;
        const frame = kind === 'in' ? v.edit.dragFrame() : null;
        if (!frame || Math.hypot(px[0] - frame.center[0], px[1] - frame.center[1]) >= NEAR_PX) return true;
        v.status(TEXT.toolPanel.insetNearMiddle);
        return false;
      },
      from: () => (drag ? center : null),
      move: (a, b, mods) => {
        if (!drag) {
          const s = v.values().get(key);
          const o = { press: a, start: typeof s === 'number' ? s : 0, snapFt: v.snapFt(), ...least };
          drag = kind === 'along' || v.handle.hit(a) ? v.handle.begin(o) : null;
          center = null;
          if (!drag) {
            const frame = v.edit.dragFrame();
            if (!frame) return;
            center = kind === 'along' ? null : frame.center;
            drag = new ValueDrag({ kind, frame, ...o });
          }
        }
        v.drag(key, drag.move(b, mods), b);
      },
      end: (keep) => {
        if (!drag) return;
        drag = null;
        v.handle.done();
        v.dropped(keep);
      },
    },
  };
};

/**
 * Conform to surface's viewport drag: dragging vertically adjusts Surface offset in real time (Shift for fine
 * precision, Ctrl to snap to steps), while clicks still select faces or parts normally. Esc or right-click during
 * the drag puts the offset back where it started; letting go keeps it in the panel for Apply.
 */
function conformPointer(v: ToolView): ToolWant {
  const PX_PER_FT = 120;
  let drag: { start: number; had: boolean; lastY: number; counted: number } | null = null;
  return {
    drag: {
      takes: () => v.values().has('part') && v.values().has('target'),
      move: (a, b, mods) => {
        if (!drag) {
          const cur = v.values().get('opts.offset');
          drag = { start: typeof cur === 'number' ? cur : 0, had: cur !== undefined, lastY: a[1], counted: 0 };
        }
        const dy = -(b[1] - drag.lastY) / PX_PER_FT;
        drag.lastY = b[1];
        drag.counted += dy * (mods.shift ? FINE : 1);
        let next = drag.start + drag.counted;
        if (mods.ctrl) next = snapTo(next, v.snapFt() / HULL_SNAP_DIVISOR);
        next = Math.round(next * 1e4) / 1e4 + 0;
        v.set('opts.offset', next);
      },
      end: (keep) => {
        if (!drag) return;
        const was = drag;
        drag = null;
        if (!keep) v.set('opts.offset', was.had ? was.start : undefined);
      },
    },
  };
}

/** Whether `key` is `under` or inside it ('opts.within.u' is inside 'opts.within'). */
const inside = (key: string, under: string): boolean => key === under || key.startsWith(`${under}.`);

const isVec3 = (v: unknown): v is api.Vec3 => Array.isArray(v) && v.length === 3 && v.every((x) => typeof x === 'number');
export const isPlane = (v: unknown): v is Plane => typeof v === 'object' && v !== null && isVec3((v as Plane).point) && isVec3((v as Plane).normal);

/** Whether tool `t` shows the row at `key` (and sends its value) with these values. */
export function shownRow(t: HullTool, key: string, values: ReadonlyMap<string, unknown>): boolean {
  return !t.hidden?.(key, values);
}

/** The tool's one edit with `args`, as every hand edit is wrapped (api.handEdits): live symmetry and linked duplicates follow it. */
const wrapped = (op: HullToolOp) => (args: unknown[], ctx: Pick<WorkspaceContext, 'session'>): api.Edit[] =>
  api.handEdits([{ op, args } as api.Edit], ctx.session.host.companion);

const ICON: Record<HullToolOp, IconName> = {
  subdivideParts: 'grid-2x2',
  slicePart: 'slice',
  cutPart: 'scissors',
  addPlates: 'layers',
  loopCut: 'columns-2',
  pushPull: 'arrow-up-from-line',
  inset: 'square-square',
  bevelEdges: 'square-round-corner',
  knifeCut: 'knife',
  bridge: 'cylinder',
  decimateParts: 'triangle-dashed',
  shellPart: 'box',
  deformPart: 'spline',
  arrayPart: 'copy',
  symmetrizePart: 'square-axis-dashed-vertical',
  filletParts: 'squircle',
  conformToSurface: 'conform',
  smoothParts: 'smooth-angle',
};

/** How many places a line of the status bar names. */
const PLACES_SAID = 3;

/**
 * Where a bevel isn't as asked for, from the core's note (rust: `Bevelled::note`), whose places are in feet:
 * - "4.7 cm wide at the narrowest, as there is no room for more at (x, y, z)", and "2 more places are narrower or in fewer segments";
 * - "in 3 segments, as more would leave slivers at (x, y, z)";
 * - "it narrows to 1.2 cm near (x, y, z), and narrows at 2 more places";
 * - "closed flat at (x, y, z), (x, y, z), 2 more";
 * - "left crisp: the edge at (x, y, z), why; 2 ft of the edge at (x, y, z), why; 2 more".
 * What stays sharp comes first, and several of these at once name one place each, so that the line stays short.
 */
function bevelTold(notes: readonly string[], units: Units): string | null {
  const T = TEXT.toolPanel.bevel;
  const all = notes.join('\n');
  const number = (pattern: RegExp, from = all) => Number(from.match(pattern)?.[1] ?? 0);
  const places = (list: string) => list.match(/\([^)]*\)/g) ?? [];
  const width = (figure: string, unit: string) => {
    const ft = Number(figure) * { mm: 0.001, cm: 0.01, m: 1 }[unit as 'mm' | 'cm' | 'm'] * FEET_PER_METER;
    return { ft, text: units === 'm' ? `${figure} ${unit}` : formatLength(ft, units) };
  };
  const sharp = all.match(/left crisp: (.*)/)?.[1];
  const flat = all.match(/closed flat at ([^;\n]*)/)?.[1];
  const spot = all.match(/it narrows to ([\d.]+) (mm|cm|m) near (\([^)]*\))/);
  const narrower = [...all.matchAll(/([\d.]+) (mm|cm|m) wide at the narrowest, as there is no room for more at (\([^)]*\))/g)].map((m) => ({ ...width(m[1]!, m[2]!), at: m[3]! }));
  const least = narrower.reduce<(typeof narrower)[number] | null>((a, b) => (a && a.ft <= b.ft ? a : b), null);
  const fewer = [...all.matchAll(/in \d+ segments, as more would leave slivers at (\([^)]*\))/g)].map((m) => m[1]!);
  const unnamed = number(/(\d+) more places are narrower or in fewer segments/);
  const several = [sharp, least, spot, flat, fewer[0]].filter(Boolean).length > 1;
  /** The first few places in the unit shown, and how many more there are. */
  const said = (list: readonly string[], more: number): [string[], number] => {
    const named = list.slice(0, several ? 1 : PLACES_SAID);
    return [named.map((p) => placesIn(`at ${p}`, units)), list.length - named.length + more];
  };
  return [
    ...(sharp ? [T.sharp(...said(places(sharp), number(/; (\d+) more$/, sharp)))] : []),
    ...(least ? [T.narrower(least.text, ...said(narrower.map((x) => x.at), unnamed))] : []),
    ...(spot ? [T.spots(width(spot[1]!, spot[2]!).text, ...said([spot[3]!], number(/narrows at (\d+) more places?/)))] : []),
    ...(flat ? [T.flat(...said(places(flat), number(/(\d+) more$/, flat)))] : []),
    ...(fewer.length ? [T.fewer(...said(fewer, least ? 0 : unnamed))] : []),
  ].join(' ') || null;
}

/** What each tool adds to the common rule: rows it leaves out, the side it shades, edits it can't make yet. */
const OWN: { [K in HullToolOp]?: Partial<Pick<HullTool, 'note' | 'drawing' | 'hidden' | 'own' | 'taken' | 'handle' | 'shade' | 'edits' | 'idle' | 'pointer' | 'opened' | 'start' | 'told' | 'drawnPlane'>> } = {
  subdivideParts: {
    // Crease weight (0..1) is held beside Sharp edges and applied onto each picked edge.
    taken: (values) => {
      if (!values.has(CREASE_WEIGHT_KEY)) return values;
      const w = values.get(CREASE_WEIGHT_KEY);
      const out = new Map(values);
      out.delete(CREASE_WEIGHT_KEY);
      const creases = out.get('opts.creases');
      if (Array.isArray(creases) && creases.length > 0 && typeof w === 'number') {
        const weight = Math.min(1, Math.max(0, w));
        out.set(
          'opts.creases',
          creases.map((e) => (e && typeof e === 'object' ? { ...(e as Record<string, unknown>), weight } : e)),
        );
      }
      return out;
    },
  },
  cutPart: {
    // keepCutter only applies to a Part cutter; hide it (and omit from args) for Shape cutters or when no cutter part is set.
    hidden: (key, values) => key === 'opts.keepCutter' && (!values.has('cutter') || values.has('cutter.frame')),
  },
  slicePart: {
    // The rectangle keeps a split to part of the plane; a trim takes no rectangle.
    hidden: (key, values) => inside(key, 'opts.within') && values.get('opts.mode') !== 'split',
    // Take Off says it, in plain sight (slice-rows.ts).
    own: (key) => key === 'opts.mode',
    taken: (values) => {
      const p = values.get('plane');
      return sliceSide(values) === 'other' && isPlane(p) ? new Map(values).set('plane', flipped(p)) : values;
    },
    // A trim takes one side away: that side is drawn shaded.
    shade: (values) => {
      const p = values.get('plane');
      const side = sliceSide(values);
      return side === 'neither' || !isPlane(p) ? null : side === 'other' ? flipped(p) : p;
    },
  },
  addPlates: {
    // No plate yet: the user is to click the part.
    idle: (values) => ([...values.keys()].some((k) => k.startsWith('plates.')) ? null : TEXT.toolPanel.hints.addPlates),
    edits: (args, ctx) => {
      if (!Array.isArray(args[1]) || args[1].length === 0) throw new Error(TEXT.toolPanel.hints.addPlates);
      return wrapped('addPlates')(args, ctx);
    },
  },
  loopCut: {
    // No edge yet: the user is to hover one and click it.
    idle: (values) => (values.has('edge') ? null : TEXT.toolPanel.hints.loopCut),
    edits: (args, ctx) => {
      if (args[1] === undefined) throw new Error(TEXT.toolPanel.hints.loopCut);
      return wrapped('loopCut')(args, ctx);
    },
    pointer: loopCutPointer,
    // The count and the place along the edge are what loop cut is about: shown from the start.
    opened: ['opts.count'],
  },
  // Fillet, Bridge and Conform to surface wait for two picks: what to pick is said before the edit is asked for.
  filletParts: { idle: (values) => (values.has('a') && values.has('b') ? null : TEXT.toolPanel.hints.filletParts) },
  conformToSurface: {
    idle: (values) => (values.has('part') && values.has('target') ? null : TEXT.toolPanel.hints.conformToSurface),
    // Faces, surface offset, thickness and direction are what the user tunes right away: shown from the start.
    opened: ['opts.offset'],
    pointer: conformPointer,
  },
  bridge: { idle: (values) => (values.has('endA') && values.has('endB') ? null : TEXT.toolPanel.hints.bridge) },
  knifeCut: {
    // No line yet: the user is to click the part.
    idle: (values) => (values.has('cut') ? null : TEXT.toolPanel.hints.knifeCut),
    edits: (args, ctx) => {
      const cut = args[1] as Partial<api.KnifeCut> | undefined;
      if (!cut?.lines?.length) throw new Error(TEXT.toolPanel.hints.knifeCut);
      return wrapped('knifeCut')(args, ctx);
    },
    // Lines that don't end where they began may still be on their way to an edge or around to their start.
    drawing: (values) => {
      const lines = (values.get('cut') as api.KnifeCut | undefined)?.lines;
      const first = lines?.[0]?.points[0];
      const last = lines?.at(-1)?.points.at(-1);
      return first !== undefined && last !== undefined && String(first) !== String(last);
    },
    pointer: knifePointer,
  },
  // A new segment is E's (edge-extrude.ts): the panel and the arrow lengthen.
  pushPull: { hidden: (key) => key === 'opts.segment', pointer: dragSets('opts.distance', 'along'), handle: { kind: 'pull', key: 'opts.distance' } },
  inset: { pointer: dragSets('opts.width', 'in'), handle: { kind: 'rim', key: 'opts.width' } },
  bevelEdges: {
    // No edge yet: what to pick is said, not core's refusal of an empty list.
    idle: (values) => (values.has('edges.sharperThanDeg') || (values.get('edges.edges') as unknown[] | undefined)?.length ? null : TEXT.toolPanel.pickEdges),
    pointer: dragSets('opts.width', 'out'),
    handle: { kind: 'edge', key: 'opts.width' },
    told: bevelTold,
  },
  // Shading only. The panel takes Hull and Mesh parts, so the edit's state (doors and their like) has nothing to name.
  smoothParts: {
    note: TEXT.toolPanel.notes.smoothParts,
    hidden: (key) => key === 'opts.state',
    // The crease angle is all there is to choose: shown from the start.
    opened: ['opts.creaseDeg'],
  },
  decimateParts: {
    start: (key, o) => {
      // Half the triangles the parts have now, a share of a half, or an error bound of 1 cm (core's own bound).
      if (key === 'opts.target.triangles') return Math.floor(o.ids.reduce((n, id) => n + trianglesOf(o.design, id), 0) / 2);
      if (key === 'opts.target.ratio') return 0.5;
      if (key === 'opts.target.maxErrorFt') return 0.01 * FEET_PER_METER;
      return undefined;
    },
  },
  deformPart: { start: deformStart },
  arrayPart: {
    start: (key, o) => {
      // Along the ship's length, a part and a half's length on: the copies clear each other with a gap between.
      if (key === 'spec.line.step') {
        const span = o.box ? (o.box.max[1] ?? 0) - (o.box.min[1] ?? 0) : 0;
        return [0, span > 0 ? niceFeet(1.5 * span) : niceFeet(10), 0];
      }
      // Round the ship's fore-and-aft axis through the origin, as the game's Paste Radial turns about the centerline,
      // or through the 3D cursor when the header's Pivot is 3D Cursor (Blender's Spin works about the cursor).
      if (key === 'spec.radial.count') return 4;
      if (key === 'spec.radial.axis') return 'y';
      if (key === 'spec.radial.through') return o.pivot ? [...o.pivot] : [0, 0, 0];
      return undefined;
    },
    // Into Parts or Same is the array's other choice: shown from the start.
    opened: ['opts.into'],
    // Linked copies are parts of their own, so Linked goes with Parts only.
    hidden: (key, values) => key === 'opts.linked' && values.get('opts.into') === 'same',
  },
  symmetrizePart: {
    // The plane and the side kept are the whole of symmetrize: shown from the start.
    opened: ['sym.axis'],
    // The side not kept is the one the edit takes away: drawn shaded, as Slice's trim side is.
    shade: (values) => {
      const a = values.get('sym.axis');
      const i = a === 'y' ? 1 : a === 'z' ? 2 : 0;
      const at = values.get('sym.at');
      const point: [number, number, number] = [0, 0, 0];
      point[i] = typeof at === 'number' ? at : 0;
      const normal: [number, number, number] = [0, 0, 0];
      normal[i] = values.get('sym.keep') === 'negative' ? 1 : -1;
      return { point, normal };
    },
    drawnPlane: (values, box) => {
      if (!box) return null;
      const a = values.get('sym.axis');
      const axis = a === 'y' || a === 'z' ? a : 'x';
      const at = values.get('sym.at');
      return { quad: planeQuad(box as unknown as Parameters<typeof planeQuad>[0], { axis, at: typeof at === 'number' ? at : 0, keep: 'positive' }), colour: planeColour(axis) };
    },
  },
};

/** Which side of its plane a slice takes off: the one the arrow points to, the other, or neither, when it only draws an edge there. */
export type SliceSide = 'this' | 'other' | 'neither';
/** The row that holds 'other'. The edit has no such value: `taken` turns the plane round for it, and the arrow in the view stays as it points. */
export const SIDE_KEY = 'side';
/** The row that holds Subdivide's crease weight (0..1, default 1); `taken` applies it to each picked edge in opts.creases. */
export const CREASE_WEIGHT_KEY = 'creaseWeight';

/** Cut's mode-aware default for opts.keepCutter: false for subtract and union, true for pocket, hole and intersect. */
export function defaultKeepCutter(mode: unknown): boolean {
  return mode !== 'subtract' && mode !== 'union';
}

export function sliceSide(values: ReadonlyMap<string, unknown>): SliceSide {
  return values.get('opts.mode') === 'split' ? 'neither' : values.get(SIDE_KEY) === 'other' ? 'other' : 'this';
}

const flipped = (p: Plane): Plane => ({ point: [...p.point] as api.Vec3, normal: [-p.normal[0] + 0, -p.normal[1] + 0, -p.normal[2] + 0] });

/** The direction an array's line step points: its own, or `last` while it is zero, so its arrow stays to be grabbed. */
export function stepDirection(step: api.Vec3, last: api.Vec3): api.Vec3 {
  return axisDir(step) ?? last;
}

/**
 * The panel's start values laid again for a changed part: each row in `started` (the start values it gave, in form
 * order) whose value is still the one it started with is set to `own`'s answer now, and `started` follows. A row the
 * user changed (typed, dragged, or set by a gizmo) no longer matches and keeps its value.
 */
export function retakeStarts(values: Map<string, unknown>, started: Map<string, unknown>, own: (key: string) => unknown): void {
  for (const [k, was] of [...started]) {
    if (!values.has(k) || JSON.stringify(values.get(k)) !== JSON.stringify(was)) continue;
    const v = own(k);
    if (v === undefined) continue;
    values.set(k, v);
    started.set(k, v);
  }
}

/** The triangles part `id` holds, as decimate counts them: each face's triangles. */
function trianglesOf(d: api.Design, id: number): number {
  return figuresOf(d, [id], ['triangles']).triangles ?? 0;
}

/** The world axis along `box`'s longest side: 'x', 'y' or 'z' (the first of equals). */
function longestAxis(box: Box | null): 'x' | 'y' | 'z' {
  const span = [0, 1, 2].map((i) => (box ? (box.max[i] ?? 0) - (box.min[i] ?? 0) : 0));
  const k = span.indexOf(Math.max(...span));
  return (['x', 'y', 'z'] as const)[k]!;
}

/**
 * Deform's starts, as Blender's Simple Deform on an object: along the part's longest side through its middle, from end
 * to end, so the whole part tapers to half, twists or bends 45°; a bend toward a side square to the axis (up, or x for
 * an upright axis).
 */
function deformStart(key: string, o: StartFrom): unknown {
  const axisNow = (): 'x' | 'y' | 'z' | api.Vec3 => {
    const a = o.values.get('range.axis');
    return a === 'x' || a === 'y' || a === 'z' || isVec3(a) ? a : longestAxis(o.box);
  };
  switch (key) {
    case 'deform.taper.scale':
    case 'deform.taper.scale.0':
    case 'deform.taper.scale.1':
      return 0.5;
    case 'deform.twist.angleDeg':
    case 'deform.bend.angleDeg':
      return 45;
    case 'deform.bend.toward': {
      const d = axisDir(axisNow()) ?? [0, 1, 0];
      return Math.abs(d[2]) > 0.9 ? [1, 0, 0] : [0, 0, 1];
    }
    case 'range.axis':
      return longestAxis(o.box);
    case 'range.through':
      if (o.pivot) return [...o.pivot]; // the 3D cursor, as the header's Pivot says
      return o.box ? ([0, 1, 2].map((i) => ((o.box!.min[i] ?? 0) + (o.box!.max[i] ?? 0)) / 2) as unknown as api.Vec3) : [0, 0, 0];
    case 'range.from':
    case 'range.to': {
      const t = o.values.get('range.through');
      const d = axisDir(axisNow());
      const span = d ? extentAlong(o.design, o.ids, isVec3(t) ? t : [0, 0, 0], d) : null;
      return span ? span[key === 'range.from' ? 0 : 1] : undefined;
    }
    default:
      return undefined;
  }
}

/** The unit direction of an axis as the edits take one ('x', 'y', 'z' or a direction [x, y, z]); null for none. */
export function axisDir(a: unknown): api.Vec3 | null {
  if (a === 'x') return [1, 0, 0];
  if (a === 'y') return [0, 1, 0];
  if (a === 'z') return [0, 0, 1];
  if (!isVec3(a) || Math.hypot(...a) < 1e-12) return null;
  return clean(unit(a));
}

/** A direction as an axis row keeps it: 'x', 'y' or 'z' when it runs along one that way, else the direction itself. */
export function axisValue(dir: api.Vec3): 'x' | 'y' | 'z' | api.Vec3 {
  const d = clean(unit(dir));
  const k = d.findIndex((x) => x === 1);
  return k >= 0 ? (['x', 'y', 'z'] as const)[k]! : d;
}

/** Where parts `ids` of `d` start and end along unit `dir` from `through`, in feet; null for no faces. */
export function extentAlong(d: api.Design, ids: readonly number[], through: api.Vec3, dir: api.Vec3): [number, number] | null {
  const span = figuresOf(d, ids, ['spread'], { along: dir }).spread;
  const at = (k: number): number => Math.round((k - dot(through, dir)) * 1e9) / 1e9 + 0;
  return span ? [at(span[0]), at(span[1])] : null;
}

/**
 * Whether the panel says live symmetry doesn't apply: one of the parts the tool works on (`targets`) has it on (`live`)
 * and the tool's edit isn't one live symmetry follows (array, symmetrize, fillet, plates).
 */
export function notMirrored(op: HullToolOp, targets: readonly number[], live: Readonly<Record<string, unknown>>): boolean {
  return !api.LIVE_SYMMETRY_OPS.includes(op) && targets.some((id) => Object.hasOwn(live, String(id)));
}

export const HULL_TOOLS: readonly HullTool[] = Object.freeze(
  HULL_TOOL_LIST.map((t): HullTool => {
    const hint = (TEXT.toolPanel.hints as Partial<Record<HullToolOp, string>>)[t.op];
    return {
      op: t.op,
      icon: ICON[t.op],
      mode: t.mode,
      ...(t.shading ? { shading: t.shading } : {}),
      name: TEXT.hullTools[t.op],
      tip: TEXT.toolPanel.tips[t.op],
      ...(hint ? { hint } : {}),
      edits: wrapped(t.op),
      ...OWN[t.op],
    };
  }),
);

/** Hull tool `op`. */
export function hullTool(op: HullToolOp): HullTool {
  return HULL_TOOLS.find((t) => t.op === op)!;
}

// ------------------------------------------------------------------ frames, sections and plates

const minus = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const scale = (a: api.Vec3, k: number): api.Vec3 => [a[0] * k, a[1] * k, a[2] * k];
const unit = (a: api.Vec3): api.Vec3 => {
  const l = Math.hypot(...a);
  return l > 0 ? scale(a, 1 / l) : [0, 0, 0];
};
/** Rounds away float dust (1e-17 → 0, 0.9999999999999999 → 1) and -0, so a frame reads as it is. */
const clean = (a: api.Vec3): api.Vec3 => [a[0], a[1], a[2]].map((x) => Math.round(x * 1e12) / 1e12 + 0) as unknown as api.Vec3;

/**
 * A frame on plane `p`: its origin the plane's point, u square to the normal (along `u` laid in the plane when given,
 * else along x, or y for a plane facing x), v = normal × u, so u × v is the plane's normal.
 */
export function frameOn(p: Plane, u?: api.Vec3): Frame {
  const n = unit(p.normal);
  const flat = (a: api.Vec3): api.Vec3 => minus(a, scale(n, dot(n, a)));
  let uu = u ? flat(u) : ([0, 0, 0] as api.Vec3);
  if (Math.hypot(...uu) < 1e-9) uu = flat(Math.abs(n[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]);
  uu = unit(uu);
  return { origin: [...p.point] as api.Vec3, u: clean(uu), v: clean(cross(n, uu)) };
}

/** The plane a frame lies in: its origin, and u × v as the normal. */
export function planeOfFrame(f: Frame): Plane {
  return { point: [...f.origin] as api.Vec3, normal: clean(unit(cross(f.u, f.v))) };
}

/** A section as the loft offers them: an ellipse, or a box with rounded corners (`radius` in feet). */
export function sectionOf(kind: SectionKind, width: number, height: number, radius = 0): api.ProfileSpec {
  return kind === 'ellipse' ? { ellipse: { width, height } } : { roundedRect: { width, height, radius } };
}

/**
 * The plate a click at `point` on host face `face` makes: its frame there, square to the face's drawn side, u along the
 * face's longest side; a box with slightly rounded corners a quarter of the face across each way, on the metric 1-2-5
 * steps; lift 2 % of the host's box diagonal (`box`), stepped the same.
 */
export function plateAt(face: FacePlaces, point: api.Vec3, box: Box | null): Plate {
  let sum: api.Vec3 = [0, 0, 0];
  const edges = new Map<string, { a: api.Vec3; b: api.Vec3; n: number }>();
  const key = (p: readonly number[]): string => p.map((x) => x.toFixed(6)).join(',');
  for (const t of face.tris) {
    if (t.length !== 3) continue;
    const [a, b, c] = t.map((x) => [...x.pos] as api.Vec3) as [api.Vec3, api.Vec3, api.Vec3];
    const dn = drawnNormal(a, b, c);
    sum = [sum[0] + dn[0], sum[1] + dn[1], sum[2] + dn[2]];
    for (const [p, q] of [[a, b], [b, c], [c, a]] as const) {
      const k = [key(p), key(q)].sort().join('|');
      const e = edges.get(k);
      if (e) e.n++;
      else edges.set(k, { a: p, b: q, n: 1 });
    }
  }
  // The face's sides are the edges one triangle has; a diagonal inside it two.
  let longest: api.Vec3 | undefined;
  let most = 0;
  for (const e of edges.values()) {
    const d = minus(e.b, e.a);
    const l = Math.hypot(...d);
    if (e.n === 1 && l > most + 1e-9) [most, longest] = [l, d];
  }
  const frame = frameOn({ point: [...point] as api.Vec3, normal: unit(sum) }, longest);
  const along = (dir: api.Vec3): number => {
    const ds = face.tris.flat().map((c) => dot(c.pos as api.Vec3, dir));
    return Math.max(...ds) - Math.min(...ds);
  };
  const width = niceFeet(along(frame.u) / 4);
  const height = niceFeet(along(frame.v) / 4);
  const diag = box ? Math.hypot(...[0, 1, 2].map((i) => (box.max[i] ?? 0) - (box.min[i] ?? 0))) : 0;
  return {
    outline: sectionOf('roundedBox', width, height, niceFeet(Math.min(width, height) / 10)),
    frame,
    lift: diag > 0 ? niceFeet(0.02 * diag) : niceFeet(0.25),
    kind: 'plate',
  };
}

/**
 * The plate a click at `point` lands within, by index in `plates`; -1 for none. Within: inside its outline in its
 * frame (an ellipse, or a box with its corners rounded), and from its sink below the frame's plane to its lift above
 * it. Of plates overlapping there, the one placed last, as it is drawn over the others.
 */
export function plateUnder(plates: readonly (Omit<Plate, 'kind'> & { sink?: number })[], point: api.Vec3): number {
  const EPS = 1e-6;
  for (let i = plates.length - 1; i >= 0; i--) {
    const p = plates[i]!;
    const d = minus(point, p.frame.origin);
    const n = unit(cross(p.frame.u, p.frame.v));
    const h = dot(d, n);
    if (h < -(p.sink ?? 0) - EPS || h > p.lift + EPS) continue;
    const x = Math.abs(dot(d, unit(p.frame.u)));
    const y = Math.abs(dot(d, unit(p.frame.v)));
    const o = p.outline as { ellipse?: { width: number; height: number }; roundedRect?: { width: number; height: number; radius?: number } };
    if (o.ellipse) {
      const [a, b] = [o.ellipse.width / 2, o.ellipse.height / 2];
      if (a > 0 && b > 0 && (x / a) ** 2 + (y / b) ** 2 <= 1 + EPS) return i;
    } else if (o.roundedRect) {
      const [a, b] = [o.roundedRect.width / 2, o.roundedRect.height / 2];
      const r = Math.min(o.roundedRect.radius ?? 0, a, b);
      if (x > a + EPS || y > b + EPS) continue;
      // In a corner's square, only inside its round.
      const [cx, cy] = [x - (a - r), y - (b - r)];
      if (cx <= 0 || cy <= 0 || cx * cx + cy * cy <= r * r + EPS) return i;
    }
  }
  return -1;
}
