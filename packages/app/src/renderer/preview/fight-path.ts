// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// What bursts, fire, smoke and trails are made of, as numbers alone: at a time, where each sprite is, how large and what color. fight-look.ts draws them. The game's particle systems are in OpenShoresMain@063e763 src/lib/global/effects;
// a file name alone is of it.
//
// **Nothing here is stepped.** The game moves each particle at each of its pictures, by the time since the last. Here a particle's place is worked out from its birth and its number, so that a picture hangs on its moment alone, at 60 pictures
// a second as at 144, and nothing is kept between two. Where the game makes so many "at each picture", it is 60 a second here.
//
// Sizes are the game's own for its sprites (SpriteSize.v.glsl): one of 250 is about a foot across.
import * as THREE from 'three';
import type { SHAPES } from './fight-shapes';

/** WEAPONEFFECT, by its number in the game (src/lib/graphics/augleffects.h:129-147). */
export const EFFECT = Object.freeze({ acid: 1, suffocate: 2, stun: 3, poison: 4, radiation: 5, disease: 6, electric: 7, bludgeon: 8, cold: 9, crush: 10, sonic: 11, heat: 12, pierce: 13, implant: 14, slash: 15 });

/** The sprites' pictures. `adds`: its light is added to what is behind it; else it is laid over it by its alpha. */
export const SPRITES = Object.freeze({
  particle: { file: 'particle.bmp', adds: true },
  snow: { file: 'SnowFlake.png', adds: true },
  radiation: { file: 'radiationsprite.png', adds: true },
  sonic: { file: 'sonicsprite.png', adds: true },
  stun: { file: 'stunsprite.png', adds: true },
  exhaust: { file: 'smoke.png', adds: true },
  acid: { file: 'acidsprite.png', adds: false },
  disease: { file: 'diseasesprite.png', adds: false },
  poison: { file: 'poisonsprite.png', adds: false },
  smoke: { file: 'smoketransparent.png', adds: false },
});
export type SpriteKind = keyof typeof SPRITES;

/** Red, green, blue and alpha, 0 to 1. */
export type Tint = readonly [number, number, number, number];

/** Where sprites go: by their place in the frame of what makes them, feet. */
export interface Puts {
  /** There is room for no more of this kind: whoever makes them stops. */
  full?(kind: SpriteKind): boolean;
  sprite(kind: SpriteKind, x: number, y: number, z: number, size: number, r: number, g: number, b: number, a: number): void;
  /** A spike of lightning from the middle to there, `half` its half width. */
  spike(x: number, y: number, z: number, half: number, r: number, g: number, b: number, a: number): void;
}

/** Unit vectors as the game rolls them (GetRandomVector, auParticleSystem.cpp:109-118), a fixed lot of them: which one a particle has goes by its number. */
const LOT = 1_024;
const ways = new Float32Array(LOT * 3);
{
  let s = 0x2f6e2b1;
  const roll = (): number => {
    s = (Math.imul(s, 1_664_525) + 1_013_904_223) >>> 0;
    return s / 2 ** 31 - 1;
  };
  for (let i = 0; i < LOT; i++) {
    const [x, y, z] = [roll(), roll(), roll()];
    const long = Math.hypot(x, y, z) || 1;
    ways.set([x / long, y / long, z / long], i * 3);
  }
}
/** Where in the lot particle `k` of maker `seed` looks. */
const lot = (seed: number, k: number): number => (((Math.imul(seed, 97) + Math.imul(k, 389)) >>> 0) % LOT) * 3;
/** A number from 0 to 1 for the same. */
export const chance = (seed: number, k: number): number => (Math.imul(Math.imul(seed + 1, 0x9e3779b1) ^ (k + 1), 0x85ebca6b) >>> 0) / 2 ** 32;

/** 1 until `from`, then down to 0 in half a second. */
const fade = (t: number, from: number): number => Math.min(1, Math.max(0, 1 - (t - from) / 0.5));
const RGB = (r: number, g: number, b: number): readonly [number, number, number] => [r / 255, g / 255, b / 255];

/** How long a burst of this reach shows, in seconds (AuEffect::VisualDuration, src/lib/atom/core/aueffect.h:599-607). */
export const burstLasts = (radius: number): number => (radius > 25_000 ? radius / 10_000 : 2.5);

