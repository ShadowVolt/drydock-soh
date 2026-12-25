// SPDX-License-Identifier: MIT
// A window of orders over the running ship: a row of buttons and lists, worked by keys alone. Left and Right choose the button, Up and
// Down the row of the one list that is live, and Enter presses. A click does the same while the cursor is free. What a window holds and
// what its buttons do is in mission-window.ts and unit-window.ts; `model` says it without the page, which is what the cases read.
//
// Prior art: a game's command menu worked by a cursor over a moving picture, and the crew list (crew-list.ts).
import { withKeys, type Binding } from '../../shared/keys';

export interface OrderRow {
  readonly text: string;
  /** Behind the text, dimmer. */
  readonly note?: string;
  /** Picked for an order, apart from where the cursor is. */
  readonly picked?: boolean;
}

export interface OrderList {
  readonly title: string;
  readonly rows: readonly OrderRow[];
  /** The row the cursor is on; null in a list that Up and Down don't walk now. */
  readonly at: number | null;
  /** Said where there is no row. */
  readonly empty: string;
}

export interface OrderModel {
  readonly title: string;
  readonly tab: string | null;
  readonly buttons: readonly string[];
  /** The one Enter presses; null while a list has the keys to itself. */
  readonly button: number | null;
  /** Above the lists. */
  readonly head: readonly string[];
  readonly lists: readonly OrderList[];
  /** Below them: what stands in the way. */
  readonly warnings: readonly string[];
  /** With `{key:<action>}` in it. */
  readonly hint: string;
}

export interface OrderWindowDeps {
  /** The view's element, which holds it. */
  readonly parent: HTMLElement;
  keymap(): readonly Binding[];
}

export abstract class OrderWindow {
  private root: HTMLElement | null = null;
  private free = false;
  /** What is drawn, so that an answer that changes nothing touches nothing. */
  private shown = '';
  /** Where the lists' cursors stood when last drawn: only a move scrolls to them, so that the wheel's place stays. */
  private chosen = '';

  constructor(protected readonly d: OrderWindowDeps, private readonly kind: 'mission' | 'units' | 'fight') {}

  get open(): boolean {
    return this.root !== null;
  }

  show(): void {
    if (this.root) return;
    this.reset();
    this.root = document.createElement('div');
    this.root.className = `preview-orders ${this.kind}`;
    this.root.classList.toggle('free', this.free);
    // On the press, by one listener: the rows are made anew as their words change, several times a second, and a `click`
    // needs its press and release on the same element.
    this.root.addEventListener('pointerdown', (e) => this.press(e as PointerEvent));
    this.d.parent.append(this.root);
    this.draw();
  }

  private press(e: PointerEvent): void {
    if (e.button !== 0) return;
    const on = (e.target as HTMLElement).closest<HTMLElement>('[data-button], [data-row]');
    if (!on) return;
    if (on.dataset.button !== undefined) this.clickButton(Number(on.dataset.button));
    else this.clickRow(Number(on.dataset.list), Number(on.dataset.row));
  }

  end(): void {
    this.root?.remove();
    this.root = null;
    this.shown = '';
    this.chosen = '';
  }

  cursorFree(on: boolean): void {
    this.free = on;
    this.root?.classList.toggle('free', on);
  }

  /** Esc: a step back inside the window, if there is one. Else whoever holds it closes it. */
  back(): boolean {
    return false;
  }

  /** The next drawing starts at the top: another page is shown. */
  protected fromTop(): void {
    this.root?.replaceChildren();
    this.shown = '';
    this.chosen = '';
  }

  /** Where the cursor and the buttons stand as it opens: opening it anew always starts the same way, so that the same presses do the same. */
  abstract reset(): void;
  abstract model(): OrderModel;
  abstract left(): void;
  abstract right(): void;
  abstract up(): void;
  abstract down(): void;
  abstract enter(): void;
  /** A click on a button, and on a row of a list. */
  abstract clickButton(at: number): void;
  abstract clickRow(list: number, at: number): void;

  protected draw(): void {
    const root = this.root;
    if (!root) return;
    const m = this.model();
    const hint = withKeys(m.hint, this.d.keymap());
    const what = JSON.stringify([m, hint]);
    if (what === this.shown) return;
    this.shown = what;

    const scrolled = [...root.querySelectorAll('ul')].map((l) => l.scrollTop);
    const box = document.createElement('div');
    const add = (tag: 'h2' | 'h3' | 'p', text: string, cls?: string): void => {
      const el = document.createElement(tag);
      el.textContent = text;
      if (cls) el.className = cls;
      box.append(el);
    };
    add('h2', m.title);
    if (m.tab !== null) add('h3', m.tab, 'tab');
    const bar = document.createElement('div');
    bar.className = 'buttons';
    m.buttons.forEach((label, i) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.tabIndex = -1; // the keys are the window's, never the page's focus
      b.textContent = label;
      b.setAttribute('aria-pressed', String(i === m.button));
      b.dataset.button = String(i);
      bar.append(b);
    });
    box.append(bar);
    for (const line of m.head) add('p', line);
    m.lists.forEach((l, li) => {
      add('h3', l.title);
      if (!l.rows.length) return add('p', l.empty);
      const ul = document.createElement('ul');
      ul.setAttribute('role', 'listbox');
      ul.setAttribute('aria-label', l.title);
      l.rows.forEach((r, i) => {
        const row = document.createElement('li');
        row.setAttribute('role', 'option');
        row.setAttribute('aria-selected', String(i === l.at));
        if (r.picked) row.className = 'picked';
        row.textContent = r.text;
        if (r.note) {
          const note = document.createElement('span');
          note.textContent = r.note;
          row.append(note);
        }
        row.dataset.list = String(li);
        row.dataset.row = String(i);
        ul.append(row);
      });
      box.append(ul);
    });
    for (const line of m.warnings) add('p', line, 'warning');
    add('p', hint, 'hint');
    root.replaceChildren(box);
    root.querySelectorAll('ul').forEach((ul, i) => (ul.scrollTop = scrolled[i] ?? 0));
    const chosen = JSON.stringify(m.lists.map((l) => [l.title, l.at]));
    if (chosen === this.chosen) return;
    this.chosen = chosen;
    for (const row of root.querySelectorAll('li[aria-selected="true"]')) row.scrollIntoView?.({ block: 'nearest' });
  }
}

/** One step of `at` through `n` places, stopping at the ends. */
export const stepped = (at: number, by: 1 | -1, n: number): number => Math.max(0, Math.min(n - 1, at + by));
