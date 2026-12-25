// SPDX-License-Identifier: MIT
// One action that changes several things the panels follow rebuilds each panel once, at the end (refresh-hold.ts). A
// panel whose rebuild throws doesn't stop the ones queued after it.
import { describe, expect, it } from 'vitest';
import { holdRefreshes, refreshOnce } from '../src/renderer/surface/refresh-hold';

describe('refresh-hold', () => {
  it('runs each asked refresh once, when the hold ends, and at once outside one', () => {
    const calls: string[] = [];
    const a = {}, b = {};
    refreshOnce(a, () => calls.push('outside'));
    expect(calls).toEqual(['outside']);
    holdRefreshes(() => {
      refreshOnce(a, () => calls.push('a1'));
      refreshOnce(b, () => calls.push('b'));
      refreshOnce(a, () => calls.push('a2'));
      expect(calls).toEqual(['outside']);
    });
    expect(calls).toEqual(['outside', 'a2', 'b']);
  });

  it("one failing refresh doesn't skip the ones queued after it, and its error is thrown at the end", () => {
    const calls: string[] = [];
    const [a, b, c] = [{}, {}, {}];
    expect(() => holdRefreshes(() => {
      refreshOnce(a, () => calls.push('first'));
      refreshOnce(b, () => {
        calls.push('second');
        throw new Error('second failed');
      });
      refreshOnce(c, () => calls.push('third'));
    })).toThrow('second failed');
    expect(calls).toEqual(['first', 'second', 'third']);
    // The hold is over: the next refresh runs at once.
    refreshOnce(a, () => calls.push('after'));
    expect(calls.at(-1)).toBe('after');
  });

  it("when the action itself throws, its error is the one thrown, and the refreshes still run", () => {
    const calls: string[] = [];
    expect(() => holdRefreshes(() => {
      refreshOnce({}, () => {
        calls.push('queued');
        throw new Error('refresh failed');
      });
      throw new Error('action failed');
    })).toThrow('action failed');
    expect(calls).toEqual(['queued']);
  });

  it('holds nest: the refreshes run when the outermost ends', () => {
    const calls: string[] = [];
    holdRefreshes(() => {
      holdRefreshes(() => refreshOnce({}, () => calls.push('inner')));
      expect(calls).toEqual([]);
    });
    expect(calls).toEqual(['inner']);
  });
});
