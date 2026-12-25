// SPDX-License-Identifier: MIT
// The lettering editor: a line of text, its font (the two Drydock carries, or a font file), color and alignment, on a
// sheet's layers. Apply makes one step: the layer changed, or a new text layer. Also the font menu, which the own screen
// style uses too.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { noAnswer } from '../../core-log';
import { formatLength } from '../../units';
import { colorChoice } from '../paint/colors-panel';
import { button, DraftForm, el, endTrial, sizeOf, trial, type Change, type SheetsDeps } from './form';
import { stripRows, trimOf } from './trim-editor';

/** Font files picked this session and not yet named by the design, by hash. */
const picked = new Map<string, string>();

const keyOf = (f: api.FontName): string => (typeof f === 'string' ? f : f.sha256);

/** The fonts to choose from: the built-in two, the design's font files and the ones picked, and `now` whatever it is. */
export function fontsOf(c: api.Companion, now: api.FontName): readonly (readonly [string, string, api.FontName])[] {
  const t = TEXT.surface.sheets.fonts;
  const files = new Map<string, string>(picked);
  try {
    for (const f of api.fontFiles(c)) files.set(f.sha256, f.file);
  } catch (err) {
    noAnswer('the font files', err);
  }
  if (typeof now !== 'string') files.set(now.sha256, now.file);
  return [['lcars', t.lcars, 'lcars'], ['sans', t.sans, 'sans'], ...[...files].map(([sha256, file]) => [sha256, file, { file, sha256 }] as const)];
}

/** A button that brings in a font file, where the window can. */
export function fontButton(d: SheetsDeps, take: (f: api.FontName) => void): HTMLElement[] {
  if (!d.pickFont) return [];
  const t = TEXT.surface.sheets.fonts;
  return [
    button(t.file, t.fileTip, () => {
      void d.pickFont!().then((got) => {
        if (!got.ok) {
          if (got.reason !== 'cancelled') d.status(got.reason, 'problem');
          return;
        }
        picked.set(got.sha256, got.file);
        take({ file: got.file, sha256: got.sha256 });
      });
    }),
  ];
}

export interface TextAt {
  readonly texture: string;
  /** The layer edited; null for a new one. */
  readonly layer: string | null;
}

/**
 * A trim sheet as narrow as its patterns allow is made wide before anything goes over its strips, or a text would come
 * again every few inches (core's keep_wide): the sheet's size then, or null when a new text leaves it as it is.
 */
function widening(d: SheetsDeps, at: TextAt): readonly [number, number] | null {
  const h = d.host();
  if (at.layer !== null || trimOf(h.companion, at.texture)?.recipe.widthFt !== 'auto') return null;
  const run = trial(h, [api.addLayer(at.texture, { kind: 'text', text: { text: 'x' } } as unknown as Parameters<typeof api.addLayer>[1])]);
  if (!('design' in run)) return null;
  const to = sizeOf(run.companion, at.texture);
  endTrial(run, h.design);
  return to && to[0] !== sizeOf(h.companion, at.texture)?.[0] ? to : null;
}

/** The recipe of a new line of text over the whole sheet, as addLayer defaults it. `wider`: the sheet's size once the text is on it, when that isn't its size now. */
function fresh(c: api.Companion, texture: string, wider: readonly [number, number] | null): api.TextRecipe {
  const size = wider ?? sizeOf(c, texture);
  // With no size to go by, no box is sent, and the line takes the whole sheet.
  return { text: TEXT.surface.sheets.text.newText, font: 'sans', color: { rgba: [255, 255, 255, 255] }, rect: size ? [0, 0, size[0], size[1]] : [0, 0, 0, 0], align: 'center', hard: false };
}

function draftOf(c: api.Companion, at: TextAt, wider: readonly [number, number] | null = null): api.TextRecipe | null {
  const t = c.surface?.textures.find((x) => x.id === at.texture);
  if (!t) return null;
  if (at.layer === null) return fresh(c, at.texture, wider);
  if (!('stack' in t.source)) return null;
  return c.surface!.stacks?.[t.source.stack]?.layers.find((l) => l.id === at.layer)?.text ?? null;
}

export class TextEditor extends DraftForm<api.TextRecipe> {
  constructor(d: SheetsDeps, done: () => void, private readonly at: TextAt) {
    const t = TEXT.surface.sheets.text;
    const wider = widening(d, at);
    super(d, done, at.layer === null ? t.newTitle : t.title, draftOf(d.host().companion, at, wider)!, at.layer === null ? t.create : TEXT.surface.sheets.apply);
    this.wider = wider;
  }

