// SPDX-License-Identifier: MIT
// The F1 list's DOM: each group a heading over a definition list, each entry the way to reach it (its keys) and what it
// does. The entries come from keyGroups (the keymap), never from a hand-written list. The layout is in index.html's
// `#keys` rules: stacked in a narrow panel, two columns when the panel itself is wide.
import { TEXT } from '../shared/text';
import type { keyGroups } from './workspaces';

export function keyList(groups: ReturnType<typeof keyGroups>, doc: Document = document): HTMLElement[] {
  const out: HTMLElement[] = [];
  for (const g of groups) {
    const h3 = doc.createElement('h3');
    h3.textContent = TEXT.keyGroups[g.group];
    const dl = doc.createElement('dl');
    dl.className = 'key-list';
    for (const r of g.rows) {
      const entry = doc.createElement('div');
      entry.className = 'entry';
      const dt = doc.createElement('dt');
      dt.className = 'way';
      const cap = doc.createElement('kbd');
      cap.textContent = r.shown;
      dt.append(cap);
      const dd = doc.createElement('dd');
      dd.className = 'what';
      dd.textContent = r.what;
      entry.append(dt, dd);
      dl.append(entry);
    }
    out.push(h3, dl);
  }
  return out;
}
