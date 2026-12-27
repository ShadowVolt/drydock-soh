// SPDX-License-Identifier: MIT
// Delete with a thing of a room picked (renderer/interior/hands/delete-held.ts), over the real hands and the real core: it takes what is picked, and never the room round it.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { InteriorDeps, Px } from '../src/renderer/interior/deps';
import { deleteRooms } from '../src/renderer/interior/delete-rooms';
import { PreviewBoard } from '../src/renderer/interior/drag';
import { setBothSides } from '../src/renderer/interior/hands/both-sides';
import { deleteHeld } from '../src/renderer/interior/hands/delete-held';
import { Hands } from '../src/renderer/interior/hands/hands';
import { HeldThing } from '../src/renderer/interior/hands/held';
import { InteriorState } from '../src/renderer/interior/state';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => ({ resizeWalked: 'leave' }), settingsSoFar: () => ({ resizeWalked: 'leave' }), hallwayEnds: () => ({}) }));

const T = TEXT.interior.hands;
let dom: ReturnType<typeof installFakeDom>;
let off: (() => void)[] = [];
beforeEach(() => {
  dom = installFakeDom();
  Object.assign(window, { addEventListener: () => undefined, removeEventListener: () => undefined });
});
afterEach(() => {
  setBothSides(false);
  for (const fn of off.splice(0).reverse()) fn();
  dom.restore();
});

const box = (name: string, x: number, size: api.Vec3 = [20, 30, 12]): api.Edit => api.makeRoom({ starter: 'box', size, frame: api.translation([x, 0, 0]) }, { name });

async function ship(...edits: readonly api.Edit[]) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  for (const e of edits) await host.edit('made', [e]);
  await settle();
  const state = new InteriorState({ host: () => host });
  const said: string[] = [];
  const viewport = {
    orbit: {}, cssSize: [800, 600], invalidate: () => undefined, inFront: () => true, feetPerPixelAt: () => 0.1, project: (p: api.Vec3): Px => [400 + p[0] * 10, 300 - p[1] * 10],
    basis: () => ({ right: [1, 0, 0], up: [0, 1, 0], toward: [0, 0, 1] }),
    ray: (px: Px) => new THREE.Ray(new THREE.Vector3((px[0] - 400) / 10, (300 - px[1]) / 10, 100), new THREE.Vector3(0, 0, -1)),
  };
  const ctx = {
    session: { host, onState: () => () => undefined }, units: () => 'ft', status: (t: string) => void said.push(t), selection: { ids: [] as number[], set: () => undefined }, jobs: { interior: { now: 'layout' } },
    view: { viewport, element: new FakeEl('div'), edit: { on: false }, activeTool: 'select', pointer: null, onDraw: () => () => undefined, toolPreview: { show: () => undefined }, scene: { boxOf: () => null }, shown: { unpickable: () => new Set() } },
  };
  const held = new HeldThing();
  const d = { ctx, state, host: () => host, surface: () => null, previews: new PreviewBoard(), overlay: new THREE.Group(), held } as unknown as InteriorDeps;
  const hands = new Hands(d, held);
  off.push(host.onChange(() => state.stepped()), state.onChange((what) => hands.update(what)), () => state.stop(), () => hands.dispose());
  state.start();
  await state.fresh;
  await settle();
  const records = (): Readonly<Record<string, api.RoomRecord>> => host.companion.rooms!.rooms;
  const id = (name: string): string => Object.entries(records()).find(([, r]) => r.name === name)![0];
  /** Picks a thing by its name, as a click on it does. */
  const pick = (room: string, of: string, more: Partial<api.GrabAsk> = {}): api.Grab => {
    const g = api.roomGrab(host.design, host.companion, { at: [0, 0, 0], toward: [0, 0, 1], nearFt: 0, room, of, ...more })!;
    state.pickRooms([room]);
    held.pick(g);
    return g;
  };
  const wait = async (): Promise<void> => { for (let i = 0; i < 4; i++) await settle(); };
  /** The wall of a room of one piece that faces along `x`. */
  const wallTo = (room: string, x: 1 | -1): string => [0, 1, 2, 3].map((k) => `p1.${k}`).find((of) => api.roomGrab(host.design, host.companion, { at: [0, 0, 0], toward: [0, 0, 1], nearFt: 0, room, of })!.out[0] * x > 0.9)!;
  return { host, state, held, hands, d, said, records, id, pick, wait, wallTo };
}
const pieces = (r: api.RoomRecord): readonly api.Piece[] => (r.seen.kind === 'pieces' ? r.seen.pieces : []);
const shapeOf = (r: api.RoomRecord): unknown => pieces(r).map((p) => ({ outline: p.outline.map((c) => c.at.map((x) => Number(x.toFixed(4)))), floor: p.floor, ceiling: p.ceiling }));

