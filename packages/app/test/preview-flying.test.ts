// SPDX-License-Identifier: MIT
// What stands in the world stands there in the picture, however the ship flies; and the drive's trail and the specks of rock. The right answers are by hand.
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import type { PreviewFrame } from '@drydock-soh/core-rs';
import { Between, liesOf, matrixOf, type Lies } from '../src/renderer/preview/between';
import { AROUND_DEPTH, TUNNEL_FT } from '../src/renderer/preview/flying';
import { Specks, Trail } from '../src/renderer/preview/flying-path';

const rows = (m: THREE.Matrix4): Float64Array => Float64Array.from(m.clone().transpose().elements);
/** A ship a billion feet out that goes 600 ft/s ahead and turns a radian a second. */
const shipAt = (ms: number): THREE.Matrix4 => new THREE.Matrix4().compose(new THREE.Vector3(1e9, (600 * ms) / 1000, 300), new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 0, 1), ms / 1000), new THREE.Vector3(1, 1, 1));
const lies = (ms: number): Lies => liesOf(rows(shipAt(ms)));

/** An eye that stands still in the world, as the core tells it: in the ship's frame at the end of the frame. */
const stands = new THREE.Matrix4().makeTranslation(1e9 + 40, 25, 296);
const eyeOf = (now: number): Float64Array => Float64Array.of(...rows(matrixOf(lies(now)).invert().multiply(stands)), 1.5);
const frame = (now: number, parent: 'ship' | 'world'): PreviewFrame => {
  const camera = parent === 'world' ? eyeOf(now) : Float64Array.of(1, 0, 0, 3, 0, 1, 0, 9, 0, 0, 1, 6, 0, 0, 0, 1, 1.5);
  return { now, camera, cameraBefore: camera, ground: null, parent, world: null, flying: { ship: rows(shipAt(now)), shipBefore: rows(shipAt(now - 10)), speed: Float64Array.of(0, 600, 0), specks: 0, tunnel: 0, tunnelTurn: 0, trail: true } } as unknown as PreviewFrame;
};

describe('an eye while the ship flies', () => {
  it('outside, stands still in the world in every picture, with one tick a step or three', () => {
    for (const step of [10, 30]) {
      const b = new Between();
      for (let now = step; now <= 600; now += step) {
        b.take(frame(now, 'world'), 0, now);
        for (const t of [now + 1, now + 4]) {
          const eye = b.at(t)!.at.clone().premultiply(matrixOf(b.lies));
          expect(new THREE.Vector3().setFromMatrixPosition(eye).distanceTo(new THREE.Vector3().setFromMatrixPosition(stands))).toBeLessThan(1e-4);
        }
      }
    }
  });
  it('aboard, stands still in the ship, and the ship goes on evenly', () => {
    const b = new Between();
    let was: number | null = null;
    for (let now = 10; now <= 600; now += 10) {
      b.take(frame(now, 'ship'), 0, now);
      const e = b.at(now + 1)!.at.elements;
      expect([e[12], e[13], e[14]]).toEqual([3, 9, 6]);
      if (was !== null && now > 100) expect(b.lies.place.y - was).toBeCloseTo(6, 4);
      was = b.lies.place.y;
    }
  });
});

describe('the trail', () => {
  const trail = (): Trail => new Trail([{ at: [0, -50, 0], size: 1800 }], [0.5, 0.5, 1], { picture: 'a', glowPicture: 'b' });
  const flown = (hz: number, on = true) => {
    const t = trail();
    const straight = (ms: number): Lies => ({ place: new THREE.Vector3(1e9, (600 * ms) / 1000, 0), turn: new THREE.Quaternion() });
    let last = null as ReturnType<Trail['next']>;
    for (let i = 0; i <= 2 * hz; i++) last = t.next((i * 1000) / hz, straight((i * 1000) / hz), on, new THREE.Vector3(0, 0, -1));
    return last;
  };
  it('is as long at 60 pictures a second as at 144: a second of the way, behind the engine', () => {
    for (const hz of [60, 144]) {
      const s = flown(hz)!;
      const ys = Array.from(s.position).filter((_, i) => i % 3 === 1);
      expect(Math.max(...ys)).toBeCloseTo(-50, 3);
      expect(Math.min(...ys)).toBeLessThan(-590);
      expect(Math.min(...ys)).toBeGreaterThan(-650);
      // As wide as the engine at its mouth: 4 ft.
      expect(Math.abs(s.position[0]! - s.position[3]!)).toBeCloseTo(4, 0);
    }
  });
  it('is none with the drive off', () => expect(flown(60, false)).toBeNull());
});

it('specks stand in the world, go after five seconds, and none come to a ship that lies still', () => {
  let n = 3;
  const s = new Specks(() => (n = (n * 16807) % 2147483647) / 2147483647);
  const speed = new THREE.Vector3(0, 1e5, 0);
  const at = (ms: number): THREE.Vector3 => speed.clone().multiplyScalar(ms / 1000);
  s.next(0, at(0), speed, 0.1);
  expect(s.count).toBe(50);
  const [x, y] = [s.out[0]!, s.out[1]!];
  s.next(100, at(100), speed, 0.1);
  expect([s.out[0], s.out[1]! - y]).toEqual([x, expect.closeTo(-1e4, 0)]);
  const still = new Specks();
  still.next(0, at(0), new THREE.Vector3(), 0.1);
  expect(still.count).toBe(0);
});

describe('the warp tunnel and the specks, however far the ground is', () => {
  // The shader's own line, run here: where on the depth from -1 to 1 a thing `away` ft before the eye lands. Outside that the card cuts it off.
  const depth = (away: number, farNear: number): number => {
    const p = { w: away, z: 0 };
    new Function('gl_Position', 'farNear', 'max', AROUND_DEPTH)(p, farNear, Math.max);
    return p.z / p.w;
  };
  /** The far pass's near plane lies at .4 of the way to the ground: at takeoff, a second into warp 1, a minute, and on the way at warp 9. */
  const grounds = [100, 2.9e6, 3.6e6, 1.7e8, 3e9];
  it('are never cut off', () => {
    for (const ground of grounds)
      for (const away of [TUNNEL_FT, TUNNEL_FT / 2, 50]) {
        const z = depth(away, ground * 0.4);
        expect(z, `${away} ft before the eye, the ground ${ground} ft off`).toBeGreaterThan(-1);
        expect(z).toBeLessThan(1);
      }
  });
  it('lie before the ground they are nearer than', () => {
    for (const ground of grounds.slice(1)) expect(depth(TUNNEL_FT / 2, ground * 0.4)).toBeLessThan(1 - (2 * ground * 0.4) / ground);
  });
});
