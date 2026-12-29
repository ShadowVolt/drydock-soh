// SPDX-License-Identifier: MIT
// Exact OSMM v1 binary mesh parser/serializer, AABB computation, .obj/.glb importers,
// and Drydock part-to-OSMM exporter.
// Binary layout matches `kit/part-fx/part_fx.cpp` (`tryLoadRigMesh`) and `main/mods.ts`:
//   offset 0..3:  ASCII magic "OSMM"
//   offset 4..7:  version = 1 (u32 LE)
//   offset 8..11: vertexCount > 0 (u32 LE)
//   offset 12..15: indexCount > 0, multiple of 3 (u32 LE)
//   positions: float32[vertexCount * 3] at offset 16
//   normals:   float32[vertexCount * 3] at offset 16 + vertexCount * 12
//   uvs:       float32[vertexCount * 2] at offset 16 + vertexCount * 24
//   indices:   uint32[indexCount]       at offset 16 + vertexCount * 32
import type * as api from '@drydock-soh/core/api';

export const OSMM_MAGIC = 'OSMM';
export const OSMM_VERSION = 1;
export const OSMM_HEADER_BYTES = 16;
export const OSMM_MAX_FILE_BYTES = 2 * 1024 * 1024;
export const OSMM_MAX_PACK_TRIANGLES = 100_000;

export interface OsmmMeshData {
  readonly positions: Float32Array;
  readonly normals: Float32Array;
  readonly uvs: Float32Array;
  readonly indices: Uint32Array;
  readonly vertexCount: number;
  readonly indexCount: number;
  readonly triangleCount: number;
  readonly boundsMin: readonly [number, number, number];
  readonly boundsMax: readonly [number, number, number];
}

export function computeOsmmBounds(positions: Float32Array): {
  min: [number, number, number];
  max: [number, number, number];
} {
  if (positions.length < 3) {
    return { min: [0, 0, 0], max: [0, 0, 0] };
  }
  let minX = positions[0]!;
  let minY = positions[1]!;
  let minZ = positions[2]!;
  let maxX = minX;
  let maxY = minY;
  let maxZ = minZ;
  for (let i = 3; i + 2 < positions.length; i += 3) {
    const x = positions[i]!;
    const y = positions[i + 1]!;
    const z = positions[i + 2]!;
    if (x < minX) minX = x;
    if (y < minY) minY = y;
    if (z < minZ) minZ = z;
    if (x > maxX) maxX = x;
    if (y > maxY) maxY = y;
    if (z > maxZ) maxZ = z;
  }
  return { min: [minX, minY, minZ], max: [maxX, maxY, maxZ] };
}

function makeMeshData(
  positions: Float32Array,
  normals: Float32Array,
  uvs: Float32Array,
  indices: Uint32Array,
): OsmmMeshData {
  const vertexCount = positions.length / 3;
  const indexCount = indices.length;
  const { min, max } = computeOsmmBounds(positions);
  return {
    positions,
    normals,
    uvs,
    indices,
    vertexCount,
    indexCount,
    triangleCount: Math.floor(indexCount / 3),
    boundsMin: min,
    boundsMax: max,
  };
}

function asciiAt(bytes: Uint8Array, offset: number, len: number): string {
  let out = '';
  for (let i = 0; i < len && offset + i < bytes.byteLength; i++) {
    out += String.fromCharCode(bytes[offset + i]!);
  }
  return out;
}

