// SPDX-License-Identifier: MIT
// The hands (renderer/interior/hands): pointing, pulling, picking and the line at the pointer. What the core says of a place and of a pull is given here; that it says the
// right thing is proved beside it (core-rs interior/proof/hands.rs, wild.rs).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { TEXT } from '../src/shared/text';
import { Snapper } from '../src/renderer/interior/snaps';
import { setBothSides } from '../src/renderer/interior/hands/both-sides';
import { sameThing } from '../src/renderer/interior/hands/held';
import { lineFor } from '../src/renderer/interior/hands/line';
import { NEW_ROOM_FT, NewRoomDrag } from '../src/renderer/interior/hands/new-room';
import { behindAt } from '../src/renderer/interior/land-aim';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { bendOf, linesOf, roomTurnAt, still, turnAt, typedTo, wayOf } from '../src/renderer/interior/hands/ways';
import { PX, handsRig, key, means, wall, type HandsRig } from './helpers/hands-rig';

const core = vi.hoisted(() => ({ roomGrab: vi.fn(), pullMeans: vi.fn(), pullMade: vi.fn() }));
const view = vi.hoisted(() => ({ hit: null as null | { part: number; point: [number, number, number]; face: number; distance: number; normal: [number, number, number] } }));
vi.mock('@drydock-soh/core/api', async (own) => ({ ...(await own<typeof import('@drydock-soh/core/api')>()), ...core }));
vi.mock('../src/renderer/view/landing', async (own) => ({ ...(await own<object>()), surfaceHit: () => view.hit, partHit: () => view.hit }));
vi.mock('../src/renderer/view/picking', async (own) => ({ ...(await own<object>()), hitsAt: () => (view.hit ? [view.hit.part] : []), labelOf: (_host: unknown, id: number) => `Hull ${id}` }));
vi.mock('../src/shared/questions', async (own) => {
  const { questions } = await own<typeof import('../src/shared/questions')>();
  return { questions: { ...questions, corners: () => new Float64Array(9) } };
});
const hulls = vi.hoisted(() => new Set<number>());
// The ship of the rig has no part table: a part is a hull where the test says so.
vi.mock('../src/renderer/view/part-rows', async (own) => ({ ...(await own<object>()), rowOf: (_d: unknown, id: number) => ({ id, type: hulls.has(id) ? 4 : 1 }), ownBox: () => ({ min: [-50, -50, -50], max: [50, 50, 50] }) }));
/** The hull parts along every line of the view, each with its top and its bottom; the eye is 100 ft up. */
const hullParts = vi.hoisted(() => [] as { readonly part: number; readonly top: number; readonly bottom: number }[]);
vi.mock('../src/renderer/view/ship-ray', async (own) => ({
  ...(await own<object>()),
  castInAndOut: () => hullParts.flatMap(({ part, top, bottom }) => [[top, true], [bottom, false]].map(([z, into]) => ({ object: { visible: true, parent: null, userData: { partId: part } }, at: 100 - (z as number), into }))),
}));
const whole = vi.hoisted(() => ({ on: false }));
vi.mock('../src/renderer/interior/look/glass-hull', async (own) => ({ ...(await own<object>()), hullWhole: () => whole.on }));
const settings = vi.hoisted(() => ({ resizeWalked: 'leave', newRoomWalls: 'plain', newRoomPictures: 'own', newRoomLight: 'Bright' }));
vi.mock('../src/renderer/interior/app-settings', () => ({ appSettings: async () => settings, settingsSoFar: () => settings, hallwayEnds: () => ({}) }));

const T = TEXT.interior.hands;
/** On the wall, which stands at x = 10 ft; the view's middle is [400, 300]. */
const ON = [500, 300] as const;
const pulls = (r: HandsRig): api.Edit[] => r.made.flatMap((m) => m.edits.filter((e) => e.op === 'pullRoom'));

let r: HandsRig;
beforeEach(async () => {
  for (const fn of Object.values(core)) fn.mockReset();
  view.hit = { part: 11, point: [10, 0, 4], face: 0, distance: 96, normal: [-1, 0, 0] };
  core.roomGrab.mockImplementation((_d: unknown, _c: unknown, a: api.GrabAsk) => (a.of === 'l1' ? null : wall({ whole: a.whole ?? false, ...(a.stretch ? { stretch: a.stretch } : {}) })));
  core.pullMeans.mockImplementation((_d: unknown, _c: unknown, _g: unknown, to: api.PullTo) => means({ feet: Math.hypot(...(to.by ?? [0, 0, 0])) }));
  core.pullMade.mockImplementation(() => wall({ of: 'p2.1', whole: true }));
  r = await handsRig(core);
});
afterEach(() => r.end());

