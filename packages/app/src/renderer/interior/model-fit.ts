// SPDX-License-Identifier: MIT
// Where people can be on a model, found before anything is made: along one down it is fitted in the worker's own thread, a coarse form first; where down turns it is made patch by
// patch, so the very edits are tried and the walked parts of that trial are the answer. A ball or a torus walked on its outside has no fit along one down at all, and is never asked
// for one. The tool that makes a room from a model (shape-tool.ts) and the card (column/walked-fit.ts) both ask here.
import * as api from '@drydock-soh/core/api';
import type { FitAnswer, FitShown } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { formatLength } from '../units';
import type { Units } from '../../shared/ipc';
import { sentence } from './wall-aim';

/** Whether down turns from place to place, as the core tells it (rust/src/interior/make.rs `down_is_straight`). */
export const downTurns = (areas: readonly Pick<api.GravityArea, 'mode' | 'down'>[]): boolean => areas.some((g) => g.mode === 'on' && g.down.kind !== 'flat' && g.down.kind !== 'floor');

/** `turned`: what a trial under a turning down gave, which has no pieces and no figures of one fit. */
export type ModelAnswer = Exclude<FitAnswer, { readonly ok: true }> | { readonly ok: true; readonly fit: FitShown; readonly turned?: { readonly parts: number; readonly notes: readonly string[] } };

export interface ModelAsk {
  readonly of: readonly number[];
  /** The room's frame: people stand along its +z where down is straight. */
  readonly frame: api.Mat4;
  readonly gravity: readonly api.GravityArea[];
  readonly options: api.FitOptions;
  /** What makes or changes the room, given the pieces of its walked space; under a turning down there are none, and the core makes the patches. */
  edits(pieces: readonly api.Piece[]): readonly api.Edit[];
}

/** A triangle's numbers. */
const ONE_TRIANGLE = 9;

/** Asks for it. `stop` ends it, and it answers stale, as it does when the design moves on. */
export function fitModel(host: DocumentHost, o: ModelAsk, coarse: (f: FitShown) => void): { readonly end: Promise<ModelAnswer>; stop(): void } {
  if (!downTurns(o.gravity)) return host.fitWalked(o.of, { frame: o.frame, options: o.options }, coarse);
  let over = false;
  const tried = async (): Promise<ModelAnswer> => {
    try {
      const a = await host.preview(api.handEdits(o.edits([]), host.companion), { walked: true });
      if (over) return { ok: false, stale: true };
      if (!a.ok) return 'stale' in a ? a : { ok: false, refused: sentence(a.refused) };
      const walked = a.figures?.walked ?? [];
      const positions = new Float32Array(walked.reduce((n, p) => n + p.length, 0));
      let at = 0;
      for (const p of walked) {
        positions.set(p, at);
        at += p.length;
      }
      return { ok: true, fit: { floorErrorFt: 0, keptShare: 1, mended: 0, faces: positions.length / ONE_TRIANGLE, poor: [], pieces: [], positions }, turned: { parts: walked.length, notes: a.notes } };
    } catch (e) {
      return { ok: false, refused: sentence(e instanceof Error ? e.message : String(e)) };
    }
  };
  return { end: tried(), stop: () => void (over = true) };
}

/** How near a fit along one down comes to the model. */
export function offWords(f: FitShown, units: Units): string {
  const t = TEXT.interior.space;
  return f.poor.includes('no-floor') ? '' : t.off(formatLength(f.floorErrorFt, units), t.cost.share(f.keptShare), f.faces);
}
/** What is poor about it; empty for nothing. */
export const poorWords = (f: FitShown): string => (f.poor.length ? f.poor.map((p) => TEXT.interior.space.poor[p]).join(' ') : '');
