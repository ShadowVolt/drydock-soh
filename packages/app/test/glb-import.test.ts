// SPDX-License-Identifier: MIT
// What Blender exported, in the app: the Model Pack builder's import against convert-glb of Drydock Mods, and rigs and clips
// on Preview's own players against what Blender says of them. The files of test/glb come from Drydock Mods: the .glb files and
// expected.json from tests/fixtures/blender, and from `osm-sdk.mjs convert-glb` the .osmm files (rig-static.osmm with --static)
// and, at --fps 24 --no-loop, the .osma files.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import type { FigureArchetypeOut } from '@drydock-soh/core-rs';
import { parseGlbToOsmm, parseOsmm, parseOsmmV2 } from '../src/renderer/mods/osmm-mesh';
import { ModActors } from '../src/renderer/preview/mod-actors';
import { ModEffectsManager } from '../src/renderer/preview/mod-effects';

type Point = readonly [number, number, number];
interface Moves { readonly rest: readonly Point[]; readonly frames: Readonly<Record<string, readonly Point[]>> }

const file = (name: string): Uint8Array => new Uint8Array(readFileSync(join(import.meta.dirname, 'glb', name)));
const expected = JSON.parse(new TextDecoder().decode(file('expected.json'))) as {
  rig: Moves;
  body: { actions: Record<'arm_up' | 'crouch', Moves & { turned: Record<string, readonly Point[]> }> };
};
const feet = (p: Point): Point => [p[0] / 0.3048, p[1] / 0.3048, p[2] / 0.3048];
const distance = (a: Point, b: Point): number => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
const place = (m: ArrayLike<number>, o: number, p: Point): Point =>
  [0, 4, 8].map((r) => m[o + r]! * p[0] + m[o + r + 1]! * p[1] + m[o + r + 2]! * p[2] + m[o + r + 3]!) as unknown as Point;

const IDENTITY = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];
const actor = (archetype: number, clip: number, phase: number) => ({
  frameKind: 1,
  frameHandle: 1,
  instances: [{
    actorId: 1, archetype, xform: Float32Array.from(IDENTITY), clipA: clip, clipB: 0, phaseA: phase, phaseB: 0, blend: 0,
    headYaw: 0, headPitch: 0, tintRgba: 0xffffffff, light: [1, 1, 1, 1] as const, propMesh: 0, flags: 0,
  }],
});