describe('pointing', () => {
  it('turns white what a press would take, picks nothing and asks the worker nothing', () => {
    r.host.interior.mockClear();
    expect(r.hands.takes(ON, { rest: true })).toBe(true);
    r.hands.hover(ON);
    expect(r.held.over?.held).toBe('wall');
    expect(r.drawn('pointed at')).toBe(2); // the two lines are one object, and the surface between them
    expect(r.hands.says(ON)).toBe(`${T.lined.middle}. ${T.over.wall}`);
    expect(r.state.rooms).toEqual([]);
    expect(r.host.interior).not.toHaveBeenCalled();
    expect(r.host.preview).not.toHaveBeenCalled();
    // To light it, to name it and to take it is one question.
    expect(core.roomGrab).toHaveBeenCalledTimes(1);
    r.hands.hover(null);
    expect(r.held.over).toBeNull();
  });

  it('begins a pull in the middle of a wall near there, goes along with the pointer elsewhere, and lets Ctrl do without', () => {
    // A wall 40 ft long, of which 8 ft about the place are taken.
    core.roomGrab.mockImplementation((_d: unknown, _c: unknown, a: api.GrabAsk) => {
      const y = a.at[1];
      return a.of === 'l1' ? null : wall({ at: a.at, stretch: [y - 4, y + 4], lines: [0, 8].map((z): api.Vec3[] => [[10, y - 4, z], [10, y + 4, z]]) });
    });
    const at = (y: number): readonly [number, number] => ((view.hit = { ...view.hit!, point: [10, y, 4] }), [500, 300 - y * PX]);
    r.hands.hover(at(9));
    expect(r.held.over?.stretch).toEqual([5, 13]);
    r.hands.hover(at(12));
    expect(r.held.over?.stretch).toEqual([8, 16]);
    r.hands.hover(at(2));
    expect(r.held.over?.stretch).toEqual([-4, 4]);
    expect(r.held.wallMarks?.caught?.on).toBe('middle');
    window.dispatchEvent(Object.assign(new Event('keydown'), { key: 'Control', ctrlKey: true }));
    expect(r.held.over?.stretch).toEqual([-2, 6]);
    window.dispatchEvent(Object.assign(new Event('keyup'), { key: 'Control', ctrlKey: false }));
    expect(r.held.over?.stretch).toEqual([-4, 4]);
  });

  it('goes along the wall of a hull, whose stretch is counted from the pointer', () => {
    core.roomGrab.mockImplementation((_d: unknown, _c: unknown, a: api.GrabAsk) => (a.of === 'l1' ? null : wall({ of: 'hull', at: a.at, stretch: [-4, 4], lines: [0, 8].map((z): api.Vec3[] => [[10, a.at[1] - 4, z], [10, a.at[1] + 4, z]]) })));
    const at = (y: number): readonly [number, number] => ((view.hit = { ...view.hit!, point: [10, y, 4] }), [500, 300 - y * PX]);
    r.hands.hover(at(9));
    expect(r.held.over?.lines[0]![0]![1]).toBe(5);
    r.hands.hover(at(12));
    expect(r.held.over?.lines[0]![0]![1]).toBe(8);
  });

  it('offers the room alone where the wall is too small to be told on the screen', () => {
    core.roomGrab.mockImplementation(() => wall({}, 1));
    r.hands.hover(ON);
    expect(r.held.over).toBeNull();
    expect(r.held.overRoom).toBe('room-1');
    expect(r.hands.says(ON)).toBeNull();
  });

  it('offers an edge from beyond it as well, where nothing or something far behind is met', () => {
    // The pointer itself meets nothing, and what is asked a little beside it meets the wall.
    const beside = view.hit;
    let asked = 0;
    Object.defineProperty(view, 'hit', { configurable: true, get: () => (asked++ === 0 ? null : beside) });
    core.roomGrab.mockImplementation((_d: unknown, _c: unknown, a: api.GrabAsk) => (a.of === 'l1' ? null : wall({ held: 'edge', of: 'p1.1/ceiling' })));
    try {
      r.hands.hover([503, 300]);
    } finally {
      Object.defineProperty(view, 'hit', { configurable: true, writable: true, enumerable: true, value: beside });
    }
    expect(r.held.over?.held).toBe('edge');
  });

  it('leaves what stands in a room, an open tool and edit mode their pointer', () => {
    view.hit = { ...view.hit!, part: 99 };
    expect(r.hands.takes(ON, { rest: true })).toBe(false);
    view.hit = { ...view.hit!, part: 11 };
    r.state.openTool('door');
    expect(r.hands.takes(ON, { rest: true })).toBe(false);
    r.state.openTool(null);
    r.pane.edit.on = true;
    expect(r.hands.takes(ON)).toBe(false);
  });

  it('a wall that was picked by itself is a part and no wall of the room', () => {
    r.picked.ids = [11];
    expect(r.hands.takes(ON)).toBe(false);
  });

  it('in Crew the room as a whole turns white, a press pulls nothing, and moves no wall out of it either', () => {
    // The wall stands there as it is drawn: what is glass is met by the line of sight alone.
    const drawn = new THREE.Mesh(new THREE.PlaneGeometry(40, 40));
    drawn.userData.partId = 11;
    r.pane.scene.root.add(drawn);
    r.setJob('crew');
    expect(r.hands.takes(ON, { rest: true })).toBe(true);
    r.hands.hover(ON);
    expect(r.held.overRoom).toBe('room-1');
    expect(r.held.over).toBeNull();
    expect(r.hands.takes(ON)).toBe(true);
    expect(r.hands.start(ON)).toBeNull();
    // Somebody of the crew there has the click.
    r.hands.crewHas = () => true;
    r.hands.hover([501, 300]);
    expect(r.held.overRoom).toBeNull();
  });
});

