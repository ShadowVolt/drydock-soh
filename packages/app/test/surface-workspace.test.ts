// SPDX-License-Identifier: MIT
// The Surface workspace (Surface A Task 5): it places the one shared view frame (the element the Model and Checks
// tabs place, in a right column of the page's one width, so the view keeps its size on a switch), and the faces it
// works on: every face of every state of a picked part at Parts level, edit mode's picked faces at Faces level.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import { pickedFaces } from '../src/renderer/surface/picked-faces';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { ToolSlot } from '../src/renderer/frame/tool-slot';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

// The view frame is made once for the page (model-workspace.ts viewFrame); here a stand-in that is one element too.
const frame = { el: null as FakeEl | null, calls: 0, tabs: [] as string[] };
/** What the tab told the view about its handles, in order (ViewPane.setHandlesOff). */
const handles: boolean[] = [];
/** The row over the view, whose own things land in the header stand-in, and the tab's switch (frame/view-row.ts, job-switch.ts). */
const row = () => ({ put: (p: { own?: FakeEl[] }) => (strips.header!.append(...(p.own ?? [])), () => p.own?.forEach((e) => e.remove())) });
const half = (now: 'materials' | 'detailing' = 'materials') => {
  const told = new Set<() => void>();
  return { element: null, now, set(j: 'materials' | 'detailing') { this.now = j; told.forEach((fn) => fn()); }, onChange: (fn: () => void) => (told.add(fn), () => void told.delete(fn)) };
};
const strips = { header: null as FakeEl | null, shelf: null as FakeEl | null };
vi.mock('../src/renderer/model/model-workspace', async (load) => {
  const real = await load<typeof import('../src/renderer/model/model-workspace')>();
  return {
    ...real,
    viewFrame: (_ctx: unknown, tab: string) => {
      frame.calls++;
      frame.tabs.push(tab);
      frame.el ??= new FakeEl('div');
      return frame.el;
    },
    splitter: () => new FakeEl('div'),
    // The shared header holds Model's Object/Edit pair (its data-group "mode"); the shelf, the tools.
    frameStrips: () => {
      if (!strips.header) {
        strips.header = new FakeEl('div');
        const mode = new FakeEl('div');
        mode.dataset.group = 'mode';
        strips.header.append(mode);
        strips.shelf = new FakeEl('div');
      }
      return { header: strips.header, shelf: strips.shelf };
    },
  };
});
vi.mock('../src/renderer/view/item-panel', () => ({
  ItemPanel: class {
    element = new FakeEl('section');
    dispose(): void {}
  },
}));

const css = readFileSync(fileURLToPath(new URL('../index.html', import.meta.url)), 'utf8');
/** The grid columns index.html gives a workspace's layout element. */
const columns = (id: string): string | undefined => css.match(new RegExp(`#${id} \\{[^}]*grid-template-columns: ([^;]+);`))?.[1];

