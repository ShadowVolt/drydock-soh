// SPDX-License-Identifier: MIT
// The rows of the joints' panels and tools: a length, a number, a name, a choice, a switch, a button and a line of words.
// Each is made once and shown again in place, so what is being typed in a field stays there through every update. A field
// sends on Enter or when it is left, and Esc puts back what the design has.
import type { Units } from '../../shared/ipc';
import { el, setText } from '../systems/dom';
import { parseLength, toDisplay } from '../units';

export interface Row {
  readonly el: HTMLElement;
}
export function row(label: string, control: HTMLElement, tip?: string): HTMLElement {
  const r = el('div', 'prop');
  const name = el('span', 'name', label);
  if (tip) r.title = tip;
  r.append(name, control);
  return r;
}

/** What a field shows for a value, and reads from what is typed; null for what it can't read. */
interface Reads<V> {
  show(v: V): string;
  read(text: string): V | null;
  readonly unit?: () => string;
}

export class Field<V> implements Row {
  readonly el: HTMLElement;
  readonly input = el('input');
  private readonly unit = el('span', 'unit');
  private value: V | null = null;
  private typing = false;
  private of: unknown;

  constructor(label: string, private readonly how: Reads<V>, private readonly commit: (v: V) => void, o: { tip?: string; text?: boolean } = {}) {
    const box = el('span', o.text ? 'num text' : 'num');
    this.input.type = 'text';
    this.input.setAttribute('aria-label', label);
    this.input.spellcheck = false;
    box.append(this.input);
    if (how.unit) box.append(this.unit);
    this.el = row(label, box, o.tip);
    this.input.addEventListener('focus', () => this.input.select());
    this.input.addEventListener('input', () => {
      this.typing = true;
      this.input.classList.toggle('bad', how.read(this.input.value) === null);
    });
    this.input.addEventListener('blur', () => this.done());
    this.input.addEventListener('keydown', (e) => {
      if (e.code === 'Enter' || e.code === 'NumpadEnter') this.done();
      else if (e.code === 'Escape' && this.typing) this.restore();
      else return;
      e.preventDefault();
      e.stopPropagation();
      this.input.blur();
    });
  }

  /**
   * Shows `v`, unless something is being typed. Null: nothing to show, and the field is off. `of`: the thing the value is
   * of; what was typed for another goes, so that it is never entered for this one.
   */
  show(v: V | null, of?: unknown): void {
    if (of !== this.of) this.typing = false;
    this.of = of;
    this.value = v;
    this.input.disabled = v === null;
    if (this.how.unit) setText(this.unit, this.how.unit());
    if (!this.typing) this.restore();
  }

  private restore(): void {
    this.typing = false;
    this.input.classList.remove('bad');
    const text = this.value === null ? '' : this.how.show(this.value);
    if (this.input.value !== text) this.input.value = text;
  }
  private done(): void {
    if (!this.typing) return;
    const v = this.how.read(this.input.value);
    const same = v === null || (this.value !== null && this.how.show(v) === this.how.show(this.value));
    // What can't be read, or changes nothing, goes back; a step's update shows the rest.
    this.restore();
    if (same || v === null) return;
    this.input.value = this.how.show(v);
    this.commit(v);
  }
}

/** A length in the window's unit, in feet to its owner. */
export function lengthField(units: () => Units, label: string, commit: (ft: number) => void, o: { tip?: string; least?: number; most?: number } = {}): Field<number> {
  const how: Reads<number> = {
    show: (ft) => String(Number(toDisplay(ft, units()).toFixed(3))),
    read: (t) => {
      const ft = parseLength(t, units());
      return ft === null || ft < (o.least ?? -Infinity) || ft > (o.most ?? Infinity) ? null : ft;
    },
    unit: units,
  };
  return new Field(label, how, commit, o);
}
export function degreesField(label: string, commit: (deg: number) => void, tip?: string): Field<number> {
  const how: Reads<number> = {
    show: (v) => String(Number(v.toFixed(2))),
    read: (t) => {
      const v = Number(t.replace('°', '').trim());
      return t.trim() === '' || !Number.isFinite(v) || Math.abs(v) > 3600 ? null : v;
    },
    unit: () => '°',
  };
  return new Field(label, how, commit, tip ? { tip } : {});
}
export function nameField(label: string, commit: (name: string) => void, tip?: string): Field<string> {
  return new Field<string>(label, { show: (v) => v, read: (t) => t.trim() || null }, commit, { text: true, ...(tip ? { tip } : {}) });
}

