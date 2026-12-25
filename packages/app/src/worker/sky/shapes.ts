// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
// What the game's sky is made of, as numbers for the graphics card: far stars, the galaxy's stars, a nebula's particles, its volume, and
// the gas in it (auNebula.cpp, dasector.cpp, auvolclouds.cpp; cites are OpenShoresMain@063e763). Heavy work, for a worker: some seconds in all.
import type { Volume } from '../../shared/sky-protocol';
import { around, Dice, GALAXY, GALAXY_SECTORS, starDensity, systemsOf, type Nebula, type Vec3 } from './place';

const f = Math.fround;

/**
 * A star of the galaxy for every sector that has any, and more for the near ones: three numbers each, in sectors from the sector `s` (src/lib/atom/entities/celestial/dasector.cpp:721-756).
 * Each is drawn twice, as a point and as a soft cloud, which together are the band and its glow.
 */
export function galaxyStars(b: Uint8Array, s: Vec3, dice: Dice): Float32Array {
  const out: number[] = [];
  const high = Math.trunc(GALAXY.coreRadiusPc / 10);
  for (let x = -GALAXY_SECTORS; x <= GALAXY_SECTORS; x++)
    for (let y = -GALAXY_SECTORS; y <= GALAXY_SECTORS; y++)
      for (let z = -high; z <= high; z++) {
        const density = starDensity(b, x, y, z);
        if (density <= 0) continue;
        const [dx, dy, dz] = [x - s[0], y - s[1], z - s[2]];
        const stars = Math.ceil((f(density) * 50) / ((Math.sqrt(dx * dx + dy * dy + dz * dz) + 1) * 8));
        for (let i = 0; i < stars; i++) out.push(dx + dice.between(-1, 1), dy + dice.between(-1, 1), dz + dice.between(-1, 1));
      }
  return new Float32Array(out);
}

/** The systems of this sector and the 26 round it, but for the one at `here`: four numbers each, the way in parsecs and the sprite's size in pixels (dasector.cpp:560-570, :962-990). */
export function nearStars(b: Uint8Array, s: Vec3, here: Vec3): Float32Array {
  const out: number[] = [];
  for (const n of around(s))
    for (const { at } of systemsOf(b, n)) {
      const way = [0, 1, 2].map((k) => (n[k]! - s[k]!) * 10 + at[k]! - here[k]!) as [number, number, number];
      const far = Math.hypot(...way);
      if (far > 1e-6) out.push(...way, Math.max(4, (1 - far / 25) * 10 + 6));
    }
  return new Float32Array(out);
}

/** As many particles as a nebula has, and numbers for each: its place in sectors from the nebula's middle, and its color. */
const PARTICLES = 1_048_576;
export const PER_PARTICLE = 6;
const FAR_STARS = 10_000;

/** How strong each of red, green and blue is at most, and which way it goes (1 by the angle, 2 by the speed, 0 the same everywhere), for the six pairs of colors (auNebula::CalculateColor, src/lib/atom/core/auNebula.cpp:1354-1470). */
const [FULL, HALF, QUARTER] = [f(0.01), f(0.005), f(f(0.25) * f(0.01))];
const COLORS: readonly (readonly [strong: Vec3, by: Vec3])[] = [
  [[QUARTER, FULL, HALF], [1, 2, 0]],
  [[QUARTER, HALF, FULL], [1, 0, 2]],
  [[FULL, QUARTER, HALF], [2, 1, 0]],
  [[HALF, QUARTER, FULL], [0, 1, 2]],
  [[FULL, HALF, QUARTER], [2, 0, 1]],
  [[HALF, FULL, QUARTER], [0, 2, 1]],
];

export interface Cloud {
  /** PER_PARTICLE numbers each. */
  readonly particles: Float32Array;
  /** The color of the gas inside, 0 to 1. */
  readonly gas: Vec3;
}

