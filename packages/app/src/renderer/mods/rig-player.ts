// SPDX-License-Identifier: MIT
// Shared custom-rig pose evaluation (factored out of mod-actors.ts) and clip playback rules
// matching kit/part-fx/part_fx.cpp (stepTrack / bindPlay / phaseOf / addActor).
import * as THREE from 'three';
import { MAX_OSMM_JOINTS } from '../../shared/mods/limits';
import type { OsmaClipData } from '../../shared/mods/osma';
import type { ModelRigClipDef, ModelRigDef, ModTriggerValue } from '../../shared/mods/protocol';
import type { OsmmV2Joint, OsmmV2MeshData } from './osmm-mesh';

export const MIN_BONE_SCALE = 1e-4;
export const RIG_FADE_SEC = 0.25;

/* ---- 3x4 affine bone math & clip sampling ---- */

export function writeIdentity3x4(out: Float32Array, off: number): void {
  out[off] = 1; out[off + 1] = 0; out[off + 2] = 0; out[off + 3] = 0;
  out[off + 4] = 0; out[off + 5] = 1; out[off + 6] = 0; out[off + 7] = 0;
  out[off + 8] = 0; out[off + 9] = 0; out[off + 10] = 1; out[off + 11] = 0;
}

/** Sanitizes a row-major `3x4` bone matrix matching `core-rs/rust/src/figure/osma.rs` (`sanitize_bone`). */
export function sanitizeBone(src: ArrayLike<number>, so: number, out: Float32Array, oo: number): void {
  let allFinite = true;
  for (let k = 0; k < 12; k++) {
    const v = src[so + k]!;
    if (!Number.isFinite(v)) {
      allFinite = false;
      break;
    }
    out[oo + k] = v;
  }
  if (!allFinite) {
    writeIdentity3x4(out, oo);
    return;
  }
  for (let c = 0; c < 3; c++) {
    const x = out[oo + c]!;
    const y = out[oo + 4 + c]!;
    const z = out[oo + 8 + c]!;
    const len = Math.hypot(x, y, z);
    if (!Number.isFinite(len) || len < MIN_BONE_SCALE) {
      out[oo + c] = c === 0 ? 1 : 0;
      out[oo + 4 + c] = c === 1 ? 1 : 0;
      out[oo + 8 + c] = c === 2 ? 1 : 0;
    }
  }
}

export function mul3x4(a: ArrayLike<number>, ao: number, b: ArrayLike<number>, bo: number, out: Float32Array, oo: number): void {
  const a00 = a[ao]!, a01 = a[ao + 1]!, a02 = a[ao + 2]!, a03 = a[ao + 3]!;
  const a10 = a[ao + 4]!, a11 = a[ao + 5]!, a12 = a[ao + 6]!, a13 = a[ao + 7]!;
  const a20 = a[ao + 8]!, a21 = a[ao + 9]!, a22 = a[ao + 10]!, a23 = a[ao + 11]!;
  const b00 = b[bo]!, b01 = b[bo + 1]!, b02 = b[bo + 2]!, b03 = b[bo + 3]!;
  const b10 = b[bo + 4]!, b11 = b[bo + 5]!, b12 = b[bo + 6]!, b13 = b[bo + 7]!;
  const b20 = b[bo + 8]!, b21 = b[bo + 9]!, b22 = b[bo + 10]!, b23 = b[bo + 11]!;
  out[oo] = a00 * b00 + a01 * b10 + a02 * b20;
  out[oo + 1] = a00 * b01 + a01 * b11 + a02 * b21;
  out[oo + 2] = a00 * b02 + a01 * b12 + a02 * b22;
  out[oo + 3] = a00 * b03 + a01 * b13 + a02 * b23 + a03;
  out[oo + 4] = a10 * b00 + a11 * b10 + a12 * b20;
  out[oo + 5] = a10 * b01 + a11 * b11 + a12 * b21;
  out[oo + 6] = a10 * b02 + a11 * b12 + a12 * b22;
  out[oo + 7] = a10 * b03 + a11 * b13 + a12 * b23 + a13;
  out[oo + 8] = a20 * b00 + a21 * b10 + a22 * b20;
  out[oo + 9] = a20 * b01 + a21 * b11 + a22 * b21;
  out[oo + 10] = a20 * b02 + a21 * b12 + a22 * b22;
  out[oo + 11] = a20 * b03 + a21 * b13 + a22 * b23 + a23;
}

