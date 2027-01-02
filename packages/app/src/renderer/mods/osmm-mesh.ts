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

/* ---- glTF 2.0 `.glb` import: the same rules as convert-glb of Drydock Mods (tools/convert.mjs) ---- */

/** glTF is in meters, the game in feet. */
const FEET_PER_METER = 1 / 0.3048;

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
  readonly normalized?: boolean;
  readonly sparse?: unknown;
}

interface GlbPrimitive {
  readonly attributes?: Readonly<Record<string, number>>;
  readonly indices?: number;
  readonly material?: number;
  readonly mode?: number;
}

interface GlbNode {
  readonly name?: string;
  readonly children?: readonly number[];
  readonly mesh?: number;
  readonly skin?: number;
  readonly matrix?: readonly number[];
  readonly translation?: readonly number[];
  readonly rotation?: readonly number[];
  readonly scale?: readonly number[];
}

interface GlbJson {
  readonly extensionsRequired?: readonly string[];
  readonly scene?: number;
  readonly scenes?: readonly { readonly nodes?: readonly number[] }[];
  readonly nodes?: readonly GlbNode[];
  readonly skins?: readonly { readonly joints: readonly number[]; readonly inverseBindMatrices?: number }[];
  readonly materials?: readonly { readonly pbrMetallicRoughness?: { readonly baseColorTexture?: { readonly texCoord?: number } } }[];
  readonly bufferViews?: readonly GlbBufferView[];
  readonly accessors?: readonly GlbAccessor[];
  readonly meshes?: readonly { readonly primitives?: readonly GlbPrimitive[] }[];
}

/** A row-major 3x4 matrix. */
type Place = readonly number[];

const IDENTITY_PLACE: Place = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0];

function inPlace(a: Place, b: Place): Place {
  return Array.from({ length: 12 }, (_, i) => {
    const r = i - (i % 4);
    const c = i % 4;
    return a[r]! * b[c]! + a[r + 1]! * b[4 + c]! + a[r + 2]! * b[8 + c]! + (c === 3 ? a[r + 3]! : 0);
  });
}

const fromColumns = (m: ArrayLike<number>, o = 0): Place => Array.from({ length: 12 }, (_, i) => m[o + (i % 4) * 4 + Math.floor(i / 4)]!);

function placeOfNode(node: GlbNode): Place {
  if (node.matrix?.length === 16) return fromColumns(node.matrix);
  const [tx = 0, ty = 0, tz = 0] = node.translation ?? [];
  const [sx = 1, sy = 1, sz = 1] = node.scale ?? [];
  const q = node.rotation ?? [0, 0, 0, 1];
  const l = Math.hypot(...q) || 1;
  const [x, y, z, w] = q.map((v) => v / l) as [number, number, number, number];
  return [
    (1 - 2 * (y * y + z * z)) * sx, 2 * (x * y - w * z) * sy, 2 * (x * z + w * y) * sz, tx,
    2 * (x * y + w * z) * sx, (1 - 2 * (x * x + z * z)) * sy, 2 * (y * z - w * x) * sz, ty,
    2 * (x * z - w * y) * sx, 2 * (y * z + w * x) * sy, (1 - 2 * (x * x + y * y)) * sz, tz,
  ];
}

/** The cofactors of the 3x3 part: what turns normals, up to length and, for a mirrored place, sign. */
function cofactorsOf(m: Place): readonly number[] {
  const [a, b, c, , d, e, f, , g, h, i] = m as unknown as [number, number, number, number, number, number, number, number, number, number, number];
  return [e * i - f * h, f * g - d * i, d * h - e * g, c * h - b * i, a * i - c * g, b * g - a * h, b * f - c * e, c * d - a * f, a * e - b * d];
}

const mirrors = (m: Place, k = cofactorsOf(m)): boolean => m[0]! * k[0]! + m[1]! * k[1]! + m[2]! * k[2]! < 0;

const GLB_SIZES: Readonly<Record<number, number>> = { 5120: 1, 5121: 1, 5122: 2, 5123: 2, 5125: 4, 5126: 4 };