describe('Delete with a thing of a room picked', () => {
  it('takes an opening by its rim, in one step, and both rooms stay', async () => {
    const t = await ship(box('A', 0), box('B', 20.5));
    const [a, b] = [t.id('A'), t.id('B')];
    await t.host.edit('opening', [api.addRoomLink({ kind: 'opening', from: a, to: b, at: [0, 0, -1, 10, -1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1] as unknown as api.Mat4, outline: [[-2, 0], [2, 0], [2, 7], [-2, 7]].map((at) => ({ at: at as unknown as api.Vec2 })) })]);
    await t.wait();
    const [link] = Object.keys(t.host.companion.rooms!.links);
    t.pick(a, `${link}.top`);
    expect(deleteHeld(t.d)).toBe(true);
    await t.wait();
    expect(Object.keys(t.host.companion.rooms!.links)).toEqual([]);
    expect(Object.keys(t.records())).toEqual([a, b]);
    expect(t.host.undoLabel).toBe(TEXT.interior.links.label.remove);
  });

  it('takes a bay that was just pulled out, on both sides where it was made on both, and leaves the rest as it was', async () => {
    for (const both of [false, true]) {
      setBothSides(both);
      const t = await ship(box('A', 0));
      const a = t.id('A');
      const before = shapeOf(t.records()[a]!);
      t.pick(a, t.wallTo(a, 1), { stretch: [-4, 4] });
      expect(await t.hands.pull({ by: [5, 0, 0], as: 'bay' })).toBe(true);
      await t.wait();
      expect(pieces(t.records()[a]!)).toHaveLength(both ? 3 : 2);
      expect(t.held.made?.what).toBe('bay');
      expect(deleteHeld(t.d)).toBe(true);
      await t.wait();
      expect(shapeOf(t.records()[a]!)).toEqual(before);
      expect(t.host.undoLabel).toBe(T.label.takeBack.bay);
    }
  });

  it('takes a raised floor back to the floor beside it, and leaves no solid block where it stood', async () => {
    const t = await ship(box('A', 0));
    const a = t.id('A');
    const g = t.pick(a, t.wallTo(a, 1), { stretch: [-4, 4] });
    t.held.pick({ ...g, at: [g.at[0], g.at[1], 2] });
    expect(await t.hands.pull({ by: [-6, 0, 0], as: 'raised' })).toBe(true);
    await t.wait();
    expect(pieces(t.records()[a]!).some((p) => p.floor.z > 1)).toBe(true);
    expect(t.held.made?.what).toBe('raised');
    expect(deleteHeld(t.d)).toBe(true);
    await t.wait();
    const now = pieces(t.records()[a]!);
    expect(now.map((p) => p.floor.z)).toEqual(now.map(() => 0));
    // The whole floor is there: 20 by 30 ft.
    const area = (p: api.Piece): number => Math.abs(p.outline.reduce((n, c, i) => { const e = p.outline[(i + 1) % p.outline.length]!.at; return n + c.at[0] * e[1] - e[0] * c.at[1]; }, 0)) / 2;
    expect(now.reduce((n, p) => n + area(p), 0)).toBeCloseTo(600, 1);
    expect(t.host.undoLabel).toBe(T.label.takeBack.raised);
  });

  /** A hall in which one floats, with a platform in its middle. */
  const withPlatform = async () => {
    const t = await ship(box('Hall', 0, [60, 60, 40]));
    const hall = t.id('Hall');
    await t.host.edit('floats', [api.setRoom(hall, { gravity: [{ mode: 'none', down: { kind: 'flat', dir: [0, 0, -1] }, middle: 'weightless', pieces: null }] })]);
    await t.host.edit('platform', [api.makeRoom({ starter: 'box', size: [12, 12, 8], frame: api.translation([0, 0, 15]) }, { name: 'Deck', platform: { in: hall } })]);
    await t.wait();
    return { ...t, hall, deck: t.id('Deck') };
  };
  it('takes a platform by its floor, and leaves the room round it', async () => {
    const t = await withPlatform();
    t.pick(t.deck, 'p1.floor');
    expect(deleteHeld(t.d)).toBe(true);
    await t.wait();
    expect(Object.keys(t.records())).toEqual([t.hall]);
    expect(t.host.undoLabel).toBe(T.label.takeBack.platform);
  });
  it('takes a platform with the room it stands in', async () => {
    const t = await withPlatform();
    t.state.pickRooms([t.hall]);
    expect(await deleteRooms(t.d)).toBe(true);
    await t.wait();
    expect(t.records()).toEqual({});
    expect(t.host.design.parts).toHaveLength(0);
  });
  it('takes a room and its platform in one step where both are picked', async () => {
    const t = await withPlatform();
    t.state.pickRooms([t.hall, t.deck]);
    expect(await deleteRooms(t.d)).toBe(true);
    await t.wait();
    expect(t.records()).toEqual({});
    expect(t.host.undoLabel).toBe(TEXT.interior.label.delete(1));
  });

  it('takes nothing of a plain wall or floor and says so, and once Esc picked the room the rooms are what goes', async () => {
    const t = await ship(box('A', 0));
    const a = t.id('A');
    const step = t.host.undoLabel;
    for (const of of ['p1.1', 'p1.floor', 'p1.1/ceiling']) {
      t.pick(a, of);
      expect(deleteHeld(t.d), of).toBe(true);
      await t.wait();
      expect(t.said.at(-1)).toBe(T.onlyPart);
    }
    // A bay that another step came after is a wall like any other.
    t.pick(a, t.wallTo(a, 1), { stretch: [-4, 4] });
    await t.hands.pull({ by: [5, 0, 0], as: 'bay' });
    await t.wait();
    await t.host.edit('name', [api.setRoom(a, { name: 'Z' })]);
    await t.wait();
    deleteHeld(t.d);
    await t.wait();
    expect(pieces(t.records()[a]!)).toHaveLength(2);
    expect(t.host.undoLabel).not.toBe(step);
    t.held.pick(null);
    expect(deleteHeld(t.d)).toBe(false);
  });
});
