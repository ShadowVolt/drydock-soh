// SPDX-License-Identifier: MIT
// What the view leaves out, for a rig without a window: the app's own ShownParts, so that the game's side, a room's walked space among it, is out of sight as it is for everybody
// until Show Game Parts is turned on. A set of its own in its place says that a space is there to be met, and what lands in rooms then works in the test alone.
import type * as api from '@drydock-soh/core/api';
import type { DocumentHost } from '../../src/renderer/document';
import { ShownParts, type ShownView } from '../../src/renderer/view/part-flags';
import { Selection } from '../../src/renderer/view/picking';

export function shownParts(host: () => { readonly design: api.Design; readonly companion: api.Companion }, pane: { readonly scene?: ShownView['scene']; readonly selection?: Selection } = {}): ShownParts {
  return new ShownParts({
    host: () => host() as unknown as DocumentHost,
    pane: {
      scene: pane.scene ?? { load: () => undefined, setShown: () => undefined }, selection: pane.selection ?? new Selection(),
      viewport: { orbit: {} as never, frameSelected: () => undefined, invalidate: () => undefined }, onNamedView: false, cameraMoved: () => undefined,
    },
    status: () => undefined,
  });
}
