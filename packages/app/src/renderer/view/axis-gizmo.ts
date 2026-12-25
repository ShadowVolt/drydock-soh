// SPDX-License-Identifier: MIT
// The 3D view's ship directions: the corner axis gizmo, the bow marker on the ground's green line, and the ship's
// directions on the horizon. The gizmo is an arrowed triad (the owner's look A): a thin line with a solid arrowhead on
// each plus end in the axis color (look brief §2.4), X, Y or Z just past the tip as upright text in a lighter tint, a
// short faint dashed line on each minus end with no letter, and a small light-gray dot in the middle. Nothing is a
// bubble or a filled circle, and nothing is drawn behind it. Each end's tooltip names its side of the ship; a click on
// an end snaps the view to look from that side, through the numpad's named views. The layout, the shapes and the hit
// test are worked out without the DOM; AxisGizmo and BowMarker draw them as SVG over the canvas.
//
// The directions are the game's: its designer labels the grid Fore at +Y, Aft at -Y, Port at -X and Starboard at +X
// (OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesignplane.cpp:555-573), with Z up; core reads them the same
// way (packages/core-rs/rust/src/render/cameras.rs, checks/diagnostics_ramp.rs side_name).
//
// Prior art: the arrowed axis triad in a CAD view's corner, and Blender's navigation gizmo for the click-to-align
// behavior. The pitfalls: an end hidden behind a nearer one must not take the click (the nearest under the pointer
// does), and the letters must stay upright as the camera turns (they are screen text).
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { VIEW_COLOURS } from '../theme';
import { FEET_PER_METER } from '../core-root';
import type { Box } from './ship-scene';

export type GizmoView = 'front' | 'back' | 'right' | 'left' | 'top' | 'bottom';

/** One end of an axis: its direction, colour, letter (plus ends only), ship-term tooltip and the view a click gives. */
export interface GizmoEnd {
  readonly id: 'starboard' | 'port' | 'fore' | 'aft' | 'up' | 'down';
  readonly dir: api.Vec3;
  readonly colour: number;
  readonly label: string | null;
  /** The end's side of the ship, shown when the pointer is over it: 'Y: fore'. */
  readonly tip: string;
  /** The plus end of its axis: drawn as an arrow with a letter; the minus end as a short dashed line. */
  readonly positive: boolean;
  /** The named view that looks from this end toward the ship (Front looks at the bow, from +Y). */
  readonly view: GizmoView;
}

export const GIZMO_ENDS: readonly GizmoEnd[] = Object.freeze([
  { id: 'starboard', dir: [1, 0, 0], colour: VIEW_COLOURS.axisX, label: 'X', tip: TEXT.ship.endTip.starboard, positive: true, view: 'right' },
  { id: 'port', dir: [-1, 0, 0], colour: VIEW_COLOURS.axisX, label: null, tip: TEXT.ship.endTip.port, positive: false, view: 'left' },
  { id: 'fore', dir: [0, 1, 0], colour: VIEW_COLOURS.axisY, label: 'Y', tip: TEXT.ship.endTip.fore, positive: true, view: 'front' },
  { id: 'aft', dir: [0, -1, 0], colour: VIEW_COLOURS.axisY, label: null, tip: TEXT.ship.endTip.aft, positive: false, view: 'back' },
  { id: 'up', dir: [0, 0, 1], colour: VIEW_COLOURS.axisZ, label: 'Z', tip: TEXT.ship.endTip.up, positive: true, view: 'top' },
  { id: 'down', dir: [0, 0, -1], colour: VIEW_COLOURS.axisZ, label: null, tip: TEXT.ship.endTip.down, positive: false, view: 'bottom' },
] satisfies GizmoEnd[]);

/**
 * The gizmo's sizes on screen, in CSS pixels: how far an end sits from the centre, an end cap's radius, the whole
 * gizmo's square, and its letters' size.
 */
export interface GizmoSize {
  readonly reach: number;
  readonly cap: number;
  readonly size: number;
  readonly letter: number;
}

/** The look brief's smallest caption: no text in the view is set smaller. */
export const TEXT_MIN_PX = 11;

/**
 * The gizmo's smallest sizes, for a view up to VIEW_H_FOR_MIN high. The reach is over a cap's width, so two ends on the
 * same side of the gizmo (both toward the viewer, or both away) never cover each other; the square holds a cap at full
 * reach.
 */
