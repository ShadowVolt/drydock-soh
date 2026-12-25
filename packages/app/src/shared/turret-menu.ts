// SPDX-License-Identifier: MIT
// The Turret menu's entries: main's Turret menu, after Gear in object mode on the Model tab (menu.ts), grays each entry
// by the selection's kind the page sends (ModelMenuState.turret, from renderer/model/turret-selection.ts
// turretSelection), and the page's actions answer F3 from the same function.
import type { ListedActionId } from './keys';
import { TEXT } from './text';

/**
 * What the selection is to the Turret menu: Mesh and Hull parts a turret can be made of; one turret; one turret with Mesh
 * or Hull parts beside it, which can be put into it ('turretAdd'); or none of these.
 */
export type TurretSelection = 'none' | 'leaves' | 'turret' | 'turretAdd';

const KINDS: readonly TurretSelection[] = Object.freeze(['none', 'leaves', 'turret', 'turretAdd']);

/** Whether `v` is one of the kinds (main checks what a page sends). */
export const isTurretSelection = (v: unknown): v is TurretSelection => KINDS.includes(v as TurretSelection);

/** The Turret menu's entries; each is enabled for the kinds it lists. */
export const TURRET_ENTRIES: readonly { readonly action: ListedActionId; readonly label: string; readonly enabledFor: readonly TurretSelection[] }[] = Object.freeze([
  Object.freeze({ action: 'turret.make', label: TEXT.turret.make, enabledFor: Object.freeze(['leaves'] as const) }),
  Object.freeze({ action: 'turret.edit', label: TEXT.turret.edit, enabledFor: Object.freeze(['turret'] as const) }),
  Object.freeze({ action: 'turret.takeOutBase', label: TEXT.turret.takeOutBase, enabledFor: Object.freeze(['turret'] as const) }),
  Object.freeze({ action: 'turret.takeOutGun', label: TEXT.turret.takeOutGun, enabledFor: Object.freeze(['turret'] as const) }),
  Object.freeze({ action: 'turret.useAsBase', label: TEXT.turret.useAsBase, enabledFor: Object.freeze(['turretAdd'] as const) }),
  Object.freeze({ action: 'turret.useAsGun', label: TEXT.turret.useAsGun, enabledFor: Object.freeze(['turretAdd'] as const) }),
]);
