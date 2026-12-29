// SPDX-License-Identifier: MIT
// Rooms by hand, proved: each case is built from an empty ship with the pointer and the keys a person would use, in the view, on the shelf and on the card. No number is
// typed, and nothing is asked of the core that makes anything; what it and the page's hooks are asked says where to look and where to aim (interior-app.ts). The cases are a
// measure of the hands and nothing else: none of them is an example of how a ship is to be built.
//
// After each: no joint came apart, the rooms' checks say nothing but what the case is about, nothing that is seen stands in the ship unasked, every pull was one step of undo, and
// people stand on its floors and walk through it in Preview. Pictures go to $INTERIOR_SHOTS.
//
// The cases of a group share one app, each in a new design; after one that failed the next has an app of its own. Groups run by name: -t "wild 1", -t "rooms 2", -t "from before".
// Needs dist/ built first.
import { copyFileSync, mkdtempSync, readFileSync, statSync, utimesSync } from 'node:fs';
import { rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../src/shared/text';
import { COMMUNITY_SAMPLES, fixtureFile, need, sampleFile } from '../../../../tools/test/files';
import { InteriorApp, cross, dot, far, middle, onWall, plus, times, type P3 } from './interior-app';

const [E, W, N, S]: readonly [P3, P3, P3, P3] = [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]];
const [UP, DOWN]: readonly [P3, P3] = [[0, 0, 1], [0, 0, -1]];
const AS = TEXT.interior.hands.as;
const CARD = TEXT.interior.card;
/** Notes that go with a room that stands alone, and with floors that face another way than the ship's up. */
const ALONE = 'room-no-way-in';
const UNLIT = 'room-turned-unlit';

/** Cases that share an app, each in a new design. */
function group(name: string, cases: (made: (title: string, run: (a: InteriorApp) => Promise<void>) => void) => void): void {
  describe(name, () => {
    let app: InteriorApp | null = null;
    let sound = false;
    afterAll(async () => app?.close());
    cases((title, run) => it(title, async () => {
      if (app && !sound) {
        await app.close();
        app = null;
      }
      sound = false;
      const a: InteriorApp = (app = app ? await app.fresh() : await InteriorApp.start());
      try {
        await run(a);
        sound = true;
      } catch (e) {
        await a.shot(`${title} - stopped here`).catch(() => undefined);
        throw e;
      }
    }, 240_000));
  });
}

interface Allowed {
  /** Ids of the checks that the case is about. */
  readonly problems?: readonly string[];
  /** Types of parts that were asked for. */
  readonly parts?: readonly number[];
  /** Kinds of joints that were asked for, beside openings. */
  readonly joints?: readonly api.RoomLink['kind'][];
  /** Rooms nobody is put down in, as they are for looks, or too low, or the case does it itself. */
  readonly skip?: readonly string[];
}

const T = api.PART_TYPES;
/** What the game needs and nobody sees, and the plain walls that were asked for with the first room. */
const UNSEEN: ReadonlySet<number> = new Set([T.Room, T.RoomVoid, T.HullVoid, T.EnvironmentVoid, T.Barrier, T.PathWalk, T.PathLadder]);

/** The box round the rooms as they are seen and walked. The unseen barriers at their edges reach past them, and a row is as wide as its rooms. */
async function roomsBox(a: InteriorApp): Promise<{ readonly min: P3; readonly max: P3 }> {
  const all = (await a.saved()).parts.filter((p) => p.type !== T.Barrier).flatMap((p) => p.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos))));
  const end = (of: (...n: number[]) => number): P3 => [0, 1, 2].map((k) => of(...all.map((p) => p[k]!))) as unknown as P3;
  return { min: end(Math.min), max: end(Math.max) };
}

/** What holds after every case. What is wrong is told all together, and the case goes on. */
async function proved(a: InteriorApp, name: string, o: Allowed = {}): Promise<void> {
  await a.nothing();
  await a.settled();
  await a.shot(name);

  const [rooms, links] = [await a.rooms(), await a.links()];
  const apart = Object.entries(links).filter(([, l]) => l.gap).map(([k, l]) => `${k}, ${l.kind}: ${l.gap!.why}`);
  expect.soft(apart, 'joints that came apart').toEqual([]);
  const kinds = Object.values(links).map((l) => l.kind).filter((k) => k !== 'opening' && !o.joints?.includes(k));
  expect.soft(kinds, 'joints nobody asked for').toEqual([]);

  const { problems } = (await a.ask<'rooms'>({ kind: 'rooms' })).found;
  expect.soft(problems.filter((p) => !o.problems?.includes(p.problem.id)).map((p) => `${p.problem.id}: ${p.words}`), 'what the rooms\' checks say').toEqual([]);

  // Steps are seen, and were asked for as steps; and so are the sides of a window through a thick hull.
  const d = await a.saved();
  const steps = new Set(Object.values(links).filter((l) => o.joints?.includes(l.kind)).flatMap((l) => l.parts.filter((p) => p.job === 'steps' || p.job === 'lining').map((p) => p.part)));
  const seen = d.parts.filter((p) => !UNSEEN.has(p.type) && !o.parts?.includes(p.type) && !steps.has(p.id));
  expect.soft(seen.map((p) => `${api.partTypeName(p.type)} #${p.id}`), 'parts to be seen that nobody asked for').toEqual([]);

  await a.takenBack();
  for (const [feet, up] of await floors(a, Object.keys(rooms).filter((k) => !o.skip?.includes(k)))) await a.stands(feet, up);
  expect.soft(a.complaints.join('\n')).toBe('');
}

/** Up to eight floors of some rooms, spread over all there are: of each piece one place, and the middle of each stretch of a hallway. */
async function floors(a: InteriorApp, rooms: readonly string[]): Promise<readonly (readonly [P3, P3])[]> {
  const names: (readonly [string, string])[] = [];
  for (const k of rooms) {
    const { seen, walked } = await a.record(k);
    if (walked === null) continue;
    if (seen.kind === 'pieces') names.push(...seen.pieces.map((p) => [k, `${p.id}.floor`] as const));
    if (seen.kind === 'run') names.push(...seen.run.legs.map((l) => [k, l.id] as const));
  }
  const every = Math.max(1, Math.ceil(names.length / 8));
  const all = names.filter((_, i) => i % every === 0).map(async ([k, of]) => {
    const g = await a.thing(k, of);
    return [g.at, g.up] as const;
  });
  return Promise.all(all);
}

// ------------------------------------------------------------------ what a hand does in several cases

const unit = (v: P3): P3 => times(v, 1 / far(v));
/** From inside a room toward a wall, a little from above and aside. */
const toward = (out: P3, over = 0.7): P3 => plus(plus(times(out, -1), UP, over), cross(UP, out), 0.2);
const wide = (g: api.Grab): number => far(g.lines[0]![0]!, g.lines[0]!.at(-1)!);
const same = (x: number, y: number, off = 0.6): boolean => Math.abs(x - y) <= off;

/** Straight down on a place. */
const above = (a: InteriorApp, at: P3, high: number): Promise<void> => a.look(at, UP, high);

