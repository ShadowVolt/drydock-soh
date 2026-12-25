// SPDX-License-Identifier: MIT
// The trim sheet by hand (surface/sheets): a picture strip starts at the picture's shape, Map says a tall face in few words,
// a text is put on a strip by its name over the whole width of the sheet, and a new sheet says once when it takes a slot.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { costLines, listed, type SheetsDeps } from '../src/renderer/surface/sheets/form';
import { ScreenEditor } from '../src/renderer/surface/sheets/screen-editor';
import { TextEditor } from '../src/renderer/surface/sheets/text-editor';
import { mapNotes, TrimEditor, trimOf } from '../src/renderer/surface/sheets/trim-editor';
import { TEXT } from '../src/shared/text';
import { formatLength } from '../src/renderer/units';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
// Test-only deep import: a small PNG for a picture.
import { encodePng } from '../../../tools/test/png';

const strip = (name: string, heightFt: number): api.StripInput => ({ name, kind: 'band', heightFt, color: { rgba: [90, 90, 90, 255] }, lines: [] });

type State = { design: api.Design; companion: api.Companion };
const after = (s: State, edits: readonly api.Edit[]): State & { notes: readonly string[] } => {
  const cmd = edits.length === 1 ? api.commandOf(edits[0]!) : api.commandOfEdits(edits, 'x');
  const r = cmd.run(s.design as never, s.companion as never) as { design: api.Design; change: { notes?: readonly string[] } };
  const companion = (cmd as unknown as { companion(c: api.Companion, d: api.Design): api.Companion }).companion(s.companion, r.design);
  return { design: r.design, companion, notes: r.change.notes ?? [] };
};

const empty = (): State => ({ design: api.newDesign('spacecraft', 'T'), companion: api.EMPTY_COMPANION });
const sheeted = () => after(empty(), [api.setTrimSheet(null, { name: 'Trim sheet', strips: [strip('Dock', 3), strip('Label', 1.5)] })]);

function deps(state: State, sources: api.SurfaceSources = {}): SheetsDeps {
  return {
    host: () => state as never,
    chosen: () => null,
    choose: () => undefined,
    status: () => undefined,
    units: () => 'ft',
    commit: async () => true,
    sources: async () => sources,
    faces: () => [],
    ask: async () => 0,
  };
}