describe('the Surface workspace', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    // The eyedropper listens for Esc on the window.
    const w = globalThis.window as unknown as Record<string, unknown>;
    w.addEventListener = () => undefined;
    w.removeEventListener = () => undefined;
  });
  afterEach(() => dom.restore());

  it('Surface places the shared view frame and keeps its size', async () => {
    const { surfaceWorkspace } = await import('../src/renderer/surface/surface-workspace');
    expect(surfaceWorkspace.id).toBe('surface');
    expect(surfaceWorkspace.title).toBe(TEXT.surface.tab);
    const api = await import('@drydock-soh/core/api');
    let asked = 0;
    const host = {
      design: api.newDesign('spacecraft', 'T'),
      companion: api.EMPTY_COMPANION,
      mark: 'm',
      onChange: () => () => undefined,
      paletteReport: async () => {
        asked++;
        return { ok: false as const, stale: true as const };
      },
      libraryTexture: async () => ({ ok: false as const, reason: 'missing' as const }),
    };
    const ctx = {
      session: { host, onState: () => () => undefined, outsideEdits: () => [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async () => null },
      status: () => undefined,
      units: () => 'ft' as const,
      keymap: () => [],
      selection: { ids: [], lines: [], onChange: () => () => undefined },
      view: { scene: { texturesArrived: () => undefined }, viewport: { invalidate: () => undefined, isShown: true, onShown: () => () => undefined }, element: new FakeEl('div'), onUnits: () => () => undefined, setHandlesOff: (_who: string, off: boolean) => void handles.push(off), edit: { on: false, part: null, selection: null, onChange: () => () => undefined } },
      actions: new ActionRegistry({ status: () => undefined, busy: () => false }), slot: new ToolSlot(), row: row(), jobs: { surface: half() },
    };
    const el = new FakeEl('main');
    surfaceWorkspace.mount(el as never, ctx as never);
    const space = el.querySelector('#surfacespace')!;
    // The view frame is the space's first column (the UV editor opens inside it): the same element
    // the other tabs place.
    expect(space.children[0]).toBe(frame.el);
    // The UVs button opens the editor left of the frame in that column; the uv.editor action does the same.
    expect(strips.header!.querySelector('[data-action="uvs"]')).not.toBeNull();
    expect(ctx.actions.registered()).toContain('uv.editor');
    expect(ctx.actions.registered()).toEqual(expect.arrayContaining(['surface.mark', 'surface.lines', 'surface.linesFromEdges', 'surface.makeLens', 'sheet.newTrim', 'sheet.newScreen', 'sheet.newText', 'sheet.mapStrip']));
    // Mounted again (after a switch), the same element, not a second view.
    // Away from the tab the commands stay.
    surfaceWorkspace.unmount();
    expect(ctx.actions.registered()).toEqual(expect.arrayContaining(['uv.editor', 'uv.unwrapMenu', 'uv.pin', 'mesh.seamMenu', 'paint.addLayer', 'sheet.newText', 'surface.mark', 'surface.selectBy']));
    const el2 = new FakeEl('main');
    surfaceWorkspace.mount(el2 as never, ctx as never);
    expect(el2.querySelector('#surfacespace')!.children[0]).toBe(frame.el);
    // Its right column has the page's one width, as the Model, View and Checks tabs' do, so the view's width is kept.
    expect(columns('surfacespace')).toBe('minmax(0, 1fr) var(--right-width)');
    for (const other of ['modelspace', 'interiorspace', 'launchspace']) expect(columns(other)).toBe(columns('surfacespace'));
    // The running tool's options are on top, over the route list.
    const kids = el2.querySelector('#surface-right')!.children;
    const at = (name: string): number => kids.findIndex((c) => c.classList.contains(name) || c.className === name);
    expect(at('tool-slot')).toBeLessThan(at('sheet-routes'));
    // The groups, Screen styles and colors and Item collapsed; the switch shows those of its half.
    const groups = el2.querySelectorAll('.grp').filter((g) => g.dataset.group !== 'tool');
    expect(groups.map((g) => g.dataset.group)).toEqual(['surface-palette', 'surface-finish', 'surface-costs', 'surface-layers', 'surface-marks', 'surface-styles', 'surface-item']);
    expect(groups.slice(5).map((g) => g.classList.contains('closed'))).toEqual([true, true]);
    const onShow = () => groups.filter((g) => !g.hidden).map((g) => g.dataset.group);
    expect(onShow()).toEqual(['surface-palette', 'surface-finish', 'surface-costs', 'surface-item']);
    expect(groups[0]!.classList.contains('closed')).toBe(false);
    // The palette report is asked for once a mount, not on every redraw.
    expect(asked).toBe(2);
    surfaceWorkspace.unmount();
  });

  it("the pick level shows once on the Surface tab, and the view's handles are off while it shows", async () => {
    const { surfaceWorkspace } = await import('../src/renderer/surface/surface-workspace');
    const api = await import('@drydock-soh/core/api');
    const host = {
      design: api.newDesign('spacecraft', 'T'),
      companion: api.EMPTY_COMPANION,
      mark: 'm',
      onChange: () => () => undefined,
      paletteReport: async () => ({ ok: false as const, stale: true as const }),
      libraryTexture: async () => ({ ok: false as const, reason: 'missing' as const }),
    };
    const ctx = {
      session: { host, onState: () => () => undefined, outsideEdits: () => [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async () => null },
      status: () => undefined,
      units: () => 'ft' as const,
      keymap: () => [],
      selection: { ids: [], lines: [], onChange: () => () => undefined },
      view: { scene: { texturesArrived: () => undefined }, viewport: { invalidate: () => undefined, isShown: true, onShown: () => () => undefined }, element: new FakeEl('div'), onUnits: () => () => undefined, setHandlesOff: (_who: string, off: boolean) => void handles.push(off), edit: { on: false, part: null, selection: null, onChange: () => () => undefined } },
      actions: new ActionRegistry({ status: () => undefined, busy: () => false }), slot: new ToolSlot(), row: row(), jobs: { surface: half() },
    };
    handles.length = 0;
    frame.tabs.length = 0;
    surfaceWorkspace.mount(new FakeEl('main') as never, ctx as never);
    // The tab asks the shared frame for its own tab's groups, which is what hides Move, Rotate and Scale there.
    expect(frame.tabs).toEqual(['surface']);
    // The Surface pair is in the strip (the frame hides Model's Object/Edit pair: frame-tabs.ts), and the handles are off.
    expect(strips.header!.querySelectorAll('[data-level]')).toHaveLength(2);
    expect(handles.at(-1)).toBe(true);
    surfaceWorkspace.unmount();
    expect(strips.header!.querySelectorAll('[data-level]')).toHaveLength(0);
    // Back on at the unmount, so the Model tab has its handles.
    expect(handles.at(-1)).toBe(false);
  });

  it("Faces level picks faces: edit mode found open on the Surface tab takes faces mode (Surface B Task 4)", async () => {
    const { surfaceWorkspace } = await import('../src/renderer/surface/surface-workspace');
    const api = await import('@drydock-soh/core/api');
    const host = {
      design: api.newDesign('spacecraft', 'T'), companion: api.EMPTY_COMPANION, mark: 'm', onChange: () => () => undefined,
      paletteReport: async () => ({ ok: false as const, stale: true as const }), libraryTexture: async () => ({ ok: false as const, reason: 'missing' as const }),
    };
    const modes: string[] = [];
    const sel = { mode: 'points', picked: [], elementsAs: () => null, setMany: () => undefined };
    const fns = new Set<() => void>();
    const tell = (): void => [...fns].forEach((fn) => fn());
    const edit = { on: true, part: 4, selection: sel, onChange: (fn: () => void) => (fns.add(fn), () => void fns.delete(fn)), setMode: (m: string) => void (modes.push(m), (sel.mode = m), tell()), facePick: null as unknown };
    const ctx = {
      session: { host, onState: () => () => undefined, outsideEdits: () => [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async () => null }, status: () => undefined, units: () => 'ft' as const, keymap: () => [],
      selection: { ids: [4], lines: [], onChange: () => () => undefined },
      view: { scene: { texturesArrived: () => undefined }, viewport: { invalidate: () => undefined, isShown: true, onShown: () => () => undefined }, element: new FakeEl('div'), onUnits: () => () => undefined, setHandlesOff: (_who: string, off: boolean) => void handles.push(off), edit },
      actions: new ActionRegistry({ status: () => undefined, busy: () => false }), slot: new ToolSlot(), row: row(), jobs: { surface: half() },
    };
    surfaceWorkspace.mount(new FakeEl('main') as never, ctx as never);
    expect(modes).toEqual(['faces']);
    // Once (review I1): edges picked after that stay edges (seams, Ctrl+E), and only entering Faces level again takes faces.
    sel.mode = 'edges';
    tell();
    expect(modes).toEqual(['faces']);
    expect(sel.mode).toBe('edges');
    edit.on = false;
    tell();
    edit.on = true;
    tell();
    expect(modes).toEqual(['faces', 'faces']);
    // Edit mode offers its clicks to the face pick across parts while the tab shows, and not after.
    expect(edit.facePick).not.toBeNull();
    surfaceWorkspace.unmount();
    expect(edit.facePick).toBeNull();
  });

  it("a tool's options come into sight as it opens, and again when asked for again", () => {
    const slot = new ToolSlot();
    let seen = 0;
    (slot.element as unknown as { scrollIntoView(): void }).scrollIntoView = () => void seen++;
    slot.open('surface.mark', { element: null, dispose: () => undefined });
    slot.again('surface.mark');
    expect(seen).toBe(2);
  });

  it('a sheet form with changes stays off Surface through Esc, and is kept when another tool takes its place', async () => {
    const { surfaceTools } = await import('../src/renderer/surface/surface-tools');
    const api = await import('@drydock-soh/core/api');
    const host = {
      design: api.newDesign('spacecraft', 'T'), companion: api.EMPTY_COMPANION, mark: 'm', onChange: () => () => undefined,
      paletteReport: async () => ({ ok: false as const, stale: true as const }), libraryTexture: async () => ({ ok: false as const, reason: 'missing' as const }),
    };
    (globalThis.window as unknown as { drydock: Record<string, unknown> }).drydock = { textureSources: async () => ({}) };
    const actions = new ActionRegistry({ status: () => undefined, busy: () => false });
    const slot = new ToolSlot();
    const said: string[] = [];
    const ctx = {
      session: { host, onState: () => () => undefined, outsideEdits: () => [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async () => null }, status: (t: string) => void said.push(t), units: () => 'm' as const, keymap: () => [],
      selection: { ids: [], lines: [], onChange: () => () => undefined },
      view: { scene: { texturesArrived: () => undefined }, viewport: { invalidate: () => undefined, isShown: true, onShown: () => () => undefined }, element: new FakeEl('div'), onUnits: () => () => undefined, setHandlesOff: () => undefined, edit: { on: false, part: null, selection: null, onChange: () => () => undefined } },
      actions, slot, row: row(), jobs: { surface: half() },
    };
    const t = TEXT.surface.sheets;
    const tools = surfaceTools(ctx as never);
    actions.run('sheet.newTrim', 'object');
    // Nothing changed in it: Esc closes it.
    expect(slot.now?.id).toBe('surface.sheets');
    slot.back();
    expect(slot.now).toBeNull();
    actions.run('sheet.newTrim', 'object');
    const form = (slot.now!.tool.element as unknown as FakeEl).querySelector('.sh-form')!;
    form.querySelectorAll('button').find((b) => b.textContent === t.trim.add)!.click();
    said.length = 0;
    expect(slot.back()).toBe(true);
    expect([slot.now?.id, said]).toEqual(['surface.sheets', [t.notApplied]]);
    // A box added: its options take the slot, and the form waits.
    slot.open('add', { element: null, dispose: () => undefined });
    expect(said.at(-1)).toBe(t.kept);
    // Surface comes: it stands in its column, as it was.
    const [layers, forms] = [new FakeEl('div'), new FakeEl('div')];
    const opened: string[] = [];
    const nothing = (): void => undefined;
    tools.show({ frame: new FakeEl('div'), layers, forms, open: (g: string) => void opened.push(g), editorToggled: nothing, facesChanged: nothing, stepped: nothing, designChanged: nothing, designShown: nothing, headerChanged: nothing, headerWidth: () => 0, rowsChanged: nothing, choose: nothing } as never);
    expect([forms.querySelector('.sh-form') === form, opened]).toEqual([true, ['forms']]);
    tools.hide();
  });

  it('U opens the Unwrap menu, off the Surface tab too; a method picked is one unwrap of the picked faces', async () => {
    const { surfaceWorkspace } = await import('../src/renderer/surface/surface-workspace');
    const api = await import('@drydock-soh/core/api');
    const sent: { label: string; edits: { op: string; args: unknown[] }[] }[] = [];
    const host = {
      design: api.newDesign('spacecraft', 'T'), companion: api.EMPTY_COMPANION, mark: 'm', onChange: () => () => undefined,
      paletteReport: async () => ({ ok: false as const, stale: true as const }), libraryTexture: async () => ({ ok: false as const, reason: 'missing' as const }),
      edit: async (label: string, edits: { op: string; args: unknown[] }[]) => (sent.push({ label, edits }), { kind: 'design' }),
      lastVersion: 1,
      amends: [] as { label: string; edits: { op: string; args: unknown[] }[] }[],
      async amend(_v: number, label: string, edits: { op: string; args: unknown[] }[]) {
        host.amends.push({ label, edits });
        return { kind: 'design' };
      },
    };
    (globalThis.window as unknown as { drydock: Record<string, unknown> }).drydock = { textureSources: async () => ({}) };
    const actions = new ActionRegistry({ status: () => undefined, busy: () => false });
    const element = new FakeEl('div');
    const ctx = {
      session: { host, onState: () => () => undefined, outsideEdits: () => [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async () => null }, status: () => undefined, units: () => 'm' as const, keymap: () => [],
      selection: { ids: [7], lines: [], onChange: () => () => undefined },
      view: { scene: { texturesArrived: () => undefined }, viewport: { invalidate: () => undefined, isShown: true, onShown: () => () => undefined }, element, onUnits: () => () => undefined, setHandlesOff: () => undefined, pointer: [20, 30], edit: { on: false, part: null, selection: null, onChange: () => () => undefined } },
      actions, slot: new ToolSlot(), row: row(), jobs: { surface: half() },
    };
    surfaceWorkspace.mount(new FakeEl('main') as never, ctx as never);
    expect(actions.run('uv.unwrapMenu', 'object')).toBe(true);
    const menu = element.querySelector('.floating-menu')!;
    // Task 5's whole menu: the methods, Project from View, the projections, Continue from Neighbors.
    expect(menu.querySelectorAll('button').map((b) => b.dataset.id)).toEqual(['conformal', 'painting', 'facing', 'face', 'edges', 'horizontal', 'vertical', 'view', 'plane', 'cylinder', 'sphere', 'box', 'neighbors']);
    menu.querySelector('[data-id="facing"]')!.click();
    await new Promise((res) => setTimeout(res, 0));
    expect(sent.map((x) => [x.label, x.edits.map((e) => [e.op, e.args[0], (e.args[1] as { method: string; layer: string }).method, (e.args[1] as { layer: string }).layer])])).toEqual([
      [TEXT.surface.uv.steps.unwrapBy(TEXT.surface.uv.unwrap.items.facing), [['unwrap', [{ part: 7, faces: 'all', state: 'all' }], 'facing', 'base']]],
    ]);
    // The Adjust panel's Size reads the user's unit (review N3: ctx.units, metres here) and sends feet.
    const size = element.querySelector('[data-field="sizeFt"]')!;
    size.value = '1';
    size.fire('change');
    await new Promise((res) => setTimeout(res, 0));
    expect((host.amends.at(-1)!.edits[0]!.args[1] as { sizeFt: number }).sizeFt).toBeCloseTo(1 / 0.3048, 9);
    surfaceWorkspace.unmount();
    expect(actions.run('uv.unwrapMenu', 'object')).toBe(true);
  });

  it('a slider on a layer waits for the view: its next value is drawn once the view has drawn a frame, and once for each', async () => {
    const { surfaceWorkspace } = await import('../src/renderer/surface/surface-workspace');
    const { surfaceTools } = await import('../src/renderer/surface/surface-tools');
    const { layeredDoc, stackOfDoc } = await import('./helpers/layers-harness');
    const api = await import('@drydock-soh/core/api');
    const d = layeredDoc();
    await d.host.edit('Fill', [api.addLayer('tex-3', { kind: 'fill', fill: { rgba: [200, 0, 0, 255] } })]);
    const host = Object.assign(d.host, {
      mark: 'm', paletteReport: async () => ({ ok: false as const, stale: true as const }), libraryTexture: async () => ({ ok: false as const, reason: 'missing' as const }),
      paintDue: async () => ({ ok: true as const, due: [] }), laidLayers: async () => ({ ok: true as const, laid: null }),
    });
    // The view's frames, drawn when the test says so.
    const after = new Set<() => void>();
    let asked = 0;
    const shownFns = new Set<() => void>();
    const viewport = { isShown: true, onShown: (fn: () => void) => (shownFns.add(fn), () => void shownFns.delete(fn)), invalidate: () => void asked++, onAfterRender: (fn: () => void) => (after.add(fn), () => void after.delete(fn)) };
    const ctx = {
      session: { host, onState: () => () => undefined, outsideEdits: () => [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async () => null },
      status: () => undefined, units: () => 'ft' as const, keymap: () => [],
      selection: { ids: [], lines: [], onChange: () => () => undefined },
      view: { scene: { texturesArrived: () => undefined }, viewport, element: new FakeEl('div'), onUnits: () => () => undefined, setHandlesOff: () => undefined, edit: { on: false, part: null, selection: null, onChange: () => () => undefined } },
      actions: new ActionRegistry({ status: () => undefined, busy: () => false }), slot: new ToolSlot(), row: row(), jobs: { surface: half() },
    };
    surfaceWorkspace.mount(new FakeEl('main') as never, ctx as never);
    const sheet = surfaceTools(ctx as never).paint!.sheet;
    const layer = stackOfDoc(d.host).layers.at(-1)!.id;
    const drag = (v: number): void => sheet.preview({ texture: 'tex-3', layer, patch: { opacity: v } });
    const frame = (): void => [...after].forEach((fn) => fn());
    drag(0.9);
    sheet.texture(2);
    await vi.waitFor(() => expect(after.size).toBe(1));
    expect(asked).toBeGreaterThan(0);
    const was = sheet.tilesDrawn;
    drag(0.5);
    await new Promise((r) => setTimeout(r, 30));
    expect(sheet.tilesDrawn, 'before the frame').toBe(was);
    frame();
    await vi.waitFor(() => expect(sheet.tilesDrawn).toBeGreaterThan(was));
    await vi.waitFor(() => expect(after.size, 'the hook of the frame before is gone').toBe(1));
    // The tab hidden: no frame comes, and the next value is drawn without one.
    const before = sheet.tilesDrawn;
    drag(0.2);
    await new Promise((r) => setTimeout(r, 30));
    expect(sheet.tilesDrawn, 'shown, and no frame yet').toBe(before);
    viewport.isShown = false;
    for (const fn of [...shownFns]) fn();
    await vi.waitFor(() => expect(sheet.tilesDrawn).toBeGreaterThan(before));
    surfaceWorkspace.unmount();
    expect(shownFns.size, 'it stops listening when the tab goes').toBe(0);
    expect(surfaceTools(ctx as never).paint, 'and its screen goes').toBeNull();
  });

  it('pickedFaces covers every state of a picked part at Parts level', () => {
    const ctx = { selection: { ids: [4, 9] }, view: { edit: { on: false, part: null, selection: null } } };
    expect(pickedFaces(ctx)).toEqual([
      { part: 4, faces: 'all', state: 'all' },
      { part: 9, faces: 'all', state: 'all' },
    ]);
    // The switch for overlays, effect faces and flat paint (Task 3's ruling) adds include 'all'.
    expect(pickedFaces(ctx, { includeAll: true })[0]).toEqual({ part: 4, faces: 'all', state: 'all', include: 'all' });
    expect(pickedFaces({ selection: { ids: [] }, view: ctx.view })).toEqual([]);
  });

  it("pickedFaces gives edit mode's faces at Faces level", () => {
    const sel = { mode: 'faces', picked: [7, 2, 5], elementsAs: () => null };
    const ctx = { selection: { ids: [4] }, view: { edit: { on: true, part: 4, selection: sel } } };
    expect(pickedFaces(ctx)).toEqual([{ part: 4, faces: [2, 5, 7] }]);
    // In points or edges mode, the faces the pick covers.
    const points = { mode: 'points', picked: [0, 1, 2, 3], elementsAs: () => ({ faces: [3] }) };
    expect(pickedFaces({ ...ctx, view: { edit: { on: true, part: 4, selection: points } } })).toEqual([{ part: 4, faces: [3] }]);
    expect(pickedFaces({ ...ctx, view: { edit: { on: true, part: 4, selection: { ...sel, picked: [] } } } })).toEqual([]);
  });
});
