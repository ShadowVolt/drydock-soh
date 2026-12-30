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
import {
  MAX_ASSET_FILE_BYTES,
  MAX_OSMM_JOINTS,
  MAX_OSMM_RIG_TRIS,
} from '../../shared/mods/limits';

export const OSMM_MAGIC = 'OSMM';
export const OSMM_VERSION = 1;
export const OSMM_V2_VERSION = 2;
export const OSMM_HEADER_BYTES = 16;
export const OSMM_V2_HEADER_BYTES = 24;
export const OSMM_JOINT_NAME_BYTES = 32;
export const OSMM_JOINT_RECORD_BYTES = 124;
export const OSMM_MAX_CLIPS = 64;
export const OSMM_MAX_CLIP_NAME_BYTES = 127;
export const OSMM_MAX_FILE_BYTES = MAX_ASSET_FILE_BYTES;
export const OSMM_MAX_JOINTS = MAX_OSMM_JOINTS;
export const OSMM_MAX_RIG_TRIANGLES = MAX_OSMM_RIG_TRIS;
export const OSMM_MAX_PACK_TRIANGLES = 200_000;

export interface OsmmV2Joint {
  readonly name: string;
  readonly parentIndex: number;
  readonly invBind: Float32Array;
  readonly restPos: Float32Array;
  readonly restRot: Float32Array;
  readonly restScale: Float32Array;
}

export interface OsmmV2RigData {
  readonly positions: Float32Array;
  readonly normals: Float32Array;
  readonly uvs: Float32Array;
  readonly indices: Uint32Array;
  readonly boneIdx: Uint8Array;
  readonly boneWt: Uint8Array;
  readonly joints: readonly OsmmV2Joint[];
  readonly clipNames: readonly string[];
}

export interface OsmmV2MeshData extends OsmmV2RigData {
  readonly version: 2;
  readonly vertexCount: number;
  readonly indexCount: number;
  readonly triangleCount: number;
  readonly jointCount: number;
  readonly clipCount: number;
  readonly boundsMin: readonly [number, number, number];
  readonly boundsMax: readonly [number, number, number];
}

export type OsmmParsedMesh = (OsmmMeshData & { readonly version: 1 }) | OsmmV2MeshData;

export interface OsmmValidationResult {
  readonly ok: boolean;
  readonly error?: string;
  readonly errors: readonly string[];
  readonly version?: 1 | 2;
  readonly vertexCount?: number;
  readonly indexCount?: number;
  readonly triangleCount?: number;
  readonly jointCount?: number;
  readonly clipCount?: number;
}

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

const OSMM_UTF8_DEC = new TextDecoder('utf-8', { fatal: true });
const OSMM_UTF8_ENC = new TextEncoder();

function readFixedName(bytes: Uint8Array, offset: number, width: number, label: string): string {
  const endRel = bytes.subarray(offset, offset + width).indexOf(0);
  if (endRel < 0) throw new Error(`${label}: missing NUL terminator`);
  if (endRel === 0) throw new Error(`${label}: empty name`);
  for (let i = endRel + 1; i < width; i++) {
    if (bytes[offset + i] !== 0) throw new Error(`${label}: non-NUL trailing byte`);
  }
  return OSMM_UTF8_DEC.decode(bytes.subarray(offset, offset + endRel));
}

function writeFixedName(bytes: Uint8Array, offset: number, width: number, name: string, label: string): void {
  if (!name) throw new Error(`${label}: empty name`);
  const enc = OSMM_UTF8_ENC.encode(name);
  if (enc.length === 0 || enc.length >= width || enc.includes(0)) {
    throw new Error(`${label}: invalid UTF-8 name length (${enc.length})`);
  }
  bytes.fill(0, offset, offset + width);
  bytes.set(enc, offset);
}

function validateJointParents(parents: Int16Array): string[] {
  const errors: string[] = [];
  const count = parents.length;
  for (let i = 0; i < count; i++) {
    const p = parents[i]!;
    if (p === -1) continue;
    if (p < -1 || p >= count) {
      errors.push(`joint[${i}]: parent_index ${p} out of range (-1..${count - 1})`);
      continue;
    }
    if (p === i) {
      errors.push(`joint[${i}]: parent_index self-cycle`);
      continue;
    }
    const seen = new Set<number>([i]);
    let cur = p;
    let cycled = false;
    while (cur >= 0 && cur < count) {
      if (seen.has(cur)) {
        cycled = true;
        break;
      }
      seen.add(cur);
      cur = parents[cur]!;
    }
    if (cycled) errors.push(`joint[${i}]: joint parent cycle detected`);
    else if (p > i) errors.push(`joint[${i}]: parent_index ${p} >= ${i} (must be topologically ordered)`);
  }
  return errors;
}

