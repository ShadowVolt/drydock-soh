// SPDX-License-Identifier: MIT
// F3's box (plan E1 Task 7): a text field over the list of actions (actions/search.ts), in the floating menu's look, at
// the pointer or else the view's middle, kept inside the view. Typing narrows the list; the arrow keys move the lit
// entry, Enter runs it, a click runs the one clicked; Esc, a click elsewhere or the window losing focus closes it. An
// entry that can't run now is grayed with its reason as the tooltip, and Enter on it does nothing. The list is made
// again at each change, so the keys follow a rebinding made while the box is open (refresh).
import { TEXT } from '../../shared/text';
import { rankSearch, type SearchEntry } from '../actions/search';
import { isFunctionKey } from '../typing';
import { menuPlace } from './floating-menu';

export interface SearchBoxDeps {
  /** The element the box opens in: the view's. */
  parent(): HTMLElement;
  /** Where the pointer is over the view, CSS pixels from its top left; null when it hasn't been over it. */
  pointer(): readonly [number, number] | null;
  /** The entries for the view's mode now (searchEntries over the user's keymap). */
  entries(): SearchEntry[];
  /** Runs the chosen action (ActionRegistry.run in the view's mode). */
  run(id: SearchEntry['id']): void;
}

export class SearchBox {
  private el: HTMLElement | null = null;
  private input: HTMLInputElement | null = null;
  private list: HTMLElement | null = null;
  private shown: SearchEntry[] = [];
  private lit = -1;
  private off: () => void = () => undefined;

  constructor(private readonly d: SearchBoxDeps) {}

  get open(): boolean {
    return this.el !== null;
  }

  /** Opens the box with an empty search and every entry listed, the field focused. Open already: focuses it again. */
  show(): void {
    if (this.el) {
      this.input?.focus();
      return;
    }
    const parent = this.d.parent();
    const el = document.createElement('div');
    el.className = 'floating-menu search-box';
    el.setAttribute('role', 'dialog');
    el.setAttribute('aria-label', TEXT.search.title);
    const head = document.createElement('div');
    head.className = 'fm-title';
    head.textContent = TEXT.search.title;
    const input = document.createElement('input');
    input.type = 'text';
    input.className = 'sb-field';
    input.placeholder = TEXT.search.placeholder;
    input.spellcheck = false;
    input.setAttribute('aria-label', TEXT.search.placeholder);
    const list = document.createElement('div');
    list.className = 'sb-list';
    list.setAttribute('role', 'listbox');
    el.append(head, input, list);
    this.el = el;
    this.input = input;
    this.list = list;
    input.addEventListener('input', () => this.render(false));
    input.addEventListener('keydown', (e) => this.key(e));
    this.render(false);
    const pane: [number, number] = [parent.clientWidth, parent.clientHeight];
    el.style.left = '0px';
    el.style.top = '0px';
    parent.append(el);
    const px = this.d.pointer() ?? [pane[0] / 2, pane[1] / 2];
    const [left, top] = menuPlace(px, [el.offsetWidth, el.offsetHeight], pane);
    el.style.left = `${Math.round(left)}px`;
    el.style.top = `${Math.round(top)}px`;
    input.focus();
    const away = (e: Event): void => {
      if (!el.contains(e.target as Node)) this.close();
    };
    const opts = { capture: true };
    window.addEventListener('pointerdown', away, opts);
    window.addEventListener('blur', this.closeFn);
    this.off = () => {
      window.removeEventListener('pointerdown', away, opts);
      window.removeEventListener('blur', this.closeFn);
    };
  }

  /** Makes the list again for the search typed, from fresh entries: after a rebinding or a registration while open. */
  refresh(): void {
    if (this.el) this.render(true);
  }

  private readonly closeFn = (): void => this.close();

  close(): void {
    this.off();
    this.off = () => undefined;
    this.el?.remove();
    this.el = this.input = this.list = null;
    this.shown = [];
    this.lit = -1;
  }

  /** Lists the entries for the search typed; `keep` keeps the lit entry lit if it is still listed, else the first is. */
  private render(keep: boolean): void {
    const list = this.list;
    if (!list || !this.input) return;
    const was = this.shown[this.lit]?.id;
    this.shown = rankSearch(this.input.value, this.d.entries());
    list.replaceChildren();
    for (const [i, e] of this.shown.entries()) {
      const b = document.createElement('button');
      b.type = 'button';
      b.setAttribute('role', 'option');
      b.dataset.id = e.id;
      b.textContent = e.label;
      if (e.keys) {
        const k = document.createElement('span');
        k.className = 'fm-key';
        k.textContent = e.keys;
        b.append(k);
      }
      if (e.available !== true) {
        b.classList.add('off');
        b.setAttribute('aria-disabled', 'true');
        b.title = e.available;
      }
      b.addEventListener('mousedown', (ev) => ev.preventDefault()); // the field keeps the keys
      b.addEventListener('click', () => this.choose(i));
      list.append(b);
    }
    if (this.shown.length === 0) {
      const none = document.createElement('div');
      none.className = 'sb-none';
      none.textContent = TEXT.search.noMatch;
      list.append(none);
    }
    const at = keep && was !== undefined ? this.shown.findIndex((e) => e.id === was) : -1;
    this.lit = -1;
    this.light(at >= 0 ? at : this.shown.length ? 0 : -1);
  }

  private light(i: number): void {
    const buttons = this.list?.children;
    if (!buttons) return;
    const before = buttons[this.lit];
    before?.classList.remove('lit');
    before?.removeAttribute('aria-selected');
    this.lit = i;
    const b = buttons[i] as HTMLElement | undefined;
    if (b && b.tagName === 'BUTTON') {
      b.classList.add('lit');
      b.setAttribute('aria-selected', 'true');
      b.scrollIntoView?.({ block: 'nearest' });
    }
  }

  /** Runs entry `i` if it can run now, closing the box first; one that can't does nothing. */
  private choose(i: number): void {
    const e = this.shown[i];
    if (!e || e.available !== true) return;
    this.close();
    this.d.run(e.id);
  }

  /** The field's keys: the arrows, Enter and Esc are the box's; the rest type, as in any field. */
  private key(e: KeyboardEvent): void {
    const n = this.shown.length;
    // A function key is the window's (app.ts), and the box goes out of its way: Play would run under it.
    if (isFunctionKey(e)) return this.close();
    if (e.code === 'Escape') this.close();
    else if ((e.code === 'ArrowDown' || e.code === 'ArrowUp') && n > 0) this.light((((this.lit < 0 ? (e.code === 'ArrowDown' ? -1 : 0) : this.lit) + (e.code === 'ArrowDown' ? 1 : -1)) % n + n) % n);
    else if (e.code === 'Enter' || e.code === 'NumpadEnter') this.choose(this.lit);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
}