describe('pulling', () => {
  it('works at once: one pull, one step, and what it made is picked', async () => {
    const drag = r.press(ON, [600, 300])!;
    await r.settle();
    expect(r.previewed.at(-1)!.map((e) => e.op)).toEqual(['pullRoom']);
    expect(r.held.holding).toBe(true);
    expect(r.line()).toBe(T.holding(T.as.bay, '10.00 ft'));
    drag.release();
    await r.settle();
    expect(r.made).toHaveLength(1);
    expect(r.made[0]!.label).toBe(T.label.pull.bay);
    const [grab, to] = r.made[0]!.edits[0]!.args as [api.Grab, api.PullTo];
    expect(grab.of).toBe('p1.1');
    expect(to.by![0]).toBeCloseTo(10, 6); // a step at this size of the view is 5 ft
    expect(to.twin).toBeUndefined();
    expect(r.held.holding).toBe(false);
    expect(r.state.rooms).toEqual(['room-1']);
    expect(r.held.picked?.of).toBe('p2.1');
    expect(r.held.made).toMatchObject({ what: 'bay', others: ['hallway', 'room'] });
  });

  it('back where it began makes no step', async () => {
    const drag = r.press(ON, [600, 300])!;
    drag.move(ON, { ctrl: true, shift: false });
    drag.release();
    await r.settle();
    expect(r.made).toEqual([]);
  });

  it('Shift goes a tenth, Ctrl sets free, a typed number is the length, and Esc puts it back', async () => {
    const drag = r.press(ON, [507, 300], { ctrl: true })!;
    await r.settle();
    const by = (): number => (r.previewed.at(-1)![0]!.args[1] as api.PullTo).by![0];
    expect(by()).toBeCloseTo(0.7, 6);
    drag.cancel();
    const fine = r.press(ON, [600, 300], { shift: true })!;
    await r.settle();
    expect(by()).toBeCloseTo(1, 6);
    expect(fine.key!(key('Digit1'))).toBe(true);
    fine.key!(key('Digit2'));
    await r.settle();
    expect(by()).toBeCloseTo(12, 6);
    expect(r.line()).toBe(T.holding(T.as.bay, '12.00 ft'));
    fine.cancel();
    await r.settle();
    expect(r.made).toEqual([]);
    expect(r.previews.now).toBeNull();
    expect(r.held.holding).toBe(false);
  });

  it('says what can be typed: a length, or for a bend the degrees', async () => {
    r.press(ON, [600, 300])!.cancel();
    expect(r.said.some((x) => x.endsWith(T.free))).toBe(true);
    r.said.length = 0;
    core.roomGrab.mockImplementation(() => wall({ held: 'middle', of: 'l1' }));
    core.pullMeans.mockImplementation(() => means({ what: 'bend', feet: 45 }));
    r.press([500, 310], [600, 310])!.cancel();
    expect(r.said.some((x) => x.endsWith(T.freeTurn))).toBe(true);
  });

  it('a hallway closed after half a turn may close, and is told that nobody can walk past the seam; after a whole one it has none', async () => {
    const run = (...roll: number[]): unknown => ({ name: 'Hallway', frame: api.identity(), gravity: [], parts: [], inside: [], walked: 'seen', seen: { kind: 'run', run: { start: [0, 0, 0], closed: false, width: 6, height: 8, legs: roll.map((r, i) => ({ id: `l${i + 1}`, to: [0, 20 * (i + 1), 0], roll: r })) } } });
    for (const [rolls, over] of [[[Math.PI], true], [[Math.PI / 2, Math.PI / 2], true], [[-Math.PI], true], [[2 * Math.PI], false], [[Math.PI, -Math.PI], false], [[0], false]] as const) {
      r.end();
      core.roomGrab.mockImplementation(() => wall({ held: 'middle', of: 'l1' }));
      core.pullMeans.mockImplementation(() => means({ what: 'closed', feet: 360 }));
      r = await handsRig(core, { rooms: { 'room-1': run(...rolls) } });
      const drag = r.press([500, 310], [700, 310])!;
      expect(r.line().endsWith(T.turnsOver), String(rolls)).toBe(over);
      drag.release();
      await r.settle();
      expect(r.made).toHaveLength(1);
      expect(r.said.at(-1) === `${T.turnsOver}.`, String(rolls)).toBe(over);
    }
  });

  it('nonsense keeps the last good shape in view, says why, and changes nothing when let go', async () => {
    const why = 'The wall would go through the one across from it.';
    const drag = r.press(ON, [600, 300])!;
    await r.settle();
    const good = r.previews.now;
    expect(good).not.toBeNull();
    r.refuse(why);
    core.pullMeans.mockImplementation(() => means({ why }));
    drag.move([300, 300], { ctrl: false, shift: false });
    await r.settle();
    expect(r.previews.now).toBe(good);
    expect(r.line()).toBe(why);
    drag.release();
    await r.settle();
    expect(r.made).toEqual([]);
    expect(r.said.at(-1)).toContain('through the one across');
  });

  it('with Symmetry on it is made on both sides', async () => {
    setBothSides(true);
    r.press(ON, [600, 300])!.release();
    await r.settle();
    expect((pulls(r)[0]!.args[1] as api.PullTo).twin).toBe(true);
  });

  it('what was made becomes the other thing in one step', async () => {
    r.press(ON, [600, 300])!.release();
    await r.settle();
    expect(await r.d.instead('hallway')).toBe(true);
    expect(r.host.undo).toHaveBeenCalledTimes(1);
    expect(r.made).toHaveLength(2);
    expect(pulls(r)[1]!.args[1]).toMatchObject({ as: 'hallway' });
    expect((pulls(r)[1]!.args[1] as api.PullTo).by![0]).toBeCloseTo(10, 6);
    expect(r.held.made?.what).toBe('hallway');
  });

  it('refused as the other thing, it stays what it was', async () => {
    r.press(ON, [600, 300])!.release();
    await r.settle();
    r.refuse('No room for it.');
    expect(await r.d.instead('hallway')).toBe(false);
    expect(r.host.redo).toHaveBeenCalledTimes(1);
    expect(r.held.picked?.of).toBe('p2.1');
  });

  it('after a step by somebody else there is nothing to make other', async () => {
    r.press(ON, [600, 300])!.release();
    await r.settle();
    r.stepped();
    expect(r.held.made).toBeNull();
    expect(await r.d.instead('hallway')).toBe(false);
    expect(r.host.undo).not.toHaveBeenCalled();
    expect(r.said.at(-1)).toBe(TEXT.interior.movedOn);
  });

  it('a pull by an amount is one step of what is picked', async () => {
    expect(await r.d.pull({ by: [4, 0, 0] })).toBe(false);
    r.hands.click(ON, { ctrl: false, shift: false });
    expect(await r.d.pull({ by: [4, 0, 0], as: 'wall' })).toBe(true);
    expect(r.made[0]!.label).toBe(T.label.pull.wall);
    expect((pulls(r)[0]!.args[0] as api.Grab).whole).toBe(true);
  });
});

