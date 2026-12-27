// SPDX-License-Identifier: MIT
// The choices of a drawing tool, as rows in the tool slot: a pick of a few, a length or an angle to type, a line of words, a
// button. It is built once and updated in place, so a field keeps what is typed in it; a field with something that isn't
// a number keeps the text and is marked while it has the keys. Esc, or leaving it so marked, puts back the value it had.
import { parseLength, toDisplay } from '../units';
import { el, setText, syncChildren } from '../systems/dom';
import type { InteriorDeps } from './deps';

/** Notes `now()` and answers what sets it again. */
const keeping = (now: () => number, set: (v: number) => void): (() => () => void) => () => {
  const was = now();
  return () => set(was);
};

export type Option<T> = readonly [value: T, word: string, tip?: string];

export class ToolForm {
  readonly element = el('div');
  private readonly updates: (() => void)[] = [];
  private readonly offUnits: () => void;
  private readonly cancels: (() => void)[] = [];

  constructor(private readonly d: InteriorDeps, title: string) {
    this.element.id = 'tool-panel'; // the tool panels' look
    this.element.dataset.panel = 'interior';
    this.element.append(el('div', 'tool-title', title));
    this.offUnits = d.ctx.view.onUnits(() => this.show());
  }

  /** Writes every row again from what it shows. */
  show(): void {
    for (const fn of this.updates) fn();
  }
  /** `fn` hears of each field's typing being taken back, so that whoever holds it until the field is left drops it. */
  onCancel(fn: () => void): void {
    this.cancels.push(fn);
  }
  dispose(): void {
    this.offUnits();
    this.element.remove();
  }

  /** A row of buttons, one of them on. `shown`: whether the row stands there now. */
  choice<T>(label: string, options: readonly Option<T>[] | (() => readonly Option<T>[]), now: () => T, set: (v: T) => void, shown?: () => boolean): void {
    const seg = el('div', 'seg');
    const made = new Map<number, HTMLButtonElement>();
    const row = this.row(label, seg);
    this.updates.push(() => {
      row.hidden = !(shown?.() ?? true);
      const list = typeof options === 'function' ? options() : options;
      syncChildren(seg, list.map(([v, word, tip], i) => {
        let b = made.get(i);
        if (!b) {
          b = this.plainButton();
          b.addEventListener('click', () => {
            const o = (typeof options === 'function' ? options() : options)[i];
            if (o) set(o[0]);
            this.show();
          });
          made.set(i, b);
        }
        setText(b, word);
        b.title = tip ?? '';
        b.classList.toggle('on', v === now());
        b.setAttribute('aria-pressed', String(v === now()));
        return b;
      }));
    });
  }

  /** A field for a length in the window's unit, held in feet; `least`: the smallest it takes. */
  length(label: string, now: () => number, set: (ft: number) => void, o: { readonly least?: number; readonly shown?: () => boolean } = {}): void {
    const units = this.d.ctx.units;
    this.field(label, () => String(Number(toDisplay(now(), units()).toFixed(2))), (t) => parseLength(t, units()), set, keeping(now, set), () => units(), o);
  }
  /** A field for an angle in degrees. */
  degrees(label: string, now: () => number, set: (deg: number) => void, o: { readonly most?: number; readonly shown?: () => boolean } = {}): void {
    const read = (t: string): number | null => {
      const n = Number(t.replace('°', '').trim());
      return t.trim() !== '' && Number.isFinite(n) && Math.abs(n) <= (o.most ?? Infinity) ? n : null;
    };
    this.field(label, () => String(Number(now().toFixed(1))), read, set, keeping(now, set), () => '°', o);
  }

  /** A field for how many, a whole number from 1 to `most`. */
  count(label: string, now: () => number, set: (n: number) => void, most: number): void {
    const read = (t: string): number | null => {
      const n = Number(t.trim());
      return Number.isInteger(n) && n >= 1 && n <= most ? n : null;
    };
    this.field(label, () => String(now()), read, set, keeping(now, set), () => '', {});
  }

  /** A line of words; an empty one isn't there. */
  words(text: () => string, kind: () => 'note' | 'problem' = () => 'note'): void {
    const p = el('p');
    this.element.append(p);
    this.updates.push(() => {
      setText(p, text());
      p.hidden = p.textContent === '';
      p.className = `msg ${kind()}`;
    });
  }

  /** A button; while `can` gives a reason it is gray with that reason as its tip, and with null it isn't there. */
  button(word: string | (() => string), run: () => void, o: { readonly primary?: boolean; readonly can?: () => true | string | null } = {}): void {
    const b = this.plainButton();
    const canNow = (): true | string | null => (o.can ? o.can() : true); // null is an answer: the button isn't there
    if (o.primary) b.className = 'primary';
    b.addEventListener('click', () => {
      if (canNow() === true) run();
      this.show();
    });
    this.element.append(b);
    this.updates.push(() => {
      const can = canNow();
      setText(b, typeof word === 'string' ? word : word());
      b.hidden = can === null;
      b.disabled = can !== true;
      b.title = typeof can === 'string' ? can : '';
    });
  }

  /** `keep`: notes the value as it is, and answers what puts it back. */
  private field(label: string, text: () => string, read: (t: string) => number | null, set: (v: number) => void, keep: () => () => void, unit: () => string, o: { readonly least?: number; readonly shown?: () => boolean }): void {
    const i = el('input');
    i.type = 'text';
    i.spellcheck = false;
    i.setAttribute('aria-label', label);
    const row = this.row(label, i);
    const take = (): void => {
      const v = read(i.value);
      const ok = v !== null && v >= (o.least ?? -Infinity);
      i.classList.toggle('invalid', !ok);
      i.setAttribute('aria-invalid', String(!ok));
      if (ok) set(v);
    };
    let typed = false;
    let back: (() => void) | null = null;
    const cancel = (): void => {
      i.classList.remove('invalid');
      i.setAttribute('aria-invalid', 'false');
      typed = false;
      if (!back) return;
      back();
      back = null;
      for (const fn of this.cancels) fn();
    };
    i.addEventListener('input', () => {
      back ??= keep();
      typed = true;
      take();
    });
    i.addEventListener('keydown', (e) => {
      if (e.key !== 'Enter' && e.key !== 'Escape') return;
      // The keys go back to the view, where the next Enter or Esc is the tool's.
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Escape') cancel();
      i.blur();
    });
    i.addEventListener('blur', () => {
      if (i.getAttribute('aria-invalid') === 'true') cancel();
      typed = false;
      back = null;
      this.show();
    });
    this.updates.push(() => {
      row.hidden = !(o.shown?.() ?? true);
      i.title = unit();
      if (typed) return;
      const t = `${text()} ${unit()}`.trim();
      if (i.value !== t) i.value = t;
    });
  }

  private plainButton(): HTMLButtonElement {
    const b = el('button');
    b.type = 'button';
    b.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
    return b;
  }
  private row(label: string, control: HTMLElement): HTMLElement {
    const row = el('div', 'prop');
    row.append(el('span', 'name', label), control);
    this.element.append(row);
    return row;
  }
}
