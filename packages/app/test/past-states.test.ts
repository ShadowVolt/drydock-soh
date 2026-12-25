// SPDX-License-Identifier: MIT
// What the page showed before stays readable for whoever kept it, however many steps came since; only a module past its
// limit lets the oldest go, and never the state shown or the last sixteen steps.
import * as api from '@drydock-soh/core/api';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PastStates } from '../src/renderer/past-states';
import { loopHost } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';

const move = (x: number): api.Edit => api.transformParts([1], api.translation([x, 0, 0]));
/** The palette isn't read by anything before, so this asks the module. */
const readable = (d: api.Design): boolean => {
  try {
    return api.slotSources(d).length > 0;
  } catch {
    return false;
  }
};

describe('the states shown before', () => {
  afterEach(() => vi.restoreAllMocks());

  it('a design kept over forty steps can still be asked', async () => {
    const h = await loopHost(sampleBytes());
    const kept = h.design;
    for (let i = 0; i < 40; i++) await h.edit('Move', [move(i % 2 ? -1 : 1)]);
    expect(h.design).not.toBe(kept);
    expect(readable(kept)).toBe(true);
  });

  it('past the limit those older than sixteen steps go, with a word in the log; a drag asks at most once a second', () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    let live = 0, now = 0, asked = 0;
    const past = new PastStates({ live: () => (asked++, live), limit: 100, now: () => now });
    const c = api.EMPTY_COMPANION;
    const all = [api.loadDesign(sampleBytes())];
    for (let i = 0; i < 20; i++) {
      all.push(api.applyEdits(all.at(-1)!, [move(1)]).design);
      past.shown({ design: all.at(-1)!, companion: c }, { design: all.at(-2)!, companion: c });
    }
    const letGo = past.keep(all[1]!); // as Preview does with the ship it runs
    past.look();
    expect(asked).toBe(20);
    live = 101;
    now = 1000;
    past.look();
    expect(asked).toBe(21);
    expect(all.map(readable)).toEqual(all.map((_, i) => i >= 4 || i === 1));
    expect(warn).toHaveBeenCalledTimes(1);
    // Nothing old is left but what is kept: it isn't said again.
    now = 2000;
    past.look();
    expect(warn).toHaveBeenCalledTimes(1);
    // Nobody keeps it anymore: it goes like the rest.
    letGo();
    now = 3000;
    past.look();
    expect(readable(all[1]!)).toBe(false);
  });

  it('a design shown again (an undo) is no past one', () => {
    vi.spyOn(console, 'warn').mockImplementation(() => undefined);
    let live = 0;
    const past = new PastStates({ live: () => live, limit: 100, now: () => 0 });
    const c = api.EMPTY_COMPANION, a = api.loadDesign(sampleBytes()), b = api.applyEdits(a, [move(1)]).design;
    past.shown({ design: b, companion: c }, { design: a, companion: c });
    past.shown({ design: a, companion: c }, { design: b, companion: c });
    live = 101;
    for (let i = 0; i < 20; i++) past.shown({ design: a, companion: c }, { design: a, companion: c });
    expect([readable(a), readable(b)]).toEqual([true, false]);
  });
});
