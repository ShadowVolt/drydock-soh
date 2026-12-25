// SPDX-License-Identifier: MIT
// The fields of the Interior panels. Each is made once and shown again in place, so nothing jumps under the pointer and
// nothing half typed is lost: a field with text in it that isn't entered yet keeps it whatever the design does, and when
// the panel goes over to another room that text is entered for the room it was typed for.
import type { Units } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { el, setText } from '../systems/dom';
import { parseLength, toDisplay } from '../units';
import type { InteriorPanel } from './deps';

/** A labeled row: the name on the left, the control on the right. */
export function field(name: string, control: HTMLElement, tip?: string): HTMLElement {
  const row = el('div', 'ifield');
  const label = el('span', 'name', name);
  if (tip) row.title = tip;
  row.append(label, control);
  for (const c of [control, ...control.querySelectorAll('input, select, textarea')]) if (c.matches('input, select, textarea') && !c.hasAttribute('aria-label') && !c.closest('label')) c.setAttribute('aria-label', name);
  return row;
}

/** A button that leaves the keys with the view. */
export function button(text: string, run: () => void, cls?: string): HTMLButtonElement {
  const b = el('button', cls, text);
  b.type = 'button';
  b.addEventListener('mousedown', (e) => e.preventDefault());
  b.addEventListener('click', run);
  return b;
}

/** Grays a button and says why as its tooltip; `why` null: it can be pressed. */
export function gray(b: HTMLButtonElement, why: string | null, tip = ''): void {
  b.disabled = why !== null;
  b.title = why ?? tip;
}

export interface TypedFieldOptions<K> {
  /** Enters `text` for `of`: null when it was taken, else why not, shown under the field while the text stays. */
  take(text: string, of: K): string | null;
  /** The unit after the value. */
  unit?(): string;
  multiline?: boolean;
  placeholder?: string;
}

/** A text field of `K`, the thing its value is of. */
export class TypedField<K> {
  readonly element = el('div', 'typed');
  readonly input: HTMLInputElement | HTMLTextAreaElement;
  private readonly unit = el('span', 'unit');
  private readonly line = el('p', 'refused');
  private of: K | null = null;
  private shown = '';
  /** Typed since it was last entered or shown. */
  private dirty = false;

  constructor(private readonly o: TypedFieldOptions<K>) {
    this.input = o.multiline ? el('textarea') : el('input');
    if (this.input instanceof HTMLInputElement) this.input.type = 'text';
    if (o.placeholder) this.input.placeholder = o.placeholder;
    this.line.setAttribute('role', 'alert');
    this.line.hidden = true;
    const box = el('span', 'num');
    box.append(this.input, ...(o.unit ? [this.unit] : []));
    this.element.append(box, this.line);
    this.input.addEventListener('input', () => {
      this.dirty = this.input.value !== this.shown;
      this.refuse(null);
    });
    this.input.addEventListener('change', () => this.enter());
    this.input.addEventListener('keydown', (e) => {
      const k = e as KeyboardEvent;
      if (k.key === 'Enter' && !(o.multiline && !k.ctrlKey)) this.input.blur();
      else if (k.key === 'Escape') {
        this.revert();
        this.input.blur();
        k.stopPropagation();
      }
    });
  }

  /** Whether something is typed and not entered. */
  get typing(): boolean {
    return this.dirty;
  }

  /** Shows `text`, the value of `of`. What is being typed for the same thing stays; for another it is entered first. */
  show(text: string, of: K, off: string | null = null): void {
    if (this.dirty && this.of !== null && this.of !== of) this.enter();
    // Text that wasn't taken belongs to what is no longer shown.
    if (this.of !== of) {
      this.dirty = false;
      this.refuse(null);
    }
    this.of = of;
    this.shown = text;
    this.input.disabled = off !== null;
    this.input.title = off ?? '';
    if (this.o.unit) setText(this.unit, this.o.unit());
    if (!this.dirty && this.input.value !== text) this.input.value = text;
  }

