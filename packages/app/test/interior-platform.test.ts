// SPDX-License-Identifier: MIT
// Platforms in the Interior tab: the tool that draws them (renderer/interior/platform-tool.ts), and what a card has for them: Gravity Height (column/card-height.ts), the edges of
// any room (column/card-edges.ts), and what else a pull could have made. The tool runs over a host that keeps what is made; the card over the real core.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import { Card } from '../src/renderer/interior/column/card';
import { edgeWords, sidesOf, type Side } from '../src/renderer/interior/column/card-edges';
import { heightWords, platformIn } from '../src/renderer/interior/column/card-height';
import type { CardRowId } from '../src/renderer/interior/column/card-row';
import { openCardRow } from '../src/renderer/interior/column/open-rows';
import type { Px } from '../src/renderer/interior/deps';
import { setBothSides } from '../src/renderer/interior/hands/both-sides';
import { lineFor } from '../src/renderer/interior/hands/line';
import { NEW_ROOM_FT } from '../src/renderer/interior/hands/new-room';
import { interiorFigures } from '../src/renderer/interior/interior-workspace';
import type { Height } from '../src/renderer/interior/land-height';
import { OutlineTool } from '../src/renderer/interior/outline-tool';
import type { Landing } from '../src/renderer/interior/place-tool';
import { platformTool } from '../src/renderer/interior/platform-tool';
import type { ToolWith } from '../src/renderer/interior/state';
import { labelOf } from '../src/renderer/view/picking';
import { KEYMAP } from '../src/shared/keys';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { columnsOf, hullBox, roomAt, settle, under } from './helpers/column-ship';
import { handsRig, means, wall, type HandsRig } from './helpers/hands-rig';

const core = vi.hoisted(() => ({ wholeFloor: vi.fn() }));
vi.mock('@drydock-soh/core/api', async (own) => ({ ...(await own<typeof import('@drydock-soh/core/api')>()), ...core }));
const settings = vi.hoisted(() => ({ resizeWalked: 'leave', newRoomPictures: 'own' }));
vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => settings, settingsSoFar: () => settings, changeSettings: async () => true, hallwayEnds: () => ({}) }));
/** Where the pointer lands: on a level 20 ft up, in this room. */
const there = vi.hoisted(() => ({ z: 20, room: 'room-1' as string | null, more: false }));
vi.mock('../src/renderer/interior/place-tool', async (own) => {
  const { levelAt } = await import('../src/renderer/interior/level-surface');
  const landOn = (d: { ctx: { view: { viewport: { ray(px: Px): THREE.Ray } } } }, px: Px, o: { typed?: number | null } = {}): Landing => {
    const z = o.typed ?? there.z;
    const on = levelAt(z);
    const hit = on.hit(d.ctx.view.viewport.ray(px))!;
    const height: Height = { at: hit.at, z, from: 'floating', of: null, more: there.more };
    return { on, ...hit, height };
  };
  return { ...(await own<object>()), landOn, hostAt: () => there.room };
});

const T = TEXT.interior.platform;
const E = TEXT.interior.card.edges;