/** Draws a room, seen from straight above. */
async function room(a: InteriorApp, from: readonly [number, number], to: readonly [number, number]): Promise<string> {
  await above(a, [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2, 0], 1.3 * Math.max(Math.abs(to[1] - from[1]), Math.abs(to[0] - from[0]) * 0.8, 20));
  return a.drawRoom(from, to);
}
/** Pulls a wall of a room out (`ft` over 0) or in, `t` along it and `h` of the way up; answers the line. */
async function pullWall(a: InteriorApp, of: string, way: P3, ft: number, o: { readonly t?: number; readonly h?: number; readonly keys?: readonly string[]; readonly piece?: string } = {}): Promise<string> {
  const g = await a.wall(of, way, o.piece);
  const at = onWall(g, o.t ?? 0.5, o.h ?? 0.5);
  await a.look(plus(at, g.out, ft / 2), toward(g.out), Math.max(36, Math.abs(ft) * 1.8, wide(g)));
  return a.pull(at, times(g.out, ft), o.keys);
}
/** Raises the ceiling of a room by the upper edge of its wall toward `way`. */
async function raise(a: InteriorApp, of: string, ft: number, way: P3 = N): Promise<string> {
  const w = await a.wall(of, way);
  const head = onWall(w, 0.4, 1);
  await a.look(plus(head, UP, ft / 2), plus(times(w.out, -1), UP, 0.35), Math.max(40, 2.4 * Math.abs(ft)));
  return a.pull(head, times(UP, ft));
}
/** Bends a room or a hallway by the white dot in its middle until its ends meet: up or down over 0 and under it, or to the side. */
async function closed(a: InteriorApp, of: string, way: 'up' | 'down' | 'side', leg = 'l1'): Promise<string> {
  await a.nothing();
  await a.pickRooms(of);
  const g = await a.thing(of, leg);
  const by = times(way === 'side' ? g.out : g.up, (way === 'down' ? -1 : 1) * (g.stretch[1] - g.stretch[0]) * 1.03);
  await a.look(plus(g.at, by, 0.5), way === 'side' ? g.up : plus(times(g.out, -1), g.up, 0.12), far(by) * 1.4);
  return a.pull(g.at, by);
}
/** The hallway that a pull just made. */
const newest = async (a: InteriorApp): Promise<string> => Object.keys(await a.rooms()).sort((x, y) => Number(x.split('-').at(-1)) - Number(y.split('-').at(-1))).at(-1)!;
/** Draws a straight hallway with the Hallway tool, by two clicks. */
async function hallway(a: InteriorApp, from: readonly [number, number], to: readonly [number, number]): Promise<string> {
  await a.nothing();
  await above(a, [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2, 0], 1.3 * Math.max(Math.abs(to[1] - from[1]), Math.abs(to[0] - from[0]) * 0.8, 20));
  await a.kind('layout', 'hallway', 'hallway');
  await a.click([...from, 0]);
  await a.click([...to, 0]);
  const [key] = await a.making('a hallway drawn', async () => {
    await a.key('Enter');
  });
  await a.nothing();
  return key!;
}
/** Twists a hallway by the ring round its end. */
async function twist(a: InteriorApp, of: string, deg: number): Promise<string> {
  await a.nothing();
  await a.pickRooms(of);
  const end = await a.thing(of, 'end');
  const mid = middle(end);
  // The end is picked from inside, and its ring is dragged from before it, where it is seen round.
  await a.look(mid, toward(end.out, 0.5), 40);
  await a.click(mid);
  await a.win.locator('button[data-tool="rotate"]:visible').first().click();
  await a.look(mid, plus(end.out, end.up, 0.05), 40);
  const r = Math.max(...end.lines.flat().map((p) => far(p, mid))) * 1.1;
  const side = cross(end.out, end.up);
  const n = Math.ceil(Math.abs(deg) / 15);
  const at = (d: number): P3 => plus(plus(mid, end.up, r * Math.cos((d * Math.PI) / 180)), side, r * Math.sin((d * Math.PI) / 180));
  const said = await a.along(Array.from({ length: n + 1 }, (_, i) => at((deg * i) / n)));
  await a.win.locator('button[data-tool="select"]:visible').first().click();
  return said;
}
/** A shape of the Model tab at the ship's middle, grown to `k` times its size; answers how high it goes. */
async function hull(a: InteriorApp, shape: 'box' | 'sphere', k: number): Promise<api.Box> {
  await a.win.locator('#tabs button[data-id="model"]').click();
  await a.look([0, 0, 0], [0.3, -1, 0.5], 40);
  await a.hover([0, 0, 0]);
  await a.step(`a ${shape} added`, async () => {
    await a.key('Shift+A');
    await a.win.locator(`.floating-menu button[data-id="add.${shape}"]`).click();
  });
  await a.grow([0, 0, 0], k);
  const box = api.designExtents(await a.saved()).model!;
  await a.nothing();
  await a.tab(TEXT.interior.tab);
  await expect.poll(async () => (await a.now()) !== null, { timeout: 10_000 }).toBe(true);
  return box;
}
/** Where the middle of a ball or of a ring is that was bent about its room's frame. */
const place = (m: api.Mat4): P3 => [m[3]!, m[7]!, m[11]!];
const gravity = async (a: InteriorApp, of: string): Promise<api.GravityDown> => (await a.record(of)).gravity[0]!.down;
/** All the way round a closed ring, until the head points where the feet did. */
async function round(a: InteriorApp, of: string): Promise<void> {
  const g = await a.thing(of, 'l1');
  await a.walk(g.at, plus(g.at, cross(g.out, g.up), 6), { up: g.up, there: (w) => dot(w.up, g.up) < -0.8 });
}
/** The same in one that turns over as it goes round to the side: by stretches, since it turns aside and nobody walks straight round it. */
async function roundAside(a: InteriorApp, of: string): Promise<void> {
  const { seen, frame } = await a.record(of);
  if (seen.kind !== 'run') throw new Error(`${of} has no path`);
  const { run } = seen;
  const ship = (p: P3): P3 => [...api.applyPoint(frame, p)] as unknown as P3;
  // Bent by one pull it is two half circles, so its corners lie across from each other.
  const mid = ship(times(plus(run.start, run.legs[0]!.to), 0.5));
  const first = await a.thing(of, 'l1');
  const half = plus(first.at, first.up, run.height / 2);
  const r = far([mid[0], mid[1], 0], [half[0], half[1], 0]);
  const begins = Math.atan2(half[1] - mid[1], half[0] - mid[0]);
  // The ends meet a quarter round from the middle of the first half circle, half a turn apart: the floor of the one is the ceiling of the other, and nobody
  // gets past there (the line says so when it closes). So from the middle to that place on either side.
  const along = async (way: 1 | -1, stretches: number): Promise<number> => {
    let now = { at: first.at, up: first.up };
    for (let k = 1; k <= stretches; k++) {
      const t = begins + way * turn * ((k * Math.PI) / 12);
      // The floor turns round the hallway's middle line.
      const line: P3 = [mid[0] + r * Math.cos(t), mid[1] + r * Math.sin(t), mid[2] + run.height / 2];
      now = await a.stretch(now.at, plus(line, now.up, -run.height / 2), now.up);
    }
    return dot(now.up, first.up);
  };
  const start = ship(run.start);
  const toStart = Math.atan2(start[1] - mid[1], start[0] - mid[0]) - begins;
  const turn = Math.sin(toStart) < 0 ? 1 : -1;
  expect(await along(1, 17), 'most of the way round one hangs head down').toBeLessThan(-0.4);
  expect(await along(-1, 5), 'back toward where it begins one leans').toBeGreaterThan(0.3);
}
/** Steps between two floors, the second clicked from where it is seen. */
async function between(a: InteriorApp, kind: 'stairs' | 'ladder' | 'slope', from: { readonly at: P3; readonly look: () => Promise<void> }, to: { readonly at: P3; readonly look: () => Promise<void> }): Promise<void> {
  await a.kind('layout', 'between', kind);
  await from.look();
  await a.click(from.at);
  await to.look();
  await a.hover(to.at);
  await a.step(`${kind} between two floors`, () => a.click(to.at));
  await a.nothing();
}

