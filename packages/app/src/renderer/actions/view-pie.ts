// SPDX-License-Identifier: MIT
// The View pie in the registry (`, or View › View Pie…): the named views, ortho and Frame Selected round the pointer,
// in object mode and in edit mode, where 1 and 3 pick points and faces and a keyboard without a numpad has no other key
// for Front and Right. Each entry runs its view action by id, grayed with its reason when that action can't run.
//
// Prior art: Blender's View pie (the key left of 1): Left, Right, Bottom, Top, Front, Back, Camera and View Selected,
// in its W, E, S, N, NW, NE, SW, SE order. Drydock has no camera object, so the perspective switch takes its place.
import type { ActionId } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { MenuChoice } from '../model/edit-menus';
import type { ActionRegistry } from './registry';

type Mode = 'object' | 'edit';
type Px = readonly [number, number];

/** The pie's entries in Blender's order: W, E, S, N, NW, NE, SW, SE, and the first-person view under them. */
export const VIEW_PIE = ['view.left', 'view.right', 'view.bottom', 'view.top', 'view.front', 'view.back', 'view.ortho', 'view.frameSelected', 'view.walk'] as const satisfies readonly ActionId[];

const LABELS: Readonly<Record<(typeof VIEW_PIE)[number], string>> = {
  'view.left': TEXT.menu.left,
  'view.right': TEXT.menu.right,
  'view.bottom': TEXT.menu.bottom,
  'view.top': TEXT.menu.top,
  'view.front': TEXT.menu.front,
  'view.back': TEXT.menu.back,
  'view.ortho': TEXT.menu.toOrtho,
  'view.frameSelected': TEXT.menu.frameSelected,
  'view.walk': TEXT.menu.walk,
};

/** The pie's entries in `mode`: each on as its action's own check says, grayed with the reason when it isn't. The projection entry names the mode it switches to: Perspective while `ortho`, Orthographic otherwise. */
export function viewPieChoices(r: ActionRegistry, mode: Mode, ortho: boolean): MenuChoice<ActionId>[] {
  return VIEW_PIE.map((id) => {
    const can = r.available(id, mode) ?? true;
    return { id, label: id === 'view.ortho' && ortho ? TEXT.menu.toPerspective : LABELS[id], enabled: can === true, ...(can !== true ? { why: can } : {}) };
  });
}

export interface ViewPieDeps {
  /** Whether the viewport is orthographic now, read each time the pie opens. */
  ortho(): boolean;
  /** Opens the pie at `at` (the pointer when left out); a chosen entry runs its action in `mode`. */
  open(at: Px | undefined, title: string, choices: readonly MenuChoice<ActionId>[], mode: Mode): void;
}

/** Registers view.pie in both modes. The answer takes it out again. */
export function registerViewPie(r: ActionRegistry, d: ViewPieDeps): () => void {
  const offs = (['object', 'edit'] as const).map((mode) => r.register('view.pie', { run: (at) => d.open(at, TEXT.menu.view, viewPieChoices(r, mode, d.ortho()), mode) }, mode));
  return () => {
    for (const off of offs.splice(0)) off();
  };
}
