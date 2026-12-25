// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
// The game's own tables and rules in the core, held to hashes of what the game's source, its designer or a separate script
// gave when each was checked: a machine without the source still notices a change. Change one only with the source checked again.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import type * as api from '../../src/api/index';
import { inner } from '../../../../tools/test/inner';
import { sha256 } from '../../../../tools/test/soh-file';

/** The Metal, Magmium, Vulcium and Adamantine hull modules, and the three shields, by commodity id (OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:436-822). */
const HULLS = [237, 280, 281, 638], [ENERGY, KINETIC, CLOAK] = [240, 241, 242];

it('the modules and the example rounds', () => {
  expect(sha256(JSON.stringify([inner('modules.MODULES'), inner('modules.EXAMPLE_ROUNDS')]))).toBe('f0bcb3517b061460446de1803e15d89ff464cd8a9a46536edf6c77ed23f39b9d');
});

it("the rounds, and each hull's armor against each effect", () => {
  const effects = ['acid', 'suffocate', 'stun', 'poison', 'radiation', 'disease', 'electric', 'bludgeon', 'cold', 'crush', 'sonic', 'heat', 'pierce', 'implant', 'slash'];
  const armor = HULLS.flatMap((h) => ['projectile', 'area'].flatMap((m) => effects.map((e) => inner('rounds.armorAgainst', h, m, e))));
  expect(sha256(JSON.stringify([inner('rounds.ROUNDS'), armor]))).toBe('a183892efc62d4fbdb9e94a32ec6bf4ae535ff14cd1e565aa978c0eb44899bff');
});

it("the empire's flag as the game's client enlarges it", () => {
  // The hash is of the RGBA that the client's own Qt5Gui.dll (Qt 5.15.19) gives for this call.
  const flag = inner<{ w: number; h: number; px: Uint8Array }>('sampler.designerModeFlag', new Uint8Array(readFileSync(new URL('../../assets/pictures/ImperiumFlag.png', import.meta.url))));
  expect([flag.w, flag.h]).toEqual([512, 328]);
  expect(sha256(flag.px)).toBe('074a3715daf0a732e2c616cfc2c4848dab2ef8de26d43e4b03cc9f747b877d9d');
});

// ------------------------------------------------------------------ one hit in a fight

/** mulberry32, whole numbers from 0 to 2^32 - 1. */
function whole(seed: number): () => number {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), a | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return (t ^ (t >>> 14)) >>> 0;
  };
}

interface Dice { readonly first: { readonly faces: number; readonly mod: number }; readonly second: { readonly faces: number; readonly mod: number } | null }
interface Hit {
  readonly shield: readonly number[]; readonly armor: readonly number[]; readonly damage: readonly number[]; readonly crits: number;
  readonly toHull: number; readonly toSystems: number; readonly side: { readonly units: number; readonly down: number };
}
it('200 seeded hits, as a separate script written from the C++ gives them', () => {
  const QUALITIES = [1, 87, 125, 200, 252, 255], rounds = inner<readonly unknown[]>('rounds.ROUNDS');
  const next = whole(6);
  const upTo = (n: number): number => Math.floor((next() * n) / 2 ** 32);
  const pick = <T>(a: readonly T[]): T => a[upTo(a.length)]!;
  const dice = (d: { readonly faces: number; readonly mod: number }, u: number): number => 1 + Math.trunc((d.faces * u) / 2 ** 32) + d.mod;
  const critRoll = (): number => (upTo(2) === 0 ? 1 + upTo(100) : 96 + upTo(5));
  const hash = createHash('sha256');
  for (let i = 0; i < 200; i++) {
    const round = pick(rounds), quality = pick(QUALITIES), count = pick([1, 2, 13, 663, 16555, 165538]);
    const shield = pick([null, KINETIC, ENERGY, CLOAK]);
    const t = {
      hull: pick([...HULLS]), hullQ: pick(QUALITIES),
      armorLevel: Math.fround(upTo(101) / 10), structure: pick([1000, 200_000_000, 3_000_000_000]), shield, shieldQ: pick(QUALITIES),
      sideUnits: pick([3, 500, 344_869, 250_000_000]), radiusFt: 100,
    };
    const x = next(), units = upTo(8) === 0 ? 2.5 : (t.sideUnits * x) / 2 ** 32;
    const down = pick([0, 0, 5, 45]), damaged = Math.floor((t.structure * next()) / 2 ** 32);
    const onShield = upTo(4) > 0 && shield !== null;
    const crit = critRoll(), crit2 = critRoll();
    const v = { round, quality, count, rangeM: 0, powerPerVolley: 0 }, d = inner<Dice>('fight.damageDice', v);
    const a = next(), b = next();
    const h = inner<Hit>('fight.resolveHit', t, { units, down }, damaged, v, onShield, { crit, crit2, damage: dice(d.first, a), damage2: d.second ? dice(d.second, b) : 0 });
    const row = [...h.shield, ...h.armor, ...h.damage, h.crits, h.toHull, h.toSystems, h.side.units, h.side.down];
    hash.update(new Uint8Array(new Float64Array(row).buffer));
  }
  expect(hash.digest('hex')).toBe('d92183708f08f792aeaee3dc529c2591373f6634ac141190950f0ff2182dac9e');
});

// ------------------------------------------------------------------ the designer's volume sliders

function random(seed: number): () => number {
  let s = seed;
  return () => {
    s = (s + 0x6d2b79f5) | 0;
    let t = Math.imul(s ^ (s >>> 15), 1 | s);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
}

const ORDER = [
  'armor', 'bay:3', 'bay:8', 'capacitor', 'cryo', 'ftl:4', 'ftl:9', 'fuel', 'hold', 'lifeSupport', 'maneuverDrive',
  'powerPlant', 'sensors', 'shields', 'framework',
];
interface Case { a: { key: string; m3: number }[]; hull: number; held: string | null }
function cases(): Case[] {
  const rnd = random(20261220);
  const int = (n: number): number => Math.floor(rnd() * (n + 1));
  return Array.from({ length: 10_000 }, () => {
    const hull = 1 + int(10 ** (1 + int(6)));
    const spread = [0.02, 0.15, 0.6][int(2)]!;
    let a = ORDER.map((key) => ({ key, m3: rnd() < 0.25 ? 0 : int(Math.ceil(hull * spread)) }));
    if (rnd() < 0.6) a = [...inner<Shared>('volumes.fitToHull', a, hull).allocations];
    const i = int(ORDER.length - 1);
    const move = rnd();
    if (move < 0.4) a[i] = { key: a[i]!.key, m3: int(hull) };
    else if (move < 0.8) a[i] = { key: a[i]!.key, m3: a[i]!.m3 + int(400) };
    return { a, hull, held: rnd() < 0.1 ? null : a[i]!.key };
  });
}
interface Shared { readonly allocations: readonly { key: string; m3: number }[] }
it("the slider rule on 10,000 seeded cases, which a transcription of the game's loop gave alike", () => {
  // OpenShoresMain@1c4a45c src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:1064-1434.
  const h = createHash('sha256');
  for (const c of cases()) h.update(inner<Shared>('volumes.rebalance', c.a, c.hull, c.held).allocations.map((x) => x.m3).join(',') + '\n');
  expect(h.digest('hex').slice(0, 16)).toBe('f5150ef824d9bb2e');
});
