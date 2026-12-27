// SPDX-License-Identifier: MIT
// What a row of the card is. The card (card.ts) has them in one order, shows a row's line while it is closed and its element while it is open, and leaves out a row that has
// nothing to say.
import type { RoomListRow } from '../../../shared/interior-protocol';
import type { InteriorDeps } from '../deps';
import type { InteriorChange } from '../state';

/** From the top down. Their headings are TEXT.interior.card.rows, and that of `height` a platform's own (card.ts). */
export const CARD_ROWS = ['what', 'down', 'height', 'light', 'edges', 'joined', 'uses', 'who', 'cost', 'yours'] as const;
export type CardRowId = (typeof CARD_ROWS)[number];

export interface CardRow {
  readonly id: CardRowId;
  readonly element: HTMLElement;
  /** What the row has, in a line; of several picked rooms `room` is the active one, and the line is what they share. Null: there is nothing to say, and the row isn't there. */
  says(room: RoomListRow): string | null;
  /** The state changed. With nothing in it: the row was opened or closed. */
  update(what: ReadonlySet<InteriorChange>): void;
  dispose(): void;
  /** Of Light: bakes as it is set there. */
  readonly baked?: { bake(): Promise<void> };
}
/** How a row is made; card-what.ts to card-yours.ts have one each. `again`: what it says may have changed since. */
export type MakeRow = (d: InteriorDeps, again: () => void) => CardRow;