/** The light an effect throws on hulls: its color, and how far it reaches when it begins, ft (AuEffect::GetRenderLights, src/lib/atom/core/aueffect.cpp:963-1045). */
export interface Shine {
  readonly colour: readonly [number, number, number];
  readonly reach: number;
}
const WARM = RGB(255, 254, 226);
const GREEN = RGB(157, 255, 193);
const VIOLET = RGB(191, 184, 255);
export const SHINES = Object.freeze({
  beam: (gain: number): Shine => ({ colour: VIOLET, reach: 25 * gain }),
  flash: (gain: number): Shine => ({ colour: WARM, reach: 25 * gain }),
  /** Of a round's burst; and a blow, a stab or a cut on a ship is one of 1 ft (davessel.cpp:11411-11430). */
  burst: (radius: number): Shine => ({ colour: WARM, reach: 5 * radius }),
  end: (radius: number): Shine => ({ colour: GREEN, reach: 5 * radius }),
  /** Where a beam ended: only these three shine. */
  splash: (effect: number, radius: number): Shine | null => {
    const colour = effect === EFFECT.heat ? WARM : effect === EFFECT.radiation ? GREEN : effect === EFFECT.electric ? VIOLET : null;
    return colour && { colour, reach: 5 * radius };
  },
});
/** What is left of a light's reach `t` seconds after its effect began, which shows for `lasts` (AuEffect::Alpha, aueffect.h:225-242, by AuNoiseF::Cosine_Interpolate); 0 when it is out. */
export function shineLeft(t: number, lasts: number): number {
  const alpha = t < 0 || t >= lasts ? 0 : t <= 0.05 ? 1 : (lasts - t) / (lasts - 0.05);
  return (1 - Math.cos(alpha * Math.PI)) / 2;
}

/**
 * One effect of a burst, `t` seconds old (AuEffect::CreateExplosion, src/lib/atom/core/aueffect.cpp:893-1005). `gain`: its strength. In a slash's frame z is the way it came.
 */
