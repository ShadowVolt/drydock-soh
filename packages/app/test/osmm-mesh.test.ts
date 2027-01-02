// SPDX-License-Identifier: MIT
import * as THREE from 'three';
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import {
  OSMM_HEADER_BYTES,
  OSMM_VERSION,
  parseGlbToOsmm,
  parseObjToOsmm,
  parseOsmm,
  partToOsmm,
  serializeOsmm,
  tryParseOsmm,
} from '../src/renderer/mods/osmm-mesh';

function makeMinimalGlb(): Uint8Array {
  // Single right triangle in XY plane, indexed with uint16 [0, 1, 2].
  const pos = new Float32Array([0, 0, 0, 2, 0, 0, 0, 3, 0]); // 36 bytes
  const nrm = new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]); // 36 bytes
  const uv = new Float32Array([0, 0, 1, 0, 0, 1]); // 24 bytes
  const idx = new Uint16Array([0, 1, 2]); // 6 bytes (+ 2 pad = 8 bytes)

  const binLen = 36 + 36 + 24 + 8;
  const bin = new Uint8Array(binLen);
  bin.set(new Uint8Array(pos.buffer), 0);
  bin.set(new Uint8Array(nrm.buffer), 36);
  bin.set(new Uint8Array(uv.buffer), 72);
  bin.set(new Uint8Array(idx.buffer), 96);

  const jsonObj = {
    asset: { version: '2.0' },
    bufferViews: [
      { buffer: 0, byteOffset: 0, byteLength: 36 },
      { buffer: 0, byteOffset: 36, byteLength: 36 },
      { buffer: 0, byteOffset: 72, byteLength: 24 },
      { buffer: 0, byteOffset: 96, byteLength: 6 },
    ],
    accessors: [
      { bufferView: 0, componentType: 5126, count: 3, type: 'VEC3' },
      { bufferView: 1, componentType: 5126, count: 3, type: 'VEC3' },
      { bufferView: 2, componentType: 5126, count: 3, type: 'VEC2' },
      { bufferView: 3, componentType: 5123, count: 3, type: 'SCALAR' },
    ],
    meshes: [
      {
        primitives: [
          {
            attributes: { POSITION: 0, NORMAL: 1, TEXCOORD_0: 2 },
            indices: 3,
            mode: 4,
          },
        ],
      },
    ],
  };
  const jsonRaw = new TextEncoder().encode(JSON.stringify(jsonObj));
  const jsonPad = (4 - (jsonRaw.byteLength % 4)) % 4;
  const jsonLen = jsonRaw.byteLength + jsonPad;

  const totalLen = 12 + 8 + jsonLen + 8 + binLen;
  const out = new Uint8Array(totalLen);
  const dv = new DataView(out.buffer);
  // Header: "glTF", version 2, totalLength
  out.set([0x67, 0x6c, 0x54, 0x46], 0);
  dv.setUint32(4, 2, true);
  dv.setUint32(8, totalLen, true);
  // JSON chunk
  dv.setUint32(12, jsonLen, true);
  out.set([0x4a, 0x53, 0x4f, 0x4e], 16); // "JSON"
  out.set(jsonRaw, 20);
  for (let i = 0; i < jsonPad; i++) out[20 + jsonRaw.byteLength + i] = 0x20;
  // BIN chunk
  const binOff = 20 + jsonLen;
  dv.setUint32(binOff, binLen, true);
  out.set([0x42, 0x49, 0x4e, 0x00], binOff + 4); // "BIN\0"
  out.set(bin, binOff + 8);
  return out;
}

