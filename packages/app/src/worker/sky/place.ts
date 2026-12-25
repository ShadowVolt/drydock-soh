// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// Which place of the game's galaxy the ship of Preview is at, and what stands round it: the way the game's own designer picks one for its
// preview. All cites are OpenShoresMain@063e763.
//
// The designer makes a galaxy of its own (AuApp::InitDesignerMode, src/lib/client/core/auapp.cpp:910-960) in the mode for one player, where
// the galaxy's seed is always the same (DaGalaxy::GenSeed, src/lib/atom/entities/celestial/dagalaxy.cpp:1870-1875). So each sector looks the same for
// everybody, and what is drawn by lot is the sector: one of some 125 in the galaxy's eastern cluster.
//
// Lengths: a sector is 10 parsecs. "In sectors" and "in parsecs" are said at each.

import type { Vec3 } from '../../shared/sky-protocol';

export type { Vec3 };

const f = Math.fround;

/** AuDice (src/lib/util/audice.h:41-181). */
export class Dice {
  constructor(private next = 1) {
    this.seed(next);
  }
  seed(s: number): void {
    this.next = s >>> 0;
  }
  random(): number {
    this.next = (Math.imul(this.next, 1_103_515_245) + 12_345) >>> 0;
    return this.next;
  }
  /** One die of `faces`, and `add` to it. */
  roll(faces: number, add = 0): number {
    return 1 + Math.trunc((faces * this.random()) / 4_294_967_296) + add;
  }
  /** A 32-bit float from `min` to `max` (RandomMinMax). */
  between(min: number, max: number): number {
    const share = f(f(this.random()) / f(4_294_967_295));
    return f(f(min) + f(f(f(max) - f(min)) * share));
  }
}

/** AuNoise::IntegerNoise, -1 to 1 (src/lib/math/aunoise.cpp:10-76, :541-558). */
const TINY = [13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59];
const SMALL = [15629, 15641, 15643, 15647, 15649, 15661, 15667, 15671, 15679, 15683, 15727, 15731];
const MEDIUM = [754907, 754921, 754931, 754937, 754939, 754967, 754969, 754973, 754979, 754981, 754991, 789221];
const BIG = [1372950023, 1372950043, 1372950049, 1372950071, 1372950077, 1372950101, 1372950133, 1372950169, 1372950191, 1372950193, 1372950221, 1372950233];
export function integerNoise(fn: number, x: number, y?: number): number {
  let n = y === undefined ? x | 0 : (x + Math.imul(y | 0, TINY[fn]!)) | 0;
  n = (n << 13) ^ n;
  const nn = (Math.imul(n, (Math.imul(Math.imul(n, n), SMALL[fn]!) + MEDIUM[fn]!) | 0) + BIG[fn]!) & 0x7fffffff;
  return 1 - nn / 1_073_741_824;
}
/** AuNoise::Cosine_Interpolate (:534-539). */
export function cosineBetween(a: number, b: number, x: number): number {
  const k = (1 - Math.cos(x * Math.PI)) * 0.5;
  return a * (1 - k) + b * k;
}
/** `(quint32)(noise * 0xffffffff)`. */
const seedOf = (noise: number): number => (noise * 4_294_967_295) >>> 0;

/** The galaxy ShoresOfHazeron (dagalaxy.cpp:62-78, :97): its picture is 1488 pixels wide and its scale is a half. */
export const GALAXY = Object.freeze({
  /** GALAXY::ShoresOfHazeron, src/lib/util/audef.h:342-366, and 42, the seed of the universe for one player. */
  seed: 42 + 15,
  radiusPc: 1250,
  coreRadiusPc: ((2500 * 150) / 1488) * 0.5,
  /** The core's radius as the picture's pixels have it, for the thickness (DaGalaxy::Color). */
  thickPc: 75 / (1488 / 2500),
  /** The color its glow is painted in (:97). */
  color: [4 / 255, 4 / 255, 10 / 255] as Vec3,
});
/** Sectors from the middle to the edge, and how many the table is across. */
export const GALAXY_SECTORS = 125;
export const TABLE = 2 * GALAXY_SECTORS + 1;