/** Parses an `OSMM` v1 binary buffer into typed arrays and computed AABB. Throws on invalid data. */
export function parseOsmm(bytes: Uint8Array): OsmmMeshData {
  if (bytes.byteLength < OSMM_HEADER_BYTES) {
    throw new Error(`OSMM buffer too short (${bytes.byteLength} bytes).`);
  }
  if (asciiAt(bytes, 0, 4) !== OSMM_MAGIC) {
    throw new Error('Invalid OSMM magic header.');
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const version = view.getUint32(4, true);
  const vertexCount = view.getUint32(8, true);
  const indexCount = view.getUint32(12, true);
  if (version !== OSMM_VERSION) {
    throw new Error(`Unsupported OSMM version ${version} (expected ${OSMM_VERSION}).`);
  }
  if (vertexCount === 0 || indexCount === 0 || indexCount % 3 !== 0) {
    throw new Error(`Invalid OSMM counts (vertices=${vertexCount}, indices=${indexCount}).`);
  }
  const expectedBytes = OSMM_HEADER_BYTES + vertexCount * 32 + indexCount * 4;
  if (bytes.byteLength < expectedBytes) {
    throw new Error(`Truncated OSMM buffer (${bytes.byteLength} < ${expectedBytes} bytes).`);
  }

  const posOffset = OSMM_HEADER_BYTES;
  const nrmOffset = posOffset + vertexCount * 12;
  const uvOffset = nrmOffset + vertexCount * 12;
  const idxOffset = uvOffset + vertexCount * 8;

  const positions = new Float32Array(vertexCount * 3);
  const normals = new Float32Array(vertexCount * 3);
  const uvs = new Float32Array(vertexCount * 2);
  const indices = new Uint32Array(indexCount);

  for (let i = 0; i < positions.length; i++) {
    positions[i] = view.getFloat32(posOffset + i * 4, true);
    normals[i] = view.getFloat32(nrmOffset + i * 4, true);
  }
  for (let i = 0; i < uvs.length; i++) {
    uvs[i] = view.getFloat32(uvOffset + i * 4, true);
  }
  for (let i = 0; i < indexCount; i++) {
    const idx = view.getUint32(idxOffset + i * 4, true);
    if (idx >= vertexCount) {
      throw new Error(`OSMM index ${idx} out of range (vertexCount=${vertexCount}).`);
    }
    indices[i] = idx;
  }

  return makeMeshData(positions, normals, uvs, indices);
}

export function tryParseOsmm(bytes: Uint8Array): OsmmMeshData | null {
  try {
    return parseOsmm(bytes);
  } catch {
    return null;
  }
}

/** Serializes mesh arrays into an exact `OSMM` v1 little-endian binary buffer. */
export function serializeOsmm(
  mesh: Pick<OsmmMeshData, 'positions' | 'normals' | 'uvs' | 'indices'>,
): Uint8Array {
  const { positions, normals, uvs, indices } = mesh;
  if (positions.length === 0 || positions.length % 3 !== 0) {
    throw new Error('positions length must be a positive multiple of 3.');
  }
  const vertexCount = positions.length / 3;
  if (normals.length !== vertexCount * 3) {
    throw new Error(`normals length (${normals.length}) does not match vertexCount * 3 (${vertexCount * 3}).`);
  }
  if (uvs.length !== vertexCount * 2) {
    throw new Error(`uvs length (${uvs.length}) does not match vertexCount * 2 (${vertexCount * 2}).`);
  }
  const indexCount = indices.length;
  if (indexCount === 0 || indexCount % 3 !== 0) {
    throw new Error('indices length must be a positive multiple of 3.');
  }
  for (let i = 0; i < indexCount; i++) {
    if (indices[i]! >= vertexCount) {
      throw new Error(`Index ${indices[i]} out of range (vertexCount=${vertexCount}).`);
    }
  }

  const totalBytes = OSMM_HEADER_BYTES + vertexCount * 32 + indexCount * 4;
  const out = new Uint8Array(totalBytes);
  const view = new DataView(out.buffer);
  out[0] = 0x4f; // 'O'
  out[1] = 0x53; // 'S'
  out[2] = 0x4d; // 'M'
  out[3] = 0x4d; // 'M'
  view.setUint32(4, OSMM_VERSION, true);
  view.setUint32(8, vertexCount, true);
  view.setUint32(12, indexCount, true);

  const posOffset = OSMM_HEADER_BYTES;
  const nrmOffset = posOffset + vertexCount * 12;
  const uvOffset = nrmOffset + vertexCount * 12;
  const idxOffset = uvOffset + vertexCount * 8;

  for (let i = 0; i < positions.length; i++) {
    view.setFloat32(posOffset + i * 4, positions[i]!, true);
    view.setFloat32(nrmOffset + i * 4, normals[i]!, true);
  }
  for (let i = 0; i < uvs.length; i++) {
    view.setFloat32(uvOffset + i * 4, uvs[i]!, true);
  }
  for (let i = 0; i < indexCount; i++) {
    view.setUint32(idxOffset + i * 4, indices[i]!, true);
  }
  return out;
}

function flatNormal(
  ax: number,
  ay: number,
  az: number,
  bx: number,
  by: number,
  bz: number,
  cx: number,
  cy: number,
  cz: number,
): [number, number, number] {
  const abx = bx - ax;
  const aby = by - ay;
  const abz = bz - az;
  const acx = cx - ax;
  const acy = cy - ay;
  const acz = cz - az;
  let nx = aby * acz - abz * acy;
  let ny = abz * acx - abx * acz;
  let nz = abx * acy - aby * acx;
  const len = Math.hypot(nx, ny, nz);
  if (len > 1e-8) {
    nx /= len;
    ny /= len;
    nz /= len;
    return [nx, ny, nz];
  }
  return [0, 0, 1];
}

function resolveObjIndex(raw: string | undefined, count: number): number {
  if (!raw) return -1;
  const idx = Number.parseInt(raw, 10);
  if (!Number.isInteger(idx) || idx === 0) return -1;
  const resolved = idx > 0 ? idx - 1 : count + idx;
  return resolved >= 0 && resolved < count ? resolved : -1;
}

/** Parses Wavefront `.obj` text into `OsmmMeshData` (supports triangles, n-gons, negative indices, missing vt/vn). */
export function parseObjToOsmm(objText: string, opts: { readonly scale?: number } = {}): OsmmMeshData {
  const scale = opts.scale ?? 1;
  const rawPos: number[] = [];
  const rawUv: number[] = [];
  const rawNrm: number[] = [];

  const outPos: number[] = [];
  const outNrm: number[] = [];
  const outUv: number[] = [];
  const outIdx: number[] = [];
  const dedupe = new Map<string, number>();

  for (const rawLine of objText.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith('#')) continue;
    const parts = line.split(/\s+/);
    const cmd = parts[0]!;
    if (cmd === 'v' && parts.length >= 4) {
      rawPos.push(Number(parts[1]) * scale, Number(parts[2]) * scale, Number(parts[3]) * scale);
    } else if (cmd === 'vt' && parts.length >= 3) {
      rawUv.push(Number(parts[1]), Number(parts[2]));
    } else if (cmd === 'vn' && parts.length >= 4) {
      rawNrm.push(Number(parts[1]), Number(parts[2]), Number(parts[3]));
    } else if (cmd === 'f' && parts.length >= 4) {
      const pCount = rawPos.length / 3;
      const tCount = rawUv.length / 2;
      const nCount = rawNrm.length / 3;
      const faceCorners: { vi: number; ti: number; ni: number }[] = [];
      for (let i = 1; i < parts.length; i++) {
        const segs = parts[i]!.split('/');
        const vi = resolveObjIndex(segs[0], pCount);
        if (vi < 0) continue;
        const ti = resolveObjIndex(segs[1], tCount);
        const ni = resolveObjIndex(segs[2], nCount);
        faceCorners.push({ vi, ti, ni });
      }
      if (faceCorners.length < 3) continue;

      const emitCorner = (c: { vi: number; ti: number; ni: number }, fallbackNrm: readonly [number, number, number]): number => {
        const key = c.ni >= 0 ? `${c.vi}/${c.ti}/${c.ni}` : `${c.vi}/${c.ti}/f${fallbackNrm[0].toFixed(3)},${fallbackNrm[1].toFixed(3)},${fallbackNrm[2].toFixed(3)}`;
        const existing = dedupe.get(key);
        if (existing !== undefined) return existing;
        const outVertex = outPos.length / 3;
        outPos.push(rawPos[c.vi * 3]!, rawPos[c.vi * 3 + 1]!, rawPos[c.vi * 3 + 2]!);
        if (c.ni >= 0) {
          outNrm.push(rawNrm[c.ni * 3]!, rawNrm[c.ni * 3 + 1]!, rawNrm[c.ni * 3 + 2]!);
        } else {
          outNrm.push(fallbackNrm[0], fallbackNrm[1], fallbackNrm[2]);
        }
        if (c.ti >= 0) {
          outUv.push(rawUv[c.ti * 2]!, rawUv[c.ti * 2 + 1]!);
        } else {
          outUv.push(0, 0);
        }
        dedupe.set(key, outVertex);
        return outVertex;
      };

      const c0 = faceCorners[0]!;
      for (let i = 1; i + 1 < faceCorners.length; i++) {
        const c1 = faceCorners[i]!;
        const c2 = faceCorners[i + 1]!;
        const fn = flatNormal(
          rawPos[c0.vi * 3]!,
          rawPos[c0.vi * 3 + 1]!,
          rawPos[c0.vi * 3 + 2]!,
          rawPos[c1.vi * 3]!,
          rawPos[c1.vi * 3 + 1]!,
          rawPos[c1.vi * 3 + 2]!,
          rawPos[c2.vi * 3]!,
          rawPos[c2.vi * 3 + 1]!,
          rawPos[c2.vi * 3 + 2]!,
        );
        outIdx.push(emitCorner(c0, fn), emitCorner(c1, fn), emitCorner(c2, fn));
      }
    }
  }

  if (outIdx.length === 0) {
    throw new Error('OBJ file contains no valid triangles.');
  }
  return makeMeshData(
    new Float32Array(outPos),
    new Float32Array(outNrm),
    new Float32Array(outUv),
    new Uint32Array(outIdx),
  );
}

