// SPDX-License-Identifier: MIT
// What the selection is to the Gear menu: the one function the menu (through the state the page sends main,
// view/context-menu.ts), F3 and each gear action's own `available` read, so all of them agree on whether an action can
// run now and say why not in the same words. The callers leave hidden and locked parts and those outside local view out
// of the ids first (view/part-flags.ts), as every selection-based action does. A gear whose pieces are out is drawn
// nowhere, so its taken-out parts stand for it.
//
// Prior art: Blender's operator poll, one function the menu entry, F3 and the key all ask.
import * as api from '@drydock-soh/core/api';
import type { GearSelection } from '../../shared/gear-menu';
import { TEXT } from '../../shared/text';
import type { ActionRegistry, Availability } from '../actions/registry';
import { rowLabel } from '../view/picking';
import { figuresOf, rowOf } from '../view/part-rows';

export type GearPick = {
  readonly kind: GearSelection;
  /** The gear: the one selected ('gear', 'gearAdd'), or the one with something out ('out', 'outAdd'). */
  readonly gear: number | null;
  /** 'outAdd' and 'gearAdd': the selected parts that would become new pieces. */
  readonly add: readonly number[];
  /** Why Make Landing Gear can't run, or null when it can. */
  readonly why: string | null;
};

const no = (why: string): GearPick => ({ kind: 'none', gear: null, add: [], why });

/** The gear whose record lists part `id` as taken out, by part. */
export function takenOut(c: api.Companion): ReadonlyMap<number, number> {
  const m = new Map<number, number>();
  for (const [gear, f] of Object.entries(c.folding ?? {})) for (const o of f.out ?? []) m.set(o.part, Number(gear));
  return m;
}

/** Whether something of gear `id` is out. */
export const hasOut = (c: api.Companion, id: number): boolean => (c.folding?.[String(id)]?.out?.length ?? 0) > 0;

/** What parts `ids` of `d` are to the Gear menu. */
export function gearSelection(d: api.Design, c: api.Companion, ids: readonly number[]): GearPick {
  if (ids.length === 0 || ids.some((id) => rowOf(d, id) === null)) return no(TEXT.gear.nothingSelected);
  const out = takenOut(c);
  const gears = new Set<number>();
  for (const id of ids) {
    const owner = out.get(id) ?? (hasOut(c, id) ? id : undefined);
    if (owner !== undefined) gears.add(owner);
  }
  const leaf = (id: number): boolean => {
    const p = rowOf(d, id)!;
    return (p.typeName === 'Mesh' || p.typeName === 'Hull') && !!p.faces && !!figuresOf(d, [id], ['triangles']).triangles;
  };
  if (gears.size > 0) {
    if (gears.size > 1) return no(TEXT.gear.gearIsOut);
    const gear = [...gears][0]!;
    const add = ids.filter((id) => id !== gear && !out.has(id));
    if (!add.every(leaf)) return no(TEXT.gear.gearIsOut);
    // Core takes no new pieces while a step is out.
    if (add.length && (c.folding?.[String(gear)]?.out ?? []).some((o) => 'step' in o)) return { kind: 'out', gear, add: [], why: TEXT.gear.gearIsOut };
    return { kind: add.length ? 'outAdd' : 'out', gear, add, why: TEXT.gear.gearIsOut };
  }
  if (ids.length === 1 && rowOf(d, ids[0]!)!.type === api.PART_TYPES.LandingGear) return { kind: 'gear', gear: ids[0]!, add: [], why: TEXT.gear.nothingSelected };
  const gearsPicked = ids.filter((id) => rowOf(d, id)!.type === api.PART_TYPES.LandingGear);
  const beside = ids.filter((id) => !gearsPicked.includes(id));
  if (gearsPicked.length === 1 && beside.every(leaf)) return { kind: 'gearAdd', gear: gearsPicked[0]!, add: beside, why: TEXT.gear.notLeaf(rowLabel(rowOf(d, gearsPicked[0]!)!, c)) };
  const bad = ids.find((id) => !leaf(id));
  if (bad !== undefined) return no(TEXT.gear.notLeaf(rowLabel(rowOf(d, bad)!, c)));
  return { kind: 'leaves', gear: null, add: [], why: null };
}

/** Whether gear action `of` can run for selection `s`: true, or why not. */
export function gearAvailable(of: 'make' | 'edit' | 'play' | 'takeOut' | 'putBack' | 'addPieces' | 'mirror', s: GearPick): Availability {
  switch (of) {
    case 'make':
      return s.kind === 'leaves' ? true : (s.why ?? TEXT.gear.nothingSelected);
    case 'putBack':
      return s.kind === 'out' || s.kind === 'outAdd' ? true : TEXT.gear.needsOut;
    case 'addPieces':
      return s.kind === 'outAdd' || s.kind === 'gearAdd' ? true : TEXT.gear.needsExtra;
    default:
      return s.kind === 'gear' ? true : s.kind === 'out' || s.kind === 'outAdd' ? TEXT.gear.gearIsOut : TEXT.gear.needsGear;
  }
}

/** What the Gear actions do, for registerGearActions. */
export interface GearRuns {
  selection(): GearPick;
  make(): void;
  editMotion(): void;
  play(): void;
  takeOut(): void;
  putBack(): void;
  addPieces(): void;
  mirror(): void;
}

/** Registers the Gear menu's actions in object mode, for the page. */
export function registerGearActions(r: ActionRegistry, o: GearRuns): () => void {
  const one = (action: Parameters<ActionRegistry['register']>[0], of: Parameters<typeof gearAvailable>[0], run: () => void) =>
    r.register(action, { available: () => gearAvailable(of, o.selection()), run }, 'object');
  const offs = [
    one('gear.make', 'make', () => o.make()),
    one('gear.editMotion', 'edit', () => o.editMotion()),
    one('gear.play', 'play', () => o.play()),
    one('gear.takeOut', 'takeOut', () => o.takeOut()),
    one('gear.putBack', 'putBack', () => o.putBack()),
    one('gear.addPieces', 'addPieces', () => o.addPieces()),
    one('gear.mirror', 'mirror', () => o.mirror()),
  ];
  return () => offs.forEach((off) => off());
}
