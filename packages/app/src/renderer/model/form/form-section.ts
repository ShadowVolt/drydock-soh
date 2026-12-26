// SPDX-License-Identifier: MIT
// The lower half of the form pane: one cross-section at its true size, its two neighbors dashed, its corners, and the figures of
// the one in hand. Canvas only: it draws what it is given and asks nobody.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { FROM_MIDDLE, loopOf, pointsOf } from '../../drawing/outline-model';
import { C, drawGrid, drawWords, ink, placeAt, pxAt, trace, widthOf, type Px, type Sight, type Words } from '../../drawing/sheet';
import { formatLength } from '../../units';
import { ACROSS_UP, ALONG, cornerPlace, cornersOf, edgePointInSection, holeAsShape, holeLoopsOf, outlineOfSection, railCornersOf, shipLine, toShip } from './form-shape';

/** How near a corner and an edge take the pointer. */
const CORNER_PX = 11;
const EDGE_PX = 8;
/** An edge shorter than this on the screen has no room for another corner. */
const LEAST_EDGE_PX = 24;

export interface FormSectionLook extends Sight {
  /** What lies before and after the section, in words, for what doesn't run along the ship. */
  readonly ends?: readonly [string, string] | null;
  readonly units: 'm' | 'ft';
  readonly shape: api.FormShape;
  readonly section: number;
  readonly corner: string | null;
  readonly hot: string | null;
  /** The edge under the pointer, and how far along it. */
  readonly stretch?: { readonly stretch: string; readonly t: number; readonly image: boolean } | null;
  /** Shaped by hand since: without handles. */
  readonly locked: boolean;
  /** Its line crosses itself, so nothing can be made of it. */
  readonly wrong: boolean;
  /** Active focused loop: 'outer' or a hole id. Defaults to 'outer'. */
  readonly focus?: 'outer' | string;
}
/**
 * A corner by its id, a round corner's own line, or an edge: the stretch it is and where on its straight part the pointer lies, 0 to 1. `image`: on the mirrored
 * half. Or clicking an inactive hole/outer loop to focus it. Or the section itself, on none of them but inside it.
 */
export type FormSectionHit =
  | (({ readonly corner: string } | { readonly round: string } | { readonly stretch: string; readonly t: number }) & { readonly image: boolean })
  | { readonly hole: 'outer' | string }
  | { readonly inside: true };

/** Words kept on the canvas, whatever they stand beside. */
export function drawWordsInside(c: CanvasRenderingContext2D, s: Sight, text: string, [x, y]: Px, w: Words = {}): void {
  const wide = widthOf(c, text, w);
  const left = w.align === 'left' ? x : w.align === 'right' ? x - wide : x - wide / 2;
  drawWords(c, text, [Math.max(12, Math.min(s.size[0] - wide - 12, left)), Math.max(12, Math.min(s.size[1] - 12, y))], { ...w, align: 'left' });
}

/** Whether a place lies inside a closed line. */
export function holds(line: readonly api.Vec2[], [x, y]: api.Vec2): boolean {
  let inside = false;
  line.forEach((a, i) => {
    const b = line[(i + 1) % line.length]!;
    if (a[1] > y !== b[1] > y && x < a[0] + ((y - a[1]) / (b[1] - a[1])) * (b[0] - a[0])) inside = !inside;
  });
  return inside;
}

/** Where a corner is, in words: from the middle, and up, as the ship has it. Of a round one it is where its sides meet, which gives the width of a box. */
export function cornerWords(f: api.FormShape, [u, v]: api.Vec2, units: 'm' | 'ft'): string {
  const [a, up] = ACROSS_UP[f.axis];
  const t = TEXT.model.form.pane;
  const high = formatLength(toShip(f, up, v), units);
  // Across a wing whose halves differ is fore and aft, where nothing is the middle.
  if (f.axis === 'x' && !f.half) return t.atAlong(formatLength(toShip(f, a, u), units), high);
  const across = formatLength(Math.abs(f.half ? u : toShip(f, a, u)), units);
  return f.axis === 'z' ? t.atFlat(across, high) : t.at(across, high);
}

