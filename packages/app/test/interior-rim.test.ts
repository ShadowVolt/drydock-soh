// SPDX-License-Identifier: MIT
// Rim Barrier in the form of Entrance › Open to Space (renderer/interior/link-tool.ts): off to begin with, there for a floor and a wall, and part of the edit only when it is on.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { LinkTool } from '../src/renderer/interior/link-tool';
import type { ToolWith } from '../src/renderer/interior/state';
import type { Doorway } from '../src/shared/interior-protocol';
import { TEXT } from '../src/shared/text';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';
import { furnishRig } from './helpers/furnish-rig';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({}), settingsSoFar: () => null, hallwayEnds: () => ({}) }));

const T = TEXT.interior.links;
let dom: ReturnType<typeof installFakeDom>;
let end: () => void = () => undefined;
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => {
  end();
  dom.restore();
});

/** Into the room, whose up is the ship's. */
const INTO = { floor: [0, 0, 1], wall: [0, -1, 0], ceiling: [0, 0, -1] } as const;
type In = keyof typeof INTO;

async function open(w: ToolWith = { space: true }) {
  const t = await furnishRig();
  Object.assign(t.view.viewport, { onAfterRender: () => () => undefined });
  t.state.openTool('opening', w);
  const tool = new LinkTool(t.d, 'opening');
  end = () => {
    tool.dispose();
    t.end();
  };
  const sent: api.Edit[] = [];
  vi.spyOn(t.host, 'edit').mockImplementation((async (_label: string, edits: readonly api.Edit[]) => (sent.push(...edits), { notes: [], warnings: [] })) as never);
  const place = (where: In, to: Doorway['to'] = null): Doorway => {
    const [x, y, z] = INTO[where];
    const up = where === 'wall' ? [0, 0, 1] : [0, 1, 0];
    const at = [[1, 0, 0], up, [x, y, z]];
    return {
      at: [0, 1, 2].flatMap((r) => [at[0]![r]!, at[1]![r]!, at[2]![r]!, 0]).concat([0, 0, 0, 1]) as unknown as api.Mat4,
      outline: [[-2, 0], [2, 0], [2, 7], [-2, 7]].map((p) => ({ at: p as unknown as api.Vec2 })),
      from: t.room('Corridor'), to, names: ['Corridor', null], walls: [], line: null, hatch: where !== 'wall', drop: null, tooFar: null,
    };
  };
  /** Points at a place, as the worker's answer does. */
  const point = (w: Doorway | null): void => {
    Object.assign((tool as unknown as { aim: object }).aim, { now: w });
    tool.update(new Set());
  };
  const rim = (): FakeEl | undefined => (tool.panel as unknown as FakeEl).querySelectorAll('.check').find((e) => e.text() === T.rimBarrier);
  const turn = (on: boolean): void => {
    const input = rim()!.querySelector('input')!;
    input.checked = on;
    input.fire('change');
  };
  const spec = (): api.RoomLinkSpec => sent.filter((e) => e.op === 'addRoomLink').at(-1)!.args[0] as api.RoomLinkSpec;
  return { ...t, tool, place, point, rim, turn, spec };
}

describe('Rim Barrier', () => {
  it('is off to begin with, and holds the rim in a floor and in a wall once it is on', async () => {
    const t = await open();
    expect(t.rim()!.querySelector('input')!.checked).toBe(false);
    await t.tool.make(t.place('floor'));
    expect(t.spec()).toMatchObject({ kind: 'opening', to: 'outside' });
    expect(t.spec()).not.toHaveProperty('hold');
    t.turn(true);
    for (const where of ['floor', 'wall'] as const) {
      await t.tool.make(t.place(where));
      expect(t.spec().hold, where).toBe(true);
    }
  });
  it("isn't there for a ceiling, nor for an opening into a room, and holds nobody there", async () => {
    const t = await open();
    t.turn(true);
    t.point(t.place('floor'));
    expect(t.rim()!.hidden).toBe(false);
    t.point(t.place('wall'));
    expect(t.rim()!.hidden).toBe(false);
    for (const w of [t.place('ceiling'), t.place('wall', t.room('Port cabin'))]) {
      t.point(w);
      expect(t.rim()!.hidden).toBe(true);
      await t.tool.make(w);
      expect(t.spec()).not.toHaveProperty('hold');
    }
  });
  it("isn't in the form of an opening between rooms", async () => {
    expect((await open({})).rim()).toBeUndefined();
  });
});