describe('several picked rooms', () => {
  const square = { kind: 'pieces', pieces: [{ id: 'p1', outline: [[-5, -4], [5, -4], [5, 4], [-5, 4]].map((at) => ({ at })), floor: { z: 0, x: 0, y: 0 }, ceiling: { z: 8, x: 0, y: 0 } }] };
  const record = (x: number): unknown => ({ name: 'Room', frame: api.translation([x, 0, 0]), seen: square, walked: 'seen', parts: [], inside: [] });
  const three = async (held: Partial<api.Grab>, wide = 8): Promise<void> => {
    r.end();
    core.roomGrab.mockImplementation(() => wall(held, wide));
    r = await handsRig(core, { rows: [1, 2, 3].map((n) => ({ id: `room-${n}`, own: [10 + n] })), rooms: { 'room-1': record(0), 'room-2': record(20), 'room-3': record(40) } });
  };

  it('go together by the floor of one of them, in one step, and stay picked', async () => {
    for (const wide of [8, 1]) { // by its floor, and by one too small to have one
      await three({ held: 'floor', of: 'p1.floor', out: [1, 0, 0] }, wide);
      r.state.pickRooms(['room-1', 'room-2', 'room-3']);
      r.press(ON, [600, 300], { ctrl: true })!.release();
      await r.settle();
      expect(r.made).toHaveLength(1);
      expect(r.made[0]!.label).toBe(T.label.move(3));
      const [edit] = r.made[0]!.edits;
      expect([edit!.op, edit!.args[0]]).toEqual(['moveRooms', ['room-1', 'room-2', 'room-3']]);
      expect((edit!.args[1] as api.Mat4)[3]).toBeCloseTo(10, 6);
      expect(r.state.rooms).toEqual(['room-1', 'room-2', 'room-3']);
    }
  });
  it('but one that is not among them goes alone, and a wall is pulled of its own room', async () => {
    await three({ held: 'floor', of: 'p1.floor' });
    r.state.pickRooms(['room-2', 'room-3']);
    r.press(ON, [600, 300], { ctrl: true })!.release();
    await r.settle();
    expect(pulls(r)).toHaveLength(1);
    await three({});
    r.state.pickRooms(['room-1', 'room-2']);
    r.press(ON, [600, 300])!.release();
    await r.settle();
    expect(r.made[0]!.edits.map((e) => e.op)).toEqual(['pullRoom']);
  });
});

describe('a room Drydock does not keep yet', () => {
  it('is pointed at without a question, and its first pull asks once', async () => {
    r.end();
    core.roomGrab.mockImplementation(() => wall({ room: 11, found: true }));
    core.pullMade.mockImplementation(() => null);
    r = await handsRig(core, { rows: [{ id: 'read:11', own: [11] }] });
    r.hands.hover(ON);
    expect(r.asked).toEqual([]);
    r.press(ON, [600, 300])!.release();
    await r.settle();
    expect(r.asked).toHaveLength(1);
    expect(r.made[0]!.edits.map((e) => e.op)).toEqual(['adoptRoom', 'pullRoom']);
  });
  it('may have a walked space made outside Drydock made again for a platform where Preferences say so, and tells the core that before the release too', async () => {
    for (const [resizeWalked, walkedToo] of [['remake', true], ['leave', undefined]] as const) {
      settings.resizeWalked = resizeWalked;
      r.press(ON, [440, 300])!.release();
      await r.settle();
      settings.resizeWalked = 'leave';
      expect((pulls(r).at(-1)!.args[1] as api.PullTo).walkedToo).toBe(walkedToo);
      expect((core.pullMeans.mock.calls.at(-1)![3] as api.PullTo).walkedToo).toBe(walkedToo);
    }
  });
  it('stays as it is with a no', async () => {
    r.end();
    core.roomGrab.mockImplementation(() => wall({ room: 11, found: true }));
    r = await handsRig(core, { rows: [{ id: 'read:11', own: [11] }] });
    r.answers.push(1);
    r.press(ON, [600, 300])!.release();
    await r.settle();
    expect(r.made).toEqual([]);
  });
});

