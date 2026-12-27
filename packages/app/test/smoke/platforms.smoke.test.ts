// SPDX-License-Identifier: MIT
// A hull part's inside made a room at one click, and platforms with a gravity of their own in it, by hand in the built app: a round pod before a body, with a crystal in the way.
// As in rooms-by-hand.smoke.test.ts no number is typed, and what the hooks and the core are asked says only where to look, where to aim and what came of it.
// Pictures go to $INTERIOR_SHOTS. Needs dist/ built first.
import { mkdtempSync, writeFileSync } from 'node:fs';
import { rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../src/shared/text';
import { InteriorApp, far, plus, type P3 } from './interior-app';

/** The pod: its middle, and how far its hull is from there. */
const POD: P3 = [0, 46, 40];
const ROUND_FT = 25;
/** The pod's hull toward the stern, where the hallway starts. */
const BACK_FT = POD[1] - ROUND_FT;
const CRYSTAL: P3 = [0, 100, 40];
/** Where a floor of the whole pod is pointed at. */
const LOW: P3 = [POD[0], POD[1], POD[2] - 14];
/** Where the fire control stands, on the body's deck. */
const GUN: P3 = [0, -60, 61.5];
const T = api.PART_TYPES;

/** A body along the ship whose bow is at `bow`, a round pod before it, a crystal before that, and a fire control on the body. */
const ship = (bow: number): Uint8Array => {
  const { design } = api.applyEdits(api.newDesign('spacecraft', 'Pod'), [
    api.addPartOfType('Hull', { faces: api.box([-30, -90, 20], [30, bow, 60]) }),
    api.addPartOfType('Hull', { faces: api.sphere([...POD], ROUND_FT, 24, 12) }),
    api.addPartOfType('Hull', { faces: api.box([-5, 95, 33], [5, 105, 47]) }),
    api.addPartOfType('StationFireControl', { at: [...GUN], facing: [0, 1, 0], size: [2, 2], up: [0, 0, 1] }),
  ]);
  return api.saveDesign(design);
};
/** The hull parts of `ship` in the order they were made: body, pod, crystal. */
const hulls = (d: api.Design): readonly number[] => d.parts.filter((p) => p.type === T.Hull).map((p) => p.id);
const place = (r: api.RoomRecord): P3 => [r.frame[3]!, r.frame[7]!, r.frame[11]!];

describe('a hull part made a room, and platforms in it', () => {
  let app: InteriorApp | null = null;
  const dirs: string[] = [];
  afterEach(async () => {
    await app?.close();
    app = null;
    for (const d of dirs.splice(0)) await rm(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  });
  const start = async (bow: number): Promise<{ readonly a: InteriorApp; readonly d: api.Design; readonly dir: string }> => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-pod-'));
    dirs.push(dir);
    const file = join(dir, 'Pod.SoH');
    const bytes = ship(bow);
    writeFileSync(file, bytes);
    return { a: (app = await InteriorApp.start(file)), d: api.loadDesign(bytes), dir };
  };

  /** The pod made a room: the crystal lies before it, the key goes on to the pod, and one click makes it. */
  async function podRoom(a: InteriorApp, d: api.Design): Promise<string> {
    const [, pod] = hulls(d);
    await a.look(POD, [0.2, 1, 0.1], 120);
    await a.kind('layout', 'room', 'model');
    const at = await a.hover(CRYSTAL);
    await a.shot('pod-0-crystal');
    const first = await a.line();
    expect(first, 'the thing in front is named').not.toBe('');
    await a.key('t');
    await expect.poll(() => a.line(), { timeout: 5_000 }).not.toBe(first);
    const [room] = await a.making('the pod made a room', () => a.win.mouse.click(at[0], at[1]));
    await a.nothing();
    const r = await a.record(room!);
    expect(r.seen).toMatchObject({ kind: 'hull', ids: [pod] });
    expect(r.walked).toMatchObject({ kind: 'filled', of: [pod] });
    expect(r.gravity.map((g) => g.mode), 'it floats').toEqual(['none']);
    return room!;
  }
  /** A hallway out of the pod's back, and its mouth pulled in as a platform; answers both. */
  async function hallAndPlatform(a: InteriorApp, room: string): Promise<{ readonly hall: string; readonly deck: string; readonly floor: number }> {
    const back: P3 = [0, BACK_FT, POD[2] - 2];
    await a.look(back, [0.8, 1, 0.8], 90);
    const had = Object.keys(await a.rooms());
    await a.pull(back, [0, -30, 0]);
    const hall = Object.keys(await a.rooms()).find((k) => !had.includes(k))!;
    const h = await a.record(hall);
    expect(h.seen.kind).toBe('run');
    const floor = place(h)[2];
    expect(Math.abs(floor - back[2]), 'it starts at the height where the wall was taken').toBeLessThan(1.5);
    await a.shot('pod-2-hallway');

    const [link, joint] = Object.entries(await a.links())[0]!;
    expect(joint.ends.map((e) => ('room' in e ? e.room : null)).sort()).toEqual([hall, room].sort());
    const sill: P3 = [place(h)[0], place(h)[1], floor];
    await a.look(sill, [0.8, 1, 0.8], 60);
    await a.pull(sill, [0, 24, 0]);
    const deck = Object.keys(await a.rooms()).find((k) => ![...had, hall].includes(k))!;
    const p = await a.record(deck);
    expect(p.extra, 'a platform, which a jump leaves').toMatchObject({ platform: { gravity: 'jump-out' } });
    expect(p.surfaces, 'its floor alone is seen').toMatchObject({ walls: 'none', ceiling: 'none' });
    expect(Math.abs(place(p)[2] - floor), 'level with the floor behind it').toBeLessThan(0.05);
    expect((await a.record(room)).inside, 'it stands in the pod').toContain(deck);
    expect((await a.links())[link]!.ends.map((e) => ('room' in e ? e.room : null)).sort(), 'the hallway leads to it').toEqual([deck, hall].sort());
    return { hall, deck, floor };
  }
  /** Out of the hallway, along the platform and off its end: there they float on at the same height. */
  async function stepOff(a: InteriorApp, hall: string, deck: string, floor: number): Promise<void> {
    const [x] = place(await a.record(hall));
    const y = place(await a.record(deck))[1];
    const feet: P3 = [x, BACK_FT - 15, floor];
    await a.walk(feet, [x, y, floor]);
    await a.walk([x, y, floor], [x, POD[1] + 15, floor], { there: (w) => w.at[1] > POD[1] + 12 && Math.abs(w.at[2] - floor - 3) < 1.5 });
  }

  /** A Whole Floor in the pod, under its middle; answers it. */
  async function wholeFloor(a: InteriorApp): Promise<string> {
    await a.look(LOW, [1, 0.15, 0.02], 70);
    await a.tool('interior.wholeFloor');
    const at = await a.hover(LOW);
    const [ground] = await a.making('a whole floor', () => a.win.mouse.click(at[0], at[1]));
    await a.nothing();
    return ground!;
  }
  /** The fire control picked, and its firing point on the crystal, seen from the way `way`; answers how to ask where it fires from. */
  async function pickOnCrystal(a: InteriorApp, gun: number, way: P3): Promise<() => Promise<api.FiringPoint>> {
    await a.job('furnish');
    await a.look(GUN, [0.5, 1, 0.5], 40);
    await a.click(GUN);
    await a.shot('pod-5-fire-control');
    await a.win.getByRole('button', { name: TEXT.interior.firing.pick, exact: true }).click({ timeout: 10_000 });
    await a.look(CRYSTAL, way, 60);
    const fires = async (): Promise<api.FiringPoint> => (await a.ask<'firing'>({ kind: 'firing', part: gun })).found;
    expect((await fires()).atStation).toBe(true);
    await a.unseen('a firing point', () => a.click(CRYSTAL));
    await expect.poll(async () => (await fires()).atStation, { timeout: 10_000 }).toBe(false);
    return fires;
  }

  it('from the pod at one click past a crystal to a firing point on it, and back to the bytes of the start', async () => {
    const { a, d, dir } = await start(BACK_FT - 1);
    const [, , crystal] = hulls(d);
    const gun = d.parts.find((p) => p.type === T.StationFireControl)!.id;
    const began = await a.savedAs(join(dir, 'start.SoH'));

    const room = await podRoom(a, d);
    await a.shot('pod-1-room');
    const { hall, deck, floor } = await hallAndPlatform(a, room);
    await a.shot('pod-3-platform');

    // A Whole Floor under it, at the height that is pointed at: it reaches the hull all round.
    const g = await a.record(await wholeFloor(a));
    expect(g.extra).toMatchObject({ platform: { whole: true } });
    expect(Math.abs(place(g)[2] - LOW[2]), 'at the height pointed at').toBeLessThan(2);
    const wide = Math.sqrt(ROUND_FT ** 2 - (place(g)[2] - POD[2]) ** 2);
    const reach = g.seen.kind === 'pieces' ? g.seen.pieces[0]!.outline.map((c) => far(plus(place(g), [c.at[0], c.at[1], 0]), [POD[0], POD[1], place(g)[2]])) : [];
    expect(reach.length).toBeGreaterThan(5);
    expect(Math.min(...reach), 'it reaches the hull all round').toBeGreaterThan(wide - 1.5);
    await a.shot('pod-4-whole-floor');

    // The bay fires from the crystal, looked at from the side, where nothing lies behind it.
    const fires = await pickOnCrystal(a, gun, [1, 0, 0.1]);
    await expect.poll(async () => (await fires()).part, { timeout: 10_000 }).toBe(crystal);
    const from = await fires();
    expect(from).toMatchObject({ atStation: false, lost: false });
    expect(far(from.at, CRYSTAL), 'on the crystal').toBeLessThan(10);
    await a.shot('pod-6-firing-point');

    // Saved and read again it is all there.
    const kept = api.loadDesign(new Uint8Array(await a.savedAs(join(dir, 'kept.SoH'))));
    expect(kept.parts.filter((p) => p.type === T.Hull).length).toBe(3);
    await a.nothing();
    await a.job('layout');
    await stepOff(a, hall, deck, floor);
    await a.stands([place(g)[0], place(g)[1], place(g)[2]]);

    // Every step is one of undo, and the last of them leaves the ship that was opened.
    await a.takenBack();
    await a.steps('Control+z', 5, async () => (await fires()).atStation && Object.keys(await a.rooms()).length === 0);
    expect((await a.savedAs(join(dir, 'end.SoH'))).equals(began), 'the bytes of the start').toBe(true);
    expect(a.complaints.join('\n')).toBe('');
  }, 300_000);

  it('a firing point lands on the crystal that is clicked, not on a floor that is seen through it', async () => {
    const { a, d } = await start(BACK_FT - 1);
    const [, , crystal] = hulls(d);
    await podRoom(a, d);
    await wholeFloor(a);
    const fires = await pickOnCrystal(a, d.parts.find((p) => p.type === T.StationFireControl)!.id, [0.4, 1, 0.3]);
    expect((await fires()).part).toBe(crystal);
    expect(a.complaints.join('\n')).toBe('');
  }, 240_000);

  it('a body that reaches into the pod is solid there, and the hallway and the platform go through it', async () => {
    // Its bow stands 14 ft in the pod, round the hallway's mouth and half the platform.
    const { a, d } = await start(BACK_FT + 14);
    const room = await podRoom(a, d);
    const { hall, deck, floor } = await hallAndPlatform(a, room);
    await a.shot('pod-7-body-in-the-pod');
    await stepOff(a, hall, deck, floor);
    expect(a.complaints.join('\n')).toBe('');
  }, 240_000);
});
