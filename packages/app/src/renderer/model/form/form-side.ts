// SPDX-License-Identifier: MIT
// The upper half of the form pane: the ship from the side, the picked form with its sections as lines and the others faintly behind it. With no form
// picked it has the whole pane, and a click picks one. Canvas only: it draws what it is given and asks nobody.
//
// The bow is at the right. A form whose sections run across the ship's width or lie flat is seen along its own direction, and so is one that is turned
// out of the ship's: then it stands alone.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { Box2 } from '../../drawing/draw-sheet';
import { C, drawWords, ink, placeAt, pxAt, trace, type Px, type Sight } from '../../drawing/sheet';
import { drawWordsInside, holds } from './form-section';
import { ALONG, inShip, ringOf, sectionBetween, shipLine } from './form-shape';
import type { FormHot, FormRow } from './form-state';

/** How near a section's line takes the pointer. */
const LINE_PX = 7;
/** The handles on the upper and the lower line take it from here, and a dot stands between two sections only with this much room. */
const HANDLE_PX = 9;
const DOT_ROOM_PX = 44;
/** From this width on there is room for the longer words. */
const WIDE_PX = 560;

export interface FormSideLook extends Sight {
  /** The words at its two ends, in place of Stern and Bow. */
  readonly ends?: readonly [string, string] | null;
  readonly units: 'm' | 'ft';
  readonly forms: readonly FormRow[];
  /** The picked one, as it is drawn now; null: none. */
  readonly form: { readonly part: number; readonly shape: api.FormShape; readonly section: number } | null;
  readonly hot: FormHot | null;
  /** Nothing can be dragged: it was shaped by hand. */
  readonly locked: boolean;
  /** Where a double click would put another section, along the form; null: nowhere. */
  readonly between: number | null;
}
export type SideEdge = 'top' | 'bottom';
export type FormSideHit =
  | { readonly form: number }
  | { readonly section: number; readonly edge?: SideEdge }
  | { readonly after: number; readonly edge: SideEdge }
  | { readonly between: number };

// ------------------------------------------------------------------ how a form lies in the drawing

/** The drawing's two directions for a form: along it, and up, or across for one whose sections lie flat. */
interface Laid {
  at(p: api.Vec3): api.Vec2;
  /** Where along the drawing the form's own `at` is, and back. */
  along(at: number): number;
  back(x: number): number;
  /** It is drawn in the ship's own measure, along the ship. */
  readonly ship: boolean;
}
function laidOut(f: api.FormShape): Laid {
  const k = ALONG[f.axis], h = f.axis === 'z' ? 0 : 2;
  const line = shipLine(f, k);
  if (!line) return { at: (p) => [p[k], p[h]], along: (v) => v, back: (x) => x, ship: false };
  return {
    at: (p) => {
      const q = inShip(f, p);
      return [q[k], q[h]];
    },
    along: (v) => line.from + line.way * v, back: (x) => (x - line.from) * line.way, ship: f.axis === 'y',
  };
}

/** A form from the side: each section with its lowest and highest point, those of a curve between them too, and the line round all. */
interface Side {
  readonly laid: Laid;
  readonly sections: readonly { readonly x: number; readonly lo: number; readonly hi: number }[];
  readonly line: readonly api.Vec2[];
}
const sides = new WeakMap<api.FormShape, Side>();
function sideOf(f: api.FormShape): Side {
  const had = sides.get(f);
  if (had) return had;
  const laid = laidOut(f);
  const seen = (s: api.FormSection): Side['sections'][number] => {
    const up = ringOf(f, s).map((p) => laid.at(p)[1]);
    return { x: laid.along(s.at), lo: Math.min(...up), hi: Math.max(...up) };
  };
  const sections = f.sections.map(seen);
  const all = f.smooth ? f.sections.flatMap((s, i) => [seen(s), ...(i + 1 < f.sections.length ? [0.25, 0.5, 0.75].map((t) => seen(sectionBetween(f, i, t))) : [])]) : sections;
  const side = { laid, sections, line: [...all.map((s): api.Vec2 => [s.x, s.hi]), ...[...all].reverse().map((s): api.Vec2 => [s.x, s.lo])] };
  sides.set(f, side);
  return side;
}

/** Whether the form's upper and lower line can be pulled: seen from the side, with its up along the ship's or drawn by itself. */
const pulls = (f: api.FormShape): boolean => f.axis !== 'z' && (shipLine(f, ALONG[f.axis]) === null || shipLine(f, 2) !== null);
/** Which way the drawing's up goes in the form's own frame. */
export const upWay = (f: api.FormShape): 1 | -1 => (shipLine(f, ALONG[f.axis]) ? (shipLine(f, 2)?.way ?? 1) : 1);
/** The height of a section's upper or lower line in the drawing. */
export const edgeAt = (f: api.FormShape, i: number, edge: SideEdge): number => sideOf(f).sections[i]![edge === 'top' ? 'hi' : 'lo'];

