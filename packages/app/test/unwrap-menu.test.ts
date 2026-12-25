// SPDX-License-Identifier: MIT
// U's Unwrap menu (Surface B Task 5): one menu in the view and the editor, its options after the action, Keep look only
// where there is a look to keep, and every option change made in the same undo step.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { SurfaceFacePick } from '../src/renderer/surface/face-pick';
import { UvEditor } from '../src/renderer/surface/uv-editor';
import { registerUvActions } from '../src/renderer/surface/uv-actions';
import { GAME_DIALOG, optionRows, unwrapChoices, UnwrapMenu, UNWRAP_ITEMS, type UnwrapItem } from '../src/renderer/surface/unwrap-menu';
import type { MenuChoice } from '../src/renderer/model/edit-menus';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { CountingRenderer, fakeEdit, manualSchedule, rigCtx, rigDesign, rigOpen, ROW_PICKED } from './helpers/uv-rig';
import { opOf, pictureRig, steppedHost } from './helpers/uv-menus';

const tick = () => new Promise((res) => setTimeout(res, 0));

function menuOn(host: ReturnType<typeof steppedHost>) {
  const shown: { title: string; ids: string[]; where: unknown }[] = [];
  const said: string[] = [];
  const projected: string[] = [];
  const m = new UnwrapMenu({
    host: () => host,
    status: (t) => void said.push(t),
    sources: async () => ({}),
    camera: () => ({ eye: [0, -50, 0], right: [1, 0, 0], up: [0, 0, 1] }),
    project: (kind) => void projected.push(kind),
    show: (parent, _px, title, choices) => void shown.push({ title, ids: choices.map((c) => c.id), where: parent }),
  });
  return { m, shown, said, projected };
}

