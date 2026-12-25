// SPDX-License-Identifier: MIT
// A picture Claude draws from steps (draw_picture), in a thread of its own (doc-worker.ts): a large one takes seconds in one
// call that can't be interrupted, and the document worker answers nothing meanwhile. No Node APIs in this file.
import * as api from '@drydock-soh/core/api';

/** A picture of fewer pixels times steps than this is drawn where it is asked for: that is quicker than starting a thread. */
export const DRAW_HERE = 2_000_000;

export interface DrawAsk {
  readonly picture: api.DrawnFrom;
  readonly opts: { readonly preview?: number } | null;
}
export type DrawAnswer = { readonly ok: true; readonly drawn: api.DrawnPicture } | { readonly ok: false; readonly refused: string };

/** That thread's work. */
export function drawApart(ask: DrawAsk): DrawAnswer {
  try {
    return { ok: true, drawn: api.drawPicture(ask.picture, ask.opts) };
  } catch (e) {
    return { ok: false, refused: (e instanceof Error ? e.message : String(e)) || 'unknown error' };
  }
}

/** The picture, drawn by `apart` when it is a large one. */
export function drawnBy(apart: (ask: DrawAsk, done: (a: DrawAnswer) => void) => unknown): (picture: api.DrawnFrom, opts: DrawAsk['opts']) => Promise<api.DrawnPicture> {
  return (picture, opts) =>
    new Promise((resolve, reject) => {
      const done = (a: DrawAnswer): void => (a.ok ? resolve(a.drawn) : reject(new Error(a.refused)));
      const ask = { picture, opts };
      if (picture.width * picture.height * picture.steps.length < DRAW_HERE) done(drawApart(ask));
      else apart(ask, done);
    });
}