/**
 * auNebula::CreateNebula (auNebula.cpp:1232-1352) and CalculateColor. A strange attractor: each particle stands where the last one sends it, and has its color
 * by how far that was and how sharp the turn. The far stars come from the same die after it, so they are made here too, on the sphere of radius 1.
 *
 * The game means to put the four numbers into another order (ChooseOrder), but swaps copies: only the roll for it counts.
 */
export function nebulaCloud(n: Nebula | null): { cloud: Cloud | null; far: Float32Array } {
  const dice = new Dice(n?.seed ?? 0);
  let b = dice.between(-3, 3);
  if (b < 0 && b > -0.5) b = f(b - dice.between(0.5, 0.875));
  if (b > 0 && b < 0.5) b = f(b + dice.between(0.5, 0.875));
  let a = Math.min(3, f(Math.abs(b) + 1.5));
  const luck = dice.between(0, 2);
  if (luck <= 1) a = -a;
  const d = luck < 0.25 || (luck >= 0.5 && luck < 0.75) ? -a : a;
  const c = luck < 0.5 ? -b : b;
  dice.random();

  const cloud = n && attractor(a, b, c, d, n);
  const far = new Float32Array(FAR_STARS * 3);
  for (let i = 0; i < FAR_STARS; i++) {
    const z = dice.between(-1, 1);
    const r = Math.sqrt(1 - z * z);
    const t = dice.between(-Math.PI, Math.PI);
    far.set([Math.cos(t) * r, Math.sin(t) * r, z], i * 3);
  }
  return { cloud, far };
}

/** How many places the particles stand on once they have settled, of some 11,000 looked at, below which a nebula counts as fallen together. */
const FEW = 100;
/**
 * Whether the particles all end up going round between a few points. One nebula of the galaxy's eastern cluster does, near 1 in 12 of the places by lot. The game draws it all the same:
 * a few glowing boxes, each a cell of the volume with a quarter of a million particles in it. That looks like a fault of ours, so such a place is passed over: a choice of ours.
 */
export function fallenTogether(p: Float32Array): boolean {
  const seen = new Set<string>();
  for (let o = p.length / 2 - ((p.length / 2) % PER_PARTICLE); o < p.length; o += PER_PARTICLE * 47) {
    seen.add([p[o]!, p[o + 1]!, p[o + 2]!].map((v) => v.toFixed(2)).join());
    if (seen.size >= FEW) return false;
  }
  return true;
}

function attractor(a: number, b: number, c: number, d: number, n: Nebula): Cloud {
  const out = new Float32Array(PARTICLES * PER_PARTICLE);
  let [x, y, z] = [0, 0, 0];
  let [nx, ny, nz] = [Math.sin(a * y) - z * Math.cos(b * x), z * Math.sin(c * x) - Math.cos(d * y), Math.sin(x)];
  let [fastest, sharpest] = [0, 0];
  for (let i = 0; i < PARTICLES; i++) {
    const [mx, my, mz] = [Math.sin(a * ny) - nz * Math.cos(b * nx), nz * Math.sin(c * nx) - Math.cos(d * ny), Math.sin(nx)];
    const speed = f(Math.sqrt((nx - x) ** 2 + (ny - y) ** 2 + (nz - z) ** 2));
    let angle = 0;
    if (i !== 0 && i !== PARTICLES - 2) {
      const on = f(Math.sqrt((mx - nx) ** 2 + (my - ny) ** 2 + (mz - nz) ** 2));
      const over = f(Math.sqrt((mx - x) ** 2 + (my - y) ** 2 + (mz - z) ** 2));
      // Rounding may put it a hair past 1: the game then has no number there, and nothing is drawn.
      angle = f(Math.acos(f((over * over - on * on - speed * speed) / (-2 * on * speed))));
    }
    const o = i * PER_PARTICLE;
    out[o] = nx;
    out[o + 1] = ny;
    out[o + 2] = nz;
    out[o + 3] = angle;
    out[o + 4] = speed;
    if (speed > fastest) fastest = speed;
    if (angle > sharpest) sharpest = angle;
    [x, y, z, nx, ny, nz] = [nx, ny, nz, mx, my, mz];
  }
  const [strong, by] = COLORS[n.colors]!;
  const gas: [number, number, number] = [0, 0, 0];
  for (let i = 0; i < PARTICLES; i++) {
    const o = i * PER_PARTICLE;
    let [angle, speed] = [out[o + 3]! / sharpest, out[o + 4]! / fastest];
    if (n.reversed) [angle, speed] = [1 - angle, 1 - speed];
    const share = [1, angle, speed];
    const going = gas.every((v) => v < 1);
    for (let k = 0; k < 3; k++) {
      const v = strong[k]! * share[by[k]!]!;
      out[o + 3 + k] = Number.isFinite(v) ? v : 0;
      if (going) gas[k] = Math.min(1, gas[k]! + out[o + 3 + k]! * 0.01);
    }
  }
  return { particles: out, gas };
}