describe('picking', () => {
  const click = (): boolean => r.hands.click(ON, { ctrl: false, shift: false });

  it('takes the room and all of the wall, with one arrow and two white dots that stay where they are', () => {
    expect(click()).toBe(true);
    expect(r.state.rooms).toEqual(['room-1']);
    expect(r.held.picked?.whole).toBe(true);
    // At the wall's two ends, half way up.
    for (const y of [260, 340]) expect(r.hands.says([500, y])).toBe(T.over.stretch);
    r.hands.hover([500, 340]);
    expect(r.held.over).toBeNull(); // the pointer is on a dot
    const before = r.drawn('hand marks');
    expect(before).toBe(1); // the arrow's lines are one object
    r.hands.hover([500, 310]);
    expect(r.drawn('hand marks')).toBe(before);
    expect(r.hands.says([500, 310])).toBe(T.wholeWall);
  });

  it('again in the same place takes where people can be, then what one sees, then all of it', () => {
    click();
    expect(r.state.space).toBe('both');
    click();
    expect(r.state.space).toBe('walked');
    click();
    expect(r.state.space).toBe('seen');
    click();
    expect(r.state.space).toBe('both');
  });

  it('one space taken alone stands in the line, at rest and while it is pulled, and Esc goes back to both', async () => {
    core.roomGrab.mockImplementation((_d: unknown, _c: unknown, a: api.GrabAsk) => (a.of === 'l1' ? null : wall({ whole: a.whole ?? false, ...(a.space === 'walked' ? { space: 'walked' as const } : {}) })));
    const beside = [500, 310] as const;
    for (const space of ['walked', 'seen'] as const) {
      while (r.state.space !== space) click();
      expect(r.hands.says(beside)).toBe(`${T.only[space]}. ${T.wholeWall}`);
      const drag = r.press(beside, [600, 310])!;
      expect(r.line()).toBe(`${T.only[space]}. ${T.holding(T.as.bay, '10.00 ft')}`);
      drag.cancel();
    }
    expect(r.hands.key(key('Escape'))).toBe(true);
    expect(r.state.space).toBe('both');
    expect(r.hands.says(beside)).toBe(T.wholeWall);
    // The room goes whole by its floor.
    expect(lineFor(wall({ held: 'floor', of: 'p1.floor', space: 'walked' }), null, 'ft')).toBe(T.over.floor);
  });

  it('a double click goes inside to the part, and Esc comes out step by step', () => {
    click();
    expect(r.hands.double(ON)).toBe(true);
    expect(r.picked).toEqual({ ids: [11], alone: true });
    expect(r.state.rooms).toEqual([]);
    expect(r.hands.key(key('Escape'))).toBe(true);
    expect(r.state.rooms).toEqual(['room-1']);
    r.picked.ids = [];
    click();
    click();
    expect(r.state.space).toBe('walked');
    expect(r.hands.key(key('Escape'))).toBe(true);
    expect(r.state.space).toBe('both');
    expect(r.hands.key(key('Escape'))).toBe(true);
    expect(r.held.picked).toBeNull();
    expect(r.state.rooms).toEqual(['room-1']);
    expect(r.hands.key(key('Escape'))).toBe(false);
  });

  it('an opening is picked as its joint too, so that the card shows it open, until something else is picked', () => {
    core.roomGrab.mockImplementation(() => wall({ held: 'rim', of: 'link-4.top' }));
    click();
    expect([r.held.picked?.of, r.state.link]).toEqual(['link-4.top', 'link-4']);
    core.roomGrab.mockImplementation(() => wall());
    r.stepped();
    click();
    expect(r.state.link).toBeNull();
    // One that was picked elsewhere stays.
    r.state.pickLink('link-9');
    r.hands.click([450, 300], { ctrl: false, shift: false });
    expect(r.state.link).toBe('link-9');
  });

  it('Shift adds a room and lets go of the thing; another room lets go of it too', () => {
    click();
    r.hands.click(ON, { ctrl: false, shift: true });
    expect(r.state.rooms).toEqual([]);
    expect(r.held.picked).toBeNull();
  });

  it('a step finds the picked thing again, or lets go of it when it is gone', () => {
    click();
    r.stepped();
    expect(r.held.picked?.of).toBe('p1.1');
    core.roomGrab.mockImplementation(() => null);
    r.stepped();
    expect(r.held.picked).toBeNull();
  });

  it('a dot at the end of the wall sets the stretch, and nothing of the ship changes', async () => {
    click();
    const drag = r.press([500, 340], [500, 320], { ctrl: true })!;
    drag.release();
    await r.settle();
    expect(r.made).toEqual([]);
    expect(r.held.picked?.whole).toBe(false);
    expect(r.held.picked?.stretch[0]).toBeCloseTo(-2, 6);
    expect(r.held.picked?.stretch[1]).toBeCloseTo(4, 6);
  });
});

