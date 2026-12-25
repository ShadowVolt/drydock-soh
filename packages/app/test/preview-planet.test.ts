// SPDX-License-Identifier: MIT
// How much of the planets is drawn (planet-level.ts) and the numbers of the air (air-look.ts fillAir, OpenShoresMain@063e763 src/lib/graphics/auvolclouds.cpp:1217-1363), worked out by hand for one sun straight up.
import * as THREE from 'three';
import { describe, expect, it, vi } from 'vitest';
import type { PreviewWorld } from '@drydock-soh/core-rs';
import { AIR_TOP_FT, airUniforms, fillAir, hazeDensity, hazePass, scatterPass } from '../src/renderer/preview/air-look';
import { FarThings, type FarView } from '../src/renderer/preview/far-stage';
import { BALL_FRAGMENT, FLAT_FRAGMENT, MARCH_FRAGMENT, SPHERE_FRAGMENT } from '../src/renderer/preview/cloud-look';
import { LevelKeeper, type CloudChoice, type PlanetChoice, type Drawn, type PlanetLevel } from '../src/renderer/preview/planet-level';
import { planetPrograms } from '../src/renderer/preview/programs';

describe('the level by how pictures come', () => {
  /** `n` pictures `apart` ms from each other after `t`; `card`: what the card says of each, ms. */
  const run = (k: LevelKeeper, t: number, n: number, apart: number, o: { planets?: PlanetChoice; clouds?: CloudChoice; card?: number } = {}): { t: number; level: string } => {
    let level = '';
    for (let i = 0; i < n; i++) {
      const d = k.next((t += apart), o.planets ?? 'auto', o.clouds ?? 'old', o.card ?? null);
      level = `${d.planets} ${d.clouds}`;
    }
    return { t, level };
  };

  it('goes down by one after a second of late pictures, not in the first two, and never up', () => {
    const k = new LevelKeeper();
    let at = run(k, 0, 60, 16);
    at = run(k, at.t, 20, 50); // the beginning
    expect(at.level).toBe('full old');
    at = run(k, at.t, 40, 50);
    expect(at.level).toBe('medium old');
    at = run(k, at.t, 600, 16);
    expect(at.level).toBe('medium old');
    at = run(k, at.t, 25, 50);
    expect(at.level).toBe('simple old');
  });

  it('gives the new clouds up before the planets\' own target, and not at once', () => {
    const k = new LevelKeeper();
    let at = run(k, 0, 200, 16, { clouds: 'new' });
    const seen = [at.level];
    for (let i = 0; i < 400; i++) {
      at = run(k, at.t, 1, 40, { clouds: 'new' });
      if (at.level !== seen.at(-1)) seen.push(at.level);
    }
    expect(seen).toEqual(['full new', 'medium new', 'medium old', 'simple old']);
  });

  it('counts 45 pictures a second on a screen of 60 as late, and 55 not', () => {
    const mixed = (long: number): string => {
      const k = new LevelKeeper();
      let at = run(k, 0, 200, 16.7);
      for (let i = 0; i < 200; i++) at = run(k, run(k, at.t, long, 16.7).t, 1, 33.3);
      return at.level;
    };
    expect(mixed(2)).not.toBe('full old');
    expect(mixed(6)).toBe('full old');
  });

  it('takes a screen of 30 pictures a second as it is, but not a slow card for one: by the page\'s wait before the first picture, or by the card', () => {
    expect(run(new LevelKeeper(), 0, 300, 33.3).level).toBe('full old');
    expect(run(new LevelKeeper(), 0, 300, 60).level).toBe('simple old');
    const waited = new LevelKeeper();
    for (let t = 0; t < 100; t += 16.7) waited.waits(t);
    expect(run(waited, 200, 300, 33.3).level).not.toBe('full old');
    expect(run(new LevelKeeper(), 0, 300, 33.3, { card: 32 }).level).not.toBe('full old');
    // The page may be quick while the card falls behind.
    expect(run(new LevelKeeper(), 0, 600, 7, { card: 26 }).level).not.toBe('full old');
  });

  it('counts no pause and no single hitch, and leaves the user their choice', () => {
    const k = new LevelKeeper();
    let at = run(k, 0, 300, 16);
    at = run(k, at.t, 1, 1_900);
    expect(run(k, at.t + 60_000, 100, 16).level).toBe('full old');
    expect(run(new LevelKeeper(), 0, 300, 200, { planets: 'full', clouds: 'new' }).level).toBe('full new');
    // Simple has the old ones whatever is chosen.
    expect(run(new LevelKeeper(), 0, 1, 16, { planets: 'simple', clouds: 'new' }).level).toBe('simple old');
  });

  it('takes no second step while the shaders of the first are being built', () => {
    const k = new LevelKeeper();
    let at = run(k, 0, 60, 40);
    while (at.level === 'full old') at = run(k, at.t, 1, 40);
    for (let i = 0; i < 200; i++) {
      k.held(at.t);
      at = run(k, at.t, 1, 40);
    }
    expect(at.level).toBe('medium old');
    expect(run(k, at.t, 200, 40).level).toBe('simple old');
  });

  it('takes another choice in flight at once, and begins again from the top with it', () => {
    const k = new LevelKeeper();
    let at = run(k, 0, 300, 60);
    expect(at.level).toBe('simple old');
    at = run(k, at.t, 1, 60, { clouds: 'new' });
    expect(at.level).toBe('full new');
    at = run(k, at.t, 1, 60, { planets: 'medium', clouds: 'new' });
    expect(at.level).toBe('medium new');
  });
});