interface SideHandle {
  readonly hit: { readonly section: number; readonly edge: SideEdge } | { readonly after: number; readonly edge: SideEdge };
  readonly px: Px;
}
/** What can be taken hold of on the picked form's lines: each section's ends, and a dot halfway to the next one that makes another. */
function handlesOf(p: FormSideLook): readonly SideHandle[] {
  if (!p.form || p.locked || !pulls(p.form.shape)) return [];
  const { shape: f } = p.form;
  const { sections, laid } = sideOf(f);
  const edges = (s: { readonly x: number; readonly lo: number; readonly hi: number }, make: (edge: SideEdge) => SideHandle['hit']): SideHandle[] =>
    (['top', 'bottom'] as const).map((edge) => ({ hit: make(edge), px: pxAt(p, [s.x, edge === 'top' ? s.hi : s.lo]) }));
  const own = sections.flatMap((s, section) => edges(s, (edge) => ({ section, edge })));
  const dots = sections.slice(0, -1).flatMap((s, after) => {
    if (Math.abs(pxAt(p, [sections[after + 1]!.x, 0])[0] - pxAt(p, [s.x, 0])[0]) < DOT_ROOM_PX) return [];
    const half = sectionBetween(f, after, 0.5);
    const up = ringOf(f, half).map((q) => laid.at(q)[1]);
    return edges({ x: laid.along(half.at), lo: Math.min(...up), hi: Math.max(...up) }, (edge) => ({ after, edge }));
  });
  return [...dots, ...own];
}

/** The line round every form in the ship's own measure: along the ship, and up. */
const hulls = new WeakMap<api.FormShape, readonly api.Vec2[]>();
function inTheShip(f: api.FormShape): readonly api.Vec2[] {
  const side = f.axis === 'y' ? sideOf(f) : null;
  if (side?.laid.ship) return side.line;
  let line = hulls.get(f);
  if (!line) hulls.set(f, (line = roundAll(f.sections.flatMap((s) => ringOf(f, s).map((p) => inShip(f, p))).map((p): api.Vec2 => [p[1], p[2]]))));
  return line;
}
/** The tightest line round some places. */
function roundAll(places: readonly api.Vec2[]): readonly api.Vec2[] {
  const all = [...places].sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const half = (l: readonly api.Vec2[]): readonly api.Vec2[] => {
    const out: api.Vec2[] = [];
    for (const p of l) {
      for (;;) {
        const [o, a] = [out.at(-2), out.at(-1)];
        if (!o || !a || (a[0] - o[0]) * (p[1] - o[1]) - (a[1] - o[1]) * (p[0] - o[0]) > 0) break;
        out.pop();
      }
      out.push(p);
    }
    return out.slice(0, -1);
  };
  return [...half(all), ...half([...all].reverse())];
}

/** Whether the other forms stand behind the picked one: it is drawn along the ship as they are. */
const withOthers = (p: Pick<FormSideLook, 'form'>): boolean => p.form !== null && sideOf(p.form.shape).laid.ship;

/** What has to be in sight; null for a ship without forms. */
export function sideBounds(p: Pick<FormSideLook, 'forms' | 'form'>): Box2 | null {
  const lines = [...(p.form ? [sideOf(p.form.shape).line] : []), ...(p.form === null || withOthers(p) ? p.forms.filter((f) => f.part !== p.form?.part).map((f) => inTheShip(f.shape)) : [])].flat();
  if (!lines.length) return null;
  const of = (i: 0 | 1): readonly [number, number] => lines.reduce(([a, b], q) => [Math.min(a, q[i]), Math.max(b, q[i])], [Infinity, -Infinity] as readonly [number, number]);
  const [[x0, x1], [y0, y1]] = [of(0), of(1)];
  return { x0, x1, y0, y1 };
}
/** Along the picked form, the place under the pointer. */
export const alongAt = (f: api.FormShape, x: number): number => sideOf(f).laid.back(x);

// ------------------------------------------------------------------ the drawing