describe('the Unwrap menu', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it("Follow Strip names the strips as the pane's rows do, whatever number they were stored with", async () => {
    const r = pictureRig(true);
    const trim = { size: [256, 256], pxPerFt: 32, bands: [{ id: 'band-1', name: 'Strip 1', top: 0, bottom: 64 }, { id: 'band-9', name: 'Strip 9', top: 64, bottom: 128 }, { id: 'band-2', name: 'Strip 2', top: 128, bottom: 256 }] };
    const { surface } = r.companion as unknown as { surface: { textures: object[] } };
    const host = steppedHost(r.d, { ...r.companion, surface: { ...surface, textures: [{ ...surface.textures[0]!, trim }] } } as unknown as api.Companion);
    const said: string[] = [];
    const shown: { choices: readonly MenuChoice[]; pick: (c: MenuChoice) => void }[] = [];
    const m = new UnwrapMenu({
      host: () => host, status: (t) => void said.push(t), sources: async () => ({}), camera: () => ({ eye: [0, -50, 0], right: [1, 0, 0], up: [0, 0, 1] }), project: () => undefined,
      show: (_parent, _px, _title, choices, pick) => void shown.push({ choices, pick: pick as never }),
    });
    m.open(new FakeEl('div') as never, [4, 4], [{ part: r.a, faces: [0] }], 'base');
    shown[0]!.pick(shown[0]!.choices.find((c) => c.label === TEXT.surface.sheets.followStrip)!);
    expect(shown[1]!.choices.map((c) => c.label)).toEqual([1, 2, 3].map((n) => TEXT.surface.sheets.picture.stripName(n)));
    // The second is the one that is stored as "Strip 9".
    shown[1]!.pick(shown[1]!.choices[1]!);
    await tick();
    expect(host.history.map((x) => x.label)).toEqual([TEXT.surface.sheets.steps.map(TEXT.surface.sheets.picture.stripName(2))]);
    expect(host.sent.at(-1)!.edits[0]!.args.slice(1, 3)).toEqual(['tex-1', 'band-9']);
    expect(said.join(' ')).not.toContain('Strip 9');
  });

  it('U opens the same menu in the 3D view and the editor', async () => {
    const r = rigDesign();
    const host = steppedHost(r.d);
    const edit = fakeEdit(r.a);
    const w = rigCtx(host as never, edit);
    const pick = new SurfaceFacePick({ design: () => host.design, edit, hitAt: () => null, facesInBox: () => [], parts: () => w.selection.ids, ctrl: () => false, status: () => undefined });
    const el = new FakeEl('div');
    const ed = new UvEditor(w.ctx, el as never, pick, { renderer: () => new CountingRenderer(), schedule: manualSchedule().schedule, ...ROW_PICKED, ...rigOpen(host as never) });
    edit.sel.setMany([0, 1], 'replace');
    await tick();
    const menu = menuOn(host);
    const view = new FakeEl('div');
    const ctx = w.ctx as unknown as { actions: Parameters<typeof registerUvActions>[0] };
    // The workspace's one handler: the editor's faces when it is open, the view's place when the key came from there.
    let fromEditor = false;
    registerUvActions(ctx.actions, { toggle: () => undefined, open: () => ed, unwrapMenu: () => menu.m.open((fromEditor ? ed.element : view) as never, [4, 4], ed.view.sel, ed.layer), pack: () => undefined });
    // U in the view (edit mode's row)…
    ctx.actions.run('uv.unwrapMenu', 'edit');
    // …and U over the editor, which hands it to the same action.
    fromEditor = true;
    el.querySelector('.uv-area')!.fire('pointerenter');
    expect(ed.key({ code: 'KeyU', ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: null, preventDefault: () => undefined } as never)).toBe(true);
    expect(menu.shown).toHaveLength(2);
    expect(menu.shown[0]!.where).toBe(view);
    expect(menu.shown[1]!.where).toBe(el);
    expect(menu.shown[1]!.title).toBe(menu.shown[0]!.title);
    expect(menu.shown[1]!.ids).toEqual(menu.shown[0]!.ids);
    // Every entry the plan lists, once: the methods, Project from View, the four projections, Continue from Neighbors.
    expect(menu.shown[0]!.ids).toEqual([...UNWRAP_ITEMS]);
    expect(new Set(Object.values(TEXT.surface.uv.unwrap.items)).size).toBe(UNWRAP_ITEMS.length);
    // On Effects the game's three methods stay (R21); painting and neighbors are greyed with why.
    const fx = unwrapChoices('effect');
    for (const id of ['conformal', 'facing', 'face', 'edges', 'view'] as UnwrapItem[]) expect(fx.find((c) => c.id === id)!.enabled, id).toBe(true);
    for (const id of ['painting', 'neighbors'] as UnwrapItem[]) expect(fx.find((c) => c.id === id)).toMatchObject({ enabled: false, why: TEXT.surface.uv.unwrap.baseOnly });
    // At Parts level each entry says it lays every face of the picked parts.
    expect(unwrapChoices('base', true).every((c: MenuChoice) => c.why === TEXT.surface.uv.unwrap.partsTip)).toBe(true);
    ed.dispose();
  });

  it('Keep look is on for a Picture and absent for a Surface', async () => {
    const pic = pictureRig(false);
    const host = steppedHost(pic.d, pic.companion);
    const menu = menuOn(host);
    const parent = new FakeEl('div');
    expect(await menu.m.choose('conformal', [{ part: pic.a, faces: [0, 1] }], 'base', parent as never, [10, 10]), menu.said.join(" // ")).toBe(true);
    expect(menu.m.settings!.keepLook).toBe(true);
    expect(parent.querySelector('[data-option="keepLook"]')).not.toBeNull();
    const sent = opOf(host.sent[0]!.edits[0]!);
    expect((sent.args[1] as { keepLook?: boolean }).keepLook).toBe(true);
    // A repeating Surface has nothing to keep: no row, no keepLook sent.
    const surf = pictureRig(true);
    const h2 = steppedHost(surf.d, surf.companion);
    const m2 = menuOn(h2);
    const p2 = new FakeEl('div');
    await m2.m.choose('conformal', [{ part: surf.a, faces: [0, 1] }], 'base', p2 as never, [10, 10]);
    expect(p2.querySelector('[data-option="keepLook"]')).toBeNull();
    expect('keepLook' in (opOf(h2.sent[0]!.edits[0]!).args[1] as object)).toBe(false);
    // Nor on a library texture, nor on Effects.
    expect(optionRows('conformal', 'base', false).keepLook).toBe(false);
    expect(optionRows('conformal', 'effect', true).keepLook).toBe(false);
  });

  it('choosing Unwrap sends one unwrap with the options', async () => {
    const r = rigDesign();
    const host = steppedHost(r.d);
    const menu = menuOn(host);
    const faces = [{ part: r.a, faces: [0, 1, 2] }];
    expect(await menu.m.choose('conformal', faces, 'base')).toBe(true);
    expect(host.sent).toHaveLength(1);
    expect(host.sent[0]!.label).toBe(TEXT.surface.uv.steps.unwrapBy(TEXT.surface.uv.unwrap.items.conformal));
    expect(host.sent[0]!.edits).toHaveLength(1);
    const e = opOf(host.sent[0]!.edits[0]!);
    expect(e.op).toBe('unwrap');
    expect(e.args[0]).toEqual(faces);
    expect(e.args[1]).toMatchObject({ method: 'conformal', relax: true, layer: 'base' });
    // By Facing sends the game's method with no size: core's are the game dialog's defaults.
    await menu.m.choose('facing', faces, 'effect');
    const f = opOf(host.sent[1]!.edits[0]!);
    expect(f.args[1]).toMatchObject({ method: 'facing', layer: 'effect' });
    expect('sizeFt' in (f.args[1] as object)).toBe(false);
    // A projection starts the gizmo and edits nothing.
    await menu.m.choose('cylinder', faces, 'base');
    expect(menu.projected).toEqual(['cylinder']);
    expect(host.sent).toHaveLength(2);
    // Project from View sends the camera.
    await menu.m.choose('view', faces, 'base');
    expect(opOf(host.sent[2]!.edits[0]!).args[1]).toMatchObject({ method: 'view', view: { eye: [0, -50, 0], right: [1, 0, 0], up: [0, 0, 1] } });
  });

  it('changing an option re-runs it in the same undo step', async () => {
    const pic = pictureRig(false);
    const host = steppedHost(pic.d, pic.companion);
    const menu = menuOn(host);
    const parent = new FakeEl('div');
    const before = api.saveDesign(host.design);
    await menu.m.choose('conformal', [{ part: pic.a, faces: [0, 1] }], 'base', parent as never, [10, 10]);
    expect(host.history).toHaveLength(1);
    // Two option changes from the panel: each makes the same step again.
    const relax = parent.querySelector('[data-option="relax"]')!.querySelector('input')!;
    relax.checked = false;
    relax.fire('change');
    await tick();
    await tick();
    expect(await menu.m.set('keepLook', false)).toBe(true);
    expect(host.history).toHaveLength(1);
    expect(host.amends).toHaveLength(2);
    expect(host.sent).toHaveLength(1);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ method: 'conformal', relax: false, keepLook: false });
    // One undo takes the whole action back.
    expect(Buffer.from(api.saveDesign(host.history[0]!.before.design)).equals(Buffer.from(before))).toBe(true);
    // After another step the panel's change is stale: nothing changes, the panel closes.
    await host.edit('Other', [api.setFaceAttributes(pic.a, [0], { opacity: 0.5 })]);
    expect(await menu.m.set('relax', true)).toBe(false);
    expect(menu.m.options).toBeNull();
    expect(host.history).toHaveLength(2);
  });

  it("another design opening closes the panel, and the action last run can't be changed on it", async () => {
    const pic = pictureRig(false);
    const host = steppedHost(pic.d, pic.companion);
    const menu = menuOn(host);
    const parent = new FakeEl('div');
    await menu.m.choose('conformal', [{ part: pic.a, faces: [0, 1] }], 'base', parent as never, [10, 10]);
    expect(parent.querySelector('[data-option="relax"]')).not.toBeNull();
    expect(menu.m.settings).not.toBeNull();
    menu.m.forget();
    expect(parent.querySelector('[data-option="relax"]')).toBeNull();
    expect(menu.m.options).toBeNull();
    expect(menu.m.settings).toBeNull();
    // A late option change from the closed panel makes no step on the design now open.
    expect(await menu.m.set('relax', false)).toBe(false);
    expect(host.amends).toHaveLength(0);
    expect(host.history).toHaveLength(1);
  });

  it("the game's Unwrap dialog options, at its defaults, each changing the edit in the same step (review I4)", async () => {
    const r = rigDesign();
    const host = steppedHost(r.d);
    const menu = menuOn(host);
    const parent = new FakeEl('div');
    const faces = [{ part: r.b }];
    // The dialog's defaults (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/appearance/ausctextureunwrapdlg.cpp:56-61): size 2 (here the faces' own until typed, R3),
    // angle tolerance 2, align to grid on, axis Y.
    expect(GAME_DIALOG).toEqual({ sizeFt: 2, angleTolDeg: 2, align: true, axis: 1 });
    await menu.m.choose('edges', faces, 'base', parent as never, [4, 4]);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ method: 'edges', angleTolDeg: 2, alignAxis: 1 });
    expect('sizeFt' in (opOf(host.sent[0]!.edits[0]!).args[1] as object)).toBe(false);
    for (const f of ['sizeFt', 'angleTolDeg', 'align', 'axis']) expect(parent.querySelector(`[data-option="${f}"]`), f).not.toBeNull();
    // Each row amends the one step.
    const size = parent.querySelector('[data-field="sizeFt"]')!;
    size.value = '4';
    size.fire('change');
    await menu.m.set('angleTolDeg', 10);
    await menu.m.set('axis', 2);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ sizeFt: 4, angleTolDeg: 10, alignAxis: 2 });
    await menu.m.set('align', false);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ alignAxis: null });
    expect(host.history).toHaveLength(1);
    expect(host.amends).toHaveLength(4);
    // By Face has no angle; Project from View has a size only; conformal none of them.
    expect(optionRows('face', 'base', false)).toMatchObject({ size: true, angle: false, align: true });
    expect(optionRows('view', 'base', false)).toMatchObject({ size: true, angle: false, align: false });
    expect(optionRows('conformal', 'base', false)).toMatchObject({ size: false, angle: false, align: false });
  });

  it("Edges Horizontally and Vertically are the game's two other methods, on Base and Effects", async () => {
    expect(UNWRAP_ITEMS.slice(2, 7)).toEqual(['facing', 'face', 'edges', 'horizontal', 'vertical']);
    for (const l of ['base', 'effect'] as const) for (const id of ['horizontal', 'vertical'] as const) expect(unwrapChoices(l).find((c) => c.id === id)!.enabled).toBe(true);
    const r = rigDesign();
    const host = steppedHost(r.d);
    const menu = menuOn(host);
    expect(await menu.m.choose('vertical', [{ part: r.b }], 'base')).toBe(true);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ method: 'vertical', angleTolDeg: 2, alignAxis: 1 });
    expect(host.sent[0]!.label).toBe(TEXT.surface.uv.steps.unwrapBy(TEXT.surface.uv.unwrap.items.vertical));
  });

  it('two quick option changes make the one step, the panel kept (review M3)', async () => {
    const r = rigDesign();
    const host = steppedHost(r.d);
    const menu = menuOn(host);
    const parent = new FakeEl('div');
    await menu.m.choose('conformal', [{ part: r.a }], 'base', parent as never, [4, 4]);
    const one = menu.m.set('relax', false);
    const two = menu.m.set('relax', true);
    expect([await one, await two]).toEqual([true, true]);
    expect(host.history).toHaveLength(1);
    expect(host.amends).toHaveLength(2);
    expect(menu.m.options).not.toBeNull();
  });

  it("Size is typed and shown in the user's unit, and sent to core in feet (review N3)", async () => {
    const r = rigDesign();
    const host = steppedHost(r.d);
    const parent = new FakeEl('div');
    const m = new UnwrapMenu({ host: () => host, status: () => undefined, sources: async () => ({}), camera: () => ({ eye: [0, 0, 0], right: [1, 0, 0], up: [0, 0, 1] }), project: () => undefined, show: () => undefined, units: () => 'm' });
    await m.choose('facing', [{ part: r.b }], 'base', parent as never, [4, 4]);
    const size = parent.querySelector('[data-field="sizeFt"]')!;
    size.value = '1';
    size.fire('change');
    await new Promise((res) => setTimeout(res, 0));
    await m.set('angleTolDeg', 2);
    // 1 m is 3.2808 ft; the field shows it in metres again.
    expect((opOf(host.sent[0]!.edits[0]!).args[1] as { sizeFt: number }).sizeFt).toBeCloseTo(1 / 0.3048, 9);
    expect(parent.querySelector('[data-field="sizeFt"]')!.value).toBe('1.00 m');
  });
});
