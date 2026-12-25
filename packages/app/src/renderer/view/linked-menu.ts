// SPDX-License-Identifier: MIT
// Select Linked's menu (moved out of view-pane.ts).
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { linkedChoices, linkedSelection } from '../model/edit-menus';
import type { ViewContext } from '../workspaces';
import type { FloatingMenu } from './floating-menu';
import type { ShownParts } from './part-flags';

/** What the view lends the menu. */
export interface LinkedMenuParts {
  readonly menu: FloatingMenu;
  readonly ctx: ViewContext;
  readonly shown: ShownParts;
}

/**
 * Select Linked at the pointer: Material (every slot the active part shows), then each slot by its palette name.
 * The choice replaces the selection, keeps the active part active and says how many parts share it. No undo step.
 * `view` is read again at the choice: a step may have changed its design while the menu was open.
 */
export function showLinkedMenu(view: { readonly element: HTMLElement; readonly host: DocumentHost }, { menu, ctx, shown }: LinkedMenuParts, px: [number, number]): void {
  const sel = ctx.selection;
  const active = sel.active;
  const d = view.host.design;
  menu.show(view.element, px, TEXT.edit.linkedTitle, linkedChoices(d, active, shown.unpickable(), shown.clearHull()), (c) => {
    if (active === null || view.host.design !== d) return;
    const next = linkedSelection(c.parts, active);
    sel.set(shown.withAlong(next));
    ctx.status(TEXT.model.linkedByMaterial(next.length, c.unseen?.filter((id) => !sel.ids.includes(id)).length));
  });
}
