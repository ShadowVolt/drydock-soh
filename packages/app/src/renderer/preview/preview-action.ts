// SPDX-License-Identifier: MIT
// View > Preview Ship and its key, as an action. It runs while Preview does, too, and leaves it then.
import { TEXT } from '../../shared/text';
import type { ActionRegistry } from '../actions/registry';

export function registerPreviewAction(r: ActionRegistry, d: { readonly busy: () => boolean; readonly enter: () => void }): void {
  r.register('view.preview', { whileBusy: true, available: () => (d.busy() ? TEXT.preview.midMove : true), run: d.enter });
}
