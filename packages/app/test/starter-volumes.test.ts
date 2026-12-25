// SPDX-License-Identifier: MIT
// Set starter volumes: nothing the volumes can mend stops the ship, and its acceleration isn't one the report calls SLOW.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { starterVolumes } from '../src/worker/starter-volumes';
import { TEXT } from '../src/shared/text';

const FT = 3.28084;

/** A spacecraft with a box hull of this size in meters, and these stations in it, each with the first module that fits. */
function ship(w: number, l: number, h: number, ...stations: (keyof typeof api.PART_TYPES)[]): api.Design {
  let d = api.applyEdit(api.newDesign('spacecraft', 'Starter'), api.addPartOfType('Hull', { faces: api.reverseFacing(api.box([-w * FT / 2, -l * FT / 2, 0], [w * FT / 2, l * FT / 2, h * FT])) })).design;
  stations.forEach((name, i) => {
    d = api.applyEdit(d, api.addPartOfType(name, { at: [i * 6 - 9, 0, 2.4], facing: [0, 1, 0] })).design;
    const id = d.parts[d.parts.length - 1]!.id;
    const fits = api.partModule(d, id)?.fits[0];
    if (fits) d = api.applyEdit(d, api.setPartModule(id, fits.cid)).design;
  });
  return d;
}

/** What is left of a ship once the starter volumes are in. */
function started(d: api.Design): { slow: boolean; stops: string[]; short: readonly string[]; asSlow: boolean; drive: number; framework: number } {
  const s = starterVolumes(d)!;
  const tried = api.applyEdits(d, [api.setVolumes(s.volumes, { rebalance: false })]).design;
  const line = api.reportLines(tried)!.flatMap((x) => x.lines).find((l) => l.key === 'engineering.acceleration')!;
  const share = (key: string): number => s.volumes.find((v) => v.key === key)!.m3 / api.hullVolumeParts(d).volume!;
  // A starship without an FTL drive is no matter of volumes: these hulls have none.
  const stops = api.systemChecks(tried).filter((p) => p.severity === 'error' && p.id !== 'starship-no-ftl').map((p) => p.id);
  return { slow: line.text.endsWith('SLOW'), stops, short: s.short, asSlow: s.slow, drive: share('maneuverDrive'), framework: share('framework') };
}

describe('the starter volumes', () => {
  it.each([
    ['the practice hull', 8, 12, 4.4],
    ['a hull of 2,500 m³', 12, 26, 8],
    ['a hull of 60,000 m³', 30, 80, 25],
    ['a hull of 300,000 m³', 50, 150, 40],
  ])('%s: nothing stops the ship, it is not slow, and the framework keeps a good part', (_, w, l, h) => {
    const got = started(ship(w, l, h, 'StationHelm'));
    expect([got.slow, got.stops, got.short]).toEqual([false, [], []]);
    expect(got.drive).toBeGreaterThanOrEqual(0.25);
    expect(got.framework).toBeGreaterThan(0.2);
  });

  it('a ship with FTL, sensors and a weapon bay has nothing that stops it, and is not slow', () => {
    const got = started(ship(12, 26, 8, 'StationHelm', 'StationEngineer', 'StationFireControl', 'StationSensor'));
    expect([got.slow, got.stops, got.short]).toEqual([false, [], []]);
  });

  it('the drive is grown again after giving way to a large FTL drive', () => {
    const got = started(ship(10, 14, 9, 'StationHelm', 'StationEngineer'));
    expect([got.slow, got.stops, got.short]).toEqual([false, [], []]);
    expect(got.drive).toBeGreaterThan(0.29);
  });

  it('a hull with no room names the systems, and says that it stays slow', () => {
    const got = started(ship(8, 12, 5, 'StationHelm', 'StationEngineer'));
    expect([got.slow, got.asSlow, got.short]).toEqual([true, true, ['capacitor']]);
    const said = TEXT.systems.starterShort(got.short.join(', '), got.asSlow);
    expect(said).toContain('capacitor');
    expect(said).not.toBe(TEXT.systems.starterShort('capacitor', false));
  });
});
