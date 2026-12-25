// SPDX-License-Identifier: MIT
// What the selection is to the Turret menu: the one function the menu (through the state the page sends main,
// view/context-menu.ts), F3 and each turret action's own `available` read, as gear-selection.ts is for gear. The callers
// leave hidden and locked parts and those outside local view out of the ids first.
import * as api from '@drydock-soh/core/api';
import type { TurretSelection } from '../../shared/turret-menu';
import { TEXT } from '../../shared/text';
import type { ActionRegistry, Availability } from '../actions/registry';
import { rowLabel } from '../view/picking';
import { figuresOf, rowOf } from '../view/part-rows';

export interface TurretPick {
  readonly kind: TurretSelection;
  /** The turret: the one selected ('turret', 'turretAdd'). */
  readonly turret: number | null;
  /** 'turretAdd': the selected parts that can be put into it. */
  readonly add: readonly number[];
  /** Why Make Turret can't run, or null when it can. */
  readonly why: string | null;
}

const no = (why: string): TurretPick => ({ kind: 'none', turret: null, add: [], why });

/** Whether part `id` is one a turret can be made of. */
export function isTurretLeaf(d: api.Design, id: number): boolean {
  const p = rowOf(d, id);
  return !!p && (p.typeName === 'Mesh' || p.typeName === 'Hull') && !!p.faces && !!figuresOf(d, [id], ['triangles']).triangles;
}

/** What parts `ids` of `d` are to the Turret menu. */
export function turretSelection(d: api.Design, c: api.Companion, ids: readonly number[]): TurretPick {
  if (ids.length === 0 || ids.some((id) => rowOf(d, id) === null)) return no(TEXT.turret.nothingSelected);
  const turrets = ids.filter((id) => rowOf(d, id)!.type === api.PART_TYPES.Turret);
  const rest = ids.filter((id) => !turrets.includes(id));
  if (turrets.length === 1 && rest.length === 0) return { kind: 'turret', turret: turrets[0]!, add: [], why: TEXT.turret.nothingSelected };
  const bad = rest.find((id) => !isTurretLeaf(d, id));
  if (bad !== undefined) return no(TEXT.turret.notLeaf(rowLabel(rowOf(d, bad)!, c)));
  if (turrets.length === 1) return { kind: 'turretAdd', turret: turrets[0]!, add: rest, why: TEXT.turret.notLeaf(rowLabel(rowOf(d, turrets[0]!)!, c)) };
  if (turrets.length > 1) return no(TEXT.turret.needsTurret);
  return { kind: 'leaves', turret: null, add: [], why: null };
}

export type TurretAction = 'make' | 'edit' | 'takeOut' | 'useAs';

/** Whether turret action `of` can run for selection `s`: true, or why not. */
export function turretAvailable(of: TurretAction, s: TurretPick): Availability {
  if (of === 'make') return s.kind === 'leaves' ? true : (s.why ?? TEXT.turret.nothingSelected);
  if (of === 'useAs') return s.kind === 'turretAdd' ? true : TEXT.turret.needsExtra;
  return s.kind === 'turret' ? true : TEXT.turret.needsTurret;
}

/** What the Turret actions do, for registerTurretActions. */
export interface TurretRuns {
  selection(): TurretPick;
  make(): void;
  edit(): void;
  takeOut(piece: api.TurretShape): void;
  useAs(piece: api.TurretShape): void;
}

/** Registers the Turret menu's actions in object mode, for the page. */
export function registerTurretActions(r: ActionRegistry, o: TurretRuns): () => void {
  const one = (action: Parameters<ActionRegistry['register']>[0], of: TurretAction, run: () => void) =>
    r.register(action, { available: () => turretAvailable(of, o.selection()), run }, 'object');
  const offs = [
    one('turret.make', 'make', () => o.make()),
    one('turret.edit', 'edit', () => o.edit()),
    one('turret.takeOutBase', 'takeOut', () => o.takeOut('base')),
    one('turret.takeOutGun', 'takeOut', () => o.takeOut('gun')),
    one('turret.useAsBase', 'useAs', () => o.useAs('base')),
    one('turret.useAsGun', 'useAs', () => o.useAs('gun')),
  ];
  return () => offs.forEach((off) => off());
}
