// SPDX-License-Identifier: MIT
// The Door menu's entries (door builder plan, Task 11): main's Door menu, after Add in object mode on the Model tab
// (menu.ts), grays each entry by the selection's kind the page sends (ModelMenuState.door, from
// renderer/model/door-selection.ts doorSelection), and the page's actions answer F3 from the same function, so the
// menu, F3 and each action agree. Each entry's label is its action's TEXT.actions label, Edit Motion… with the … of a
// menu item that opens a panel (TEXT.menu.editMotion).
import type { ListedActionId } from './keys';
import { TEXT } from './text';

/** What the selection is to the Door menu: leaf parts a door can be made of, one door, one lift door, or none of these. */
export type DoorSelection = 'none' | 'leaves' | 'door' | 'liftDoor';

const KINDS: readonly DoorSelection[] = Object.freeze(['none', 'leaves', 'door', 'liftDoor']);

/** Whether `v` is one of the four kinds (main checks what a page sends). */
export const isDoorSelection = (v: unknown): v is DoorSelection => KINDS.includes(v as DoorSelection);

/** The Door menu's entries; each is enabled for the kinds it lists. Edit Motion… isn't for a lift's door: lifts have their own tool. */
export const DOOR_ENTRIES: readonly { readonly action: ListedActionId; readonly label: string; readonly enabledFor: readonly DoorSelection[] }[] = Object.freeze([
  Object.freeze({ action: 'door.make', label: TEXT.actions['door.make'], enabledFor: Object.freeze(['leaves'] as const) }),
  Object.freeze({ action: 'door.editMotion', label: TEXT.menu.editMotion, enabledFor: Object.freeze(['door'] as const) }),
  Object.freeze({ action: 'door.play', label: TEXT.actions['door.play'], enabledFor: Object.freeze(['door', 'liftDoor'] as const) }),
]);
