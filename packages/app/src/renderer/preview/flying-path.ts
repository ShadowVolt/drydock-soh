// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// What a ship leaves behind and flies through, as numbers alone: the drive's trail (OpenShoresMain@063e763 src/lib/global/effects/psenginetrail.cpp) and the specks of rock in space (psspeck.cpp). flying.ts draws them.
// Both go by the ship's time and stand in the world, in doubles, and are counted from the ship only at the end.
import * as THREE from 'three';
import type { EngineStreaks } from '@drydock-soh/core/api';
import { liesBetween, type Lies } from './between';

/** A bit lives so long, in ms, and an emitter has at most so many (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:4090-4102). */
const TRAIL_MS = 1_000;
const TRAIL_BITS = 35;
/**
 * One bit each so many ms. The game makes one at each of its pictures until it has 35, so its trail has gaps that go by the window's rate, and none are filled before the first is a second old. Here the same number is spread
 * evenly over the second, at every rate.
 */
const BIT_MS = TRAIL_MS / TRAIL_BITS;
/** Bits nearer together than half a foot make no piece (psenginetrail.cpp:88). */
const PIECE_FT2 = 0.5 * 0.5;
/** Half the ribbon's width by the emitter's size (m_SegScale). */
const HALF = 1 / 900;

/** One emitter: its place in the ship, and its size as the game's sprite has it, 450 a foot. */
export interface TrailEmitter {
  readonly at: readonly number[];
  readonly size: number;
}

interface Bit {
  readonly age: number;
  readonly by: THREE.Vector3;
  readonly turn: THREE.Quaternion;
}

/** A piece of the trail, in the ship's frame. `flip`: the picture runs the other way, as in the ribbon. */
export interface TrailPiece {
  readonly from: THREE.Vector3;
  readonly to: THREE.Vector3;
  readonly wide: readonly [number, number];
  readonly flip: boolean;
}

interface Was {
  readonly now: number;
  readonly lies: Lies;
  readonly on: boolean;
}

export class Trail {
  /** Oldest first. */
  private way: Was[] = [];

  constructor(
    private readonly emitters: readonly TrailEmitter[],
    private readonly color: readonly number[],
    private readonly pictures: { readonly picture: string; readonly glowPicture: string },
  ) {}

  clear(): void {
    this.way = [];
  }

  /** The bits there are at the ship's time `now`, newest first: when each was left, and the ship's frame then as it is seen from the ship now. */
  private bits(now: number, lies: Lies, on: boolean): Bit[] {
    const last = this.way.at(-1);
    if (last && now < last.now) this.way = [];
    if (!last || now > last.now) this.way.push({ now, lies, on });
    while (this.way.length > 2 && this.way[1]!.now < now - TRAIL_MS - BIT_MS) this.way.shift();
    if (!this.emitters.length) return [];

    const home = lies.turn.clone().invert();
    const bits: Bit[] = [];
    for (let k = Math.floor(now / BIT_MS); k * BIT_MS > now - TRAIL_MS && bits.length < TRAIL_BITS; k--) {
      const was = this.at(k * BIT_MS);
      if (!was) break;
      if (was.on) bits.push({ age: (now - k * BIT_MS) / TRAIL_MS, by: was.lies.place.clone().sub(lies.place).applyQuaternion(home), turn: home.clone().multiply(was.lies.turn) });
    }
    return bits;
  }

  /**
   * The same trail as pieces from one bit to the next, for a ship that isn't the user's (enemy-view.ts), which draws it with the fight's strips: in its frame, with half the ribbon's width at each end.
   * `glows`: where its engines glow, and how strongly.
   */
  pieces(now: number, lies: Lies, on: boolean): { readonly pieces: readonly TrailPiece[]; readonly glows: EngineStreaks['glow'] } {
    const bits = this.bits(now, lies, on);
    const pieces: TrailPiece[] = [];
    const glows = bits.length
      ? this.emitters.map((e) => {
          const mouth = new THREE.Vector3(e.at[0], e.at[1], e.at[2]);
          let [from, age] = [mouth.clone(), bits[0]!.age];
          let many = 0;
          for (const next of bits.slice(1)) {
            const to = mouth.clone().applyQuaternion(next.turn).add(next.by);
            if (from.distanceToSquared(to) <= PIECE_FT2) continue;
            pieces.push({ from, to, wide: [e.size * HALF * (1 - age), e.size * HALF * (1 - next.age)], flip: many++ % 2 === 1 });
            [from, age] = [to, next.age];
          }
          return this.glow(e, many);
        })
      : [];
    return { pieces, glows };
  }

  /** The picture at the ship's time `now`: where the ship is, whether its drive leaves a trail, and the way the eye looks, in the ship's frame. Null when nothing of it is seen. */
  next(now: number, lies: Lies, on: boolean, toward: THREE.Vector3): EngineStreaks | null {
    const bits = this.bits(now, lies, on);
    if (!bits.length) return null;

    const position: number[] = [];
    const uv: number[] = [];
    const facing = toward.clone().negate();
    const glow = this.emitters.map((e) => this.glow(e, this.ribbon(e, bits, facing, position, uv)));
    return { position: new Float32Array(position), uv: new Float32Array(uv), color: [this.color[0]!, this.color[1]!, this.color[2]!], picture: this.pictures.picture, glow, glowPicture: this.pictures.glowPicture };
  }