describe('empty space', () => {
  const typed: (number | null)[] = [null, null, null];
  const free = { ctrl: true, shift: false };
  const drag = (): NewRoomDrag => {
    typed.fill(null);
    view.hit = null;
    hullParts.splice(0);
    // Of what was pressed before nothing counts here.
    behindAt([-100, -100]);
    Object.assign(r.d.ctx, { keymap: () => KEYMAP });
    // The rig's room has no space of its own along the lines here.
    Object.assign(r.state.view!.rooms[0]!, { parts: [] });
    Object.assign(r.pane, { pull: { number: { at: (i: number) => typed[i] ?? null, show: () => undefined, typed: () => undefined, clear: () => undefined, hide: () => undefined } } });
    return new NewRoomDrag(r.d);
  };
  const made = (): api.StarterShape => r.made[0]!.edits[0]!.args[0] as api.StarterShape;

  it('a drag in Layout draws a room 8 ft high, its floor on what is under the press', async () => {
    const d = drag();
    expect(d.takes([400, 300])).toBe(true);
    const a = d.start([400, 300])!;
    a.move([500, 100], { ctrl: true, shift: false });
    expect(r.held.holding).toBe(true);
    a.release();
    await r.settle();
    expect(r.made.map((m) => m.edits.map((e) => e.op))).toEqual([['makeRoom']]);
    expect(made().size![0]).toBeCloseTo(10, 6);
    expect(made().size![1]).toBeCloseTo(20, 6);
    expect(made().size![2]).toBe(NEW_ROOM_FT);
    expect([3, 7, 11].map((i) => Number(made().frame![i]!.toFixed(6)))).toEqual([5, 10, 0]);
    expect(r.held.holding).toBe(false);
    expect(r.told.filter((x) => x === 'busy true').length).toBe(r.told.filter((x) => x === 'busy false').length);
  });
  it('typed numbers are its width and length', async () => {
    const a = drag().start([400, 300])!;
    a.move([500, 400], { ctrl: true, shift: false });
    [typed[0], typed[1]] = [30, 12];
    a.release();
    await r.settle();
    expect([...made().size!].map((x) => Number(x.toFixed(6)))).toEqual([30, 12, NEW_ROOM_FT]);
    // Down on the screen is where the pointer went.
    expect(made().frame![7]).toBeCloseTo(-6, 6);
  });
  it('stands on a hull that shows whole, square to the ship, on its belly upside down, and goes through one that is glass', async () => {
    const d = drag();
    hulls.add(12);
    let glass = false;
    Object.assign(r.pane.scene, { glass: () => glass });
    const draw = async (normal: api.Vec3, on = !glass): Promise<readonly number[]> => {
      view.hit = { part: 12, point: [0, 0, 20], face: 0, distance: 80, normal: normal as [number, number, number] };
      // What the ray passes as glass is the real view's to say, not the rig's.
      if (on) expect(d.takes([400, 300])).toBe(true);
      const a = d.start([400, 300])!;
      a.move([500, 100], { ctrl: true, shift: false });
      a.release();
      await r.settle();
      const m = (r.made.at(-1)!.edits[0]!.args[0] as api.StarterShape).frame!;
      return [m[10]!, m[11]!].map((x) => Number(x.toFixed(6)));
    };
    expect(await draw([0.2, 0, 0.98])).toEqual([1, 20]);
    expect(await draw([0, 0.1, -0.99])).toEqual([-1, 20]);
    glass = true;
    expect(await draw([0, 0, 1])).toEqual([1, 0]);
    // One that is picked shows, and is drawn through all the same; with Whole Hull on the room is drawn on it.
    glass = false;
    r.picked.ids = [12];
    expect(await draw([0, 0, 1], false)).toEqual([1, 0]);
    whole.on = true;
    r.picked.ids = [12];
    expect(d.takes([400, 300])).toBe(true);
    expect(await draw([0, 0, 1])).toEqual([1, 20]);
    whole.on = false;
    hulls.clear();
  });
  /** The hull parts 12, from 40 ft down to 20, and 13 behind it, from 0 to -30: glass, which the pointer goes through. */
  const throughHulls = (): NewRoomDrag => {
    const d = drag();
    hulls.add(12).add(13);
    hullParts.push({ part: 12, top: 40, bottom: 20 }, { part: 13, top: 0, bottom: -30 });
    return d;
  };
  const heightOf = (i: number): number => (r.made[i]!.edits[0]!.args[0] as api.StarterShape).frame![11]!;
  it('starts halfway through the hull part under the press', async () => {
    const a = throughHulls().start([400, 300])!;
    a.move([500, 100], free);
    a.release();
    await r.settle();
    // Its middle is halfway, and the far corner is where the pointer went.
    expect(made().frame![11]).toBe(30 - NEW_ROOM_FT / 2);
    expect([made().size![0], made().size![1]]).toEqual([expect.closeTo(10, 6), expect.closeTo(20, 6)]);
    hulls.clear();
  });
  it('goes on to the part behind with the key, before the drag and during it', async () => {
    const d = throughHulls();
    const draw = async (keys: number): Promise<void> => {
      const a = d.start([400, 300])!;
      a.move([500, 100], free);
      for (let i = 0; i < keys; i++) expect(a.key!(key('KeyT'))).toBe(true);
      expect(a.key!(key('KeyY'))).toBe(false);
      a.release();
      await r.settle();
    };
    expect(d.behind([400, 300])).toBe(true);
    expect(r.line()).toContain(withKeys(T.behind, KEYMAP));
    await draw(0);
    // And round again to the first.
    await draw(1);
    expect([heightOf(0), heightOf(1)]).toEqual([-15 - NEW_ROOM_FT / 2, 30 - NEW_ROOM_FT / 2]);
    hulls.clear();
  });
  it('stands at the height that is typed third', async () => {
    const a = throughHulls().start([400, 300])!;
    a.move([500, 100], free);
    typed[2] = -7.5;
    a.release();
    await r.settle();
    expect(made().frame![11]).toBe(-7.5);
    hulls.clear();
  });
  it('asks for the floor height third only where the drawing has that field', async () => {
    const T = TEXT.interior.hands;
    throughHulls().start([400, 300])!.cancel();
    expect(r.said.at(-2)).toBe(T.newRoom);
    whole.on = true;
    const d = drag();
    view.hit = { part: 12, point: [0, 0, 40], face: 0, distance: 60, normal: [0, 0, 1] };
    d.start([400, 300]);
    expect(r.said.at(-1)).toBe(T.newRoomOnFloor);
    whole.on = false;
    hulls.clear();
  });
  it('solid hull keeps the surface', async () => {
    const d = throughHulls();
    whole.on = true;
    view.hit = { part: 12, point: [0, 0, 40], face: 0, distance: 60, normal: [0, 0, 1] };
    const a = d.start([400, 300])!;
    a.move([500, 100], free);
    // There the height is the hull's own, and no number of it is asked for.
    typed[2] = -7.5;
    a.release();
    await r.settle();
    expect(made().frame![11]).toBe(40);
    whole.on = false;
    hulls.clear();
  });
  it('too short, or on a floor seen from its edge, it makes none and says so until the pointer moves on', async () => {
    const d = drag();
    const a = d.start([400, 300])!;
    a.move([403, 303], free);
    a.release();
    expect(r.said.at(-1)).toBe(T.tooShort);
    expect(r.line()).toBe(T.tooShort);
    d.hover();
    expect(r.element.querySelector('.hands-line')!.hidden).toBe(true);
    // Looking along the floor, 5 ft over it, into a hull part.
    hulls.add(12);
    hullParts.push({ part: 12, top: 40, bottom: 20 });
    Object.assign(r.pane.viewport, { ray: (px: readonly [number, number]) => new THREE.Ray(new THREE.Vector3(-100, 0, (300 - px[1]) / PX), new THREE.Vector3(1, 0, 0)), project: () => [400, 300] });
    const b = d.start([400, 300])!;
    b.move([500, 300], free);
    b.release();
    expect(r.said.at(-1)).toBe(T.edgeOn);
    await r.settle();
    expect(r.made).toEqual([]);
    hulls.clear();
  });
  it('with B or Shift, over something, or in Furnish it is no room', () => {
    const d = drag();
    expect(d.takes([400, 300], { box: true })).toBe(false);
    expect(d.takes([400, 300], { rest: true })).toBe(false);
    r.setJob('furnish');
    expect(d.takes([400, 300])).toBe(false);
    r.setJob('layout');
    view.hit = { part: 11, point: [0, 0, 0], face: 0, distance: 100, normal: [0, 0, 1] };
    expect(d.takes([400, 300])).toBe(false);
  });
  it('a slip of the hand and Esc make none', async () => {
    const d = drag();
    const a = d.start([400, 300])!;
    a.move([403, 303], { ctrl: true, shift: false });
    a.release();
    const b = d.start([400, 300])!;
    b.move([600, 100], { ctrl: true, shift: false });
    b.cancel();
    b.release();
    await r.settle();
    expect(r.made).toEqual([]);
  });
});

