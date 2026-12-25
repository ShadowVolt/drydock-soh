// SPDX-License-Identifier: MIT
// The F1 list's DOM (renderer/key-list.ts) and the rules that keep it from scrolling sideways.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { keyList } from '../src/renderer/key-list';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { keyGroups } from '../src/renderer/workspaces';

// No DOM library here: a small stand-in with the parts keyList uses.
class El {
  className = '';
  textContent = '';
  children: El[] = [];
  constructor(readonly tag: string) {}
  append(...kids: El[]): void {
    this.children.push(...kids);
  }
}
const fakeDoc = { createElement: (tag: string) => new El(tag) } as unknown as Document;
const asEl = (e: unknown): El => e as El;

describe('the F1 list', () => {
  it('keyList gives each group a heading and each entry its way and what, in keyGroups order', () => {
    const groups = keyGroups(KEYMAP);
    const out = keyList(groups, fakeDoc).map(asEl);
    expect(out).toHaveLength(groups.length * 2);
    groups.forEach((g, i) => {
      const h3 = out[i * 2]!;
      const dl = out[i * 2 + 1]!;
      expect(h3.tag).toBe('h3');
      expect(h3.textContent).toBe(TEXT.keyGroups[g.group]);
      expect(dl.tag).toBe('dl');
      expect(dl.className).toBe('key-list');
      expect(dl.children).toHaveLength(g.rows.length);
      g.rows.forEach((r, j) => {
        const entry = dl.children[j]!;
        expect(entry.className).toBe('entry');
        const [dt, dd] = entry.children;
        expect(dt!.tag).toBe('dt');
        expect(dt!.className).toBe('way');
        expect(dt!.children[0]!.tag).toBe('kbd');
        expect(dt!.children[0]!.textContent).toBe(r.shown);
        expect(dd!.tag).toBe('dd');
        expect(dd!.className).toBe('what');
        expect(dd!.textContent).toBe(r.what);
      });
    });
  });

  it('no rule in index.html sets white-space: nowrap on the F1 list', () => {
    const html = readFileSync(join(__dirname, '..', 'index.html'), 'utf8');
    const rules = [...html.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter((m) => m[1]!.includes('#keys'));
    expect(rules.length).toBeGreaterThan(0);
    for (const m of rules) expect(m[2]).not.toMatch(/white-space:\s*nowrap/);
  });

  it('the F1 panel stacks by default, goes to two columns by its own width, and cannot scroll sideways', () => {
    const html = readFileSync(join(__dirname, '..', 'index.html'), 'utf8');
    expect(html).toMatch(/#keys\s*\{[^}]*container-type:\s*inline-size/);
    expect(html).toMatch(/#keys\s*\{[^}]*overflow-x:\s*hidden/);
    expect(html).toMatch(/#keys\s*\{[^}]*max-width:\s*calc\(100vw - 32px\)/);
    expect(html).toMatch(/@container \(min-width: 560px\)/);
  });
});
