// SPDX-License-Identifier: MIT
// What every drawing on a sheet shares, a form's sections and the view from its side: from places in the ship to pixels,
// the grid, and words on a plate. Canvas only.
import type * as api from '@drydock-soh/core/api';
import { FEET_PER_METER } from '../../shared/grid-snap';
import { VIEW_COLOURS } from '../theme';

/** A place on the canvas, in CSS pixels from its top left. */
export type Px = readonly [number, number];
export const C = VIEW_COLOURS.sheet;
export const ink = (hex: number, a = 1): string => `rgba(${hex >> 16}, ${(hex >> 8) & 255}, ${hex & 255}, ${a})`;
export const FONT = 'Inter, sans-serif';

/** The canvas in CSS pixels, pixels a foot, and the place of the ship at its middle. */
export interface Sight {
  readonly size: Px;
  readonly scale: number;
  readonly middle: api.Vec2;
}
export const pxAt = (s: Sight, [u, v]: api.Vec2): Px => [s.size[0] / 2 + (u - s.middle[0]) * s.scale, s.size[1] / 2 - (v - s.middle[1]) * s.scale];
export const placeAt = (s: Sight, [x, y]: Px): api.Vec2 => [s.middle[0] + (x - s.size[0] / 2) / s.scale, s.middle[1] - (y - s.size[1] / 2) / s.scale];

/**
 * Lines through every meter and stronger ones through every fifth, or every 5 and 25 ft. `fine`, for a drawing of a few meters: every 10 cm and
 * every meter, or every half foot and 5 ft. Lines that would run together are left out.
 */
export function drawGrid(ctx: CanvasRenderingContext2D, s: Sight, units: 'm' | 'ft', fine = false): void {
  const [w, h] = s.size;
  const [x0, y1] = placeAt(s, [0, 0]), [x1, y0] = placeAt(s, [w, h]);
  const unit = units === 'm' ? FEET_PER_METER : 5;
  const steps = fine ? [unit / 10, unit] as const : [unit, 5 * unit] as const;
  ctx.lineWidth = 1;
  for (const [step, a] of [[steps[0], 0.035], [steps[1], 0.085]] as const) {
    if (step * s.scale < 5) continue;
    ctx.strokeStyle = ink(C.light, a);
    ctx.beginPath();
    for (let i = Math.ceil(x0 / step); i * step < x1; i++) {
      const x = Math.round(pxAt(s, [i * step, 0])[0]) + 0.5;
      ctx.moveTo(x, 0);
      ctx.lineTo(x, h);
    }
    for (let i = Math.ceil(y0 / step); i * step < y1; i++) {
      const y = Math.round(pxAt(s, [0, i * step])[1]) + 0.5;
      ctx.moveTo(0, y);
      ctx.lineTo(w, y);
    }
    ctx.stroke();
  }
}

export interface Words {
  readonly align?: 'center' | 'left' | 'right';
  readonly color?: string;
  readonly size?: number;
  readonly bold?: boolean;
  /** On a dark plate, for words that lie over lines. */
  readonly plate?: boolean;
}
const fontOf = (w: Words): string => `${w.bold ? 600 : 400} ${w.size ?? 12}px ${FONT}`;
export function widthOf(ctx: CanvasRenderingContext2D, text: string, w: Words = {}): number {
  ctx.font = fontOf(w);
  return ctx.measureText(text).width;
}
/** Words with their middle at the height of `y`. */
export function drawWords(ctx: CanvasRenderingContext2D, text: string, [x, y]: Px, w: Words = {}): void {
  const align = w.align ?? 'center';
  ctx.font = fontOf(w);
  ctx.textAlign = align;
  ctx.textBaseline = 'middle';
  if (w.plate) {
    const wide = ctx.measureText(text).width + 12;
    ctx.fillStyle = ink(C.plate, 0.9);
    ctx.beginPath();
    ctx.roundRect(align === 'center' ? x - wide / 2 : align === 'left' ? x - 6 : x - wide + 6, y - 10, wide, 20, 3);
    ctx.fill();
  }
  ctx.fillStyle = w.color ?? ink(C.wall);
  ctx.fillText(text, x, y + 0.5);
}

/** A line through places in the ship, put into the path. */
export function trace(ctx: CanvasRenderingContext2D, s: Sight, line: readonly api.Vec2[], close = true): void {
  line.forEach((p, i) => {
    const [x, y] = pxAt(s, p);
    if (i) ctx.lineTo(x, y);
    else ctx.moveTo(x, y);
  });
  if (close) ctx.closePath();
}