it('the two posts of an end have one name and are two things', () => {
  const post = (y: number): api.Grab => wall({ held: 'post', of: 'end', out: [0, y, 0] });
  expect([sameThing(post(1), post(1)), sameThing(post(1), post(-1))]).toEqual([true, false]);
});

describe('the ways of things', () => {
  it('a bend is a half circle where the middle is as far out as half the leg, and closes at all of it', () => {
    expect(bendOf(0, 10)).toBe(0);
    expect(bendOf(10, 10)).toBeCloseTo(180, 9);
    expect(bendOf(-10, 10)).toBeCloseTo(-180, 9);
    expect(bendOf(20, 10)).toBe(360);
    expect(bendOf(80, 10)).toBe(360);
  });
  it('turns catch at every 15 degrees while it snaps', () => {
    expect(turnAt(43.2, true)).toEqual({ deg: 45, caught: T.caught.turn(45) });
    expect(turnAt(-91, true)).toEqual({ deg: -90, caught: T.caught.turn(90) });
    expect(turnAt(39, true)).toEqual({ deg: 39, caught: null });
    expect(turnAt(43.2, false)).toEqual({ deg: 43.2, caught: null });
  });
  it('a room catches where it stands upright, on its side or upside down, and else at the steps', () => {
    const c = T.caught;
    const [lean, x]: readonly api.Vec3[] = [[0, -Math.sin((7 * Math.PI) / 180), Math.cos((7 * Math.PI) / 180)], [1, 0, 0]];
    // It leans by 7 degrees: upright is 7 back, and upside down 173 on.
    expect(roomTurnAt(-6, lean!, x!, true)).toEqual({ deg: expect.closeTo(-7, 6), caught: c.upright });
    expect(roomTurnAt(171, lean!, x!, true)).toEqual({ deg: expect.closeTo(173, 6), caught: c.upsideDown });
    expect(roomTurnAt(81, lean!, x!, true)).toEqual({ deg: expect.closeTo(83, 6), caught: c.onSide });
    expect(roomTurnAt(31, lean!, x!, true)).toEqual({ deg: 30, caught: c.turn(30) });
    expect(roomTurnAt(541, [0, 0, 1], x!, true)).toEqual({ deg: 540, caught: c.upsideDown });
    // About its own up it stands as it stood.
    expect(roomTurnAt(179, [0, 0, 1], [0, 0, 1], true)).toEqual({ deg: 180, caught: c.turn(180) });
    expect(roomTurnAt(179, [0, 0, 1], x!, false)).toEqual({ deg: 179, caught: null });
  });
  it("the end of a hallway goes in the plane that the pointer's first way fits, and says which", () => {
    // Seen from a corner behind it and above, as a ship is looked at.
    const unit = (v: THREE.Vector3): THREE.Vector3 => v.normalize();
    const toward = unit(new THREE.Vector3(-1, -1, 0.8));
    const right = unit(new THREE.Vector3(0, 0, 1).cross(toward));
    const up = toward.clone().cross(right);
    const project = (p: api.Vec3): [number, number] => [400 + right.dot(new THREE.Vector3(...p)) * PX, 300 - up.dot(new THREE.Vector3(...p)) * PX];
    Object.assign(r.pane.viewport, {
      project, basis: () => ({ right: right.toArray(), up: up.toArray(), toward: toward.toArray() }),
      ray: (px: readonly [number, number]) => new THREE.Ray(right.clone().multiplyScalar((px[0] - 400) / PX).addScaledVector(up, (300 - px[1]) / PX).addScaledVector(toward, 200), toward.clone().negate()),
    });
    const end = wall({ held: 'end', of: 'end' });
    const snapper = new Snapper(r.d);
    const free = { ctrl: true, shift: false };
    const from = project(end.at);
    const goes = (...places: readonly api.Vec3[]) => {
      const way = wayOf(r.d, { grab: end, at: end.at }, [], from, snapper)!;
      return places.map((p) => way(project(p), free)!).at(-1)!;
    };
    const by = (p: ReturnType<typeof goes>): number[] => p.to.by!.map((x) => Number(x.toFixed(4)) + 0);
    const spiral = goes([10, 0, 9], [10, 34, 9]);
    expect([by(spiral), spiral.plane]).toEqual([[0, 34, 5], T.plane.across]);
    const ahead = goes([14, 0, 4], [30, 6, 4]);
    expect([by(ahead), ahead.plane]).toEqual([[20, 6, 0], T.plane.floor]);
    // Back at the press another plane can be begun.
    expect(by(goes([14, 0, 4], end.at, [10, 0, 9], [10, -12, 9]))).toEqual([0, -12, 5]);
    snapper.dispose();
  });
  it('are the same in a room that leans or hangs upside down', () => {
    const over = linesOf({ held: 'edge', out: [0, 1, 0], up: [0, 0, -1] });
    expect(over.map((l) => l.dir)).toEqual([[0, 1, 0], [0, 0, -1]]);
    expect(linesOf({ held: 'rim', out: [0, 1, 0], up: [0, 0, -1] })[1]!.dir.map(Math.abs)).toEqual([1, 0, 0]);
  });
  it('a typed amount goes the way the pointer went', () => {
    const g = { held: 'wall', out: [1, 0, 0], up: [0, 0, 1] } as const;
    expect(typedTo(g, { by: [-3, 0, 0] }, 5).by![0]).toBeCloseTo(-5, 9);
    expect(typedTo(g, { by: [0, 0, 0] }, 5).by![0]).toBeCloseTo(5, 9);
    expect(typedTo({ ...g, held: 'middle' }, { bendDeg: [0, -20] }, 90).bendDeg).toEqual([0, -90]);
    expect(typedTo({ ...g, held: 'end' }, { turnDeg: 20 }, 180).turnDeg).toBe(180);
    expect(still({ by: [0, 0, 0], twin: true })).toBe(true);
    expect(still({ turnDeg: 15 })).toBe(false);
  });
});

