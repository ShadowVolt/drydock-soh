// SPDX-License-Identifier: MIT
// What the tab strip says of a newer version, at its right end: one quiet button (get it, how far it is, Update and
// Restart). It is there only for 'available', 'fetching' and 'ready' (main.ts). Words: TEXT.updates.
import { TEXT } from '../shared/text';
import type { UpdateCall, UpdateStatus } from '../shared/update';

const T = TEXT.updates;

export function updateNote(s: UpdateStatus, call: (c: UpdateCall) => void): HTMLElement {
  const b = document.createElement('button');
  b.id = 'update-note';
  b.type = 'button';
  b.tabIndex = -1;
  // The right end of the strip; the rest is the page's button style.
  b.style.cssText = 'flex: none; margin: 0 0 0 auto; padding: 0 12px; white-space: nowrap;';
  const does = (label: string, tip: string, c: UpdateCall): void => {
    b.textContent = label;
    b.title = tip;
    b.style.color = 'var(--accent)';
    b.addEventListener('click', () => call(c));
  };
  if (s.is === 'available') does(T.getVersion(s.version), s.install ? T.getTip : T.pageTip, 'get');
  else if (s.is === 'ready') does(T.restart, T.restartTip, 'restart');
  else if (s.is === 'fetching') {
    b.textContent = T.fetching(s.version, Math.round(s.share * 100));
    b.disabled = true;
  } else b.hidden = true;
  return b;
}
