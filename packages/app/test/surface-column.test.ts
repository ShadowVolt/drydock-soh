// SPDX-License-Identifier: MIT
// Surface's right column: what stands in it in each half and in which order, New, the route on one line, Lens on the shelf
// (surface/surface-workspace.ts, halves.ts, sheets/routes.ts).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { blocks, boxes, onSlot, pictured } from '../../../tools/test/designs';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { ToolSlot } from '../src/renderer/frame/tool-slot';
import { TEXT } from '../src/shared/text';
import { standsIn } from '../src/renderer/surface/halves';
import { ROUTES } from '../src/renderer/surface/sheets/routes';
import { surfaceTools } from '../src/renderer/surface/surface-tools';
import { surfaceWorkspace } from '../src/renderer/surface/surface-workspace';
import { areaWords, holdsWords } from '../src/renderer/surface/use-words';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { sampleUse } from './helpers/trim-use';

const strips = vi.hoisted(() => ({ header: null as unknown, shelf: null as unknown }));
vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));
vi.mock('../src/renderer/model/model-workspace', async (load) => ({
  ...(await load<typeof import('../src/renderer/model/model-workspace')>()),
  viewFrame: () => new FakeEl('div'),
  splitter: () => new FakeEl('div'),
  frameStrips: () => strips,
}));
vi.mock('../src/renderer/view/item-panel', () => ({
  ItemPanel: class {
    element = new FakeEl('section');
    dispose(): void {}
  },
}));
// The pane and the view have tests of their own: here the pane is open or not, and the ship is told nothing.
const beside = vi.hoisted(() => ({ open: false, has: () => beside.open, show: () => void (beside.open = true), hide: () => void (beside.open = false) }));
vi.mock('../src/renderer/view/side-pane', () => ({ sidePane: () => beside }));
vi.mock('../src/renderer/surface/ship-pointer', () => ({
  ShipPointer: class {
    changed(): void {}
    show(): void {}
    dispose(): void {}
  },
}));

const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
const col = TEXT.surface.column;

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  Object.assign(globalThis.window, { addEventListener: () => undefined, removeEventListener: () => undefined });
  Object.assign(strips, { header: new FakeEl('div'), shelf: new FakeEl('div') });
});
afterEach(() => {
  surfaceWorkspace.unmount();
  dom.restore();
});

