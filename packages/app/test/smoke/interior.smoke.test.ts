// SPDX-License-Identifier: MIT
// The Interior tab in the built app, as its user goes: rooms placed and drawn, joined, dragged, taken back and saved. What
// each step must leave in the rooms record is read from the design itself. Needs dist/ built first.
import { copyFileSync, mkdtempSync, readFileSync, rmSync, existsSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { OperatorNow } from '../../src/shared/interior-protocol';
import { TEXT } from '../../src/shared/text';
import { legMiddle, runPoints } from '../../src/renderer/interior/corridor-run';
import { InteriorApp } from './interior-app';
import { textInside } from '../helpers/inside';

const FT = 3.280839895;
const at = (r: api.RoomRecord): number[] => [3, 7, 11].map((i) => r.frame[i]!);

describe('the Interior tab', () => {
  let app: InteriorApp | null = null;
  const dirs: string[] = [];
  const folder = (): string => (dirs.push(mkdtempSync(join(tmpdir(), 'drydock-rooms-'))), dirs.at(-1)!);
  afterEach(async () => {
    await app?.close();
    app = null;
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  });

  it('three rooms, a door, a corridor, a drag, back to nothing, forward again, saved and opened again', async () => {
    const file = join(folder(), 'Rooms.SoH');
    writeFileSync(file, api.saveDesign(api.newDesign('spacecraft', 'Rooms')));
    const a = (app = await InteriorApp.start(file));
    await a.shot('1-empty');
    await a.fromAbove();

    await a.tool('interior.block');
    await a.click([0, 0, 0]);
    await expect.poll(a.names, { timeout: 15_000 }).toHaveLength(1);
    await a.key('Escape');
    await a.rename('Bridge');
    await a.shot('2-bridge');

    // An outline with its far side bent out.
    await a.tool('interior.outline');
    for (const p of [[6.5617, -8.2021, 0], [22, -8.2021, 0], [22, 8.2021, 0], [6.5617, 8.2021, 0]] as const) await a.click(p);
    await a.key('Enter');
    await a.drag([22, 0, 0], [26, 0, 0]);
    await a.shot('3-outline');
    await a.key('Enter');
    await expect.poll(a.names, { timeout: 15_000 }).toHaveLength(2);
    await a.key('Escape');
    await a.rename('Mess');
    const seen = (await a.room('Mess')).seen;
    expect(seen.kind === 'pieces' && seen.pieces[0]!.outline.filter((c) => c.bulge).length).toBe(1);

    // A door between them, by a click on the floor beside their wall.
    await a.tool('interior.door');
    await a.click([7.5, 0, 0]);
    await expect.poll(a.joints, { timeout: 15_000 }).toEqual([expect.stringMatching(/^door (Mess-Bridge|Bridge-Mess)$/)]);
    await a.key('Escape');
    await a.shot('4-door');

    // A third room, and a corridor from door to door.
    await a.tool('interior.block');
    await a.click([0, -36, 0]);
    await expect.poll(a.names, { timeout: 15_000 }).toHaveLength(3);
    await a.key('Escape');
    await a.rename('Cabin');
    await a.tool('interior.corridor');
    await a.click([0, -7.7, 0]);
    await a.hover([0, -28.2, 0]);
    await a.shot('5-corridor-before');
    await a.click([0, -28.2, 0]);
    await expect.poll(a.names, { timeout: 15_000 }).toHaveLength(4);
    await a.key('Escape');
    await expect.poll(a.joints, { timeout: 10_000 }).toHaveLength(3);
    expect((await a.joints()).filter((j) => !/^(door|opening) [\w -]+$/.test(j))).toEqual([]);

    // A drag called off changes nothing; one let go of moves the room, and the corridor follows.
    await a.pick('Cabin');
    const was = at(await a.room('Cabin'));
    await a.drag([2, -38, 0], [2, -44, 0], false);
    await a.win.waitForTimeout(500);
    await a.shot('6-drag');
    await a.key('Escape');
    await a.win.mouse.up();
    expect(at(await a.room('Cabin'))).toEqual(was);
    await a.drag([2, -38, 0], [2, -44, 0]);
    await expect.poll(async () => at(await a.room('Cabin'))[1]! < was[1]! - 4, { timeout: 10_000 }).toBe(true);
    const run = (await a.room('Hallway 1')).seen;
    // Straight on, with no bend put in: every place it goes through is on the line it began on, its own x.
    if (run.kind !== 'run') throw new Error('the hallway is no run any more');
    const places = runPoints(run.run);
    expect(Math.max(...places.map((p) => Math.abs(p[1] - places[0]![1]))), JSON.stringify(places)).toBeLessThan(0.01);
    expect((await a.joints()).filter((j) => !/^(door|opening) [\w -]+$/.test(j)), 'still joined').toEqual([]);
    expect(await a.status(), 'nothing of the drag is left in the bar').toBe('');
    await a.shot('7-dragged');

    // Everything back to the empty design, and forward to here.
    const whole = (await a.now())!.record;
    await a.win.mouse.move(700, 700);
    const back = await a.steps('Control+z', 30, async () => (await a.names()).length === 0);
    for (let n = 0; n < back; n++) await a.key('Control+Shift+z');
    await expect.poll(a.names, { timeout: 15_000 }).toHaveLength(4);
    await expect.poll(async () => (await a.now())!.record, { timeout: 10_000 }).toEqual(whole);
    await a.shot('8-redone');

    // Saved, and opened by another app: the same rooms and joints.
    await a.key('Control+s');
    await expect.poll(() => textInside(file) !== null, { timeout: 15_000 }).toBe(true);
    const joints = await a.joints();
    await a.win.waitForTimeout(1500);
    expect(a.complaints.join('\n')).toBe('');
    await a.close();
    app = await InteriorApp.start(file);
    await expect.poll(app.names, { timeout: 15_000 }).toHaveLength(4);
    expect(await app.joints()).toEqual(joints);
    expect((await app.now())!.record!.rooms).toEqual(whole!.rooms);
    await app.shot('9-opened-again');
    expect(app.complaints.join('\n')).toBe('');
  }, 240_000);

  /** Two rooms of 10 by 10 m over each other, 4 m from floor to floor, in a file with its companion. */
  function twoFloors(): string {
    const file = join(folder(), 'Floors.SoH');
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Floors') as never);
    for (const [name, z] of [['Lower', 0], ['Upper', 4 * FT]] as const) {
      const frame = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, z, 0, 0, 0, 1] as unknown as api.Mat4;
      doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [10 * FT, 10 * FT, 3 * FT], frame }, { name, surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' }, light: 'Bright' })));
    }
    writeFileSync(file, api.saveDesign(doc.design as api.Design));
    writeFileSync(file.replace(/\.SoH$/, '.drydock.json'), api.writeCompanion(doc.companion));
    return file;
  }

  it('two floors: a station, stairs and a lift, saved and opened again', async () => {
    const file = twoFloors();
    const a = (app = await InteriorApp.start(file));
    await expect.poll(a.names, { timeout: 20_000 }).toHaveLength(2);
    const show = async (room: string): Promise<void> => {
      const z = (await a.room(room)).frame[11]!;
      const step = a.win.locator(`.rooms-list button[aria-label="${TEXT.interior.floors[room === 'Upper' ? 'up' : 'down']}"]`);
      await expect.poll(async () => {
        const { floor } = (await a.now())!;
        if (floor !== null && Math.abs(floor - z) < 0.5) return true;
        await step.click();
        return false;
      }, { timeout: 10_000 }).toBe(true);
      await a.win.waitForTimeout(400);
    };

    // A station on the lower floor.
    await show('Lower');
    await a.fromAbove(0);
    await a.pick('Lower');
    await a.job('furnish');
    const uses = await a.card('uses');
    await a.kind('furnish', 'workplace', 'station');
    await a.click([-8, 8, 0]);
    await expect.poll(() => uses.locator('.use-line').count(), { timeout: 15_000 }).toBe(1);
    await a.key('Escape');
    await a.shot('floors-2-station');

    // Stairs from floor to floor, the second foot clicked with the upper floor shown.
    await a.tool('interior.steps');
    await a.click([8, -10, 0]);
    await show('Upper');
    await a.hover([8, 6, 4 * FT]);
    await a.win.waitForTimeout(600);
    await a.shot('floors-3-stairs-before');
    await a.click([8, 6, 4 * FT]);
    await expect.poll(a.joints, { timeout: 15_000 }).toEqual([expect.stringMatching(/^stairs (Lower-Upper|Upper-Lower)$/)]);
    await a.key('Escape');

    // A lift: a stop by the wall on each floor, then Enter.
    await a.tool('interior.lift');
    await a.click([-14, -4, 4 * FT]);
    await show('Lower');
    await a.click([-14, -4, 0]);
    await a.shot('floors-4-lift-before');
    await a.key('Enter');
    await expect.poll(a.joints, { timeout: 15_000 }).toEqual([expect.stringMatching(/^lift \w+-\w+$/), expect.stringMatching(/^stairs \w+-\w+$/)]);
    await a.key('Escape');
    await a.shot('floors-5-lift');

    const whole = (await a.now())!.record!;
    await a.key('Control+s');
    await a.win.waitForTimeout(3000);
    expect(a.complaints.join('\n')).toBe('');
    await a.close();
    app = await InteriorApp.start(file);
    await expect.poll(app.names, { timeout: 20_000 }).toHaveLength(2);
    expect((await app.now())!.record).toEqual(whole);
    expect(app.complaints.join('\n')).toBe('');
  }, 240_000);

  /** The two floors with a station in Lower, which is shown from above and picked. */
  async function atWork() {
    const file = twoFloors();
    const doc = new api.DesignDocument(api.loadDesign(readFileSync(file)) as never, { companion: api.readCompanion(readFileSync(file.replace(/\.SoH$/, '.drydock.json'), 'utf8')).companion } as never);
    const key = Object.entries(doc.companion.rooms!.rooms).find(([, r]) => r.name === 'Lower')![0];
    doc.apply(api.commandOf(api.addUse(key, { kind: 'station', type: api.PART_TYPES.StationHelm, at: [1, 0, 0, -8, 0, 0, -1, 8, 0, 1, 0, 3.5, 0, 0, 0, 1] as unknown as api.Mat4 })));
    writeFileSync(file, api.saveDesign(doc.design as unknown as api.Design));
    writeFileSync(file.replace(/\.SoH$/, '.drydock.json'), api.writeCompanion(doc.companion));
    const a = (app = await InteriorApp.start(file));
    await expect.poll(a.names, { timeout: 20_000 }).toHaveLength(2);
    await a.win.locator('.room-row', { hasText: 'Lower' }).click();
    await a.fromAbove(0);
    await a.pick('Lower');
    const stations = async (): Promise<number> => (await a.ask<'uses'>({ kind: 'uses', room: key })).found.length;
    await expect.poll(stations, { timeout: 10_000 }).toBe(1);
    return { a, key, stations, view: () => a.win.locator('#view canvas').hover() };
  }

  it('Delete takes the picked station and leaves the room, and so does Remove in its line', async () => {
    const { a, stations, view } = await atWork();
    await a.job('furnish');
    const line = (await a.card('uses')).locator('.use-line').first();
    await line.getByText(TEXT.interior.uses.show, { exact: true }).click();
    await expect.poll(async () => (await a.now())!.rooms.length, { timeout: 5_000 }).toBe(0);
    await view();
    await a.key('Delete');
    await expect.poll(stations, { timeout: 10_000 }).toBe(0);
    expect(await a.names()).toHaveLength(2);
    await a.key('Control+z');
    await expect.poll(stations, { timeout: 10_000 }).toBe(1);
    await a.pick('Lower');
    await line.getByText('Remove', { exact: true }).click();
    await expect.poll(stations, { timeout: 10_000 }).toBe(0);
    expect(a.complaints.join('\n')).toBe('');
  }, 120_000);

  it('Ctrl+Z while drawing takes back the last corner, a drag of the drawing before it, and the step before once none is left', async () => {
    const { a, stations } = await atWork();
    await a.rename('Works');
    const renamed = async (): Promise<boolean> => (await a.names()).includes('Works');
    await a.tool('interior.outline');
    for (const p of [[-10, -10, 0], [-4, -10, 0], [-4, -4, 0]] as const) await a.click(p);
    await a.drag([-4, -4, 0], [-2, -2, 0]);
    for (let n = 1; n <= 4; n++) {
      await a.key('Control+z');
      await a.win.waitForTimeout(400);
      expect(await renamed(), `Ctrl+Z ${n}`).toBe(true);
      if (n === 1) await a.shot('hands-1-corner-back');
    }
    await a.key('Control+z');
    await expect.poll(renamed, { timeout: 10_000 }).toBe(false);
    expect([await stations(), (await a.now())!.tool]).toEqual([1, 'outline']);
    expect(a.complaints.join('\n')).toBe('');
  }, 120_000);

  it('the Select tool pulls no wall out of a room: a drag moves the view while a tool is open, and else picks the room and moves it whole', async () => {
    const { a, key } = await atWork();
    /** What Drydock made for the room and isn't as it made it anymore. */
    const pulled = async (): Promise<number> => (await a.ask<'room'>({ kind: 'room', room: key })).found.owned.filter((o) => o.state !== 'follows').length;
    const was = at(await a.room('Lower'));
    await a.win.locator('button[data-tool="select"]:visible').first().click();
    await a.tool('interior.block');
    const before = await a.px([0, 0, 0]);
    await a.drag([0, 0, 0], [6, 3, 0]);
    await a.win.waitForTimeout(800);
    expect([at(await a.room('Lower')), await pulled(), (await a.names()).length]).toEqual([was, 0, 2]);
    expect((await a.px([0, 0, 0]))[0] - before[0], 'the view went along').toBeGreaterThan(20);
    await a.key('Escape');
    await a.click([24, 0, 0]);
    await expect.poll(async () => (await a.now())!.rooms.length, { timeout: 5_000 }).toBe(0);
    await a.drag([2, 2, 0], [10, 2, 0]);
    await expect.poll(async () => at(await a.room('Lower'))[0]! - was[0]!, { timeout: 10_000 }).toBeGreaterThan(4);
    expect([await pulled(), (await a.now())!.rooms]).toEqual([0, [key]]);
    await a.shot('hands-2-dragged');
    expect(a.complaints.join('\n')).toBe('');
  }, 120_000);

  it('sizes typed one on the other both hold, a refused door size goes back, and a gravity choice holds when another room is picked', async () => {
    const file = join(folder(), 'Sizes.SoH');
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Sizes') as never);
    for (const [name, x] of [['Bridge', 0], ['Mess', 20.5]] as const) {
      const frame = [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4;
      doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [20, 20, 10], frame }, { name, surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' }, light: 'Bright' })));
    }
    writeFileSync(file, api.saveDesign(doc.design as unknown as api.Design));
    writeFileSync(file.replace(/\.SoH$/, '.drydock.json'), api.writeCompanion(doc.companion));
    const a = (app = await InteriorApp.start(file));
    await expect.poll(a.names, { timeout: 20_000 }).toHaveLength(2);
    await a.fromAbove();
    await a.tool('interior.door');
    await a.click([11.5, 0, 0]);
    await expect.poll(a.joints, { timeout: 15_000 }).toHaveLength(1);
    await a.key('Escape');

    // A door past what an outline can hold.
    await a.pick('Bridge');
    const links = await a.card('joined');
    await links.locator('.joint-head').first().click();
    const width = links.locator('.joint input[type=text]:visible').first();
    await expect.poll(() => width.inputValue(), { timeout: 10_000 }).not.toBe('');
    const was = await width.inputValue();
    const door = (await a.now())!.record!.links;
    await width.fill('99999999');
    await width.press('Enter');
    await expect.poll(a.status, { timeout: 10_000 }).not.toBe('');
    await expect.poll(() => width.inputValue(), { timeout: 5_000 }).toBe(was);
    expect((await a.now())!.record!.links).toEqual(door);

    // The far room's length typed twice before the panel has the first.
    await a.pick('Mess');
    const length = a.head().locator('input[type=text]').nth(2);
    await expect.poll(() => length.inputValue(), { timeout: 10_000 }).not.toBe('');
    await length.evaluate((i: HTMLInputElement) => {
      for (const v of ['7', '8']) {
        i.value = v;
        i.dispatchEvent(new Event('input', { bubbles: true }));
        i.dispatchEvent(new Event('change', { bubbles: true }));
      }
    });
    await expect.poll(() => length.inputValue(), { timeout: 10_000 }).toBe('8');
    await a.win.waitForTimeout(800);
    const key = (await a.now())!.rooms[0]!;
    expect((await a.ask<'room'>({ kind: 'room', room: key })).found.size[1]).toBeCloseTo(8 * FT, 2);

    // A choice of Down is one step at once: another room picked straight after leaves nothing behind.
    await (await a.card('down')).getByText(TEXT.interior.card.down.none, { exact: true }).first().click();
    await a.pick('Bridge');
    await expect.poll(async () => (await a.record(key)).gravity[0]?.mode, { timeout: 10_000 }).toBe('none');
    expect(a.complaints.join('\n')).toBe('');
  }, 120_000);

  it('a corridor bends no tighter than its width lets it: drawn, its end goes out as far as the bend needs, and pulled tighter it stays as it was', async () => {
    const file = join(folder(), 'Bend.SoH');
    writeFileSync(file, api.saveDesign(api.newDesign('spacecraft', 'Bend')));
    const a = (app = await InteriorApp.start(file));
    const t = TEXT.interior.corridor;
    await a.fromAbove(0);
    await a.tool('interior.corridor');
    await a.click([0, 0, 0]);
    await a.click([0, 16, 0]);
    await a.win.locator('.interior-tool').getByText(t.curved, { exact: true }).click();
    await a.hover([1.5, 18, 0]);
    await expect.poll(() => a.win.locator('#view, .view').first().innerText(), { timeout: 5_000 }).toContain(t.leastBend);
    await a.shot('bend-1-drawn');
    await a.click([1.5, 18, 0]);
    await a.key('Enter');
    await a.answer(0).catch(() => undefined);
    await expect.poll(a.names, { timeout: 15_000 }).toHaveLength(1);
    await a.key('Escape');
    const way = async (): Promise<{ run: api.Run; frame: api.Mat4; radius: number }> => {
      const r = Object.values((await a.now())!.record!.rooms)[0]!;
      const { run } = r.seen as Extract<api.Space, { kind: 'run' }>;
      const [p, q] = runPoints(run).slice(-2) as [api.Vec3, api.Vec3];
      const b = Math.abs(run.legs.at(-1)!.bulge ?? 0);
      return { run, frame: r.frame, radius: (Math.hypot(q[0] - p[0], q[1] - p[1]) * (1 + b * b)) / (4 * b) };
    };
    const drawn = await way();
    expect(drawn.run.legs).toHaveLength(2);
    expect(drawn.radius).toBeCloseTo(drawn.run.width / 2, 2);

    // Straightened by the white dot in its middle, then pulled far past what it can: the line says why, and let go there it stays as it was.
    const middle = async (): Promise<[number, number, number]> => {
      const { run, frame } = await way();
      return [...api.applyPoint(frame, legMiddle(run, 1))] as [number, number, number];
    };
    const m = await middle();
    const chord = runPoints(drawn.run).slice(-2).map((p) => api.applyPoint(drawn.frame, p)) as [api.Vec3, api.Vec3];
    const flat = [0, 1].map((k) => (chord[0][k]! + chord[1][k]!) / 2) as [number, number];
    const out = [m[0] - flat[0], m[1] - flat[1]] as const;
    await a.pick((await a.names())[0]!);
    await a.drag(m, [flat[0] + out[0] * 0.5, flat[1] + out[1] * 0.5, m[2]]);
    await expect.poll(async () => (await way()).radius, { timeout: 10_000 }).toBeGreaterThan(drawn.run.width / 2 + 0.3);
    const eased = await way();
    const k = 9 / Math.hypot(...out);
    await a.drag(await middle(), [flat[0] + out[0] * k, flat[1] + out[1] * k, m[2]], false);
    await expect.poll(() => a.win.locator('.hands-line.wrong').count(), { timeout: 5_000 }).toBe(1);
    await a.shot('bend-2-dragged');
    await a.win.mouse.up();
    await expect.poll(() => a.win.locator('.hands-line:visible').count(), { timeout: 5_000 }).toBe(0);
    expect((await way()).run).toEqual(eased.run);
    expect(a.complaints.join('\n')).toBe('');
  }, 120_000);

  it('an entrance marked on the hull and built with a ramp, taken back in one step', async () => {
    const file = join(folder(), 'Entrance.SoH');
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Entrance') as never);
    const frame = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4;
    doc.apply(api.commandOf(api.addPartOfType('Hull', { faces: api.box([-24, -34, -6], [24, 34, 16]) })));
    doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [40, 60, 3 * FT], frame }, { name: 'Hold', surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' }, light: 'Bright' })));
    writeFileSync(file, api.saveDesign(doc.design as unknown as api.Design));
    writeFileSync(file.replace(/\.SoH$/, '.drydock.json'), api.writeCompanion(doc.companion));
    const a = (app = await InteriorApp.start(file));
    await expect.poll(a.names, { timeout: 20_000 }).toEqual(['Hold']);
    await a.win.locator('#view canvas').hover();
    await a.key('Numpad3');
    await a.win.waitForTimeout(1200);

    await a.tool('interior.markEntrance');
    await a.hover([24, 0, 6]);
    await a.win.waitForTimeout(500);
    await a.shot('entrance-1-before');
    await a.click([24, 0, 6]);
    await expect.poll(a.joints, { timeout: 15_000 }).toHaveLength(1);
    const link = async (): Promise<api.RoomLink> => Object.values((await a.now())!.record!.links)[0]!;
    expect((await link()).planned).toBe(true);
    await a.key('Escape');
    const panel = a.win.locator('.room-card:visible, .joint-card:visible');
    await panel.getByText(TEXT.interior.entrance.build, { exact: true }).click();
    await expect.poll(async () => (await link()).planned, { timeout: 15_000 }).toBe(false);
    const built = await link();
    expect(built.gap).toBeNull();
    expect(built.parts.filter((p) => p.job === 'steps' && p.part !== null).length).toBeGreaterThan(0);
    await a.shot('entrance-2-built');
    await a.win.mouse.move(700, 300);
    await a.key('Control+z');
    await expect.poll(async () => (await link()).planned, { timeout: 15_000 }).toBe(true);
    expect(a.complaints.join('\n')).toBe('');
  }, 240_000);

  it('a platform of each kind in the middle of a room made from a hull part, while Show Game Parts is off', async () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Hold') as never);
    doc.apply(api.commandOf(api.addPartOfType('Hull', { faces: api.box([-40, -40, 0], [40, 40, 40]) })));
    doc.apply(api.commandOf(api.makeRoom({ inside: doc.design.parts[0]!.id }, { name: 'Hold', gravity: [{ mode: 'none', down: { kind: 'flat', dir: [0, 0, -1] }, middle: 'weightless', pieces: null }] })));
    const file = join(folder(), 'Hold.SoH');
    writeFileSync(file, api.saveDesign(doc.design as api.Design));
    writeFileSync(file.replace(/\.SoH$/, '.drydock.json'), api.writeCompanion(doc.companion));
    const a = (app = await InteriorApp.start(file));
    await expect.poll(a.names, { timeout: 20_000 }).toEqual(['Hold']);
    expect(await a.win.evaluate(async () => (await window.drydock.settings()).gameParts)).toBe(false);
    await a.look([0, 0, 20], [0.2, -0.5, 1], 110);

    /** The record of the platform that `run` makes: it stands in the room, halfway up. */
    const made = async (run: () => Promise<unknown>): Promise<api.RoomRecord> => {
      const [key, ...more] = await a.making('a platform', run);
      expect(more).toEqual([]);
      const r = await a.record(key!);
      expect(r.extra?.platform, await a.status()).toBeDefined();
      expect(r.frame[11]).toBeCloseTo(20, 0);
      await a.nothing();
      return r;
    };
    await a.tool('interior.platformBox');
    await a.hover([-25, -25, 20]);
    await a.shot('platform-1-before');
    // The key for the part behind goes on to the hull part round the room, and back.
    expect(await a.line()).toMatch(/^Hold\./);
    await a.key('t');
    await expect.poll(a.line.bind(a), { timeout: 5_000 }).not.toMatch(/^Hold\./);
    await a.key('t');
    await expect.poll(a.line.bind(a), { timeout: 5_000 }).toMatch(/^Hold\./);
    await made(() => a.drag([-25, -25, 20], [-8, -8, 20]));
    await a.tool('interior.platformCorners');
    for (const p of [[8, -25, 20], [25, -25, 20], [25, -8, 20]] as const) await a.click(p);
    await a.key('Enter');
    await made(() => a.key('Enter'));
    await a.shot('platform-2-two');
    await a.key('Control+z');
    await a.key('Control+z');
    await a.settled();
    await a.tool('interior.wholeFloor');
    await made(() => a.click([0, 0, 20]));
    await a.shot('platform-3-whole');
    expect(a.complaints.join('\n')).toBe('');
  }, 240_000);

  const samples = process.env.SOH_SAMPLES ?? fileURLToPath(new URL('../../../../resources', import.meta.url));
  it('rooms made by a newer Drydock: said over the list, and nothing about them is changed or asked', async () => {
    const file = twoFloors();
    const beside = file.replace(/\.SoH$/, '.drydock.json');
    const newer = JSON.parse(readFileSync(beside, 'utf8')) as { rooms: { v: number } };
    newer.rooms.v = 2;
    writeFileSync(beside, api.companionText(newer));
    const a = (app = await InteriorApp.start(file));
    await expect.poll(a.names, { timeout: 20_000 }).toHaveLength(2);
    expect(await a.win.locator('.room-list').innerText()).toContain(TEXT.interior.rooms.newer);
    await a.pick('Lower');
    expect(await a.head().getByText(TEXT.interior.found.keep, { exact: true }).isVisible()).toBe(false);
    await a.head().getByText(TEXT.actions['interior.deleteRoom'], { exact: true }).click();
    await expect.poll(a.status, { timeout: 10_000 }).toBe(TEXT.interior.rooms.newer);
    expect(await a.names()).toHaveLength(2);
    await a.shot('newer-rooms');
  }, 120_000);

});