export function burst(effect: number, t: number, seed: number, radius: number, gain: number, out: Puts): void {
  if (t < 0 || t >= burstLasts(radius) || radius <= 0) return;
  const root = Math.sqrt(gain);
  /** `n` particles born at `born` that fly off straight at `speed`, no farther than `most`. */
  const fly = (kind: SpriteKind, n: number, born: number, first: number, speed: number, most: number, size: number, [r, g, b]: readonly [number, number, number], a: number): void => {
    if (t < born || a <= 0 || out.full?.(kind)) return;
    const far = Math.min(most, speed * (t - born));
    for (let k = first; k < first + n; k++) {
      const i = lot(seed, k);
      out.sprite(kind, ways[i]! * far, ways[i + 1]! * far, ways[i + 2]! * far, size, r, g, b, a);
    }
  };
  switch (effect) {
    case EFFECT.heat: {
      // psexplodeheat.cpp: waves of 100, of which there is room for 250.
      const a = t < 2 ? fade(t, 1.5) : 0;
      [100, 100, 50].forEach((n, w) => fly('particle', n, 0.15 * (w + 1), w * 100, radius * 0.67, Infinity, radius * 100, [1, 0.25, 0.15], a));
      return;
    }
    case EFFECT.bludgeon: {
      const a = fade(t, 0.5);
      return fly('particle', 500, 0, 0, radius * 2, Infinity, (root + 5) * 150 * a, RGB(228, 171, 75), a);
    }
    case EFFECT.cold: {
      // psexplodecold.cpp: held at two thirds of its reach for a second, then off at a rush: a third of its speed at every picture.
      const held = Math.min(radius * 2 * t, radius * (2 / 3));
      const far = held + (t > 1 ? radius * 2 * (t - 1) * 20.8 : 0);
      const a = t < 1.5 ? fade(t, 1) : 0;
      return fly('snow', 500, -1e6, 0, Infinity, far, (root + 5) * 100, RGB(167, 246, 255), a);
    }
    case EFFECT.crush: {
      // psexplodecrush.cpp: out, and then in again and through the middle, redder all the time.
      const whole = radius * 2.5;
      const far = t < 0.5 ? whole * t : t < 0.6 ? whole / 2 : whole / 2 - whole * (t - 0.6) * 1.25;
      const red = Math.min(1, t);
      const a = t < 1.5 ? fade(t, 1) : 0;
      if (a <= 0 || out.full?.('particle')) return;
      for (let k = 0; k < 50; k++) {
        const i = lot(seed, k);
        out.sprite('particle', ways[i]! * far, ways[i + 1]! * far, ways[i + 2]! * far, (root + 5) * 250 * red * 3, 0.61, 0.61 * (1 - red), 0.61 * (1 - red), a);
      }
      return;
    }
    case EFFECT.pierce: {
      // psexplodepierce.cpp: spears, each a row of sprites from its tip in.
      const reach = radius * 1.25;
      const far = Math.min(reach, reach * 4 * t);
      const row = Math.min(40, Math.max(10, Math.ceil(far / 1.5)));
      const wider = far / 1.5 < 10 ? 1.04 : 1.1;
      const a = t < 1.5 ? fade(t, 1) : 0;
      const [r, g, b] = RGB(255, 20, 15);
      if (a <= 0 || out.full?.('particle')) return;
      for (let k = 0; k < (radius < 6 ? 10 : 20); k++) {
        const i = lot(seed, k);
        for (let n = 0, size = (root * 10 + 10) * 10; n < row; n++, size *= wider) {
          const at = far * (1 - n / row);
          out.sprite('particle', ways[i]! * at, ways[i + 1]! * at, ways[i + 2]! * at, size, r, g, b, a);
        }
      }
      return;
    }
    case EFFECT.slash: {
      // psexplodeslash.cpp: bent blades in one plane.
      const far = Math.min(radius * 1.25, radius * 1.5 * t);
      const row = Math.min(20, Math.ceil(far / 1.5));
      const a = t < 1.5 ? fade(t, 1) : 0;
      const [r, g, b] = RGB(255, 45, 60);
      if (a <= 0 || out.full?.('particle')) return;
      for (let k = 0; k < 20; k++) {
        const way = chance(seed, k) * 2 * Math.PI;
        for (let n = 0, size = (root + 5) * 300, at = far; n < row; n++, size *= 0.95, at *= 0.9) {
          const turned = way + (n * 7.5 * Math.PI) / 180;
          out.sprite('particle', Math.cos(turned) * at, Math.sin(turned) * at, 0, size, r, g, b, a);
        }
      }
      return;
    }
    case EFFECT.electric: {
      // psexplodeelectric.cpp: two at a time, each there for half a second; one fewer is drawn than there are.
      const a = fade(t, 1);
      const live = spikes(t, seed, { every: 0.1, last: 0.9, each: 2, life: 0.5, reach: radius * 1.5, half: root + 15, color: [1, 1, 1] }, a, out);
      const pulses = 1 + Math.floor(chance(seed, Math.floor(t * 60)) * 3);
      const [r, g, b] = RGB(125, 118, 196);
      if (live) out.sprite('particle', 0, 0, 0, (root + 15) * 500, r * pulses, g * pulses, b * pulses, a);
      return;
    }
    case EFFECT.radiation: {
      const a = fade(t, 1);
      const size = Math.sqrt(gain + 12);
      const live = spikes(t, seed, { every: 0.3, last: 1, each: 15, life: 0.3, reach: radius * 1.1, half: size, color: RGB(1, 179, 55) }, a, out);
      const pulses = Math.floor(Math.abs(Math.sin((t * Math.PI * 2) / 3) * 8));
      if (live && pulses) out.sprite('radiation', 0, 0, 0, size * 2_000, 1, 1, 1, (a / 10) * pulses);
      return;
    }
    case EFFECT.sonic: {
      // psexplodesonic.cpp: a glow, and one that grows over it.
      const lasts = burstLasts(radius);
      const a = Math.min(1, Math.max(0, lasts - t)) / 3;
      const [r, g, b] = RGB(198, 2, 255);
      out.sprite('sonic', 0, 0, 0, (root + 5) * 5_000, r, g, b, a);
      out.sprite('sonic', 0, 0, 0, (radius * 500 * t) / lasts, r, g, b, a);
      return;
    }
    case EFFECT.stun:
      return t < 0.4 ? fly('stun', 50, 0, 0, radius / 0.4, Infinity, (root + 10) * 1_000, RGB(62, 25, 172), 1) : undefined;
    case EFFECT.disease: {
      const a = fade(t, 2);
      for (let w = 1; w * 0.1 <= t; w++) fly('disease', 4, w * 0.1, w * 4, radius * 0.65, Infinity, (root + 5) * 100, RGB(128, 128, 128), a);
      return;
    }
    case EFFECT.poison:
      return fly('poison', 15, 0, 0, radius / 2, Infinity, (root + 5) * 1_000, RGB(10, 128, 85), (Math.min(1, t / 0.5) * fade(t, 2)) / 10);
    case EFFECT.suffocate: {
      // psexplodesuffocate.cpp: from without to the middle.
      const far = radius * 1.25 - (radius / 2) * t;
      return fly('poison', 20, -1e6, 0, Infinity, far, (root + 10) * 1_000, RGB(172, 99, 39), (Math.min(1, t / 0.5) * fade(t, 2)) / 10);
    }
    case EFFECT.acid: {
      const a = t < 1.5 ? fade(t, 1) / 5 : 0;
      for (let w = 1; w <= 9 && w * 0.1 <= t; w++) fly('acid', 10, w * 0.1, w * 10, radius, Infinity, (root * 50 + 100) * 10, RGB(115, 125, 6), a);
      return;
    }
  }
}