describe('a trim sheet by hand', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  const open = (form: { element: HTMLElement; start(): void }) => {
    form.start();
    const el = form.element as unknown as FakeEl;
    const field = (key: string): FakeEl => el.querySelector(`[data-key="${key}"]`)!;
    const type = (key: string, value: string, event = 'input'): void => {
      field(key).value = value;
      field(key).fire(event);
    };
    return { el, field, type };
  };

  it('a strip takes a picture from the library itself, in a design that has none in its list', async () => {
    let s = empty();
    const asked: string[] = [];
    const png = encodePng(8, 2, new Uint8Array(8 * 2 * 3).fill(200));
    const d: SheetsDeps = {
      ...deps(s),
      host: () => s as never,
      addPicture: () => async (from) => {
        asked.push(from);
        s = after(s, [api.addTexture({ png, file: 'textures/weave.png' })]);
        return api.surfaceOf(s.design, s.companion).textures.find((t) => t.name === 'weave')!.id;
      },
    };
    const form = new TrimEditor(d, () => undefined, null);
    const x = open(form);
    x.el.all().find((b) => b.textContent === TEXT.surface.sheets.trim.pictureFrom.library)!.click();
    await new Promise((r) => setTimeout(r, 0));
    expect(asked).toEqual(['library']);
    const field = x.el.querySelectorAll('[data-key]').find((e) => e.dataset.key!.startsWith('pic-'))!;
    expect(field.children.find((o) => o.value === field.value)!.textContent).toBe('weave');
    form.dispose();
  });

  it('a display is put on picked faces, and not on a whole part that faces every way', () => {
    const d = api.applyEdit(api.newDesign('spacecraft', 'T'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 1, 3]) })).design;
    const s: State = { design: d, companion: api.EMPTY_COMPANION }, part = d.parts.at(-1)!.id;
    const on = (faces: api.UvSelection[]): unknown => {
      const form = new ScreenEditor({ ...deps(s), faces: () => faces }, () => undefined, { texture: null, layer: null });
      const change = form['change']() as { edits: readonly api.Edit[] };
      form.dispose();
      return (change.edits[0]!.args[1] as api.NewScreen).on;
    };
    expect(on([{ part, faces: [0] }])).toEqual([{ part, faces: [0] }]);
    expect(on([{ part, faces: 'all', state: 'all' }])).toBeUndefined();
  });

  it("a picture strip starts at the picture's shape, and its width follows the height until one is typed", async () => {
    const png = encodePng(8, 2, new Uint8Array(8 * 2 * 3).fill(200));
    const s = after(empty(), [api.addTexture({ png, file: 'textures/sign.png' })]);
    const id = api.surfaceOf(s.design, s.companion).textures.find((t) => t.name === 'sign')!.id;
    const form = new TrimEditor(deps(s, { [id]: png }), () => undefined, null);
    const x = open(form);
    const key = x.el.querySelectorAll('[data-key]').map((e) => e.dataset.key!).find((k) => k.startsWith('pic-'))!.slice(4);
    x.type(`pic-${key}`, id, 'change');
    await new Promise((r) => setTimeout(r, 0));
    expect(x.field(`pw-${key}`).value).toBe('4');
    x.type(`h-${key}`, '2');
    expect(x.field(`pw-${key}`).value).toBe('8');
    x.type(`pw-${key}`, '5');
    x.type(`h-${key}`, '3');
    expect(x.field(`pw-${key}`).value).toBe('5');
    form.dispose();
  });

  it('a face taller than its strip is said short, in the strip\'s name, with the way out', () => {
    const wall = { ...empty(), design: api.applyEdits(empty().design, [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [4, 1, 9]) })]).design };
    const s = after(wall, [api.setTrimSheet(null, { name: 'Trim sheet', strips: [strip('Dock', 3)] })]);
    const texture = api.surfaceOf(s.design, s.companion).textures.find((t) => t.name === 'Trim sheet')!.id;
    const dock = trimOf(s.companion, texture)!.strips[0]!.id;
    const faces = [{ part: 1, faces: [0, 1, 2, 3, 4, 5] }];
    const tall = after(s, [api.mapToStrip(faces, texture, dock)]).notes;
    const said = mapNotes(tall, 'ft');
    expect(said).toContain(TEXT.surface.sheets.trim.stretched('Dock', formatLength(3, 'ft'), formatLength(4, 'ft'), 6));
    expect(said).toContain(TEXT.surface.sheets.strips.lays.proportions);
    expect(said).not.toMatch(/keepProportions|strip-1/);
    const kept = mapNotes(after(s, [api.mapToStrip(faces, texture, dock, { keepProportions: true })]).notes, 'ft');
    expect(kept).toBe(TEXT.surface.sheets.trim.madeLarger('Dock', formatLength(3, 'ft'), formatLength(9, 'ft'), 6, '3'));
    expect(kept).not.toMatch(/keepProportions|strip-1/);
    // Laid at their own size and cut for it: what was done, in short.
    expect(mapNotes(['cut 20 faces of Mesh, Aft into 60', '60 faces laid along Dock of Trim sheet, which comes again every 4.89 ft, on from the faces beside them.'], 'm')).toBe(`${TEXT.surface.sheets.strips.wereCut(20, 60)} ${TEXT.surface.sheets.strips.laidOn(60, 'Dock')}`);
  });

  it('a new text goes on a strip by its name, over the width the sheet will have', () => {
    const s = sheeted();
    const texture = api.surfaceOf(s.design, s.companion).textures.find((t) => t.name === 'Trim sheet')!.id;
    const sheet = trimOf(s.companion, texture)!;
    const narrow = s.companion.surface!.stacks![(sheet.texture.source as { stack: string }).stack]!.size;
    const form = new TextEditor(deps(s), () => undefined, { texture, layer: null });
    const x = open(form);
    expect(x.el.text()).toContain(TEXT.surface.sheets.text.widens(formatLength(narrow[0] / sheet.recipe.pxPerFt, 'ft'), narrow[0], Number(x.field('rect2').value)));
    expect(Number(x.field('rect2').value)).toBeGreaterThan(narrow[0]);
    x.type('strip', sheet.strips[1]!.id, 'change');
    const rect = [0, 1, 2, 3].map((k) => Number(x.field(`rect${k}`).value));
    expect(rect[2]).toBeGreaterThan(narrow[0]);
    // As core lays it on the widened sheet: the second strip's rows, from side to side.
    const change = (form as unknown as { change(): { edits: api.Edit[] } }).change();
    const done = after(s, change.edits);
    const stack = done.companion.surface!.stacks![(sheet.texture.source as { stack: string }).stack]!;
    expect(stack.layers.at(-1)!.text!.rect).toEqual([0, rect[1], stack.size[0], rect[3]]);
    form.dispose();
  });

  it('a new sheet says once that it takes a slot when faces are put on it', () => {
    const s = sheeted();
    const texture = api.surfaceOf(s.design, s.companion).textures.find((t) => t.name === 'Trim sheet')!.id;
    const lines = costLines(listed(empty()), s.companion, texture);
    expect(lines).toContain(TEXT.surface.sheets.cost.slotLater);
    expect(lines).not.toContain(TEXT.surface.sheets.cost.noNewSlot);
    expect(s.notes.join(' ')).toContain(' It goes on a slot of its own when the first faces are put on a strip.');
  });
});
