// SPDX-License-Identifier: MIT
// The buttons of the shelf that have kinds beside them: Room with Box, Round and the others, Working Place with the helm and the rest. A click on a
// button lists them. shelf.ts draws them and knows none; each job's buttons are in a file of their own (shelf-layout.ts,
// shelf-furnish.ts). What has no kinds, Crew's, is in jobs.ts (SHELF).
import type { InteriorJob } from '../../shared/interior-menu';
import type { InteriorDeps } from './deps';
import { FURNISH_BUTTONS } from './shelf-furnish';
import type { ShelfIcon } from './shelf-icons';
import { LAYOUT_BUTTONS } from './shelf-layout';

export interface ShelfKind {
  /** Its own among the button's. */
  readonly id: string;
  readonly word: string;
  readonly tip?: string;
  readonly icon: ShelfIcon;
  /** Kinds with the same heading stand together under it: Your doors, From the library. */
  readonly under?: string;
  /** Begins it. */
  run(d: InteriorDeps): void;
  /** Whether it is on now: its tool is open. */
  on?(d: InteriorDeps): boolean;
  /** A choice that is on or off by itself, and no tool. */
  readonly stays?: true;
  /** Whether it can begin; else why not. */
  can?(d: InteriorDeps): true | string;
}
export interface ShelfButton {
  readonly id: string;
  readonly word: string;
  readonly tip: string;
  readonly icon: ShelfIcon;
  /** Reads what `kinds` lists, before the list opens. It never rejects: what can't be read isn't listed. */
  ready?(d: InteriorDeps): Promise<void>;
  /** One alone: the button does it, with no list. Asked as the list opens, since the doors of a ship change. */
  kinds(d: InteriorDeps): readonly ShelfKind[];
}

/** By job, from the top down. */
export const BUTTONS: Readonly<Record<InteriorJob, readonly ShelfButton[]>> = { layout: LAYOUT_BUTTONS, furnish: FURNISH_BUTTONS, crew: [] };