  private readonly wider: readonly [number, number] | null;

  /** On a trim sheet: its strips by name, one of which gives the box, and what a new text does to the sheet's width. */
  private onStrip(): HTMLElement[] {
    const t = TEXT.surface.sheets.text;
    const c = this.d.host().companion;
    const sheet = trimOf(c, this.at.texture);
    const size = sizeOf(c, this.at.texture);
    if (!sheet || !size) return [];
    const rows = stripRows(sheet.strips, sheet.recipe.pxPerFt);
    const [, top, , high] = this.draft.rect;
    const now = sheet.strips.find((_, i) => rows[i]![0] === top && rows[i]![1] === high)?.id ?? '';
    const width = (this.wider ?? size)[0];
    const out: HTMLElement[] = [
      this.select('strip', t.onStrip, t.onStripTip, [['', t.noStrip], ...sheet.strips.map((s) => [s.id, s.name] as const)], now, (id) => {
        const row = rows[sheet.strips.findIndex((s) => s.id === id)];
        if (row) this.draft = { ...this.draft, rect: [0, row[0], width, row[1]] };
      }, true),
    ];
    if (this.wider) out.push(el('p', 'sh-note', t.widens(formatLength(size[0] / sheet.recipe.pxPerFt, this.d.units()), size[0], this.wider[0])));
    return out;
  }

  protected read(): api.TextRecipe | null {
    const c = this.d.host().companion;
    if (this.at.layer !== null) return draftOf(c, this.at);
    return c.surface?.textures.some((x) => x.id === this.at.texture) ? this.base : null;
  }

  protected change(): Change | string {
    const t = TEXT.surface.sheets.text;
    const v = this.draft;
    if (!v.text.trim()) return t.noText;
    const { texture, layer } = this.at;
    const { rect, ...rest } = v;
    const text = rect[2] > 0 && rect[3] > 0 ? { ...rest, rect } : rest;
    if (layer !== null) {
      return { label: t.step, edits: [api.setLayer(texture, layer, { text } as unknown as Parameters<typeof api.setLayer>[2])], texture };
    }
    const add = api.addLayer(texture, { kind: 'text', text } as unknown as Parameters<typeof api.addLayer>[1]);
    return { label: t.newStep, edits: [add], texture };
  }

  protected fields(): HTMLElement[] {
    const t = TEXT.surface.sheets.text;
    const v = this.draft;
    const c = this.d.host().companion;
    const patch = (x: Partial<api.TextRecipe>): void => {
      this.draft = { ...this.draft, ...x };
    };
    const fonts = fontsOf(c, v.font);
    const out: HTMLElement[] = [
      ...this.onStrip(),
      this.text('text', t.text, t.textTip, () => this.draft.text, (x) => patch({ text: x })),
      this.select('font', t.font, t.fontTip, fonts.map(([k, label]) => [k, label] as const), keyOf(v.font), (k) => patch({ font: fonts.find((f) => f[0] === k)![2] })),
      ...fontButton(this.d, (font) => {
        patch({ font });
        this.reshape();
      }),
      colorChoice(c, 'color', t.color, v.color, (color) => {
        patch({ color });
        this.changed();
      }),
      this.select('align', t.align, t.alignTip, [['left', t.aligns.left], ['center', t.aligns.center], ['right', t.aligns.right]], v.align, (x) => patch({ align: x as api.TextRecipe['align'] })),
      this.check('hard', t.hard, t.hardTip, v.hard, (hard) => patch({ hard })),
    ];
    if (v.rect[2] > 0 && v.rect[3] > 0) {
      const box = (k: 0 | 1 | 2 | 3, label: string): HTMLElement =>
        this.number(`rect${k}`, label, t.boxTip, 'px', () => this.draft.rect[k], (x) => {
          const rect = [...this.draft.rect] as [number, number, number, number];
          rect[k] = Math.round(x!);
          patch({ rect });
        }, k < 2 ? 0 : 1, 2048);
      out.push(el('div', 'sh-sub', t.box), this.grid(box(0, t.left), box(1, t.top), box(2, t.boxWidth), box(3, t.boxHeight)));
    }
    return out;
  }
}