export const GIZMO_PX: GizmoSize = Object.freeze({ reach: 30, cap: 7, size: 80, letter: TEXT_MIN_PX });

/** The view height the smallest sizes are for; a taller view scales the gizmo and the horizon words up with it. */
const VIEW_H_FOR_MIN = 900;

/** How much the view's own marks grow for a view `h` CSS pixels high: 1 up to VIEW_H_FOR_MIN, then in step with it. */
function viewScale(h: number): number {
  return Number.isFinite(h) && h > VIEW_H_FOR_MIN ? h / VIEW_H_FOR_MIN : 1;
}

/** The gizmo's sizes for a view `h` CSS pixels high, scaling with the view as the rest of the interface does; GIZMO_PX at least. */
export function gizmoSize(h: number): GizmoSize {
  const k = viewScale(h);
  if (k === 1) return GIZMO_PX;
  return { reach: GIZMO_PX.reach * k, cap: GIZMO_PX.cap * k, size: Math.round(GIZMO_PX.size * k), letter: Math.round(GIZMO_PX.letter * k) };
}

/** The horizon words' size for a view `h` CSS pixels high: TEXT_MIN_PX at least, growing as the gizmo does. */
export function horizonTextPx(h: number): number {
  return Math.round(TEXT_MIN_PX * viewScale(h));
}

/**
 * How much of an end's hit area a nearer one may cover before the far end's letter is left out (its cap stays, dimmed). An
 * end toward the viewer and one away from it can fall on the same spot (looking along an axis, or Z over -Y when
 * looking down at 45°), and no reach keeps them apart; the near end is drawn over the far one.
 */
export const GIZMO_LABEL_OVERLAP = 0.1;

/** Half the width and height of an end's hit area at gizmo size `px`: round, all one size. */
export function endHalf(_end: GizmoEnd, px: GizmoSize = GIZMO_PX): [number, number] {
  return [px.cap, px.cap];
}

/** An end placed on screen: x right and y down from the gizmo's centre, and depth toward the viewer (-1 to 1). */
export interface PlacedEnd {
  readonly end: GizmoEnd;
  readonly x: number;
  readonly y: number;
  readonly depth: number;
  /** Its hit area's radius. */
  readonly r: number;
  /** Whether its letter is drawn: false when a nearer end covers its hit area (GIZMO_LABEL_OVERLAP), or it has none. */
  readonly labelled: boolean;
  /** Drawn dimmed: a minus end, an end pointing away from the viewer, or one whose letter a nearer end hides. */
  readonly dim: boolean;
}

/** The share of the smaller of two placed hit areas' boxes that they have in common. */
function pillOverlap(p: { x: number; y: number; r: number }, q: { x: number; y: number; r: number }): number {
  const [pw, ph] = [p.r, p.r];
  const [qw, qh] = [q.r, q.r];
  const w = Math.min(p.x + pw, q.x + qw) - Math.max(p.x - pw, q.x - qw);
  const h = Math.min(p.y + ph, q.y + qh) - Math.max(p.y - ph, q.y - qh);
  return w > 0 && h > 0 ? (w * h) / Math.min(4 * pw * ph, 4 * qw * qh) : 0;
}

const dot = (a: readonly number[], b: readonly number[]): number => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!;

/**
 * Where each end falls for a camera of basis `b` (cameraBasis: the view's own rotation), at gizmo size `px`, drawn far
 * to near so the nearest is on top. Each axis points the way the same world axis runs on screen at the view's centre.
 */
export function gizmoLayout(b: { right: api.Vec3; up: api.Vec3; toward: api.Vec3 }, px: GizmoSize = GIZMO_PX): PlacedEnd[] {
  const placed = GIZMO_ENDS.map((end) => ({ end, x: dot(end.dir, b.right) * px.reach, y: -dot(end.dir, b.up) * px.reach, depth: dot(end.dir, b.toward), r: px.cap }))
    .sort((p, q) => p.depth - q.depth);
  // Near to far: an end keeps its letter unless a nearer end's cap covers its own.
  const out: PlacedEnd[] = [];
  for (let i = placed.length - 1; i >= 0; i--) {
    const p = placed[i]!;
    const covered = out.some((q) => pillOverlap(p, q) > GIZMO_LABEL_OVERLAP);
    const labelled = p.end.label !== null && !covered;
    out.push({ ...p, labelled, dim: !p.end.positive || p.depth < -1e-9 || (p.end.label !== null && !labelled) });
  }
  return out.reverse();
}