describe('the tool', () => {
  // The hands do nothing here: their questions aren't asked.
  const hands = { roomGrab: vi.fn(), pullMeans: vi.fn(), pullMade: vi.fn() };
  const typed: (number | null)[] = [null, null, null];
  const ring: readonly api.Vec3[] = [[-8, -8, 20], [8, -8, 20], [0, 9, 20]];
  const free = { ctrl: true, shift: false };
  let r: HandsRig;
  beforeEach(async () => {
    Object.assign(there, { z: 20, room: 'room-1', more: false });
    typed.fill(null);
    core.wholeFloor.mockReset().mockReturnValue(ring);
    r = await handsRig(hands, { rooms: { 'room-1': { name: 'Hall', parts: [], gravity: [], inside: [] } } });
    const number = { at: (i = 0) => typed[i] ?? null, show: () => undefined, typed: () => undefined, entered: () => undefined, clear: () => undefined, hide: () => undefined };
    Object.assign(r.pane, { pull: { number }, onUnits: () => () => undefined });
    Object.assign(r.d.ctx, { keymap: () => KEYMAP });
  });
  afterEach(() => r.end());
  const open = (platform: NonNullable<ToolWith['platform']>): ReturnType<typeof platformTool> => {
    r.state.openTool('platform', { platform });
    return platformTool(r.d);
  };
  /** How many lines are drawn for the whole floor. */
  const lines = (): number => {
    let n = 0;
    r.overlay.getObjectByName('whole floor')?.traverse((x) => {
      if (x instanceof THREE.LineSegments && x.visible) n += x.geometry.getAttribute('position').count / 2;
    });
    return n;
  };

  it('each kind makes one step', async () => {
    const box = open('box');
    expect(box.grips!.takes([400, 300])).toBe(true);
    const drag = box.grips!.start([400, 300])!;
    drag.move([500, 100], free);
    drag.release();
    await r.settle();
    box.dispose();
    const floor = open('floor');
    expect(floor.click!([420, 300], free)).toBe(true);
    await r.settle();
    floor.dispose();
    expect(r.made.map((m) => [m.label, m.edits.map((e) => e.op)])).toEqual([[TEXT.interior.outline.label.platform, ['makeRoom']], [TEXT.interior.outline.label.platform, ['makeRoom']]]);
    const [a, b] = r.made.map((m) => m.edits[0]!.args as unknown as readonly [api.StarterShape, api.MakeRoomOptions]);
    expect(a![0].size!.map((x) => Number(x.toFixed(6)))).toEqual([10, 20, NEW_ROOM_FT]);
    // Its top, not its underside, is where the pointer lands.
    expect(a![0].frame![11]).toBe(20);
    expect([a![1].platform, b![1].platform]).toEqual([{ in: 'room-1' }, { in: 'room-1', whole: true }]);
    expect([3, 7, 11].map((i) => Number(b![0].frame![i]!.toFixed(6)))).toEqual([2, 0, 20]);
    expect([a![1].name, b![1].name]).toEqual([TEXT.interior.newRoom.platformName(1), TEXT.interior.newRoom.platformName(1)]);
    const corners = open('corners');
    expect(corners).toBeInstanceOf(OutlineTool);
    corners.dispose();
  });
  it('is made on the other side too while Mirror Rooms is on', async () => {
    setBothSides(true);
    const floor = open('floor');
    floor.click!([420, 300], free);
    await r.settle();
    floor.dispose();
    setBothSides(false);
    expect(r.made[0]!.edits[0]!.args[1]).toMatchObject({ twin: true, platform: { in: 'room-1', whole: true } });
  });
  it('is cut out of a walked space made outside Drydock where Preferences say to build those again, and leaves it to the core where they say to keep them', async () => {
    const made = async (resizeWalked: 'leave' | 'remake'): Promise<api.PlatformOptions | undefined> => {
      settings.resizeWalked = resizeWalked;
      const floor = open('floor');
      floor.click!([420, 300], free);
      await r.settle();
      floor.dispose();
      settings.resizeWalked = 'leave';
      return (r.made.at(-1)!.edits[0]!.args[1] as api.MakeRoomOptions).platform;
    };
    expect(await made('remake')).toEqual({ in: 'room-1', whole: true, walkedToo: true });
    expect(await made('leave')).toEqual({ in: 'room-1', whole: true });
  });
  it('goes by the height that is typed before the drag', async () => {
    const box = open('box');
    box.hover!([400, 300]);
    typed[0] = 12;
    const drag = box.grips!.start([400, 300])!;
    typed.fill(null);
    drag.move([500, 100], free);
    drag.release();
    await r.settle();
    expect((r.made[0]!.edits[0]!.args[0] as api.StarterShape).frame![11]).toBe(12);
    box.dispose();
  });
  it('Whole Floor shows the outline that the core gives for the height pointed at', () => {
    const floor = open('floor');
    floor.hover!([420, 300]);
    expect(core.wholeFloor).toHaveBeenLastCalledWith(r.host.design, r.host.companion, 'room-1', [2, 0, 20]);
    expect(lines()).toBe(3);
    floor.left!();
    expect(lines()).toBe(0);
    floor.dispose();
  });
  it('Whole Floor is off outside a room, and where the room has no floor at that height', async () => {
    const floor = open('floor');
    there.room = null;
    floor.hover!([420, 300]);
    expect(lines()).toBe(0);
    floor.click!([420, 300], free);
    expect(r.said.at(-1)).toBe(T.noRoom);
    expect(r.line()).toBe(T.noRoom);
    there.room = 'room-1';
    core.wholeFloor.mockReturnValue(null);
    floor.hover!([420, 300]);
    expect([lines(), r.element.querySelector('.hands-line')!.hidden]).toEqual([0, true]);
    floor.click!([420, 300], free);
    expect(r.said.at(-1)).toBe(T.noFloor);
    await r.settle();
    expect(r.made).toEqual([]);
    floor.dispose();
  });
  it('Box makes none outside a room, by a click, or by a drag that is too short, and says why', async () => {
    const box = open('box');
    there.room = null;
    expect(box.grips!.start([400, 300])).toBeNull();
    expect(r.said.at(-1)).toBe(T.noRoom);
    there.room = 'room-1';
    expect(box.click!([400, 300], free)).toBe(true);
    expect(r.said.at(-1)).toBe(TEXT.interior.hands.tooShort);
    r.said.length = 0;
    const drag = box.grips!.start([400, 300])!;
    drag.move([402, 301], free);
    drag.release();
    expect(r.said.at(-1)).toBe(TEXT.interior.hands.tooShort);
    await r.settle();
    expect(r.made).toEqual([]);
    box.dispose();
  });

  it('the line over a wall or a sill says platform where a pull makes one', () => {
    const t = TEXT.interior.hands;
    const says = (o: Partial<api.Grab>, more: Parameters<typeof lineFor>[3] = {}): string => lineFor(wall(o), null, 'ft', more);
    expect(says({}, { platform: true })).toBe(t.over.wallPlatform);
    expect(says({ held: 'sill' }, { platform: true })).toBe(t.over.sillPlatform);
    expect(says({ held: 'floor', of: 'p1.floor' }, { ofPlatform: true })).toBe(t.platformFloor);
    expect(says({ held: 'edge', of: 'p1.1/floor' }, { ofPlatform: true })).toBe(t.platformEdge);
    // A ball's wall is moved, whatever it could be made into.
    expect(says({ of: 'a7' }, { platform: true })).toBe(t.area);
    expect(lineFor(wall(), means({ what: 'platform' }), 'ft')).toBe(t.holding(t.as.platform, '6.00 ft'));
  });
});