/** How many cells the nebula's volume has a side, at the game's middle quality (NebVolSize, auNebula.cpp:528). */
export const VOLUME = 96;
export type { Volume };

/** auNebula::BuildNebulaVolume (auNebula.cpp:599-690): the particles dealt out to cells, and made smooth. */
export function nebulaVolume(p: Float32Array): Volume {
  const n = VOLUME;
  const lo = [p[0]!, p[1]!, p[2]!];
  const hi = [...lo];
  for (let o = 0; o < p.length; o += PER_PARTICLE)
    for (let k = 0; k < 3; k++) {
      const v = p[o + k]!;
      if (v < lo[k]!) lo[k] = v;
      if (v > hi[k]!) hi[k] = v;
    }
  const cell = lo.map((l, k) => Math.max(0.01, hi[k]! - l) / (n - 6));
  for (let k = 0; k < 3; k++) {
    lo[k]! -= cell[k]! * 3;
    hi[k]! += cell[k]! * 3;
  }
  const grid = new Float32Array(n * n * n * 4);
  for (let o = 0; o < p.length; o += PER_PARTICLE) {
    const x = (p[o]! - lo[0]!) / cell[0]! - 0.5;
    const y = (p[o + 1]! - lo[1]!) / cell[1]! - 0.5;
    const z = (p[o + 2]! - lo[2]!) / cell[2]! - 0.5;
    const ix = Math.floor(x);
    const iy = Math.floor(y);
    const iz = Math.floor(z);
    const ax = x - ix;
    const ay = y - iy;
    const az = z - iz;
    for (let c = 0; c < 8; c++) {
      const cx = c & 1;
      const cy = (c >> 1) & 1;
      const cz = c >> 2;
      const w = (cx ? ax : 1 - ax) * (cy ? ay : 1 - ay) * (cz ? az : 1 - az);
      const g = (((iz + cz) * n + iy + cy) * n + ix + cx) * 4;
      grid[g]! += w * p[o + 3]!;
      grid[g + 1]! += w * p[o + 4]!;
      grid[g + 2]! += w * p[o + 5]!;
      grid[g + 3]! += w;
    }
  }
  for (const stride of [4, 4 * n, 4 * n * n]) smooth(grid, n, stride);

  const counts: number[] = [];
  for (let i = 3; i < grid.length; i += 4) if (grid[i]! > 0.01) counts.push(grid[i]!);
  const sorted = Float32Array.from(counts).sort();
  const most = Math.max(0.001, sorted[Math.trunc(sorted.length * 0.99)]!);
  const thick = Math.min(hi[0]! - lo[0]!, hi[1]! - lo[1]!, hi[2]! - lo[2]!) * 0.08;
  return {
    cells: grid,
    min: lo as unknown as Vec3,
    max: hi as unknown as Vec3,
    cell: cell[0]! * cell[1]! * cell[2]!,
    absorbs: 1.5 / (most * Math.max(0.001, thick)),
  };
}