/** One drawn piece of the gizmo, in screen pixels from its centre (see gizmoShapes). */
export type GizmoShape =
  | { kind: 'line'; end: GizmoEnd['id']; from: [number, number]; to: [number, number]; width: number; dash: readonly number[] | null; colour: number }
  | { kind: 'arrowhead'; end: GizmoEnd['id']; points: readonly [number, number][]; colour: number }
  | { kind: 'letter'; end: GizmoEnd['id']; text: 'X' | 'Y' | 'Z'; at: [number, number]; colour: number }
  | { kind: 'dot'; at: [number, number]; r: number; colour: number };

/** Where a plus end's arrowhead tip and a minus end's dashed line end, as shares of the gizmo's reach. */
const TIP_SHARE = 22 / 30;
const MINUS_SHARE = 24 / 30;
/** The letter's gap past the tip, and the shortest a foreshortened minus end's line is, at the smallest size. */
const LETTER_GAP = 9 / 30;
const MIN_STUB = 4;
/** The center dot's radius at the smallest size: a press inside it picks no end, it starts the orbit drag. */
const DOT_R = 2.5;
/** The arrowhead's length and half width, in pixels at the smallest size. */
const HEAD_LEN = 6;
const HEAD_HALF = 3;

const LIGHT: Record<'X' | 'Y' | 'Z', number> = { X: VIEW_COLOURS.axisXLight, Y: VIEW_COLOURS.axisYLight, Z: VIEW_COLOURS.axisZLight };

/**
 * The gizmo's drawing as shapes, in draw order: the center dot, then each end far to near (its line, arrowhead and
 * letter), so the nearer end is on top. A plus end is a 2 px line ending in a three-point arrowhead whose tip is at
 * TIP_SHARE of the reach, with its lightened letter just past the tip; the line and letter are shortened from the hit
 * position so the letter's box stays inside the gizmo's square. A minus end is a 1 px dashed line (2, 2), no letter.
 */
export function gizmoShapes(layout: readonly PlacedEnd[], px: GizmoSize = GIZMO_PX): GizmoShape[] {
  const k = px.size / GIZMO_PX.size;
  const out: GizmoShape[] = [{ kind: 'dot', at: [0, 0], r: DOT_R * k, colour: VIEW_COLOURS.gizmoDot }];
  const hl = HEAD_LEN * k;
  const hw = HEAD_HALF * k;
  for (const p of layout) {
    const len = Math.hypot(p.x, p.y);
    // The end's direction on screen; one pointing at (or away from) the viewer has none, and takes the diagonal.
    const u: [number, number] = len > 1e-6 ? [p.x / len, p.y / len] : [Math.SQRT1_2, -Math.SQRT1_2];
    const share = len / px.reach;
    const along = (d: number): [number, number] => [u[0] * d, u[1] * d];
    const id = p.end.id;
    if (!p.end.positive) {
      out.push({ kind: 'line', end: id, from: [0, 0], to: along(Math.max(MINUS_SHARE * px.reach * share, MIN_STUB * k)), width: 1, dash: [2, 2], colour: p.end.colour });
      continue;
    }
    // Foreshortened as the end is, but never shorter than room for the head.
    const t = Math.max(TIP_SHARE * px.reach * share, 1.6 * hl);
    const tip = along(t);
    const base = along(t - hl);
    const side: [number, number] = [-u[1] * hw, u[0] * hw];
    out.push({ kind: 'line', end: id, from: [0, 0], to: base, width: 2, dash: null, colour: p.end.colour });
    out.push({ kind: 'arrowhead', end: id, points: [tip, [base[0] + side[0], base[1] + side[1]], [base[0] - side[0], base[1] - side[1]]], colour: p.end.colour });
    const text = p.end.label as 'X' | 'Y' | 'Z' | null;
    if (text && p.labelled) out.push({ kind: 'letter', end: id, text, at: along(t + LETTER_GAP * px.reach), colour: LIGHT[text] });
  }
  return out;
}

