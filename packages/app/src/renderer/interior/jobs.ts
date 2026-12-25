// SPDX-License-Identifier: MIT
// Where each control of the Interior tab stands, by job: Layout, Furnish, Crew, the switch over the view. This is the one
// list: moving a line here moves the control. What is on show is all that a job decides; every command works in each.
import type { InteriorAction, InteriorJob } from '../../shared/interior-menu';
import type { ShelfIcon } from './shelf-icons';

const FURNISH: readonly InteriorJob[] = ['furnish'];
const CREW: readonly InteriorJob[] = ['crew'];

// ------------------------------------------------------------------ the shelf, on the view's left edge

export interface ShelfItem {
  readonly icon: ShelfIcon;
  readonly action: InteriorAction;
}
/** Under Select to Eraser, which are the shared shelf's: the buttons with no kinds beside them. Those that have some are in shelf-kinds.ts, and a job with any there has none here. */
export const SHELF: Readonly<Record<InteriorJob, readonly ShelfItem[]>> = {
  layout: [],
  furnish: [],
  crew: [{ action: 'interior.layPaths', icon: 'paths' }, { action: 'interior.route', icon: 'route' }],
};

// ------------------------------------------------------------------ the right column, under the running tool's options, the list and the card

export type PanelId = 'form' | 'light' | 'finish' | 'crew';
export interface PanelPlace {
  readonly id: PanelId;
  readonly jobs: readonly InteriorJob[];
  /** Folded until the user opens it. */
  readonly shut?: true;
}
/** Under the list and the card, from the top down. What is picked has its card over them, the same in every job (column/card.ts, things/thing-card.ts). */
export const PANELS: readonly PanelPlace[] = [
  { id: 'form', jobs: ['layout', 'furnish'] }, // of a picked hull part
  { id: 'light', jobs: FURNISH }, // baked onto picked objects; a room's is on its card
  { id: 'finish', jobs: FURNISH, shut: true },
  { id: 'crew', jobs: CREW },
];
export const panelIn = (id: PanelId, job: InteriorJob): boolean => PANELS.find((p) => p.id === id)!.jobs.includes(job);
