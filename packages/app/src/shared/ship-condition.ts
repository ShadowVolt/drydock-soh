// SPDX-License-Identifier: MIT
// What happens to the ship in the look "As in game" (renderer/view/game-look.ts): the state its hull is in, and what its alert
// screens show. The view's own, kept by the window while it is open; never saved and never in the design. Data and pure functions.
import type { Alert, ShipState } from '@drydock-soh/core/api';

export interface ShipCondition {
  readonly state: ShipState;
  /** Null: nobody is aboard, and the screens show what a ship at rest does. Damage puts them on by itself. */
  readonly alert: Alert | null;
}

export const AT_REST: ShipCondition = Object.freeze({ state: 'rest', alert: null });

export const SHIP_STATES: readonly ShipState[] = Object.freeze(['rest', 'flight', 'warp', 'wormhole+', 'wormhole-', 'wormhole0', 'damaged', 'shields']);
export const ALERTS: readonly Alert[] = Object.freeze(['green', 'yellow', 'red']);

/** The share of the hull that is lost: half, in the state that shows damage (rust: hull_states.rs DAMAGED). */
export const lostIn = (c: ShipCondition): number => (c.state === 'damaged' ? 0.5 : 0);

/** Whether the screens show what they do with somebody aboard. */
export const screensLive = (c: ShipCondition): boolean => c.alert !== null || lostIn(c) > 0;

/** An entry of the Ship State menu: a state, or what the alert screens show ('off': nobody aboard). */
export type ConditionId = `state ${ShipState}` | `alert ${Alert | 'off'}`;

/** `c` with entry `id` taken. */
export function withEntry(c: ShipCondition, id: ConditionId): ShipCondition {
  const [kind, value] = id.split(' ') as ['state' | 'alert', string];
  return kind === 'state' ? { ...c, state: value as ShipState } : { ...c, alert: value === 'off' ? null : (value as Alert) };
}
/** Whether entry `id` is how things are. */
export const isNow = (c: ShipCondition, id: ConditionId): boolean => {
  const next = withEntry(c, id);
  return next.state === c.state && next.alert === c.alert;
};