describe('the line at the pointer', () => {
  it('says what a pull means, one for each thing', () => {
    expect(lineFor(wall(), null, 'ft')).toBe(T.over.wall);
    expect(lineFor(wall({ whole: true }), null, 'ft')).toBe(T.wholeWall);
    expect(lineFor(wall({ held: 'edge', of: 'p1.1/floor' }), null, 'ft')).toBe(T.floorEdge);
    expect(lineFor(wall({ held: 'edge', of: 'p1.1/floor' }), null, 'ft', { ledge: true })).toBe(T.ledgeEdge);
    expect(lineFor(wall({ held: 'edge', of: 'p1.1/floor' }), null, 'ft', { raised: true })).toBe(T.raisedEdge);
    expect(lineFor(wall({ held: 'edge', of: 'p1.1/ceiling' }), null, 'ft')).toBe(T.ceilingEdge);
    expect(lineFor(wall({ of: 'a7' }), null, 'ft')).toBe(T.area);
  });
  it('says while it is held what comes of it, what it joins and caught, and what a bend costs', () => {
    expect(lineFor(wall(), means({ what: 'hallway', joins: 'room-2' }), 'ft', { name: () => 'Mess' })).toBe(`${T.holding(T.as.hallway, '6.00 ft')}, ${T.joins('Mess')}`);
    expect(lineFor(wall({ held: 'middle' }), means({ what: 'bend', feet: 90, walked: { parts: 27, crew: false } }), 'ft', { caught: T.caught.turn(90) })).toBe(`${T.holding(T.as.bend, T.degrees('90'))}, ${T.caught.turn(90)}, ${T.parts(27)}, ${T.crewLost}`);
    expect(lineFor(wall(), means({ why: 'Too short.' }), 'ft')).toBe('Too short.');
  });
});
