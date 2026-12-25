// SPDX-License-Identifier: MIT
// Edit › Repeat Last (Shift+R): runs again whichever came last, the last repeatable action (through the registry, with
// its own check, in the view's mode) or the last confirmed move, turn or resize of parts, now on the parts selected
// and about the pivot as it is now, as one undo step.
//
// Prior art: Blender's Repeat Last (Shift+R), which runs the last operator again with its settings; a transform
// repeated there goes about the current selection's pivot.
import * as api from '@drydock-soh/core/api';
import type { ListedActionId } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { aboutPivot, byPivot, movableIds, together, type TransformMode, type TransformSession } from '../view/transform';
import type { PivotPlan } from '../view/pivot';
import { commitEditsOrReport } from '../workspaces';
import type { ActionRegistry } from './registry';

type Mode = 'object' | 'edit';

/** A confirmed move, turn or resize of parts as Repeat Last keeps it: the change before it was put about its pivot. */
export interface LastTransform {
  readonly mode: TransformMode;
  readonly core: api.Mat4;
}

/** `t`'s change about `pivot`: a move is the same offset wherever it starts. */
export function repeatMatrix(t: LastTransform, pivot: api.Vec3): api.Mat4 {
  return t.mode === 'move' ? t.core : aboutPivot(pivot, t.core);
}

/**
 * Confirmed session `s` on whole parts as Repeat Last keeps it, which now comes after the last repeatable action (the
 * registry forgets that). Null, and the action kept, when it moved nothing.
 */
export function noteTransform(s: TransformSession, r: ActionRegistry): LastTransform | null {
  if (s.isIdentity()) return null;
  r.lastRepeatable = null;
  return { mode: s.mode, core: s.core() };
}

/** The edits of `t` repeated on parts `ids` about `plan`: one transformParts, or one a pivot (Individual Origins), together. */
export function repeatEdits(t: LastTransform, ids: readonly number[], plan: Pick<PivotPlan, 'center' | 'each'>): api.Edit[] {
  const each = plan.each;
  if (!each) return [api.transformParts(ids, repeatMatrix(t, plan.center))];
  return together(byPivot(ids, each, plan.center).map(([at, l]) => api.transformParts(l, repeatMatrix(t, at))));
}

/** Another design in the window: what came last is forgotten, as Blender's repeat history is on loading a file. */
export function forgetRepeats(r: ActionRegistry, view: { lastTransform: LastTransform | null }): void {
  r.lastRepeatable = null;
  view.lastTransform = null;
}

/** What Repeat Last needs of the window. */
export interface RepeatDeps {
  /** The view's mode now. */
  mode(): Mode;
  /** The view's last confirmed move, turn or resize of whole parts (ViewPane.lastTransform). */
  lastTransform(): LastTransform | null;
  host(): DocumentHost;
  /** The selected parts that can be picked (hidden and locked ones left out). */
  selected(): readonly number[];
  /** The header's pivot for a `mode` of parts `ids` now (ViewPane.partsPlan). */
  plan(mode: TransformMode, ids: readonly number[]): PivotPlan | null;
  /** Before the step: what gives the line about the parts out of sight that stayed (ShownParts.watchLeft). */
  watchLeft?(ids: readonly number[]): () => string | null;
  status: StatusFn;
}

/** Registers repeat.last, for both modes. The answer takes it out again. */
export function registerRepeatActions(r: ActionRegistry, d: RepeatDeps): () => void {
  const again = (t: LastTransform): void => {
    if (d.mode() !== 'object') return d.status(TEXT.repeat.partsOnly, 'problem');
    const sel = d.selected();
    if (!sel.length) return d.status(TEXT.menu.needsParts, 'problem');
    const host = d.host();
    const { ok } = movableIds(host.design, sel);
    if (!ok.length) return d.status(TEXT.repeat.cantMove, 'problem');
    const plan = d.plan(t.mode, ok);
    if (!plan) return d.status(TEXT.repeat.cantMove, 'problem'); // the parts have no box to go about
    if (plan.note) d.status(plan.note, 'note');
    void commitEditsOrReport(host, TEXT.transform[t.mode], repeatEdits(t, ok, plan), d.status, d.watchLeft?.(ok));
  };
  return r.register('repeat.last', {
    run: () => {
      const id = r.lastRepeatable; // only listed actions are marked repeatable, so each has its label
      const mode = d.mode();
      if (id === null) {
        const t = d.lastTransform();
        return t ? again(t) : d.status(TEXT.repeat.nothing, 'note');
      }
      if (r.available(id, mode) === null) return d.status(TEXT.repeat.otherMode(TEXT.actions[id as ListedActionId]), 'problem');
      r.run(id, mode, undefined, true);
    },
  });
}
