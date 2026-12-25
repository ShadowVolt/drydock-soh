// SPDX-License-Identifier: MIT
import * as api from '@drydock-soh/core/api';
import { ActionRegistry } from '../../src/renderer/actions/registry';
import { registerAppActions } from '../../src/renderer/actions/app-actions';
import { registerViewActions } from '../../src/renderer/actions/view-actions';
import { registerEditActions } from '../../src/renderer/model/edit-actions';
import { registerCursorActions } from '../../src/renderer/actions/cursor-actions';
import { registerViewPie } from '../../src/renderer/actions/view-pie';
import { registerTransformChoiceActions } from '../../src/renderer/actions/transform-choice-actions';
import { registerClipActions } from '../../src/renderer/actions/clip-actions';
import { registerRepeatActions } from '../../src/renderer/actions/repeat';
import { registerImageActions } from '../../src/renderer/actions/image-actions';
import { registerHistoryList } from '../../src/renderer/view/history-list';
import { TransformChoices } from '../../src/renderer/view/transform-choices';
import { registerAddActions, registerAddMenu, registerToolCancel } from '../../src/renderer/model/model-workspace';
import { ModelMenus } from '../../src/renderer/view/context-menu';
import { KEYMAP } from '../../src/shared/keys';
import { TEXT } from '../../src/shared/text';
import { registerDoorActions } from '../../src/renderer/model/door-selection';
import { registerGroupActions } from '../../src/renderer/actions/group-actions';
import type { ModelMenuState } from '../../src/shared/model-menus';

/** The design the menus read: no parts, so the selection is no door's (the Door menu's own cases are keys.test's). */
const EMPTY = api.newDesign('spacecraft', 'Registry');

/** A registry with every module's actions, as the page has them in the Model tab, over a state the test sets. */
export function registryFor(s: ModelMenuState): ActionRegistry {
  const r = new ActionRegistry({ status: () => undefined, busy: () => false });
  registerAppActions(r, { canImport: () => true, canExport: () => true } as never);
  registerViewActions(r, { loftOpens: true, loftOpen: false, selection: { get ids() { return Array.from({ length: s.parts }, (_, i) => i + 1); } }, shown: { localIds: null } } as never);
  registerEditActions(r, {} as never);
  new ModelMenus({
    element: {} as HTMLElement,
    edit: {
      get on() {
        return s.mode === 'edit';
      },
      get selection() {
        return { picked: Array.from({ length: s.picked }, (_, i) => i) };
      },
    } as never,
    host: () => ({ design: EMPTY, companion: api.EMPTY_COMPANION }) as never,
    selection: {
      get ids() {
        return Array.from({ length: s.parts }, (_, i) => i + 1);
      },
    } as never,
    status: () => undefined,
    menuPx: () => [0, 0],
    send: () => undefined,
    keymap: () => KEYMAP,
  }).register(r);
  // Object › Group, Ungroup and Panel Lines, over a design with no parts.
  registerGroupActions(r, {
    host: () => ({ design: EMPTY, companion: api.EMPTY_COMPANION }) as never,
    selection: {
      get ids() {
        return Array.from({ length: s.parts }, (_, i) => i + 1);
      },
    } as never,
    things: { hullsUnder: () => [], linesTouching: () => [], off: () => new Set<number>() } as never,
    element: {} as HTMLElement,
    place: () => [0, 0],
    status: () => undefined,
    acted: () => undefined,
  });
  registerAddMenu(r, () => undefined);
  registerToolCancel(r, {} as never, () => false, () => false);
  // Add's entries.
  registerAddActions(r, () => undefined);
  // The Door menu's actions, in the Model tab, over the selection's kind the state gives (none when left out).
  registerDoorActions(r, { selection: () => ({ kind: s.door ?? 'none', why: s.door === 'leaves' ? null : TEXT.door.nothingSelected }), make: () => undefined, editMotion: () => undefined, play: () => undefined });
  // The 3D cursor's actions: Cursor to Selected and Selection to Cursor need a part selected (object) or a pick (edit).
  registerCursorActions(r, { selected: (mode: 'object' | 'edit') => (mode === 'object' ? s.parts : s.picked) } as never);
  // The View pie (`): opens round the pointer, always.
  registerViewPie(r, { ortho: () => false, open: () => undefined });
  // The header's Pivot choices: view state, always available.
  registerTransformChoiceActions(r, new TransformChoices());
  // Copy and Paste: Copy needs a part selected.
  registerClipActions(r, { selected: () => Array.from({ length: s.parts }, (_, i) => i + 1), hasClip: () => true } as never);
  // Edit › Repeat Last: always available; when run it says what it can't repeat.
  registerRepeatActions(r, {} as never);
  // View › Save View as Image: available where the view can be drawn.
  registerImageActions(r, { viewport: { webgl: true, cssSize: [1, 1] } } as never);
  // Edit › Undo History: grayed until the design has a step to undo or redo; here it has one.
  registerHistoryList(r, { show: async () => undefined }, () => ({ undoLabel: 'Move', redoLabel: null }));
  return r;
}
