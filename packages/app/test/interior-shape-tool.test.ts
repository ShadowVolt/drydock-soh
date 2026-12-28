// SPDX-License-Identifier: MIT
// From Model (renderer/interior/shape-tool.ts): one click on a hull part makes its whole inside a room. What the pointer's line passes is the test's to give (`line`), as
// land-aim.test.ts has the rays; the ship, the steps and the rooms are the real core's.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import type { InteriorDeps, Px } from '../src/renderer/interior/deps';
import { setBothSides } from '../src/renderer/interior/hands/both-sides';
import type { Along } from '../src/renderer/interior/land-height';
import { SIDES } from '../src/renderer/interior/new-room';
import { partAcross } from '../src/renderer/interior/part-across';
import { roomOfPart, shapeFrom, ShapeTool } from '../src/renderer/interior/shape-tool';
import type { PartHit } from '../src/renderer/view/landing';
import { labelOf, Selection } from '../src/renderer/view/picking';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { columnsOf, saying, settle, under } from './helpers/column-ship';

const line: { met: Along[]; hit: PartHit | null; behind: number } = { met: [], hit: null, behind: 0 };
vi.mock('../src/renderer/interior/app-settings', () => ({
  appSettings: async () => ({ resizeWalked: 'leave', newRoomWalls: 'plain', newRoomPictures: 'own', newRoomLight: 'Bright' }), settingsSoFar: () => null, changeSettings: async () => true, hallwayEnds: () => ({}),
}));
vi.mock('../src/renderer/interior/land-aim', async (real) => ({ ...(await real<object>()), alongLine: () => line.met, behindAt: () => line.behind }));
vi.mock('../src/renderer/view/landing', async (real) => ({ ...(await real<object>()), partHit: () => line.hit }));

const t = TEXT.interior.shape;
const PX: Px = [400, 300];
const NO_MODS = { ctrl: false, shift: false };
/** Two hulls, a pane of glass before the first, and a model that stands by itself. */
const [BODY, POD, PANE, CHAIR] = [1, 2, 3, 4];
const SHIP: readonly api.Edit[] = [
  api.addPartOfType('Hull', { faces: api.box([-20, -40, -12], [20, 40, 12]) }),
  api.addPartOfType('Hull', { faces: api.box([-10, 60, -10], [10, 80, 10]) }),
  api.addPartOfType('Hull', { faces: api.box([-5, -40.3, -5], [5, -40.1, 5]) }),
  api.addPartOfType('Mesh', { faces: api.box([-1, -61, -1], [1, -59, 1]) }),
];
/** A hull part on a line along the ship from 100 ft behind its middle. */
const met = (part: number, from: number, to: number): Along => ({ of: { part }, enter: [0, from - 100, 0], leave: [0, to - 100, 0], floorZ: null, floats: false, from, to });
const hit = (part: number, distance: number): PartHit => ({ part, point: [0, distance - 100, 0], face: 0, distance, normal: [0, -1, 0] });

let dom: ReturnType<typeof installFakeDom>;
let open: ShapeTool | null = null;
beforeEach(() => {
  dom = installFakeDom();
  vi.stubGlobal('Element', FakeEl);
  vi.stubGlobal('HTMLElement', FakeEl);
  vi.stubGlobal('HTMLInputElement', FakeEl);
  Object.assign(line, { met: [met(BODY, 60, 140)], hit: hit(BODY, 60), behind: 0 });
});
afterEach(() => {
  open?.dispose();
  open = null;
  vi.unstubAllGlobals();
  dom.restore();
});

