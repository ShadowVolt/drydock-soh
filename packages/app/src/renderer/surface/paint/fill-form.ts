// SPDX-License-Identifier: MIT
// The picked fill layer's own controls, under its opacity, blend and mask: one color or a gradient, the colors, and which way
// it runs. Every choice is one undo step at once, as the blend is; a color is one when its picker lets go, and one plain
// color shows on the ship while the picker is open. What a choice makes of the fill is fill-rules.ts's.
//
// Prior art: the fill layers of Krita and Substance Painter: added gray over everything, set in the layer's properties,
// and held to a place by the layer's mask.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { colorChoice } from './colors-panel';
import { asKind, fitted, gradientToward, isGradient, kindOfFill, withColor, type Fill, type FillColor, type FillKind } from './fill-rules';
import type { Toward } from './mask-rules';

export interface FillFormDeps {
  host(): { readonly design: api.Design; readonly companion: api.Companion };
  /** Makes the step: layer `layer` of texture `texture` gets `fill`. */
  change(texture: string, layer: string, fill: Fill): void;
  /** Shows the layer with `fill` before it is a step; null takes that back. */
  preview(texture: string, layer: string, fill: Fill | null): void;
  say(why: string): void;
  /** Gives the Layers list the keys. */
  keysToList(): void;
}

const KINDS: readonly FillKind[] = ['color', 'linear', 'radial'];
const TOWARD: readonly Exclude<Toward, 'other'>[] = ['up', 'down', 'fore', 'aft', 'port', 'starboard'];
/** How soon after a key press a change still counts as made by that key, in milliseconds (as the blend menu's). */
const KEY_MS = 400;

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text = ''): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export class FillForm {
  readonly element = el('div', 'ly-fill');
  /** What the controls were made for: they are made again only when it is another, so an open picker stays. */
  private made = '';
  private on: object | null = null;
  /** The color under an open picker, not a step yet. */
  private picking: { readonly texture: string; readonly layer: string } | null = null;
  private keyAt = -Infinity;

  constructor(private readonly d: FillFormDeps) {
    this.element.setAttribute('role', 'group');
    this.element.setAttribute('aria-label', TEXT.surface.layers.fill.title);
    this.element.hidden = true;
    this.element.addEventListener('keydown', () => (this.keyAt = Date.now()));
    this.element.addEventListener('pointerdown', () => (this.keyAt = -Infinity));
  }

  /** Shows layer `l` of texture `texture`; hidden for a layer that is no fill, or none. */
  show(texture: string, l: api.PaintLayer | null, off: boolean): void {
    const fill = l?.kind === 'fill' ? l.fill : undefined;
    this.element.hidden = !fill;
    const h = this.d.host();
    const key = l && fill ? JSON.stringify([texture, l.id, fill, h.companion.surface?.colors ?? null, off]) : '';
    if (key === this.made && this.on === h) return;
    this.made = key;
    this.on = h;
    this.drop();
    // The keys stay on the control they were on, which is made anew: lost to the page, Delete would mean a part.
    const held = document.activeElement as HTMLElement | null;
    const had = held && this.element.contains(held) ? (held.dataset.key ?? '') : null;
    this.element.replaceChildren(...(l && fill ? this.controls(texture, l.id, fill) : []));
    for (const x of this.element.querySelectorAll<HTMLInputElement>('input, select, button')) x.disabled = off;
    if (had === null) return;
    const again = had && Date.now() - this.keyAt <= KEY_MS ? this.element.querySelector<HTMLElement>(`[data-key="${had}"]`) : null;
    if (again) again.focus({ preventScroll: true });
    else this.d.keysToList();
  }

  /** Takes back the color of a picker that closed with no choice. */
  private drop(): void {
    const p = this.picking;
    this.picking = null;
    if (p) this.d.preview(p.texture, p.layer, null);
  }

  private controls(texture: string, layer: string, fill: Fill): HTMLElement[] {
    const t = TEXT.surface.layers.fill;
    const { companion } = this.d.host();
    const on = this.on;
    // A choice that reaches here after another design opened is for a layer that isn't there.
    const set = (to: Fill | string, back?: () => void): void => {
      if (this.d.host() !== on) return;
      if (typeof to !== 'string') return this.d.change(texture, layer, to);
      back?.();
      this.d.say(to);
    };
    const select = <T extends string>(key: string, words: { readonly label: string; readonly tip: string }, names: Readonly<Record<T, string>>, values: readonly T[], now: T, make: (v: T) => Fill | string): HTMLElement => {
      const s = el('select');
      s.dataset.key = key;
      s.title = words.tip;
      s.setAttribute('aria-label', words.label);
      for (const v of values) s.append(new Option(names[v], v));
      s.value = now;
      s.addEventListener('change', () => set(make(s.value as T), () => (s.value = now)));
      const f = el('label', 'sh-field');
      f.append(el('span', 'sh-label', words.label), s);
      return f;
    };
    const color = (key: string, label: string, at: 0 | 1, now: FillColor): HTMLElement => {
      let last: FillColor | null = null;
      const f = colorChoice(companion, key, label, now, (v) => {
        if ('name' in v) return set(withColor(fill, at, v));
        last = v;
        // A gradient is laid out by the document's own thread, so it follows when the picker closes.
        if (isGradient(fill) || this.d.host() !== on) return;
        this.picking = { texture, layer };
        this.d.preview(texture, layer, v);
      });
      const own = f.querySelector('input')!;
      own.addEventListener('change', () => {
        const to = last;
        last = null;
        if (!to || JSON.stringify(to) === JSON.stringify(now)) return this.drop();
        // The step takes the preview over, and takes it back once it is made.
        this.picking = null;
        set(withColor(fill, at, to));
      });
      const closed = (): void => {
        last = null;
        this.drop();
      };
      own.addEventListener('cancel', closed);
      own.addEventListener('blur', closed);
      return f;
    };
    const h = this.d.host();
    const out = [select('fill-kind', t.kind, t.kinds, KINDS, kindOfFill(fill), (k) => asKind(h, texture, fill, k))];
    if (!isGradient(fill)) return [...out, color('fill-color', t.color, 0, fill)];
    const round = fill.kind === 'radial';
    if (!round) {
      const way = gradientToward(fill);
      out.push(select<Toward>('fill-toward', t.toward, TEXT.surface.layers.mask.towards, way === 'other' ? [...TOWARD, 'other'] : TOWARD, way, (v) => (v === 'other' ? fill : fitted(h, texture, fill, v))));
    }
    out.push(color('fill-color', round ? t.middle : t.from, 0, fill.colors[0]), color('fill-color-2', round ? t.rim : t.to, 1, fill.colors[1]));
    const fit = el('button', '', t.fit);
    fit.type = 'button';
    fit.dataset.key = 'fill-fit';
    fit.title = t.fitTip;
    fit.addEventListener('click', () => set(fitted(this.d.host(), texture, fill)));
    return [...out, fit];
  }
}
