// SPDX-License-Identifier: MIT
// A small menu at the pointer (look brief §4 floating radius and shadow, §6 disabled state): a title and its entries,
// greyed ones with their reason as the tooltip. It opens inside the view, moved back from an edge it would run past. A
// click on an entry chooses it, as does Enter on the one the arrow keys highlight; Esc, a click elsewhere or the window
// losing focus closes it. Select Similar, Select Linked, Merge, Delete and the tool menu use it. An entry with a field
// (Merge By distance's length) has a text box beside its button: the button or Enter in the box chooses it with the
// typed text. A menu that is nothing but such an entry (Group's name) opens with the cursor in the box and its text picked. An entry with a key (the tool menu's letters) shows it at its right, and that key chooses it.
import type { MenuChoice } from '../model/edit-menus';

/** Where a menu `size` [w, h] opens for the pointer at `px` in a view `pane` [w, h]: there, moved back inside the view. */
export function menuPlace(px: readonly [number, number], size: readonly [number, number], pane: readonly [number, number]): [number, number] {
  const fit = (p: number, s: number, room: number): number => Math.max(0, Math.min(p, room - s));
  return [fit(px[0], size[0], pane[0]), fit(px[1], size[1], pane[1])];
}

/** The entry an arrow key moves to from `from` (-1: none yet) by `step`, past greyed ones and round the end; -1 if none can be chosen. */
export function nextEnabled(enabled: readonly boolean[], from: number, step: 1 | -1): number {
  const n = enabled.length;
  for (let k = 1; k <= n; k++) {
    const i = (((from < 0 && step < 0 ? n : from) + step * k) % n + n) % n;
    if (enabled[i]) return i;
  }
  return -1;
}

/** The entry key `code` chooses (no modifier held), or null: none has it, or the one that has it is greyed. */
export function choiceForKey<C extends MenuChoice>(choices: readonly C[], code: string): C | null {
  const c = choices.find((x) => x.key?.code === code);
  return c && c.enabled ? c : null;
}

/** The close calls of the menus open now (floating menus and the View pie): one is open at a time. */
const OPEN = new Set<() => void>();

/**
 * A menu opens: every other open menu closes, and `close` is kept so the next one closes it. The answer takes it off the
 * list again (the menu closed by itself).
 */
export function openAlone(close: () => void): () => void {
  closeFloatingMenus();
  OPEN.add(close);
  return () => void OPEN.delete(close);
}

/** Closes every open floating menu and the View pie. */
export function closeFloatingMenus(): void {
  const open = [...OPEN];
  OPEN.clear();
  for (const close of open) close();
}

export class FloatingMenu {
  private el: HTMLElement | null = null;
  private off: () => void = () => undefined;

  get open(): boolean {
    return this.el !== null;
  }