export function drawFormSide(c: CanvasRenderingContext2D, p: FormSideLook): void {
  if (!p.form) return drawShip(c, p);
  const { shape, part, section } = p.form;
  const { sections, line, laid } = sideOf(shape);
  const [w, h] = p.size;
  const t = TEXT.model.form.pane;
  if (laid.ship) {
    for (const f of p.forms) {
      if (f.part === part) continue;
      c.beginPath();
      trace(c, p, inTheShip(f.shape));
      c.fillStyle = ink(C.hull, 0.07);
      c.fill();
      c.strokeStyle = ink(C.hull, 0.3);
      c.lineWidth = 1;
      c.stroke();
    }
  }
  c.beginPath();
  trace(c, p, line);
  c.fillStyle = ink(C.room, 0.16);
  c.fill();
  c.strokeStyle = ink(C.wall);
  c.lineWidth = 1.4;
  c.stroke();

  const hot = p.hot && 'section' in p.hot && !p.hot.edge ? p.hot.section : null;
  // The one in hand last, over its neighbors.
  for (const i of [...sections.keys()].sort((a, b) => Number(a === section) - Number(b === section))) {
    const s = sections[i]!;
    const [on, white] = [i === section, i === hot];
    const [x, top] = pxAt(p, [s.x, s.hi]), foot = pxAt(p, [s.x, s.lo])[1];
    const past = on || white ? 10 : 4;
    c.strokeStyle = on ? ink(C.picked) : white ? ink(C.light) : ink(C.text, 0.5);
    c.lineWidth = on ? 2.5 : white ? 2 : 1;
    c.beginPath();
    c.moveTo(x, top - past);
    c.lineTo(x, foot + past);
    c.stroke();
    if (!on) continue;
    c.beginPath();
    c.moveTo(x - 5, top - 17);
    c.lineTo(x + 5, top - 17);
    c.lineTo(x, top - 9);
    c.closePath();
    c.fillStyle = ink(C.picked);
    c.fill();
  }
  for (const { hit, px: [x, y] } of handlesOf(p)) {
    const white = p.hot !== null && 'edge' in p.hot && p.hot.edge === hit.edge && ('after' in hit ? 'after' in p.hot && p.hot.after === hit.after : 'section' in p.hot && p.hot.section === hit.section);
    c.beginPath();
    if ('after' in hit) c.arc(x, y, white ? 4.5 : 3, 0, 2 * Math.PI);
    else {
      const r = white ? 5 : 3.5;
      c.rect(Math.round(x - r), Math.round(y - r), 2 * r, 2 * r);
    }
    c.fillStyle = 'after' in hit && !white ? ink(C.gap) : ink('section' in hit && hit.section === section ? C.picked : C.light);
    c.fill();
    c.strokeStyle = 'after' in hit ? ink(C.light) : ink(C.plate, 0.9);
    c.lineWidth = 1;
    c.stroke();
  }
  if (p.between !== null) {
    const x = pxAt(p, [laid.along(p.between), 0])[0];
    c.setLineDash([4, 3]);
    c.strokeStyle = ink(C.light);
    c.lineWidth = 1;
    c.beginPath();
    c.moveTo(x, 26);
    c.lineTo(x, h - 8);
    c.stroke();
    c.setLineDash([]);
  }
  if (laid.ship || p.ends) drawEnds(c, p, p.ends ?? null);
  drawWords(c, w > WIDE_PX ? t.side(sections.length) : t.sideShort, [12, 13], { align: 'left', color: ink(C.dim), size: 11 });
}

function drawEnds(c: CanvasRenderingContext2D, { size: [w, h] }: Sight, ends: readonly [string, string] | null = null): void {
  const t = TEXT.model.form.pane;
  drawWords(c, ends?.[1] ?? t.bow, [w - 12, h - 12], { align: 'right', color: ink(C.bow), size: 11 });
  drawWords(c, ends?.[0] ?? t.stern, [12, h - 12], { align: 'left', color: ink(C.dim), size: 11 });
}

/** The whole ship, to pick a form from. The nearest to starboard lies on top. */
function drawShip(c: CanvasRenderingContext2D, p: FormSideLook): void {
  const hot = p.hot && 'form' in p.hot ? p.hot.form : null;
  for (const f of p.forms) {
    const on = f.part === hot;
    c.beginPath();
    trace(c, p, inTheShip(f.shape));
    // Solid first, so that it hides what lies behind it.
    c.fillStyle = ink(C.gap);
    c.fill();
    c.fillStyle = ink(C.light, on ? 0.24 : 0.07);
    c.fill();
    c.strokeStyle = ink(on ? C.light : C.dim);
    c.lineWidth = on ? 2 : 1;
    c.stroke();
  }
  const named = p.forms.find((f) => f.part === hot);
  if (named) {
    const line = inTheShip(named.shape);
    const middle = (i: 0 | 1): number => line.reduce((n, q) => n + q[i], 0) / line.length;
    drawWordsInside(c, p, named.name, pxAt(p, [middle(0), middle(1)]), { color: ink(C.light), plate: true });
  }
  if (p.forms.length) drawEnds(c, p);
}

export function hitFormSide(px: Px, p: FormSideLook): FormSideHit | null {
  const at = placeAt(p, px);
  if (!p.form) {
    const under = [...p.forms].reverse().find((f) => holds(inTheShip(f.shape), at));
    return under ? { form: under.part } : null;
  }
  const { sections, laid } = sideOf(p.form.shape);
  let near: { readonly hit: SideHandle['hit']; readonly far: number } | null = null;
  for (const { hit, px: q } of handlesOf(p)) {
    const far = Math.hypot(q[0] - px[0], q[1] - px[1]) - ('section' in hit && hit.section === p.form.section ? 0.5 : 0);
    if (far < HANDLE_PX && (near === null || far < near.far)) near = { hit, far };
  }
  if (near) return near.hit;
  let best: { readonly i: number; readonly far: number } | null = null;
  // Of two on the same spot the one in hand, so that it can be drawn away again.
  sections.forEach((s, i) => {
    const far = Math.abs(pxAt(p, [s.x, 0])[0] - px[0]) - (i === p.form!.section ? 0.5 : 0);
    if (far < LINE_PX && (best === null || far < best.far)) best = { i, far };
  });
  const hit = best as { readonly i: number } | null;
  return hit ? { section: hit.i } : { between: laid.back(at[0]) };
}