// ------------------------------------------------------------------ the wild ones

group('wild 1: bent and closed', (made) => {
  made('a cylinder from a room bent up', async (a) => {
    const r = await room(a, [-48, -12], [48, 12]);
    expect(await closed(a, r, 'up')).toContain(AS.closed);
    const { seen } = await a.record(r);
    expect(seen.kind === 'run' && seen.run.closed).toBe(true);
    expect(await gravity(a, r)).toMatchObject({ kind: 'line', to: 'out' });
    await proved(a, 'wild-cylinder', { problems: [ALONE, UNLIT] });
    await round(a, r);
  });

  made('a drum walked on its outside', async (a) => {
    const r = await room(a, [-48, -12], [48, 12]);
    expect(await closed(a, r, 'down')).toContain(AS.closed);
    expect(await gravity(a, r)).toMatchObject({ kind: 'line', to: 'in' });
    await proved(a, 'wild-drum', { problems: [ALONE, UNLIT] });
    await round(a, r);
  });

  made('a hallway twisted by half a turn and closed', async (a) => {
    const h = await hallway(a, [-75, 0], [75, 0]);
    expect(await twist(a, h, 180)).toContain(AS.twist);
    expect(await closed(a, h, 'side')).toContain(AS.closed);
    const { seen } = await a.record(h);
    if (seen.kind !== 'run') throw new Error('it has no path any more');
    expect(seen.run.closed).toBe(true);
    expect(Math.abs(seen.run.legs.reduce((sum, l) => sum + (l.roll ?? 0), 0))).toBeCloseTo(Math.PI, 3);
    expect(await gravity(a, h)).toMatchObject({ kind: 'floor' });
    await proved(a, 'wild-twisted-ring', { problems: [ALONE, UNLIT] });
    await roundAside(a, h);
  });

  made('a spiral, two turns up', async (a) => {
    const h = await hallway(a, [0, 0], [24, 0]);
    for (let turn = 0; turn < 8; turn++) {
      const end = await a.thing(h, 'end');
      const left = cross(end.up, end.out);
      const at = middle(end);
      const up = plus(at, UP, 5);
      // From a corner behind it and above, in one pull: up first, and then to the left.
      await a.look(plus(up, left, 17), plus(plus(times(end.out, -1), left, -1), UP, 0.8), 80);
      const said = await a.along([at, up, plus(up, left, 34)]);
      expect(said).toContain(AS.longer);
      expect(said).toContain(TEXT.interior.hands.plane.across);
    }
    const { seen } = await a.record(h);
    if (seen.kind !== 'run') throw new Error('it has no path any more');
    expect(seen.run.legs.at(-1)!.to[2] - seen.run.start[2]).toBeGreaterThan(2 * (seen.run.height + 1));
    await proved(a, 'wild-spiral', { problems: [ALONE] });
  });
});

group('wild 2: balls and models', (made) => {
  /** A ball of the shelf, grown by hand; answers it with its middle and its radius. */
  async function ball(a: InteriorApp, at: readonly [number, number], k: number): Promise<{ readonly key: string; readonly mid: P3; readonly r: number }> {
    await above(a, [...at, 0], 40);
    await a.kind('layout', 'room', 'ball');
    const [key] = await a.making('a ball', async () => {
      await a.click([...at, 0]);
    });
    await a.nothing();
    await a.pickRooms(key!);
    await a.look([...at, 0], [0, -1, 0.3], 60);
    await a.grow([...at, 0], k);
    const { size } = (await a.ask<'room'>({ kind: 'room', room: key! })).found;
    // Its frame stands at its lowest place.
    return { key: key!, r: size[2] / 2, mid: plus(place((await a.record(key!)).frame), UP, size[2] / 2) };
  }

  made('a ball walked on its inside, with a lamp in its middle', async (a) => {
    const b = await ball(a, [0, 0], 4);
    expect((await a.record(b.key)).seen.kind).toBe('body');
    expect(await gravity(a, b.key)).toMatchObject({ kind: 'point', to: 'out' });
    await a.nothing();
    const foot = plus(b.mid, UP, -b.r);
    await a.kind('furnish', 'shape', 'sphere');
    await a.look(b.mid, [0, -1, 0.6], b.r * 2.6);
    await a.hover(foot);
    await a.step('a sphere put on the floor', () => a.click(foot));
    await a.nothing();
    // Taken beside Move's arrows, which are still the room's.
    const lamp = plus(plus(foot, UP, 3.3), E, 2);
    await a.click(lamp);
    await a.carry(lamp, times(UP, b.r - 3.3), { axis: 'z' });
    await proved(a, 'wild-ball', { problems: [ALONE, UNLIT], parts: [T.Mesh] });
    for (const way of [DOWN, E, UP]) await a.stands(plus(b.mid, way, b.r - 0.3), times(way, -1));
    await a.walk(foot, plus(foot, N, 6), { there: (w) => w.up[2] < -0.5 });
  });

  made('a ring let go inside a ball', async (a) => {
    const b = await ball(a, [0, 0], 5);
    const r = await room(a, [60, -5], [124, 5]);
    expect(await closed(a, r, 'up')).toContain(AS.closed);
    const from = place((await a.record(r)).frame);
    const by = plus(b.mid, from, -1);
    await a.look(plus(from, by, 0.5), S, 110);
    await a.carry(from, by);
    // Cut out of the room that it is in now, by the menu over it.
    const g = await a.thing(r, 'l1');
    await a.look(g.at, plus(times(g.out, 0.4), g.up), 60);
    await a.step('cut out of the ball', () => a.menu(plus(g.at, g.out, 1), 'cutOut'));
    expect((await a.record(b.key)).inside).toEqual([r]);
    await proved(a, 'wild-ring-in-ball', { problems: [ALONE, UNLIT] });
    await round(a, r);
    await a.stands(plus(b.mid, E, b.r - 0.3), W);
  });

  made('a model walked on its outside', async (a) => {
    const box = await hull(a, 'sphere', 8);
    const r = box.max[2];
    await a.look([0, 0, 0], [0.2, -1, 0.4], r * 3);
    await a.kind('layout', 'room', 'model');
    // A click alone makes the hull part's inside a room; with Shift it is only picked, and the room is made of its outside with the button.
    await a.win.keyboard.down('Shift');
    await a.click([0, 0, r * 0.4]);
    await a.win.keyboard.up('Shift');
    const tool = a.win.locator('.interior-tool');
    // With the ship's down nobody can stand all round it. Its down is set before there is a room; a model as wide as it is high starts with a point.
    await tool.getByText(CARD.down.toward, { exact: true }).click();
    const [key] = await a.making('a room of the model', async () => {
      // It can be pressed once the walked parts were tried and are shown.
      await tool.getByText(TEXT.interior.shape.use, { exact: true }).click();
    });
    expect(await gravity(a, key!)).toMatchObject({ kind: 'point', to: 'in' });
    // People stand on it outside of the ship on purpose.
    await proved(a, 'wild-outside-a-ball', { problems: [ALONE, UNLIT, 'walked-off-ship'], parts: [T.Hull] });
    // Not on the ship's axes: the seams between the walked parts run there, and nobody stands in a line without width.
    const aside = (way: P3): P3 => unit(plus(way, [0.17, 0.23, 0.19]));
    for (const way of [UP, E, DOWN].map(aside)) await a.stands(times(way, r + 0.2), way);
    const from = aside(UP);
    await a.walk(times(from, r + 0.2), plus(times(from, r + 0.2), cross(E, from), 6), { up: from, there: (w) => w.up[2] < -0.5 });
  });
});