const tmpQuatA = new THREE.Quaternion();
const tmpQuatB = new THREE.Quaternion();
const tmpQuatOut = new THREE.Quaternion();
const tmpMatA = new THREE.Matrix4();
const tmpPosA = new THREE.Vector3();
const tmpScaleA = new THREE.Vector3();
const tmpPosB = new THREE.Vector3();
const tmpScaleB = new THREE.Vector3();
const tmpBoneScratch = new Float32Array(12);
const tmpBoneSanA = new Float32Array(12);
const tmpBoneSanB = new Float32Array(12);
const defaultRigLocal = new Float32Array(MAX_OSMM_JOINTS * 12);
const defaultRigWorld = new Float32Array(MAX_OSMM_JOINTS * 12);

export function interpolate3x4(
  a: ArrayLike<number>,
  ao: number,
  b: ArrayLike<number>,
  bo: number,
  t: number,
  out: Float32Array,
  oo: number,
): void {
  if (t <= 0) {
    sanitizeBone(a, ao, out, oo);
    return;
  }
  if (t >= 1) {
    sanitizeBone(b, bo, out, oo);
    return;
  }
  sanitizeBone(a, ao, tmpBoneSanA, 0);
  sanitizeBone(b, bo, tmpBoneSanB, 0);
  tmpMatA.set(
    tmpBoneSanA[0]!, tmpBoneSanA[1]!, tmpBoneSanA[2]!, tmpBoneSanA[3]!,
    tmpBoneSanA[4]!, tmpBoneSanA[5]!, tmpBoneSanA[6]!, tmpBoneSanA[7]!,
    tmpBoneSanA[8]!, tmpBoneSanA[9]!, tmpBoneSanA[10]!, tmpBoneSanA[11]!,
    0, 0, 0, 1,
  );
  tmpMatA.decompose(tmpPosA, tmpQuatA, tmpScaleA);
  tmpMatA.set(
    tmpBoneSanB[0]!, tmpBoneSanB[1]!, tmpBoneSanB[2]!, tmpBoneSanB[3]!,
    tmpBoneSanB[4]!, tmpBoneSanB[5]!, tmpBoneSanB[6]!, tmpBoneSanB[7]!,
    tmpBoneSanB[8]!, tmpBoneSanB[9]!, tmpBoneSanB[10]!, tmpBoneSanB[11]!,
    0, 0, 0, 1,
  );
  tmpMatA.decompose(tmpPosB, tmpQuatB, tmpScaleB);
  tmpQuatOut.copy(tmpQuatA).slerp(tmpQuatB, t);
  tmpPosA.lerp(tmpPosB, t);
  tmpScaleA.lerp(tmpScaleB, t);
  tmpScaleA.x = Math.max(MIN_BONE_SCALE, tmpScaleA.x);
  tmpScaleA.y = Math.max(MIN_BONE_SCALE, tmpScaleA.y);
  tmpScaleA.z = Math.max(MIN_BONE_SCALE, tmpScaleA.z);
  tmpMatA.compose(tmpPosA, tmpQuatOut, tmpScaleA);
  const e = tmpMatA.elements;
  out[oo] = e[0]!; out[oo + 1] = e[4]!; out[oo + 2] = e[8]!; out[oo + 3] = e[12]!;
  out[oo + 4] = e[1]!; out[oo + 5] = e[5]!; out[oo + 6] = e[9]!; out[oo + 7] = e[13]!;
  out[oo + 8] = e[2]!; out[oo + 9] = e[6]!; out[oo + 10] = e[10]!; out[oo + 11] = e[14]!;
}

export function trsTo3x4(jt: OsmmV2Joint, out: Float32Array, oo: number): void {
  tmpPosA.set(jt.restPos[0] ?? 0, jt.restPos[1] ?? 0, jt.restPos[2] ?? 0);
  const qx = jt.restRot[0] ?? 0;
  const qy = jt.restRot[1] ?? 0;
  const qz = jt.restRot[2] ?? 0;
  const qw = jt.restRot[3] ?? 1;
  const qLenSq = qx * qx + qy * qy + qz * qz + qw * qw;
  if (!Number.isFinite(qLenSq) || qLenSq < 1e-12) {
    tmpQuatA.set(0, 0, 0, 1);
  } else {
    tmpQuatA.set(qx, qy, qz, qw).normalize();
  }
  tmpScaleA.set(
    Math.max(MIN_BONE_SCALE, jt.restScale[0] ?? 1),
    Math.max(MIN_BONE_SCALE, jt.restScale[1] ?? 1),
    Math.max(MIN_BONE_SCALE, jt.restScale[2] ?? 1),
  );
  tmpMatA.compose(tmpPosA, tmpQuatA, tmpScaleA);
  const e = tmpMatA.elements;
  out[oo] = e[0]!; out[oo + 1] = e[4]!; out[oo + 2] = e[8]!; out[oo + 3] = e[12]!;
  out[oo + 4] = e[1]!; out[oo + 5] = e[5]!; out[oo + 6] = e[9]!; out[oo + 7] = e[13]!;
  out[oo + 8] = e[2]!; out[oo + 9] = e[6]!; out[oo + 10] = e[10]!; out[oo + 11] = e[14]!;
}

