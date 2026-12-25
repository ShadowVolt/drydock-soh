// SPDX-License-Identifier: MIT
// The page's own actions in the registry: File (Import… and Export… open their panels in the Model tab), Edit's undo, redo and
// Search… (F3), Help's key list, and Settings › Preferences… (asked of main). Main does New (a new tab), Open in New
// Window, Close Tab, Next and Previous Tab and Connect Claude Code itself (MAIN_ACTIONS): the page's handler asks main
// for them, so a key, F3 or a rebinding runs them as the menu does.
import { MAIN_ACTIONS, type MainAction } from '../../shared/ipc';
import { actionOn } from '../../shared/switches';
import { TEXT } from '../../shared/text';
import type { ActionRegistry } from './registry';

/** What the page lends its actions: the session's File and Edit commands, the key list, and the report of a failure. */
export interface AppActionDeps {
  open(): Promise<unknown>;
  openFolder(): Promise<unknown>;
  save(): Promise<unknown>;
  saveAs(): Promise<unknown>;
  undo(): Promise<unknown>;
  redo(): Promise<unknown>;
  /** Shows or hides the F1 list. */
  toggleKeys(): void;
  /** A failure of something the user started (a save, an open) is said in the status bar. */
  report(p: Promise<unknown>): void;
  /** Asks main to do one of its own actions for this tab (DrydockBridge.mainAction). */
  mainAction(a: MainAction): void;
  /** Asks main for the Preferences window (DrydockBridge.openPreferences). */
  openPreferences(): void;
  /** Opens F3's search box (view/search-box.ts). */
  openSearch(): void;
  /** File › Import…: the model file's dialog, then its panel (model-workspace.ts importModel). */
  importModel(): void;
  /** File › Export…: its panel (model-workspace.ts exportModel). */
  exportModel(): void;
  /** File › Ship Properties: the Ship section of the Systems tab, from any tab. */
  shipProperties(): void;
  /** File › Finalize…: Finalize in the Launch column, from any tab. */
  finalize(): void;
  /** File › Save to Library…: Finalize at its library step, which runs first when the design changed. */
  saveToLibrary(): void;
  /** File › Bring Back Drydock's Notes…: the list of the copies on this PC, from any tab. */
  bringBackNotes(): void;
}

/**
 * Edit › Undo and Redo. Both wait for the edits the tab asked for and has not made (`beforeUndo`: the layers list queues
 * them behind a long commit): an undo takes back the newest, and a redo pressed after an undo that waits comes after it.
 */
export function undoAndRedo(d: { host(): { undo(): Promise<unknown>; redo(): Promise<unknown> }; beforeUndo(): Promise<void> | undefined }): Pick<AppActionDeps, 'undo' | 'redo'> {
  return {
    undo: async () => {
      await d.beforeUndo();
      return d.host().undo();
    },
    redo: async () => {
      await d.beforeUndo();
      return d.host().redo();
    },
  };
}

/** Registers the page's File, Edit and Help actions. The answer takes them out again. */
export function registerAppActions(r: ActionRegistry, d: AppActionDeps): () => void {
  const offs = [
    r.register('file.open', { run: () => d.report(d.open()) }),
    r.register('file.openFolder', { run: () => d.report(d.openFolder()) }),
    r.register('file.import', { run: () => d.importModel() }),
    r.register('file.export', { run: () => d.exportModel() }),
    r.register('file.save', { run: () => d.report(d.save()) }),
    r.register('file.saveAs', { run: () => d.report(d.saveAs()) }),
    r.register('file.shipProperties', { run: () => d.shipProperties() }),
    r.register('file.finalize', { run: () => d.finalize() }),
    r.register('file.saveToLibrary', { run: () => d.saveToLibrary() }),
    r.register('file.bringBackNotes', { run: () => d.bringBackNotes() }),
    r.register('edit.undo', { run: () => d.report(d.undo()) }),
    r.register('edit.redo', { run: () => d.report(d.redo()) }),
    r.register('help.keys', { run: () => d.toggleKeys() }),
    r.register('app.preferences', { run: () => d.openPreferences() }),
    r.register('search.menu', { run: () => d.openSearch() }),
    // Main's own: asked of main. Main takes their presses with Ctrl, Alt or Cmd and the function keys first; a plain key
    // bound to one comes here, outside a text field (menu.ts keyForMain).
    ...MAIN_ACTIONS.filter(actionOn).map((a) => r.register(a, { run: () => d.mainAction(a) })),
  ];
  return () => offs.forEach((off) => off());
}
