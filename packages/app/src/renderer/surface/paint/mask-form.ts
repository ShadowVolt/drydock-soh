// SPDX-License-Identifier: MIT
// The form for a layer's mask, under the picked layer's controls: rules one under another (near an outer edge, in an
// inner corner, by height, by facing, on picked faces), how each goes with those before it, and rough borders. The view
// follows every change (`preview`), and Apply makes the one undo step; Cancel and Esc take it all back. What the form
// holds, and the mask it stands for, are mask-rules.ts's.
//
// Prior art: the mask generators of texture painters (an edge or dirt generator with a reach, a softness and a grunge
// over it, live in the view until it is taken), less their curvature pictures: core measures on the ship, in feet.
import type * as api from '@drydock-soh/core/api';
import type { Units } from '../../../shared/ipc';
import { TEXT } from '../../../shared/text';
import { icon } from '../../icons';
import { parseLength, toDisplay } from '../../units';
import { draftFault, draftOf, maskOf, MOST_RULES, newRule, type MaskDraft, type MaskKind, type RuleDraft, type Toward } from './mask-rules';

export interface MaskFormDeps {
  units(): Units;
  /** The faces picked in the view, by their corners; none when nothing is. */
  picked(): readonly api.FaceMark[];
  /** Shows the layer with `mask` before it is a step. */
  preview(mask: api.LayerMask): void;
  /** Makes the step: the layer gets `mask`, or none with null. */
  apply(mask: api.LayerMask | null): void;
  /** The form goes with nothing changed. */
  cancel(): void;
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text = ''): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

const KINDS: readonly MaskKind[] = ['outer-edge', 'inner-corner', 'height', 'facing', 'faces'];
const HOWS: readonly api.MaskHow[] = ['both', 'either', 'not'];
const TOWARD: readonly Toward[] = ['up', 'down', 'fore', 'aft', 'port', 'starboard'];
/** The longest reach a rule has, and the farthest height, in feet, as core has them. */
const MOST_FT = 100;
const FAR_FT = 1e6;
/** Trailing zeros say nothing in a field: "0.08", "1.5", "12". */
const plain = (v: number, digits = 3): string => String(Number(v.toFixed(digits)));

/** What a number's field takes: from its text to the value kept, or null for what it can't be. */
interface NumberField {
  readonly label: string;
  readonly tip: string;
  readonly unit: string;
  /** Empty means none, and is said by this in the field. */
  readonly none?: string;
  show(): string;
  /** Takes the text; false when it isn't one the field can hold. */
  take(text: string): boolean;
}

export class MaskForm {
  readonly element: HTMLElement;
  private readonly rules: HTMLElement;
  private readonly rough: HTMLElement;
  private readonly fault: HTMLElement;
  private readonly add: HTMLButtonElement;
  private readonly ok: HTMLButtonElement;
  private readonly draft: MaskDraft;
  /** The fields whose text can't be taken now. */
  private readonly bad = new Set<HTMLInputElement>();
  private touched: boolean;