export function frameBlend(clip: OsmaClipData, phase: number): readonly [number, number, number] {
  if (clip.frames <= 1) return [0, 0, 0];
  const p = Number.isFinite(phase) ? phase : 0;
  if (clip.looping) {
    const wrapped = ((p % 1) + 1) % 1;
    const f = wrapped * clip.frames;
    const f0 = Math.floor(f) % clip.frames;
    const f1 = (f0 + 1) % clip.frames;
    return [f0, f1, f - Math.floor(f)];
  }
  const clamped = Math.max(0, Math.min(1, p));
  const maxI = clip.frames - 1;
  const f = clamped * maxI;
  const f0 = Math.min(maxI, Math.floor(f));
  const f1 = Math.min(maxI, f0 + 1);
  return [f0, f1, Math.max(0, Math.min(1, f - f0))];
}

export function sampleClipJoint(
  clip: OsmaClipData,
  f0: number,
  f1: number,
  t: number,
  j: number,
  out: Float32Array,
  oo: number,
): void {
  const jc = clip.jointCount;
  const ao = (f0 * jc + j) * 12;
  const bo = (f1 * jc + j) * 12;
  interpolate3x4(clip.poses, ao, clip.poses, bo, t, out, oo);
}

/**
 * Evaluates hierarchical skinning matrices (`world[parent] * local * invBind`) for a skeletal `.osmm` v2 rig.
 * Writes `MAX_OSMM_JOINTS` row-major 3x4 matrices into `outSkin` (unused trailing slots set to identity).
 */
export function evaluateCustomRigSkin(
  rig: OsmmV2MeshData,
  clipA: OsmaClipData | undefined,
  phaseA: number,
  clipB: OsmaClipData | undefined,
  phaseB: number,
  blend: number,
  outSkin: Float32Array,
  localBuf: Float32Array = defaultRigLocal,
  worldBuf: Float32Array = defaultRigWorld,
): void {
  const hasA = clipA !== undefined && clipA.jointMode === 1;
  const hasB = clipB !== undefined && clipB.jointMode === 1;
  const [fa0, fa1, ta] = hasA ? frameBlend(clipA, phaseA) : [0, 0, 0];
  const [fb0, fb1, tb] = hasB ? frameBlend(clipB, phaseB) : [0, 0, 0];
  const w = Number.isFinite(blend) ? Math.max(0, Math.min(1, blend)) : 0;

  for (let j = 0; j < rig.jointCount; j++) {
    const jt = rig.joints[j]!;
    const lo = j * 12;
    const ia = hasA ? clipA.jointNames.indexOf(jt.name) : -1;
    const ib = hasB ? clipB.jointNames.indexOf(jt.name) : -1;
    if (ia >= 0) sampleClipJoint(clipA!, fa0, fa1, ta, ia, localBuf, lo);
    else trsTo3x4(jt, localBuf, lo);

    if (hasB && w > 0 && (ia >= 0 || ib >= 0)) {
      if (ib >= 0) sampleClipJoint(clipB!, fb0, fb1, tb, ib, tmpBoneScratch, 0);
      else trsTo3x4(jt, tmpBoneScratch, 0);
      interpolate3x4(localBuf, lo, tmpBoneScratch, 0, w, localBuf, lo);
    }

    if (jt.parentIndex >= 0 && jt.parentIndex < j) {
      mul3x4(worldBuf, jt.parentIndex * 12, localBuf, lo, worldBuf, lo);
    } else {
      for (let k = 0; k < 12; k++) worldBuf[lo + k] = localBuf[lo + k]!;
    }
    mul3x4(worldBuf, lo, jt.invBind, 0, outSkin, lo);
  }
  const padTo = Math.min(MAX_OSMM_JOINTS, Math.floor(outSkin.length / 12));
  for (let j = rig.jointCount; j < padTo; j++) {
    writeIdentity3x4(outSkin, j * 12);
  }
}

