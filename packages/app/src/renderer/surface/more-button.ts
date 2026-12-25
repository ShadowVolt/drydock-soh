// SPDX-License-Identifier: MIT
// The "..." at the end of a row: it opens the row's right-click menu, so that nobody has to guess there is one.
import { icon } from '../icons';

/** A row's "..." button, named `label`; `open` gets the place of its lower left corner, in the page's pixels. */
export function moreButton(label: string, open: (at: { readonly clientX: number; readonly clientY: number }) => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.className = 'row-more';
  b.title = label;
  b.setAttribute('aria-label', label);
  b.setAttribute('aria-haspopup', 'menu');
  b.append(icon('more'));
  b.addEventListener('mousedown', (e) => e.preventDefault());
  // A press on it is no click on the row, nor the start of a drag of it.
  b.addEventListener('dblclick', (e) => e.stopPropagation());
  b.addEventListener('click', (e) => {
    e.stopPropagation();
    const r = b.getBoundingClientRect();
    open({ clientX: r.left, clientY: r.bottom });
  });
  return b;
}
