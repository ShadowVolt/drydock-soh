// SPDX-License-Identifier: MIT
// What the selection is to the Door menu (door builder plan, Task 11): the one function the Door menu (through the
// state the page sends main, view/context-menu.ts), F3 and each door action's own `available` read, so all three agree
// on whether an action can run now and say why not in the same words. The callers leave hidden and locked parts and
// those outside local view out of the ids first (view/part-flags.ts), as every selection-based action does.
//
// Prior art: Blender's operator poll, one function the menu entry, F3 and the key all ask.
import * as api from '@drydock-soh/core/api';
import type { DoorSelection } from '../../shared/door-menu';
import { TEXT } from '../../shared/text';
import type { ActionRegistry, Availability } from '../actions/registry';
import { rowLabel } from '../view/picking';
import { figuresOf, rowOf, type PartRow } from '../view/part-rows';
import { noAnswer } from '../core-log';

/** The access of a lift's door: Lift 2, Hull Lift 3 (AuScDoor::DOOR_ACCESS, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.h:4482-4492). */
const LIFT_ACCESS: readonly unknown[] = [2, 3];

/**
 * What parts `ids` of `d` are to the Door menu: 'leaves' when every one is a Mesh or Hull part with faces, none a linked
 * copy or with live symmetry on (as core's makeDoor refuses them); 'door' or 'liftDoor' when it is one door (a lift's,
 * by its access); else 'none'. `why` is why Door › Make Door from Selection can't run, in TEXT.door's words naming the
 * part, or null when it can.
 */
export function doorSelection(d: api.Design, c: api.Companion, ids: readonly number[]): { kind: DoorSelection; why: string | null } {
  if (ids.length === 0) return { kind: 'none', why: TEXT.door.nothingSelected };
  const parts = ids.map((id) => rowOf(d, id));
  if (parts.some((p) => p === null)) return { kind: 'none', why: TEXT.door.nothingSelected };
  const label = (p: PartRow): string => rowLabel(p, c);
  const isDoor = (p: PartRow): boolean => p.typeName === 'Door';
  if (parts.length === 1 && isDoor(parts[0]!)) {
    let access: unknown = null;
    try {
      access = api.readSettings(api.getPart(d, ids[0]!)!).door_access;
    } catch (err) {
      // A door whose settings can't be read is a door all the same; Edit Motion says what is wrong with it.
      noAnswer("a door's access", err);
    }
    return LIFT_ACCESS.includes(access) ? { kind: 'liftDoor', why: TEXT.door.isLiftDoor } : { kind: 'door', why: TEXT.door.isDoor };
  }
  const door = parts.find((p) => isDoor(p!));
  if (door) return { kind: 'none', why: TEXT.door.doorAmong(label(door)) };
  const linked = new Set(Object.values(c.links ?? {}).flatMap((g) => g.parts.map((p) => p.id)));
  for (const p of parts as PartRow[]) {
    if ((p.typeName !== 'Mesh' && p.typeName !== 'Hull') || !p.faces || !figuresOf(d, [p.id], ['triangles']).triangles) return { kind: 'none', why: TEXT.door.notLeaf(label(p)) };
    if (linked.has(p.id)) return { kind: 'none', why: TEXT.door.linked(label(p)) };
    if (Object.hasOwn(c.symmetry ?? {}, String(p.id))) return { kind: 'none', why: TEXT.door.symmetry(label(p)) };
  }
  return { kind: 'leaves', why: null };
}

/** Whether Door › Make Door from Selection can run for a selection of this kind: true, or why not. */
export function doorMakeAvailable(s: { kind: DoorSelection; why: string | null }): Availability {
  return s.kind === 'leaves' ? true : (s.why ?? TEXT.door.nothingSelected);
}

/** Whether Door › Play Door can run for a selection of this kind: one door, a lift's door too (it previews; it isn't rebuilt). */
export function doorPlayAvailable(s: { kind: DoorSelection }): Availability {
  return s.kind === 'door' || s.kind === 'liftDoor' ? true : TEXT.door.playNeedsDoor;
}

/** Whether Door › Edit Motion… can run for a selection of this kind: one door, not a lift's (lifts have their own tool). */
export function doorEditAvailable(s: { kind: DoorSelection }): Availability {
  return s.kind === 'door' ? true : s.kind === 'liftDoor' ? TEXT.door.isLiftDoor : TEXT.door.editNeedsDoor;
}

/**
 * Registers the Door menu's actions in object mode, for the page: door.make runs `make` and can run when `selection()`
 * says 'leaves'; door.editMotion runs `editMotion` when it says 'door'; door.play runs `play` (Play, or Stop while
 * playing) when it says 'door' or 'liftDoor'. They work on every tab. The
 * answer takes them out again.
 */
export function registerDoorActions(
  r: ActionRegistry,
  o: { selection(): { kind: DoorSelection; why: string | null }; make(): void; editMotion(): void; play(): void },
): () => void {
  const offs = [
    r.register('door.make', { available: () => doorMakeAvailable(o.selection()), run: () => o.make() }, 'object'),
    r.register('door.editMotion', { available: () => doorEditAvailable(o.selection()), run: () => o.editMotion() }, 'object'),
    r.register('door.play', { available: () => doorPlayAvailable(o.selection()), run: () => o.play() }, 'object'),
  ];
  return () => offs.forEach((off) => off());
}
