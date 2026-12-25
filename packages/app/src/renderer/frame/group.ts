// SPDX-License-Identifier: MIT
// A group of a right panel, for every tab.
import { icon } from '../icons';

// Which groups are closed, kept across mounts while the window is open. Those named here start closed.
const closed = new Set<string>(['sketches']);

/**
 * A group of a right panel: a header that opens and closes it, its body, and what opens it. Shared by every workspace
 * with a right column (the Surface tab's too): `shut` is the set of closed group ids it keeps, the Model tab's when left
 * out. A group shows once its body holds something.
 */
export function group(id: string, title: string, shut: Set<string> = closed): { el: HTMLElement; body: HTMLElement; open: () => void } {
  const closed = shut;
  const el = document.createElement('section');
  el.className = 'grp';
  el.dataset.group = id;
  const head = document.createElement('button');
  head.type = 'button';
  head.className = 'gh';
  const label = document.createElement('span');
  label.textContent = title;
  const body = document.createElement('div');
  body.className = 'gb';
  const show = (): void => {
    const shut = closed.has(id);
    el.classList.toggle('closed', shut);
    head.setAttribute('aria-expanded', String(!shut));
    head.replaceChildren(icon(shut ? 'chevron-right' : 'chevron-down'), label);
  };
  head.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
  head.addEventListener('click', () => {
    if (closed.has(id)) closed.delete(id);
    else closed.add(id);
    show();
  });
  show();
  el.append(head, body);
  return {
    el,
    body,
    open: () => {
      closed.delete(id);
      show();
    },
  };
}