/** The tab over a box that shows a picture, tex-3, in Materials at first. */
async function world() {
  const { d, c } = pictured(onSlot(boxes(1), 1, 2), blocks(3, 64, 128));
  const sent: { label: string; edits: readonly api.Edit[] }[] = [], said: string[] = [], picks: number[][] = [], files: string[] = [];
  const told = { half: new Set<() => void>(), pick: new Set<() => void>() };
  const report = api.paletteReport(d, c);
  const host = {
    design: d, companion: c, mark: 'm', onChange: () => () => undefined,
    paletteReport: async () => ({ ok: true as const, report: { ...report, textures: report.textures.map((x) => ({ ...x, area: 6, strips: 3, pieces: 1, found: true })) } }),
    libraryTexture: async () => ({ ok: false as const, reason: 'missing' as const }),
    trimUse: async () => ({ ok: true as const, use: sampleUse() }),
    edit: async (label: string, edits: readonly api.Edit[]) => (sent.push({ label, edits }), { kind: 'design', notes: [] }),
  };
  (globalThis.window as unknown as { drydock: Record<string, unknown> }).drydock = { textureSources: async () => ({}), pickReferenceImage: async () => (files.push('asked'), { ok: false, reason: 'cancelled' }) };
  const selection = { ids: [] as number[], lines: [] as number[], set: () => undefined, setMany: (ids: number[]) => void picks.push([...ids]), onChange: (fn: () => void) => (told.pick.add(fn), () => void told.pick.delete(fn)) };
  const half = {
    element: null, now: 'materials' as 'materials' | 'detailing',
    set(to: 'materials' | 'detailing') {
      if (to === half.now) return;
      half.now = to;
      for (const fn of [...told.half]) fn();
    },
    onChange: (fn: () => void) => (told.half.add(fn), () => void told.half.delete(fn)),
  };
  const slot = new ToolSlot();
  const actions = new ActionRegistry({ status: (x) => void said.push(x), busy: () => false });
  const ctx = {
    session: { host, onState: () => () => undefined, outsideEdits: () => [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async () => null },
    status: (x: string) => void said.push(x), units: () => 'm' as const, keymap: () => [], selection,
    view: { scene: { texturesArrived: () => undefined }, viewport: { invalidate: () => undefined, isShown: true, onShown: () => () => undefined }, element: new FakeEl('div'), onUnits: () => () => undefined, setHandlesOff: () => undefined, edit: { on: false, part: null, selection: null, onChange: () => () => undefined } },
    actions, slot,
    row: { put: (p: { own?: FakeEl[] }) => ((strips.header as FakeEl).append(...(p.own ?? [])), () => p.own?.forEach((e) => e.remove())) },
    jobs: { surface: half },
  };
  const main = new FakeEl('main');
  surfaceWorkspace.mount(main as never, ctx as never);
  await settle();
  const right = main.querySelector('#surface-right')!;
  const pick = (ids: number[]): void => {
    selection.ids = ids;
    for (const fn of [...told.pick]) fn();
  };
  const heading = (group: string): FakeEl => right.querySelector(`[data-group="${group}"]`)!.querySelector('.gh')!;
  return {
    tools: surfaceTools(ctx as never), actions, main, right, half, slot, sent, said, picks, files, pick, heading, host,
    /** What stands in the column, from the top, by group or id. */
    standing: () => right.children.filter((x) => !x.hidden && !x.classList.contains('ph')).map((x) => x.dataset.group ?? (x.id || x.className)),
    route: () => right.querySelector('.sheet-routes')!,
    form: () => right.querySelector('#surface-forms')!.querySelector('.sh-form'),
    lens: () => (strips.shelf as FakeEl).querySelector('[data-sheet-tool="lens"]')!,
    make: () => {
      right.querySelector('[data-action="new"]')!.click();
      return main.querySelector('.floating-menu')!;
    },
  };
}

describe("Detailing's column", () => {
  it('stands in the order of the work, with the last two groups closed', async () => {
    const w = await world();
    w.half.set('detailing');
    expect(w.standing()).toEqual(['tool', 'sheet-routes line', 'surface-forms', 'surface-palette', 'surface-opened', 'surface-strip', 'surface-layers', 'surface-marks', 'surface-styles', 'surface-item']);
    expect(w.heading('surface-palette').text()).toBe(col.groups.textures);
    const shut = (group: string): boolean => w.right.querySelector(`[data-group="${group}"]`)!.classList.contains('closed');
    expect(['surface-palette', 'surface-layers', 'surface-marks', 'surface-styles', 'surface-item'].map(shut)).toEqual([false, false, false, true, true]);
    const acts = w.right.querySelector('.gh-acts')!.querySelectorAll('button');
    expect(acts.map((b) => [b.text(), b.hidden])).toEqual([[col.make.button, false], [TEXT.surface.pack, false]]);
  });

  it("and Materials' is as it was", async () => {
    const w = await world();
    w.half.set('detailing');
    w.half.set('materials');
    expect(w.standing()).toEqual(['tool', 'sheet-routes', 'surface-palette', 'surface-finish', 'surface-costs', 'surface-item']);
    expect(w.heading('surface-palette').text()).toBe(TEXT.surface.groups.palette);
    expect(w.right.querySelector('.gh-acts')!.querySelectorAll('button').every((b) => b.hidden)).toBe(true);
    expect(w.right.querySelector('.pal-tools')!.hidden).toBe(false);
    // The route has a button a step there.
    w.route().querySelector('[data-field="route"]')!.value = 'interior';
    w.route().querySelector('[data-field="route"]')!.fire('change');
    expect(w.route().querySelectorAll('button').map((b) => b.textContent)).toEqual(ROUTES.interior.map((s, i) => `${i + 1}. ${TEXT.surface.marks.routes.steps[s.id]}`));
  });

  it('a click on a row opens it in Detailing and picks its faces in Materials', async () => {
    const w = await world();
    const row = (): FakeEl => w.right.querySelector('[data-texture="tex-3"]')!;
    w.half.set('detailing');
    expect(row().title).toBe(col.rowTip);
    row().click();
    expect([w.tools.open.id, w.picks]).toEqual(['tex-3', []]);
    w.half.set('materials');
    expect(row().title).toBe(TEXT.surface.rowTip);
    row().click();
    expect(w.picks).toEqual([[1]]);
  });

  it('Not a Trim Sheet takes the strips out of the row in the list too, for as long as the window is open', async () => {
    const w = await world();
    w.half.set('detailing');
    const said = (): string => w.right.querySelector('[data-texture="tex-3"]')!.querySelector('.faces')!.textContent;
    w.right.querySelector('[data-texture="tex-3"]')!.click();
    await settle();
    expect(said()).toBe([areaWords(6, 'm'), holdsWords(3, 1)].join(TEXT.surface.use.comma));
    w.right.querySelector('#texture-card')!.querySelectorAll('button').find((b) => b.textContent === col.texture.notTrim)!.click();
    expect(said()).toBe(areaWords(6, 'm'));
    // Still so after the next report, and in the other half.
    w.half.set('materials');
    expect(said()).toBe(areaWords(6, 'm'));
  });

  it('has no Sheet group any more, and none of its words', async () => {
    const w = await world();
    expect(w.right.querySelector('[data-group="surface-sheet"]')).toBeNull();
    for (const gone of ['group', 'none', 'newTrim', 'newScreen', 'newText', 'editStrips', 'editInLayers', 'place', 'decal']) expect(TEXT.surface.sheets, gone).not.toHaveProperty(gone);
  });
});

describe('New', () => {
  it('holds six things, and each opens its form', async () => {
    const w = await world();
    w.half.set('detailing');
    const t = TEXT.surface.sheets, items = col.make.items;
    expect(w.make().querySelectorAll('button').map((b) => b.textContent)).toEqual([items.file, items.trim, items.screen, items.text, items.style, items.color]);
    const choose = async (id: string): Promise<string | undefined> => {
      w.make().querySelector(`[data-id="${id}"]`)!.click();
      await settle();
      return w.form()?.querySelector('.sh-title')!.textContent;
    };
    expect([await choose('trim'), await choose('screen'), await choose('style')]).toEqual([t.trim.newTitle, t.screen.newTitle, t.style.newTitle]);
    // Lettering goes on a sheet with layers, and says so where there is none.
    w.tools.texture.set('tex-3');
    await choose('text');
    expect(w.said.at(-1)).toBe(t.layersFirst);
    await choose('color');
    expect(w.sent.map((x) => x.label)).toEqual([t.colors.setStep(t.colors.name(1))]);
    expect(w.right.querySelector('[data-group="surface-styles"]')!.classList.contains('closed')).toBe(false);
    // Put away again for the tests after this one: what is closed is kept for the window.
    w.heading('surface-styles').click();
    await choose('file');
    expect([w.files, w.sent.length]).toEqual([['asked'], 1]);
  });
});

describe('New Text from another tab', () => {
  it('says what the texture lacks, and opens no empty tool', async () => {
    const w = await world();
    surfaceWorkspace.unmount();
    expect(w.actions.run('sheet.newText', 'object')).toBe(false);
    expect([w.slot.now, w.said.at(-1)]).toEqual([null, TEXT.surface.sheets.pickTexture]);
    w.tools.texture.set('tex-3');
    expect(w.actions.run('sheet.newText', 'object')).toBe(false);
    expect([w.slot.now, w.said.at(-1)]).toEqual([null, TEXT.surface.sheets.layersFirst]);
    // With layers its form opens there.
    const { d, c } = pictured(onSlot(boxes(1), 1, 2), blocks(3, 64, 128));
    const layered = new api.DesignDocument(d as never, { companion: c as never });
    layered.apply(api.commandOf(api.startStack('tex-3', {})));
    Object.assign(w.host, { design: layered.design, companion: layered.companion });
    expect(w.actions.run('sheet.newText', 'object')).toBe(true);
    expect(w.slot.now?.id).toBe('surface.sheets');
    expect((w.slot.now!.tool.element as unknown as FakeEl).querySelector('.sh-title')!.textContent).toBe(TEXT.surface.sheets.text.newTitle);
    w.slot.close();
  });
});

describe('the route', () => {
  it('is one line in Detailing, whose steps open their places', async () => {
    const w = await world();
    w.half.set('detailing');
    const [which] = w.route().querySelectorAll('select');
    which!.value = 'interior';
    which!.fire('change');
    expect(w.route().querySelectorAll('button')).toEqual([]);
    const step = (): FakeEl => w.route().querySelector('[data-field="route-step"]')!;
    expect(step().querySelectorAll('option').map((o) => o.textContent)).toEqual([col.route.choose, ...ROUTES.interior.map((s, i) => `${i + 1}. ${TEXT.surface.marks.routes.steps[s.id]}`)]);
    const go = async (id: string): Promise<void> => {
      step().value = id;
      step().fire('change');
      await settle();
    };
    await go('trim');
    expect(w.form()!.querySelector('.sh-title')!.textContent).toBe(TEXT.surface.sheets.trim.newTitle);
    // It is no place one is at: the same step can be chosen again.
    expect(step().value).toBe('');
    if (w.tools.editorOpen) w.tools.toggleEditor();
    await go('map');
    expect(w.tools.editorOpen).toBe(true);
    await go('screens');
    expect(w.form()!.querySelector('.sh-title')!.textContent).toBe(TEXT.surface.sheets.screen.newTitle);
    // With no route there is no step to go to.
    w.route().querySelector('[data-field="route"]')!.value = '';
    w.route().querySelector('[data-field="route"]')!.fire('change');
    expect(step().disabled).toBe(true);
  });
});

describe('Lens', () => {
  it('stands on the shelf in Detailing, and says when no picked part can become one', async () => {
    const w = await world();
    expect([standsIn('lens', 'materials'), standsIn('lens', 'detailing')]).toEqual([false, true]);
    expect(w.lens().hidden).toBe(true);
    w.half.set('detailing');
    expect([w.lens().hidden, w.lens().disabled, w.lens().title]).toEqual([false, true, col.lens.needsPart]);
    w.pick([1]);
    expect([w.lens().disabled, w.lens().title]).toEqual([false, col.lens.tip]);
  });

  it('has the color and the four kinds among its options, and is put away by its button', async () => {
    const w = await world();
    w.half.set('detailing');
    w.pick([1]);
    w.lens().click();
    expect([w.slot.now?.id, w.lens().getAttribute('aria-pressed')]).toEqual(['surface.lens', 'true']);
    const panel = w.slot.now!.tool.element as unknown as FakeEl;
    const kinds = (): FakeEl[] => panel.querySelector('.lens-kinds')!.querySelectorAll('button');
    expect(kinds().map((b) => b.textContent)).toEqual(Object.values(TEXT.surface.marks.lens.kinds));
    const color = panel.querySelector('[data-field="color"]')!;
    color.value = '#ff0000';
    color.fire('change');
    kinds()[2]!.click();
    await settle();
    expect(w.sent).toEqual([{ label: TEXT.surface.marks.steps.lens, edits: [api.makeLens([1], 'beacon', [255, 0, 0], {})] }]);
    // Nothing to turn is picked now: the options stay, and the kinds say why they can't.
    w.pick([]);
    expect(kinds().map((b) => [b.disabled, b.title])).toEqual(Array.from({ length: 4 }, () => [true, TEXT.surface.marks.lens.needsParts]));
    expect(w.lens().disabled).toBe(false);
    w.lens().click();
    expect([w.slot.now, w.lens().getAttribute('aria-pressed'), w.lens().disabled]).toEqual([null, 'false', true]);
  });
});