/**
 * The game reads how many stars a sector has out of a picture of the galaxy, 2.75 MB large, of which it takes one pixel a sector: how bright it is.
 * `brightness` is those pixels alone, TABLE by TABLE, from x and y -125 on, 0 to 255.
 *
 * DaGalaxy::Color's alpha (dagalaxy.cpp:1624-1695), at a sector: 0 to 1, times 50 the number of its systems.
 */
export function starDensity(brightness: Uint8Array, x: number, y: number, z: number): number {
  const out = Math.hypot(x * 10, y * 10);
  if (out >= GALAXY.radiusPc) return 0;
  const value = brightness[(y + GALAXY_SECTORS) * TABLE + x + GALAXY_SECTORS]! / 255;
  const thick = (1 - out / GALAXY.radiusPc) * GALAXY.thickPc * value;
  const off = Math.abs(z * 10);
  if (thick <= 0 || off >= thick) return 0;
  const alpha = f((Math.acos(off / thick) / (Math.PI / 2)) * value);
  return Math.trunc(alpha * 50) === 0 ? 0 : Math.round(alpha * 65_535) / 65_535;
}

/** DaSector::SolarSystemsInSector (dasector.cpp:158-165); the middle one with its black hole is no place of ours. */
const systemsIn = (b: Uint8Array, s: Vec3): number => Math.trunc(starDensity(b, ...s) * 50);

/** DaSector::GenSeed (dasector.cpp:169-203). */
export function sectorSeed(s: Vec3): number {
  const at = (k: 0 | 1 | 2): number => Math.round((s[k] * 10 + GALAXY.radiusPc) * 10);
  const fn = GALAXY.seed % 12;
  return (GALAXY.seed + seedOf(integerNoise(fn, at(0), at(1))) + seedOf(integerNoise(fn, at(2), GALAXY.seed))) >>> 0 || 1;
}

/** DaSector::HomeWorldSystems (dasector.cpp:1601-1635). */
function homesIn(seed: number, systems: number): number {
  const homes = systems === 0 ? 0 : Math.trunc((systems + 6) / 16);
  const luck = new Dice(seed).roll(16);
  if (luck === 1 && homes < systems) return homes + 1;
  return luck === 16 && homes > 0 ? homes - 1 : homes;
}

/**
 * The ambient light the stars give at a system of this sector, 0 to 1: by how many systems there are in the 27 sectors round it, of the 50 each could have
 * (DaSolarSystem::StarLight, src/lib/atom/entities/celestial/dasolarsystem.cpp:1284-1327), from AmbientDarkness to MaxAmbientStarlight (src/lib/graphics/augllight.h:170-174, :245-248).
 */
export function starlight(b: Uint8Array, s: Vec3): number {
  const systems = around(s).reduce((n, at) => n + systemsIn(b, at), 0);
  const dark = 8 / 256;
  return f(f(f(systems / (50 * 27)) * f(0.25 - dark)) + dark);
}

export interface System {
  /** In its sector, in parsecs from the middle. */
  readonly at: Vec3;
  /** Turned about x, then y, then z, in radians. */
  readonly turned: Vec3;
}

/** The systems of a sector, those where people begin first (DaSector::Init, dasector.cpp:205-352). */
export function systemsOf(b: Uint8Array, s: Vec3): System[] {
  const dice = new Dice(sectorSeed(s));
  const taken = new Set<string>();
  const out: System[] = [];
  for (let left = systemsIn(b, s); left > 0; left--) {
    let cell: Vec3;
    do cell = [dice.roll(10, -1) - 4.5, dice.roll(10, -1) - 4.5, dice.roll(10, -1) - 4.5];
    while (taken.has(cell.join()));
    taken.add(cell.join());
    const off: Vec3 = [dice.roll(9, -5) / 10, dice.roll(9, -5) / 10, dice.roll(9, -5) / 10];
    const turn = (): number => (dice.roll(360, -1) * Math.PI) / 180;
    out.push({ at: [cell[0] + off[0], cell[1] + off[1], cell[2] + off[2]], turned: [turn(), turn(), turn()] });
  }
  return out;
}