/** A quarter of each neighbor along one way, and half of itself (NebVolBlurAxis, auNebula.cpp:538-567). */
function smooth(g: Float32Array, n: number, stride: number): void {
  const line = new Float32Array(n * 4);
  for (let base = 0; base < g.length; base += 4) {
    if (Math.trunc(base / stride) % n !== 0) continue;
    for (let i = 0; i < n; i++) for (let c = 0; c < 4; c++) line[i * 4 + c] = g[base + i * stride + c]!;
    for (let i = 0; i < n; i++) {
      const l = Math.max(i - 1, 0) * 4;
      const r = Math.min(n - 1, i + 1) * 4;
      for (let c = 0; c < 4; c++) g[base + i * stride + c] = 0.25 * line[l + c]! + 0.5 * line[i * 4 + c]! + 0.25 * line[r + c]!;
    }
  }
}

/** How thick the gas is at a place `far` parsecs from the nebula's middle, 0 to 1 (dasector.cpp:771-793). */
export const gasAt = (far: number): number => (far < 15 ? Math.cos(((far / 15) * Math.PI) / 2) : 0);

/** Where in the pattern of the gas the place `n` is. The game goes by the sector's number in its lists (auvolclouds.cpp:1768-1769) and lets it drift with the days, which we don't. */
export function gasOffset(n: number): Vec3 {
  const s = n % 100_003;
  return [((s * 0.618034) % 1) * 17, ((s * 0.414214) % 1) * 17, ((s * 0.732051) % 1) * 17];
}

/** The pattern of the gas, four numbers of 0 to 255 a cell, NOISE cells a side, that repeats (AuVolClouds::CreateCloudNoise and what it calls, src/lib/graphics/auvolclouds.cpp:34-90, :696-745). */
export const NOISE = 96;
function hash(x: number, y: number, z: number, k: number): number {
  let h = Math.imul(x, 73_856_093) ^ Math.imul(y, 19_349_663) ^ Math.imul(z, 83_492_791) ^ Math.imul(k, 2_654_435_761);
  h ^= h >>> 13;
  h = Math.imul(h, 0x5bd1e995);
  h ^= h >>> 15;
  h = Math.imul(h, 0x2c1b3c6d);
  h ^= h >>> 12;
  return (h & 0xffffff) / 16_777_216;
}

/** Adds `share` of a pattern of `freq` points a side: how near the nearest is (cells), or a smooth blend of the points' own values. */
function points(out: Float32Array, freq: number, seed: number, share: number): void {
  const lattice = [0, 1, 2].map((s) => Float32Array.from({ length: freq ** 3 }, (_, i) => hash(i % freq, Math.trunc(i / freq) % freq, Math.trunc(i / freq / freq), seed + s)));
  const [px, py, pz] = lattice as [Float32Array, Float32Array, Float32Array];
  // For each step along a side: the three cells to look at, its own first as the nearest point is mostly there, and how far their corners are.
  const cell = new Int32Array(NOISE * 3);
  const off = new Float32Array(NOISE * 3);
  for (let i = 0; i < NOISE; i++)
    for (let d = 0; d < 3; d++) {
      const v = ((i + 0.5) / NOISE) * freq;
      const c = Math.floor(v) + [0, -1, 1][d]!;
      cell[i * 3 + d] = (c + freq) % freq;
      off[i * 3 + d] = c - v;
    }
  /** How far a cell is at the least along one way, squared. */
  const least = off.map((o) => (o > 0 ? o * o : o < -1 ? (o + 1) * (o + 1) : 0));
  let o = 0;
  for (let zi = 0; zi < NOISE * 3; zi += 3)
    for (let yi = 0; yi < NOISE * 3; yi += 3)
      for (let xi = 0; xi < NOISE * 3; xi += 3) {
        let best = 1;
        for (let z = zi; z < zi + 3; z++)
          for (let y = yi; y < yi + 3; y++) {
            const away = least[z]! + least[y]!;
            if (away >= best) continue;
            const row = (cell[z]! * freq + cell[y]!) * freq;
            for (let x = xi; x < xi + 3; x++) {
              if (away + least[x]! >= best) continue;
              const i = row + cell[x]!;
              const dx = off[x]! + px[i]!;
              const dy = off[y]! + py[i]!;
              const dz = off[z]! + pz[i]!;
              const d = dx * dx + dy * dy + dz * dz;
              if (d < best) best = d;
            }
          }
        out[o++]! += (1 - Math.sqrt(best)) * share;
      }
}