/** Skins a skeletal `.osmm` v2 rig's positions and normals on CPU into `outPos` and `outNrm`. */
export function skinRigGeometry(
  rig: OsmmV2MeshData,
  skinBones: Float32Array,
  outPos: Float32Array,
  outNrm: Float32Array,
): void {
  const { positions, normals, boneIdx, boneWt, vertexCount } = rig;
  for (let v = 0; v < vertexCount; v++) {
    const v3 = v * 3;
    const v4 = v * 4;
    const px = positions[v3]!;
    const py = positions[v3 + 1]!;
    const pz = positions[v3 + 2]!;
    const nx = normals[v3]!;
    const ny = normals[v3 + 1]!;
    const nz = normals[v3 + 2]!;
    let ox = 0;
    let oy = 0;
    let oz = 0;
    let rnx = 0;
    let rny = 0;
    let rnz = 0;
    for (let k = 0; k < 4; k++) {
      const wt = boneWt[v4 + k]! / 255;
      if (wt <= 0) continue;
      const bo = boneIdx[v4 + k]! * 12;
      ox += wt * (skinBones[bo]! * px + skinBones[bo + 1]! * py + skinBones[bo + 2]! * pz + skinBones[bo + 3]!);
      oy += wt * (skinBones[bo + 4]! * px + skinBones[bo + 5]! * py + skinBones[bo + 6]! * pz + skinBones[bo + 7]!);
      oz += wt * (skinBones[bo + 8]! * px + skinBones[bo + 9]! * py + skinBones[bo + 10]! * pz + skinBones[bo + 11]!);
      rnx += wt * (skinBones[bo]! * nx + skinBones[bo + 1]! * ny + skinBones[bo + 2]! * nz);
      rny += wt * (skinBones[bo + 4]! * nx + skinBones[bo + 5]! * ny + skinBones[bo + 6]! * nz);
      rnz += wt * (skinBones[bo + 8]! * nx + skinBones[bo + 9]! * ny + skinBones[bo + 10]! * nz);
    }
    outPos[v3] = ox;
    outPos[v3 + 1] = oy;
    outPos[v3 + 2] = oz;
    const nLen = Math.hypot(rnx, rny, rnz);
    if (nLen > 1e-6) {
      outNrm[v3] = rnx / nLen;
      outNrm[v3 + 1] = rny / nLen;
      outNrm[v3 + 2] = rnz / nLen;
    } else {
      outNrm[v3] = nx;
      outNrm[v3 + 1] = ny;
      outNrm[v3 + 2] = nz;
    }
  }
}

/* ---- Rig clip playback rules (matching kit/part-fx/part_fx.cpp) ---- */

export type RigLoopMode = 'file' | 'on' | 'off';

export interface RigPlayEntry {
  /** Clip name without `.osma`; empty string means "first clip of each model". */
  readonly name: string;
  readonly trigger: ModTriggerValue;
  readonly speed: number;
  readonly loop: RigLoopMode;
  once: boolean;
  seconds: number;
}

export interface RigTrackSlot {
  play: number;
  isHeld: boolean;
  t: number;
}

export interface RigTrackState {
  hasBegun: boolean;
  cur: RigTrackSlot;
  old: RigTrackSlot;
  fade: number;
}

export interface ResolvedRigPlayback {
  readonly plays: readonly RigPlayEntry[];
  /** `clipOf[nodeIndex][playIndex]` is the bound `.osma` clip, or `null` when that node rests for that play. */
  readonly clipOf: readonly (readonly (OsmaClipData | null)[])[];
}

export interface RigNodeClipSample {
  readonly clipA: OsmaClipData | undefined;
  readonly phaseA: number;
  readonly clipB: OsmaClipData | undefined;
  readonly phaseB: number;
  readonly blend: number;
}

export function createRigTrack(): RigTrackState {
  return {
    hasBegun: false,
    cur: { play: 0, isHeld: true, t: 0 },
    old: { play: 0, isHeld: true, t: 0 },
    fade: 1,
  };
}

function sharesJoint(rig: OsmmV2MeshData, clip: OsmaClipData): boolean {
  for (const jt of rig.joints) {
    if (clip.jointNames.includes(jt.name)) return true;
  }
  return false;
}