group('wild 3: the two spaces, and over one another', (made) => {
  made('an upside-down room over another, with a ladder', async (a) => {
    const under = await room(a, [-15, -15], [15, 15]);
    const over = await room(a, [25, -15], [55, 15]);
    const high = far(...((w): [P3, P3] => [onWall(w, 0.5, 0), onWall(w, 0.5, 1)])(await a.wall(under, N)));
    // Over the first, then about its own floor until it hangs: it is to stand on the ceiling below by itself.
    await a.look([20, 0, 8], S, 60);
    await a.carry([40, 0, 0], [-40, 0, high]);
    const at = place((await a.record(over)).frame);
    await a.look(at, S, 60);
    await a.turn(at, 'y', 180);
    const m = (await a.record(over)).frame;
    // With the slab between them that the game needs.
    const top = place(m)[2];
    expect([m[10], top > 2 * high && top < 2 * high + 0.5], 'head down, its ceiling on the one below').toEqual([expect.closeTo(-1, 5), true]);
    const feet: P3 = [6, 6, 0];
    await a.nothing();
    await a.pickRooms(under);
    await between(a, 'ladder', { at: feet, look: () => a.look(feet, [0.3, -0.5, 1], 50, true) }, { at: [6, 6, top], look: async () => {
      // The ceiling of the lower room is before it. Picked in the list, the upper one shows alone.
      await a.pickRooms(over);
      await a.look([6, 6, top], [0.3, -0.5, -1], 50);
    } });
    await proved(a, 'wild-upside-down', { joints: ['ladder'], problems: [UNLIT] });
    await a.stands([-6, -6, top], DOWN);
  });

  made('a walkway on a hull, without walls', async (a) => {
    const box = await hull(a, 'box', 9);
    const top = box.max[2];
    // The hull is glass, and a drag goes through it, until it shows whole: then a room is drawn on it.
    const whole = a.win.locator('button.glass-hull:visible');
    await whole.click();
    await above(a, [0, 0, top], 70);
    const r = await a.drawRoom([-24, -4], [24, 4], top);
    await whole.click();
    expect(place((await a.record(r)).frame)[2]).toBeCloseTo(top, 2);
    for (const s of ['floor', 'walls', 'ceiling'] as const) await a.step(`${s} off`, () => a.press('what', TEXT.interior.room[s === 'walls' ? 'sides' : s]));
    expect((await a.record(r)).surfaces).toEqual({ floor: 'none', walls: 'none', ceiling: 'none' });
    const g = await a.thing(r, 'l1');
    await above(a, g.at, 70);
    expect(await a.pull(g.at, times(g.out, 8))).toContain(AS.bend);
    // Its light needs a Room part of the game's: a scrap under the floor, which faces away from everybody.
    const light = new Set((await a.record(r)).parts.filter((p) => p.job === 'light').map((p) => p.part));
    expect((await a.saved()).parts.filter((p) => p.type === T.Room && !light.has(p.id)).map((p) => p.id), 'nothing of it is seen').toEqual([]);
    // Past the box round the hull nothing of the game's stops anybody, a barrier neither, so it is told.
    await proved(a, 'wild-walkway', { problems: [ALONE, 'walked-off-ship'], parts: [T.Hull] });
    const [from, to] = [await a.thing(r, 'start'), await a.thing(r, 'end')];
    await a.walk(plus(onWall(from, 0.5, 0), from.out, -3), (await a.thing(r, 'l1')).at);
    await a.walk((await a.thing(r, 'l1')).at, plus(onWall(to, 0.5, 0), to.out, -3));
  });

  made('a room only to look into', async (a) => {
    const r = await room(a, [-10, -10], [10, 10]);
    await a.step('people nowhere', () => a.press('what', CARD.people.nowhere));
    expect((await a.record(r)).walked).toBeNull();
    expect((await a.saved()).parts.filter((p) => p.type === T.RoomVoid)).toEqual([]);
    await proved(a, 'wild-to-look-into');
  });

  made('a hall seen larger than it is walked', async (a) => {
    const r = await room(a, [-20, -20], [20, 20]);
    await a.nothing();
    const seen = (await a.record(r)).seen;
    const g = await a.wall(r, N);
    const at = onWall(g, 0.3, 0.4);
    await a.look(at, toward(N), 60);
    // A second click in the same place takes the space where people can be, and that wall alone comes in.
    await a.click(at);
    await a.win.waitForTimeout(700);
    await a.click(at);
    await expect.poll(a.status, { timeout: 5_000 }).toContain(TEXT.interior.hands.space.walked);
    await a.pull(at, times(S, 12));
    const now = await a.record(r);
    expect(now.seen).toEqual(seen);
    const walked = await a.thing(r, 'p1.floor', { space: 'walked' });
    expect(now.walked !== 'seen' && now.walked !== null).toBe(true);
    expect(Math.max(...walked.lines.flat().map((p) => p[1]))).toBeLessThan(middle(g)[1] - 10);
    await proved(a, 'wild-seen-larger', { problems: [ALONE], skip: [r] });
    await a.stands([0, -10, 0]);
  });
});