const as = (planets: PlanetLevel, clouds: CloudChoice = 'old'): Drawn => ({ planets, clouds });

describe('the far things without a stage', () => {
  const camera = new THREE.PerspectiveCamera();
  const placed = (): { round: THREE.Group; far: FarThings } => {
    const round = new THREE.Group();
    const far = new FarThings(round);
    far.view = { tanHalf: new THREE.Vector2() } as FarView;
    far.air = airUniforms();
    return { round, far };
  };

  it('ask nothing of the card at simple, and stay among the ship', () => {
    const { round, far } = placed();
    expect(far.at(as('simple')).planets).toBe('simple');
    far.before(null as unknown as THREE.WebGLRenderer, camera); // any use of it would throw
    expect(round.children).toEqual([far.group]);
  });

  it('go back among the ship, for good, when the card gives no target', () => {
    const { round, far } = placed();
    const said = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    expect(far.at(as('full')).planets).toBe('full');
    far.before({ getContext: () => { throw new Error('none'); } } as unknown as THREE.WebGLRenderer, camera);
    expect(said).toHaveBeenCalledOnce();
    said.mockRestore();
    expect(round.children).toEqual([far.group]);
    expect(far.at(as('full')).planets).toBe('simple');
  });
});

describe('another level in flight', () => {
  it('waits for its shaders where they are not built, and then comes', () => {
    const far = new FarThings(new THREE.Group());
    let there = false;
    far.ready = () => there;
    expect(far.at(as('full')).planets).toBe('simple');
    there = true;
    expect(far.at(as('full')).planets).toBe('full');
    there = false;
    expect(far.at(as('medium')).planets).toBe('medium'); // the same shaders
    expect(far.at(as('simple')).planets).toBe('medium');
  });

  it('keeps the clouds it has until the shaders of the others are built', () => {
    const far = new FarThings(new THREE.Group());
    far.at(as('full'));
    let there = false;
    far.ready = () => there;
    expect(far.at(as('full', 'new'))).toEqual(as('full'));
    there = true;
    expect(far.at(as('full', 'new'))).toEqual(as('full', 'new'));
  });

  it('asks for the shaders of the clouds that are drawn and of no others', async () => {
    const of = async (d: Drawn): Promise<string[]> => {
      const asked: string[] = [];
      const compileAsync = (o: THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>): Promise<void> => (asked.push(o.material.fragmentShader), Promise.resolve());
      const renderer = { info: { programs: [] }, debug: {}, domElement: { addEventListener: () => undefined }, getRenderTarget: () => null, setRenderTarget: () => undefined, getActiveCubeFace: () => 0, getActiveMipmapLevel: () => 0, compileAsync } as unknown as THREE.WebGLRenderer;
      await planetPrograms(renderer, new THREE.Camera(), new THREE.Scene(), d).far;
      return Object.entries({ MARCH_FRAGMENT, FLAT_FRAGMENT, BALL_FRAGMENT, SPHERE_FRAGMENT }).flatMap(([name, text]) => (asked.includes(text) ? [name] : []));
    };
    expect([await of(as('full')), await of(as('medium', 'new')), await of(as('simple'))]).toEqual([['FLAT_FRAGMENT', 'SPHERE_FRAGMENT'], ['MARCH_FRAGMENT', 'BALL_FRAGMENT'], ['SPHERE_FRAGMENT']]);
  });
});