/**
 * Lightning from the middle outward, which stands where it was born. The game draws only one of each spike's two triangles (the second overwrites the first's name, psexplodeelectric.cpp:117-128), so half of each is cut off aslant (fight-look.ts). Whether any was alive.
 */
function spikes(t: number, seed: number, o: { readonly every: number; readonly last: number; readonly each: number; readonly life: number; readonly reach: number; readonly half: number; readonly color: readonly [number, number, number] }, a: number, out: Puts): boolean {
  let live = 0;
  for (let w = 1; w * o.every <= Math.min(t, o.last + 1e-9); w++) {
    if (t - w * o.every >= o.life) continue;
    for (let k = 0; k < o.each; k++) {
      if (live++ === 0) continue;
      const i = lot(seed, w * o.each + k);
      out.spike(ways[i]! * o.reach, ways[i + 1]! * o.reach, ways[i + 2]! * o.reach, o.half, o.color[0], o.color[1], o.color[2], a);
    }
  }
  return live > 0;
}

/** Fire on a ship, `t` seconds after it broke out, about the aim point (aufireparticles.cpp; DaUnit::RenderFire, src/lib/atom/entities/units/daunit.cpp:1282-1320). `radius`: a third of the ship's. It rises along the ship's own up. */
export function fire(t: number, seed: number, radius: number, out: Puts): void {
  const EVERY = 0.05;
  const LIFE = 1.5;
  if (out.full?.('particle')) return;
  for (let w = Math.max(1, Math.floor((t - LIFE) / EVERY) + 1); w * EVERY <= t; w++) {
    const age = t - w * EVERY;
    // Drawn to the middle by half of what they are off a second, and up ever faster.
    const inward = Math.exp(-age / 2);
    const rise = 0.35 * radius * age * age;
    for (let k = 0; k < 20; k++) {
      const n = (w % 4_096) * 20 + k;
      const i = lot(seed, n);
      const off = Math.sin((chance(seed, n) * Math.PI) / 2) * radius * inward;
      out.sprite('particle', ways[i]! * off, ways[i + 1]! * off, ways[i + 2]! * radius * (1 + 0.7 * age) + rise, radius * 100, 1, 0.25, 0.15, 1);
    }
  }
}

/** Acid that eats at a ship (pscloudacid.cpp); `size`: half the ship's radius. */
export function acid(t: number, seed: number, size: number, out: Puts): void {
  for (let w = Math.max(1, Math.floor((t - 1.5) / 0.1) + 1); w * 0.1 <= t; w++) {
    const age = t - w * 0.1;
    const i = lot(seed, w);
    const far = (size / 2) * age;
    out.sprite('acid', ways[i]! * far, ways[i + 1]! * far, ways[i + 2]! * far, (Math.sqrt(size) * 50 + 100) * 2, 115 / 255, 125 / 255, 6 / 255, (1 - age / 1.5) / 2);
  }
}

/** A stunned ship's glow (pscloudstun.cpp:75-80). */
export function stunned(t: number, size: number, out: Puts): void {
  out.sprite('stun', 0, 0, 0, size * 200 + size * 20 * Math.abs(Math.sin(t * 20)), 62 / 255, 25 / 255, 172 / 255, 1);
}