/* ---- Minimal glTF 2.0 `.glb` parser ---- */

interface GlbBufferView {
  readonly buffer?: number;
  readonly byteOffset?: number;
  readonly byteLength: number;
  readonly byteStride?: number;
}

interface GlbAccessor {
  readonly bufferView?: number;
  readonly byteOffset?: number;
  readonly componentType: number;
  readonly count: number;
  readonly type: string;
}

interface GlbPrimitive {
  readonly attributes?: Readonly<Record<string, number>>;
  readonly indices?: number;
  readonly mode?: number;
}

interface GlbJson {
  readonly bufferViews?: readonly GlbBufferView[];
  readonly accessors?: readonly GlbAccessor[];
  readonly meshes?: readonly { readonly primitives?: readonly GlbPrimitive[] }[];
}

function readAccessorFloats(
  bin: Uint8Array,
  views: readonly GlbBufferView[],
  accessor: GlbAccessor,
  components: number,
): Float32Array {
  if (accessor.bufferView === undefined) {
    throw new Error('glTF accessor is missing bufferView.');
  }
  if (accessor.componentType !== 5126) {
    throw new Error(`Unsupported glTF float componentType ${accessor.componentType} (expected 5126 FLOAT).`);
  }
  const bv = views[accessor.bufferView];
  if (!bv) throw new Error(`Invalid glTF bufferView index ${accessor.bufferView}.`);
  const base = (bv.byteOffset ?? 0) + (accessor.byteOffset ?? 0);
  const stride = bv.byteStride ?? components * 4;
  if (stride < components * 4 || base + (accessor.count - 1) * stride + components * 4 > bin.byteLength) {
    throw new Error('glTF float accessor exceeds BIN chunk bounds.');
  }
  const dv = new DataView(bin.buffer, bin.byteOffset, bin.byteLength);
  const out = new Float32Array(accessor.count * components);
  for (let i = 0; i < accessor.count; i++) {
    const off = base + i * stride;
    for (let c = 0; c < components; c++) {
      out[i * components + c] = dv.getFloat32(off + c * 4, true);
    }
  }
  return out;
}