async function rig(o: { readonly from?: 'parts' | 'hull'; readonly picked?: readonly number[]; readonly more?: readonly api.Edit[] } = {}) {
  const x = await columnsOf([...SHIP, ...(o.more ?? [])]);
  const selection = new Selection();
  selection.set([...(o.picked ?? [])]);
  const { ctx } = x.d;
  Object.assign(ctx, { selection, keymap: () => KEYMAP });
  const element = new FakeEl('div');
  const lines = new Map<number, number>();
  Object.assign(ctx.view, { element, onDraw: () => () => undefined, shown: { snapSkip: () => new Set<number>() }, things: { mainOf: (id: number) => lines.get(id) ?? id } });
  Object.assign(ctx.view.viewport, { ray: () => null, feetPerPixelAt: () => 0.1 });
  const edit = vi.spyOn(x.host, 'edit');
  x.state.openTool('useShape');
  shapeFrom(o.from ?? 'parts');
  const tool = (open = new ShapeTool(x.d as InteriorDeps));
  x.state.onChange((what) => tool.update(what));
  const click = async (mods = NO_MODS): Promise<boolean> => {
    const taken = tool.click(PX, mods);
    await settle();
    await settle();
    return taken;
  };
  /** What makeRoom was given. */
  const sent = (): readonly unknown[] => (edit.mock.calls.at(-1)![1] as readonly api.Edit[]).find((e) => e.op === 'makeRoom')!.args;
  const words = (): string => under(tool.panel).filter((e) => !e.hidden).map((e) => e.textContent).join(' ');
  return {
    ...x, tool, edit, click, sent, words, selection, lines,
    rooms: () => x.host.companion.rooms?.rooms ?? {},
    /** The step is refused for this reason, or made with no room in it. */
    answer: (why: string | null) => edit.mockImplementation(async () => {
      if (why !== null) throw Object.assign(new Error(`edit 1 (makeRoom): ${why}`), { name: 'SohError' });
      return { notes: [], warnings: [] } as never;
    }),
    hint: () => element.querySelector('.hands-line')?.textContent ?? '',
    lit: () => (x.d.overlay.getObjectByName('shape')!.children[0] as THREE.Mesh).visible,
  };
}

describe('a click on a hull part', () => {
  it('one click, one step, one room', async () => {
    const x = await rig();
    expect(await x.click()).toBe(true);
    await vi.waitFor(() => expect(x.state.rooms).toHaveLength(1));
    expect(x.edit).toHaveBeenCalledTimes(1);
    expect(Object.keys(x.rooms())).toEqual(x.state.rooms);
    const [room] = Object.values(x.rooms());
    expect(room!.walked).toMatchObject({ kind: 'filled', of: [BODY] });
    expect(room!.gravity[0]!.mode).toBe('none');
    // Its card shows then.
    expect(x.state.tool).toBeNull();
  });
  it('with Mirror Rooms on makes the part on the other side a room too, in the same step, and says it where there is none', async () => {
    setBothSides(true);
    try {
      const [LEFT, RIGHT, ALONE] = [5, 6, 7];
      const x = await rig({ more: [[-60, -40], [40, 60], [100, 120]].map(([a, b]) => api.addPartOfType('Hull', { faces: api.box([a!, 0, 0], [b!, 20, 20]) })) });
      expect([LEFT, RIGHT, ALONE, BODY].map((id) => partAcross(x.host.design, id))).toEqual([RIGHT, LEFT, null, 'itself']);
      line.met = [{ ...met(LEFT, 60, 80), enter: [-60, 10, 10], leave: [-40, 10, 10] }];
      line.hit = hit(LEFT, 60);
      await x.click();
      await vi.waitFor(() => expect(Object.keys(x.rooms())).toHaveLength(2));
      expect(x.edit).toHaveBeenCalledTimes(1);
      const name = TEXT.interior.newRoom.name(1);
      expect(Object.values(x.rooms()).map((r) => [r.name, (r.walked as unknown as { of: number[] }).of])).toEqual([[name + SIDES.port, [LEFT]], [name + SIDES.starboard, [RIGHT]]]);

      x.tool.dispose();
      const one = await rig({ more: [api.addPartOfType('Hull', { faces: api.box([100, 0, 0], [120, 20, 20]) })] });
      line.met = [{ ...met(5, 60, 80), enter: [100, 10, 10], leave: [120, 10, 10] }];
      line.hit = hit(5, 60);
      await one.click();
      await vi.waitFor(() => expect(Object.keys(one.rooms())).toHaveLength(1));
      expect(one.said.join(' ')).toContain(t.oneSide);
    } finally {
      setBothSides(false);
    }
  });
  it('is no gravity, no walls and no distance of its own, unless they are chosen before', async () => {
    const x = await rig();
    x.answer(null);
    await x.click();
    expect(x.sent()).toMatchObject([{ inside: BODY, at: [0, 0, 0] }, { surfaces: { floor: 'none', walls: 'none', ceiling: 'none' }, gravity: [{ mode: 'none' }] }]);
    expect(x.sent()[0]).not.toHaveProperty('insetFt');
    expect(x.sent()[1]).not.toHaveProperty('line');

    saying(x.tool.panel, TEXT.interior.card.down.ship)[0]!.fire('click');
    const box = under(x.tool.panel).find((e) => e.classList.contains('icheck'))!.querySelector('input')!;
    box.checked = true;
    box.fire('change');
    const inset = under(x.tool.panel).find((e) => e.attrs['aria-label'] === t.inset)!;
    inset.value = '0';
    inset.fire('input');
    await x.click();
    expect(x.sent()).toMatchObject([{ inside: BODY, insetFt: 0 }, { gravity: [{ mode: 'on', down: { kind: 'flat' } }], line: true }]);
  });
  it('makes nothing while the distance is no length', async () => {
    const x = await rig();
    const inset = under(x.tool.panel).find((e) => e.attrs['aria-label'] === t.inset)!;
    inset.value = 'near';
    inset.fire('input');
    await x.click();
    expect(x.edit).not.toHaveBeenCalled();
    expect(x.words()).toContain(TEXT.units.notALength('near'));
  });
  it('a click on a part that has a room picks it', async () => {
    const x = await rig({ more: [api.makeRoom({ seen: { kind: 'parts', ids: [BODY] }, walked: null }, { name: 'Bow', surfaces: { floor: 'none', walls: 'none', ceiling: 'none' } })] });
    await x.click();
    expect(x.edit).not.toHaveBeenCalled();
    expect(x.state.rooms).toEqual([x.room('Bow')]);
    expect(x.state.tool).toBeNull();
    expect(x.said.at(-1)).toBe(t.hasRoom);
  });
  it('each refusal is shown', async () => {
    const x = await rig();
    for (const why of ['Bow has an open edge.', 'Bow is inside out.', 'Bow is too narrow.', 'Bow is too complex.']) {
      x.answer(why);
      await x.click();
      expect(x.words()).toContain(why);
      expect(x.said.at(-1)).toBe(why);
      expect(x.state.tool).toBe('useShape');
    }
    // It was about that part.
    line.met = [met(POD, 160, 180)];
    line.hit = hit(POD, 160);
    x.tool.hover(PX);
    expect(x.words()).not.toContain('Bow is too complex.');
  });
});