export function drawFormSection(c: CanvasRenderingContext2D, p: FormSectionLook): void {
  const { shape: f, section } = p;
  const h = p.size[1];
  drawGrid(c, p, p.units, true);

  // Which neighbor lies further forward, to starboard or up is told by its color, whichever way the sections run.
  const line = shipLine(f, ALONG[f.axis]);
  const [before, after] = line?.way === -1 ? [section + 1, section - 1] : [section - 1, section + 1];
  const [low, high] = [ink(C.wayIn, 0.55), ink(C.hull, 0.6)];
  c.lineWidth = 1;
  c.setLineDash([5, 4]);
  for (const [i, color] of [[before, low], [after, high]] as const) {
    if (!f.sections[i]) continue;
    c.strokeStyle = color;
    c.beginPath();
    trace(c, p, loopOf(outlineOfSection(f, i)).map((q) => q.at));
    c.stroke();
  }
  if (f.half) {
    const x = pxAt(p, [0, 0])[0];
    c.strokeStyle = ink(C.middle, 0.45);
    c.setLineDash([10, 4, 2, 4]);
    c.beginPath();
    c.moveTo(x, 0);
    c.lineTo(x, h);
    c.stroke();
  }
  c.setLineDash([]);

  const focus = p.focus ?? 'outer';
  const holes = f.holes ?? [];
  const allHoleLoops = holes.map((h) => ({ hole: h, loops: holeLoopsOf(f, h, section) }));
  const outerLoop = loopOf(outlineOfSection(f, section)).map((q) => q.at);

  // Fill solid wall between outer contour and all hole loops using evenodd rule.
  c.beginPath();
  trace(c, p, outerLoop);
  for (const { loops } of allHoleLoops) {
    for (const loop of loops) {
      if (loop.length >= 3) trace(c, p, loop);
    }
  }
  c.fillStyle = ink(C.room, 0.14);
  c.fill('evenodd');

  // Outer stroke: bright when focused, dimmed when editing a hole.
  c.beginPath();
  trace(c, p, outerLoop);
  const outerActive = focus === 'outer';
  c.strokeStyle = ink(outerActive && p.wrong ? C.middle : C.text, outerActive ? 1 : 0.4);
  c.lineWidth = outerActive ? 2 : 1.25;
  c.lineJoin = 'round';
  c.stroke();

  // Hole strokes: Follow dashed, Custom dimmed when inactive, bright when active; twin-bore mirror dashed.
  for (const { hole, loops } of allHoleLoops) {
    const active = focus === hole.id;
    loops.forEach((loop, copyIdx) => {
      if (loop.length < 3) return;
      c.beginPath();
      trace(c, p, loop);
      const isMirror = copyIdx > 0;
      if (hole.mode === 'follow') {
        c.setLineDash([5, 4]);
        c.strokeStyle = ink(active ? C.picked : C.hull, active ? 0.95 : 0.65);
        c.lineWidth = active ? 1.8 : 1.25;
      } else if (isMirror) {
        c.setLineDash([5, 3]);
        c.strokeStyle = ink(active ? C.picked : C.text, active ? 0.85 : 0.4);
        c.lineWidth = active ? 1.75 : 1.1;
      } else {
        c.setLineDash([]);
        c.strokeStyle = ink(active ? (p.wrong ? C.middle : C.picked) : C.text, active ? 1 : 0.45);
        c.lineWidth = active ? 2 : 1.25;
      }
      c.lineJoin = 'round';
      c.stroke();
      c.setLineDash([]);
    });
  }

  const activeHole = focus !== 'outer' ? holes.find((h) => h.id === focus) : null;
  const activeShape = activeHole ? (activeHole.mode === 'custom' ? holeAsShape(f, activeHole) : null) : f;
  if (!p.locked && activeShape) {
    const ap: FormSectionLook = { ...p, shape: activeShape };
    if (focus === 'outer') drawCorrespondence(c, ap, before, after);
    drawHandles(c, ap);
  }
  const words = p.ends ?? TEXT.model.form.pane.beside[f.axis];
  let x = 12;
  for (const [i, text, color] of [[before, words[0], low], [after, words[1], high]] as const) {
    if (!f.sections[i]) continue;
    drawWords(c, text, [x, h - 14], { align: 'left', color, size: 11 });
    x += widthOf(c, text, { size: 11 }) + 10;
  }
}