group('wild 4: halls, crawlways, many and small', (made) => {
  made('galleries all round a hall, with stairs', async (a) => {
    const r = await room(a, [-30, -30], [30, 30]);
    expect(await raise(a, r, 22)).toContain(AS.height);
    for (const way of [N, E, S, W]) {
      const g = await a.wall(r, way, 'p1');
      const at = plus(onWall(g, 0.5, 0), UP, 12);
      await a.look(plus(at, way, -10), toward(way, 0.9), 80);
      expect(await a.pull(at, times(way, -9))).toContain(AS.ledge);
    }
    const { seen } = await a.record(r);
    const up = (seen.kind === 'pieces' ? seen.pieces : []).map((p) => p.floor.z).filter((z) => z > 1);
    expect(up.length).toBeGreaterThanOrEqual(4);
    expect(up.every((z) => z === up[0]), 'they are one height').toBe(true);
    await stairsDown(a, r, S);
    await proved(a, 'wild-galleries', { problems: [ALONE], joints: ['stairs'] });
    await upStairs(a);
  });

  made('a crawlway', async (a) => {
    const r = await room(a, [-10, -10], [10, 10]);
    expect(await pullWall(a, r, E, 30)).toContain(AS.hallway);
    const h = await newest(a);
    const [edge] = (await Promise.all(['l1.left/ceiling', 'l1.right/ceiling'].map((of) => a.thing(h, of)))).sort((p, q) => middle(q)[1] - middle(p)[1]);
    const at = middle(edge!);
    await a.look(at, plus(times(edge!.out, -1), UP, 0.35), 30);
    expect(await a.pull(at, times(DOWN, 4))).toContain(AS.height);
    await a.nothing();
    await a.pickRooms(h);
    await a.step('a crawlspace', () => a.press('who', CARD.who.lowOnPurpose));
    expect((await a.record(h)).crawl).toBe(true);
    await proved(a, 'wild-crawlway', { skip: [h] });
    const end = await a.thing(h, 'end');
    await a.walk([4, 0, 0], plus(onWall(end, 0.5, 0), end.out, -4), { crouched: true });
  });

  made('a city of hundreds of rooms by repeating a row', async (a) => {
    const r = await room(a, [-5, -5], [5, 5]);
    // A row of three, and rows of what there is then, across and along in turn: each is one step.
    for (let n = 3, along = false; n <= 243; n *= 3, along = !along) {
      const all = Object.keys(await a.rooms());
      const { min, max } = await roomsBox(a);
      const [wide1, deep] = [max[0] - min[0], max[1] - min[1]];
      await above(a, [min[0] + wide1 * (along ? 0.9 : 1.5), min[1] + deep * (along ? 1.5 : 0.5), 0], 1.3 * Math.max(deep * (along ? 3 : 1), wide1 * (along ? 2.4 : 3) * 0.8));
      await a.nothing();
      if (all.length === 1) await a.pickRooms(r);
      else {
        await a.key('b');
        await a.drag([min[0] - 4, min[1] - 4, 0], [max[0] + 4, max[1] + 4, 0]);
        await expect.poll(async () => (await a.now())!.rooms.length, { timeout: 15_000 }).toBe(all.length);
      }
      await a.win.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
      await a.menu([0, 0, 0], 'interior.row');
      if (along) {
        // The row begins across, and the dot on its second place takes it round.
        const mid: P3 = [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, 0];
        await a.drag(plus(mid, E, wide1), plus(mid, N, deep));
      }
      await a.step(`a row that makes ${n}`, () => a.win.locator('.interior-tool').getByText(TEXT.interior.contents.apply, { exact: true }).click());
      expect(Object.keys(await a.rooms())).toHaveLength(n);
    }
    const { min, max } = await roomsBox(a);
    expect([(max[0] - min[0]) / 10, (max[1] - min[1]) / 10].map(Math.round), 'as wide as 27 rooms and as deep as 9').toEqual([27, 9]);
    await proved(a, 'wild-city', { problems: [ALONE] });
    // One changed, and the others with it.
    const before = await a.wall(await newest(a), N);
    await a.nothing();
    const g = await a.wall(r, N);
    await a.look(middle(g), toward(N), 40);
    await a.click(onWall(g, 0.3, 0.4));
    expect(await a.pull(onWall(g, 0.3, 0.4), times(N, 5))).toContain(AS.wall);
    expect(middle(await a.wall(await newest(a), N))[1] - middle(before)[1]).toBeGreaterThan(3);
  });

  made('a small thing built to look large, scaled with what is in it', async (a) => {
    const r = await room(a, [-10, -10], [10, 10]);
    await a.nothing();
    await a.kind('furnish', 'shape', 'box');
    await a.look([0, 0, 2], [0.4, -1, 0.9], 40);
    await a.hover([3, 2, 0]);
    await a.step('a box on the floor', () => a.click([3, 2, 0]));
    await a.nothing();
    const size = async (): Promise<number> => {
      const p = (await a.saved()).parts.find((x) => x.type === T.Mesh)!;
      const xs = p.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[0]!)));
      return Math.max(...xs) - Math.min(...xs);
    };
    const was = await size();
    await a.job('layout');
    await a.pickRooms(r);
    await a.step('people nowhere', () => a.press('what', CARD.people.nowhere));
    await a.step('half as large', () => a.press('what', TEXT.interior.room.half));
    expect(await size()).toBeCloseTo(was / 2, 2);
    expect(wide(await a.wall(r, N))).toBeLessThan(11);
    await proved(a, 'wild-scaled', { parts: [T.Mesh] });
  });
});

/** Lets stairs down from a ledge whose open edge faces `out`, seen along that edge so that down on the screen is down in the ship. */
async function stairsDown(a: InteriorApp, of: string, out: P3): Promise<void> {
  const { seen } = await a.record(of);
  if (seen.kind !== 'pieces') throw new Error(`${of} has no pieces`);
  const names = seen.pieces.filter((p) => p.floor.z > 1).flatMap((p) => p.outline.map((_, i) => `${p.id}.${i}/floor`));
  const edges = (await Promise.all(names.map((n) => a.thingOr(of, n)))).filter((g) => g !== null);
  // Its open edge is the one that the room lies before: the farthest from the wall behind it.
  const edge = edges.filter((g) => g.held === 'edge' && dot(g.out, out) > 0.9).sort((p, q) => dot(middle(p), out) - dot(middle(q), out))[0];
  if (!edge) throw new Error(`${of} has no ledge that is open toward ${out.join(', ')}`);
  const at = middle(edge);
  await a.look(plus(at, UP, -4), plus(plus(cross(UP, out), out, 0.35), UP, 0.5), 50);
  expect(await a.pull(at, times(DOWN, 5))).toContain(AS.stairs);
}
/** Up the first stairs there are, from their foot to their head. */
async function upStairs(a: InteriorApp): Promise<void> {
  const l = Object.values(await a.links()).find((x) => x.kind === 'stairs')!;
  const rooms = await a.rooms();
  const ends = l.ends.map((e): P3 => ('room' in e ? [...api.applyPoint(rooms[e.room]!.frame, place(e.at))] as unknown as P3 : place(e.at))).sort((p, q) => p[2] - q[2]);
  const [foot, head] = [ends[0]!, ends.at(-1)!];
  const way = unit([head[0] - foot[0], head[1] - foot[1], 0]);
  await a.walk(plus(foot, way, -2), plus(head, way, 2));
}

// ------------------------------------------------------------------ the others