/** Buttons side by side, one of them on. */
export class Choice<K extends string> implements Row {
  readonly el: HTMLElement;
  private readonly buttons = new Map<K, HTMLButtonElement>();
  constructor(label: string, options: readonly (readonly [K, string])[], private readonly picked: (k: K) => void, tip?: string) {
    const seg = el('span', 'seg');
    seg.setAttribute('role', 'group');
    seg.setAttribute('aria-label', label);
    for (const [k, words] of options) {
      const b = button(words, () => this.picked(k));
      this.buttons.set(k, b);
      seg.append(b);
    }
    this.el = row(label, seg, tip);
  }
  /** Null: none of them is on. */
  show(k: K | null): void {
    for (const [x, b] of this.buttons) {
      b.classList.toggle('on', x === k);
      b.setAttribute('aria-pressed', String(x === k));
    }
  }
  /** Whether `k` can be picked: true, or why not. */
  can(k: K, why: true | string): void {
    allow(this.buttons.get(k)!, why);
  }
}

export class Switch implements Row {
  readonly el = el('label', 'check');
  readonly input = el('input');
  constructor(label: string, commit: (on: boolean) => void, tip?: string) {
    this.input.type = 'checkbox';
    this.el.append(this.input, el('span', undefined, label));
    if (tip) this.el.title = tip;
    this.input.addEventListener('change', () => {
      this.input.blur(); // the keys go back to the view
      commit(this.input.checked);
    });
  }
  show(on: boolean): void {
    this.input.checked = on;
  }
}

export class Select implements Row {
  readonly el: HTMLElement;
  readonly select = el('select');
  constructor(label: string, picked: (v: string) => void, tip?: string) {
    this.select.setAttribute('aria-label', label);
    this.select.addEventListener('change', () => {
      this.select.blur();
      picked(this.select.value);
    });
    this.el = row(label, this.select, tip);
  }
  show(options: readonly (readonly [string, string])[], now: string): void {
    const s = this.select;
    if (s.options.length !== options.length || options.some(([v, w], i) => s.options[i]!.value !== v || s.options[i]!.text !== w)) s.replaceChildren(...options.map(([v, w]) => new Option(w, v)));
    if (s.value !== now) s.value = now;
  }
}

export function button(words: string, run: () => void, cls?: string): HTMLButtonElement {
  const b = el('button', cls, words);
  b.type = 'button';
  b.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
  b.addEventListener('click', run);
  return b;
}
/** A button on, or off with its reason. */
export function allow(b: HTMLButtonElement, why: true | string): void {
  b.disabled = why !== true;
  b.title = why === true ? '' : why;
}

export type Tone = 'plain' | 'good' | 'warning' | 'problem';
/** Lines of words under the rows, each with its tone. */
export class Lines implements Row {
  readonly el = el('div', 'joint-lines');
  show(lines: readonly (readonly [string, Tone])[]): void {
    this.el.hidden = !lines.length;
    lines.forEach(([words, tone], i) => {
      const p = (this.el.children[i] as HTMLElement | undefined) ?? this.el.appendChild(el('p'));
      setText(p, words);
      p.dataset.tone = tone;
    });
    while (this.el.children.length > lines.length) this.el.lastElementChild!.remove();
  }
}

export function form(...rows: (Row | HTMLElement)[]): HTMLElement {
  const f = el('div', 'joint-form');
  f.append(...rows.map((r) => (r instanceof HTMLElement ? r : r.el)));
  return f;
}
/** A row's element shown or put away. */
export function shown(r: Row | HTMLElement, on: boolean): void {
  (r instanceof HTMLElement ? r : r.el).hidden = !on;
}
