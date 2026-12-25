// SPDX-License-Identifier: MIT
// The boxes the Surface header's buttons sit in: a segmented control (one box, buttons side by side) and one named by a
// label before it ("Effects", "Show"), the label and the box a single unit that wraps whole. They were closures inside
// the header's constructor; the paint header (paint/paint-header.ts) builds the same boxes, so they live here.
import { icon, type IconName } from '../icons';

/** A box of buttons, named for assistive technology by `label` when given. */
export function segGroup(label?: string): HTMLElement {
  const g = document.createElement('div');
  g.className = 'seg';
  g.setAttribute('role', 'group');
  if (label !== undefined) g.setAttribute('aria-label', label);
  return g;
}

/** A group named by a label before it: the label and the box are one unit that wraps whole. */
export function labelledGroup(id: string, word: string, ...buttons: HTMLElement[]): HTMLElement {
  const unit = document.createElement('div');
  unit.className = 'hd-group';
  const label = document.createElement('span');
  label.className = 'seg-label';
  label.id = id;
  label.textContent = word;
  const box = segGroup();
  box.setAttribute('aria-labelledby', id);
  box.append(...buttons);
  unit.append(label, box);
  return unit;
}

/** A header button: an icon and a word (the icon after the word when `after`), or the word alone; it never takes the focus, so the keys stay with the view. */
export function headerButton(label: string, title: string, name?: IconName, after = false): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.title = title;
  // Never takes the focus: the keys stay with the view.
  b.addEventListener('mousedown', (e) => e.preventDefault());
  if (name) {
    const word = document.createElement('span');
    word.className = 'label';
    word.textContent = label;
    b.append(...(after ? [word, icon(name)] : [icon(name), word]));
  } else b.textContent = label;
  return b;
}
