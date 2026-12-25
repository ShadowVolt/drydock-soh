// SPDX-License-Identifier: MIT
// Edit mode's actions in the registry, each for edit mode only: the select modes, the pick's Select All, None, Invert
// and Similar, framing the pick, Correct UVs, Mesh › Show/Hide (H, Shift+H, Alt+H), Mesh › Extrude (E, edge-extrude.ts),
// and the keys of the everyday hull tools, which open their tool as
// hull.<op> does (registered with the Object and Mesh menus, view/context-menu.ts). Merge and Delete are the Mesh
// menu's, registered there. Each body is what edit mode's own key switch did before (edit-mode.ts).
import type * as api from '@drydock-soh/core/api';
import { HULL_TOOL_KEYS, type ActionId } from '../../shared/keys';
import { offered } from '../../shared/detail-tools';
import { TEXT } from '../../shared/text';
import type { ActionRegistry, Availability } from '../actions/registry';
import type { StatusFn } from '../status-message';
import { BODY_ACTIONS, bodyAct, type BodyAction } from './body/body-card';
import { extrudable, type Extruded } from './edge-extrude';
import type { EditMode } from './edit-mode';
import { SHADING, type ShadingAction } from './element-transform';

/** What Extrude needs of the view: to start the extrude of `what` of the pick, and the status bar. */
export interface ExtrudeView {
  extrude(what: Extruded): void;
  /** Starts a slide of the pick (points or edges). */
  slide?(): void;
  status: StatusFn;
  /** The ship, for the acts that go by what the pick is now (body/body-card.ts). */
  host?(): { readonly design: api.Design; readonly companion: api.Companion };
}

/**
 * Registers edit mode's actions; `view` starts Extrude's session (none: E does nothing, as in tests that
 * need only the registrations). The answer takes them out again.
 */
export function registerEditActions(r: ActionRegistry, edit: EditMode, view?: ExtrudeView): () => void {
  const offs: (() => void)[] = [];
  /** Registers `run` for `id` in edit mode: a run counts as the user acting. */
  const add = (id: ActionId, run: () => void, available?: () => true | string, repeatable?: true): void => {
    offs.push(
      r.register(
        id,
        {
          ...(available ? { available } : {}),
          ...(repeatable ? { repeatable } : {}),
          run: () => {
            run();
            edit.userActed();
          },
        },
        'edit',
      ),
    );
  };
  add('select.points', () => edit.setMode('points'));
  add('select.edges', () => edit.setMode('edges'));
  add('select.faces', () => edit.setMode('faces'));
  add('select.all', () => edit.selection?.all());
  add('select.none', () => edit.selection?.none());
  add('select.invert', () => edit.selection?.invert());
  add('select.similar', () => edit.openSimilar());
  // Select More and Less need a pick to grow or shrink; the Mesh menu grays them by the same rule.
  const picked = (): true | string => (edit.selection?.picked.length ? true : TEXT.edit.nothingPicked);
  add('select.more', () => edit.selection?.grow(), picked);
  add('select.less', () => edit.selection?.shrink(), picked);
  // With nothing picked the part itself is framed, as in object mode.
  add('view.frameSelected', () => {
    if (edit.selection?.picked.length) edit.frameOnPicked();
    else r.run('view.frameSelected', 'object');
  });
  add('mesh.correctUvs', () => edit.setCorrectUvs(!edit.correctUvs));
  add('mesh.hide', () => edit.hide(), () => (edit.selection?.picked.length ? true : TEXT.edit.nothingPicked), true);
  for (const a of Object.keys(SHADING) as ShadingAction[]) add(a, () => edit.shade(a), picked, true);
  // What the picked points, lines and areas are (body/body-card.ts).
  for (const a of Object.keys(BODY_ACTIONS) as BodyAction[]) add(a, () => bodyAct(edit, a, view), picked, true);
  if (offered('mesh.slide')) add('mesh.slide', () => (edit.selection?.mode === 'faces' ? view?.status(TEXT.slide.faces, 'problem') : view?.slide?.()), picked);
  add('mesh.hideUnpicked', () => edit.hide(true));
  add('mesh.showHidden', () => edit.showHidden());
  // E: with something picked, as the Mesh menu grays it (one rule for the app menu, the right-click
  // menu and F3). Points with no edge between them say so when run.
  const canExtrude = (): Availability => {
    return edit.selection?.picked.length ? true : TEXT.edit.nothingPicked;
  };
  add(
    'mesh.extrude',
    () => {
      const s = edit.selection;
      if (!s) return;
      const what = extrudable({ mode: s.mode, picked: s.picked, topology: s.topology });
      if ('refused' in what) view?.status(what.refused, 'problem');
      else view?.extrude(what);
    },
    canExtrude,
  );
  for (const [op, a] of Object.entries(HULL_TOOL_KEYS) as [string, ActionId][]) {
    if (!offered(a)) continue;
    const hull = `hull.${op}` as ActionId;
    offs.push(r.register(a, { available: () => r.available(hull, 'edit') ?? true, run: () => void r.run(hull, 'edit') }, 'edit'));
  }
  return () => offs.forEach((off) => off());
}