describe('what is picked, and what is pointed at', () => {
  it('shift adds a part and makes none', async () => {
    const x = await rig();
    expect(await x.click({ ctrl: false, shift: true })).toBe(false);
    x.selection.set([BODY]);
    // With one picked a click picks, as anywhere, and Create Room makes the room.
    expect(await x.click()).toBe(false);
    expect(x.edit).not.toHaveBeenCalled();
    expect(saying(x.tool.panel, t.use)[0]!.hidden).toBe(false);
  });
  it('a hull part that is still picked from the work on it is pointed at, and a model stays picked', async () => {
    expect((await rig({ picked: [BODY] })).selection.ids).toEqual([]);
    open!.dispose();
    expect((await rig({ picked: [CHAIR] })).selection.ids).toEqual([CHAIR]);
    open!.dispose();
    expect((await rig({ picked: [BODY, POD] })).selection.ids).toEqual([BODY, POD]);
  });
  it('lights up with its name, and the key goes on to the part behind', async () => {
    const x = await rig();
    line.met = [met(BODY, 60, 140), met(POD, 160, 180)];
    x.tool.hover(PX);
    expect(x.lit()).toBe(true);
    expect(x.tool.name()).toBe(labelOf(x.host, BODY));
    expect(x.hint()).toBe(`${labelOf(x.host, BODY)}. ${withKeys(TEXT.interior.hands.behind, KEYMAP)}`);
    line.behind = 1;
    x.tool.hover(PX);
    expect(x.tool.name()).toBe(labelOf(x.host, POD));
    x.tool.left();
    expect([x.lit(), x.tool.name()]).toEqual([false, null]);
  });
  it('a room drawn in a hull is gone through to the hull it is in, and not to one behind', async () => {
    const x = await rig();
    // As the drawing tools have it: the room first, then what is behind, and the hull round it last.
    line.met = [{ ...met(0, 80, 120), of: { room: 'room-9' }, madeOf: [] }, met(POD, 160, 180), met(BODY, 60, 140)];
    x.tool.hover(PX);
    expect(x.tool.name()).toBe(labelOf(x.host, BODY));
  });
  it('a panel line counts as its hull', async () => {
    const x = await rig();
    x.lines.set(CHAIR, BODY);
    line.hit = hit(CHAIR, 40);
    x.tool.hover(PX);
    expect(x.tool.name()).toBe(labelOf(x.host, BODY));
  });
  it('so does a decal, and a pane of glass that lies on it', async () => {
    const x = await rig();
    line.hit = hit(CHAIR, 59.9);
    x.tool.hover(PX);
    expect(x.tool.name()).toBe(labelOf(x.host, BODY));
    line.met = [met(PANE, 59.7, 59.9), met(BODY, 60, 140)];
    line.hit = hit(PANE, 59.7);
    x.tool.left();
    x.tool.hover(PX);
    expect(x.tool.name()).toBe(labelOf(x.host, BODY));
  });
  it('a model that stands before a hull is no hull: the click picks it', async () => {
    const x = await rig();
    line.hit = hit(CHAIR, 39);
    expect(await x.click()).toBe(false);
    expect(x.edit).not.toHaveBeenCalled();
  });
});

