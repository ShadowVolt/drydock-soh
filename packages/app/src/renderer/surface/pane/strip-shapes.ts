// SPDX-License-Identifier: MIT
// The canvas over the pane's picture and under its rows: the shape that opens out from each strip to its row, the dimming of
// what isn't lit, the hatching of rows no face shows, and the white outlines of what is lit. It draws only when told to, and
// is in the page only while it has something to draw.
import { TEXT } from '../../../shared/text';
import { VIEW_COLOURS } from '../../theme';
import { PAD_PX, PIECES, TOP_PX, type PaneRow, type StripLayout } from './strip-layout';

type Rect = readonly [number, number, number, number];
type Px = readonly [number, number];

/** What there is to draw. */
export interface ShapesShown {
  /** The pane's size, in CSS px. */
  readonly pane: Px;
  /** Left, top, width and height of the picture as it stands now, zoomed and moved. */
  readonly picture: Rect;
  /** The picture's size, in its own px. */
  readonly size: Px;
  /** Null where the picture has the pane to itself: then only `lines` are drawn. */
  readonly layout: StripLayout | null;
  readonly rows: readonly PaneRow[];
  /** Faces are laid: the picture repeats up to the shapes, and the rows are small. */
  readonly editing: boolean;
  /** What isn't on a strip, isn't lit or is used by no face falls back. Off while the strips are edited. */
  readonly dim: boolean;
  /** The shapes run to the rows; off while the grid of pieces is in their place. */
  readonly fans: boolean;
  /** Rows of the picture no face shows: the first and how many. */
  readonly unused: readonly (readonly [number, number])[];
  /** How far the rows are scrolled, in CSS px. */
  readonly scroll: number;
  /** The strips and pieces that are lit, by id. */
  readonly lit: ReadonlySet<string>;
  /** The strips and pieces that hold picked faces, in amber. */
  readonly used: ReadonlySet<string>;
  /** The outlines of lit faces on the picture: UV ends, 4 numbers a line; null for none. */
  readonly lines: Float32Array | null;
}

/** A strip's shape between the picture and its row: from `a` to `b` at the picture's side `x0`, from `c` to `d` at the row's side `x1`. */
export interface Shape {
  readonly id: string;
  readonly x0: number;
  readonly x1: number;
  readonly a: number;
  readonly b: number;
  readonly c: number;
  readonly d: number;
}

/** The shapes of `s`, one a row, in the rows' order. */
export function shapesOf(s: Pick<ShapesShown, 'picture' | 'size' | 'layout' | 'rows' | 'editing' | 'fans' | 'scroll'>): Shape[] {
  const l = s.layout;
  if (!l || !s.fans) return [];
  const k = s.picture[3] / s.size[1];
  // The shape ends at the row's own picture, which is lower than the row.
  const pad = s.editing ? (l.rowH - 20) / 2 : Math.max(5, (l.rowH - 34) / 2);
  return s.rows.map((r, i) => {
    const top = l.tops[i]! - s.scroll;
    return { id: r.id, x0: l.right, x1: l.listX, a: s.picture[1] + r.span[0] * k, b: s.picture[1] + r.span[1] * k, c: top + pad, d: top + l.rowH - pad };
  });
}

/** The row whose shape holds a px of the pane, by its id. The edges run toward the row as they are drawn, so the pointer never falls between the two. */
export function shapeAt(shapes: readonly Shape[], [x, y]: Px): string | null {
  for (const s of shapes) {
    if (y < TOP_PX || x < s.x0 || x > s.x1 || s.x1 <= s.x0) continue;
    const k = (x - s.x0) / (s.x1 - s.x0);
    const e = k * k * (3 - 2 * k);
    if (y >= s.a + (s.c - s.a) * e && y < s.b + (s.d - s.b) * e) return s.id;
  }
  return null;
}

/**
 * What falls back while something is lit, or while faces are laid: the rows that strips and pieces take, those that touch or lie over
 * one another as one, less the places that stay as they are. So what lies beside a lit piece falls back whether a face shows it or not.
 */
export function dimmed(s: Pick<ShapesShown, 'rows' | 'lit' | 'used'>): { readonly rows: readonly (readonly [number, number])[]; readonly kept: readonly { readonly strip: boolean; readonly rect: Rect }[] } {
  if (!s.lit.size && !s.used.size) return { rows: [], kept: [] };
  const all = s.rows.flatMap((r) => r.places.map((p) => ({ ...p, strip: r.id !== PIECES })));
  const rows: [number, number][] = [];
  for (const [from, to] of all.map(({ rect }) => [rect[1], rect[1] + rect[3]] as const).sort((a, b) => a[0] - b[0])) {
    const last = rows.at(-1);
    if (last && from <= last[1]) last[1] = Math.max(last[1], to);
    else rows.push([from, to]);
  }
  // Amber never falls back: pointing changes only the white.
  return { rows, kept: all.filter((p) => s.lit.has(p.id) || s.used.has(p.id)).map(({ strip, rect }) => ({ strip, rect })) };
}