/** Validates an `.osmm` v1 (static) or v2 (skeletal) binary buffer without throwing on hostile inputs. */
export function validateOsmm(bytes: Uint8Array): OsmmValidationResult {
  if (bytes.byteLength > OSMM_MAX_FILE_BYTES) {
    const msg = `OSMM file size ${bytes.byteLength} exceeds ${OSMM_MAX_FILE_BYTES} byte limit.`;
    return { ok: false, error: msg, errors: [msg] };
  }
  if (bytes.byteLength < OSMM_HEADER_BYTES) {
    const msg = `OSMM buffer too short (${bytes.byteLength} bytes).`;
    return { ok: false, error: msg, errors: [msg] };
  }
  if (asciiAt(bytes, 0, 4) !== OSMM_MAGIC) {
    return { ok: false, error: 'Invalid OSMM magic header.', errors: ['Invalid OSMM magic header.'] };
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const version = view.getUint32(4, true);
  const vertexCount = view.getUint32(8, true);
  const indexCount = view.getUint32(12, true);
  if (vertexCount === 0 || indexCount < 3 || indexCount % 3 !== 0) {
    const msg = `Invalid OSMM counts (vertices=${vertexCount}, indices=${indexCount}).`;
    return { ok: false, error: msg, errors: [msg] };
  }
  const tris = indexCount / 3;
  const errors: string[] = [];

  if (version === OSMM_VERSION) {
    if (tris > OSMM_MAX_PACK_TRIANGLES) {
      errors.push(`OSMM v1 triangle count ${tris} exceeds pack limit of ${OSMM_MAX_PACK_TRIANGLES}.`);
    }
    const need = OSMM_HEADER_BYTES + vertexCount * 32 + indexCount * 4;
    if (bytes.byteLength < need) errors.push(`Truncated OSMM v1 buffer (${bytes.byteLength} < ${need}).`);
    else if (bytes.byteLength > need) errors.push(`Unexpected trailing bytes in OSMM v1 (${bytes.byteLength} > ${need}).`);
    if (errors.length === 0) {
      let ptr = OSMM_HEADER_BYTES;
      for (let i = 0; i < vertexCount * 8; i++, ptr += 4) {
        if (!Number.isFinite(view.getFloat32(ptr, true))) {
          errors.push(`OSMM v1 non-finite vertex attribute at ${i}.`);
          break;
        }
      }
      for (let i = 0; i < indexCount; i++, ptr += 4) {
        if (view.getUint32(ptr, true) >= vertexCount) {
          errors.push(`OSMM v1 index ${i} out of range.`);
          break;
        }
      }
    }
    return errors.length === 0
      ? { ok: true, errors: [], version: 1, vertexCount, indexCount, triangleCount: tris, jointCount: 0, clipCount: 0 }
      : { ok: false, error: errors[0], errors };
  }

  if (version !== OSMM_V2_VERSION) {
    const msg = `Unsupported OSMM version ${version} (expected 1 or 2).`;
    return { ok: false, error: msg, errors: [msg] };
  }
  if (bytes.byteLength < OSMM_V2_HEADER_BYTES) {
    const msg = `OSMM v2 header truncated (${bytes.byteLength} < ${OSMM_V2_HEADER_BYTES}).`;
    return { ok: false, error: msg, errors: [msg] };
  }
  const jointCount = view.getUint32(16, true);
  const clipCount = view.getUint32(20, true);
  if (jointCount < 1 || jointCount > OSMM_MAX_JOINTS) {
    errors.push(`OSMM v2 joint count ${jointCount} out of range (1..${OSMM_MAX_JOINTS}).`);
  }
  if (clipCount > OSMM_MAX_CLIPS) {
    errors.push(`OSMM v2 clip count ${clipCount} exceeds ${OSMM_MAX_CLIPS}.`);
  }
  if (tris > OSMM_MAX_RIG_TRIANGLES) {
    errors.push(`OSMM v2 triangle count ${tris} exceeds skeletal rig limit of ${OSMM_MAX_RIG_TRIANGLES}.`);
  }
  if (errors.length > 0) return { ok: false, error: errors[0], errors };

  const fixedNeed = OSMM_V2_HEADER_BYTES + vertexCount * 32 + indexCount * 4 + vertexCount * 8 + jointCount * OSMM_JOINT_RECORD_BYTES;
  if (bytes.byteLength < fixedNeed) {
    const msg = `Truncated OSMM v2 buffer (${bytes.byteLength} < ${fixedNeed}).`;
    return { ok: false, error: msg, errors: [msg] };
  }

  let ptr = OSMM_V2_HEADER_BYTES;
  for (let i = 0; i < vertexCount * 8; i++, ptr += 4) {
    if (!Number.isFinite(view.getFloat32(ptr, true))) {
      errors.push(`OSMM v2 non-finite vertex attribute at ${i}.`);
      break;
    }
  }
  ptr = OSMM_V2_HEADER_BYTES + vertexCount * 32;
  for (let i = 0; i < indexCount; i++, ptr += 4) {
    if (view.getUint32(ptr, true) >= vertexCount) {
      errors.push(`OSMM v2 triangle index ${i} out of range.`);
      break;
    }
  }

  const boneIdxOff = OSMM_V2_HEADER_BYTES + vertexCount * 32 + indexCount * 4;
  const boneWtOff = boneIdxOff + vertexCount * 4;
  for (let v = 0; v < vertexCount; v++) {
    for (let k = 0; k < 4; k++) {
      if (bytes[boneIdxOff + v * 4 + k]! >= jointCount) {
        errors.push(`OSMM v2 vertex ${v} bone_idx[${k}] out of range.`);
        v = vertexCount;
        break;
      }
    }
  }
  // Strict normalized sum === 255 invariant.
  for (let v = 0; v < vertexCount; v++) {
    const o = boneWtOff + v * 4;
    const sum = bytes[o]! + bytes[o + 1]! + bytes[o + 2]! + bytes[o + 3]!;
    if (sum !== 255) {
      errors.push(`OSMM v2 vertex ${v} bone weights sum to ${sum} (expected 255).`);
      break;
    }
  }

  const jointsOff = boneWtOff + vertexCount * 4;
  const parents = new Int16Array(jointCount);
  for (let j = 0; j < jointCount; j++) {
    const jo = jointsOff + j * OSMM_JOINT_RECORD_BYTES;
    try {
      readFixedName(bytes, jo, OSMM_JOINT_NAME_BYTES, `joint[${j}].name`);
    } catch (e) {
      errors.push(e instanceof Error ? e.message : String(e));
    }
    parents[j] = view.getInt16(jo + 32, true);
    if (view.getInt16(jo + 34, true) !== 0) {
      errors.push(`joint[${j}]: reserved field must be 0.`);
    }
    for (let k = 0; k < 12; k++) {
      if (!Number.isFinite(view.getFloat32(jo + 36 + k * 4, true))) {
        errors.push(`joint[${j}]: inv_bind[${k}] is not finite.`);
        break;
      }
    }
    for (let k = 0; k < 10; k++) {
      if (!Number.isFinite(view.getFloat32(jo + 84 + k * 4, true))) {
        errors.push(`joint[${j}]: rest TRS float[${k}] is not finite.`);
        break;
      }
    }
  }
  errors.push(...validateJointParents(parents));

  let cPtr = jointsOff + jointCount * OSMM_JOINT_RECORD_BYTES;
  for (let c = 0; c < clipCount; c++) {
    const rel = bytes.subarray(cPtr).indexOf(0);
    if (rel < 0) {
      errors.push(`OSMM v2 clip_names[${c}] missing NUL terminator.`);
      cPtr = -1;
      break;
    }
    if (rel === 0 || rel > OSMM_MAX_CLIP_NAME_BYTES) {
      errors.push(`OSMM v2 clip_names[${c}] length ${rel} invalid.`);
    } else {
      try {
        OSMM_UTF8_DEC.decode(bytes.subarray(cPtr, cPtr + rel));
      } catch {
        errors.push(`OSMM v2 clip_names[${c}] invalid UTF-8.`);
      }
    }
    cPtr += rel + 1;
  }
  if (cPtr !== -1 && cPtr !== bytes.byteLength) {
    errors.push(`Unexpected trailing bytes in OSMM v2 (${bytes.byteLength - cPtr}).`);
  }

  return errors.length === 0
    ? { ok: true, errors: [], version: 2, vertexCount, indexCount, triangleCount: tris, jointCount, clipCount }
    : { ok: false, error: errors[0], errors };
}

/** Parses and validates an `.osmm` v2 skeletal rig. Throws on invalid/hostile input. */
export function parseOsmmV2(bytes: Uint8Array): OsmmV2MeshData {
  const check = validateOsmm(bytes);
  if (!check.ok) throw new Error(check.error ?? 'Invalid OSMM v2 file.');
  if (check.version !== 2) throw new Error(`Expected OSMM v2, got v${check.version}.`);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const vertexCount = check.vertexCount!;
  const indexCount = check.indexCount!;
  const jointCount = check.jointCount!;
  const clipCount = check.clipCount!;

  let ptr = OSMM_V2_HEADER_BYTES;
  const positions = new Float32Array(vertexCount * 3);
  const normals = new Float32Array(vertexCount * 3);
  const uvs = new Float32Array(vertexCount * 2);
  for (let i = 0; i < positions.length; i++, ptr += 4) positions[i] = view.getFloat32(ptr, true);
  for (let i = 0; i < normals.length; i++, ptr += 4) normals[i] = view.getFloat32(ptr, true);
  for (let i = 0; i < uvs.length; i++, ptr += 4) uvs[i] = view.getFloat32(ptr, true);
  const indices = new Uint32Array(indexCount);
  for (let i = 0; i < indexCount; i++, ptr += 4) indices[i] = view.getUint32(ptr, true);
  const boneIdx = new Uint8Array(bytes.slice(ptr, ptr + vertexCount * 4));
  ptr += vertexCount * 4;
  const boneWt = new Uint8Array(bytes.slice(ptr, ptr + vertexCount * 4));
  ptr += vertexCount * 4;

  const joints: OsmmV2Joint[] = [];
  for (let j = 0; j < jointCount; j++) {
    const jo = ptr + j * OSMM_JOINT_RECORD_BYTES;
    const name = readFixedName(bytes, jo, OSMM_JOINT_NAME_BYTES, `joint[${j}].name`);
    const parentIndex = view.getInt16(jo + 32, true);
    const invBind = new Float32Array(12);
    for (let k = 0; k < 12; k++) invBind[k] = view.getFloat32(jo + 36 + k * 4, true);
    const restPos = new Float32Array(3);
    for (let k = 0; k < 3; k++) restPos[k] = view.getFloat32(jo + 84 + k * 4, true);
    const restRot = new Float32Array(4);
    for (let k = 0; k < 4; k++) restRot[k] = view.getFloat32(jo + 96 + k * 4, true);
    const restScale = new Float32Array(3);
    for (let k = 0; k < 3; k++) restScale[k] = view.getFloat32(jo + 112 + k * 4, true);
    joints.push({ name, parentIndex, invBind, restPos, restRot, restScale });
  }
  ptr += jointCount * OSMM_JOINT_RECORD_BYTES;

  const clipNames: string[] = [];
  for (let c = 0; c < clipCount; c++) {
    const rel = bytes.subarray(ptr).indexOf(0);
    clipNames.push(OSMM_UTF8_DEC.decode(bytes.subarray(ptr, ptr + rel)));
    ptr += rel + 1;
  }

  const { min, max } = computeOsmmBounds(positions);
  return {
    version: 2,
    positions,
    normals,
    uvs,
    indices,
    boneIdx,
    boneWt,
    joints,
    clipNames,
    vertexCount,
    indexCount,
    triangleCount: Math.floor(indexCount / 3),
    jointCount,
    clipCount,
    boundsMin: min,
    boundsMax: max,
  };
}

/** Parses either `.osmm` v1 (static) or `.osmm` v2 (skeletal). */
export function parseOsmmAny(bytes: Uint8Array): OsmmParsedMesh {
  if (bytes.byteLength >= 8) {
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    if (view.getUint32(4, true) === OSMM_V2_VERSION) return parseOsmmV2(bytes);
  }
  return { ...parseOsmm(bytes), version: 1 };
}

/** Serializes a skeletal rig into an exact `.osmm` v2 little-endian binary buffer. */
export function serializeOsmmV2(rig: OsmmV2RigData): Uint8Array {
  const { positions, normals, uvs, indices, boneIdx, boneWt, joints, clipNames } = rig;
  if (positions.length === 0 || positions.length % 3 !== 0) {
    throw new Error('positions length must be a positive multiple of 3.');
  }
  const vertexCount = positions.length / 3;
  if (normals.length !== vertexCount * 3 || uvs.length !== vertexCount * 2) {
    throw new Error('normals/uvs lengths do not match vertexCount.');
  }
  if (indices.length < 3 || indices.length % 3 !== 0) {
    throw new Error('indices length must be a positive multiple of 3.');
  }
  if (indices.length / 3 > OSMM_MAX_RIG_TRIANGLES) {
    throw new Error(`OSMM v2 triangle count ${indices.length / 3} exceeds limit of ${OSMM_MAX_RIG_TRIANGLES}.`);
  }
  if (boneIdx.length !== vertexCount * 4 || boneWt.length !== vertexCount * 4) {
    throw new Error('boneIdx/boneWt lengths do not match vertexCount * 4.');
  }
  if (joints.length < 1 || joints.length > OSMM_MAX_JOINTS) {
    throw new Error(`OSMM v2 joint count ${joints.length} out of range (1..${OSMM_MAX_JOINTS}).`);
  }
  if (clipNames.length > OSMM_MAX_CLIPS) {
    throw new Error(`OSMM v2 clip count ${clipNames.length} exceeds ${OSMM_MAX_CLIPS}.`);
  }
  const encodedClips = clipNames.map((name, i) => {
    const enc = OSMM_UTF8_ENC.encode(name);
    if (enc.length === 0 || enc.length > OSMM_MAX_CLIP_NAME_BYTES || enc.includes(0)) {
      throw new Error(`clipNames[${i}] invalid.`);
    }
    return enc;
  });
  const clipBytes = encodedClips.reduce((acc, c) => acc + c.length + 1, 0);
  const totalBytes = OSMM_V2_HEADER_BYTES + vertexCount * 32 + indices.length * 4 + vertexCount * 8 + joints.length * OSMM_JOINT_RECORD_BYTES + clipBytes;
  if (totalBytes > OSMM_MAX_FILE_BYTES) {
    throw new Error(`OSMM v2 size ${totalBytes} exceeds ${OSMM_MAX_FILE_BYTES} bytes.`);
  }

  const out = new Uint8Array(totalBytes);
  const view = new DataView(out.buffer);
  out.set([0x4f, 0x53, 0x4d, 0x4d], 0);
  view.setUint32(4, OSMM_V2_VERSION, true);
  view.setUint32(8, vertexCount, true);
  view.setUint32(12, indices.length, true);
  view.setUint32(16, joints.length, true);
  view.setUint32(20, clipNames.length, true);

  let ptr = OSMM_V2_HEADER_BYTES;
  for (let i = 0; i < positions.length; i++, ptr += 4) view.setFloat32(ptr, positions[i]!, true);
  for (let i = 0; i < normals.length; i++, ptr += 4) view.setFloat32(ptr, normals[i]!, true);
  for (let i = 0; i < uvs.length; i++, ptr += 4) view.setFloat32(ptr, uvs[i]!, true);
  for (let i = 0; i < indices.length; i++, ptr += 4) view.setUint32(ptr, indices[i]!, true);
  out.set(boneIdx, ptr);
  ptr += boneIdx.length;
  out.set(boneWt, ptr);
  ptr += boneWt.length;

  for (let j = 0; j < joints.length; j++) {
    const jt = joints[j]!;
    const jo = ptr + j * OSMM_JOINT_RECORD_BYTES;
    writeFixedName(out, jo, OSMM_JOINT_NAME_BYTES, jt.name, `joint[${j}].name`);
    view.setInt16(jo + 32, jt.parentIndex, true);
    view.setInt16(jo + 34, 0, true);
    for (let k = 0; k < 12; k++) view.setFloat32(jo + 36 + k * 4, jt.invBind[k] ?? 0, true);
    for (let k = 0; k < 3; k++) view.setFloat32(jo + 84 + k * 4, jt.restPos[k] ?? 0, true);
    for (let k = 0; k < 4; k++) view.setFloat32(jo + 96 + k * 4, jt.restRot[k] ?? (k === 3 ? 1 : 0), true);
    for (let k = 0; k < 3; k++) view.setFloat32(jo + 112 + k * 4, jt.restScale[k] ?? 1, true);
  }
  ptr += joints.length * OSMM_JOINT_RECORD_BYTES;

  for (const enc of encodedClips) {
    out.set(enc, ptr);
    ptr += enc.length;
    out[ptr++] = 0;
  }

  const check = validateOsmm(out);
  if (!check.ok) throw new Error(check.error ?? 'Serialized OSMM v2 failed validation.');
  return out;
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
