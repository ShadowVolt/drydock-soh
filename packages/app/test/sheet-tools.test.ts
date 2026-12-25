// SPDX-License-Identifier: MIT
// The Sheet group and the view tools: the form that is open when another is asked for (surface/sheets/sheets-panel.ts), the
// shape of a picture and what a tool's panel keeps when it is filled anew (mark-tool.ts), the uses of a design color.
import * as THREE from 'three';
import { withSwap } from '../src/renderer/status-message';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SheetsDeps } from '../src/renderer/surface/sheets/form';
import { pictureSize, refilled, textField, typedIn, ViewTool } from '../src/renderer/surface/sheets/mark-tool';
import { SheetForms } from '../src/renderer/surface/sheets/sheets-panel';
import { colorUses } from '../src/renderer/surface/paint/colors-panel';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { entryOfDoc, layeredDoc, stackOfDoc } from './helpers/layers-harness';

vi.mock('../src/renderer/icons', () => ({
  icon: (name: string) => Object.assign(new FakeEl('svg'), { dataset: { icon: name } }),
}));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => dom.restore());

describe('the form that is open', () => {
  it('stays as it is for its own layer, and is left for another only when the user drops what they typed', async () => {
    const d = layeredDoc();
    const add = (text: string) => api.addLayer('tex-3', { kind: 'text', text: { text } } as never);
    await d.host.edit('Text', [add('ONE'), add('TWO')]);
    const [one, two] = stackOfDoc(d.host).layers.filter((l) => l.text).map((l) => l.id);
    let answer = 1;
    const asked: string[] = [];
    const deps = {
      host: () => d.host, chosen: () => 'tex-3', choose: () => undefined, status: () => undefined, units: () => 'ft', commit: async () => true,
      sources: async () => ({}), faces: () => [], ask: async (m: string) => (asked.push(m), answer),
    } as unknown as SheetsDeps;
    const panel = new SheetForms(deps, new FakeEl('div') as never);
    const field = () => (panel.element as unknown as FakeEl).querySelector('[data-key="text"]')!;
    panel.openLayer('tex-3', one!);
    expect(field().value).toBe('ONE');
    // Untouched, it gives way without a question.
    panel.openLayer('tex-3', two!);
    expect([field().value, asked.length]).toEqual(['TWO', 0]);
    field().value = 'TWO MORE';
    field().fire('input');
    panel.openLayer('tex-3', two!);
    expect([field().value, asked.length]).toEqual(['TWO MORE', 0]);
    panel.openLayer('tex-3', one!);
    await new Promise((r) => setTimeout(r, 0));
    expect([field().value, asked.length]).toEqual(['TWO MORE', 1]);
    answer = 0;
    panel.openLayer('tex-3', one!);
    await new Promise((r) => setTimeout(r, 0));
    expect([field().value, asked.length]).toEqual(['ONE', 2]);
    panel.dispose();
  });
});

describe('the keys of a tool that outlasts its tab', () => {
  it("takes its own, and leaves those of Play, a walk, a dialog and any field but its panel's", () => {
    const took: string[] = [];
    const panel = new FakeEl('div'), own = new FakeEl('input'), other = new FakeEl('input');
    panel.append(own);
    const view = { mode: 'object', element: { dataset: {} as Record<string, string> } };
    const tool = { panel, ctx: { view, keymap: () => [] }, snapOff: false, key: (e: { code: string }) => (took.push(e.code), true), escape: () => (took.push('Esc'), true), putDown: () => undefined };
    let playing = false, dialog: object | null = null;
    const doc = globalThis.document as unknown as Record<string, unknown> & { body: Record<string, unknown> };
    doc.body.hasAttribute = () => playing;
    doc.querySelector = () => dialog;
    const saved = globalThis.HTMLElement;
    globalThis.HTMLElement = FakeEl as never;
    globalThis.HTMLInputElement = FakeEl as never;
    const press = (code: string, target: object = new FakeEl('p')): string[] => {
      took.length = 0;
      const isInput = target === own || target === other;
      globalThis.HTMLInputElement = (isInput ? FakeEl : class {}) as never;
      (ViewTool.prototype as unknown as { pressed(e: unknown): void }).pressed.call(tool, { code, target, preventDefault: () => undefined, stopPropagation: () => undefined });
      return [...took];
    };
    const had = { a: globalThis.HTMLTextAreaElement, s: globalThis.HTMLSelectElement };
    globalThis.HTMLTextAreaElement = globalThis.HTMLSelectElement = class {} as never;
    try {
      expect([press('KeyR'), press('Escape'), press('Escape', own), press('Escape', other), press('KeyR', own)]).toEqual([['KeyR'], ['Esc'], ['Esc'], [], []]);
      playing = true;
      expect([press('KeyR'), press('Escape'), press('Enter')]).toEqual([[], [], []]);
      playing = false;
      dialog = {};
      expect(press('Escape')).toEqual([]);
      dialog = null;
      view.element.dataset.walking = '1';
      expect(press('Escape')).toEqual([]);
    } finally {
      globalThis.HTMLElement = saved;
      Object.assign(globalThis, { HTMLTextAreaElement: had.a, HTMLSelectElement: had.s });
    }
  });
});

