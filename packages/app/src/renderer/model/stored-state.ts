// SPDX-License-Identifier: MIT
// The Stored row's choices for a door or landing gear (renderer/model/door-rows.ts): every state the part stores, by the
// game's names, as the game's designer lists them in its Parts table combo (OpenShoresMain@ae5f268
// src/lib/designer/core/audesignerparts.cpp:550-569); the note on what the game's Finalize leaves; and the one undo step
// a pick makes. The game's own pick makes no undo step (its line is commented out, OpenShoresMain@ae5f268
// src/lib/atom/entities/design/dadesigner.cpp:3012); here a pick is a step, so Ctrl+Z puts it back. Pure: no DOM.
//
// Prior art: Blender's split between scrubbing the timeline (a preview) and inserting a keyframe (a stored change, one
// undo step); a native select for one choice from a short list.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { noAnswer } from '../core-log';

/** The words for a door or for landing gear. */
function wordsOf(kind: api.StoredStates['kind']): typeof TEXT.door | typeof TEXT.gear {
  return kind === 'gear' ? TEXT.gear : TEXT.door;
}

/**
 * Every state `s` stores, ascending, each with its name in the part's words (stuck and locked ones included). A stored
 * state with no mesh of its own (a file can hold one) is listed too, in its place, marked so: the row always shows what
 * the design holds.
 */
export function storedOptions(s: api.StoredStates): { value: number; label: string }[] {
  const w = wordsOf(s.kind);
  const opts = s.states.map((x) => ({ value: x.state, label: w.stateName(x.state) }));
  if (!s.states.some((x) => x.state === s.current)) opts.push({ value: s.current, label: w.noMesh(w.stateName(s.current)) });
  return opts.sort((a, b) => a.value - b.value);
}

/**
 * Runs the Stored row's step `run` for `state`, then `after` (the rows redrawn, so a refused step puts the old state
 * back). A rejection is swallowed: the step reports its own refusals in the status bar (commitEditsOrReport).
 */
export async function runStore(run: (state: number) => void | Promise<unknown>, state: number, after: () => void): Promise<void> {
  try {
    await run(state);
  } catch (err) {
    // Reported by the step itself.
    noAnswer('storing a state', err);
  }
  after();
}

/** The line saying what the game's Finalize stores the part as, when that differs from its stored state; else null. */
export function finalizeNote(s: api.StoredStates): string | null {
  if (s.finalized === s.current) return null;
  const w = wordsOf(s.kind);
  return w.finalizedAs(w.stateName(s.finalized));
}

/**
 * The step storing part `id` of `d` in `state`: one setPartState edit, named for a door or landing gear. Null when the
 * part already stores that state, or is neither a door nor landing gear.
 */
export function storeStep(d: api.Design, id: number, state: number): { label: string; edit: api.Edit } | null {
  const s = api.storedStates(d, id);
  if (!s || s.current === state) return null;
  return { label: wordsOf(s.kind).storeStep, edit: api.setPartState(id, state) };
}
