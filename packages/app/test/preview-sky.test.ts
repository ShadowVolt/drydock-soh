// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// Where Preview's sky is seen from, by the game's rules (src/worker/sky). How it looks is judged by eye.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { skyPlace } from '../src/main/sky-place';
import { Dice, nebulaAt, placeOf, starDensity, starlight, systemsOf, TABLE } from '../src/worker/sky/place';
import { fallenTogether, gasAt, nebulaCloud } from '../src/worker/sky/shapes';
import { readPng } from './helpers/png';

const picture = readPng(readFileSync(new URL('../src/worker/sky/pictures/galaxy-brightness.png', import.meta.url)));
const table = Uint8Array.from({ length: TABLE * TABLE }, (_, i) => picture.at(i % TABLE, Math.trunc(i / TABLE))[0]);

describe("Preview's sky", () => {
  it("rolls the game's die", () => {
    const d = new Dice(1);
    expect([d.random(), d.random()]).toEqual([1_103_527_590, 2_524_885_223]);
    const six = Array.from({ length: 600 }, () => d.roll(6));
    expect([Math.min(...six), Math.max(...six)]).toEqual([1, 6]);
  });

  it('has the stars thickest in the middle, and none past the edge or far over the disk', () => {
    expect([picture.width, picture.height]).toEqual([TABLE, TABLE]);
    expect(starDensity(table, 0, 0, 0)).toBeGreaterThan(0.9);
    expect(starDensity(table, 125, 0, 0)).toBe(0);
    expect(starDensity(table, 0, 0, 13)).toBe(0);
  });

  it("falls on a sector of the eastern cluster with ten systems or more, the same one for the same number", () => {
    const all = Array.from({ length: 200 }, (_, n) => placeOf(table, n));
    expect(placeOf(table, 104)).toEqual(all[104]);
    for (const p of all) expect(systemsOf(table, p.sector).length).toBeGreaterThanOrEqual(10);
    // Two sectors each way of the cluster's middle, but for those that walked on from one with too few.
    const near = all.filter(({ sector: [x, y, z] }) => Math.abs(x - 84) <= 2 && Math.abs(y) <= 2 && Math.abs(z) <= 2);
    expect(near.length).toBeGreaterThan(120);
    expect(new Set(near.map((p) => p.sector.join())).size).toBeGreaterThan(40);
  });

  it('has the starlight of the 27 sectors round it, which in the eastern cluster is about half of what an empty preview has', () => {
    expect(starlight(table, placeOf(table, 104).sector)).toBeCloseTo(8 / 256 + (413 / 1350) * (0.25 - 8 / 256), 6);
    expect(starlight(table, [0, 0, 60])).toBe(8 / 256); // far over the disk
    const all = Array.from({ length: 200 }, (_, n) => starlight(table, placeOf(table, n).sector));
    expect(Math.min(...all)).toBeGreaterThan(0.04);
    expect(Math.max(...all)).toBeLessThan(0.15);
  });

  it('has a nebula only round a sector whose numbers all divide by 3, in about half of the places', () => {
    const all = Array.from({ length: 400 }, (_, n) => placeOf(table, n).sector).map((s) => ({ s, n: nebulaAt(s).nebula }));
    for (const { s, n } of all) if (n) expect(n.middle.every((c, k) => c % 3 === 0 && Math.abs(c - s[k]!) <= 1)).toBe(true);
    const share = all.filter((a) => a.n).length / all.length;
    expect(share).toBeGreaterThan(0.35);
    expect(share).toBeLessThan(0.65);
  });

  it('knows a nebula that fell together from one that is spread out', () => {
    const cloud = (place: number): Float32Array => nebulaCloud(nebulaAt(placeOf(table, place).sector).nebula).cloud!.particles;
    expect(fallenTogether(cloud(104))).toBe(false);
    expect(fallenTogether(cloud(5))).toBe(true);
  });

  it('has gas to 15 parsecs from the middle of a nebula', () => {
    expect([gasAt(0), gasAt(15), gasAt(20)]).toEqual([1, 0, 0]);
    expect(gasAt(7.5)).toBeCloseTo(Math.SQRT1_2, 6);
  });

  it('takes its number by lot, or the one a test names', () => {
    expect(skyPlace({}, () => 77)).toBe(77);
    expect(skyPlace({ DRYDOCK_TEST_HOOKS: '1' }, () => 77)).toBe(104);
    expect(skyPlace({ DRYDOCK_TEST_HOOKS: '1', DRYDOCK_SKY: '9' }, () => 77)).toBe(9);
    expect(skyPlace({ DRYDOCK_SKY: 'x' }, () => 77)).toBe(77);
  });
});
