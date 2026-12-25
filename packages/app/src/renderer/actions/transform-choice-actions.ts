// SPDX-License-Identifier: MIT
// The pivot.* and orientation.* rows' handlers: each sets the window's Pivot or Orientation choice
// (view/transform-choices.ts). They are view state, so
// they always run, during a move too (whileBusy); a session reads the choice when it starts, so one made mid-move counts
// from the next. The header's Pivot and Orientation menus, F3 and any key the user binds reach them through the registry.
import type * as api from '@drydock-soh/core/api';
import { offered } from '../../shared/detail-tools';
import type { ActionId } from '../../shared/keys';
import type { ActionRegistry } from './registry';
import type { OrientationKind, PivotKind, SnapTo, SnapWith, TransformChoices } from '../view/transform-choices';

/** The Pivot menu's entries, in order: the action each runs and the choice it makes. */
export const PIVOT_ACTIONS = [
  ['pivot.median', 'median'],
  ['pivot.individual', 'individual'],
  ['pivot.cursor', 'cursor'],
  ['pivot.active', 'active'],
] as const satisfies readonly (readonly [`pivot.${PivotKind}`, PivotKind])[];

/** The Orientation menu's entries, in order: the action each runs and the choice it makes. */
export const ORIENTATION_ACTIONS = [
  ['orientation.global', 'global'],
  ['orientation.local', 'local'],
  ['orientation.normal', 'normal'],
] as const satisfies readonly (readonly [`orientation.${OrientationKind}`, OrientationKind])[];

/** The Snap menu's entries, in order: what a move snaps to (several may be on), then Snap With (one). */
export const SNAP_ACTIONS = [
  ['snapping.grid', 'grid'],
  ['snapping.point', 'point'],
  ['snapping.edge', 'edge'],
  ['snapping.face', 'face'],
] as const satisfies readonly (readonly [`snapping.${SnapTo}`, SnapTo])[];
export const SNAP_WITH_ACTIONS = [
  ['snapping.closest', 'closest'],
  ['snapping.pivot', 'pivot'],
] as const satisfies readonly (readonly [`snapping.${SnapWith}`, SnapWith])[];

/** The falloff menu's entries, in order. Choosing one turns proportional editing on. */
export const FALLOFF_ACTIONS = [
  ['proportional.smooth', 'smooth'],
  ['proportional.sphere', 'sphere'],
  ['proportional.root', 'root'],
  ['proportional.sharp', 'sharp'],
  ['proportional.linear', 'linear'],
  ['proportional.constant', 'constant'],
] as const satisfies readonly (readonly [`proportional.${api.FalloffShape}`, api.FalloffShape])[];

/**
 * Registers the snapping.* and proportional.* actions on `choices`, those offered; proportional.menu is the header's
 * (model/transform-header.ts), which has the place it opens at.
 */
function registerDetailChoices(r: ActionRegistry, choices: TransformChoices): (() => void)[] {
  const rows: (() => void)[] = [];
  const add = (id: ActionId, run: () => void, mode?: 'edit'): void => {
    if (offered(id)) rows.push(r.register(id, { run, whileBusy: true }, mode));
  };
  add('snapping.toggle', () => choices.setSnap({ on: !choices.snap.on }));
  for (const [id, to] of SNAP_ACTIONS) add(id, () => choices.toggleSnapTo(to));
  for (const [id, w] of SNAP_WITH_ACTIONS) add(id, () => choices.setSnap({ with: w }));
  add('proportional.toggle', () => choices.setProportional({ on: !choices.proportional.on }), 'edit');
  add('proportional.connected', () => choices.setProportional({ connected: !choices.proportional.connected }), 'edit');
  for (const [id, shape] of FALLOFF_ACTIONS) add(id, () => choices.setProportional({ on: true, shape }), 'edit');
  return rows;
}

/** Registers the pivot.* and orientation.* actions on `choices`; the answer takes them out again. */
export function registerTransformChoiceActions(r: ActionRegistry, choices: TransformChoices): () => void {
  const offs = [
    ...PIVOT_ACTIONS.map(([id, pivot]) => r.register(id, { run: () => choices.set({ pivot }), whileBusy: true })),
    ...ORIENTATION_ACTIONS.map(([id, orientation]) => r.register(id, { run: () => choices.set({ orientation }), whileBusy: true })),
    ...registerDetailChoices(r, choices),
  ];
  return () => offs.forEach((off) => off());
}
