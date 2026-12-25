// SPDX-License-Identifier: MIT
// The Ship State menu: what happens to the ship in the look "As in game" (view/game-look.ts), and what its alert screens show. It is
// at the pointer from View › Ship State… or a key, and under the header's button beside As in Game. The view's alone: no undo step.
import { ALERTS, isNow, SHIP_STATES, withEntry, type ConditionId, type ShipCondition } from '../../shared/ship-condition';
import { TEXT } from '../../shared/text';
import type { ActionRegistry } from '../actions/registry';
import type { MenuChoice } from '../model/edit-menus';
import { FloatingMenu } from './floating-menu';
import type { ShipScene } from './ship-scene';

/** The menu's entries, how things are marked. */
export function shipStateChoices(c: ShipCondition): MenuChoice<ConditionId>[] {
  const t = TEXT.display.shipState;
  const entry = (id: ConditionId, label: string, separator = false): MenuChoice<ConditionId> => ({ id, label, enabled: true, current: isNow(c, id), ...(separator ? { separator } : {}) });
  return [...SHIP_STATES.map((s) => entry(`state ${s}`, t.states[s])), ...(['off', ...ALERTS] as const).map((a) => entry(`alert ${a}`, t.alerts[a], a === 'off'))];
}

export interface ShipStateDeps {
  readonly scene: Pick<ShipScene, 'display' | 'setDisplay' | 'condition' | 'setCondition'>;
  readonly element: HTMLElement;
  place(at?: readonly [number, number]): readonly [number, number];
  /** The view is to be drawn again, and the worker told. */
  changed(): void;
}

/** Registers view.shipState. It turns the look on first, as its states show in no other. */
export function registerShipState(r: ActionRegistry, d: ShipStateDeps): () => void {
  const menu = new FloatingMenu();
  return r.register('view.shipState', {
    whileBusy: true,
    run: (at) => {
      const { scene } = d;
      if (scene.display.shading !== 'game') {
        scene.setDisplay({ ...scene.display, shading: 'game' });
        d.changed();
      }
      menu.show(d.element, d.place(at), TEXT.display.shipState.title, shipStateChoices(scene.condition), (c) => {
        scene.setCondition(withEntry(scene.condition, c.id));
        d.changed();
      }, { passesGrab: true });
    },
  });
}
