// SPDX-License-Identifier: MIT
// The UV editor's actions: registered for the page's life, so the keys, F3 and the menus reach them by id on every tab
// (actions/registry.ts). uv.editor (Alt+U, and the header's UVs button) opens and closes the editor beside the view, from
// anywhere in the window; the ones that work on the editor's own pick open it when it is closed. U opens the Unwrap menu, in the
// editor and in the view: the methods and its options (unwrap-menu.ts). Ctrl+P packs the editor's islands (pack-menu.ts).
//
// Prior art: Blender's UV editor operators (Pin, Unpin, Stitch, Merge, Align, Snap, Select Linked, the select modes),
// each reached by key, menu and search.
import type { ActionId } from '../../shared/keys';
import type { ActionRegistry } from '../actions/registry';
import type { UvEditor } from './uv-editor';

/** The editor's own actions, each run on its pick (UvEditor.runAction); uv.align too, by its key. */
export const UV_EDITOR_ACTIONS: readonly ActionId[] = [
  'uv.pin', 'uv.unpin', 'uv.stitch', 'uv.weldMenu', 'uv.snapMenu', 'uv.pickIsland', 'uv.modeCorners', 'uv.modeEdges', 'uv.modeIslands', 'uv.flip', 'uv.rotate90', 'uv.pan',
];

/** What the actions reach of the editor's place. */
export interface UvActionHost {
  /** Opens or closes the editor beside the view. */
  toggle(): void;
  /** The editor, opened first where it is closed. */
  open(): UvEditor | null;
  unwrapMenu(at?: readonly [number, number]): void;
  pack(): void;
}

/** Registers the UV editor's actions on `r`, for the page's life; the answer takes them out again. Those that work in the editor open it. */
export function registerUvActions(r: ActionRegistry, o: UvActionHost): () => void {
  const offs = [
    r.register('uv.editor', { whileBusy: true, run: () => o.toggle() }),
    r.register('uv.unwrapMenu', { run: (at) => o.unwrapMenu(at) }),
    r.register('uv.pack', { run: () => o.pack() }),
    // Its key aligns at once (UvEditor.key); from a menu or F3 it opens the menu with every way to align, flip and turn.
    r.register('uv.align', { run: () => o.open()?.openMenu('uv') }),
    ...UV_EDITOR_ACTIONS.map((id) => r.register(id, { run: () => void o.open()?.runAction(id) })),
  ];
  return () => {
    for (const off of offs) off();
  };
}