/** One round hit area of an end: where its drawing is (the arrowhead, the letter, a minus end's line end). */
export interface HitSpot {
  readonly end: GizmoEnd;
  readonly depth: number;
  readonly x: number;
  readonly y: number;
  readonly r: number;
}

/**
 * The hit areas that follow the drawing (gizmoShapes): a plus end's arrowhead and its letter, a minus end's dashed
 * line end, each about a cap in radius. An end pointing at the viewer is drawn on a diagonal, and its areas follow.
 */
export function hitSpots(layout: readonly PlacedEnd[], px: GizmoSize = GIZMO_PX): HitSpot[] {
  const by = new Map(layout.map((p) => [p.end.id, p]));
  const out: HitSpot[] = [];
  const add = (id: GizmoEnd['id'], x: number, y: number): void => {
    const p = by.get(id)!;
    out.push({ end: p.end, depth: p.depth, x, y, r: p.r });
  };
  for (const s of gizmoShapes(layout, px)) {
    if (s.kind === 'arrowhead') add(s.end, (s.points[0]![0] + s.points[1]![0] + s.points[2]![0]) / 3, (s.points[0]![1] + s.points[1]![1] + s.points[2]![1]) / 3);
    else if (s.kind === 'letter') add(s.end, s.at[0], s.at[1]);
    else if (s.kind === 'line' && s.dash) add(s.end, s.to[0], s.to[1]);
  }
  return out;
}

/** The end under `px` (from the gizmo's centre), the nearest to the viewer when several are; null for none, and for the center dot. */
export function gizmoHit(layout: readonly PlacedEnd[], px: readonly [number, number], size: GizmoSize = GIZMO_PX): GizmoEnd | null {
  if (Math.hypot(px[0], px[1]) <= DOT_R * (size.size / GIZMO_PX.size)) return null;
  let hit: HitSpot | null = null;
  for (const h of hitSpots(layout, size)) {
    if (Math.hypot(h.x - px[0], h.y - px[1]) <= h.r && (!hit || h.depth > hit.depth)) hit = h;
  }
  return hit?.end ?? null;
}

/**
 * Whether a press at `px` (from the gizmo's centre) is the gizmo's own: on its middle (an invisible disc) or on an end.
 * Anywhere else in its square (the corners) belongs to the view under it.
 */
export function onGizmo(layout: readonly PlacedEnd[], px: readonly [number, number], size: GizmoSize = GIZMO_PX): boolean {
  if (Math.hypot(px[0], px[1]) <= discRadius(size)) return true;
  return hitSpots(layout, size).some((h) => Math.hypot(h.x - px[0], h.y - px[1]) <= h.r);
}

/** The gizmo's invisible middle, which takes the orbit drag: its square less a small margin. */
const discRadius = (px: GizmoSize): number => px.size / 2 - 4 * (px.size / GIZMO_PX.size);

/** How far ahead of the bow the marker sits: 2 m, in feet, at least; with nothing drawn it sits this far from the origin. */
const BOW_GAP_FT = 2 * FEET_PER_METER;

/** The bow marker's place: on the green line (x = 0, z = 0), just forward of the drawn ship's bow, never aft of the origin. */
export function bowMarkerAt(box: Box | null): api.Vec3 {
  if (!box) return [0, BOW_GAP_FT, 0];
  const length = box.max[1] - box.min[1];
  return [0, Math.max(box.max[1], 0) + Math.max(BOW_GAP_FT, length * 0.05), 0];
}

/**
 * The marker's arrow on screen from where the marker falls (`at`) and where a point a little forward of it falls
 * (`ahead`): its angle in degrees clockwise from pointing right, or null when the view looks along the ship's length
 * and the arrow would have no direction (then a dot is drawn).
 */
export function bowArrowAngle(at: readonly [number, number], ahead: readonly [number, number]): number | null {
  const dx = ahead[0] - at[0];
  const dy = ahead[1] - at[1];
  if (Math.hypot(dx, dy) < 2) return null;
  return (Math.atan2(dy, dx) * 180) / Math.PI;
}