group('rooms 1: floors', (made) => {
  /** A floor that drops `ft` toward the starboard side, from the edge of its wall there. */
  async function sloped(a: InteriorApp, r: string, ft: number): Promise<void> {
    const w = await a.wall(r, E);
    const at = onWall(w, 0.5, 0);
    await a.look(plus(at, UP, -ft / 2), plus(S, UP, 0.35), 40);
    expect(await a.pull(at, times(DOWN, ft))).toContain(AS.slope);
  }
  /** A level landing `ft` deep where the slope meets the wall toward `way`. */
  async function landing(a: InteriorApp, r: string, way: P3, ft: number): Promise<void> {
    const at = onWall(await a.wall(r, way), 0.5, 0);
    await a.look(at, plus(S, UP, 0.8), 50);
    expect(await a.pull(at, times(way, -ft))).toContain(AS.slope);
  }
  const heights = async (a: InteriorApp, r: string): Promise<readonly number[]> => {
    const { seen } = await a.record(r);
    return seen.kind === 'pieces' ? seen.pieces.filter((p) => p.floor.x === 0 && p.floor.y === 0).map((p) => p.floor.z).sort((x, y) => x - y) : [];
  };

  made('a sloped floor with two landings', async (a) => {
    const r = await room(a, [-22, -8], [22, 8]);
    await sloped(a, r, 5);
    await landing(a, r, W, 8);
    await landing(a, r, E, 8);
    const { seen } = await a.record(r);
    expect(seen.kind === 'pieces' && seen.pieces).toHaveLength(3);
    const [low, high] = await heights(a, r);
    expect([same(high!, 0), same(low!, -5)]).toEqual([true, true]);
    await proved(a, 'slope-and-landings', { problems: [ALONE] });
    await a.walk([-18, 0, 0], [18, 0, low!]);
  });

  made('a balcony over a hall from an upper room, with stairs', async (a) => {
    const hall = await room(a, [-20, -20], [20, 20]);
    await raise(a, hall, 18);
    const upper = await room(a, [30, -10], [50, 10]);
    await a.look([30, 0, 6], S, 60);
    await a.carry([40, 0, 0], times(UP, 12), { axis: 'z' });
    // By its floor to the hall's wall, where it catches.
    const floor = await a.thing(upper, 'p1.floor');
    const gone = onWall(await a.wall(hall, E))[0] - onWall(await a.wall(upper, W))[0];
    await a.look(plus(floor.at, [gone / 2, 0, 0]), [0.1, -0.6, 1], 60);
    expect(await a.pull(floor.at, [gone, 0, 0])).toContain(AS.move);
    const shared = await a.wall(upper, W);
    await a.kind('layout', 'opening', 'gap');
    await a.look(middle(shared), toward(W), 40);
    await a.hover(onWall(shared, 0.5, 0.4));
    await a.step('a gap in the wall', () => a.click(onWall(shared, 0.5, 0.4)));
    await a.nothing();
    const link = Object.keys(await a.links())[0]!;
    const sill = await a.thing(upper, `${link}.bottom`);
    expect([sill.held, dot(sill.out, W) > 0.9]).toEqual(['sill', true]);
    await a.look(plus(middle(sill), W, 4), [1, -0.5, 0.8], 40);
    expect(await a.pull(plus(middle(sill), sill.out, -0.1), times(sill.out, 8))).toContain(AS.balcony);
    await stairsDown(a, hall, W);
    await proved(a, 'balcony', { problems: [ALONE], joints: ['stairs'] });
    await upStairs(a);
    await a.walk(plus(middle(sill), sill.out, 5), (await a.thing(upper, 'p1.floor')).at);
  });

  made('tiers with a stage and an aisle', async (a) => {
    const r = await room(a, [-30, -20], [30, 20]);
    await raise(a, r, 10);
    await sloped(a, r, 7);
    await landing(a, r, E, 16);
    // The slope is picked by a click, and its card makes tiers of it.
    const { seen } = await a.record(r);
    const slope = (seen.kind === 'pieces' ? seen.pieces : []).find((p) => p.floor.x !== 0 || p.floor.y !== 0)!;
    const on = await a.thing(r, `${slope.id}.floor`);
    await a.look(on.at, plus(S, UP, 1.2), 70);
    await a.click(on.at);
    await a.card('what');
    await a.step('made into tiers', () => a.win.locator('.card-row[data-row="what"] button[data-as="tiers"]').click());
    const levels = await heights(a, r);
    expect(levels.length).toBeGreaterThan(5);
    expect(Math.max(...levels.slice(1).map((z, i) => z - levels[i]!))).toBeLessThanOrEqual(1.5 + 1e-6);

    // The aisle: stairs over the tiers, from the floor before the stage to the last one.
    const low = levels[0]!;
    const [foot, head]: P3[] = [[16, -14, low], [-26, -14, 0]];
    const both = (): Promise<void> => a.look([-6, -14, low / 2], [0.2, -0.6, 1], 80);
    await between(a, 'stairs', { at: foot!, look: both }, { at: head!, look: both });

    // The stage: the low end's wall pulled in where it was taken low down, three feet over the floor, which is a raised floor.
    // A click takes the wall whole, and the dot at one end of it makes a stretch of nearly all of it.
    const back = await a.wall(r, E);
    await a.look(onWall(back), toward(E), 70);
    await a.click(onWall(back, 0.7, 0.6));
    await a.drag(onWall(back, 0, 0.5), onWall(back, 0.05, 0.5));
    const front = onWall(back, 0.5, 3 / 25);
    await a.look(front, toward(E, 0.9), 70);
    expect(await a.pull(front, times(E, -10))).toContain(AS.raised);
    await proved(a, 'tiers', { problems: [ALONE], joints: ['stairs'] });
    await upStairs(a);
  });
});