function readAccessorIndices(
  bin: Uint8Array,
  views: readonly GlbBufferView[],
  accessor: GlbAccessor,
): Uint32Array {
  if (accessor.bufferView === undefined) {
    throw new Error('glTF index accessor is missing bufferView.');
  }
  const bv = views[accessor.bufferView];
  if (!bv) throw new Error(`Invalid glTF bufferView index ${accessor.bufferView}.`);
  const base = (bv.byteOffset ?? 0) + (accessor.byteOffset ?? 0);
  const compBytes =
    accessor.componentType === 5121 ? 1 : accessor.componentType === 5123 ? 2 : accessor.componentType === 5125 ? 4 : 0;
  if (compBytes === 0) {
    throw new Error(`Unsupported glTF index componentType ${accessor.componentType}.`);
  }
  const stride = bv.byteStride ?? compBytes;
  if (base + (accessor.count - 1) * stride + compBytes > bin.byteLength) {
    throw new Error('glTF index accessor exceeds BIN chunk bounds.');
  }
  const dv = new DataView(bin.buffer, bin.byteOffset, bin.byteLength);
  const out = new Uint32Array(accessor.count);
  for (let i = 0; i < accessor.count; i++) {
    const off = base + i * stride;
    out[i] =
      compBytes === 1 ? dv.getUint8(off) : compBytes === 2 ? dv.getUint16(off, true) : dv.getUint32(off, true);
  }
  return out;
}

