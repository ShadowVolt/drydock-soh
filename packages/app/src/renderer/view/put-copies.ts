// SPDX-License-Identifier: MIT
// Confirming Shift+D and Alt+D (moved out of view-pane.ts). The view keeps what is drawn as held and lets it go.
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { bareMessage, postConfirmed, type ViewContext } from '../workspaces';
import { duplicateEdits } from './context-menu';
import { onOwnSide } from './made-parts';
import type { ShownParts } from './part-flags';
import type { Things } from './things';
import type { TransformSession } from './transform';

/** Copies drawn where their session left them, until their step comes back. */
export interface HeldCopies {
  ids: readonly number[];
  sent: boolean;
  copy: true;
}

/** What the view lends: `hold` keeps the copies drawn, `letGo` takes them away if they are still the ones held. */
export interface CopyView {
  readonly ctx: ViewContext;
  readonly things: Things;
  readonly shown: ShownParts;
  hold(held: HeldCopies): void;
  letGo(held: HeldCopies): void;
}

/**
 * Puts Shift+D's or Alt+D's copies down where session `s` left them, as one undo step, and selects them. The copies
 * stay drawn until the step comes back; a refusal takes them away and shows why.
 */
export async function putCopies(view: CopyView, host: DocumentHost, s: TransformSession, linked: boolean): Promise<void> {
  const { ctx, things, shown } = view;
  const held: HeldCopies = { ids: s.ids, sent: false, copy: true };
  view.hold(held);
  const label = linked ? TEXT.menu.duplicateLinkedStep : TEXT.menu.duplicateStep;
  const post = async (): Promise<void> => {
    try {
      const { edits, note } = duplicateEdits(host.design, host.companion, s.ids, s.isIdentity() ? undefined : s.matrix(), linked, shown.setAside());
      const left = shown.watchLeft(s.ids, 'copied')();
      const lines = ctx.selection.alone ? 0 : things.linesLeft(s.ids);
      const change = await host.edit(label, edits);
      if (change && change.kind !== 'companion' && change.added?.length) ctx.selection.set(things.all(onOwnSide(change, change.added)));
      if (note || left || lines) ctx.status([note, left, lines ? TEXT.things.linesNotCopied(lines) : null].filter(Boolean).join(' '), 'note');
    } catch (err) {
      ctx.status(err instanceof Error ? bareMessage(err.message) : String(err), 'problem');
    }
  };
  await postConfirmed(host, s, ctx.status, () => {
    held.sent = true;
  }, post);
  view.letGo(held);
}
