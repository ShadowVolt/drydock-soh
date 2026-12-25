// SPDX-License-Identifier: MIT
// Ctrl+P in the UV editor (Surface B Task 5): one packIslands on the faces shown, and the figures before and after.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { SurfaceFacePick } from '../src/renderer/surface/face-pick';
import { UvEditor } from '../src/renderer/surface/uv-editor';
import { registerUvActions } from '../src/renderer/surface/uv-actions';
import { PackMenu, packFiguresText, sheetOf } from '../src/renderer/surface/pack-menu';
import * as api from '@drydock-soh/core/api';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { CountingRenderer, fakeEdit, manualSchedule, rigCtx, rigOpen, ROW_PICKED } from './helpers/uv-rig';
import { opOf, pictureRig, steppedHost } from './helpers/uv-menus';

const tick = () => new Promise((res) => setTimeout(res, 0));

describe('Pack islands (Ctrl+P)', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('Ctrl+P sends one packIslands and shows waste before and after', async () => {
    const pic = pictureRig(false);
    const host = steppedHost(pic.d, pic.companion);
    const edit = fakeEdit(pic.a);
    const w = rigCtx(host as never, edit);
    const pick = new SurfaceFacePick({ design: () => host.design, edit, hitAt: () => null, facesInBox: () => [], parts: () => w.selection.ids, ctrl: () => false, status: () => undefined });
    const el = new FakeEl('div');
    const ed = new UvEditor(w.ctx, el as never, pick, { renderer: () => new CountingRenderer(), schedule: manualSchedule().schedule, ...ROW_PICKED, ...rigOpen(host as never) });
    edit.sel.setMany([0, 1], 'replace');
    await tick();
    // When the figures are read: how many steps were made by then.
    const readAt: number[] = [];
    const mine = {
      get design() { return host.design; },
      get companion() { return host.companion; },
      get lastVersion() { return host.lastVersion; },
      edit: host.edit.bind(host),
      amend: host.amend.bind(host),
      uvIslands: (f: Parameters<typeof host.uvIslands>[0], l: Parameters<typeof host.uvIslands>[1]) => (readAt.push(host.sent.length), host.uvIslands(f, l)),
    };
    const said: string[] = [];
    const pack = new PackMenu({ host: () => mine, status: (t) => void said.push(t), sources: async () => ({}) });
    const ctx = w.ctx as unknown as { actions: Parameters<typeof registerUvActions>[0] };
    let ran: Promise<boolean> | null = null;
    registerUvActions(ctx.actions, { toggle: () => undefined, open: () => ed, unwrapMenu: () => undefined, pack: () => void (ran = pack.run(ed.view.sel, ed.layer, el as never, [8, 8])) });
    el.querySelector('.uv-area')!.fire('pointerenter');
    // Ctrl+P over the editor reaches Pack islands through the window's actions.
    expect(ed.key({ code: 'KeyP', ctrlKey: true, metaKey: false, altKey: false, shiftKey: false, target: null, preventDefault: () => undefined } as never)).toBe(true);
    expect(await ran!).toBe(true);
    // One step, one packIslands on the faces the editor shows.
    expect(host.sent).toHaveLength(1);
    expect(host.sent[0]!.label).toBe(TEXT.surface.uv.pack.step);
    expect(host.sent[0]!.edits).toHaveLength(1);
    const e = opOf(host.sent[0]!.edits[0]!);
    expect(e.op).toBe('packIslands');
    expect(e.args[0]).toEqual([{ part: pic.a, faces: [0, 1] }]);
    expect(e.args[1]).toMatchObject({ density: 'uniform', rotate: true, keepLook: true });
    // The figures before and after, each with its waste: read once before the step and once after it.
    expect(readAt).toEqual([0, 1]);
    const line = pack.line!;
    const u = TEXT.surface.uv;
    /** What a text puts before what it is given. */
    const head = (say: (given: string) => string): string => say('§').split('§')[0]!;
    expect(line).toContain(head(u.pack.before));
    expect(line).toContain(head(u.pack.after));
    const wastes = [...line.matchAll(new RegExp(u.waste('§').replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace('§', '([0-9.]+)'), 'g'))].map((m) => Number(m[1]));
    expect(wastes).toHaveLength(2);
    expect(said.at(-1)).toBe(line);
    expect(el.querySelector('.pack-options')!.text()).toContain(u.waste(wastes[0]!.toFixed(1)));
    // An option change makes the same step again.
    expect(await pack.set('rotate', false)).toBe(true);
    expect(host.history).toHaveLength(1);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ rotate: false });
    // Two quick option changes make the one step (review M3).
    const one = pack.set('rotate', true), two = pack.set('density', 'keep');
    expect([await one, await two]).toEqual([true, true]);
    expect(host.history).toHaveLength(1);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ rotate: true, density: 'keep' });
    // The switch for overlapping islands: off at first, so none of the options carry overlaps; on, the same step again
    // carries overlaps 'separate'; off again, none (UI follow-up Task 3).
    const box = el.querySelector('.pack-options')!.querySelector('[data-field="separate"]')!;
    expect(box.checked).toBe(false);
    expect(el.querySelector('.pack-options')!.querySelector('[data-option="separate"]')!.text()).toContain(TEXT.surface.uv.pack.separate);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).not.toHaveProperty('overlaps');
    box.checked = true;
    box.fire('change');
    await tick();
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ overlaps: 'separate', rotate: true, density: 'keep' });
    expect(host.history).toHaveLength(1);
    expect(pack.settings).toMatchObject({ separate: true });
    // Two quick changes, one of them this one: still the one step.
    const on = pack.set('separate', false), turn = pack.set('rotate', false);
    expect([await on, await turn]).toEqual([true, true]);
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).not.toHaveProperty('overlaps');
    expect(opOf(host.sent[0]!.edits[0]!).args[1]).toMatchObject({ rotate: false });
    expect(host.history).toHaveLength(1);
    // The picture's size is read from the slot the face shows: its texture index's low four bits (review M4).
    const hi = api.applyEdit(host.design, api.setFaceAttributes(pic.a, [0], { texIndex: 4 | 0x30 } as never)).design;
    expect(sheetOf(hi, [{ part: pic.a, faces: [0] }])).toEqual([256, 256]);
    // On Effects nothing is asked: effect islands aren't packed.
    expect(await pack.run(ed.view.sel, 'effect')).toBe(false);
    expect(said.at(-1)).toBe(u.pack.effects);
    expect(host.history).toHaveLength(1);
    ed.dispose();
  });

  it("another design opening closes the panel, and the pack last made can't be changed on it", async () => {
    const pic = pictureRig(false);
    const host = steppedHost(pic.d, pic.companion);
    const edit = fakeEdit(pic.a);
    const w = rigCtx(host as never, edit);
    const pick = new SurfaceFacePick({ design: () => host.design, edit, hitAt: () => null, facesInBox: () => [], parts: () => w.selection.ids, ctrl: () => false, status: () => undefined });
    const el = new FakeEl('div');
    const ed = new UvEditor(w.ctx, el as never, pick, { renderer: () => new CountingRenderer(), schedule: manualSchedule().schedule, ...ROW_PICKED, ...rigOpen(host as never) });
    edit.sel.setMany([0, 1], 'replace');
    await tick();
    const pack = new PackMenu({ host: () => host as never, status: () => undefined, sources: async () => ({}) });
    expect(await pack.run(ed.view.sel, ed.layer, el as never, [8, 8])).toBe(true);
    expect(el.querySelector('.pack-options')).not.toBeNull();
    pack.forget();
    expect(el.querySelector('.pack-options')).toBeNull();
    expect(pack.settings).toBeNull();
    // A late option change from the closed panel makes no step.
    expect(await pack.set('rotate', false)).toBe(false);
    expect(host.amends).toHaveLength(0);
    expect(host.history).toHaveLength(1);
    ed.dispose();
  });
});