describe('osmm-mesh OSMM v1 binary IO & importers', () => {
  it('round-trips OSMM v1 binary header, vertices, normals, UVs, indices, and AABB', () => {
    const positions = new Float32Array([-1, -2, 0, 3, -2, 0, 3, 4, 2, -1, 4, 2]);
    const normals = new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1]);
    const uvs = new Float32Array([0, 0, 1, 0, 1, 1, 0, 1]);
    const indices = new Uint32Array([0, 1, 2, 0, 2, 3]);

    const bytes = serializeOsmm({ positions, normals, uvs, indices });
    expect(bytes.byteLength).toBe(OSMM_HEADER_BYTES + 4 * 32 + 6 * 4);

    // Check exact binary header matches part_fx.cpp layout
    const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    expect(String.fromCharCode(bytes[0]!, bytes[1]!, bytes[2]!, bytes[3]!)).toBe('OSMM');
    expect(dv.getUint32(4, true)).toBe(OSMM_VERSION);
    expect(dv.getUint32(8, true)).toBe(4);
    expect(dv.getUint32(12, true)).toBe(6);

    const parsed = parseOsmm(bytes);
    expect(parsed.vertexCount).toBe(4);
    expect(parsed.indexCount).toBe(6);
    expect(parsed.triangleCount).toBe(2);
    expect([...parsed.positions]).toEqual([...positions]);
    expect([...parsed.normals]).toEqual([...normals]);
    expect([...parsed.uvs]).toEqual([...uvs]);
    expect([...parsed.indices]).toEqual([...indices]);
    expect(parsed.boundsMin).toEqual([-1, -2, 0]);
    expect(parsed.boundsMax).toEqual([3, 4, 2]);
  });

  it('rejects corrupt/truncated OSMM v1 buffers safely', () => {
    expect(tryParseOsmm(new Uint8Array([1, 2, 3]))).toBeNull();
    expect(() => parseOsmm(new TextEncoder().encode('BADM\x01\x00\x00\x00\x01\x00\x00\x00\x03\x00\x00\x00'))).toThrow(/magic/i);
    // Out-of-range index
    const buf = new Uint8Array(OSMM_HEADER_BYTES + 32 + 12);
    buf.set([0x4f, 0x53, 0x4d, 0x4d], 0);
    const dv = new DataView(buf.buffer);
    dv.setUint32(4, 1, true);
    dv.setUint32(8, 1, true);
    dv.setUint32(12, 3, true);
    dv.setUint32(OSMM_HEADER_BYTES + 32, 99, true);
    expect(() => parseOsmm(buf)).toThrow(/out of range/i);
  });

  it('parses Wavefront .obj quad (with missing normals/UVs) into OSMM v1 triangles', () => {
    const obj = [
      '# simple quad',
      'v 0 0 0',
      'v 2 0 0',
      'v 2 4 0',
      'v 0 4 0',
      'vt 0 0',
      'vt 1 0',
      'vt 1 1',
      'vt 0 1',
      'f 1/1 2/2 3/3 4/4',
    ].join('\n');

    const mesh = parseObjToOsmm(obj);
    expect(mesh.vertexCount).toBe(4);
    expect(mesh.triangleCount).toBe(2);
    expect(mesh.boundsMin).toEqual([0, 0, 0]);
    expect(mesh.boundsMax).toEqual([2, 4, 0]);
    // Synthesized flat normal should be +Z
    expect(mesh.normals[2]).toBeCloseTo(1, 5);

    const roundTrip = parseOsmm(serializeOsmm(mesh));
    expect(roundTrip.triangleCount).toBe(2);
  });

  it('parses basic glTF 2.0 .glb binary into OSMM v1', () => {
    const mesh = parseGlbToOsmm(makeMinimalGlb());
    expect(mesh.vertexCount).toBe(3);
    expect(mesh.triangleCount).toBe(1);
    // Meters and Y up in the file; feet, Y forward and Z up here. V is counted from the bottom.
    expect(mesh.boundsMin.map((v) => v + 0)).toEqual([0, 0, 0]);
    expect(mesh.boundsMax[0]).toBeCloseTo(2 / 0.3048, 4);
    expect(mesh.boundsMax[2]).toBeCloseTo(3 / 0.3048, 4);
    expect([...mesh.normals.subarray(0, 3)].map((v) => v + 0)).toEqual([0, -1, 0]);
    expect([...mesh.uvs]).toEqual([0, 1, 1, 1, 0, 0]);
  });

  it('converts a Drydock api.Part into centered OSMM v1 binary', () => {
    const doc = new api.DesignDocument(
      api.newDesign('spacecraft') as unknown as ConstructorParameters<typeof api.DesignDocument>[0],
    );
    doc.apply(
      api.commandOfEdits(
        [api.addPartOfType('Mesh', { faces: api.shapeFaces('box', [[2, 4, 6], [4, 8, 10]]) as api.Face[] })],
        'Box',
      ),
    );
    const part = doc.design.parts[0]!;
    const mesh = partToOsmm(part, { center: true });
    expect(mesh.triangleCount).toBe(12);
    expect(mesh.boundsMin).toEqual([-1, -2, -2]);
    expect(mesh.boundsMax).toEqual([1, 2, 2]);
    // Every front looks out of the box, counterclockwise as an .osmm has it.
    for (let t = 0; t < mesh.indexCount; t += 3) {
      const [a, b, c] = [0, 1, 2].map((k) => new THREE.Vector3().fromArray(mesh.positions, mesh.indices[t + k]! * 3)) as [THREE.Vector3, THREE.Vector3, THREE.Vector3];
      expect(new THREE.Triangle(a, b, c).getNormal(new THREE.Vector3()).dot(a)).toBeGreaterThan(0);
    }
    const bin = serializeOsmm(mesh);
    expect(parseOsmm(bin).triangleCount).toBe(12);
  });
});
