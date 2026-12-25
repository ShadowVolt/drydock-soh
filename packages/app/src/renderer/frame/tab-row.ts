// SPDX-License-Identifier: MIT
// The row of tabs, in the order a ship is built: Model, Surface, Interior, Systems, Launch. At its right end, apart from them,
// Play starts the ship as F5 does (view.preview), and the small arrow beside it opens the choices before the start (TabRowDeps.choices).
import { withKeys, type Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { icon } from '../icons';

export interface TabRowDeps {
  readonly tabs: readonly { readonly id: string; readonly title: string }[];
  /** A tab was clicked. */
  show(id: string): void;
  play(): void;
  /** Opens, or closes, the choices before the start at the arrow; null: there are none yet, and the arrow stays out of sight. */
  readonly choices: ((arrow: HTMLElement) => void) | null;
  keymap(): readonly Binding[];
  keyTip(el: { title: string }, text: () => string): void;
}

export class TabRow {
  private readonly buttons = new Map<string, HTMLButtonElement>();

  constructor(el: HTMLElement, d: TabRowDeps) {
    for (const t of d.tabs) {
      const b = document.createElement('button');
      b.textContent = t.title;
      b.dataset.id = t.id;
      b.addEventListener('click', () => d.show(t.id));
      this.buttons.set(t.id, b);
      el.append(b);
    }
    const play = document.createElement('div');
    play.className = 'play';
    const start = document.createElement('button');
    start.type = 'button';
    start.dataset.play = 'start';
    start.textContent = TEXT.play.name;
    d.keyTip(start, () => withKeys(TEXT.play.tip, d.keymap()));
    start.addEventListener('click', () => d.play());
    const arrow = document.createElement('button');
    arrow.type = 'button';
    arrow.dataset.play = 'choices';
    arrow.title = TEXT.play.choicesTip;
    arrow.setAttribute('aria-label', TEXT.play.choicesTip);
    arrow.setAttribute('aria-haspopup', 'true');
    arrow.hidden = d.choices === null;
    arrow.append(icon('chevron-down'));
    arrow.addEventListener('click', () => d.choices?.(arrow));
    // The focus stays where it is, so the keys go to the ship at once.
    for (const b of [start, arrow]) b.addEventListener('mousedown', (e) => e.preventDefault());
    play.append(start, arrow);
    el.append(play);
  }

  /** Marks tab `id` as the one on show. */
  mark(id: string): void {
    for (const [t, b] of this.buttons) b.classList.toggle('on', t === id);
  }

  /** The words on tab `id` (Launch's carry its count). */
  name(id: string, words: string): void {
    const b = this.buttons.get(id);
    if (b) b.textContent = words;
  }
}