// ------------------------------------------------------------------ the card

describe('the sides of a room', () => {
  const edge = (key: string, holds: api.EdgeHolds, by: number | null = null): api.RoomEdge => ({ key, holds, a: [0, 0, 0], b: [1, 0, 0], by });
  it('are those with something to choose, a curved one as one, and those that are joined', () => {
    const sides = sidesOf([edge('p1.0', 'hull', 1), edge('p1.1', 'barrier', 7), edge('p1.2', 'open'), edge('p1.2', 'hull', 1), edge('p1.3', 'goes-on'), edge('p1.4', 'no'), edge('p1.5', 'window', 3)], new Set());
    expect(sides.map((s): unknown => [s.key, s.is, s.by, s.lines.length])).toEqual([['p1.1', 'held', 7, 1], ['p1.2', 'open', null, 2], ['p1.3', 'joined', null, 1], ['p1.4', 'open', null, 1]]);
  });
  it("are held where one of Drydock's barriers stands, whatever gets past it, and only another's can't be opened", () => {
    expect(sidesOf([edge('p1.0', 'no'), edge('p1.1', 'barrier', 7), edge('p1.2', 'barrier', 9)], new Set(['p1.0', 'p1.1'])).map((s): unknown => [s.key, s.is, s.by])).toEqual([['p1.0', 'held', null], ['p1.1', 'held', null], ['p1.2', 'held', 9]]);
  });
  it('are said in a line, and nothing is where there is nothing to choose', () => {
    const side = (is: Side['is']): Side => ({ key: is, is, lines: [], by: null });
    expect(edgeWords([side('open'), side('joined')])).toBe(E.open);
    expect(edgeWords([side('held'), side('held')])).toBe(E.held);
    expect(edgeWords([side('held'), side('open'), side('joined')])).toBe(E.said(1, 2));
    expect([edgeWords([side('joined')]), edgeWords([])]).toEqual([null, null]);
  });
});