  private glow(e: TrailEmitter, pieces: number): EngineStreaks['glow'][number] {
    // Drawn three times over (psenginetrail.cpp:190-215).
    const k = (3 * 2 * Math.max(pieces, TRAIL_BITS / 5)) / TRAIL_BITS;
    return { at: [e.at[0]!, e.at[1]!, e.at[2]!], size: e.size, color: this.color.map((c) => c * k) as [number, number, number] };
  }

  /** PsEngineTrail::Render: a ribbon through the bits, turned to the eye and narrowing with their age. How many pieces it has. */
  private ribbon(e: TrailEmitter, bits: readonly { age: number; by: THREE.Vector3; turn: THREE.Quaternion }[], facing: THREE.Vector3, position: number[], uv: number[]): number {
    const mouth = new THREE.Vector3(e.at[0], e.at[1], e.at[2]);
    let from = mouth.clone();
    let ends: readonly [THREE.Vector3, THREE.Vector3] | null = null;
    let flip = false;
    let pieces = 0;
    const put = (p: THREE.Vector3, u: number, v: number): void => {
      position.push(p.x, p.y, p.z);
      uv.push(u, v);
    };
    for (let i = 0; i + 1 < bits.length; i++) {
      const next = bits[i + 1]!;
      const to = mouth.clone().applyQuaternion(next.turn).add(next.by);
      if (from.distanceToSquared(to) <= PIECE_FT2) continue;
      pieces++;
      const side = facing.clone().cross(from.clone().sub(to)).normalize();
      if (side.y < 0) side.negate();
      side.multiplyScalar(e.size * HALF * (1 - bits[i]!.age));
      const now = [from.clone().sub(side), from.clone().add(side)] as const;
      if (ends) {
        const [a, b] = flip ? [0, 1] : [1, 0];
        put(ends[0], a, 0);
        put(ends[1], a, 1);
        put(now[1], b, 1);
        put(now[1], b, 1);
        put(now[0], b, 0);
        put(ends[0], a, 0);
        flip = !flip;
      }
      [from, ends] = [to, now];
    }
    return pieces;
  }

  private at(t: number): Was | null {
    const i = this.way.findIndex((w) => w.now >= t);
    if (i < 0) return this.way.at(-1) ?? null;
    const b = this.way[i]!;
    const a = this.way[i - 1];
    if (!a) return b.now === t ? b : null;
    return { now: t, lies: liesBetween(a.lies, b.lies, (t - a.now) / (b.now - a.now)), on: b.on };
  }
}

const FEET_PER_METER = 3.280839895;
/** FeetPerMoonOrbit twice, and FeetPerOrbit (psspeck.cpp:12-13; OpenShoresMain@063e763 src/lib/util/audef.h:1349-1357). */
const NEAREST_FT = 2 * 15_800 * FEET_PER_METER;
const FARTHEST_FT = 214_800 * FEET_PER_METER;
/** What is nearer than this isn't drawn. */
export const SPECK_NEAR_FT = NEAREST_FT / 2;
/** By 1 / (.2 (distance + 3)), in pixels (SpriteSize.v.glsl). */
export const SPECK_SIZE = 6_000 * 10;
const SPECK_S = 5;
const FADE_S = 0.5;
const RELEASE_S = 0.5;
const RELEASED = 500;
const MOST = 10_000;

interface Speck {
  readonly at: THREE.Vector3;
  readonly born: number;
  was: number;
}

export class Specks {
  private all: Speck[] = [];
  private released = -Infinity;
  private then = -Infinity;
  /** Place from the ship on the world's axes, and how much each shows; `count` of them. */
  readonly out = new Float32Array(MOST * 4);
  count = 0;

  constructor(private readonly dice: () => number = Math.random) {}

  /** `now` in ms; `place` of the ship and its `speed`, in the world's frame; `density` as PreviewFlying.specks. */
  next(now: number, place: THREE.Vector3, speed: THREE.Vector3, density: number): void {
    const t = now / 1000;
    if (t < this.then) this.all = [];
    this.then = t;
    if (density <= 0) this.all = [];
    this.all = this.all.filter((s) => {
      const far = s.at.distanceTo(place);
      const gone = t - s.born >= SPECK_S || (far > s.was ? far > FARTHEST_FT / 2 : far < NEAREST_FT / 2);
      s.was = far;
      return !gone;
    });
    if (density > 0 && t - this.released > RELEASE_S) {
      this.released = t;
      // Two seconds of the way ahead.
      const ahead = speed.clone().multiplyScalar(2).add(place);
      if (speed.lengthSq() > 0) for (let i = Math.min(Math.floor(RELEASED * density), MOST - this.all.length); i > 0; i--) this.all.push(this.speck(ahead, place, t));
    }
    this.count = this.all.length;
    this.all.forEach((s, i) => {
      const age = t - s.born;
      const shows = Math.max(0, 1 - s.was / FARTHEST_FT) * Math.min(1, age / FADE_S, (SPECK_S - age) / FADE_S);
      this.out.set([s.at.x - place.x, s.at.y - place.y, s.at.z - place.z, Math.max(0, shows)], i * 4);
    });
  }

  private speck(ahead: THREE.Vector3, place: THREE.Vector3, born: number): Speck {
    const one = (): number => this.dice() * 2 - 1;
    const at = new THREE.Vector3(one(), one(), one()).normalize().multiplyScalar(NEAREST_FT + this.dice() * (FARTHEST_FT - NEAREST_FT)).add(ahead);
    return { at, born, was: at.distanceTo(place) };
  }
}