const ink = (hex: number, a: number): string => `rgba(${hex >> 16}, ${(hex >> 8) & 255}, ${hex & 255}, ${a})`;
const PANE = VIEW_COLOURS.uvBackground;
const WHITE = VIEW_COLOURS.uvHovered;
const AMBER = VIEW_COLOURS.uvIslandEdge;
/** How much of the pane's own color lies over rows on no strip, over strips that aren't lit while one is, and over unused rows. */
const ON_NONE = 0.78;
const NOT_LIT = 0.62;
const UNUSED = 0.86;

export class StripShapes {
  readonly element = document.createElement('canvas');
  private readonly ctx: CanvasRenderingContext2D | null;
  private now: Shape[] = [];

  /** Its canvas goes over what `area` holds; the rows go over it. */
  constructor(private readonly area: HTMLElement) {
    this.element.className = 'strip-shapes';
    this.element.setAttribute('aria-hidden', 'true');
    this.ctx = this.element.getContext('2d');
  }

  /** The shapes drawn last. */
  get shapes(): readonly Shape[] {
    return this.now;
  }

  /** The strip whose shape, between the picture and the rows, is at a px of the pane; PIECES for the pieces'. */
  placeAt(px: Px): string | null {
    return shapeAt(this.now, px);
  }

  /** Draws it anew; null for nothing. */
  draw(s: ShapesShown | null): void {
    this.now = s ? shapesOf(s) : [];
    if (!s || (!s.layout && !s.lines?.length)) return this.element.remove();
    if (this.element.parentElement !== this.area) this.area.append(this.element);
    const c = this.ctx;
    if (!c) return;
    const [w, h] = s.pane;
    const ratio = Math.min(2, window.devicePixelRatio || 1);
    // A new size clears the canvas and costs more than clearing it, so it is set only when it is another.
    const [pw, ph] = [Math.round(w * ratio), Math.round(h * ratio)];
    if (this.element.width !== pw || this.element.height !== ph) Object.assign(this.element, { width: pw, height: ph });
    c.setTransform(ratio, 0, 0, ratio, 0, 0);
    c.clearRect(0, 0, w, h);
    if (s.layout) this.beside(c, s, s.layout);
    else this.faces(c, s, [0, 0, w, h]);
  }

  private beside(c: CanvasRenderingContext2D, s: ShapesShown, l: StripLayout): void {
    const [w, h] = s.pane;
    const [x, y, pw, ph] = s.picture;
    const k = ph / s.size[1];
    // While faces are laid the picture repeats, so its rows run from side to side.
    const left = s.editing ? 0 : Math.max(0, x);
    const right = s.editing ? l.right : Math.min(l.right, x + pw);
    const across = (from: number, to: number): void => c.fillRect(left, y + from * k, right - left, (to - from) * k);
    c.save();
    c.beginPath();
    c.rect(0, TOP_PX, l.right, h - TOP_PX);
    c.clip();
    if (s.dim) {
      this.offStrips(c, s, across);
      for (const run of s.unused) this.hatch(c, s, run, left, right, k);
      this.notLit(c, s, across, left, right, k);
    }
    c.strokeStyle = ink(WHITE, 0.35);
    c.lineWidth = 1;
    c.strokeRect(x - 0.5, y - 0.5, pw + 1, ph + 1);
    this.faces(c, s, [x, y, pw, ph]);
    c.restore();
    // The pane's own color over what a zoomed or repeated picture has past its part of the pane.
    c.fillStyle = ink(PANE, 1);
    c.fillRect(l.right, 0, w - l.right, h);
    c.fillRect(0, 0, w, TOP_PX);
    this.fans(c, s, h);
    this.outline(c, s, left, right, k);
  }

  /** Rows on no strip and on no piece fall back. */
  private offStrips(c: CanvasRenderingContext2D, s: ShapesShown, across: (from: number, to: number) => void): void {
    c.fillStyle = ink(PANE, ON_NONE);
    let at = 0;
    for (const p of s.rows.flatMap((r) => r.places).sort((a, b) => a.rect[1] - b.rect[1])) {
      if (p.rect[1] > at) across(at, p.rect[1]);
      at = Math.max(at, p.rect[1] + p.rect[3]);
    }
    if (at < s.size[1]) across(at, s.size[1]);
  }

  /** So does what isn't lit while something is, and what no picked face lies on while faces are laid. */
  private notLit(c: CanvasRenderingContext2D, s: ShapesShown, across: (from: number, to: number) => void, left: number, right: number, k: number): void {
    const { rows, kept } = dimmed(s);
    if (!rows.length) return;
    const [x, y] = s.picture;
    c.save();
    // One hole after the other, as two that lie over each other would else close where they do.
    for (const { strip, rect } of kept) {
      c.beginPath();
      c.rect(0, 0, s.pane[0], s.pane[1]);
      if (strip) c.rect(left, y + rect[1] * k, right - left, rect[3] * k);
      else c.rect(x + rect[0] * k, y + rect[1] * k, rect[2] * k, rect[3] * k);
      c.clip('evenodd');
    }
    c.fillStyle = ink(PANE, NOT_LIT);
    for (const [from, to] of rows) across(from, to);
    c.restore();
  }

