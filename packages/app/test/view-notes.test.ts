// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { themedNote, ThemedNotes } from '../src/renderer/view/view-notes';

describe('view notes', () => {
  it('themedNote is null for none and TEXT.view.themedFaces for some', () => {
    expect(themedNote(0)).toBeNull();
    expect(themedNote(3)).toBe(TEXT.view.themedFaces);
  });

  it('the themed note shows once a design: when it opens with themed faces, or after a step only from none to some', () => {
    const n = new ThemedNotes();
    expect(n.opened(2, 'A')).toBe(TEXT.view.themedFaces);
    expect(n.stepped(3, 'A')).toBeNull();
    expect(n.stepped(0, 'A')).toBeNull();
    // Said for A already (Surface A Task 6: not again, however often the count comes back).
    expect(n.stepped(1, 'A')).toBeNull();
    expect(n.opened(2, 'A')).toBeNull();
    // Another design with none, which a step then themes: said for it once.
    expect(n.opened(0, 'B')).toBeNull();
    expect(n.stepped(1, 'B')).toBe(TEXT.view.themedFaces);
    expect(n.stepped(0, 'B')).toBeNull();
    expect(n.stepped(1, 'B')).toBeNull();
  });
});
