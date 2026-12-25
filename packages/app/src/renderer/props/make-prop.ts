// SPDX-License-Identifier: MIT
// Object › Prop › Make Prop from Selection and Update Prop from Selection, in the prop library (prop library plan,
// Task 9): each is one undo step, core's companion edit makeProp or updateProp, and its adjust-last panel (add-panel.ts
// AddPanel) has one row, the prop's name; each name change amends the step, so one undo still takes it all away.
// Make Prop starts its panel at "Prop N", the first such name no prop has; Update Prop at the prop's own name. Update
// Prop on exactly the prop's own parts would change nothing, so it opens with no step, as Door › Edit Motion does: the
// first new name makes the step, and later ones amend it; that is how a prop is renamed. The
// selection the callers pass leaves hidden and locked parts and those outside local view out (view/part-flags.ts);
// Update Prop keeps the prop's own members among those (`keep`), so a prop never loses a part the user couldn't select.
//
// Prior art: Blender's Make Collection (Ctrl+G) with its name in the Adjust Last Operation panel; Unity's "Create
// Prefab" from a selection, and a prefab's identity kept apart from its name.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { AddRun, type PanelRow, type RunCalls, type RunHost } from '../model/add-panel';
import type { StatusFn } from '../status-message';

/** The panel's values: the prop's name. */
export type MakePropValues = { readonly name: string };

// Which prop each part is in, and which prop a selection is in: shared with the prop menu state (shared/prop-menu.ts).
export { propIndex, propTarget } from '../../shared/prop-menu';

/** The name a new prop starts with: "Prop N", N the first number from 1 whose name no prop of `c`'s library has (case aside). */
export function nextPropName(c: api.Companion): string {
  const taken = new Set(Object.values(api.libraryOf(c)?.props ?? {}).map((p) => p.name.toLowerCase()));
  let n = 1;
  while (taken.has(TEXT.props.defaultName(n).toLowerCase())) n++;
  return TEXT.props.defaultName(n);
}

/** The members of prop `key` the user can't select now (`off`: hidden, locked, outside local view), which Update Prop keeps. */
export function keptMembers(c: api.Companion, key: string, off: ReadonlySet<number>): number[] {
  const prop = api.libraryOf(c)?.props[key];
  return prop ? Object.values(prop.members).filter((id) => off.has(id)).sort((a, b) => a - b) : [];
}

/** A name as the panel sends it: trimmed, as core keeps it. */
const named = (v: MakePropValues, key: string, value: unknown): MakePropValues => (key === 'name' ? { name: String(value).trim() } : v);

/** Make Prop's run: one step (makeProp), each name change amends it; the panel starts with "Prop N" (N the next free number). */
export function makePropRun(host: RunHost, ids: readonly number[], calls: RunCalls): AddRun<MakePropValues> {
  const parts = [...ids];
  return new AddRun<MakePropValues>(
    host,
    { label: () => TEXT.props.makeTitle, edits: () => [], companion: (v) => api.makeProp(v.name, parts), adjust: named },
    { name: nextPropName(host.companion) },
    calls,
  );
}

/**
 * Update Prop's run: one step (updateProp of `key` with the selection, passing as keep its hidden, locked and
 * out-of-local-view members), each name change amends it; the panel starts with the prop's name. When the selection
 * and `keep` are exactly the prop's members, the run starts with no step (lazy): the first name change makes it.
 */
export function updatePropRun(host: RunHost, key: string, ids: readonly number[], keep: readonly number[], calls: RunCalls): AddRun<MakePropValues> {
  const parts = [...ids];
  const kept = [...keep];
  const prop = api.libraryOf(host.companion)?.props[key];
  const members = new Set(Object.values(prop?.members ?? {}));
  const asked = new Set([...parts, ...kept]);
  const same = prop !== undefined && asked.size === members.size && [...asked].every((id) => members.has(id));
  return new AddRun<MakePropValues>(
    host,
    { label: () => TEXT.props.updateTitle, edits: () => [], companion: (v) => api.updateProp(key, v.name, parts, kept), adjust: named },
    { name: prop?.name ?? '' },
    calls,
    { lazy: same },
  );
}

/**
 * Make Prop's and Update Prop's calls for the page: `closed` when the run closes; core's notes (a door's helpers
 * brought along, the parts joining and leaving) said in the status bar once, for the step's first making, and not
 * again for each rename that amends it.
 */
export function propRunCalls(status: StatusFn, closed: () => void): RunCalls {
  let said = false;
  return {
    closed,
    took: (change) => {
      if (said) return;
      said = true;
      const notes = change.notes ?? [];
      if (notes.length) status(notes.join(' '), 'note');
    },
  };
}

/** The panel's one row: the prop's name. */
export function makePropRows(): PanelRow[] {
  return [{ key: 'name', label: TEXT.props.name, tip: TEXT.props.nameTip, kind: 'text' }];
}
