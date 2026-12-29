// SPDX-License-Identifier: MIT
// Unit tests for Preview 16-slot mod lights, particles, room light scaling, part hiding, and lit animated meshes.
import * as THREE from 'three';
import { afterEach, describe, expect, it } from 'vitest';
import type { ModLight, ModParticle } from '../src/shared/mods/protocol';
import { aboardUniforms, modLightFalloff, MOST_MOD_LIGHTS, setModLights, setRoomLightScale } from '../src/renderer/view/room-light';
import { ModEffectsManager } from '../src/renderer/preview/mod-effects';

function makeLight(slot: number, rangeFt = 20, rgb: [number, number, number] = [2, 1, 0.5]): ModLight {
  return {
    slot,
    at: [slot * 2, 0, 0],
    dir: [0, 0, -1],
    rgb,
    rangeFt,
    cosInner: 0.9,
    cosOuter: 0.7,
    aboardOnly: false,
  };
}

function makeParticle(x = 0): ModParticle {
  return {
    at: [x, 0, 0],
    vel: [1, 0, 0],
    sizeStart: 2,
    sizeEnd: 0,
    rgbaStart: 0xffaa00ff,
    rgbaEnd: 0xff000000,
    lifetime: 1.0,
    drag: 0,
    gravity: 0,
    style: 0,
  };
}

afterEach(() => {
  setModLights([]);
  setRoomLightScale(1, 1, 1);
});

describe('room-light 16-slot mod lights', () => {
  it('caps at MOST_MOD_LIGHTS (16), computes exact kL/kQ, and writes spot cone cosines', () => {
    const lights = Array.from({ length: 24 }, (_, i) => ({
      at: new THREE.Vector3(i, 0, 0),
      dir: new THREE.Vector3(0, 0, -1),
      rgb: [5.0, -1.0, 2.0] as const,
      rangeFt: 40,
      cosInner: 0.9,
      cosOuter: 0.7,
    }));
    setModLights(lights);
    const u = aboardUniforms();
    expect(MOST_MOD_LIGHTS).toBe(16);
    expect(u.alModLights.value).toBe(16);

    const { kL, kQ } = modLightFalloff(40);
    expect(kL).toBeCloseTo(2 / 40, 6);
    expect(kQ).toBeCloseTo(12 / 1600, 6);
    expect(u.alModLightColour.value[0]!.x).toBe(4);
    expect(u.alModLightColour.value[0]!.y).toBe(0);
    expect(u.alModLightColour.value[0]!.z).toBe(2);
    expect(u.alModLightColour.value[0]!.w).toBeCloseTo(kL, 6);
    expect(u.alModLightAt.value[0]!.w).toBeCloseTo(kQ, 6);
    expect(u.alModLightDir.value[0]!.w).toBeCloseTo(0.9, 6);
    expect(u.alModLightCone.value[0]!.x).toBeCloseTo(0.7, 6);
  });
});

