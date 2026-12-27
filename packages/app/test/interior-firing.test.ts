// SPDX-License-Identifier: MIT
// Firing Point on the card of a fire control station or console (renderer/interior/things/firing-row.ts), and the tool that
// picks it (firing-tool.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import { firingTool } from '../src/renderer/interior/firing-tool';
import { goBehind } from '../src/renderer/interior/land-aim';
import { FiringRow, fireControl } from '../src/renderer/interior/things/firing-row';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { columnsOf, hullBox, saying, settle, under } from './helpers/column-ship';

const HIT = { part: 0, point: [3, 4, 5] as api.Vec3, normal: [0, 0, 1] as api.Vec3, face: 0, distance: 1 };
const BEHIND = { ...HIT, point: [3, 4, 9] as api.Vec3, distance: 5 };
vi.mock('../src/renderer/view/landing', async (real) => ({ ...(await real<object>()), seenAlong: () => [HIT, BEHIND] }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  vi.stubGlobal('Element', FakeEl);
  vi.stubGlobal('HTMLElement', FakeEl);
});
afterEach(() => {
  vi.unstubAllGlobals();
  dom.restore();
});

const t = TEXT.interior.firing;
const station = (type: 'StationFireControl' | 'ConsoleFireControl' | 'StationHelm', x: number): api.Edit => api.addPartOfType(type as never, { at: [x, 0, 0.02], facing: [0, 1, 0], size: [2, 2], up: [0, 0, 1] } as never);

async function rig() {
  const x = await columnsOf([hullBox(), station('StationFireControl', 0), station('ConsoleFireControl', 6), station('StationHelm', -6)]);
  const idOf = (type: number): number => x.host.design.parts.find((p) => p.type === type)!.id;
  const gun = idOf(api.PART_TYPES.StationFireControl);
  HIT.part = idOf(api.PART_TYPES.Hull);
  const pick = (id: number): void => void ((x.d.ctx.selection.ids as number[]).splice(0, Infinity, id));
  Object.assign(x.d.ctx.view, { element: new FakeEl('div'), viewport: { invalidate: () => undefined, ray: () => null, cssSize: [800, 600] }, shown: { snapSkip: () => new Set() } });
  const point = (): api.FiringPoint => api.firingPoint(x.host.design, x.host.companion, gun);
  const click = async (): Promise<void> => {
    x.state.openTool('firingPoint', { part: gun });
    firingTool(x.d).click!([0, 0], { ctrl: false, shift: false });
    await settle();
    await settle();
  };
  return { ...x, gun, idOf, pick, point, click };
}

describe('Firing Point', () => {
  it('a console has it too, a helm doesn\'t', async () => {
    const x = await rig();
    for (const [type, has] of [[api.PART_TYPES.StationFireControl, true], [api.PART_TYPES.ConsoleFireControl, true], [api.PART_TYPES.StationHelm, false]] as const) {
      x.pick(x.idOf(type));
      expect(fireControl(x.d), String(type)).toBe(has ? x.idOf(type) : null);
    }
  });

  it('Pick, a click, one step', async () => {
    const x = await rig();
    const row = new FiringRow(x.d);
    row.show(x.gun);
    expect(x.point().atStation).toBe(true);
    saying(row.element as unknown as FakeEl, t.pick)[0]!.fire('click');
    expect([x.state.tool, x.state.toolWith.part]).toEqual(['firingPoint', x.gun]);
    await x.click();
    expect(x.state.tool).toBeNull();
    expect(x.point()).toMatchObject({ at: HIT.point, atStation: false, part: HIT.part, lost: false });
    expect(x.host.undoLabel).toBe(t.label.set);
    await x.host.undo();
    expect(x.point().atStation).toBe(true);
  });

  it('the part at the pointer lights up with its name before the click, and the key goes on to the one behind', async () => {
    const x = await rig();
    x.state.openTool('firingPoint', { part: x.gun });
    BEHIND.part = x.idOf(api.PART_TYPES.StationHelm);
    const tool = firingTool(x.d);
    const lit = (): number => {
      let n = 0;
      x.d.overlay.getObjectByName('firing point at the pointer')!.traverse((o) => void (n += o.visible && (o as THREE.Mesh).isMesh ? 1 : 0));
      return n;
    };
    expect(lit()).toBe(0);
    tool.hover!([10, 10]);
    expect(lit()).toBe(1);
    const first = tool.name!([10, 10]);
    expect(first).toBeTruthy();
    expect(x.point().atStation).toBe(true);
    goBehind([10, 10]);
    tool.hover!([10, 10]);
    expect(tool.name!([10, 10])).not.toBe(first);
    tool.click!([10, 10], { ctrl: false, shift: false });
    await settle();
    await settle();
    expect(x.point()).toMatchObject({ at: BEHIND.point, part: BEHIND.part });
    tool.left!();
    expect(lit()).toBe(0);
    tool.dispose();
  });

  it('Esc keeps the old point', async () => {
    const x = await rig();
    await x.click();
    x.state.openTool('firingPoint', { part: x.gun });
    const tool = firingTool(x.d);
    // It has nothing of its own for Esc to take back, so Esc closes it.
    expect([tool.letGo, tool.back]).toEqual([undefined, undefined]);
    x.state.openTool(null);
    expect(x.point().at).toEqual(HIT.point);
  });

  it('Esc in a place field, or leaving it with no number in it, makes no step', async () => {
    const x = await rig();
    await x.click();
    const row = new FiringRow(x.d);
    row.show(x.gun);
    const field = under(row.element as unknown as FakeEl).find((e) => e.attrs['aria-label'] === t.place[0])!;
    const [was, label] = [x.point().at, x.host.undoLabel];
    await x.host.undo();
    await x.host.redo();
    const mark = x.host.mark;
    field.value = '7';
    field.fire('input');
    field.fire('keydown', { key: 'Escape' });
    field.fire('blur');
    await settle();
    expect([x.point().at, x.host.undoLabel, x.host.mark]).toEqual([was, label, mark]);
    for (const text of ['12', '12x']) {
      field.value = text;
      field.fire('input');
    }
    field.fire('blur');
    await settle();
    expect([x.point().at, x.host.mark]).toEqual([was, mark]);
  });

  it('At Station takes it back, and a typed place is made as the field is left', async () => {
    const x = await rig();
    await x.click();
    const row = new FiringRow(x.d);
    row.show(x.gun);
    const element = row.element as unknown as FakeEl;
    const field = under(element).find((e) => e.attrs['aria-label'] === t.place[0])!;
    field.value = '2';
    field.fire('input');
    await settle();
    expect(x.point().at).toEqual(HIT.point);
    field.fire('blur');
    await settle();
    expect(x.point().at[0]).not.toBeCloseTo(HIT.point[0], 3);
    expect(x.point().part).toBe(HIT.part);
    row.show(x.gun);
    saying(element, t.atStation)[0]!.fire('click');
    await settle();
    expect(x.point().atStation).toBe(true);
  });
});
