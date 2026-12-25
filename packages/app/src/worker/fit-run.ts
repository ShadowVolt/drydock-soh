// SPDX-License-Identifier: MIT
// A walked space fitted to a modeled room (api.fitWalkedSteps), in a thread of its own (doc-worker.ts): it can take
// seconds, and a step of it can't be interrupted, so it is stopped by ending the thread, as the finalize pass is. The
// document worker keeps the result (api.keepFit) before the page hears of it, so the edit that asks for it finds it done.
import * as api from '@drydock-soh/core/api';
import type { FitShown } from '../shared/interior-protocol';

/** The design's file, not packed, and what to fit: what crosses to the thread. */
export interface FitRunAsk {
  readonly bytes: Uint8Array;
  readonly parts: readonly number[];
  readonly fit: api.FitAsk;
}
export type FitSaid =
  | { readonly type: 'coarse'; readonly fit: api.FitResult }
  | { readonly type: 'end'; readonly answer: { readonly ok: true; readonly fit: api.FitResult } | { readonly ok: false; readonly refused: string } };

/** The fit in that thread: the coarse form goes to `say` when it is there, the end last. */
export function fitApart(ask: FitRunAsk, say: (s: FitSaid) => void): void {
  try {
    const steps = api.fitWalkedSteps(api.loadDesign(ask.bytes), ask.parts, ask.fit);
    for (;;) {
      const s = steps.next();
      if (s.done) return say({ type: 'end', answer: { ok: true, fit: s.value } });
      if (s.value.coarse) say({ type: 'coarse', fit: s.value.coarse });
    }
  } catch (e) {
    say({ type: 'end', answer: { ok: false, refused: (e instanceof Error ? e.message : String(e)) || 'unknown error' } });
  }
}

/** A fit as the page shows it: its shells as triangles in the ship, by the room's frame. */
export function fitShown(fit: api.FitResult, frame: api.Mat4 | undefined): FitShown {
  const faces = fit.shells.flatMap((s) => s.faces);
  const corners = faces.flatMap((f) => f.tris.flatMap((t) => (t.length === 3 ? t.map((c) => c.pos) : [])));
  const positions = new Float32Array(corners.length * 3);
  corners.forEach((p, i) => {
    for (let k = 0; k < 3; k++) positions[3 * i + k] = frame ? frame[4 * k]! * p[0]! + frame[4 * k + 1]! * p[1]! + frame[4 * k + 2]! * p[2]! + frame[4 * k + 3]! : p[k]!;
  });
  const { floorErrorFt, keptShare, mended, poor, pieces } = fit;
  return { floorErrorFt, keptShare, mended, poor, pieces, positions, faces: faces.length };
}
