// SPDX-License-Identifier: MIT
// Options, at the end of the row over the view in edit mode: Correct UVs and Show Triangles as two entries of one menu, so
// the row stays on one line with everything else in it. The menu stays open while its entries are turned, and each runs its
// action, so the keys, F3 and this do one thing.
import { TEXT } from '../../shared/text';
import { icon } from '../icons';
import { FloatingMenu } from '../view/floating-menu';
import type { WorkspaceContext } from '../workspaces';

type OptionsContext = Pick<WorkspaceContext, 'actions'> & { view: Pick<WorkspaceContext['view'], 'element' | 'mode'> & { edit: Pick<WorkspaceContext['view']['edit'], 'correctUvs' | 'showTriangles'> } };

/** The Options button. `correctUvs` says whether the showing tab has Correct UVs (frame-tabs.ts). */
export function editOptions(ctx: OptionsContext, correctUvs: () => boolean, menu: Pick<FloatingMenu, 'show'> = new FloatingMenu()): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.dataset.choice = 'edit-options';
  b.dataset.passesGrab = '';
  b.title = TEXT.frame.editOptionsTip;
  b.setAttribute('aria-haspopup', 'menu');
  b.append(document.createTextNode(TEXT.frame.editOptions), icon('chevron-down'));
  const open = (): void => {
    const v = ctx.view.element.getBoundingClientRect();
    const r = b.getBoundingClientRect();
    const edit = ctx.view.edit;
    const entries = [
      ...(correctUvs() ? [{ id: 'mesh.correctUvs' as const, label: TEXT.model.correctUvs, tip: TEXT.model.correctUvsTip, current: edit.correctUvs, enabled: true }] : []),
      { id: 'mesh.showTriangles' as const, label: TEXT.model.showTriangles, tip: TEXT.model.showTrianglesTip, current: edit.showTriangles, enabled: true },
    ];
    menu.show(ctx.view.element, [r.right - v.left, 0], TEXT.frame.editOptions, entries, (c) => {
      if (ctx.actions.run(c.id, ctx.view.mode)) open();
    }, { passesGrab: true });
  };
  // The keys stay with the view: the button never takes the focus.
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', open);
  return b;
}
