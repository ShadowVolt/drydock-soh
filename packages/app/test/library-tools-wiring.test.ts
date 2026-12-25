// SPDX-License-Identifier: MIT
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { libraryForTools } from '../src/main/library/tools-wiring';
import { asTab } from '../src/main/tabs';
import type { LibraryListView } from '../src/shared/library';

describe("Claude's library tools' list request", () => {
  it('never asks the game to refresh, and passes the rest through', async () => {
    const asked: [string, boolean][] = [];
    const view = { sentinel: 1 } as unknown as LibraryListView;
    const told: unknown[] = [];
    const w = libraryForTools(
      {
        unavailable: () => 'no',
        lastList: () => view,
        list: async (tab, refresh) => { asked.push([String(tab), refresh]); return view; },
      },
      (id, v) => told.push([id, v]),
    );
    expect(w.unavailable()).toBe('no');
    expect(w.lastList()).toBe(view);
    expect(await w.list(asTab(1))).toBe(view);
    expect(asked).toEqual([['1', false]]);
    w.listed?.(asTab(1), view);
    expect(told).toEqual([[1, view]]);
  });

  it("main.ts hands the library service to the tools through it, and writes no list request of its own", () => {
    const main = readFileSync(new URL('../src/main/main.ts', import.meta.url), 'utf8');
    expect(main).toContain('library: libraryForTools(library,');
    expect(main).not.toMatch(/library\.list\(/);
  });

  it('main.ts drops the tab\'s library action when its page moves itself to about:blank, as for a crash', () => {
    const main = readFileSync(new URL('../src/main/main.ts', import.meta.url), 'utf8');
    const at = main.indexOf('onBlank(wc, (home) => {');
    expect(at).toBeGreaterThan(0);
    expect(main.slice(at, main.indexOf('});', at))).toMatch(/library\.pageGone\(id\)[\s\S]*lost\(/);
  });
});
