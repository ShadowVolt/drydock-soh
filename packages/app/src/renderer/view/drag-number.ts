// SPDX-License-Identifier: MIT
// The number at the pointer while a handle is dragged: of a pull, an inset, a bevel, a loop cut, a slice's plane, and of the line that the knife draws, which has two (its
// length, and Tab goes on to its angle). It shows what the panel's field shows, and what is typed meanwhile takes its place: digits, a point, a minus (which turns the
// sign round), Backspace; Enter takes it. The room tool's typed length and angle is the pattern (interior/side-guide.ts).
//
// It has the keys while it shows and lets go of them when it hides. Keys typed into a field, and those with Ctrl or Alt, are never its.
import { beginsNumber, typedOf } from '../../shared/keys';
import { leavesKeys } from '../pressed-control';
import './drag-number.css';

type Px = readonly [number, number];

/** How far from the pointer it stands, and how near the view's sides, in pixels. */
const BESIDE = 18;
const INSIDE = 6;

/** What comes after the number: '1.25 m' gives ' m'. */
const unitOf = (value: string): string => /\s*[^\d\s.,+-][^\d]*$/.exec(value)?.[0] ?? '';

/** Whether a key goes to a field that is typed in. */
function inField(t: EventTarget | null): boolean {
  if (leavesKeys(t)) return false;
  const e = t as { tagName?: string; type?: string; isContentEditable?: boolean } | null;
  const tag = e?.tagName?.toLowerCase();
  return tag === 'textarea' || tag === 'select' || (tag === 'input' && e?.type !== 'checkbox') || e?.isContentEditable === true;
}

export interface NumberUse {
  /**
   * The pointer has no button held: a digit of the top row begins a number, Esc forgets what is typed first, and Enter with nothing typed isn't taken. In a drag Esc is the
   * drag's, and Enter always takes it.
   */
  readonly loose?: boolean;
  /** With `loose`: nothing but the number is asked for, so a minus and a point begin one as well. */
  readonly asked?: boolean;
}

export class DragNumber {
  readonly element = document.createElement('div');
  /** What it shows, and what is typed, by field. */
  private values: readonly string[] = [];
  private texts: string[] = [];
  private field = 0;
  private px: Px = [0, 0];
  private loose = false;
  private asked = false;
  private tell: ((value: number | null, field: number) => void) | null = null;
  private enter: (() => void) | null = null;
  private hearing = false;

  constructor() {
    this.element.className = 'drag-number';
    this.element.hidden = true;
  }

  /** Whether something is typed, which then holds whatever the pointer does. */
  get typing(): boolean {
    return this.texts.some((t) => t !== '' && t !== undefined);
  }

  /** The number typed for field `i`, in the unit shown; null for none, or one not typed far enough to be one. */
  at(i = 0): number | null {
    const text = this.texts[i] ?? '';
    const v = Number(text);
    return text === '' || !Number.isFinite(v) ? null : v;
  }

  /** `value` beside the pointer at `px`, as the panel shows it, with its unit; two for a line. */
  show(px: Px, value: string | readonly string[], use: NumberUse = {}): void {
    this.values = typeof value === 'string' ? [value] : value;
    this.px = px;
    this.loose = use.loose === true;
    this.asked = use.asked === true;
    if (this.field >= this.values.length) this.field = 0;
    this.element.hidden = false;
    if (!this.hearing) {
      this.hearing = true;
      window.addEventListener('keydown', this.key, { capture: true });
    }
    this.draw();
  }

  /** `fn` gets each number typed while it shows, in the unit shown, and which field it is for; null when it was taken back with Backspace. */
  typed(fn: ((value: number | null, field: number) => void) | null): void {
    this.tell = fn;
  }

  /** `fn` runs at Enter: what is typed, or shown, is meant. */
  entered(fn: (() => void) | null): void {
    this.enter = fn;
  }

  /** Forgets what was typed: the next point, or the next drag. */
  clear(): void {
    this.texts = [];
    this.field = 0;
    if (!this.element.hidden) this.draw();
  }

  /** Away, with the keys and with what was typed. */
  hide(): void {
    this.element.hidden = true;
    this.texts = [];
    this.field = 0;
    if (this.hearing) window.removeEventListener('keydown', this.key, { capture: true });
    this.hearing = false;
  }

  dispose(): void {
    this.hide();
    this.tell = this.enter = null;
    this.element.remove();
  }

  private readonly key = (event: Event): void => {
    const e = event as KeyboardEvent;
    if (e.ctrlKey || e.altKey || e.metaKey || inField(e.target)) return;
    if (!this.take(e)) return;
    e.preventDefault();
    e.stopPropagation();
  };

  /** True when the key was its. */
  private take(e: KeyboardEvent): boolean {
    if (e.code === 'Tab') {
      const n = this.values.length;
      if (n < 2) return false;
      this.field = (this.field + (e.shiftKey ? n - 1 : 1)) % n;
      this.draw();
      return true;
    }
    if (e.code === 'Enter' || e.code === 'NumpadEnter') {
      if (!this.enter || (this.loose && !this.typing)) return false;
      this.enter();
      return true;
    }
    if (e.code === 'Escape') {
      if (!this.loose || !this.typing) return false;
      this.clear();
      this.tell?.(null, this.field);
      return true;
    }
    const c = typedOf(e.code);
    if (c === null) return false;
    // With no button held the view has its own keys (the numpad's views, say): only a digit of the top row begins a number then, and once begun every key goes on with it.
    if (this.loose && !this.typing && !beginsNumber(e.code, this.asked)) return false;
    const text = this.texts[this.field] ?? '';
    // Backspace with nothing typed: the key does nothing here, rather than what it does in the view.
    if (c === 'Backspace') this.texts[this.field] = text.slice(0, -1);
    else if (c === '-') this.texts[this.field] = text.startsWith('-') ? text.slice(1) : `-${text}`;
    else if (c !== '.' || !text.includes('.')) this.texts[this.field] = text + c;
    this.draw();
    this.tell?.(this.at(this.field), this.field);
    return true;
  }

  private draw(): void {
    const many = this.values.length > 1;
    this.element.replaceChildren(
      ...this.values.map((v, i) => {
        const s = document.createElement('span');
        const text = this.texts[i] ?? '';
        s.textContent = text === '' ? v : `${text}${unitOf(v)}`;
        s.classList.toggle('typed', text !== '');
        // Which of two the next digit is for.
        s.classList.toggle('on', many && i === this.field);
        return s;
      }),
    );
    this.stand();
  }

  /** Right of the pointer and under it, or on its other side where the view ends. */
  private stand(): void {
    const el = this.element;
    const box = el.parentElement;
    const place = (at: number, own: number, all: number): number => (all > 0 && at + BESIDE + own > all - INSIDE ? Math.max(INSIDE, at - BESIDE - own) : at + BESIDE);
    el.style.left = `${place(this.px[0], el.offsetWidth || 0, box?.clientWidth || 0)}px`;
    el.style.top = `${place(this.px[1], el.offsetHeight || 0, box?.clientHeight || 0)}px`;
  }
}