it('the room of a hull part is the one that is all of it, or a model of it', () => {
  const at: api.Vec3 = [0, 0, 0];
  const of = (seen: api.Space, walked: api.RoomRecord['walked'] = null): string | null => roomOfPart({ rooms: { rooms: { 'room-1': { seen, walked } }, links: {} } } as unknown as api.Companion, BODY);
  expect(of({ kind: 'hull', ids: [BODY], at })).toBe('room-1');
  // With inner walls only the space tells it.
  expect(of({ kind: 'parts', ids: [9] }, { kind: 'filled', of: [BODY], insetFt: 1 })).toBe('room-1');
  expect(of({ kind: 'parts', ids: [BODY, POD] })).toBe('room-1');
  // A space that both hulls enclose is neither's.
  expect(of({ kind: 'hull', ids: [BODY, POD], at })).toBeNull();
  expect(of({ kind: 'pieces', pieces: [] }, 'seen')).toBeNull();
});

describe('Hull Interior', () => {
  async function asked(round: (at: api.Vec3) => readonly number[]): Promise<readonly api.Vec3[]> {
    const x = await rig({ from: 'hull' });
    const places: api.Vec3[] = [];
    vi.spyOn(x.host, 'interior').mockImplementation((async (q: { kind: string; at: api.Vec3 }) => {
      if (q.kind === 'propose') places.push(q.at);
      return q.kind === 'hullRound' ? { ok: true, found: round(q.at) } : { ok: false, refused: 'No space.' };
    }) as never);
    await x.click();
    return places;
  }
  it('of a hull that is clicked from outside is asked for behind that face', async () => {
    // The face is at y = -40 and faces aft.
    expect((await asked((at) => (at[1] > -40 ? [BODY] : []))).at(-1)).toEqual([0, -39, 0]);
  });
  it('is asked for on the side it is seen from, in a hull', async () => {
    expect(await asked(() => [BODY])).toEqual([[0, -41, 0]]);
  });

  /** The room made with inner walls of what the core finds round a place in the first hull. */
  async function made(walked: api.Space | null, pieces: readonly api.Piece[]): Promise<api.RoomRecord> {
    const x = await rig({ from: 'hull' });
    // Its aft wall, seen from inside.
    line.hit = { ...hit(BODY, 60), normal: [0, 1, 0] };
    const frame = api.translation([0, -30, -12]);
    const real = x.host.interior.bind(x.host) as (q: { kind: string }) => Promise<unknown>;
    vi.spyOn(x.host, 'interior').mockImplementation((async (q: { kind: string }) => (q.kind === 'hullRound' ? { ok: true, found: [BODY] } : q.kind === 'propose' ? { ok: true, found: { pieces, walked, frame, leaks: [] } } : real(q))) as never);
    await x.click();
    expect(await x.tool.use({ hull: [0, -39, 0], line: true })).toBe(true);
    return Object.values(x.rooms())[0]!;
  }
  const PIECE: api.Piece = { id: 'p1', outline: [[-5, -5], [5, -5], [5, 5], [-5, 5]].map(([a, b]) => ({ at: [a!, b!] as const })), floor: { z: 0, x: 0, y: 0 }, ceiling: { z: 9, x: 0, y: 0 } };
  it('has the space that was drawn, and with gravity all of a hull part where the core says that is the space', async () => {
    expect((await made(null, [PIECE])).walked).toMatchObject({ kind: 'pieces', pieces: [{ id: 'p1' }] });
    for (const pieces of [[PIECE], []]) {
      open?.dispose();
      const room = await made({ kind: 'filled', of: [BODY], insetFt: 2.35 }, pieces);
      expect(room.walked).toMatchObject({ kind: 'filled', of: [BODY] });
      expect(room.seen.kind).toBe('parts');
      expect(room.gravity[0]!.mode).toBe('on');
    }
  });
});