/** Parses a basic glTF 2.0 `.glb` binary (JSON + BIN chunk triangle primitives) into `OsmmMeshData`. */
export function parseGlbToOsmm(bytes: Uint8Array): OsmmMeshData {
  if (bytes.byteLength < 20) {
    throw new Error(`GLB buffer too short (${bytes.byteLength} bytes).`);
  }
  if (asciiAt(bytes, 0, 4) !== 'glTF') {
    throw new Error('Invalid GLB magic header.');
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const version = view.getUint32(4, true);
  const totalLen = view.getUint32(8, true);
  if (version !== 2) {
    throw new Error(`Unsupported GLB version ${version} (expected 2).`);
  }
  if (totalLen > bytes.byteLength) {
    throw new Error(`Truncated GLB file (${bytes.byteLength} < ${totalLen}).`);
  }

  let jsonChunk: Uint8Array | null = null;
  let binChunk: Uint8Array | null = null;
  let cursor = 12;
  while (cursor + 8 <= totalLen) {
    const chunkLen = view.getUint32(cursor, true);
    const chunkType = asciiAt(bytes, cursor + 4, 4);
    const start = cursor + 8;
    const end = start + chunkLen;
    if (end > totalLen) throw new Error('GLB chunk exceeds declared file length.');
    if (chunkType === 'JSON') jsonChunk = bytes.subarray(start, end);
    else if (chunkType === 'BIN\0') binChunk = bytes.subarray(start, end);
    cursor = end;
  }

  if (!jsonChunk || !binChunk) {
    throw new Error('GLB file is missing required JSON or BIN chunk.');
  }
  const gltf = JSON.parse(new TextDecoder().decode(jsonChunk)) as GlbJson;
  const views = gltf.bufferViews ?? [];
  const accessors = gltf.accessors ?? [];

  const outPos: number[] = [];
  const outNrm: number[] = [];
  const outUv: number[] = [];
  const outIdx: number[] = [];

  for (const mesh of gltf.meshes ?? []) {
    for (const prim of mesh.primitives ?? []) {
      const mode = prim.mode ?? 4;
      if (mode !== 4) continue; // TRIANGLES only
      const posIdx = prim.attributes?.['POSITION'];
      if (posIdx === undefined) continue;
      const posAcc = accessors[posIdx];
      if (!posAcc || posAcc.count === 0) continue;
      const pos = readAccessorFloats(binChunk, views, posAcc, 3);

      const nrmIdx = prim.attributes?.['NORMAL'];
      const nrm = nrmIdx !== undefined && accessors[nrmIdx] ? readAccessorFloats(binChunk, views, accessors[nrmIdx]!, 3) : null;

      const uvIdx = prim.attributes?.['TEXCOORD_0'];
      const uv = uvIdx !== undefined && accessors[uvIdx] ? readAccessorFloats(binChunk, views, accessors[uvIdx]!, 2) : null;

      const primIdx =
        prim.indices !== undefined && accessors[prim.indices]
          ? readAccessorIndices(binChunk, views, accessors[prim.indices]!)
          : Uint32Array.from({ length: posAcc.count }, (_, i) => i);
      if (primIdx.length < 3 || primIdx.length % 3 !== 0) continue;

      const baseVertex = outPos.length / 3;
      const synthNrm = nrm ? null : new Float32Array(posAcc.count * 3);
      if (synthNrm) {
        for (let i = 0; i + 2 < primIdx.length; i += 3) {
          const a = primIdx[i]!;
          const b = primIdx[i + 1]!;
          const c = primIdx[i + 2]!;
          const fn = flatNormal(
            pos[a * 3]!,
            pos[a * 3 + 1]!,
            pos[a * 3 + 2]!,
            pos[b * 3]!,
            pos[b * 3 + 1]!,
            pos[b * 3 + 2]!,
            pos[c * 3]!,
            pos[c * 3 + 1]!,
            pos[c * 3 + 2]!,
          );
          for (const vi of [a, b, c]) {
            synthNrm[vi * 3] = fn[0];
            synthNrm[vi * 3 + 1] = fn[1];
            synthNrm[vi * 3 + 2] = fn[2];
          }
        }
      }

      for (let i = 0; i < posAcc.count; i++) {
        outPos.push(pos[i * 3]!, pos[i * 3 + 1]!, pos[i * 3 + 2]!);
        const srcNrm = nrm ?? synthNrm!;
        outNrm.push(srcNrm[i * 3]!, srcNrm[i * 3 + 1]!, srcNrm[i * 3 + 2]!);
        if (uv) outUv.push(uv[i * 2]!, uv[i * 2 + 1]!);
        else outUv.push(0, 0);
      }
      for (let i = 0; i < primIdx.length; i++) {
        const idx = primIdx[i]!;
        if (idx >= posAcc.count) throw new Error(`glTF index ${idx} exceeds vertex count ${posAcc.count}.`);
        outIdx.push(baseVertex + idx);
      }
    }
  }

  if (outIdx.length === 0) {
    throw new Error('GLB file contains no triangle mesh primitives.');
  }
  return makeMeshData(
    new Float32Array(outPos),
    new Float32Array(outNrm),
    new Float32Array(outUv),
    new Uint32Array(outIdx),
  );
}

/* ---- Drydock Face[] / Part converters ---- */

/** Converts Drydock `api.Face[]` triangles into `OsmmMeshData`. */
export function facesToOsmm(
  faces: readonly api.Face[],
  opts: { readonly center?: boolean; readonly offset?: readonly [number, number, number] } = {},
): OsmmMeshData {
  const outPos: number[] = [];
  const outNrm: number[] = [];
  const outUv: number[] = [];
  const outIdx: number[] = [];

  for (const face of faces) {
    for (const tri of face.tris) {
      if (tri.length < 3) continue;
      const base = outPos.length / 3;
      for (let i = 0; i < 3; i++) {
        const v = tri[i]!;
        outPos.push(v.pos[0], v.pos[1], v.pos[2]);
        outNrm.push(v.normal[0], v.normal[1], v.normal[2]);
        outUv.push(v.uv[0], v.uv[1]);
      }
      outIdx.push(base, base + 1, base + 2);
    }
  }

  if (outIdx.length === 0) {
    throw new Error('Selected geometry contains no triangles to convert to OSMM v1.');
  }

  const positions = new Float32Array(outPos);
  if (opts.center) {
    const { min, max } = computeOsmmBounds(positions);
    const cx = (min[0] + max[0]) * 0.5;
    const cy = (min[1] + max[1]) * 0.5;
    const cz = (min[2] + max[2]) * 0.5;
    for (let i = 0; i + 2 < positions.length; i += 3) {
      positions[i] = positions[i]! - cx;
      positions[i + 1] = positions[i + 1]! - cy;
      positions[i + 2] = positions[i + 2]! - cz;
    }
  } else if (opts.offset) {
    const [ox, oy, oz] = opts.offset;
    for (let i = 0; i + 2 < positions.length; i += 3) {
      positions[i] = positions[i]! + ox;
      positions[i + 1] = positions[i + 1]! + oy;
      positions[i + 2] = positions[i + 2]! + oz;
    }
  }

  return makeMeshData(positions, new Float32Array(outNrm), new Float32Array(outUv), new Uint32Array(outIdx));
}

/** Converts a Drydock `api.Part` (or multiple parts) into `OsmmMeshData`. */
export function partToOsmm(
  part: api.Part,
  opts: { readonly center?: boolean; readonly offset?: readonly [number, number, number] } = {},
): OsmmMeshData {
  return facesToOsmm(part.faces, opts);
}

export function partsToOsmm(
  parts: readonly api.Part[],
  opts: { readonly center?: boolean; readonly offset?: readonly [number, number, number] } = {},
): OsmmMeshData {
  const faces: api.Face[] = [];
  for (const p of parts) {
    for (const f of p.faces) faces.push(f);
  }
  return facesToOsmm(faces, opts);
}