/** One puff of a ship's smoke: when and where in the world it was left, and which way it drifts. */
interface Puff {
  readonly born: number;
  readonly at: THREE.Vector3;
  readonly way: number;
}
const SMOKE_S = 7.5;

/**
 * Gray smoke from a ship's aim point (ausmokeparticles.cpp; DaUnit::RenderSmoke, daunit.cpp:1323-1372): four puffs a second from one that stands, twenty from one that moves, and each stays behind in the world. `size`: half the ship's radius.
 */
export class Smoke {
  private puffs: Puff[] = [];
  private count = 0;

  clear(): void {
    this.puffs = [];
  }

  /** At `now`, in seconds, with the aim point at `at`. Each puff goes to `out` by its place in the world. */
  next(now: number, at: THREE.Vector3, moves: boolean, size: number, out: (x: number, y: number, z: number, size: number, alpha: number) => void): void {
    const last = this.puffs.at(-1);
    if (last && now < last.born) this.puffs = [];
    if (!last || now - last.born >= (moves ? 0.05 : 0.25)) this.puffs.push({ born: now, at: at.clone(), way: lot(7, this.count++) });
    while (this.puffs.length && now - this.puffs[0]!.born >= SMOKE_S) this.puffs.shift();
    for (const p of this.puffs) {
      const age = now - p.born;
      const far = (size / 2) * age;
      out(p.at.x + ways[p.way]! * far, p.at.y + ways[p.way + 1]! * far, p.at.z + ways[p.way + 2]! * far, size * 1_000, (1 - age / SMOKE_S) / 2);
    }
  }
}

// ------------------------------------------------------------------ what flies

/** The kinds of what flies, by `PreviewFight.flying`'s third number: shell, small and large rocket, small and large missile, bomb. */
interface BodyKind {
  /** The game's model of it, and its picture. */
  readonly shape: keyof typeof SHAPES;
  readonly file: string;
  /** How far it reaches back from its middle, ft. What it leaves comes from a foot behind that. */
  readonly tail: number;
  /** Fire behind it (DaMissile::CreateDeviceObjects, src/lib/atom/entities/vehicles/damissile.cpp:334-430): how many at each of the game's pictures and at once, for how long, how fast they fall behind, ft/s, their size and color. */
  readonly exhaust?: { readonly each: number; readonly most: number; readonly life: number; readonly speed: number; readonly size: number; readonly green: number };
  /** A gravity drive's streak in its place (:430-490): its size. */
  readonly streak?: number;
}
export const BODIES: readonly BodyKind[] = [
  { shape: 'mHeavyArmsAmmo', file: 'mHeavyArmsAmmo.png', tail: 0.367, exhaust: { each: 10, most: 100, life: 0.5, speed: 1_000, size: 250, green: 0.5 } },
  { shape: 'mRocketSm', file: 'mRocketSm.png', tail: 0.945, exhaust: { each: 2, most: 200, life: 1, speed: 30, size: 200, green: 0.25 } },
  { shape: 'mRocketLg', file: 'mRocketLg.png', tail: 3.791, exhaust: { each: 2, most: 200, life: 1, speed: 40, size: 600, green: 0.25 } },
  { shape: 'mMissileSm', file: 'mMissileSm.png', tail: 1.505, streak: 600 },
  { shape: 'mMissileLg', file: 'mMissileLg.png', tail: 3.75, streak: 1_200 },
  { shape: 'mBomb', file: 'mBomb.bmp', tail: 0.25 },
];
/** The number in BODIES of a bomb. */
export const BOMB = 5;

/** Where one was, by the ship's time in ms. */
interface Was {
  readonly now: number;
  readonly at: THREE.Vector3;
  /** ft/s. */
  readonly way: THREE.Vector3;
}
/** So long back a trail is asked for, and a little more. */
const TRAIL_MS = 1_000;
/** A body goes on by itself for so long after the last that is known of it. */
const GOES_ON_MS = 70;

/** One that flies, in the world. The core says at each of its ticks, 33 ms apart, where it is; a picture lies between two. */
export class Body {
  private way: Was[] = [];
  /** When it burst or was gone; null while it flies. */
  ended: number | null = null;
  /** A bomb's own turn, in the world: it lies across the way of the ship that dropped it. */
  turn: THREE.Quaternion | null = null;

  constructor(readonly shot: number, readonly kind: number, readonly count: number, /** In the ship's time. */ readonly born: number) {}

