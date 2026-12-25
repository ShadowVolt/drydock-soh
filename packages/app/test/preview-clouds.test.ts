// SPDX-License-Identifier: MIT
// The clouds of Preview's planets (clouds.ts, cloud-look.ts): what of them is numbers. How they look is for the eye.
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import type { PreviewWeather } from '@drydock-soh/core-rs';
import { drift, weatherUniforms } from '../src/renderer/preview/cloud-look';
import { gapAt, handOver, oldAmbient, sunsetColor, toningAt, drawTwoPictures } from '../src/renderer/preview/clouds';

const ORBIT_FT = 214_800 * 3.280839895013123;
const noise = new THREE.Data3DTexture(new Uint8Array(4), 1, 1, 1);
/** 4 by 2 cells: vapor over saturation in two of them. */
const weather: PreviewWeather = {
  wide: 4, tall: 2, logs: Float32Array.of(-3, -2, -5, -4, 80, -120, -3, -6, -3, -6, -3, -6, -3, -6, -3, -6), logRh: 0.5, cloudScale: 0.4, color: [1, 0.9, 0.8], low: 984, lift: 492, runs: [0.25, 0.125],
};

describe('the clouds', () => {
  it('go over into the ball between a tenth and three tenths of an orbit', () => {
    expect(handOver(ORBIT_FT * 0.09)).toBe(0);
    expect(handOver(ORBIT_FT * 0.2)).toBeCloseTo(0.5, 9);
    expect(handOver(ORBIT_FT * 0.31)).toBe(1);
  });

  it('are toned for an eye above their tops, and never from below or low within', () => {
    expect([toningAt(-2), toningAt(0), toningAt(0.34), toningAt(1), toningAt(40)]).toEqual([0, 0, 0, 1, 1]);
    expect(toningAt(0.675)).toBeCloseTo(0.5, 9);
  });

  it('open before a ship under them for an eye above, and stay for all else', () => {
    // The ship under them and the eye above; both above; both below.
    expect([gapAt(1, -1), gapAt(9, 7), gapAt(-1, -2)]).toEqual([1, 0, 0]);
  });

  it('keep the difference of the two logarithms on the card, and it lies near 0 where clouds are', () => {
    const t = weatherUniforms(weather, 1_000, noise).texWxL.value!;
    const levels = t.mipmaps as { data: Uint16Array; width: number; height: number }[];
    expect(levels.map((l) => [l.width, l.height])).toEqual([[4, 2], [2, 1], [1, 1]]);
    const at = (i: number): number => THREE.DataUtils.fromHalfFloat(levels[0]!.data[i]!);
    expect([at(0), at(1), at(2), at(3)]).toEqual([1, 2, -1, 0]); // less their mean of -4
  });

  it('of old have the stars\' light and twice the day\'s within the air, and the stars\' alone over it', () => {
    expect([oldAmbient(0.2, 0, 0.3), oldAmbient(0.2, 0, 1), oldAmbient(0.2, 0, -1), oldAmbient(0.2, 10_000, 1)]).toEqual([0.8, 1, 0.2, 0.2].map((x) => expect.closeTo(x, 9)));
  });

  it('drift by whole turns without end', () => {
    const u = weatherUniforms(weather, 1_000, noise);
    drift(u, weather, 6_000);
    expect(u.offWx.value.toArray()).toEqual([0.5, 0.75]);
    expect(u.wxNoiseAngle.value).toBeCloseTo(-1.5 * Math.PI, 12);
  });

  it('turn a yellow sun full yellow at dusk, and toward a blue air by half its density', () => {
    // Hue 1/6, a tenth of color; five times that.
    expect(sunsetColor([1, 1, 0.9], [1, 1, 0], 1).toArray()).toEqual([1, 1, 0.5].map((x) => expect.closeTo(x, 9)));
    // From red (0) to green (1/3), half of the way at a density of 1: yellow.
    expect(sunsetColor([1, 0, 0], [0, 1, 0], 1).toArray()).toEqual([1, 1, 0].map((x) => expect.closeTo(x, 9)));
  });
});

it('the drawing that finishes the shaders with two pictures leaves out no picture they read', () => {
  const missing: string[] = [];
  let drawn = 0;
  const render = (scene: THREE.Scene): void => {
    drawn++;
    const m = (scene.children[0] as THREE.Mesh<THREE.BufferGeometry, THREE.ShaderMaterial>).material;
    missing.push(...[...m.fragmentShader.matchAll(/uniform sampler\w+ (\w+);/g)].map((x) => x[1]!).filter((name) => !(name in m.uniforms)));
  };
  drawTwoPictures({ getRenderTarget: () => null, setRenderTarget: () => undefined, render } as unknown as THREE.WebGLRenderer);
  expect([drawn, missing]).toEqual([2, []]);
});
