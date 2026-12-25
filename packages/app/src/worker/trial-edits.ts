// SPDX-License-Identifier: MIT
// The document worker's trial edits: a preview's design is the one the edit itself would give. The edits run in the core as
// the page's own edit does, on the document's design and companion, with no step and nothing followed (the page wrapped them
// already). What a trial makes stays in the core's memory until it is let go of, so whoever asks for one says what to do
// with it, and it is gone after.
import type * as api from '@drydock-soh/core/api';
import { SohError, drop, op, type RustDocument } from '@drydock-soh/core-rs';

/** A trial as it is given to whoever asked for it: its design and companion are dead once that returns. */
export interface Trial {
  readonly design: api.Design;
  readonly companion: api.Companion;
  readonly change: api.ChangeEvent;
}

/** The trial. A list of one is refused as any list is, by the edit's number and name: alone, the core leaves them out of the words. */
function tried(doc: RustDocument, edits: readonly api.Edit[]): ReturnType<typeof make> {
  try {
    return make(doc, edits);
  } catch (e) {
    if (!(e instanceof SohError) || !e.edit || e.message.startsWith('edit ')) throw e;
    const { number, op: name, reason } = e.edit;
    throw new SohError(`edit ${number}${name === null ? '' : ` (${name})`}: ${reason}`, e.suggest, e.edit);
  }
}
const make = (doc: RustDocument, edits: readonly api.Edit[]) => op('trial.make', { on: doc.handle, edits: edits as never, companion: null, follow: false });

/** What `use` makes of the design and change `edits` would give `doc`, the document unchanged; throws what the edit would. */
export function trialEdits<T>(doc: RustDocument, edits: readonly api.Edit[], use: (t: Trial) => T): T {
  const t = tried(doc, edits);
  try {
    // One that changed nothing is the document's own state, which isn't the trial's to let go of.
    const { design, companion } = t.changed ? op('read.state', { on: t.state }) : doc;
    try {
      return use({ design, companion, change: t.event } as unknown as Trial);
    } finally {
      for (const [mine, shown] of [[design, doc.design], [companion, doc.companion]] as const) if (mine !== shown) drop(mine);
    }
  } finally {
    drop(t.state);
  }
}
