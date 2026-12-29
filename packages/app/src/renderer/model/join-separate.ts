// SPDX-License-Identifier: MIT
// Join and Separate by hand: Object › Join (Ctrl+J) puts the selected Hull and Mesh parts' faces into the active part,
// Object › Separate by Loose Parts splits each selected part into its loose pieces, and Mesh › Separate… (P) moves the
// pick to a new part or splits the edited part. Each is one undo step of core's joinParts or separateParts, whose notes
// (the hull volume the game counts) reach the status bar. The page refuses what it can see before core is asked, in its
// own words naming the part; core refuses the same cases for Claude.
//
// Prior art: Blender's Object › Join (into the active object) and Mesh › Separate (Selection, By Loose Parts).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { onOwnSide } from '../view/made-parts';
import { rowLabel } from '../view/picking';
import { reportRefusal } from '../workspaces';
import type { MenuChoice } from './edit-menus';
import { partCapabilities } from '../view/part-capabilities';
import { rowOf, type PartRow } from '../view/part-rows';

/** Whether part `id` is a linked duplicate in companion `c`. */
function linkedIn(c: api.Companion, id: number): boolean {
  return Object.values(c.links ?? {}).some((g) => g.parts.some((p) => p.id === id));
}

/** Whether part `id` has live symmetry on in companion `c`. */
function symmetricIn(c: api.Companion, id: number): boolean {
  return Object.hasOwn(c.symmetry ?? {}, String(id));
}

/**
 * The join of the selection into its active part, or why not (TEXT.join.*: fewer than two parts, no active part, a part
 * of another kind, a linked copy, live symmetry on any part of the join). A refusal names the part.
 */
export function joinPlan(d: api.Design, c: api.Companion, sel: { ids: readonly number[]; active: number | null }): { edit: api.Edit } | { refused: string } {
  const ids = [...new Set(sel.ids)];
  if (ids.length < 2) return { refused: TEXT.join.needsTwo };
  const into = sel.active;
  if (into === null || !ids.includes(into)) return { refused: TEXT.join.needsActive };
  // The target first, then the others in the order selected; a part gone is left to core to refuse.
  const parts = [into, ...ids.filter((id) => id !== into)].flatMap((id) => rowOf(d, id) ?? []);
  const label = (p: PartRow): string => rowLabel(p, c);
  for (const p of parts) {
    if (!partCapabilities(p.type).canJoinSeparate) return { refused: TEXT.join.notHullOrMesh(label(p)) };
  }
  for (const p of parts) if (linkedIn(c, p.id)) return { refused: TEXT.join.linked(label(p)) };
  for (const p of parts) if (symmetricIn(c, p.id)) return { refused: TEXT.join.symmetry(label(p)) };
  return { edit: api.joinParts(into, ids) };
}

/** Separate of part `part`: the picked `elements` to a new part ('selection'), or each loose piece to its own ('loose'). */
export function separateEdit(part: number, how: 'selection' | 'loose', elements: api.MeshElements | null): { edit: api.Edit } | { refused: string } {
  if (how === 'loose') return { edit: api.separateParts(part, { loose: true }) };
  if (elements === null) return { refused: TEXT.edit.nothingPicked };
  return { edit: api.separateParts(part, { elements }) };
}

/** P's menu: Selection (grayed with nothing picked, `picked` the number picked) and By Loose Parts. */
export function separateChoices(picked: number): MenuChoice<'selection' | 'loose'>[] {
  return [
    picked > 0 ? { id: 'selection', label: TEXT.separate.selection, enabled: true } : { id: 'selection', label: TEXT.separate.selection, enabled: false, why: TEXT.edit.nothingPicked },
    { id: 'loose', label: TEXT.separate.loose, enabled: true },
  ];
}

/** What a run needs of the view. */
export interface JoinSeparateDeps {
  host(): Pick<DocumentHost, 'design' | 'companion' | 'edit'>;
  status: StatusFn;
}

/** `edits` as one undo step `label`: the change, or null when core refused (said in the status bar) or nothing changed. */
async function step(d: JoinSeparateDeps, label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null> {
  try {
    const change = await d.host().edit(label, edits);
    return change === null || change.kind === 'companion' ? null : change;
  } catch (err) {
    reportRefusal(err, d.status);
    return null;
  }
}

/** Core's notes on `change` as one line, and whether it warned. */
function notesOf(change: api.ChangeEvent): { said: string; warned: boolean } {
  return { said: (change.notes ?? []).join('; '), warned: (change.warnings ?? []).length > 0 };
}

/**
 * Object › Join: the selection `sel` joined into its active part as one step, which is then the selection. The page's
 * refusal (joinPlan) or core's reaches the status bar and changes nothing; core's notes follow the join.
 */
export async function runJoin(d: JoinSeparateDeps, sel: { ids: readonly number[]; active: number | null }, select: (ids: readonly number[]) => void): Promise<void> {
  const host = d.host();
  const plan = joinPlan(host.design, host.companion, sel);
  if ('refused' in plan) return d.status(plan.refused, 'problem');
  const change = await step(d, TEXT.join.step, [plan.edit]);
  if (!change) return;
  const into = sel.active!;
  select([into]);
  const n = new Set(sel.ids).size;
  const { said, warned } = notesOf(change);
  if (!said) return d.status(TEXT.join.joined(n), warned ? 'warning' : 'note');
  d.status(TEXT.join.joinedWith(n, said), warned ? 'warning' : 'note', said);
}

/**
 * Separate's edits for parts `ids` as one step, the status line saying how many parts were made, or core's reason when
 * none was (each part one piece). `made` gets the new parts.
 */
export async function runSeparate(d: JoinSeparateDeps, edits: readonly api.Edit[], made: (ids: readonly number[]) => void): Promise<void> {
  const change = await step(d, TEXT.separate.step, edits);
  if (!change) return;
  const added = onOwnSide(change, change.added ?? []);
  const { said, warned } = notesOf(change);
  if (!added.length) return d.status(TEXT.separate.none(said), 'warning', said);
  made(added);
  if (!said) return d.status(TEXT.separate.made(added.length), warned ? 'warning' : 'note');
  d.status(TEXT.separate.madeWith(added.length, said), warned ? 'warning' : 'note', said);
}

/** Object › Separate by Loose Parts: every selected part in `ids` split into its loose pieces, as one step; all selected after. */
export function runSeparateLoose(d: JoinSeparateDeps, ids: readonly number[], select: (ids: readonly number[]) => void): Promise<void> {
  if (!ids.length) {
    d.status(TEXT.menu.needsParts, 'problem');
    return Promise.resolve();
  }
  const edits = ids.map((id) => (separateEdit(id, 'loose', null) as { edit: api.Edit }).edit);
  return runSeparate(d, edits, (added) => select([...ids, ...added]));
}

/**
 * P's choice `how` on part `part` with pick `elements`: one step, after which `emptied` empties the pick (Blender leaves
 * the separated faces out of the edited mesh) and the status bar says how many parts were made.
 */
export function runSeparatePick(d: JoinSeparateDeps, part: number, how: 'selection' | 'loose', elements: api.MeshElements | null, emptied: () => void): Promise<void> {
  const plan = separateEdit(part, how, elements);
  if ('refused' in plan) {
    d.status(plan.refused, 'problem');
    return Promise.resolve();
  }
  return runSeparate(d, [plan.edit], emptied);
}