function normalizePlayDef(def: ModelRigClipDef): RigPlayEntry {
  if (typeof def === 'string') {
    return { name: def, trigger: 'always', speed: 1, loop: 'file', once: false, seconds: 0 };
  }
  const speed = typeof def.speed === 'number' && Number.isFinite(def.speed) && def.speed > 0
    ? Math.min(100, def.speed)
    : 1;
  const loop: RigLoopMode = def.loop === undefined ? 'file' : def.loop ? 'on' : 'off';
  return {
    name: def.name,
    trigger: def.trigger ?? 'always',
    speed,
    loop,
    once: false,
    seconds: 0,
  };
}

/**
 * Resolves a rig's `clips` list against its v2 skeletal nodes and available `.osma` clips,
 * matching `findOrLoadRig` + `bindPlay` in `kit/part-fx/part_fx.cpp`.
 */
export function resolveRigPlayback(
  rig: Pick<ModelRigDef, 'clips' | 'nodes'>,
  nodeMeshes: readonly (OsmmV2MeshData | null)[],
  clipsByFile: ReadonlyMap<string, OsmaClipData>,
): ResolvedRigPlayback {
  const plays: RigPlayEntry[] =
    rig.clips === undefined
      ? [{ name: '', trigger: 'always', speed: 1, loop: 'file', once: false, seconds: 0 }]
      : rig.clips.slice(0, 64).map(normalizePlayDef);

  const clipOf: (OsmaClipData | null)[][] = nodeMeshes.map(() => new Array<OsmaClipData | null>(plays.length).fill(null));

  for (let p = 0; p < plays.length; p++) {
    const play = plays[p]!;
    let isNamed = false;
    if (play.name.length > 0) {
      for (const mesh of nodeMeshes) {
        if (mesh && mesh.clipNames.includes(play.name)) {
          isNamed = true;
          break;
        }
      }
    }
    let isFirst = true;
    for (let n = 0; n < nodeMeshes.length; n++) {
      const mesh = nodeMeshes[n];
      if (!mesh) continue;
      const takes =
        (play.name.length === 0 && mesh.clipNames.length > 0) ||
        (isNamed && mesh.clipNames.includes(play.name));
      if (!takes && (isNamed || play.name.length === 0)) continue;
      const clipName = play.name.length > 0 ? play.name : mesh.clipNames[0]!;
      const clip = clipsByFile.get(`${clipName}.osma`);
      if (!clip || clip.jointMode !== 1) continue;
      if (!takes && !sharesJoint(mesh, clip)) continue;
      clipOf[n]![p] = clip;
      if (isFirst) {
        play.once = play.loop === 'file' ? !clip.looping : play.loop === 'off';
        isFirst = false;
      }
      const steps = clip.looping && !play.once ? clip.frames : Math.max(0, clip.frames - 1);
      const seconds = steps / clip.fps;
      if (seconds > play.seconds) play.seconds = seconds;
    }
  }

  return { plays, clipOf };
}

/** Computes normalized `[0, 1]` phase matching `phaseOf` in `kit/part-fx/part_fx.cpp`. */
export function phaseOfRigClip(clip: OsmaClipData, play: RigPlayEntry, slot: RigTrackSlot): number {
  if (slot.isHeld || clip.frames < 2) return 0;
  if (play.once) {
    let u = (slot.t * clip.fps) / (clip.frames - 1);
    if (u < 0) u = 0;
    if (u > 1) u = 1;
    // A looping file goes on from its last pose to its first, so the last pose lies before 1.
    return clip.looping ? (u * (clip.frames - 1)) / clip.frames : u;
  }
  const denom = clip.looping ? clip.frames : clip.frames - 1;
  const turns = (slot.t * clip.fps) / denom;
  return turns - Math.floor(turns);
}

function advanceSlot(plays: readonly RigPlayEntry[], slot: RigTrackSlot, dt: number): boolean {
  if (slot.isHeld) return false;
  const play = plays[slot.play];
  if (!play) return false;
  if (play.once && slot.t >= play.seconds) return false;
  slot.t += dt * play.speed;
  if (play.once && slot.t > play.seconds) slot.t = play.seconds;
  return play.seconds > 0;
}