describe('the air over a globe', () => {
  const R = 20_000;
  const globe = { name: 'g', star: 0, round: null, middle: [0, 0, 0], own: [0, 1, 0, -1, 0, 0, 0, 0, 1], radius: R, air: 0.5, sea: true, pictures: [], airColor: [195, 225, 255], water: 60, look: null };
  const moon = { ...globe, middle: [0, -50_000, 200_000], radius: 8_000, air: 0 };
  const world = { stars: [{ name: 's', middle: [0, 1e8, 0], radius: 1, color: [255, 255, 255] }], globes: [globe, moon] } as unknown as PreviewWorld;
  const view = (eye: THREE.Vector3): FarView => ({
    moment: 0, of: 0, globe, eye, light: eye, forward: new THREE.Vector3(0, 0, 1), right: new THREE.Vector3(1, 0, 0), up: new THREE.Vector3(0, 1, 0), tanHalf: new THREE.Vector2(1, 1), near: 2,
    sunWay: new THREE.Vector3(1, 0, 0), sunColor: new THREE.Vector3(1, 1, 1), wet: false, above: false, shipReach: 0,
  });

  it('has the color to the power 2.5 and 4, and the sun in the globe\'s own frame', () => {
    const u = airUniforms();
    fillAir(u, view(new THREE.Vector3(R, 0, 0)), world, 0.2); // the sun is on y in the world, which is x of its own
    const H = AIR_TOP_FT * 0.6;
    expect(u.airTint.value.z).toBeCloseTo(0.16 / H, 12);
    expect(u.airTint.value.x).toBeCloseTo((0.16 * (195 / 255) ** 2.5) / H, 12);
    expect(u.airBeta.value.x).toBeCloseTo((0.47 * (195 / 255) ** 4) / H, 12);
    expect(u.airStrength.value).toBe(1);
    expect(u.lightCount.value).toBe(1); // the moon is down
    expect(u.lightPos.value[0]!.toArray().map(Math.round)).toEqual([1e8, 0, 0]);
    expect(u.lightCol.value[0]!.x).toBeCloseTo(1, 3);
    expect(u.airGlow.value.x).toBeCloseTo(0.028, 9);
  });

  it('is halved at the ground, and the second air ends with the shell', () => {
    expect(hazeDensity(0.5, 0)).toBeCloseTo(0.625, 9);
    expect(hazeDensity(0.5, AIR_TOP_FT)).toBeCloseTo(1.25, 9);
    expect(hazeDensity(0, 0)).toBe(0);
    const [second, haze] = [scatterPass(() => null), hazePass(() => null)];
    const at = (height: number, more: Partial<FarView> = {}): FarView => ({ ...view(new THREE.Vector3(R + height, 0, 0)), ...more });
    expect([second.wants(at(0), 'medium'), second.wants(at(AIR_TOP_FT + 1), 'full'), second.wants(at(0), 'simple'), second.wants(at(0, { wet: true }), 'full')]).toEqual([true, false, false, false]);
    const old = scatterPass(() => null, () => 'old');
    expect(old.wants(at(0), 'full')).toBe(false); // the old clouds have none in the game
    expect([haze.wants(at(AIR_TOP_FT * 2), 'full'), haze.wants(at(0), 'simple'), haze.wants(at(0, { wet: true }), 'full')]).toEqual([true, false, false]);
  });
});
