// SPDX-License-Identifier: MIT
// The Add menu's entries, as Blender's Add menu in object mode: the shapes, then Loft, Kit Piece, Prop and Furniture. Main's Add
// menu (menu.ts, after View in object mode on the Model tab) and Shift+A's floating menu (model-workspace.ts) both read
// this list; each entry's label is its action's TEXT.actions label, so the words live in text.ts alone. Whether an
// entry can run in a design is addEntryAvailable, which main's menu, F3 and the action's own `available` all read.
import * as api from '@drydock-soh/core/api';
import type { ListedActionId } from './keys';
import { TEXT } from './text';

/** The Add menu's entries, in order: the shapes, then Loft, Kit Piece, Prop and Furniture. Main's Add menu and Shift+A read it. */
export const ADD_ENTRIES: readonly { readonly action: ListedActionId }[] = Object.freeze(
  (['add.box', 'add.wedge', 'add.cylinder', 'add.cone', 'add.sphere', 'add.capsule', 'add.torus', 'tool.loft', 'add.kitPiece', 'add.prop', 'add.furniture', 'add.asMesh'] as const).map((action) =>
    Object.freeze({ action }),
  ),
);

/** What the Add entries depend on, for one tab: whether its design is a prop library. */
export interface AddMenuState {
  readonly library: boolean;
}

/**
 * Whether Add entry `action` can run in a tab in state `s`, or why not: Furniture is grayed in a prop library, since props
 * don't go inside props; every other entry can. Prop can too: there its panel offers Make Prop from Selection. Main's Add menu grays by it, and the page's actions answer with it.
 */
export function addEntryAvailable(action: ListedActionId, s: AddMenuState): true | string {
  return action === 'add.furniture' && s.library ? TEXT.props.noNesting : true;
}

/**
 * The part type new shapes and imports start as in `workspace` ('model', 'interior' and the rest): the type the design
 * remembers (Shift+A's "as Mesh" tick, written with the first shape added), else the workspace's own start. The Model
 * workspace starts at Hull; the Interior workspace starts at Mesh, since its shapes are detail.
 */
export function newPartDefault(workspace: string, c: api.Companion): 'Hull' | 'Mesh' {
  return api.newPartTypeOf(c) ?? (workspace === 'interior' ? 'Mesh' : 'Hull');
}
