// SPDX-License-Identifier: MIT
// What ends a tool that works on one design (renderer/model/other-design.ts).
import { describe, expect, it } from 'vitest';
import { onOtherDesign } from '../src/renderer/model/other-design';

describe('what closes a tool of one design', () => {
  /** A stand-in session: its host, and onState's listeners, told on every change as DocumentSession tells them. */
  function session() {
    const fns = new Set<() => void>();
    const s = {
      host: {} as object,
      onState: (fn: () => void) => (fns.add(fn), () => void fns.delete(fn)),
      notify: () => fns.forEach((fn) => fn()),
    };
    return s;
  }

  it('a save, an undo, a hand edit or a Claude step keeps it; another design closes it, once', () => {
    const s = session();
    let closed = 0;
    const off = onOtherDesign(s, () => closed++);
    for (let i = 0; i < 4; i++) s.notify(); // the same host: saved, undone, edited by hand, edited by Claude
    expect(closed).toBe(0);
    s.host = {};
    s.notify();
    expect(closed).toBe(1);
    s.notify();
    expect(closed).toBe(1);
    off();
    s.host = {};
    s.notify();
    expect(closed).toBe(1);
  });
});