group('rooms 2: hallways', (made) => {
  made('a cross and a T with rooms at their ends, both sides alike', async (a) => {
    const r = await room(a, [-10, -10], [10, 10]);
    // From so far off Move's own arrows lie over the wall.
    await a.win.locator('button[data-tool="select"]:visible').first().click();
    expect(await pullWall(a, r, N, 80)).toContain(AS.hallway);
    const main = await newest(a);
    await a.nothing();
    await a.win.locator('[data-group="symmetry"] [data-toggle="symmetry"]').click();
    // A cross in its middle, and a T where it ends: arms out of its side, made on the other as well.
    let across = 0;
    for (const t of [0.45, 0.95]) {
      const had = Object.keys(await a.rooms());
      const side = await a.wall(main, E);
      const [y0, y1] = side.lines[0]!.map((p) => p[1]).sort((p, q) => p - q) as [number, number];
      const at: P3 = [middle(side)[0], y0 + (y1 - y0) * t, middle(side)[2]];
      await a.look(plus(at, E, 16), toward(E), 60);
      expect(await a.pull(at, times(E, 34))).toContain(AS.hallway);
      const arms = Object.keys(await a.rooms()).filter((k) => !had.includes(k));
      expect(arms, 'one on each side').toHaveLength(2);
      const ends = await Promise.all(arms.map((k) => a.thing(k, 'end')));
      const arm = ends.find((g) => middle(g)[0] > 0)!;
      across = middle(arm)[1];
      expect(ends.map((g) => middle(g)[0]).reduce((p, q) => p + q)).toBeCloseTo(0, 2);
      // The upright edge beside its end, pulled aside: a room.
      const [p, q] = [onWall(arm, 0, 0.5), onWall(arm, 1, 0.5)].sort((u, v) => v[1] - u[1]) as [P3, P3];
      await a.look(p, toward(E), 40);
      expect(await a.pull(p, times(unit(plus(p, q, -1)), 9))).toContain(AS.room);
    }
    expect(Object.keys(await a.rooms())).toHaveLength(2 + 4 + 4);
    expect((await a.joints()).filter((j) => !j.startsWith('opening '))).toEqual([]);
    await proved(a, 'cross-and-t');
    await a.walk([0, 4, 0], [0, 80, 0]);
    const far1 = Object.values(await a.rooms()).map((x) => place(x.frame)).filter((p) => p[1] > 60).sort((p, q) => q[0] - p[0])[0]!;
    await a.walk([0, across, 0], [far1[0] - 6, across, 0]);
  });

  made('a hallway with open bays', async (a) => {
    const h = await hallway(a, [-40, 0], [40, 0]);
    for (const t of [0.2, 0.5, 0.8]) expect(await pullWall(a, h, N, 5, { t })).toContain(AS.bay);
    await proved(a, 'bays', { problems: [ALONE] });
    const g = await a.wall(h, S);
    const at = onWall(g, 0.5, 0);
    await a.walk(plus(at, N, 2), plus(at, N, wide(await a.thing(h, 'end')) + 2.5));
  });

  made('a hallway pulled on until it meets a room', async (a) => {
    const one = await room(a, [-10, -10], [10, 10]);
    const two = await room(a, [50, -10], [70, 10]);
    const said = await pullWall(a, one, E, 41);
    const name = (await a.record(two)).name;
    expect(said).toContain(TEXT.interior.hands.joins(name));
    expect(Object.values(await a.links())).toHaveLength(2);
    await proved(a, 'joined');
    await a.walk([0, 0, 0], [60, 0, 0]);
  });

  made('a ring with a shop repeated round it', async (a) => {
    const r = await room(a, [-120, -10], [120, 10]);
    expect(await closed(a, r, 'up')).toContain(AS.closed);
    const ring = place((await a.record(r)).frame);
    const side = await a.wall(r, N);
    const on = await a.thing(r, 'l1');
    // Four feet over the floor there, wherever up is.
    const over = plus(on.at, on.up, 4);
    const low: P3 = [over[0], middle(side)[1], over[2]];
    await a.look(low, toward(N), 50);
    expect(await a.pull(low, times(N, 14))).toContain(AS.hallway);
    await a.card('what');
    await a.win.locator('.card-row[data-row="what"] button[data-as="room"]').click();
    await a.settled();
    const shop = await newest(a);
    const foot = await a.thing(shop, 'p1.floor');
    await a.nothing();
    await a.pickRooms(shop);
    // From behind it: from before it the ring's own wall is in the way.
    await a.look(foot.at, [0.2, 0.9, 1], 50);
    await a.menu(foot.at, 'interior.ring');
    const copies = await a.making('shops all round', () => a.win.locator('.interior-tool').getByText(TEXT.interior.contents.apply, { exact: true }).click());
    expect(copies).toHaveLength(5);
    // Each as far from the ring's middle as the first, and open to the ring as the first is.
    const off = async (k: string): Promise<number> => ((p: P3) => Math.hypot(p[0] - ring[0], p[2] - ring[2]))(place((await a.record(k)).frame));
    const first = await off(shop);
    for (const k of copies) expect(same(await off(k), first), `${k} stands on the ring`).toBe(true);
    expect(Object.values(await a.links())).toHaveLength(6);
    await proved(a, 'ring-of-shops', { problems: [ALONE, UNLIT] });
    // From the ring's floor before it.
    const before = plus(foot.at, N, middle(await a.thing(r, 'l1'))[1] - foot.at[1]);
    await a.walk(before, foot.at, { up: foot.up });
  });
});