function readGlbAccessor(bin: Uint8Array, gltf: GlbJson, index: number, components: number): Float64Array {
  const accessor = gltf.accessors?.[index];
  const bv = gltf.bufferViews?.[accessor?.bufferView ?? -1];
  if (!accessor || !bv || accessor.sparse) throw new Error(`Unsupported glTF accessor ${index}.`);
  const type = accessor.componentType;
  const size = GLB_SIZES[type];
  if (!size) throw new Error(`Unsupported glTF componentType ${type}.`);
  if (accessor.count === 0) return new Float64Array(0);
  const bvOff = bv.byteOffset ?? 0;
  const accOff = accessor.byteOffset ?? 0;
  const base = bvOff + accOff;
  const stride = bv.byteStride ?? components * size;
  const span = (accessor.count - 1) * stride + components * size;
  if (
    accessor.count < 0 ||
    bvOff < 0 ||
    accOff < 0 ||
    stride < components * size ||
    base + span > bin.byteLength ||
    (bv.byteLength !== undefined && (bv.byteLength < 0 || bvOff + bv.byteLength > bin.byteLength || accOff + span > bv.byteLength))
  ) {
    throw new Error('glTF accessor exceeds BIN chunk bounds.');
  }
  const dv = new DataView(bin.buffer, bin.byteOffset, bin.byteLength);
  const one = (off: number): number => {
    switch (type) {
      case 5120: return dv.getInt8(off);
      case 5121: return dv.getUint8(off);
      case 5122: return dv.getInt16(off, true);
      case 5123: return dv.getUint16(off, true);
      case 5125: return dv.getUint32(off, true);
      default: return dv.getFloat32(off, true);
    }
  };
  const most = accessor.normalized ? ({ 5120: 127, 5121: 255, 5122: 32767, 5123: 65535 } as Readonly<Record<number, number>>)[type] ?? 1 : 1;
  return Float64Array.from({ length: accessor.count * components }, (_, i) => {
    const v = one(base + Math.floor(i / components) * stride + (i % components) * size) / most;
    return accessor.normalized ? Math.max(-1, v) : v;
  });
}

function readGlb(bytes: Uint8Array): { gltf: GlbJson; bin: Uint8Array } {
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
  for (const ext of gltf.extensionsRequired ?? []) {
    if (/draco|meshopt/i.test(ext)) throw new Error('The file is compressed. Export it again with Compression off.');
  }
  return { gltf, bin: binChunk };
}

/**
 * Parses a glTF 2.0 `.glb` into `OsmmMeshData` as it stands in its scene: every object in its place, feet instead of
 * meters, X right, Y forward and Z up instead of Y up, V counted from the bottom of the picture. A model on an
 * armature comes as it rests.
 */
