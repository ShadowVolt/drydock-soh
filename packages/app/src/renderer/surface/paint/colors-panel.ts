// SPDX-License-Identifier: MIT
// Design colors (SurfaceEntry.colors, edit setDesignColors): the swatches wherever a color is chosen, and the list in the
// Screen styles and colors group where they are added, changed and removed. A color that something uses is changed only after the question
// whether those follow it. A picker drag is one step, made when the picker lets go.
//
// Prior art: the document swatches of drawing programs, and Figma's "this style is used in N places" before a change.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import { hexOf, selectBy } from '../../model/edit-menus';
import { noAnswer } from '../../core-log';

type Rgb8 = readonly [number, number, number];

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text = ''): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export const rgbOf = (hex: string): [number, number, number] => [1, 3, 5].map((k) => parseInt(hex.slice(k, k + 2), 16)) as [number, number, number];

export const designColors = (c: api.Companion): readonly (readonly [string, Rgb8])[] => Object.entries(c.surface?.colors ?? {});

/** A color as a recipe or a fill has it, as `#rrggbb`: its own, or the design color of its name. */
export function hexOfColor(c: api.Companion, color: api.TextRecipe['color']): string {
  const rgb = 'rgba' in color ? color.rgba : (c.surface?.colors?.[color.name] ?? [128, 128, 128]);
  return hexOf([rgb[0]!, rgb[1]!, rgb[2]!]).toLowerCase();
}

/** One button a design color, `on` the one in use. Null while the design has none. */
export function swatches(c: api.Companion, on: string | null, pick: (name: string, rgb: Rgb8) => void): HTMLElement | null {
  const all = designColors(c);
  if (!all.length) return null;
  const row = el('span', 'sw-row');
  row.setAttribute('role', 'group');
  row.setAttribute('aria-label', TEXT.surface.sheets.colors.heading);
  for (const [name, rgb] of all) {
    const b = el('button', name === on ? 'sw on' : 'sw');
    b.type = 'button';
    b.style.background = hexOf([...rgb]);
    b.title = name;
    b.setAttribute('aria-label', name);
    b.setAttribute('aria-pressed', String(name === on));
    b.addEventListener('click', (e) => {
      e.preventDefault();
      pick(name, rgb);
    });
    row.append(b);
  }
  return row;
}

/** A color for a recipe: a design color by name, or one of its own. */
export function colorChoice(c: api.Companion, key: string, label: string, now: api.TextRecipe['color'], set: (v: api.TextRecipe['color']) => void): HTMLElement {
  const box = el('span', 'sh-color');
  const own = el('input');
  own.type = 'color';
  own.value = hexOfColor(c, now);
  own.dataset.key = key;
  own.setAttribute('aria-label', label);
  own.title = 'rgba' in now ? label : now.name;
  own.addEventListener('input', () => {
    const [r, g, b] = rgbOf(own.value);
    set({ rgba: [r, g, b, 'rgba' in now ? now.rgba[3] : 255] });
  });
  box.append(own);
  const row = swatches(c, 'name' in now ? now.name : null, (name) => {
    own.value = hexOfColor(c, { name });
    set({ name });
  });
  if (row) box.append(row);
  const field = el('div', 'sh-field');
  field.append(el('span', 'sh-label', label), box);
  return field;
}

/** How many sheet layers and faces use design color `name`, so the question before a change can say. */
export function colorUses(d: api.Design, c: api.Companion, name: string): { layers: number; faces: number } {
  // A color is the name and nothing else; a strip has a name too, among its other fields.
  const named = JSON.stringify({ name });
  const layers = Object.values(c.surface?.stacks ?? {}).reduce((n, s) => n + s.layers.filter((l) => JSON.stringify([l.fill, l.strips, l.text, l.screen]).includes(named)).length, 0);
  const rgb = c.surface?.colors?.[name];
  let faces = 0;
  if (rgb) {
    try {
      faces = selectBy(d, c, { paint: [rgb[0], rgb[1], rgb[2]] }).reduce((n, x) => n + (Array.isArray(x.faces) ? x.faces.length : 0), 0);
    } catch (err) {
      noAnswer('the faces of a color', err);
    }
  }
  return { layers, faces };
}

export interface ColorsDeps {
  host(): DocumentHost;
  commit(label: string, edits: readonly api.Edit[], on: DocumentHost): Promise<boolean>;
  ask(message: string, buttons: string[]): Promise<number>;
}

/** A name no color has yet: "Color 1", "Color 2". */
export function freeColorName(c: api.Companion): string {
  const had = new Set(designColors(c).map(([n]) => n));
  for (let i = 1; ; i++) if (!had.has(TEXT.surface.sheets.colors.name(i))) return TEXT.surface.sheets.colors.name(i);
}

/** Sets or removes design color `name`, asking first whether what uses it follows. */
export async function changeColor(d: ColorsDeps, name: string, to: Rgb8 | null): Promise<boolean> {
  const t = TEXT.surface.sheets.colors;
  const h = d.host();
  let repaint = false;
  if (h.companion.surface?.colors?.[name]) {
    const uses = colorUses(h.design, h.companion, name);
    if (uses.layers + uses.faces > 0 && to !== null) {
      const n = await d.ask(t.follow(name, uses.layers, uses.faces), [t.update, t.colorOnly, TEXT.surface.sheets.cancel]);
      if (n !== 0 && n !== 1) return false;
      repaint = n === 0;
    }
  }
  if (d.host() !== h) return false;
  return d.commit(to === null ? t.removeStep(name) : t.setStep(name), [api.setDesignColors({ [name]: to }, { repaint })], h);
}

export class ColorsPanel {
  readonly element = el('div', 'colors');
  private shown = '';

  constructor(private readonly d: ColorsDeps) {
    this.refresh();
  }

  refresh(): void {
    const t = TEXT.surface.sheets.colors;
    const h = this.d.host();
    const all = designColors(h.companion);
    // Rows are kept while nothing changed: a picker open on one stays.
    const now = JSON.stringify(all);
    if (now === this.shown) return;
    this.shown = now;
    const rows = all.map(([name, rgb]) => {
      const row = el('div', 'sw-item');
      const i = el('input');
      i.type = 'color';
      i.value = hexOf([...rgb]).toLowerCase();
      i.setAttribute('aria-label', t.change(name));
      i.title = t.change(name);
      i.addEventListener('change', () => {
        void changeColor(this.d, name, rgbOf(i.value)).then((ok) => {
          if (!ok) i.value = hexOf([...rgb]).toLowerCase();
        });
      });
      const gone = el('button', 'sh-mini', t.remove);
      gone.type = 'button';
      gone.title = t.removeTip;
      gone.addEventListener('click', () => void changeColor(this.d, name, null));
      row.append(i, el('span', 'sw-name', name), gone);
      return row;
    });
    const add = el('button', '', t.add);
    add.type = 'button';
    add.title = t.addTip;
    add.addEventListener('click', () => void changeColor(this.d, freeColorName(this.d.host().companion), [128, 128, 128]));
    this.element.replaceChildren(el('h4', 'sh-heading', t.heading), ...rows, add);
  }
}