/** The ship's four directions on the horizon, as the game's grid names them. */
const HORIZON: readonly { id: 'fore' | 'aft' | 'starboard' | 'port'; dir: api.Vec3; text: string }[] = [
  { id: 'fore', dir: [0, 1, 0], text: TEXT.ship.horizon.fore },
  { id: 'aft', dir: [0, -1, 0], text: TEXT.ship.horizon.aft },
  { id: 'starboard', dir: [1, 0, 0], text: TEXT.ship.horizon.starboard },
  { id: 'port', dir: [-1, 0, 0], text: TEXT.ship.horizon.port },
];
/** The view's half angle an orthographic camera's horizon is placed as if seen with: the perspective camera's 50°. */
const ORTHO_TAN_HALF = Math.tan((50 * Math.PI) / 360);
/** Past this share of looking straight down or up there is no horizon to speak of (the top and bottom views). */
const NO_HORIZON = 0.97;

/**
 * Where the ship's directions fall on the horizon, like compass points, for a camera of basis `b` over a view `w` by
 * `h` CSS pixels (`tanHalfFov`: the tangent of half the vertical field of view; null for an orthographic camera). Each
 * direction ahead of the camera sits at its vanishing point, the spot on the horizon that way. One whose spot falls
 * off screen is left out, never pulled in to the edge; so is one behind the camera, and all of them looking straight
 * down or up.
 */
export function horizonMarks(
  b: { right: api.Vec3; up: api.Vec3; toward: api.Vec3 },
  view: { w: number; h: number; tanHalfFov: number | null },
): { id: string; text: string; x: number; y: number }[] {
  if (Math.abs(b.toward[2]) > NO_HORIZON || view.w <= 0 || view.h <= 0) return [];
  const t = view.tanHalfFov ?? ORTHO_TAN_HALF;
  const aspect = view.w / view.h;
  const out: { id: string; text: string; x: number; y: number }[] = [];
  for (const m of HORIZON) {
    const ahead = -dot(m.dir, b.toward);
    if (ahead <= 1e-3) continue;
    const x = view.w / 2 + ((dot(m.dir, b.right) / ahead / (t * aspect)) * view.w) / 2;
    const y = view.h / 2 - ((dot(m.dir, b.up) / ahead / t) * view.h) / 2;
    if (x < 0 || x > view.w || y < 0 || y > view.h) continue;
    out.push({ id: m.id, text: m.text, x, y });
  }
  return out;
}

const SVG = 'http://www.w3.org/2000/svg';
const css = (n: number): string => `#${n.toString(16).padStart(6, '0')}`;

function svg<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number>, text?: string): SVGElementTagNameMap[K] {
  const el = document.createElementNS(SVG, tag);
  for (const [k, v] of Object.entries(attrs)) el.setAttribute(k, String(v));
  if (text !== undefined) el.textContent = text;
  return el;
}

/** A circle as path data, for the invisible hit areas (the gizmo draws no circle but its center dot). */
const circlePath = (cx: number, cy: number, r: number): string => `M${cx + r} ${cy}A${r} ${r} 0 1 0 ${cx - r} ${cy}A${r} ${r} 0 1 0 ${cx + r} ${cy}Z`;

/** The corner gizmo over the view, bottom right. `pick` is called with the view of the end clicked. */
export class AxisGizmo {
  readonly element: HTMLElement;
  private readonly svgEl: SVGSVGElement;
  private layout: PlacedEnd[] = [];
  private hover: GizmoEnd | null = null;
  private px: GizmoSize = GIZMO_PX;