group('rooms 3: shapes, the hull and groups', (made) => {
  made('a wall shaped in edit mode', async (a) => {
    const r = await room(a, [-14, -14], [14, 14]);
    const g = await a.wall(r, N);
    const at = onWall(g, 0.5, 0.5);
    await a.look(at, toward(N), 60);
    await a.key('Tab');
    await expect.poll(() => a.win.evaluate(() => window.drydockTest!.body() !== null), { timeout: 10_000 }).toBe(true);
    await a.key('3');
    await a.click(at);
    await expect.poll(() => a.win.evaluate(() => window.drydockTest!.body()!.picked.ids.length), { timeout: 5_000 }).toBe(1);
    await a.carry(at, times(N, 6), { axis: 'y' });
    // Its upper line alone, so that the wall leans.
    await a.key('2');
    const line = await a.win.evaluate(() => {
      const b = window.drydockTest!.body()!;
      const p = new Map(b.points.map((x) => [x.id, x.at]));
      const mids = b.lines.map((l) => l.ends.map((e) => p.get(e)!)).map(([u, v]) => u!.map((x, i) => (x + v![i]!) / 2) as [number, number, number]);
      return mids.sort((u, v) => v[1] + v[2] - u[1] - u[2])[0]!;
    });
    // Move's arrows stand before its middle.
    line[0] += 6;
    await a.click(line);
    await a.carry(line, times(N, 4), { axis: 'y' });
    await a.key('Tab');
    const { seen, name, light } = await a.record(r);
    expect([seen.kind, name.length > 0, light.length]).toEqual(['body', true, 1]);
    const ys = seen.kind === 'body' ? seen.body.points.filter((p) => p.at[1] > 0).map((p) => [Math.round(p.at[2]), p.at[1]] as const) : [];
    const out = (z: number): number => Math.max(...ys.filter(([at]) => at === z).map(([, y]) => y));
    expect(out(8) - out(0), 'the wall leans').toBeCloseTo(4, 1);
    await proved(a, 'shaped-wall', { problems: [ALONE] });
    await a.walk([0, -8, 0], [0, 16, 0]);
  });

  made('a hangar open to space in its floor', async (a) => {
    await hull(a, 'box', 11);
    const r = await room(a, [-24, -24], [24, 24]);
    // High enough for a ship to be lifted over a barrier at the rim.
    expect(await raise(a, r, 12)).toContain(AS.height);
    await a.nothing();
    await a.kind('layout', 'wayIn', 'open');
    await above(a, [0, 0, 0], 70);
    await a.hover([0, 0, 0]);
    await a.step('open to space', () => a.click([0, 0, 0]));
    await a.nothing();
    const [link, l] = Object.entries(await a.links())[0]!;
    expect([l.kind, l.ends.some((e) => 'outside' in e)]).toEqual(['opening', true]);
    for (const side of ['top', 'bottom', 'left', 'right'] as const) {
      const rim = await a.thing(r, `${link}.${side}`);
      // A little aside, as Move's arrows stand over its middle.
      const [u, v] = rim.lines[0]!;
      const at = plus(u!, plus(v!, u!, -1), 0.2);
      const others = await a.thing(r, `${link}.${({ top: 'bottom', bottom: 'top', left: 'right', right: 'left' } as const)[side]}`);
      const out = unit(plus(middle(rim), middle(others), -1));
      await a.look(at, [0.1, -0.3, 1], 40);
      expect(await a.pull(at, times(out, 6))).toContain(AS.opening);
    }
    // Its rim holds nobody by itself: who walks on over the edge falls out, and a ship comes in.
    const rimmed = async (): Promise<boolean> => (await a.links())[link]!.parts.some((p) => p.key === 'rim' && p.part !== null);
    const comesIn = async (): Promise<unknown> => {
      const f = await a.fits(r, [8, 14, 6]);
      return { joins: f.game.joins, rests: f.game.rests, clear: f.hull.clear };
    };
    const IN = { joins: true, rests: true, clear: true };
    expect(await rimmed()).toBe(false);
    expect(await comesIn(), 'open').toEqual(IN);
    await a.walk([-20, 0, 0], [20, 0, 0], { there: (w) => w.at[2] < -12 });

    // With the Rim Barrier on they are held there, and a ship comes in over it.
    await a.pickRooms(r);
    const row = await a.card('joined');
    await row.locator('.joint-head').first().click();
    await a.step('a barrier at the rim', () => row.getByText(TEXT.interior.links.rimBarrier, { exact: true }).first().click());
    expect(await rimmed()).toBe(true);
    expect(await comesIn(), 'held').toEqual(IN);
    await a.held([-20, 0, 0], [20, 0, 0], 12);
    // Beside the opening one walks from side to side.
    await a.walk([-20, -20, 0], [20, -20, 0]);
    await proved(a, 'hangar', { problems: [ALONE], parts: [T.Hull], joints: ['opening'], skip: [r] });
  });

  made('a skylight that keeps to a hull that is reshaped', async (a) => {
    const { max } = await hull(a, 'box', 9);
    const r = await room(a, [-12, -12], [12, 12]);
    await a.nothing();
    const ceiling = await a.thing(r, 'p1.ceiling');
    const at: P3 = [0, 0, ceiling.at[2]];
    await a.kind('layout', 'window', 'wall');
    await a.look(at, [0.2, -0.3, -1], 50);
    await a.hover(at);
    await a.step('a window in the ceiling', () => a.click(at));
    await a.nothing();
    await a.pickRooms(r);
    const row = await a.card('joined');
    await row.locator('.joint-head').first().click();
    await a.step('wider at the hull', () => row.getByText(CARD.joined.flares, { exact: true }).first().click());
    const [key, was] = Object.entries(await a.links())[0]!;
    expect([was.kind, was.extra?.outer !== undefined]).toEqual(['window', true]);
    // The top of the glass, in the ship.
    const top = async (): Promise<number> => {
      const l = (await a.links())[key]!;
      const parts = new Set([l.part, ...l.parts.map((p) => p.part)]);
      return Math.max(...(await a.saved()).parts.filter((p) => parts.has(p.id)).flatMap((p) => p.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[2]!)))));
    };
    expect(same(await top(), max[2], 0.3), 'it reaches the skin').toBe(true);

    // The hull's top goes up, and the skylight with it, in that one step.
    await a.nothing();
    await a.win.locator('#tabs button[data-id="model"]').click();
    await a.look([0, 0, max[2]], [0.3, -1, 0.9], max[2] * 3);
    const beside: P3 = [max[0] * 0.8, max[1] * 0.8, max[2]];
    await a.click(beside);
    await a.key('Tab');
    await a.key('3');
    await a.click(beside);
    await a.carry(beside, times(UP, 5), { axis: 'z' });
    await a.key('Tab');
    await a.tab(TEXT.interior.tab);
    await expect.poll(async () => (await a.now()) !== null, { timeout: 10_000 }).toBe(true);
    expect((await a.links())[key]!.gap).toBeNull();
    const higher = api.designExtents(await a.saved()).model!.max[2];
    expect(higher).toBeGreaterThan(max[2] + 3);
    expect(same(await top(), higher, 0.3), 'it goes with the skin').toBe(true);
    await proved(a, 'skylight', { problems: [ALONE], parts: [T.Hull, T.Window], joints: ['window'] });
  });

  made('a group of rooms tilted', async (a) => {
    const one = await room(a, [-10, -10], [10, 10]);
    expect(await pullWall(a, one, E, 24)).toContain(AS.hallway);
    const way = await newest(a);
    const end = await a.thing(way, 'end');
    const post = onWall(end, 1, 0.5);
    await a.look(post, toward(E), 40);
    await a.pull(post, times(unit(plus(post, onWall(end, 0, 0.5), -1)), 8));
    const all = Object.keys(await a.rooms());
    expect(all).toHaveLength(3);
    await a.nothing();
    await a.pickRooms(...all);
    await a.look([20, 0, 0], S, 90);
    await a.hover([20, 0, 20]);
    await a.key('Control+g');
    // The name that is offered is taken as it is. A group is no part and no room, so what is drawn stays the same.
    await a.unseen('the group', () => a.key('Enter'));
    const line = a.win.locator('.sol-root .sol-row:not([data-room-id])').first();
    await expect.poll(() => line.isVisible(), { timeout: 10_000 }).toBe(true);
    await a.nothing();
    await line.click();
    await expect.poll(async () => (await a.now())!.rooms.length, { timeout: 5_000 }).toBe(3);
    const before = await a.rooms();
    await a.look([20, 0, 0], S, 100);
    await a.turn([20, 0, 0], 'y', 30);
    const now = await a.rooms();
    for (const k of all) expect(Math.acos(Math.min(1, dot([now[k]!.frame[2]!, now[k]!.frame[6]!, now[k]!.frame[10]!], [before[k]!.frame[2]!, before[k]!.frame[6]!, before[k]!.frame[10]!]))) * (180 / Math.PI)).toBeCloseTo(30, 2);
    await proved(a, 'tilted-group', { problems: [UNLIT] });
    const [from, to] = [await a.thing(one, 'p1.floor'), await a.thing(way, 'l1')];
    // Straight through the middle of the opening.
    await a.walk([from.at[0], to.at[1], from.at[2]], to.at, { up: from.up });
  });
});

// ------------------------------------------------------------------ ships from before

describe('from before', () => {
  const samples = ['Lancer.SoH', 'Aether Starfinder (Bulked).SoH', ...COMMUNITY_SAMPLES].map((name) => ({ name, path: () => sampleFile(name) }));
  const own = ['Spacecraft/Scout.SoH', 'Spacecraft/Atlantis.SoH'].map((name) => ({ name: name.split('/')[1]!, path: () => fixtureFile(name) }));
  for (const { name, path } of [...samples, ...own]) {
    it(`${name} opens, and saved without a change it is the same ship`, async () => {
      const dir = mkdtempSync(join(tmpdir(), 'drydock-before-'));
      const file = join(dir, name);
      copyFileSync(need(path(), name), file);
      const before = readFileSync(file);
      utimesSync(file, new Date(2020, 0, 1), new Date(2020, 0, 1));
      const old = statSync(file).mtimeMs;
      let a: InteriorApp | null = null;
      try {
        a = await InteriorApp.start(file);
        await expect.poll(async () => (await a!.ask<'rooms'>({ kind: 'rooms' }))?.ok ?? false, { timeout: 60_000 }).toBe(true);
        await a.shot(`before-${name.replace(/\W+/g, '-')}`);
        await a.key('Control+s');
        await expect.poll(() => statSync(file).mtimeMs !== old, { timeout: 60_000 }).toBe(true);
        await a.win.waitForTimeout(1_000);
        const after = readFileSync(file);
        // Every save packs and signs a ship anew, and writes down the hull volume that it measured, which stands before the parts (`pre`).
        const was = api.loadDesign(new Uint8Array(before));
        const is = api.loadDesign(new Uint8Array(after));
        const holds = (d: api.Design): Buffer => Buffer.from(api.saveDesign({ ...d, pre: was.pre }, 1));
        expect.soft(holds(is).equals(holds(was)), 'the ship in it is the same').toBe(true);
        expect.soft(a.complaints.join('\n')).toBe('');
      } finally {
        await a?.close();
        await rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      }
    }, 240_000);
  }
});
