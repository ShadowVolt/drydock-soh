// SPDX-License-Identifier: MIT
// The About window's line under the version: whether there is a newer one, with Check Now, and the button its state has.
// Words: TEXT.updates.
import { TEXT } from '../shared/text';
import type { UpdateCall, UpdateStatus } from '../shared/update';

const T = TEXT.updates;

/** The state in words, and its button. */
function shown(s: UpdateStatus): { text: string; button?: [label: string, call: UpdateCall] } {
  switch (s.is) {
    case 'noAddress':
      return { text: T.noAddress };
    case 'idle': {
      const last = s.at === null ? T.neverAsked : T.asked(new Date(s.at).toLocaleString('en-US', { dateStyle: 'medium', timeStyle: 'short' }));
      return { text: s.on ? last : `${last} ${T.dailyOff}`, button: [T.checkNow, 'check'] };
    }
    case 'checking':
      return { text: T.checking };
    case 'current':
      return { text: T.current, button: [T.checkNow, 'check'] };
    case 'available': {
      const out = T.available(s.version, T.size(s.bytes));
      return s.install ? { text: out, button: [T.download, 'get'] } : { text: `${out} ${T.byHand}`, button: [T.openPage, 'get'] };
    }
    case 'fetching':
      return { text: T.fetching(s.version, Math.round(s.share * 100)) };
    case 'ready':
      return { text: T.ready(s.version), button: [T.restart, 'restart'] };
    case 'failed':
      return { text: s.why, button: [T.checkNow, 'check'] };
  }
}

/** Draws `s` into `el`, which it empties first; called again for each new status. */
export function drawUpdate(el: HTMLElement, s: UpdateStatus, call: (c: UpdateCall) => void): void {
  const { text, button } = shown(s);
  const words = document.createElement('div');
  words.textContent = text;
  el.dataset.state = s.is;
  el.replaceChildren(words);
  if (!button) return;
  const b = document.createElement('button');
  b.type = 'button';
  b.textContent = button[0];
  b.style.marginTop = '4px';
  b.addEventListener('click', () => call(button[1]));
  el.append(b);
}