  /**
   * `pick` is called with the view of the end clicked. A drag that starts on the gizmo turns the view through `orbit`
   * (the pixels moved since the last call), and the wheel over it zooms through `wheel`.
   */
  constructor(pick: (v: GizmoView) => void, nav: { orbit(dx: number, dy: number): void; orbitEnd(): void; wheel(e: WheelEvent): void }) {
    this.element = document.createElement('div');
    this.element.className = 'axis-gizmo';
    this.element.setAttribute('aria-label', TEXT.ship.gizmoLabel);
    this.svgEl = svg('svg', {});
    this.element.append(this.svgEl);
    this.sizeTo(GIZMO_PX);
    const local = (e: PointerEvent): [number, number] => {
      const r = this.element.getBoundingClientRect();
      return [e.clientX - r.left - this.px.size / 2, e.clientY - r.top - this.px.size / 2];
    };
    // Only the middle and the ends take the pointer (CSS); the square's corners pass it to the view. A press on the
    // gizmo is its own: a click picks an end, a drag past a few pixels turns the view.
    let press: { id: number; at: [number, number]; last: [number, number]; dragged: boolean } | null = null;
    this.element.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      e.preventDefault();
      if (e.button !== 0 || !onGizmo(this.layout, local(e), this.px)) return;
      press = { id: e.pointerId, at: [e.clientX, e.clientY], last: [e.clientX, e.clientY], dragged: false };
      this.element.setPointerCapture(e.pointerId);
    });
    const release = (e: PointerEvent): void => {
      if (!press || e.pointerId !== press.id) return;
      if (this.element.hasPointerCapture(e.pointerId)) this.element.releasePointerCapture(e.pointerId);
      if (press.dragged) nav.orbitEnd();
    };
    this.element.addEventListener('pointerup', release);
    this.element.addEventListener('pointercancel', (e) => {
      release(e);
      press = null;
    });
    this.element.addEventListener('click', (e) => {
      e.stopPropagation();
      const dragged = press?.dragged ?? false;
      press = null;
      if (dragged) return;
      const end = gizmoHit(this.layout, local(e), this.px);
      if (end) pick(end.view);
    });
    this.element.addEventListener('wheel', (e) => nav.wheel(e), { passive: false });
    this.element.addEventListener('pointermove', (e) => {
      if (press && e.pointerId === press.id && e.buttons & 1) {
        if (!press.dragged && Math.hypot(e.clientX - press.at[0], e.clientY - press.at[1]) > 3) press.dragged = true;
        if (press.dragged) {
          nav.orbit(e.clientX - press.last[0], e.clientY - press.last[1]);
          press.last = [e.clientX, e.clientY];
          return;
        }
      }
      const end = gizmoHit(this.layout, local(e), this.px);
      if (end === this.hover) return;
      this.hover = end;
      this.element.title = end ? end.tip : TEXT.ship.gizmoLabel;
      this.element.classList.toggle('over', end !== null);
      this.draw();
    });
    this.element.addEventListener('pointerleave', () => {
      this.hover = null;
      this.element.classList.remove('over');
      this.draw();
    });
    this.element.title = TEXT.ship.gizmoLabel;
  }

  /** Lays the ends out for the camera's basis, at the size for a view `viewH` CSS pixels high (gizmoSize), and draws them. */
  update(b: { right: api.Vec3; up: api.Vec3; toward: api.Vec3 }, viewH: number): void {
    const px = gizmoSize(viewH);
    if (px.size !== this.px.size || px.letter !== this.px.letter) this.sizeTo(px);
    this.layout = gizmoLayout(b, this.px);
    // Read by the smoke test: where each end falls, from the gizmo's centre.
    this.element.dataset.ends = JSON.stringify(Object.fromEntries(this.layout.map((p) => [p.end.id, [Math.round(p.x), Math.round(p.y)]])));
    // Read by the smoke test: the middle of each plus end's arrowhead.
    const heads = gizmoShapes(this.layout, this.px).flatMap((s) => (s.kind === 'arrowhead' ? [[s.end, [Math.round((s.points[0]![0] + s.points[1]![0] + s.points[2]![0]) / 3), Math.round((s.points[0]![1] + s.points[1]![1] + s.points[2]![1]) / 3)]] as const] : []));
    this.element.dataset.heads = JSON.stringify(Object.fromEntries(heads));
    this.draw();
  }

  private sizeTo(px: GizmoSize): void {
    this.px = px;
    const s = px.size;
    for (const [k, v] of Object.entries({ width: s, height: s, viewBox: `${-s / 2} ${-s / 2} ${s} ${s}` })) this.svgEl.setAttribute(k, String(v));
    this.element.style.width = `${s}px`;
    this.element.style.height = `${s}px`;
    this.element.style.fontSize = `${px.letter}px`;
    // Read by the smoke test.
    this.element.dataset.size = String(s);
  }

  private draw(): void {
    const k = this.px.size / GIZMO_PX.size;
    // Invisible hit areas: the middle, which takes the orbit drag, and one per end for the pointer's hover and click.
    const g: SVGElement[] = [svg('path', { d: circlePath(0, 0, discRadius(this.px)), class: 'hit' })];
    for (const h of hitSpots(this.layout, this.px)) g.push(svg('path', { d: circlePath(h.x, h.y, h.r), class: 'hit', 'data-end': h.end.id }));
    const dimmed = new Set(this.layout.filter((p) => p.dim && p.end !== this.hover).map((p) => p.end.id));
    for (const s of gizmoShapes(this.layout, this.px)) {
      const dim = 'end' in s && dimmed.has(s.end);
      const hot = 'end' in s && GIZMO_ENDS.find((e) => e.id === s.end) === this.hover;
      // Minus ends and ends pointing away are dimmed; a hovered end shows in full.
      const fade: Record<string, number> = dim ? { opacity: 0.55 } : {};
      if (s.kind === 'dot') g.push(svg('circle', { cx: s.at[0], cy: s.at[1], r: s.r, fill: css(s.colour), class: 'mid' }));
      else if (s.kind === 'line') {
        g.push(svg('line', {
          x1: s.from[0], y1: s.from[1], x2: s.to[0], y2: s.to[1], stroke: css(s.colour), 'stroke-width': (hot ? s.width + 1 : s.width) * k,
          ...(s.dash ? { 'stroke-dasharray': s.dash.map((d) => d * k).join(' ') } : {}), ...fade,
        }));
      } else if (s.kind === 'arrowhead') g.push(svg('polygon', { points: s.points.map((q) => `${q[0]},${q[1]}`).join(' '), fill: css(s.colour), ...fade }));
      else g.push(svg('text', { x: s.at[0], y: s.at[1], 'text-anchor': 'middle', 'dominant-baseline': 'central', class: 'lbl', fill: css(s.colour), ...fade }, s.text));
    }
    this.svgEl.replaceChildren(...g);
  }
}

