// SPDX-License-Identifier: MIT
// The Gear menu's entries (landing gear that folds): main's Gear menu, after Door in object mode on the Model tab
// (menu.ts), grays each entry by the selection's kind the page sends (ModelMenuState.gear, from
// renderer/model/gear-selection.ts gearSelection), and the page's actions answer F3 from the same function, so the
// menu, F3 and each action agree.
import type { ListedActionId } from './keys';
import { TEXT } from './text';

/**
 * What the selection is to the Gear menu: parts gear can be made of; one gear with nothing out; a gear with something
 * out, or its taken-out parts; those with other Mesh or Hull parts beside them, which can be added ('outAdd'); a gear
 * with nothing out and such parts beside it ('gearAdd'); or none of these.
 */
export type GearSelection = 'none' | 'leaves' | 'gear' | 'gearAdd' | 'out' | 'outAdd';

const KINDS: readonly GearSelection[] = Object.freeze(['none', 'leaves', 'gear', 'gearAdd', 'out', 'outAdd']);

/** Whether `v` is one of the kinds (main checks what a page sends). */
export const isGearSelection = (v: unknown): v is GearSelection => KINDS.includes(v as GearSelection);

/** The Gear menu's entries; each is enabled for the kinds it lists. */
export const GEAR_ENTRIES: readonly { readonly action: ListedActionId; readonly label: string; readonly enabledFor: readonly GearSelection[] }[] = Object.freeze([
  Object.freeze({ action: 'gear.make', label: TEXT.gear.make, enabledFor: Object.freeze(['leaves'] as const) }),
  Object.freeze({ action: 'gear.editMotion', label: TEXT.menu.editMotion, enabledFor: Object.freeze(['gear'] as const) }),
  Object.freeze({ action: 'gear.play', label: TEXT.gear.play, enabledFor: Object.freeze(['gear'] as const) }),
  Object.freeze({ action: 'gear.takeOut', label: TEXT.gear.takeOut, enabledFor: Object.freeze(['gear'] as const) }),
  Object.freeze({ action: 'gear.putBack', label: TEXT.gear.putBack, enabledFor: Object.freeze(['out', 'outAdd'] as const) }),
  Object.freeze({ action: 'gear.addPieces', label: TEXT.gear.addPieces, enabledFor: Object.freeze(['outAdd', 'gearAdd'] as const) }),
  Object.freeze({ action: 'gear.mirror', label: TEXT.gear.mirror, enabledFor: Object.freeze(['gear'] as const) }),
]);