  /** Rows that no face shows: hatched, as a drawing marks what is left out, and counted where there is room for it. */
  private hatch(c: CanvasRenderingContext2D, s: ShapesShown, [from, n]: readonly [number, number], left: number, right: number, k: number): void {
    const a = s.picture[1] + from * k;
    const b = a + n * k;
    c.save();
    c.beginPath();
    c.rect(left, a, right - left, b - a);
    c.clip();
    c.fillStyle = ink(PANE, UNUSED);
    c.fill();
    c.strokeStyle = ink(WHITE, 0.1);
    c.lineWidth = 1;
    c.beginPath();
    for (let x = left - (b - a); x < right; x += 7) {
      c.moveTo(x, b);
      c.lineTo(x + (b - a), a);
    }
    c.stroke();
    const words = TEXT.surface.pane.unusedRows(n);
    c.font = '11px Inter, sans-serif';
    if (b - a > 22 && !s.editing && c.measureText(words).width + 8 < s.picture[2]) {
      c.fillStyle = ink(VIEW_COLOURS.uvFaceEdge, 1);
      c.textAlign = 'center';
      c.textBaseline = 'middle';
      c.fillText(words, s.picture[0] + s.picture[2] / 2, (a + b) / 2);
    }
    c.restore();
  }

  /** The outlines of lit faces, in white, on the picture; `clip` is where they may show. */
  private faces(c: CanvasRenderingContext2D, s: ShapesShown, clip: Rect): void {
    const at = s.lines;
    if (!at?.length) return;
    const [x, y, w, h] = s.picture;
    c.save();
    c.beginPath();
    c.rect(...clip);
    c.clip();
    c.beginPath();
    for (let o = 0; o + 3 < at.length; o += 4) {
      c.moveTo(x + at[o]! * w, y + (1 - at[o + 1]!) * h);
      c.lineTo(x + at[o + 2]! * w, y + (1 - at[o + 3]!) * h);
    }
    c.strokeStyle = ink(WHITE, 1);
    // Many of them would run together.
    c.lineWidth = at.length > 4 * 400 ? 1 : 2;
    c.stroke();
    c.restore();
  }

  /** Each strip opens out into its row. */
  private fans(c: CanvasRenderingContext2D, s: ShapesShown, h: number): void {
    const some = (r: PaneRow, of: ReadonlySet<string>): boolean => r.places.some((p) => of.has(p.id));
    c.save();
    c.beginPath();
    c.rect(0, TOP_PX, s.pane[0], h - TOP_PX);
    c.clip();
    c.lineWidth = 1;
    this.now.forEach((f, i) => {
      if (f.b < TOP_PX || f.a > h) return;
      const bow = (f.x1 - f.x0) * 0.55;
      const row = s.rows[i]!;
      const lit = some(row, s.lit);
      const used = !lit && some(row, s.used);
      c.beginPath();
      c.moveTo(f.x0, f.a);
      c.bezierCurveTo(f.x0 + bow, f.a, f.x1 - bow, f.c, f.x1, f.c);
      c.lineTo(f.x1, f.d);
      c.bezierCurveTo(f.x1 - bow, f.d, f.x0 + bow, f.b, f.x0, f.b);
      c.closePath();
      c.fillStyle = used ? ink(AMBER, 0.2) : ink(WHITE, lit ? 0.2 : 0.045);
      c.fill();
      c.strokeStyle = used ? ink(AMBER, 0.95) : ink(WHITE, lit ? 0.95 : 0.13);
      c.stroke();
    });
    c.restore();
  }

  /** The white line round the lit strip or piece. */
  private outline(c: CanvasRenderingContext2D, s: ShapesShown, left: number, right: number, k: number): void {
    if (!s.lit.size) return;
    c.save();
    c.beginPath();
    c.rect(0, TOP_PX - 1, right + 1, s.pane[1] - TOP_PX + PAD_PX);
    c.clip();
    c.strokeStyle = ink(WHITE, 1);
    c.lineWidth = 1.5;
    for (const r of s.rows) {
      for (const { id, rect: [px, py, pw, ph] } of r.places) {
        if (!s.lit.has(id)) continue;
        const top = s.picture[1] + py * k;
        if (r.id === PIECES) c.strokeRect(s.picture[0] + px * k, top, pw * k, ph * k);
        else c.strokeRect(left + 0.5, top, right - left - 1, ph * k);
      }
    }
    c.restore();
  }

  dispose(): void {
    this.element.remove();
  }
}