  take(now: number, at: THREE.Vector3, way: THREE.Vector3): void {
    const last = this.way.at(-1);
    if (last && now <= last.now) return;
    this.way.push({ now, at, way });
    while (this.way.length > 2 && this.way[1]!.now < now - TRAIL_MS - 200) this.way.shift();
  }

  /** It is gone, by the core's tick at `now`; `at`: where it burst, null for one whose time was over. When that was, to the ms. */
  end(now: number, at: THREE.Vector3 | null): number {
    const last = this.way.at(-1);
    if (!last) return (this.ended = now);
    const speed = last.way.length();
    const after = at && speed > 0 ? Math.min(now - last.now, (last.at.distanceTo(at) / speed) * 1_000) : now - last.now;
    this.ended = last.now + Math.max(0, after);
    if (at && this.ended > last.now) this.way.push({ now: this.ended, at, way: last.way });
    return this.ended;
  }

  /** Whether it is still to be seen. Its trail goes with it, all at once, as in the game. */
  shows(now: number): boolean {
    return this.ended === null || now < this.ended;
  }

  /** Where it is, or was. Null before it was there. */
  at(now: number): { readonly at: THREE.Vector3; readonly way: THREE.Vector3 } | null {
    const first = this.way[0];
    if (!first || now < Math.min(first.now, this.born)) return null;
    let i = this.way.length - 1;
    while (i > 0 && this.way[i]!.now > now) i--;
    const a = this.way[i]!;
    const b = this.way[i + 1];
    if (b) return { at: a.at.clone().lerp(b.at, (now - a.now) / (b.now - a.now)), way: a.way };
    return { at: a.at.clone().addScaledVector(a.way, Math.min(GOES_ON_MS, now - a.now) / 1_000), way: a.way };
  }

  /**
   * The corners of its streak at `now`, newest first: each a place in the world, the way it flew there, and its age, 0 to 1 (psenginetrail.cpp:54-137). The first is where the missile is, with the age of the newest bit. The game makes one at each of its
   * pictures, but no more than 35, so they come in pulses: 35 pictures with, 25 without. The oldest is no corner there.
   */
  streak(now: number): { readonly at: THREE.Vector3; readonly way: THREE.Vector3; readonly age: number }[] {
    const BITS = 35;
    const mine = this.at(now);
    if (!mine) return [];
    const born = made(now - this.born, BITS, TRAIL_MS);
    if (!born.length) return [];
    const out = [{ ...mine, age: (now - this.born - born[0]!) / TRAIL_MS }];
    for (const b of born.slice(1, -1)) {
      const was = this.at(this.born + b);
      if (was) out.push({ ...was, age: (now - this.born - b) / TRAIL_MS });
    }
    return out;
  }
}

/** Of a maker `age` ms old, which makes one at each of the game's pictures while fewer than `most` pictures' worth are alive, each alive for `life` ms: when those alive were made, newest first. */
function made(age: number, most: number, life: number): number[] {
  const round = Math.round((life * 60) / 1_000);
  const out: number[] = [];
  for (let k = Math.floor((age * 60) / 1_000); k >= 1 && age - (k * 1_000) / 60 < life; k--) if ((k - 1) % round < most) out.push((k * 1_000) / 60);
  return out;
}

/** The fire behind a shell or rocket at `now`, along z of a frame whose z is the way it goes, from its middle (psfiresmoketrail.cpp). A shell's comes in pulses, two a second: it makes its hundred in ten pictures and has none left for the next twenty. All grow with the number in the volley, as its body does. */
export function exhaust(b: Body, now: number, out: Puts): void {
  const kind = BODIES[b.kind];
  const e = kind?.exhaust;
  if (!kind || !e || out.full?.('exhaust')) return;
  for (const at of made(now - b.born, e.most / e.each, e.life * 1_000)) {
    const age = (now - b.born - at) / 1_000;
    for (let k = 0; k < e.each; k++) {
      const i = lot(b.shot, Math.round((at * 60) / 1_000) * e.each + k);
      out.sprite('exhaust', ways[i]! * 0.5 * age * b.count, ways[i + 2]! * 0.5 * age * b.count, -(kind.tail + 1 + e.speed * Math.abs(ways[i + 1]!) * age) * b.count, e.size * b.count, 1, e.green, 0.15, 1);
    }
  }
}
