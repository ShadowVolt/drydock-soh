// SPDX-License-Identifier: MIT
import { expect, test, vi } from 'vitest';
import type { PreviewWorld } from '@drydock-soh/core-rs';
import { globeUniforms } from '../src/renderer/preview/flying-look';
import { groundOf, OVER_GROUND, pictureFeet, ROUGHNESS } from '../src/renderer/preview/ground-look';

const FEET_PER_METER = 3.28083989501312;

test('a picture is as wide as the core lays it', () => {
  expect(pictureFeet(6_400 * FEET_PER_METER)).toBeCloseTo(7.33, 2);
  expect(pictureFeet(2_400 * FEET_PER_METER)).toBeCloseTo(6.87, 2);
});

test('each picture is asked for once, stands as its mean until it comes, and only the full level has bumps', () => {
  const five = <T,>(x: T): T[] => [x, x, x, x, x];
  const look = { pictures: ['RockGraySmooth.png', 'DirtGray.png', 'RockGrayHeavy.png', 'RockGrayHeavy.png', 'RockGrayHeavy.png'], mean: five([0.4, 0.2, 0.6]), palette: five([0.5, 0.5, 0.5]), strength: 0.5, dry: 0, bands: [39, 236, 472], peak: 1, sea: null };
  const globe = { name: 'Example Ia', radius: 7_874, air: 0, sea: false, own: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], look } as unknown as PreviewWorld['globes'][number];
  const library = vi.fn(() => Promise.resolve({ ok: false, reason: 'missing' } as const));
  const picture = vi.fn(() => Promise.resolve(null));
  const g = groundOf(globe, globeUniforms(), { value: 2 }, { library, picture, over: () => false });
  expect(library).toHaveBeenCalledTimes(3 + OVER_GROUND.length);
  expect(picture).toHaveBeenCalledWith(ROUGHNESS);
  const [far, near] = g.materials;
  expect([far.uniforms.farNear!.value, near.uniforms.farNear!.value]).toEqual([2, 0]);
  expect(Array.from((far.uniforms.pictures!.value.image.data as Uint8Array).subarray(0, 4))).toEqual([102, 51, 153, 255]);
  const full = (): number[] => g.materials.map((m) => m.uniforms.full!.value as number);
  expect(full()).toEqual([1, 1]);
  g.level('medium');
  expect(full()).toEqual([0, 0]);
  g.dispose();
});

test('water turns what is seen through it to its own hue, and from space the sea is its picture turned to its color', () => {
  const five = <T,>(x: T): T[] => [x, x, x, x, x];
  // Example I's sea, 20 94 134 of 255.
  const color = [20, 94, 134].map((x) => x / 255);
  const sea = { tint: [0.083, 0.381, 0.545, 0.85], shallow: [0.27, 0.6, 0.71], deep: color.map((x) => x * 0.42), overFt: 126 };
  const look = { pictures: five('SandSmooth.png'), mean: five([0.5, 0.5, 0.5]), palette: five([0.5, 0.5, 0.5]), strength: 0.5, dry: 0.85, bands: [105, 210, 1_476], peak: 1, sea };
  const globe = { name: 'Example I', radius: 20_997, air: 0.5, sea: true, own: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], look } as unknown as PreviewWorld['globes'][number];
  const g = groundOf(globe, globeUniforms(), { value: 2 }, { library: () => Promise.resolve({ ok: false, reason: 'missing' } as const), picture: () => Promise.resolve(null), over: () => false });
  const of = (name: string): number[] => (g.materials[0].uniforms[name]!.value as { toArray(): number[] }).toArray();
  // WaterPlus.f.glsl: seen * mix( 1, tint, .35 ), the water's brightest channel at 1. GetTerrainLook, farView: the picture's mean, .85 of the way to the sea's color.
  [0.74, 0.9, 1].forEach((x, k) => expect(of('throughWater')[k]).toBeCloseTo(x, 1));
  [26, 95, 133].forEach((x, k) => expect(of('seaAfar')[k]! * 255).toBeCloseTo(x, -0.5));
  g.dispose();
});
