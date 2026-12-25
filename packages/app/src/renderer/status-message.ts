// SPDX-License-Identifier: MIT
// What kind of thing the status bar's message says, and how each kind is drawn (look brief §2.3 and §9 item 6): a
// problem (a refusal, a failed save or open) in --problem after the filled-circle glyph; a warning (it still works,
// but likely not as meant: a companion file that couldn't be read) after the triangle; a note (what an edit did, as
// core says it) after the ring glyph; anything else plain, in --text. Colour is never the only sign: the glyph and the
// words come with it.

export type MessageKind = 'plain' | 'note' | 'warning' | 'problem';

/** The status bar's message: its words, kind and tooltip (`title`: the whole text when the words are a short form). */
export interface StatusFn {
  (text: string, kind?: MessageKind, title?: string): void;
  /** Says `now` in place of `was`, only while `was` is what the bar still shows (a line that stopped being true). */
  swap?(was: string, now: string): void;
}

/** `say` with its swap; `showing` gives the message the bar shows now. */
export function withSwap(say: (text: string, kind?: MessageKind, title?: string) => void, showing: () => string): StatusFn {
  return Object.assign(say, {
    swap: (was: string, now: string): void => {
      if (was !== '' && was !== now && showing() === was) say(now);
    },
  });
}

/** How a message of `kind` is drawn: the glyph before it (a `.glyph` class), or none, and the kind as a data value. */
export function messageLook(kind: MessageKind = 'plain'): { glyph: Exclude<MessageKind, 'plain'> | null; kind: MessageKind } {
  return { glyph: kind === 'plain' ? null : kind, kind };
}