export function parseGlbToOsmm(bytes: Uint8Array): OsmmMeshData {
  const { gltf, bin } = readGlb(bytes);
  const meshes = gltf.meshes ?? [];
  // A file without nodes holds bare meshes.
  const nodes: readonly GlbNode[] = gltf.nodes ?? meshes.map((_, mesh) => ({ mesh }));
  const children = new Set(nodes.flatMap((n) => n.children ?? []));
  const roots = (gltf.nodes ? gltf.scenes?.[gltf.scene ?? 0]?.nodes : undefined) ?? nodes.flatMap((_, n) => (children.has(n) ? [] : [n]));
  const places = new Map<number, Place>();
  const visit = (n: number, parent: Place): void => {
    const node = nodes[n];
    if (!node || places.has(n)) throw new Error(`Invalid glTF node ${n}.`);
    const place = inPlace(parent, placeOfNode(node));
    places.set(n, place);
    for (const c of node.children ?? []) visit(c, place);
  };
  for (const n of roots) visit(n, IDENTITY_PLACE);

  const outPos: number[] = [];
  const outNrm: number[] = [];
  const outUv: number[] = [];
  const outIdx: number[] = [];

  const addPrimitive = (prim: GlbPrimitive, own: Place, joints: readonly Place[] | null): void => {
    const mode = prim.mode ?? 4;
    if (mode < 4) return; // loose points and edges
    if (mode !== 4) throw new Error(`Unsupported glTF primitive mode ${mode} (only triangles).`);
    const attrs = prim.attributes ?? {};
    const read = (name: string, components: number): Float64Array | null => {
      const a = attrs[name];
      if (a === undefined) return null;
      const got = readGlbAccessor(bin, gltf, a, components);
      if (pos && got.length / components !== count) throw new Error(`glTF ${name} count doesn't match POSITION.`);
      return got;
    };
    let count = 0;
    let pos: Float64Array | null = null;
    pos = read('POSITION', 3);
    if (!pos || pos.length === 0) return;
    count = pos.length / 3;
    const points = pos;
    const nrm = read('NORMAL', 3);
    const material = prim.material === undefined ? undefined : gltf.materials?.[prim.material];
    const uv = read(`TEXCOORD_${material?.pbrMetallicRoughness?.baseColorTexture?.texCoord ?? 0}`, 2);
    const onJoints = joints ? read('JOINTS_0', 4) : null;
    const weights = joints ? read('WEIGHTS_0', 4) : null;
    const idx = prim.indices === undefined ? Float64Array.from({ length: count }, (_, i) => i) : readGlbAccessor(bin, gltf, prim.indices, 1);
    if (idx.length < 3 || idx.length % 3 !== 0) throw new Error('glTF triangle index count must be divisible by 3.');
    for (const i of idx) if (i >= count) throw new Error(`glTF index ${i} exceeds vertex count ${count}.`);

    const placeOf = (v: number): Place => {
      if (!joints || !onJoints || !weights) return own;
      const w = [0, 1, 2, 3].map((k) => Math.max(0, weights[v * 4 + k]!));
      const sum = w[0]! + w[1]! + w[2]! + w[3]!;
      if (sum === 0) return joints[0] ?? own;
      return IDENTITY_PLACE.map((_, c) => w.reduce((s, x, k) => (x === 0 ? s : s + (x / sum) * (joints[onJoints[v * 4 + k]!]?.[c] ?? 0)), 0));
    };
    const pointAt = (v: number): readonly [number, number, number] => {
      const m = placeOf(v);
      const [x, y, z] = [0, 4, 8].map((r) => (m[r]! * points[v * 3]! + m[r + 1]! * points[v * 3 + 1]! + m[r + 2]! * points[v * 3 + 2]! + m[r + 3]!) * FEET_PER_METER) as [number, number, number];
      return [x, -z, y];
    };
    const put = (v: number, p: readonly number[], n: readonly number[]): void => {
      outPos.push(...p);
      outNrm.push(...n);
      // glTF counts V from the top of the picture, the game from its bottom.
      if (uv) outUv.push(uv[v * 2]!, 1 - uv[v * 2 + 1]!);
      else outUv.push(0, 0);
    };
    const base = outPos.length / 3;
    // A mirrored object's corners go round the other way.
    const order = mirrors(placeOf(idx[0]!)) ? [0, 2, 1] : [0, 1, 2];
    if (!nrm) {
      for (let i = 0; i < idx.length; i += 3) {
        const vs = order.map((k) => idx[i + k]!);
        const [a, b, c] = vs.map(pointAt) as [readonly [number, number, number], readonly [number, number, number], readonly [number, number, number]];
        const fn = flatNormal(...a, ...b, ...c);
        put(vs[0]!, a, fn);
        put(vs[1]!, b, fn);
        put(vs[2]!, c, fn);
        outIdx.push(base + i, base + i + 1, base + i + 2);
      }
      return;
    }
    for (let v = 0; v < count; v++) {
      const m = placeOf(v);
      const k = cofactorsOf(m);
      const sign = mirrors(m, k) ? -1 : 1;
      const [x, y, z] = [0, 3, 6].map((r) => sign * (k[r]! * nrm[v * 3]! + k[r + 1]! * nrm[v * 3 + 1]! + k[r + 2]! * nrm[v * 3 + 2]!)) as [number, number, number];
      const len = Math.hypot(x, y, z);
      put(v, pointAt(v), len > 1e-20 ? [x / len, -z / len, y / len] : [0, 0, 1]);
    }
    for (let i = 0; i < idx.length; i += 3) for (const k of order) outIdx.push(base + idx[i + k]!);
  };

  for (const [n, own] of places) {
    const node = nodes[n]!;
    if (node.mesh === undefined) continue;
    const skin = node.skin === undefined ? undefined : gltf.skins?.[node.skin];
    const inverse = skin?.inverseBindMatrices === undefined ? null : readGlbAccessor(bin, gltf, skin.inverseBindMatrices, 16);
    const joints = skin?.joints.map((j, i) => inPlace(places.get(j) ?? IDENTITY_PLACE, inverse ? fromColumns(inverse, i * 16) : IDENTITY_PLACE)) ?? null;
    for (const prim of meshes[node.mesh]?.primitives ?? []) addPrimitive(prim, own, joints);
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
      // The game's triangles go clockwise seen from outside, an .osmm's the other way.
      outIdx.push(base, base + 2, base + 1);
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
