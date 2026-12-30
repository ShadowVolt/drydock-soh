// SPDX-License-Identifier: MIT
// Binary `.osma` v1 keyframed animation clip parser/validator shared by `ModRunner` and `ModActors`.
// Matches `packages/core-rs/rust/src/figure/osma.rs` byte-for-byte.
import { MAX_ASSET_FILE_BYTES } from './limits';

/** Matches `figure::BONES` in `core-rs` without importing the runtime WASM barrel into workers. */
const PREVIEW_BONES = 61;

export const OSMA_HEADER_BYTES = 24;
export const MAX_OSMA_JOINTS = 64;
const UTF8_DECODER = new TextDecoder('utf-8', { fatal: true });

export interface OsmaClipData {
  readonly version: 1;
  readonly fps: number;
  readonly frames: number;
  readonly looping: boolean;
  readonly jointMode: 0 | 1;
  readonly strideFt: number;
  readonly jointCount: number;
  readonly jointIndices: readonly number[];
  readonly jointNames: readonly string[];
  /** Frame-major then joint-major (`frames * jointCount * 12` row-major 3x4 affine floats). */
  readonly poses: Float32Array;
}

/** Parses and validates an `.osma` v1 binary clip matching `core-rs/rust/src/figure/osma.rs`. */
export function parseOsma(bytes: Uint8Array): OsmaClipData {
  if (bytes.byteLength < OSMA_HEADER_BYTES) throw new Error('OSMA clip shorter than 24-byte header.');
  if (bytes.byteLength > MAX_ASSET_FILE_BYTES) throw new Error('OSMA clip exceeds 4 MiB limit.');
  if (bytes[0] !== 0x4f || bytes[1] !== 0x53 || bytes[2] !== 0x4d || bytes[3] !== 0x41) {
    throw new Error('Invalid OSMA magic bytes.');
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const version = view.getUint16(4, true);
  const flags = view.getUint16(6, true);
  const fps = view.getFloat32(8, true);
  const frames = view.getUint16(12, true);
  const loopByte = bytes[14]!;
  const modeByte = bytes[15]!;
  const strideFt = view.getFloat32(16, true);
  const jointCount = view.getUint16(20, true);
  const reserved = view.getUint16(22, true);
  if (version !== 1) throw new Error(`Unsupported OSMA version ${version}.`);
  if (flags !== 0 || reserved !== 0) throw new Error('Unsupported OSMA flags/reserved bits.');
  if (!Number.isFinite(fps) || fps <= 0) throw new Error('OSMA fps must be finite and > 0.');
  if (frames === 0) throw new Error('OSMA clip must contain >= 1 frame.');
  if (loopByte > 1) throw new Error('OSMA loop flag must be 0 or 1.');
  if (modeByte !== 0 && modeByte !== 1) throw new Error(`Invalid OSMA joint_mode ${modeByte}.`);
  if (!Number.isFinite(strideFt) || strideFt < 0) throw new Error('OSMA stride_ft must be finite and >= 0.');
  if (jointCount === 0 || jointCount > MAX_OSMA_JOINTS) {
    throw new Error(`OSMA joint_count ${jointCount} must be in 1..${MAX_OSMA_JOINTS}.`);
  }

  const tableBytes = modeByte === 0 ? jointCount : jointCount * 32;
  const poseFloats = frames * jointCount * 12;
  const expected = OSMA_HEADER_BYTES + tableBytes + poseFloats * 4;
  if (bytes.byteLength !== expected) {
    throw new Error(`OSMA size mismatch (${bytes.byteLength} !== ${expected}).`);
  }

  const jointIndices: number[] = [];
  const jointNames: string[] = [];
  if (modeByte === 0) {
    for (let j = 0; j < jointCount; j++) {
      const idx = bytes[OSMA_HEADER_BYTES + j]!;
      if (idx >= PREVIEW_BONES) throw new Error(`OSMA bone index ${idx} out of range.`);
      jointIndices.push(idx);
    }
  } else {
    for (let j = 0; j < jointCount; j++) {
      const start = OSMA_HEADER_BYTES + j * 32;
      const slot = bytes.subarray(start, start + 32);
      const nul = slot.indexOf(0);
      const end = nul >= 0 ? nul : 32;
      const name = UTF8_DECODER.decode(slot.subarray(0, end));
      if (!name) throw new Error(`OSMA named joint ${j} is empty.`);
      jointNames.push(name);
    }
  }

  const dataStart = OSMA_HEADER_BYTES + tableBytes;
  const poses = new Float32Array(poseFloats);
  for (let i = 0; i < poseFloats; i++) {
    const val = view.getFloat32(dataStart + i * 4, true);
    if (!Number.isFinite(val)) throw new Error(`OSMA pose float ${i} is non-finite.`);
    poses[i] = val;
  }

  return {
    version: 1,
    fps,
    frames,
    looping: loopByte === 1,
    jointMode: modeByte,
    strideFt,
    jointCount,
    jointIndices,
    jointNames,
    poses,
  };
}

/** Returns true when `bytes` is a valid `.osma` v1 binary clip. */
export function isValidOsma(bytes: Uint8Array): boolean {
  try {
    parseOsma(bytes);
    return true;
  } catch {
    return false;
  }
}