describe('.glb files from Blender', () => {
  it.each([['static.glb', 'static.osmm'], ['uv.glb', 'uv.osmm'], ['rig.glb', 'rig-static.osmm']])('import %s as convert-glb does', (glb, osmm) => {
    const got = parseGlbToOsmm(file(glb));
    const want = parseOsmm(file(osmm));
    expect([...got.indices]).toEqual([...want.indices]);
    for (const key of ['positions', 'normals', 'uvs'] as const) {
      expect(got[key].length).toBe(want[key].length);
      got[key].forEach((v, i) => expect(Math.abs(v - want[key][i]!), `${key} ${i}`).toBeLessThan(1e-4));
    }
  });

  it('play a rig of one\'s own in Preview as in Blender', () => {
    const actors = new ModActors({ scene: { addToRun: () => undefined } });
    const rig = parseOsmmV2(file('rig.osmm'));
    expect(actors.registerRigArchetype(1, file('rig.osmm'))).toBe(1);
    expect(actors.registerClip(1, file('swing.osma'), 'swing.osma')).toBe(1);
    const pointsAt = (clip: number, frame: number): Point[] => {
      actors.applyBatches('m', [actor(1, clip, (frame - 1) / 24)]);
      actors.draw();
      const row = actors.getInstanceRowSnapshot(1)!;
      return Array.from({ length: rig.vertexCount }, (_, v) => {
        const at: [number, number, number] = [0, 0, 0];
        for (let k = 0; k < 4; k++) {
          const q = place(row, rig.boneIdx[v * 4 + k]! * 12, [rig.positions[v * 3]!, rig.positions[v * 3 + 1]!, rig.positions[v * 3 + 2]!]);
          for (const i of [0, 1, 2] as const) at[i] += (rig.boneWt[v * 4 + k]! / 255) * q[i];
        }
        return at;
      });
    };
    const rest = pointsAt(0, 1);
    for (const [frame, moved] of Object.entries(expected.rig.frames)) {
      const now = pointsAt(1, Number(frame));
      expected.rig.rest.forEach((r, i) => {
        const off = rest.flatMap((p, v) => (distance(p, feet(r)) < 2e-3 ? [distance(now[v]!, feet(moved[i]!))] : []));
        expect(Math.min(...off), `point ${i}, frame ${frame}`).toBeLessThan(0.02);
      });
    }
    actors.dispose();
  });

  it.each(['arm_up', 'crouch'] as const)('play the clip %s of the standard body in Preview as posed in Blender', async (name) => {
    const slots: Record<string, readonly [slot: number, at: Point]> = {
      torso_waist: [2, [0, 0, 2.86]], torso_1: [1, [0, 0, 2.86]], torso_2: [0, [0, 0, 4.08]], neck_0_0: [8, [0, 0, 4.7]], head_0: [7, [0, 0, 5.3]],
      arm_p0_left_upper: [25, [-0.82, 0, 4.55]], arm_p0_left_fore: [24, [-0.82, 0, 3.6]], arm_p0_left_hand: [23, [-0.82, 0, 2.65]],
      arm_p0_right_upper: [28, [0.82, 0, 4.55]], arm_p0_right_fore: [27, [0.82, 0, 3.6]], arm_p0_right_hand: [26, [0.82, 0, 2.65]],
      leg_p0_left_thigh: [43, [-0.38, 0, 2.95]], leg_p0_left_calf: [42, [-0.38, 0, 1.63]], leg_p0_left_foot: [41, [-0.38, 0, 0.3]],
      leg_p0_right_thigh: [46, [0.38, 0, 2.95]], leg_p0_right_calf: [45, [0.38, 0, 1.63]], leg_p0_right_foot: [44, [0.38, 0, 0.3]],
    };
    const restBones = Float32Array.from({ length: 61 * 12 }, (_, i) => IDENTITY[i % 12]!);
    const jointPivots = new Float32Array(61 * 3);
    for (const [slot, at] of Object.values(slots)) jointPivots.set(at, slot * 3);
    jointPivots.set([0, 0, 4.7], 9 * 3);
    const actors = new ModActors({
      scene: { addToRun: () => undefined },
      figureArchetype: async () => ({
        ok: true,
        archetype: {
          speciesKey: 'human', outfitKind: 0, skinType: 2, skinFamily: 0, mappedFromDna4: false, mask: '', skins: [],
          restBones, hipHeight: 2.86, jointPivots, torsoBack: 3, torsoWaist: 2, neckCount: 1, headCount: 1,
          headPivot: Float32Array.of(0, 0, 5.3), footOfNeck: Float32Array.of(0, 0, 5.3), hasNeck: true,
        } as unknown as FigureArchetypeOut,
        pictures: {},
      }),
    });
    expect(await actors.registerSpeciesArchetype(1, 'human', 0, 'default')).toBe(1);
    expect(actors.registerClip(1, file(`${name}.osma`), `${name}.osma`)).toBe(1);
    actors.applyBatches('m', [actor(1, 1, 1)]);
    actors.draw();
    const row = actors.getInstanceRowSnapshot(1)!;
    for (const [bone, rows] of Object.entries(expected.body.actions[name].turned)) {
      const o = slots[bone]![0] * 12;
      rows.flat().forEach((v, i) => expect(row[o + Math.floor(i / 3) * 4 + (i % 3)]!, `${bone} ${i}`).toBeCloseTo(v, 2));
    }
    actors.dispose();
  });
});