describe('the Mark tool', () => {
  it("knows a picture's shape by its slot, and by its file's first bytes while it is on none", () => {
    const d = layeredDoc({ plain: true, w: 128, h: 32 });
    const entry = entryOfDoc(d.host);
    const t = entry.textures.find((x) => x.id === 'tex-3')!;
    expect(pictureSize(d.host.design, entry, t, null)).toEqual([128, 32]);
    const png = api.generateTexture('grating', { sizePx: 64 }).png;
    const off = { ...t, place: null, source: { file: 'textures/none.png' } };
    expect(pictureSize(d.host.design, entry, off, png.slice(0, 64))).toEqual([64, 64]);
    expect(pictureSize(d.host.design, entry, off, null)).toBeNull();
  });

  it('takes its hint out of the status bar when it is put down, after a step too', () => {
    let bar = '';
    const status = withSwap((t) => void (bar = t), () => bar);
    class Tool extends ViewTool {
      protected readonly slotId = 'surface.mark';
      protected update(): void {}
      protected click(): boolean {
        return false;
      }
      protected rows(): HTMLElement[] {
        return [];
      }
      /** A hint, then what a step's commit does to the memory of it. */
      placed(): void {
        this.say('Click to place.');
        this.said = '';
        this.group = new THREE.Group();
        this.putDown(true);
      }
    }
    const view = { viewport: { invalidate: () => undefined } };
    const tool = new Tool({ status, view, slot: { closeOf: () => undefined } } as never);
    tool.placed();
    expect(bar).toBe('');
  });

  it('keeps the words being typed in its panel when the panel is filled anew, and takes them when the field is left', () => {
    const got: string[] = [];
    class Tool extends ViewTool {
      protected readonly slotId = 'surface.mark';
      protected update(): void {}
      protected click(): boolean {
        return false;
      }
      protected rows(): HTMLElement[] {
        return [textField('text', 'old', (v) => void got.push(v))];
      }
      fill(on: FakeEl): void {
        this.panel = on as never;
        this.refill();
      }
    }
    const tool = new Tool({} as never), panel = new FakeEl('div');
    tool.fill(panel);
    const field = () => panel.querySelector('[data-field="text"]')!;
    field().focus();
    field().value = 'NCC-17';
    field().fire('input');
    tool.fill(panel);
    expect([field().value, got.length]).toEqual(['NCC-17', 0]);
    field().fire('blur');
    expect(got).toEqual(['NCC-17']);
  });

  it("the picked mark's rows, filled anew, keep the words too, and a field nobody typed in shows what the design has now", () => {
    const got: string[] = [], rows = new FakeEl('div');
    const fill = (text: string, height: string) => refilled(rows as never, () => [textField('mark-text', text, (v) => void got.push(v)), textField('mark-height', height, () => undefined)]);
    const field = (name: string) => rows.querySelector(`[data-field="${name}"]`)!;
    fill('old', '2');
    field('mark-text').focus();
    fill('new', '3');
    expect([field('mark-text').value, typedIn(rows as never)]).toEqual(['new', null]);
    field('mark-text').focus();
    field('mark-text').value = 'NCC-17';
    field('mark-text').fire('input');
    fill('new', '4');
    expect([field('mark-text').value, field('mark-height').value, got.length]).toEqual(['NCC-17', '4', 0]);
    expect(typedIn(rows as never)).toBe(field('mark-text'));
    field('mark-text').fire('blur');
    expect(got).toEqual(['NCC-17']);
  });
});

it("a strip's own name is no use of the design color of that name", () => {
  const strips = (color: unknown) => ({ surface: { stacks: { s: { layers: [{ strips: { strips: [{ id: 'a', name: 'Trim', color }] } }] } } } }) as never;
  const { design } = layeredDoc().host;
  expect(colorUses(design, strips({ rgba: [1, 2, 3, 255] }), 'Trim').layers).toBe(0);
  expect(colorUses(design, strips({ name: 'Trim' }), 'Trim').layers).toBe(1);
});