/** Tie lines and highlight dots on the neighboring section outline(s) showing which vertex/edge connects to the hovered or picked corner or edge. */
function drawCorrespondence(c: CanvasRenderingContext2D, p: FormSectionLook, before: number, after: number): void {
  const { shape: f, section } = p;
  const focus = p.hot ?? p.corner;
  const neighbors: readonly (readonly [number, number])[] = [[before, C.wayIn], [after, C.hull]];
  const sides: readonly (1 | -1)[] = f.half ? [1, -1] : [1];
  const drawLink = (here: api.Vec2, there: api.Vec2, color: number, side: 1 | -1, hollow: boolean): void => {
    const a = pxAt(p, [side * here[0], here[1]]);
    const b = pxAt(p, [side * there[0], there[1]]);
    c.save();
    c.setLineDash([3, 3]);
    c.strokeStyle = ink(color, side > 0 ? 0.85 : 0.4);
    c.lineWidth = side > 0 ? 1.5 : 1;
    c.beginPath();
    c.moveTo(a[0], a[1]);
    c.lineTo(b[0], b[1]);
    c.stroke();
    c.setLineDash([]);
    c.beginPath();
    c.arc(b[0], b[1], hollow ? 3.5 : side > 0 ? 4.5 : 3, 0, 2 * Math.PI);
    c.fillStyle = hollow ? ink(C.gap) : ink(color, side > 0 ? 0.95 : 0.55);
    c.fill();
    c.strokeStyle = hollow ? ink(color, side > 0 ? 0.9 : 0.45) : ink(C.plate, 0.9);
    c.lineWidth = 1;
    c.stroke();
    c.restore();
  };
  if (focus !== null) {
    const here = cornerPlace(f, section, focus);
    if (!here) return;
    for (const [ni, color] of neighbors) {
      const there = cornerPlace(f, ni, focus);
      if (!there) continue;
      for (const side of sides) {
        if (side < 0 && here[0] <= 1e-6 && there[0] <= 1e-6) continue;
        drawLink(here, there, color, side, false);
      }
    }
    return;
  }
  if (p.stretch) {
    const here = edgePointInSection(f, section, p.stretch.stretch, p.stretch.t);
    if (!here) return;
    const side: 1 | -1 = p.stretch.image ? -1 : 1;
    for (const [ni, color] of neighbors) {
      const there = edgePointInSection(f, ni, p.stretch.stretch, p.stretch.t);
      if (!there) continue;
      drawLink(here, there, color, side, true);
    }
  }
}