  /** Enters what is typed now. */
  enter(): void {
    if (!this.dirty || this.of === null) return;
    // Taken first: `take` may show the field again before it returns.
    this.dirty = false;
    const why = this.o.take(this.input.value, this.of);
    this.refuse(why);
    if (why !== null) this.dirty = true;
  }

  /** Puts the value shown back in place of what was typed. */
  revert(): void {
    this.dirty = false;
    this.input.value = this.shown;
    this.refuse(null);
  }

  focus(): void {
    this.input.focus();
    this.input.select();
  }

  private refuse(why: string | null): void {
    this.input.classList.toggle('bad', why !== null);
    this.input.setAttribute('aria-invalid', String(why !== null));
    this.line.hidden = why === null;
    setText(this.line, why ?? '');
  }
}

/** A length as a field shows it: in the unit, at most three decimals, no unit after it. */
export function lengthText(ft: number, u: Units): string {
  return String(Number(toDisplay(ft, u).toFixed(3)));
}
/** A field's length in feet, over 0; or why it is none. */
export function typedLength(text: string, u: Units): number | string {
  const ft = parseLength(text, u);
  if (ft === null) return TEXT.units.notALength(text);
  return ft > 0 ? ft : TEXT.interior.room.overZero;
}

/** A switch that can stand between on and off when several rooms differ. */
export class Check {
  readonly element = el('label', 'icheck');
  readonly box = el('input');

  constructor(label: string, set: (on: boolean) => void, tip?: string) {
    this.box.type = 'checkbox';
    if (tip) this.element.title = tip;
    this.element.append(this.box, document.createTextNode(label));
    this.box.addEventListener('change', () => set(this.box.checked));
  }
  show(on: boolean | 'mixed', off: string | null = null): void {
    this.box.indeterminate = on === 'mixed';
    this.box.checked = on === true;
    this.box.disabled = off !== null;
    if (off !== null) this.element.dataset.off = '';
    else delete this.element.dataset.off;
  }
}

/** A list of choices; a value that isn't one of them, or several, shows as an entry nobody can pick. */
export class Choice<V extends string> {
  readonly element = el('select');
  private key = '';

  constructor(set: (v: V) => void) {
    this.element.addEventListener('change', () => set(this.element.value as V));
  }
  show(list: readonly { readonly value: V; readonly label: string }[], now: V | 'mixed' | null, off: string | null = null, none: string = TEXT.interior.room.mixed): void {
    const known = now !== null && list.some((x) => x.value === now);
    const key = JSON.stringify([list, known, none]);
    // Made again only when the entries differ, so an open list isn't closed by an update.
    if (key !== this.key) {
      this.key = key;
      const entry = (value: string, label: string): HTMLOptionElement => Object.assign(document.createElement('option'), { value, textContent: label });
      const options = list.map((x) => entry(x.value, x.label));
      if (!known) options.unshift(Object.assign(entry('', none), { disabled: true, hidden: true }));
      this.element.replaceChildren(...options);
    }
    this.element.value = known ? now : '';
    this.element.disabled = off !== null;
    this.element.title = off ?? '';
  }
}

/** Runs `fn` once the calls have stopped for `ms`: for what is worked out from the whole ship after each step. */
export class Settled {
  private timer: ReturnType<typeof setTimeout> | null = null;
  constructor(private readonly fn: () => void, private readonly ms = 300) {}
  again(): void {
    this.stop();
    this.timer = setTimeout(() => {
      this.timer = null;
      this.fn();
    }, this.ms);
  }
  stop(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }
}

/** The value all of `of` share, 'mixed' when they differ. */
export function shared<T, V>(of: readonly T[], read: (x: T) => V): V | 'mixed' {
  const first = read(of[0]!);
  return of.every((x) => read(x) === first) ? first : 'mixed';
}

/** The part of a panel that stands in another group of the column: the panel fills it, shows it and hides it. */
export function hiddenPanel(cls: string): InteriorPanel {
  const element = el('div', cls);
  element.hidden = true;
  return { element, update: () => undefined, dispose: () => element.remove() };
}