  /**
   * Shows `choices` under `title` at `px` inside `parent`; `pick` gets the chosen entry, and its field's text if it has
   * one. `passesGrab`: the menu takes presses during a move (window-grab.ts passesGrab), as the header's Pivot menu does.
   * `scroll`: a long list (Undo History's) scrolls, with the current entry shown. `note`: a line of text under the title that is no entry.
   */
  show<C extends MenuChoice>(parent: HTMLElement, px: readonly [number, number], title: string, choices: readonly C[], pick: (c: C, typed?: string) => void, o: { passesGrab?: boolean; scroll?: boolean; note?: string } = {}): void {
    this.close();
    const el = document.createElement('div');
    el.className = o.scroll ? 'floating-menu fm-scroll' : 'floating-menu';
    if (o.passesGrab) el.dataset.passesGrab = '';
    el.setAttribute('role', 'menu');
    const head = document.createElement('div');
    head.className = 'fm-title';
    head.textContent = title;
    el.append(head);
    if (o.note) {
      // A line of information under the title: not an entry, so no key, arrow or click reaches it.
      const note = document.createElement('div');
      note.className = 'fm-note';
      note.textContent = o.note;
      el.append(note);
    }
    const buttons: HTMLButtonElement[] = [];
    let box: HTMLInputElement | null = null;
    for (const c of choices) {
      if (c.separator) {
        const line = document.createElement('div');
        line.className = 'fm-sep';
        line.setAttribute('role', 'separator');
        el.append(line);
      }
      if (c.heading) {
        const over = document.createElement('div');
        over.className = 'fm-note';
        over.textContent = c.heading;
        el.append(over);
      }
      const b = document.createElement('button');
      buttons.push(b);
      b.type = 'button';
      b.setAttribute('role', 'menuitem');
      b.dataset.id = c.id;
      b.textContent = c.label;
      if (c.key) {
        const k = document.createElement('span');
        k.className = 'fm-key';
        k.textContent = c.key.shown;
        b.append(k);
      }
      b.disabled = !c.enabled;
      if (c.current) {
        b.classList.add('current');
        b.setAttribute('aria-current', 'step');
      }
      const tip = c.why ?? c.tip;
      if (tip) b.title = tip;
      b.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
      let input: HTMLInputElement | null = null;
      b.addEventListener('click', () => {
        if (!c.enabled) return;
        const typed = input?.value;
        this.close();
        pick(c, typed);
      });
      if (c.field) {
        const row = document.createElement('div');
        row.className = 'fm-row';
        input = document.createElement('input');
        input.type = 'text';
        input.value = c.field.value;
        input.title = c.field.tip;
        input.dataset.id = c.id;
        input.disabled = !c.enabled;
        input.addEventListener('keydown', (e) => {
          if (e.code !== 'Enter' && e.code !== 'NumpadEnter') return;
          e.preventDefault();
          e.stopPropagation();
          b.click();
        });
        row.append(b, input);
        if (c.enabled && choices.length === 1) box = input;
        el.append(row);
      } else el.append(b);
    }
    el.style.left = `${Math.round(px[0])}px`;
    el.style.top = `${Math.round(px[1])}px`;
    parent.append(el);
    const [left, top] = menuPlace(px, [el.offsetWidth, el.offsetHeight], [parent.clientWidth, parent.clientHeight]);
    el.style.left = `${Math.round(left)}px`;
    el.style.top = `${Math.round(top)}px`;
    buttons[choices.findIndex((c) => c.current)]?.scrollIntoView?.({ block: 'nearest' });
    this.el = el;
    // Asked for one thing to type: what is typed goes there, not to the view as commands. A list keeps the view's keys and the arrows.
    box?.focus({ preventScroll: true });
    box?.select();
    const alone = openAlone(this.closeFn);
    let lit = -1;
    const light = (i: number): void => {
      buttons[lit]?.classList.remove('lit');
      lit = i;
      buttons[lit]?.classList.add('lit');
      buttons[lit]?.scrollIntoView?.({ block: 'nearest' });
    };
    const away = (e: Event): void => {
      if (!el.contains(e.target as Node)) this.close();
    };
    const key = (e: KeyboardEvent): void => {
      if (e.code === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        this.close();
      } else if (e.code === 'ArrowDown' || e.code === 'ArrowUp') {
        e.preventDefault();
        e.stopPropagation();
        light(nextEnabled(choices.map((c) => c.enabled), lit, e.code === 'ArrowDown' ? 1 : -1));
      } else if ((e.code === 'Enter' || e.code === 'NumpadEnter') && lit >= 0) {
        e.preventDefault();
        e.stopPropagation();
        buttons[lit]!.click();
      } else if (!e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey && !(e.target instanceof HTMLInputElement)) {
        const c = choiceForKey(choices, e.code);
        if (c) {
          e.preventDefault();
          e.stopPropagation();
          buttons[choices.indexOf(c)]!.click();
        } else if (choices.some((x) => x.key?.code === e.code)) {
          // A greyed entry's key does nothing, and doesn't fall through to the view.
          e.preventDefault();
          e.stopPropagation();
        }
      }
    };
    const opts = { capture: true };
    window.addEventListener('pointerdown', away, opts);
    window.addEventListener('keydown', key, opts);
    window.addEventListener('blur', this.closeFn);
    this.off = () => {
      alone();
      window.removeEventListener('pointerdown', away, opts);
      window.removeEventListener('keydown', key, opts);
      window.removeEventListener('blur', this.closeFn);
    };
  }

  private readonly closeFn = (): void => this.close();

  close(): void {
    this.off();
    this.off = () => undefined;
    this.el?.remove();
    this.el = null;
  }
}