/**
 * Advances a rig's clip track by `dt` seconds matching `stepTrack` in `kit/part-fx/part_fx.cpp`:
 * - Of the clips whose trigger is on, the last in the list plays. None on: holds the start of clip 0.
 * - `once` clips hold their end and run backward when their trigger goes off; already at their end if on at first sight.
 * - Crossfades last 0.25 s and finish or reverse cleanly before the next fade begins.
 * Returns true while anything is still moving.
 */
export function stepRigTrack(
  plays: readonly RigPlayEntry[],
  tr: RigTrackState,
  dt: number,
  rigActive: boolean,
  isTriggeredRig: boolean,
  evalTrigger: (trigger: ModTriggerValue) => boolean,
): boolean {
  if (plays.length === 0) {
    tr.hasBegun = true;
    tr.fade = 1;
    return false;
  }
  let want = -1;
  for (let p = 0; p < plays.length; p++) {
    if (rigActive && evalTrigger(plays[p]!.trigger)) want = p;
  }
  const next: RigTrackSlot = want >= 0 ? { play: want, isHeld: false, t: 0 } : { play: 0, isHeld: true, t: 0 };
  if (!tr.hasBegun) {
    tr.cur = { ...next };
    tr.fade = 1;
    if (want >= 0 && plays[want]!.once && (isTriggeredRig || plays[want]!.trigger !== 'always')) {
      tr.cur.t = plays[want]!.seconds;
    }
    tr.hasBegun = true;
    return want >= 0;
  }

  let isOn = tr.cur.isHeld === next.isHeld && tr.cur.play === next.play;
  let moves = false;
  if (!isOn && tr.fade < 1) {
    // Finish the active fade before starting another, or reverse it if returning to `old`.
    if (tr.old.isHeld === next.isHeld && tr.old.play === next.play) {
      const was = tr.cur;
      tr.cur = tr.old;
      tr.old = was;
      tr.fade = 1 - tr.fade;
      isOn = true;
    }
  } else if (!isOn) {
    const play = plays[tr.cur.play];
    if (!tr.cur.isHeld && play && play.once && want < tr.cur.play && tr.cur.t > 0) {
      tr.cur.t -= dt * play.speed;
      if (tr.cur.t < 0) tr.cur.t = 0;
      return true;
    }
    const isSamePose = tr.cur.play === next.play && tr.cur.t <= 0;
    tr.old = { ...tr.cur };
    tr.cur = { ...next };
    tr.fade = isSamePose ? 1 : 0;
  }

  if (advanceSlot(plays, tr.cur, dt)) moves = true;
  if (tr.fade < 1) {
    advanceSlot(plays, tr.old, dt);
    tr.fade += dt / RIG_FADE_SEC;
    if (tr.fade > 1) tr.fade = 1;
    moves = true;
  }
  return moves;
}

/**
 * Resolves the `(clipA, phaseA, clipB, phaseB, blend)` inputs for one skeletal node from the current track state,
 * matching `addActor` in `kit/part-fx/part_fx.cpp`.
 */
export function sampleRigTrackForNode(
  resolved: ResolvedRigPlayback,
  nodeIndex: number,
  tr: RigTrackState,
): RigNodeClipSample {
  const row = resolved.clipOf[nodeIndex];
  const now = resolved.plays.length > 0 && row ? (row[tr.cur.play] ?? null) : null;
  const before = resolved.plays.length > 0 && tr.fade < 1 && row ? (row[tr.old.play] ?? null) : null;

  let clipA: OsmaClipData | undefined;
  let clipB: OsmaClipData | undefined;
  let phaseA = 0;
  let phaseB = 0;
  let blend = 0;

  if (now) {
    clipA = now;
    clipB = now;
    phaseA = phaseOfRigClip(now, resolved.plays[tr.cur.play]!, tr.cur);
    phaseB = phaseA;
  }
  if (tr.fade < 1) {
    const w = tr.fade * tr.fade * (3 - 2 * tr.fade);
    if (!now && before) {
      // Fade from `before` toward rest pose (clipA = undefined, clipB = before, blend = 1 - w).
      clipA = undefined;
      phaseA = 0;
      clipB = before;
      phaseB = phaseOfRigClip(before, resolved.plays[tr.old.play]!, tr.old);
      blend = 1 - w;
    } else {
      clipA = before ?? undefined;
      phaseA = before ? phaseOfRigClip(before, resolved.plays[tr.old.play]!, tr.old) : 0;
      blend = w;
    }
  }
  return { clipA, phaseA, clipB, phaseB, blend };
}
