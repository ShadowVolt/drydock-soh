// SPDX-License-Identifier: MIT
// Shift+A's "as Mesh (detail)" tick (Systems S2 Task 3): the part type the next shapes are added as. The tick belongs to
// the tab: it is kept here, by the tab's document host, and changes no file. The design remembers the type in its
// companion (setNewPartType), written in the same undo step as the first shape added with it, so undo takes both back
// and reopening the design shows the tick. With no tick the type is the design's remembered one, else the workspace's
// start (shared/add-menu.ts newPartDefault).
import * as api from '@drydock-soh/core/api';
import { newPartDefault } from '../../shared/add-menu';
import type { WorkspaceContext } from '../workspaces';

/** What the choice needs of a tab's host: the companion, and the object that stands for the tab. */
export interface ChoiceHost {
  readonly companion: api.Companion;
}

/** The workspace the Add menu runs in today; the Interior workspace passes its own when it has one. */
export const ADD_WORKSPACE = 'model';

const ticked = new WeakMap<object, api.NewPartType>();
const listeners = new Set<() => void>();

/** Calls `fn` after the tick of any tab changes or is written; answers what stops it. */
export function onNewPartChoice(fn: () => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}

const tell = (): void => {
  for (const fn of [...listeners]) fn();
};

/** The tab whose start counts when none is named: Model's, or Interior's while it has the Add entries (model-workspace.ts hostModelTools). */
let adding: string = ADD_WORKSPACE;
export function addsIn(workspace: string): void {
  adding = workspace;
}

/** The part type the next shape is added as in this tab: the tick, else the design's remembered type, else the workspace's start. */
export function partTypeNow(host: ChoiceHost, workspace: string = adding): api.NewPartType {
  return ticked.get(host) ?? newPartDefault(workspace, host.companion);
}

/** Whether the next shape is added as Mesh: the tick shows it. */
export const asMeshNow = (host: ChoiceHost, workspace: string = adding): boolean => partTypeNow(host, workspace) === 'Mesh';

/**
 * Ticks "as Mesh" (or takes the tick off): the type becomes the other one. Changes no file. A tick back to what the
 * design holds already is no tick at all, so nothing is written for it. Answers the type now.
 */
export function toggleAsMesh(host: ChoiceHost, workspace: string = adding): api.NewPartType {
  const next: api.NewPartType = partTypeNow(host, workspace) === 'Mesh' ? 'Hull' : 'Mesh';
  if (next === newPartDefault(workspace, host.companion)) ticked.delete(host);
  else ticked.set(host, next);
  tell();
  return next;
}

/** The type the tab ticked and the design doesn't hold yet, or null: what the next shape's step writes. */
export const unwrittenType = (host: ChoiceHost): api.NewPartType | null => ticked.get(host) ?? null;

/** The first shape was added with the tick: the design holds it now, so the tab keeps nothing of its own. */
export function wasWritten(host: ChoiceHost): void {
  if (ticked.delete(host)) tell();
}

/** Where a thing stands that is added with no place said yet: Interior knows the picked room and the floor shown. */
let standing: (ctx: WorkspaceContext) => Promise<api.Vec3 | null> = async () => null;
export function thingsStand(where: typeof standing): void {
  standing = where;
}
/** The floor of the picked room, or the floor shown; with neither, the 3D cursor. */
export const standsAt = async (ctx: WorkspaceContext): Promise<api.Vec3> => (await standing(ctx)) ?? ctx.session.host.cursor;
