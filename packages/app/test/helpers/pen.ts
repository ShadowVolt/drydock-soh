// SPDX-License-Identifier: MIT
// A canvas that writes down what is drawn on it: the lines of each path that was stroked, with their color, and the words. A letter is
// CHAR_PX wide. It knows no turned or moved canvas: what is drawn between save and restore with one keeps the numbers it was given.
import { TEXT } from '../../src/shared/text';

type At = readonly [number, number];

export const CHAR_PX = 7;

export function pen() {
  const set: Record<string, unknown> = {};
  const strokes: { readonly color: string; readonly lines: readonly (readonly [At, At])[] }[] = [];
  const said: string[] = [];
  let lines: [At, At][] = [], at: At = [0, 0], first: At = [0, 0];
  // To a thousandth of a pixel, so that places can be compared.
  const near = ([x, y]: At): At => [Math.round(x * 1000) / 1000, Math.round(y * 1000) / 1000];
  const to = (p: At): void => void (lines.push([at, near(p)]), (at = near(p)));
  const does: Record<string, (...a: never[]) => unknown> = {
    beginPath: () => void (lines = []),
    moveTo: (x: number, y: number) => void (at = first = near([x, y])),
    lineTo: (x: number, y: number) => to([x, y]),
    closePath: () => to(first),
    rect: (x: number, y: number, w: number, h: number) => {
      at = first = near([x, y]);
      for (const p of [[x + w, y], [x + w, y + h], [x, y + h], [x, y]] as const) to(p);
    },
    stroke: () => void strokes.push({ color: String(set.strokeStyle), lines: [...lines] }),
    fillText: (t: string) => void said.push(t),
    measureText: (t: string) => ({ width: t.length * CHAR_PX }),
    createRadialGradient: () => ({ addColorStop: () => undefined }),
  };
  const ctx = new Proxy({}, {
    get: (_, k) => does[String(k)] ?? set[String(k)] ?? (() => undefined),
    set: (_, k, v) => ((set[String(k)] = v), true),
  }) as unknown as CanvasRenderingContext2D;
  return {
    ctx,
    /** The lines stroked in a color. */
    lines: (color: string): (readonly [At, At])[] => strokes.filter((s) => s.color === color).flatMap((s) => s.lines),
    /** The words written, but for the bow's. */
    words: (): string[] => said.filter((t) => t !== TEXT.model.form.pane.bow),
  };
}
