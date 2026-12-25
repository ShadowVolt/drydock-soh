// SPDX-License-Identifier: MIT
// Shaders built ahead (view/build-programs.ts): no program is asked for its names, which stops the page until it is there, before it says that it is built; and one that is broken is told.
import * as THREE from 'three';
import { expect, it } from 'vitest';
import { buildPrograms } from '../src/renderer/view/build-programs';

it('reads no names of a program that is still being built, and says which one is broken', async () => {
  const canvas = Symbol('canvas');
  let target: unknown = canvas;
  const into: boolean[] = [];
  const early: string[] = [];
  const programs: { name: string; ready: boolean; isReady(): boolean; getUniforms(): void }[] = [];
  const debug: { onShaderError: unknown } = { onShaderError: null };
  const renderer = {
    info: { programs }, debug,
    getRenderTarget: () => target, setRenderTarget: (t: unknown) => (target = t), getActiveCubeFace: () => 0, getActiveMipmapLevel: () => 0,
    compileAsync: (o: THREE.Object3D) => {
      into.push(target !== canvas);
      const p = {
        name: o.name, ready: false, isReady: () => p.ready,
        getUniforms: () => {
          if (!p.ready) early.push(p.name);
          if (p.name === 'broken') (debug.onShaderError as (...a: unknown[]) => void)({ getProgramInfoLog: () => 'no such name', getShaderInfoLog: () => '' });
        },
      };
      programs.push(p);
      return new Promise<void>((done) => setTimeout(() => ((p.ready = true), done()), 5));
    },
  } as unknown as THREE.WebGLRenderer;
  const among = new THREE.Scene();
  const of = (name: string, drawnInto: boolean): { what: THREE.Object3D; target: boolean; among: THREE.Scene } => ({ what: Object.assign(new THREE.Object3D(), { name }), target: drawnInto, among });
  expect(await buildPrograms(renderer, new THREE.Camera(), [of('a', true), of('b', false)])).toBeNull();
  expect(await buildPrograms(renderer, new THREE.Camera(), [of('broken', true)])).toBe('no such name');
  expect([into, early, target, debug.onShaderError]).toEqual([[true, false, true], [], canvas, null]);
});

it('ahead of time it builds one program at a time, and the rest at once when somebody waits', async () => {
  const waiting: (() => void)[] = [];
  const renderer = {
    info: { programs: [] }, debug: {}, getRenderTarget: () => null, setRenderTarget: () => undefined, getActiveCubeFace: () => 0, getActiveMipmapLevel: () => 0,
    compileAsync: () => new Promise<void>((done) => waiting.push(done)),
  } as unknown as THREE.WebGLRenderer;
  const pace = { hurry: false };
  const all = [1, 2, 3, 4].map(() => ({ what: new THREE.Object3D(), target: false, among: new THREE.Scene() }));
  const asked = async (): Promise<number> => (await new Promise((next) => setTimeout(next, 40)), waiting.length);
  const built = buildPrograms(renderer, new THREE.Camera(), all, pace);
  expect(await asked()).toBe(1);
  waiting[0]!();
  expect(await asked()).toBe(2);
  pace.hurry = true;
  expect(await asked()).toBe(4);
  waiting.forEach((done) => done());
  expect(await built).toBeNull();
});