function blend(out: Float32Array, freq: number, seed: number, share: number): void {
  const at = Float32Array.from({ length: freq ** 3 }, (_, i) => hash(i % freq, Math.trunc(i / freq) % freq, Math.trunc(i / freq / freq), seed));
  const from = new Int32Array(NOISE);
  const to = new Int32Array(NOISE);
  const part = new Float32Array(NOISE);
  for (let i = 0; i < NOISE; i++) {
    const v = ((i + 0.5) / NOISE) * freq;
    const t = v - Math.floor(v);
    from[i] = Math.floor(v) % freq;
    to[i] = (Math.floor(v) + 1) % freq;
    part[i] = t * t * (3 - 2 * t);
  }
  const mix = (p: number, q: number, t: number): number => p + (q - p) * t;
  let o = 0;
  for (let z = 0; z < NOISE; z++)
    for (let y = 0; y < NOISE; y++) {
      const aa = (from[z]! * freq + from[y]!) * freq;
      const ab = (from[z]! * freq + to[y]!) * freq;
      const ba = (to[z]! * freq + from[y]!) * freq;
      const bb = (to[z]! * freq + to[y]!) * freq;
      for (let x = 0; x < NOISE; x++) {
        const [l, r, t] = [from[x]!, to[x]!, part[x]!];
        const near = mix(mix(at[aa + l]!, at[aa + r]!, t), mix(at[ab + l]!, at[ab + r]!, t), part[y]!);
        const far = mix(mix(at[ba + l]!, at[ba + r]!, t), mix(at[bb + l]!, at[bb + r]!, t), part[y]!);
        out[o++]! += mix(near, far, part[z]!) * share;
      }
    }
}

export function gasPattern(): Uint8Array {
  const size = NOISE ** 3;
  const of = (make: typeof points, ...parts: [freq: number, seed: number, share: number][]): Float32Array => {
    const out = new Float32Array(size);
    for (const p of parts) make(out, ...p);
    return out;
  };
  const soft = of(blend, [4, 11, 0.5], [8, 12, 0.3], [16, 13, 0.2]);
  const w = of(points, [4, 21, 0.6], [8, 25, 0.3], [16, 29, 0.1]);
  const channels = [
    soft.map((s, i) => Math.min(1, Math.max(0, ((s - (1 - w[i]!)) / (w[i]! + 0.001)) * 0.5 + w[i]! * 0.55 + 0.1))),
    of(points, [12, 33, 0.7], [24, 37, 0.3]),
    of(points, [24, 41, 0.7], [48, 43, 0.3]),
    of(blend, [12, 51, 0.6], [24, 52, 0.4]),
  ];
  const out = new Uint8Array(size * 4);
  channels.forEach((from, c) => {
    const v = Uint8Array.from(from, (s) => s * 255);
    let [lo, hi] = [255, 0];
    for (const s of v) {
      if (s < lo) lo = s;
      if (s > hi) hi = s;
    }
    const range = hi > lo ? hi - lo : 1;
    for (let i = 0; i < size; i++) out[i * 4 + c] = Math.trunc(((v[i]! - lo) * 255) / range);
  });
  return out;
}