function drawHandles(c: CanvasRenderingContext2D, p: FormSectionLook): void {
  const { shape: f } = p;
  const corners = cornersOf(f, p.section, p.corner);
  const rails = railCornersOf(f, p.section, p.corner);
  const square = (at: api.Vec2, r: number, fill: string, line: string): void => {
    const [x, y] = pxAt(p, at);
    c.beginPath();
    c.rect(Math.round(x - r), Math.round(y - r), 2 * r, 2 * r);
    c.fillStyle = fill;
    c.fill();
    c.strokeStyle = line;
    c.lineWidth = 1;
    c.stroke();
  };
  const diamond = (at: api.Vec2, r: number, fill: string, line: string): void => {
    const [x, y] = pxAt(p, at);
    c.beginPath();
    c.moveTo(x, y - r);
    c.lineTo(x + r, y);
    c.lineTo(x, y + r);
    c.lineTo(x - r, y);
    c.closePath();
    c.fillStyle = fill;
    c.fill();
    c.strokeStyle = line;
    c.lineWidth = 1;
    c.stroke();
  };
  const [dark, plate] = [ink(C.gap), ink(C.plate, 0.9)];
  // Existing collinear rail corners from other sections, shown as hollow diamonds so users can drag them directly.
  if (f.half) for (const k of rails) if (k.at[0] > 1e-6) diamond([0 - k.handle[0], k.handle[1]], 3.5, dark, ink(C.dim));
  for (const k of rails) {
    const hot = k.id === p.hot;
    diamond(k.handle, hot ? 5.5 : 4, hot ? ink(C.light) : dark, hot ? plate : ink(C.light, 0.75));
  }
  // The other half's first: a corner on the middle is this half's.
  if (f.half) for (const k of corners) if (k.at[0] > 1e-6) square([0 - k.handle[0], k.handle[1]], 3, dark, ink(C.dim));
  for (const k of corners) {
    const [on, hot] = [k.id === p.corner, k.id === p.hot];
    square(k.handle, on || hot ? 5.5 : 4, ink(on ? C.picked : C.light), plate);
  }
  // A dot halfway along each edge makes another corner as it is pulled; the edge itself does, too, where it is taken.
  const allHandles = [...corners, ...rails];
  for (const e of edgesOf(p)) {
    const on = p.stretch && p.stretch.stretch === e.id && p.stretch.image === e.side < 0 ? p.stretch : null;
    if (!on && (e.side < 0 || e.long < 2 * LEAST_EDGE_PX)) continue;
    const t = on ? on.t : 0.5;
    const mx = e.a[0] + (e.b[0] - e.a[0]) * t, my = e.a[1] + (e.b[1] - e.a[1]) * t;
    if (!on && allHandles.some((k) => {
      const [hx, hy] = pxAt(p, [e.side * k.handle[0], k.handle[1]]);
      return Math.hypot(hx - mx, hy - my) < CORNER_PX;
    })) continue;
    c.beginPath();
    c.arc(mx, my, on ? 4.5 : 3, 0, 2 * Math.PI);
    c.fillStyle = on ? ink(C.light) : dark;
    c.fill();
    c.strokeStyle = ink(C.light);
    c.lineWidth = 1;
    c.stroke();
  }
  const shown = allHandles.find((k) => k.id === (p.hot ?? p.corner));
  if (!shown) return;
  const [x, y] = pxAt(p, shown.handle);
  drawWordsInside(c, p, cornerWords(f, shown.at, p.units), [x + 14, y - 20], { align: 'left', color: ink(C.pickedText), plate: true });
}

/** The straight edges of a section on the canvas, each by the corner it begins at; those of a half's image too. */
function edgesOf(p: FormSectionLook): readonly { readonly id: string; readonly side: 1 | -1; readonly a: Px; readonly b: Px; readonly long: number }[] {
  const { shape: f } = p;
  const drawn = pointsOf(outlineOfSection(f, p.section));
  const first = drawn[0]!, last = drawn.at(-1)!;
  const closing = f.half ? [{ at: [0, first.at[1]] as api.Vec2, corner: FROM_MIDDLE }, ...drawn, { at: [0, last.at[1]] as api.Vec2, corner: '' }] : [...drawn, first];
  return (f.half ? [1, -1] as const : [1] as const).flatMap((side) => closing.slice(0, -1).flatMap((from, i) => {
    const to = closing[i + 1]!;
    const [a, b] = [from, to].map((q) => pxAt(p, [side * q.at[0], q.at[1]])) as [Px, Px];
    const long = Math.hypot(b[0] - a[0], b[1] - a[1]);
    return from.corner === to.corner || long < LEAST_EDGE_PX ? [] : [{ id: from.corner, side, a, b, long }];
  }));
}

