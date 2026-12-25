// SPDX-License-Identifier: MIT
// The finalize pass as the document worker runs it (api.finalizeCopy, Systems S1 Task 7): a copy of the design goes in, the
// steps are told as they start, and one end comes out. The core's search is one call that can't be stopped or interrupted,
// and takes seconds on a large ship, so the app runs the pass in a thread of its own (doc-worker.ts) and stops it by ending
// the thread. In a test it runs here, a step a turn. No Node APIs in this file.
import * as api from '@drydock-soh/core/api';
import { designBytes, designFrom } from '../shared/design-bytes';

/** The design's file with its joined faces, and its companion's text with the paint that text leaves out: a state that crosses between threads. */
export interface FinalizeAsk {
  readonly bytes: Uint8Array;
  readonly companionText: string;
  readonly held: api.HeldPaint;
  readonly accept: readonly string[];
}
export type FinalizeSaid =
  | { readonly type: 'step'; readonly step: api.FinalizeStep }
  | { readonly type: 'end'; readonly answer: { ok: true; plan: Omit<api.FinalizeResult, 'design'>; bytes: Uint8Array } | { ok: false; refusals: api.Problem[] } | { ok: false; refused: string } };
/** Work under way in a thread of its own. */
export interface Apart {
  /** Ends it: it says nothing from then on. */
  end(): void;
}

const message = (e: unknown): string => (e instanceof Error ? e.message : String(e)) || 'unknown error';

/** The pass, a step each time it is asked for more, up to its one end. `log` hears of a failure that isn't a refusal of core's. */
export function* finalizeSays(design: api.Design, companion: api.Companion, accept: readonly string[], log: (m: string) => void): Generator<FinalizeSaid> {
  const refused = (e: unknown): FinalizeSaid => ({ type: 'end', answer: { ok: false, refused: message(e) } });
  let gen: Generator<api.FinalizeStep, api.FinalizeResult>;
  try {
    gen = api.finalizeCopy(design, companion, { accept: [...accept] });
  } catch (e) {
    return yield { type: 'end', answer: { ok: false, refused: message(e).replace(/^finalizeCopy: /, '') } };
  }
  for (;;) {
    let r: IteratorResult<api.FinalizeStep, api.FinalizeResult>;
    try {
      r = gen.next();
    } catch (e) {
      if (!(e instanceof Error && e.name === 'SohError')) log(`a finalize pass failed: ${message(e)}`);
      return yield refused(e);
    }
    if (!r.done) {
      const { kind, done, of, within } = r.value;
      yield { type: 'step', step: { kind, done, of, ...(within ? { within: { done: within.done, of: within.of } } : {}) } };
      continue;
    }
    const { design: final, ...plan } = r.value;
    // Refused at the start: the design's own refusals, and no copy.
    if (plan.refusedAt === 'design') return yield { type: 'end', answer: { ok: false, refusals: structuredClone([...plan.refusals]) as api.Problem[] } };
    try {
      return yield { type: 'end', answer: { ok: true, plan: structuredClone(plan) as Omit<api.FinalizeResult, 'design'>, bytes: api.saveDesign(final) } };
    } catch (e) {
      return yield refused(e);
    }
  }
}

/** What the thread of its own is sent, of the state shown: the file not packed, which is quicker at both ends. */
export function finalizeAsk(doc: { readonly design: api.Design; readonly companion: api.Companion }, accept: readonly string[]): FinalizeAsk {
  const { pixels, unsaved } = doc.companion.surface ?? {};
  return { bytes: designBytes(doc.design, 1), companionText: api.writeCompanion(doc.companion), held: { pixels: { ...pixels }, images: { ...unsaved }, onDisk: [] }, accept };
}

/** The pass in that thread: each thing it says goes to `say`, the end last. */
export function finalizeApart(ask: FinalizeAsk, say: (s: FinalizeSaid) => void, log: (m: string) => void): void {
  const { companion } = api.readCompanion(ask.companionText);
  const { pixels, images } = ask.held;
  const some = (o: object): boolean => Object.keys(o).length > 0;
  const surface = companion.surface && { ...companion.surface, ...(some(images) ? { unsaved: images } : {}), ...(some(pixels) ? { pixels } : {}) };
  const whole = surface && (some(images) || some(pixels)) ? { ...companion, surface } : companion;
  for (const s of finalizeSays(designFrom(ask.bytes), whole, ask.accept, log)) say(s);
}