describe('parseGlbToOsmm accessor bounds', () => {
  function buildGlb(gltf: object, binBytes: Uint8Array): Uint8Array {
    const jsonRaw = new TextEncoder().encode(JSON.stringify(gltf));
    const jsonPad = (4 - (jsonRaw.byteLength % 4)) % 4;
    const jsonChunkLen = jsonRaw.byteLength + jsonPad;
    const binPad = (4 - (binBytes.byteLength % 4)) % 4;
    const binChunkLen = binBytes.byteLength + binPad;
    const total = 12 + 8 + jsonChunkLen + 8 + binChunkLen;
    const out = new Uint8Array(total);
    const dv = new DataView(out.buffer);
    out.set([0x67, 0x6c, 0x54, 0x46], 0); // "glTF"
    dv.setUint32(4, 2, true);
    dv.setUint32(8, total, true);
    dv.setUint32(12, jsonChunkLen, true);
    out.set([0x4a, 0x53, 0x4f, 0x4e], 16); // "JSON"
    out.set(jsonRaw, 20);
    for (let i = 0; i < jsonPad; i++) out[20 + jsonRaw.byteLength + i] = 0x20;
    const binStart = 20 + jsonChunkLen;
    dv.setUint32(binStart, binChunkLen, true);
    out.set([0x42, 0x49, 0x4e, 0x00], binStart + 4); // "BIN\0"
    out.set(binBytes, binStart + 8);
    return out;
  }

  it('rejects an accessor that exceeds bufferView.byteLength even when inside BIN chunk', () => {
    const bin = new Uint8Array(64);
    const glb = buildGlb({
      scenes: [{ nodes: [0] }],
      nodes: [{ mesh: 0 }],
      meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }],
      bufferViews: [{ buffer: 0, byteOffset: 0, byteLength: 12 }],
      accessors: [{ bufferView: 0, componentType: 5126, count: 3, type: 'VEC3' }],
    }, bin);
    expect(() => parseGlbToOsmm(glb)).toThrow('glTF accessor exceeds BIN chunk bounds.');
  });

  it('handles a count === 0 accessor without reading past bufferView bounds', () => {
    const bin = new Uint8Array(48);
    const dv = new DataView(bin.buffer);
    // 3 vertices (36 bytes) at offset 0, plus 3 u16 indices (6 bytes) at offset 36.
    dv.setFloat32(12, 1, true);
    dv.setFloat32(28, 1, true);
    dv.setUint16(36, 0, true);
    dv.setUint16(38, 1, true);
    dv.setUint16(40, 2, true);
    const glb = buildGlb({
      scenes: [{ nodes: [0] }],
      nodes: [{ mesh: 0 }],
      meshes: [{
        primitives: [
          { attributes: { POSITION: 0 }, indices: 1 },
          { attributes: { POSITION: 2 } },
        ],
      }],
      bufferViews: [
        { buffer: 0, byteOffset: 0, byteLength: 36 },
        { buffer: 0, byteOffset: 36, byteLength: 6 },
        { buffer: 0, byteOffset: 48, byteLength: 0 },
      ],
      accessors: [
        { bufferView: 0, componentType: 5126, count: 3, type: 'VEC3' },
        { bufferView: 1, componentType: 5123, count: 3, type: 'SCALAR' },
        { bufferView: 2, componentType: 5126, count: 0, type: 'VEC3' },
      ],
    }, bin);
    const got = parseGlbToOsmm(glb);
    expect(got.vertexCount).toBe(3);
    expect(got.indexCount).toBe(3);
  });
});

describe('a picture on a mod\'s mesh in Preview', () => {
  it('has its bottom row at v = 0, and is handed over top row first', () => {
    const fx = new ModEffectsManager({ ship: new THREE.Group() });
    const picture = Uint8Array.of(1, 1, 1, 255, 2, 2, 2, 255);
    fx.apply('m', {
      meshes: [{
        op: 'create', mesh: 1, positions: new Float32Array(9), normals: null, uvs: new Float32Array(6), indices: Uint32Array.of(0, 1, 2),
        textureRgba: picture, textureW: 1, textureH: 2, emissive: 0, doubleSided: false,
      }],
    }, 0);
    const mesh = fx.group.children.find((c) => c.name === 'mod mesh m 1') as THREE.Mesh<THREE.BufferGeometry, THREE.MeshLambertMaterial>;
    const map = mesh.material.map as THREE.DataTexture;
    expect([...(map.image.data as Uint8Array)]).toEqual([...picture]);
    expect(map.flipY).toBe(true);
    fx.dispose();
  });
});