export interface Place {
  /** In sectors from the galaxy's middle. */
  readonly sector: Vec3;
  readonly system: System;
}

/**
 * The place the lot `n` falls on: DaGalaxy::CreateNewHomeWorldSector for the eastern cluster in a galaxy still empty (dagalaxy.cpp:420-530), and in the sector
 * the first system where people begin (DaSector::FindGoodHome). The game's die there is one it has been rolling since it started; here `n` is its seed.
 */
export function placeOf(b: Uint8Array, n: number): Place {
  const dice = new Dice(n);
  dice.random(); // two seeds side by side would else begin with nearly the same roll
  const step = (): number => 3 - dice.roll(5);
  const base = Math.trunc((GALAXY.radiusPc * 5.4) / 8 / 10);
  const made = new Set<string>();
  const good = (s: Vec3): boolean => {
    const systems = systemsIn(b, s);
    return systems >= 10 && homesIn(sectorSeed(s), systems) > 0;
  };
  for (let directions = 20; directions >= 0; directions--) {
    let at: Vec3 = [base + step(), step(), step()];
    let walk: Vec3 = [step(), step(), 0];
    for (let steps = 90 - directions * 2; steps >= 0; steps--) {
      if (!made.has(at.join())) {
        // The sector is made with the 26 round it.
        for (let i = 0; i < 27; i++) made.add([at[0] + (i % 3) - 1, at[1] + (Math.trunc(i / 3) % 3) - 1, at[2] + Math.trunc(i / 9) - 1].join());
        if (good(at)) return { sector: at, system: systemsOf(b, at)[0]! };
      } else if (good(at)) return { sector: at, system: systemsOf(b, at)[0]! };
      else {
        at = [at[0] + walk[0], at[1] + walk[1], at[2]];
        if (dice.roll(100) <= 10) walk = [step(), step(), 0];
      }
    }
  }
  return placeOf(b, n + 1);
}

/** The 26 sectors round one and itself, in the game's order: x, then y, then z, each from -1 to 1. */
export function around(s: Vec3): Vec3[] {
  const out: Vec3[] = [];
  for (let x = -1; x <= 1; x++) for (let y = -1; y <= 1; y++) for (let z = -1; z <= 1; z++) out.push([s[0] + x, s[1] + y, s[2] + z]);
  return out;
}

export interface Nebula {
  /** In sectors from the galaxy's middle. */
  readonly middle: Vec3;
  readonly seed: number;
  /** One of six pairs of colors (auNebula::CalculateColor). */
  readonly colors: number;
  readonly reversed: boolean;
}

/**
 * The nebula a sector is part of, if any: only a sector whose three numbers divide by 3 has one in it, and only one in two of those; it is seen from the 26 round it as well.
 * And the die as it then stands, with which the galaxy's stars are strewn (DaSector::RenderEnvironment, dasector.cpp:657-718).
 */
export function nebulaAt(s: Vec3): { nebula: Nebula | null; dice: Dice } {
  const dice = new Dice();
  let found: Vec3 | null = null;
  let seed = 0;
  for (const n of around(s)) {
    if (n.some((c) => c % 3 !== 0)) continue;
    seed = sectorSeed(n);
    dice.seed(seed);
    if (dice.roll(2) !== 2) continue;
    found = n;
    break;
  }
  const colors = dice.roll(6, -1);
  const reversed = dice.roll(2, -1) === 1;
  dice.random(); // the kind, which comes too late to change anything in the game
  dice.random(); // the picture of the old gas
  return { nebula: found && { middle: found, seed, colors, reversed }, dice };
}