/** The bow marker over the view: a small arrow in the Y colour pointing fore, with its word, where bowMarkerAt falls. */
export class BowMarker {
  readonly element: HTMLElement;
  private readonly arrow: SVGElement;

  constructor() {
    this.element = document.createElement('div');
    this.element.className = 'bow-marker';
    this.element.title = TEXT.ship.bowTip;
    const s = svg('svg', { width: 16, height: 16, viewBox: '-8 -8 16 16' });
    this.arrow = svg('path', { d: 'M7 0 L-5 -5 L-2 0 L-5 5 Z', fill: css(VIEW_COLOURS.axisY) });
    s.append(this.arrow);
    const word = document.createElement('span');
    word.textContent = TEXT.ship.bow;
    this.element.append(s, word);
  }

  /** Places the marker at `at` (CSS pixels in the view) pointing `angle` degrees (bowArrowAngle), or hides it. */
  place(at: readonly [number, number] | null, angle: number | null): void {
    this.element.hidden = at === null;
    if (!at) return;
    this.element.style.transform = `translate(${Math.round(at[0])}px, ${Math.round(at[1])}px)`;
    this.arrow.setAttribute('d', angle === null ? 'M3 0 A3 3 0 1 1 -3 0 A3 3 0 1 1 3 0 Z' : 'M7 0 L-5 -5 L-2 0 L-5 5 Z');
    this.arrow.setAttribute('transform', angle === null ? '' : `rotate(${angle.toFixed(1)})`);
    // Read by the smoke test.
    this.element.dataset.at = JSON.stringify([Math.round(at[0]), Math.round(at[1])]);
  }
}

/** The ship's directions on the horizon over the view: quiet words where horizonMarks puts them. */
export class HorizonMarks {
  readonly element: HTMLElement;

  constructor() {
    this.element = document.createElement('div');
    this.element.className = 'horizon-marks';
  }

  /** Shows `marks` (horizonMarks), each word centred on its spot, in `textPx` CSS pixel type (horizonTextPx). */
  place(marks: readonly { id: string; text: string; x: number; y: number }[], textPx: number): void {
    this.element.style.fontSize = `${textPx}px`;
    this.element.replaceChildren(...marks.map((m) => {
      const el = document.createElement('span');
      el.dataset.dir = m.id;
      el.textContent = m.text;
      el.style.transform = `translate(${Math.round(m.x)}px, ${Math.round(m.y)}px) translate(-50%, -50%)`;
      return el;
    }));
    // Read by the smoke test.
    this.element.dataset.shown = marks.map((m) => m.id).join(',');
  }
}