describe('ModEffectsManager', () => {
  it('caps particle pool at 2,048 active billboards and retires expired particles', () => {
    const fx = new ModEffectsManager();
    const burst = Array.from({ length: 3000 }, (_, i) => makeParticle(i));
    fx.apply('immersion', { particles: burst }, 0);
    expect(fx.activeParticles).toBe(ModEffectsManager.MAX_PARTICLES);

    fx.tick(0.2, 200);
    expect(fx.activeParticles).toBe(ModEffectsManager.MAX_PARTICLES);
    for (let i = 1; i <= 4; i++) fx.tick(0.22, 200 + i * 220);
    expect(fx.activeParticles).toBe(0);
    fx.dispose();
  });

  it('auto-resets room light scale after 1 s and immediately on mod stop', () => {
    const fx = new ModEffectsManager();
    fx.apply('immersion', { roomLightScales: [{ roomName: '', rgb: [0, 0, 0] }] }, 1000);
    expect(fx.roomLightScale(1200)).toEqual([0, 0, 0]);
    expect(aboardUniforms().alRoomScale.value.x).toBe(0);

    // Auto-reset at t + 1000 ms.
    fx.tick(0.1, 2000);
    expect(fx.roomLightScale(2000)).toEqual([1, 1, 1]);
    expect(aboardUniforms().alRoomScale.value.x).toBe(1);

    // Clamp > 2.0 to 2.0, and reset immediately on stopMod.
    fx.apply('immersion', { roomLightScales: [{ roomName: '', rgb: [5, 0.5, 1] }] }, 3000);
    expect(fx.roomLightScale(3100)).toEqual([2, 0.5, 1]);
    // Per-room override applies only when currentRoom matches.
    fx.apply('immersion', { roomLightScales: [{ roomName: 'Bridge', rgb: [0.5, 0.25, 0.5] }] }, 3000);
    fx.setCurrentRoom('Bridge', 3100);
    expect(aboardUniforms().alRoomScale.value.x).toBe(1);
    expect(aboardUniforms().alRoomScale.value.y).toBe(0.125);
    fx.setCurrentRoom('Cargo', 3100);
    expect(aboardUniforms().alRoomScale.value.x).toBe(2);
    expect(aboardUniforms().alRoomScale.value.y).toBe(0.5);
    fx.stopMod('immersion');
    expect(fx.roomLightScale(3100)).toEqual([1, 1, 1]);
    expect(aboardUniforms().alRoomScale.value.x).toBe(1);
    fx.dispose();
  });

  it('toggles static Three.js mesh visibility and restores it immediately on mod stop', () => {
    const ship = new THREE.Group();
    const hullMesh = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshBasicMaterial());
    hullMesh.userData.partId = 42;
    hullMesh.visible = true;
    ship.add(hullMesh);

    const fx = new ModEffectsManager({ ship });
    fx.apply('part-fx', { meshes: [{ op: 'hide', partId: 42, hidden: true }] }, 0);
    expect(fx.isPartHidden(42)).toBe(true);
    expect(hullMesh.visible).toBe(false);

    fx.stopMod('part-fx');
    expect(fx.isPartHidden(42)).toBe(false);
    expect(hullMesh.visible).toBe(true);
    fx.dispose();
  });

  it('lazily extracts and animates hull part meshes on draw and disposes them on stopMod', () => {
    const ship = new THREE.Group();
    const extracted: number[] = [];
    const fx = new ModEffectsManager({
      ship,
      partMesh: (partId) => {
        extracted.push(partId);
        return {
          positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
          normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
          uvs: new Float32Array([0, 0, 1, 0, 0, 1]),
          indices: new Uint32Array([0, 1, 2]),
          materialRef: { texIndex: 0, colorTheme: null, opacity: 1, emissive: 0.25, rgba: [200, 150, 100, 255] },
        };
      },
    });
    expect(ship.children.length).toBe(0);

    const handle = 0x4000_0000 | 7;
    const mat4 = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 3, 4, 5, 1]);
    fx.apply('part-fx', { meshes: [{ op: 'draw', mesh: handle, mat4, tintRgba: 0xffffffff, emissive: 0.5 }] }, 0);
    expect(extracted).toEqual([7]);
    expect(ship.children.length).toBe(1);
    const drawn = fx.group.children.find((c) => c.name === `mod mesh part-fx ${handle}`) as THREE.Mesh | undefined;
    expect(drawn).toBeDefined();
    expect(drawn!.visible).toBe(true);
    expect(drawn!.matrix.elements[12]).toBe(3);

    fx.stopMod('part-fx');
    expect(ship.children.length).toBe(0);
    fx.dispose();
  });

  it('creates, transforms, and disposes lit custom meshes and lights cleanly', () => {
    const ship = new THREE.Group();
    const fx = new ModEffectsManager({ ship });
    const positions = new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]);
    const indices = new Uint32Array([0, 1, 2]);
    const mat4 = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 5, 6, 7, 1]);

    fx.apply(
      'part-fx',
      {
        lights: [makeLight(0, 30, [1, 2, 3])],
        meshes: [
          {
            op: 'create',
            mesh: 1,
            positions,
            normals: null,
            uvs: null,
            indices,
            textureRgba: null,
            textureW: 0,
            textureH: 0,
            emissive: 0.2,
            doubleSided: false,
          },
          { op: 'draw', mesh: 1, mat4, tintRgba: 0xffffffff, emissive: 0.5 },
        ],
      },
      0,
    );
    expect(fx.activeLights).toBe(1);
    const meshObj = fx.group.children.find((c) => c.name === 'mod mesh part-fx 1')!;
    expect(meshObj.visible).toBe(true);
    expect(meshObj.matrix.elements[12]).toBe(5);

    fx.stopMod('part-fx');
    expect(fx.activeLights).toBe(0);
    expect(fx.group.children.find((c) => c.name === 'mod mesh part-fx 1')).toBeUndefined();
    fx.dispose();
  });

  it('clones textured live partObject without disposing shared geometry or texture', () => {
    const ship = new THREE.Group();
    const sharedGeo = new THREE.BoxGeometry(1, 1, 1);
    const sharedTex = new THREE.DataTexture(new Uint8Array([255, 0, 0, 255]), 1, 1, THREE.RGBAFormat);
    const sharedMat = new THREE.MeshLambertMaterial({ map: sharedTex });
    const liveMesh = new THREE.Mesh(sharedGeo, sharedMat);
    liveMesh.userData.partId = 9;
    liveMesh.visible = false; // hidden because mod hid the static part

    let geoDisposed = 0;
    let texDisposed = 0;
    sharedGeo.addEventListener('dispose', () => {
      geoDisposed++;
    });
    sharedTex.addEventListener('dispose', () => {
      texDisposed++;
    });

    const fx = new ModEffectsManager({
      ship,
      partObject: (partId) => (partId === 9 ? liveMesh : null),
    });
    const handle = 0x4000_0000 | 9;
    const mat4 = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 2, 3, 4, 1]);
    fx.apply('part-fx', { meshes: [{ op: 'draw', mesh: handle, mat4, tintRgba: 0xffffffff, emissive: 0.25 }] }, 0);
    const cloned = fx.group.children.find((c) => c.name === `mod mesh part-fx ${handle}`) as THREE.Mesh | undefined;
    expect(cloned).toBeDefined();
    expect(cloned).not.toBe(liveMesh);
    expect(cloned!.visible).toBe(true);
    expect(cloned!.geometry).toBe(sharedGeo);
    expect(cloned!.material).not.toBe(sharedMat);
    expect((cloned!.material as THREE.MeshLambertMaterial).map).toBe(sharedTex);

    fx.stopMod('part-fx');
    expect(geoDisposed).toBe(0);
    expect(texDisposed).toBe(0);
    sharedGeo.dispose();
    sharedTex.dispose();
    sharedMat.dispose();
    fx.dispose();
  });
});