export function hitFormSection(px: Px, p: FormSectionLook): FormSectionHit | null {
  if (p.locked) return null;
  const { shape: outer } = p;
  const focus = p.focus ?? 'outer';
  const holes = outer.holes ?? [];
  const activeHole = focus !== 'outer' ? holes.find((h) => h.id === focus) : null;
  const f = activeHole ? (activeHole.mode === 'custom' ? holeAsShape(outer, activeHole) : null) : outer;

  /** How far from a line of the drawing the pointer is, and how far along it. */
  const beside = (a: Px, b: Px): { readonly far: number; readonly t: number; readonly long: number } => {
    const [dx, dy] = [b[0] - a[0], b[1] - a[1]], l2 = dx * dx + dy * dy;
    const t = l2 === 0 ? 0 : Math.max(0, Math.min(1, ((px[0] - a[0]) * dx + (px[1] - a[1]) * dy) / l2));
    return { far: Math.hypot(a[0] + dx * t - px[0], a[1] + dy * t - px[1]), t, long: Math.sqrt(l2) };
  };

  if (f) {
    const o = outlineOfSection(f, p.section);
    let best: { readonly far: number; readonly hit: FormSectionHit } | null = null;
    const take = (far: number, reach: number, hit: () => FormSectionHit): void => void (far < reach && (best === null || far < best.far) && (best = { far, hit: hit() }));
    const sides: readonly (1 | -1)[] = f.half ? [1, -1] : [1];
    const on = (side: 1 | -1, [u, v]: api.Vec2): Px => pxAt(p, [side * u, v]);

    for (const k of [...cornersOf(f, p.section, p.corner), ...railCornersOf(f, p.section, p.corner)]) {
      for (const side of sides) {
        if (side < 0 && k.at[0] <= 1e-6) continue;
        const [x, y] = on(side, k.handle);
        take(Math.hypot(x - px[0], y - px[1]), CORNER_PX, () => ({ corner: k.id, image: side < 0 }));
      }
    }
    if (best) return (best as { readonly hit: FormSectionHit }).hit;

    const drawn = pointsOf(o);
    const first = drawn[0]!, last = drawn.at(-1)!;
    const closing = f.half ? [{ at: [0, first.at[1]] as api.Vec2, corner: FROM_MIDDLE }, ...drawn, { at: [0, last.at[1]] as api.Vec2, corner: '' }] : [...drawn, first];
    for (const side of sides) {
      for (let i = 0; i + 1 < closing.length; i++) {
        const [a, b] = [closing[i]!, closing[i + 1]!];
        const at = beside(on(side, a.at), on(side, b.at));
        // Two points of one corner are a piece of its rounding.
        if (a.corner === b.corner) take(at.far, EDGE_PX, () => ({ round: a.corner, image: side < 0 }));
        else if (at.long >= LEAST_EDGE_PX) take(at.far, EDGE_PX, () => ({ stretch: a.corner, t: at.t, image: side < 0 }));
      }
    }
    if (best) return (best as { readonly hit: FormSectionHit }).hit;
  }

  // Click on an inactive Custom hole loop to focus it.
  for (const h of holes) {
    if (h.id === focus || h.mode !== 'custom') continue;
    for (const loop of holeLoopsOf(outer, h, p.section)) {
      for (let i = 0; i < loop.length; i++) {
        const a = pxAt(p, loop[i]!);
        const b = pxAt(p, loop[(i + 1) % loop.length]!);
        if (beside(a, b).far < EDGE_PX) return { hole: h.id };
      }
    }
  }
  // When a hole is focused, clicking the outer contour focuses 'outer'.
  if (focus !== 'outer') {
    const oLoop = loopOf(outlineOfSection(outer, p.section)).map((q) => q.at);
    for (let i = 0; i < oLoop.length; i++) {
      const a = pxAt(p, oLoop[i]!);
      const b = pxAt(p, oLoop[(i + 1) % oLoop.length]!);
      if (beside(a, b).far < EDGE_PX) return { hole: 'outer' };
    }
  }

  if (f && holds(loopOf(outlineOfSection(f, p.section)).map((q) => q.at), placeAt(p, px))) return { inside: true };
  return null;
}
