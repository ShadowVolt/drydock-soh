// SPDX-License-Identifier: MIT
// Working places from Furnish's shelf: one step for the desk, the screen, the seat and whoever works there, on a wall and on a floor (renderer/interior/workplace-tool.ts).
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TEXT } from '../src/shared/text';
import type { Aimed, RoomAim } from '../src/renderer/interior/room-aim';
import { BUTTONS } from '../src/renderer/interior/shelf-kinds';
import { partRows } from '../src/renderer/view/part-rows';
import { workplaceAt, WORK_KINDS, WORKPLACES, WorkplaceTool, type WorkKind } from '../src/renderer/interior/workplace-tool';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { installFakeDom } from './helpers/fake-dom';
import { furnishRig } from './helpers/furnish-rig';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({}), settingsSoFar: () => null, hallwayEnds: () => ({}) }));

let dom: ReturnType<typeof installFakeDom>;
const ends: (() => void)[] = [];
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => {
  for (const end of ends.splice(0).reverse()) end();
  dom.restore();
});

/** The floor lies 3.5 m under the ship's middle, as in the rig. */
const FLOOR = -3.5 * M;
const aimed = (more: Partial<Aimed> = {}): Aimed => ({ room: 'room-1', point: [0, 0, FLOOR], normal: [0, 0, 1], up: [0, 0, 1], toward: [0, -1, 0], object: null, ...more });
const spec = (e: api.Edit | null): api.UseSpec => e!.args[1] as api.UseSpec;

describe('the edit of a working place', () => {
  it('has the desk, the seat for those who sit, and a module only where there is nothing to choose', () => {
    for (const kind of WORK_KINDS) {
      const s = spec(workplaceAt(kind, aimed()));
      expect([s.kind, s.type, s.desk, s.seat, s.module], kind).toEqual(['station', WORKPLACES[kind].type, 'block', kind === 'medic' || kind === 'transporter' ? undefined : 'block', kind === 'sensor' ? 263 : undefined]);
    }
  });
  it('on an object has no desk of its own and is attached to it', () => {
    const s = spec(workplaceAt('helm', aimed({ object: 12, point: [0, 0, FLOOR + M] })));
    expect([s.attachTo, s.desk, s.seat]).toEqual([12, undefined, 'block']);
  });
  it('on a wall the screen hangs where it was clicked, no lower or higher than somebody can work at it', () => {
    const at = (up: number): number => (spec(workplaceAt('helm', aimed({ normal: [1, 0, 0], point: [0, 0, FLOOR + up * M], floor: { at: [0.5, 0, FLOOR], up: [0, 0, 1] } }))).at![11]! - FLOOR) / M;
    expect([at(1.2), at(0.2), at(2.3)]).toEqual([expect.closeTo(1.2, 6), expect.closeTo(0.9, 6), expect.closeTo(1.5, 6)]);
  });
  it('on the wall of a ring goes by the up there is there', () => {
    // A wall whose up is +x, clicked 3 m over its floor: the screen comes down to 1.5 m, along that up.
    const e = workplaceAt('helm', aimed({ normal: [0, 1, 0], up: [1, 0, 0], point: [3 * M, 0, 0], floor: { at: [0, 0.5, 0], up: [1, 0, 0] } }));
    const at = spec(e).at!;
    expect([at[3], at[1], at[5], at[9]].map((x) => Number(x!.toFixed(6)))).toEqual([Number((1.5 * M).toFixed(6)), 1, 0, 0]);
  });
  it('on a wall with no floor under it is none', () => {
    expect(workplaceAt('helm', aimed({ normal: [1, 0, 0] }))).toBeNull();
  });
  it('is none on a ceiling', () => {
    expect(workplaceAt('helm', aimed({ normal: [0, 0, -1] }))).toBeNull();
  });
});

describe('on the shelf', () => {
  it('every kind has a button with an icon of its own', () => {
    const items = BUTTONS.furnish.find((b) => b.id === 'workplace')!.kinds({} as never).filter((k) => (WORK_KINDS as readonly string[]).includes(k.id));
    expect(items.map((x) => x.id)).toEqual(WORK_KINDS);
    expect(new Set(items.map((x) => x.icon)).size).toBe(WORK_KINDS.length);
  });
});

describe('a click', () => {
  /** The tool of a kind, with the pointer aimed at `on` whatever the view has. */
  async function tool(kind: WorkKind, on: (room: string) => Aimed | { readonly room: null } | null) {
    const t = await furnishRig();
    t.state.openTool('workplace', { work: kind });
    const w = new WorkplaceTool(t.d);
    ends.push(() => t.end(), () => w.dispose());
    (w as unknown as { aim: RoomAim }).aim.at = () => on(t.room('Corridor'));
    return { ...t, w, /** How many parts of these types the ship has. */ count: (...types: number[]) => partRows(t.host.design).filter((p) => types.includes(p.type)).length };
  }

  it('puts all of it in as one step, and one undo takes it all out', async () => {
    const t = await tool('helm', (room) => aimed({ room }));
    const step = t.host.undoLabel;
    const before = t.count(api.PART_TYPES.StationHelm, api.PART_TYPES.Mesh);
    expect(t.w.click([0, 0], { ctrl: false, shift: false })).toBe(true);
    await t.wait();
    // The screen, the desk and the seat.
    expect(t.count(api.PART_TYPES.StationHelm, api.PART_TYPES.Mesh) - before).toBe(3);
    expect(t.host.undoLabel).toBe(TEXT.interior.workplace.label(TEXT.interior.workplace.kinds.helm));
    expect(t.said.at(-1)).toContain(TEXT.interior.workplace.more);
    expect(t.state.tool).toBe('workplace');
    await t.host.undo();
    await t.wait();
    expect([t.count(api.PART_TYPES.StationHelm, api.PART_TYPES.Mesh), t.host.undoLabel]).toEqual([before, step]);
  });
  it('a medic stands: the screen and the desk alone', async () => {
    const t = await tool('medic', (room) => aimed({ room }));
    const before = t.count(api.PART_TYPES.Mesh);
    t.w.click([0, 0], { ctrl: false, shift: false });
    await t.wait();
    expect(t.count(api.PART_TYPES.Mesh) - before).toBe(1);
  });
  it('a sensor station has its module', async () => {
    const t = await tool('sensor', (room) => aimed({ room }));
    t.w.click([0, 0], { ctrl: false, shift: false });
    await t.wait();
    const { id } = partRows(t.host.design).find((p) => p.type === api.PART_TYPES.StationSensor)!;
    const m = api.partModule(t.host.design, id)!;
    // The number stands in the app because it is the only one that fits.
    expect([m.module, m.fits.map((x) => x.cid)]).toEqual([263, [263]]);
  });
  it('says why where it can go nowhere, and makes no step', async () => {
    const step = async (on: Parameters<typeof tool>[1], words: string): Promise<void> => {
      const t = await tool('helm', on);
      const was = t.host.undoLabel;
      t.w.click([0, 0], { ctrl: false, shift: false });
      await t.wait(1);
      expect([t.said.at(-1), t.host.undoLabel]).toEqual([words, was]);
    };
    await step(() => null, TEXT.interior.place.nowhere);
    await step(() => ({ room: null }), TEXT.interior.uses.inNoRoom);
    await step((room) => aimed({ room, normal: [0, 0, -1] }), TEXT.interior.workplace.noPlace);
  });
});