  constructor(private readonly d: MaskFormDeps, mask: api.LayerMask | undefined, name: string) {
    const t = TEXT.surface.layers.mask;
    const painted = !!mask && 'file' in mask;
    this.draft = draftOf(mask);
    // A layer that has no such mask yet shows the first one at once.
    this.touched = !mask || painted;
    this.element = el('div', 'ly-mask-form');
    this.element.setAttribute('role', 'group');
    this.element.setAttribute('aria-label', t.title(name));
    this.element.append(el('div', 'lm-title', t.title(name)));
    if (painted) this.element.append(el('p', 'ly-note', t.painted));
    this.rules = el('div', 'lm-rules');
    this.add = this.button(t.addRule, t.addRuleTip, () => {
      this.draft.rules.push(newRule('height', 'both'));
      this.redraw();
      this.changed();
    });
    this.rough = el('div', 'lm-rough');
    this.fault = el('p', 'ly-note lm-fault');
    this.fault.setAttribute('role', 'status');
    const foot = el('div', 'lm-foot');
    this.ok = this.button(t.apply, t.applyTip, () => this.apply());
    foot.append(this.ok, this.button(t.cancel, t.cancelTip, () => this.d.cancel()));
    if (mask) foot.append(el('span', 'ly-gap'), this.button(t.remove, t.removeTip, () => this.d.apply(null)));
    this.element.append(this.rules, this.add, this.rough, el('p', 'ly-note', t.about), this.fault, foot);
    this.element.addEventListener('keydown', (e) => {
      if (e.code === 'Escape') this.d.cancel();
      else if ((e.code === 'Enter' || e.code === 'NumpadEnter') && e.target instanceof HTMLInputElement && e.target.type === 'text') this.apply();
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
    this.redraw();
    this.say();
  }

  /** The mask as the form has it, to be shown on the ship: null while nothing was changed, or it makes no sense yet. */
  get shown(): api.LayerMask | null {
    return this.touched && !this.why() ? maskOf(this.draft) : null;
  }

  /** The first field, for the keys when the form opens. */
  focus(): void {
    this.element.querySelector<HTMLElement>('select, input')?.focus({ preventScroll: true });
  }

  /** The unit shown changed: the fields say their lengths in the other one. */
  unitsChanged(): void {
    this.redraw();
    this.say();
  }

  private apply(): void {
    if (this.why()) return;
    this.d.apply(maskOf(this.draft));
  }

  private why(): string | null {
    const t = TEXT.surface.layers.mask;
    if (this.bad.size) return t.badNumber;
    const f = draftFault(this.draft);
    return f && t.faults[f];
  }

  private say(): void {
    const why = this.why();
    this.fault.hidden = why === null;
    this.fault.textContent = why ?? '';
    this.ok.disabled = why !== null;
  }

  private changed(): void {
    this.touched = true;
    this.say();
    const mask = this.shown;
    if (mask) this.d.preview(mask);
  }

  // ---------------------------------------------------------------- the pieces

  private button(text: string, tip: string, run: () => void): HTMLButtonElement {
    const b = el('button', '', text);
    b.type = 'button';
    b.title = tip;
    b.addEventListener('click', run);
    return b;
  }

  private select<T extends string>(label: string, words: Readonly<Record<T, string>>, values: readonly T[], now: T, set: (v: T) => void): HTMLSelectElement {
    const s = el('select');
    s.setAttribute('aria-label', label);
    s.title = label;
    for (const v of values) s.append(new Option(words[v], v));
    s.value = now;
    s.addEventListener('change', () => set(s.value as T));
    return s;
  }

  private number(f: NumberField): HTMLElement {
    const row = el('label', 'lm-field');
    row.title = f.tip;
    const box = el('span', 'num');
    const i = el('input');
    i.type = 'text';
    i.value = f.show();
    i.setAttribute('aria-label', f.label);
    if (f.none !== undefined) i.placeholder = f.none;
    i.addEventListener('input', () => {
      const good = f.take(i.value);
      i.classList.toggle('bad', !good);
      i.setAttribute('aria-invalid', String(!good));
      if (good) this.bad.delete(i);
      else this.bad.add(i);
      this.changed();
    });
    // What is kept is said again as the field says it, once the user is done with it.
    i.addEventListener('blur', () => {
      if (!this.bad.has(i)) i.value = f.show();
    });
    box.append(i, el('span', 'unit', f.unit));
    row.append(el('span', 'lm-label', f.label), box);
    return row;
  }

  /** A length in the unit shown, kept in feet. `none`: the field may be left empty. */
  private length(words: { readonly label: string; readonly tip: string }, get: () => number | null, set: (ft: number | null) => void, lo: number, hi: number, none?: string): HTMLElement {
    const u = this.d.units();
    return this.number({
      ...words,
      unit: u,
      ...(none === undefined ? {} : { none }),
      show: () => {
        const ft = get();
        return ft === null ? '' : plain(toDisplay(ft, u));
      },
      take: (text) => {
        if (none !== undefined && text.trim() === '') return set(null), true;
        const ft = parseLength(text.replace(',', '.'), u);
        if (ft === null || ft < lo || ft > hi) return false;
        // What the field already says isn't taken again: it is rounded, and the length kept isn't.
        const was = get();
        if (was === null || plain(toDisplay(was, u)) !== plain(toDisplay(ft, u))) set(ft);
        return true;
      },
    });
  }

  private figure(words: { readonly label: string; readonly tip: string }, unit: string, get: () => number, set: (v: number) => void, lo: number, hi: number): HTMLElement {
    return this.number({
      ...words,
      unit,
      show: () => plain(get(), 1),
      take: (text) => {
        const v = /^\s*(\d+(?:[.,]\d*)?)\s*[°%]?\s*$/.exec(text)?.[1];
        const n = v === undefined ? NaN : Number(v.replace(',', '.'));
        if (!(n >= lo && n <= hi)) return false;
        set(n);
        return true;
      },
    });
  }

  private redraw(): void {
    this.bad.clear();
    this.rules.replaceChildren(...this.draft.rules.map((r, i) => this.rule(r, i)));
    this.add.disabled = this.draft.rules.length >= MOST_RULES;
    this.drawRough();
  }

  private rule(r: RuleDraft, at: number): HTMLElement {
    const t = TEXT.surface.layers.mask;
    const box = el('div', 'lm-rule');
    const head = el('div', 'lm-head');
    // The first rule has nothing before it: it is where the layer shows, or where it doesn't.
    const hows = at === 0 ? (['both', 'not'] as const) : HOWS;
    if (at === 0 && r.how === 'either') r.how = 'both';
    head.append(
      this.select<api.MaskHow>(t.how, at === 0 ? t.firstHows : t.hows, hows, r.how, (v) => {
        r.how = v;
        this.changed();
      }),
      this.select<MaskKind>(t.kind, t.kinds, KINDS.filter((k) => k !== 'faces' || r.kind === 'faces' || !this.draft.rules.some((x) => x.kind === 'faces')), r.kind, (v) => {
        r.kind = v;
        if (v === 'faces' && !this.draft.faces.length) this.draft.faces = this.d.picked();
        this.redraw();
        this.changed();
      }),
    );
    const gone = el('button', 'ly-tool');
    gone.type = 'button';
    gone.append(icon('trash'));
    gone.title = t.removeRule;
    gone.setAttribute('aria-label', t.removeRule);
    gone.disabled = this.draft.rules.length === 1;
    gone.addEventListener('click', () => {
      this.draft.rules.splice(at, 1);
      this.redraw();
      this.changed();
    });
    head.append(gone);
    box.append(head, this.fields(r));
    return box;
  }

  private fields(r: RuleDraft): HTMLElement {
    const t = TEXT.surface.layers.mask;
    const f = el('div', 'lm-fields');
    switch (r.kind) {
      case 'outer-edge':
      case 'inner-corner':
        f.append(
          this.length(t.reach, () => r.reach, (v) => {
            // Soft all the way stays so.
            if (r.soft === r.reach) r.soft = v!;
            r.reach = v!;
          }, 0.001, MOST_FT),
          this.length(t.soft, () => Math.min(r.soft, r.reach), (v) => (r.soft = v!), 0, MOST_FT),
          this.figure(t.sharper, '°', () => r.sharper, (v) => (r.sharper = v), 1, 179),
        );
        break;
      case 'height':
        f.append(
          this.length(t.from, () => r.from, (v) => (r.from = v), -FAR_FT, FAR_FT, t.noEnd),
          this.length(t.to, () => r.to, (v) => (r.to = v), -FAR_FT, FAR_FT, t.noEnd),
          this.length(t.soft, () => r.heightSoft, (v) => (r.heightSoft = v!), 0, MOST_FT),
          this.select<'ship' | 'floor'>(t.over, t.overs, ['ship', 'floor'], r.over, (v) => {
            r.over = v;
            this.changed();
          }),
        );
        break;
      case 'facing':
        f.append(
          this.select<Toward>(t.toward, t.towards, r.toward === 'other' ? [...TOWARD, 'other'] : TOWARD, r.toward, (v) => {
            r.toward = v;
            this.changed();
          }),
          this.figure(t.within, '°', () => r.within, (v) => (r.within = v), 1, 180),
          this.figure(t.softAngle, '°', () => Math.min(r.facingSoft, r.within), (v) => (r.facingSoft = v), 0, 180),
        );
        break;
      case 'faces': {
        const n = el('span', 'lm-label', t.faceCount(this.draft.faces.length));
        f.append(
          n,
          this.button(t.usePicked, t.usePickedTip, () => {
            const faces = this.d.picked();
            // With nothing picked the ones there are stay.
            if (!faces.length) return void (n.textContent = t.nonePicked);
            this.draft.faces = faces;
            n.textContent = t.faceCount(faces.length);
            this.changed();
          }),
        );
      }
    }
    return f;
  }

  private drawRough(): void {
    const t = TEXT.surface.layers.mask;
    const d = this.draft;
    const on = el('label', 'lm-check');
    on.title = t.roughTip;
    const box = el('input');
    box.type = 'checkbox';
    box.checked = d.rough;
    box.addEventListener('change', () => {
      d.rough = box.checked;
      this.redraw();
      this.changed();
    });
    on.append(box, el('span', '', t.rough));
    this.rough.replaceChildren(on);
    if (!d.rough) return;
    const f = el('div', 'lm-fields');
    f.append(
      this.length(t.size, () => d.size, (v) => (d.size = v!), 0.01, 1000),
      this.figure(t.amount, '%', () => d.amount * 100, (v) => (d.amount = v / 100), 0, 100),
      this.button(t.again, t.againTip, () => {
        d.seed = (d.seed + 1) % 4_294_967_296;
        this.changed();
      }),
    );
    this.rough.append(f);
  }
}

/** A mask in a few words, for the button that opens the form: "Outer edges, height", "12 faces", "None". */
export function maskWords(mask: api.LayerMask | undefined): string {
  const t = TEXT.surface.layers.mask;
  if (!mask) return t.none;
  if ('file' in mask) return t.paintedShort;
  if (!mask.rules) return t.faceCount(mask.faces.length);
  return [...new Set(mask.rules.map((r) => t.kinds[r.kind]))].join(', ');
}