it('a gravity height is said by its name, or as a length', () => {
  const length = (ft: number): string => `${ft} ft`;
  expect([heightWords(['jump-out'], length), heightWords(['full', 'full'], length), heightWords([6], length)]).toEqual([T.jumpOut, T.fullHeight, '6 ft']);
  expect(heightWords(['full', 6], length)).toBe(TEXT.interior.card.differs);
  expect([platformIn(null), platformIn({}), platformIn({ extra: { platform: { gravity: 'full' } } })]).toEqual([null, null, { gravity: 'full' }]);
});

it('the summary of the interior counts platforms by themselves', () => {
  const room = (o: object = {}): object => ({ kind: 'room', platform: false, worst: null, ...o });
  expect(interiorFigures({ rooms: [room(), room({ platform: true }), room({ platform: true }), room({ kind: 'corridor' })] } as never)).toEqual([['rooms', 1], ['corridors', 1], ['platforms', 2]]);
});

describe('on the card', () => {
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

  const gravity = (mode: 'on' | 'none'): readonly api.GravityArea[] => [{ mode, down: { kind: 'flat', dir: [0, 0, -1] }, middle: 'weightless', pieces: null }];
  /** A hall in which one floats, with a platform of 3 by 3 m in its middle, and a porch on top of the hull, a floor alone, whose four sides have barriers. The mast makes the ship as high as that. */
  async function ship() {
    const porch = api.makeRoom({ starter: 'box', size: [4 * M, 4 * M, 2.7 * M], frame: api.translation([0, 6 * M, 4.5 * M]) }, { name: 'Porch', surfaces: { floor: 'plain', walls: 'none', ceiling: 'none' } });
    const mast = api.addPartOfType('Hull', { faces: api.box([-0.5 * M, 12 * M, 4 * M], [0.5 * M, 13 * M, 9 * M]) });
    const x = await columnsOf([hullBox(), mast, roomAt('Hall', [8, 12, 6], [0, -6, 0.5]), porch]);
    const p = x.put(new Card(x.d));
    const wait = async (): Promise<void> => {
      for (let i = 0; i < 6; i++) await settle();
    };
    const step = async (...edits: readonly api.Edit[]): Promise<void> => {
      await x.host.edit('step', edits);
      await wait();
    };
    await step(api.setRoom(x.room('Hall'), { gravity: gravity('none') }));
    await step(api.makeRoom({ starter: 'box', size: [3 * M, 3 * M, 3 * M], frame: api.translation([0, -6 * M, -1 * M]) }, { name: 'Deck', platform: { in: x.room('Hall') } }));
    const pick = async (...names: string[]): Promise<void> => {
      x.state.pickRooms(names.map(x.room));
      await wait();
    };
    const row = (id: CardRowId): FakeEl => under(p.element).find((e) => e.dataset.row === id)!;
    const says = (id: CardRowId): string | null => (row(id).hidden ? null : row(id).querySelector('.says')!.textContent);
    const line = (id: CardRowId, name: string): FakeEl => row(id).querySelectorAll('.prop').find((e) => e.querySelector('.name')?.textContent === name)!;
    const press = async (id: CardRowId, name: string, word: string): Promise<void> => {
      line(id, name).querySelectorAll('button').find((b) => b.textContent === word)!.click();
      await wait();
    };
    const record = (name: string): api.RoomRecord => Object.values(x.host.companion.rooms!.rooms).find((r) => r.name === name)!;
    /** The lines drawn for the side pointed at. */
    const lit = (): number => {
      let n = 0;
      x.d.overlay.getObjectByName('the edge pointed at')?.traverse((o) => {
        if (o instanceof THREE.LineSegments && o.visible) n += o.geometry.getAttribute('position').count / 2;
      });
      return n;
    };
    return { ...x, p, wait, step, pick, row, says, line, press, record, lit };
  }

  it('Gravity Height is set by name or as a length, and hides where the room has the same down', async () => {
    openCardRow('height');
    const t = await ship();
    await t.pick('Deck');
    expect(t.says('height')).toBe(T.jumpOut);
    await t.press('height', T.gravityHeight, T.fullHeight);
    expect(platformIn(t.record('Deck'))!.gravity).toBe('full');
    expect(t.host.undoLabel).toBe(T.label.height);
    expect(t.says('height')).toBe(T.fullHeight);
    const input = t.line('height', T.height).querySelector('input')!;
    input.value = '2';
    input.fire('input');
    input.fire('blur');
    await t.wait();
    expect(platformIn(t.record('Deck'))!.gravity).toBeCloseTo(2 * M, 6);
    await t.pick('Hall');
    expect(t.says('height')).toBeNull();
    await t.step(api.setRoom(t.room('Hall'), { gravity: gravity('on') }));
    await t.pick('Deck');
    expect(t.says('height')).toBeNull();
  });

  it("a platform's edges are open until they are held, one by one or all, and any other room's are held where it has barriers", async () => {
    openCardRow('edges');
    const t = await ship();
    await t.pick('Porch');
    expect(t.says('edges')).toBe(E.held);
    await t.press('edges', E.side(2), E.open);
    expect(t.says('edges')).toBe(E.said(3, 4));
    expect(t.host.undoLabel).toBe(E.label.open);
    await t.pick('Deck');
    expect(t.says('edges')).toBe(E.open);
    await t.press('edges', E.side(1), E.held);
    expect(t.says('edges')).toBe(E.said(1, 4));
    await t.press('edges', E.all, E.held);
    expect(t.says('edges')).toBe(E.held);
    expect(t.host.undoLabel).toBe(E.label.hold);
    // Of several rooms all sides go together.
    await t.pick('Porch', 'Deck');
    expect(t.row('edges').querySelectorAll('.prop')).toHaveLength(1);
    await t.press('edges', E.all, E.open);
    expect(t.says('edges')).toBe(E.open);
    await t.pick('Deck');
    expect(t.says('edges')).toBe(E.open);
  });

  it('pointing at an edge draws it, and pointing at all draws all', async () => {
    openCardRow('edges');
    const t = await ship();
    await t.pick('Deck');
    expect(t.lit()).toBe(0);
    t.line('edges', E.side(1)).fire('pointerenter');
    expect(t.lit()).toBe(1);
    t.line('edges', E.side(1)).fire('pointerleave');
    expect(t.lit()).toBe(0);
    t.line('edges', E.all).fire('pointerenter');
    expect(t.lit()).toBe(4);
    await t.pick('Porch');
    expect(t.lit()).toBe(0);
  });

  it('a barrier that was deleted by hand comes back when its edge is held', async () => {
    openCardRow('edges');
    const t = await ship();
    await t.pick('Porch');
    const barrier = t.record('Porch').parts.find((p) => p.job === 'edge')!;
    await t.step(api.deletePart(barrier.part!));
    expect(t.says('edges')).toBe(E.said(3, 4));
    await t.press('edges', E.all, E.held);
    expect(t.says('edges')).toBe(E.held);
  });

  it("a side that somebody's own barrier holds can't be opened here, and says what holds it", async () => {
    openCardRow('edges');
    const t = await ship();
    await t.pick('Porch');
    const own = t.record('Porch').parts.find((p) => p.job === 'edge')!;
    // The user's own copy of it, in its place.
    const faces = api.facesOf(t.host.design, own.part!);
    await t.step(api.setRoomEdge(t.room('Porch'), own.key, true), api.addPartOfType('Barrier', { faces }));
    const shut = t.row('edges').querySelectorAll('.prop').filter((e) => e.querySelectorAll('button')[0]!.disabled);
    expect(shut).toHaveLength(1);
    // The user's is the one no room has: a platform has barriers of Drydock's own as well.
    const kept = new Set(Object.values(t.host.companion.rooms!.rooms).flatMap((r) => r.parts.map((p) => p.part)));
    const barrier = t.host.design.parts.find((p) => p.type === api.PART_TYPES.Barrier && !kept.has(p.id))!;
    expect(shut[0]!.querySelectorAll('button')[0]!.title).toBe(E.heldBy(labelOf(t.host, barrier.id)!));
    expect(t.says('edges')).toBe(E.held);
  });

  it('offers Ledge for a platform where the core says that one can be made', async () => {
    const t = await ship();
    await t.pick('Deck');
    const { held, d } = t;
    held.pick(wall({ room: t.room('Deck'), held: 'floor', of: 'p1.floor' }), { what: 'platform', others: ['ledge'] });
    await t.wait();
    const ledge = t.row('what').querySelectorAll('button').find((b) => b.dataset.as === 'ledge')!;
    expect(ledge.textContent).toBe(TEXT.interior.hands.as.ledge);
    ledge.click();
    expect(t.pulled).toEqual([{ instead: 'ledge' }]);
    expect(d.held.made?.what).toBe('platform');
  });
});
